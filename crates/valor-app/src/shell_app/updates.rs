use super::{stream_ui, ShellState};
use egui::{Context, RichText};
use ring::digest::{self, SHA256};
use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    time::Duration,
};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = "https://github.com/harsheye/valor/releases";
const API: &str = "https://api.github.com/repos/harsheye/valor/releases/latest";
const INSTALLER: &str = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    "Valor.dmg"
} else if cfg!(all(windows, target_arch = "x86_64")) {
    "Valor-Setup.exe"
} else {
    ""
};

#[derive(Clone)]
struct Package {
    url: String,
    size: u64,
    hash: String,
}

struct Release {
    tag: String,
    notes: String,
    newer: bool,
    package: Option<Package>,
}

fn version(s: &str) -> Option<[u32; 3]> {
    let mut parts = s.split('.');
    let mut v = [0; 3];
    for n in &mut v {
        let p = parts.next()?;
        if !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *n = p.parse().ok()?;
    }
    parts.next().is_none().then_some(v)
}

fn parse(data: &serde_json::Value, current: &str, name: &str) -> Option<Release> {
    if data["draft"] != false || data["prerelease"] != false {
        return None;
    }
    let tag = data["tag_name"].as_str()?;
    let remote = version(tag.strip_prefix('v')?)?;
    let local = version(current)?;
    let url = format!("{RELEASES}/download/{tag}/{name}");
    let package = data["assets"].as_array()?.iter().find_map(|item| {
        if name.is_empty()
            || remote <= local
            || item["name"] != name
            || item["browser_download_url"] != url
            || item["state"] != "uploaded"
        {
            return None;
        }
        let size = item["size"].as_u64()?;
        let hash = item["digest"].as_str()?.strip_prefix("sha256:")?;
        if !(1..=512 * 1024 * 1024).contains(&size) || hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        Some(Package {
            url: url.clone(),
            size,
            hash: hash.to_ascii_lowercase(),
        })
    });
    Some(Release {
        tag: tag.to_owned(),
        newer: remote > local,
        package,
        notes: data["body"].as_str().unwrap_or("").trim().to_owned(),
    })
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(concat!("Valor/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
                .build(),
        )
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(1800)))
        .build()
        .into()
}

fn latest(current: &str) -> Result<Release, String> {
    let data = agent()
        .get(API)
        .call()
        .map_err(|_| "Could not reach GitHub. Try again later.")?
        .body_mut()
        .with_config()
        .limit(2_000_000)
        .read_to_vec()
        .map_err(|_| "Could not read the release details.")?;
    serde_json::from_slice(&data)
        .ok()
        .and_then(|data| parse(&data, current, INSTALLER))
        .ok_or_else(|| "Could not validate the release details.".into())
}

impl Package {
    fn destination(&self) -> Result<PathBuf, String> {
        let base = directories::ProjectDirs::from("com", "Valor", "Valor").ok_or("No user cache directory.")?;
        Ok(base.cache_dir().join("updates").join(&self.hash).join(INSTALLER))
    }

    fn verified(&self, path: &Path) -> bool {
        let Ok(mut file) = File::open(path) else {
            return false;
        };
        if !file.metadata().is_ok_and(|m| m.is_file() && m.len() == self.size) {
            return false;
        }
        let mut hash = digest::Context::new(&SHA256);
        let mut buf = [0; 65536];
        loop {
            match file.read(&mut buf) {
                Ok(0) => return hex::encode(hash.finish()) == self.hash,
                Ok(n) => hash.update(&buf[..n]),
                Err(_) => return false,
            }
        }
    }

    fn save(&self, mut input: impl Read, path: &Path, mut progress: impl FnMut(u64) -> bool) -> Result<(), String> {
        let dir = path.parent().ok_or("Missing download directory.")?;
        std::fs::create_dir_all(dir).map_err(|_| "Could not create the update folder.")?;
        let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|_| "Could not create the download.")?;
        let mut buf = [0; 65536];
        let mut total = 0;
        loop {
            let n = input
                .read(&mut buf)
                .map_err(|_| "Download interrupted. Please retry.")?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > self.size {
                return Err("Unexpected installer size.".into());
            }
            temp.write_all(&buf[..n])
                .map_err(|_| "Could not save the installer. Check free space.")?;
            if !progress(total) {
                return Err("Download cancelled.".into());
            }
        }
        if !self.verified(temp.path()) {
            return Err("Incomplete or invalid installer. Please retry.".into());
        }
        temp.persist(path)
            .map_err(|_| "Could not save the verified installer.")?;
        Ok(())
    }
}

enum Event {
    Checked(Release, bool),
    Progress(u64),
    Ready,
    Failed(String),
}

#[derive(Default)]
pub(super) struct Updater {
    started: bool,
    release: Option<Release>,
    job: Option<mpsc::Receiver<Event>>,
    received: u64,
    ready: bool,
    error: Option<String>,
}

impl Updater {
    fn start(&mut self, ctx: &Context, package: Option<Package>) {
        self.started = true;
        self.error = None;
        self.ready = false;
        self.received = 0;
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        ctx.request_repaint();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let run = || -> Result<Event, String> {
                let Some(asset) = package else {
                    let release = latest(CURRENT)?;
                    let ready = release
                        .package
                        .as_ref()
                        .is_some_and(|p| p.destination().is_ok_and(|path| p.verified(&path)));
                    return Ok(Event::Checked(release, ready));
                };
                let path = asset.destination()?;
                let mut response = agent()
                    .get(&asset.url)
                    .call()
                    .map_err(|_| "Could not download the installer from GitHub.")?;
                asset.save(response.body_mut().as_reader(), &path, |n| {
                    ctx.request_repaint_after(Duration::from_millis(80));
                    tx.send(Event::Progress(n)).is_ok()
                })?;
                Ok(Event::Ready)
            };
            let _ = tx.send(run().unwrap_or_else(Event::Failed));
            ctx.request_repaint();
        });
    }

    fn poll(&mut self, state: &mut ShellState) {
        while let Some(rx) = &self.job {
            let event = match rx.try_recv() {
                Ok(e) => e,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => Event::Failed("Update check stopped. Please retry.".into()),
            };
            match event {
                Event::Progress(n) => {
                    self.received = n;
                    continue;
                }
                Event::Checked(r, ready) => {
                    self.ready = ready;
                    if r.newer && !state.update_open && state.settings.auto_update_enabled {
                        state.notify(
                            "Update available",
                            format!("Valor {} · View notes and download →", r.tag),
                        );
                    }
                    self.release = Some(r);
                }
                Event::Ready => {
                    self.ready = true;
                    if !state.update_open {
                        state.notify("Update available", "Download verified · Open installer →");
                    }
                }
                Event::Failed(e) => self.error = Some(e),
            }
            self.job = None;
        }
        self.refresh_label(state);
    }

    fn refresh_label(&self, state: &mut ShellState) {
        state.update_label = self
            .release
            .as_ref()
            .filter(|r| r.newer || self.ready || self.job.is_some())
            .map(|r| {
                let status = if self.ready {
                    "ready to install"
                } else if self.job.is_some() {
                    "downloading"
                } else {
                    "available"
                };
                format!("Valor {} {status}", r.tag)
            });
    }

    pub(super) fn show(&mut self, ctx: &Context, state: &mut ShellState) -> bool {
        if self.job.is_some() {
            self.poll(state);
            if self.job.is_none() {
                ctx.request_repaint();
            }
        }
        if std::mem::take(&mut state.update_check_requested) && self.job.is_none() {
            self.release = None;
            self.start(ctx, None);
        }
        if !self.started && (state.settings.auto_update_enabled || state.update_open) {
            self.start(ctx, None);
        }
        if !state.update_open {
            return false;
        }
        state.notices.retain(|(title, _, _)| *title != "Update available");
        let mut close = false;
        let mut install = false;
        let mut check = false;
        let mut download = None;
        let id = egui::Id::unique("valor_release_details");
        let area = egui::Modal::default_area(id).order(egui::Order::Tooltip);
        let dialog = stream_ui::dialog(id).area(area);
        let modal = dialog.show(ctx, |ui| {
            ui.set_width(stream_ui::width(ctx, 490.));
            ui.spacing_mut().item_spacing.y = 10.;
            let busy = self.job.is_some();
            let title = match &self.release {
                Some(_) if self.ready => "Ready to install",
                Some(_) if busy => "Downloading update",
                Some(r) if r.newer => "Update available",
                Some(_) => "You're up to date",
                None if busy => "Checking for updates…",
                None => "Software updates",
            };
            close = stream_ui::header(ui, title, false);
            ui.label(format!("Installed version   v{CURRENT}"));
            if let Some(r) = &self.release {
                ui.separator();
                release_notes(ui, r);
                ui.separator();
                if let Some(asset) = &r.package {
                    if busy {
                        let fraction = self.received as f32 / asset.size as f32;
                        ui.add(egui::ProgressBar::new(fraction).show_percentage());
                        ui.label(format!(
                            "{:.1} of {:.1} MB",
                            self.received as f64 / 1e6,
                            asset.size as f64 / 1e6
                        ));
                    } else if self.ready {
                        ui.label(if cfg!(target_os = "macos") {
                            "Verified. Open the disk image, quit Valor and drag Valor into Applications."
                        } else {
                            "Verified. Valor will quit when the installer starts."
                        });
                    }
                } else if r.newer {
                    ui.label("No verified installer for this device. See GitHub for download options.");
                }
            }
            if let Some(error) = &self.error {
                ui.colored_label(egui::Color32::LIGHT_RED, error);
            }
            ui.horizontal_wrapped(|ui| {
                if let Some(asset) = self.release.as_ref().and_then(|r| r.package.as_ref()) {
                    if busy {
                        if ui.button("Cancel download").clicked() {
                            self.job = None;
                        }
                    } else if self.ready {
                        let label = if cfg!(target_os = "macos") {
                            "Open installer"
                        } else {
                            "Quit and install"
                        };
                        install = ui.add(stream_ui::button(label, true, 150.)).clicked();
                    } else {
                        let label = format!("Download · {:.1} MB", asset.size as f64 / 1e6);
                        if ui.add(stream_ui::button(&label, true, 170.)).clicked() {
                            download = Some(asset.clone());
                        }
                    }
                }
                if !busy && !self.ready {
                    check = ui.button("Check again").clicked();
                }
                let page = self
                    .release
                    .as_ref()
                    .map_or_else(|| format!("{RELEASES}/latest"), |r| format!("{RELEASES}/tag/{}", r.tag));
                ui.hyperlink_to("GitHub release ↗", page);
            });
        });
        if close || modal.should_close() {
            state.update_open = false;
        }
        if check {
            self.release = None;
            self.start(ctx, None);
        }
        if download.is_some() {
            self.start(ctx, download);
        }
        if install {
            if let Some(asset) = self.release.as_ref().and_then(|r| r.package.as_ref()) {
                match open_installer(asset) {
                    Ok(quit) => return quit,
                    Err(e) => {
                        self.ready = false;
                        self.error = Some(e);
                    }
                }
            }
        }
        self.refresh_label(state);
        false
    }
}

fn release_notes(ui: &mut egui::Ui, r: &Release) {
    ui.label(
        RichText::new(format!("What's new in Valor {}", r.tag))
            .size(17.)
            .strong(),
    );
    let height = (ui.ctx().content_rect().height() - 335.).clamp(65., 270.);
    egui::ScrollArea::vertical()
        .id_salt(("update_notes", &r.tag))
        .max_height(height)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.;
            for line in r
                .notes
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with("# Valor v"))
            {
                let text = line.trim_start_matches('#').trim().replace("**", "").replace('`', "");
                if line.starts_with('#') {
                    ui.strong(text);
                } else {
                    ui.label(text);
                }
            }
            if r.notes.is_empty() {
                ui.label("See GitHub for the full release details.");
            }
        });
}

fn open_installer(asset: &Package) -> Result<bool, String> {
    let path = asset.destination()?;
    if !asset.verified(&path) {
        return Err("Installer changed or missing. Please download again.".into());
    }
    #[cfg(target_os = "macos")]
    if std::process::Command::new("/usr/bin/open")
        .arg(&path)
        .status()
        .is_ok_and(|s| s.success())
    {
        return Ok(false);
    }
    #[cfg(windows)]
    if std::process::Command::new(&path).spawn().is_ok() {
        return Ok(true);
    }
    Err("Could not open the installer. Try the GitHub release page.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(name: &str) -> serde_json::Value {
        serde_json::json!({
            "tag_name":"v1.1.5","body":"# Valor v1.1.5\n## Remote playback\n- Smoother skips",
            "draft":false,"prerelease":false,
            "assets":[{"state":"uploaded","name":name,"size":4,
                "browser_download_url":format!("{RELEASES}/download/v1.1.5/{name}"),
                "digest":format!("sha256:{}",hex::encode(digest::digest(&SHA256,b"test")))}]
        })
    }

    #[test]
    fn checks_platform_version_and_origin() {
        let name = "Valor-Setup.exe";
        let mut data = fixture(name);
        assert!(parse(&data, "1.1.4", name).unwrap().newer);
        assert!(!parse(&data, "1.1.5", name).unwrap().newer);
        assert!(parse(&data, "1.1.6", name).unwrap().package.is_none());
        assert!(parse(&data, "1.1.4", "Valor.dmg").unwrap().package.is_none());
        data["assets"][0]["browser_download_url"] = "https://example.org/Valor-Setup.exe".into();
        assert!(parse(&data, "1.1.4", name).unwrap().package.is_none());
        data["tag_name"] = "v999.1.1-beta".into();
        assert!(parse(&data, "1.1.4", name).is_none());
    }

    #[test]
    fn download_is_atomic_and_verified_again_before_install() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("installer");
        let p = parse(&fixture("Valor.dmg"), "1.1.4", "Valor.dmg")
            .unwrap()
            .package
            .unwrap();
        for data in ["bad", "fail", "oversized"] {
            assert!(p.save(data.as_bytes(), &path, |_| true).is_err());
            assert!(!path.exists());
        }
        assert!(p.save(&b"test"[..], &path, |_| false).is_err());
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
        p.save(&b"test"[..], &path, |_| true).unwrap();
        assert!(p.verified(&path));
        std::fs::write(&path, b"edit").unwrap();
        assert!(!p.verified(&path));
    }

    #[test]
    fn notification_opens_modal_and_background_download_stays_accessible() {
        use valor_ui::{icons::IconRegistry, shell::ShellRenderer, shell_tokens::ShellTokens};
        let ctx = Context::default();
        let tokens = ShellTokens::default();
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        let mut state = ShellState::new();
        state.settings.auto_update_enabled = true;
        let (tx, rx) = mpsc::channel();
        let mut updater = Updater {
            started: true,
            job: Some(rx),
            ..Default::default()
        };
        tx.send(Event::Checked(
            parse(&fixture("Valor.dmg"), "1.1.4", "Valor.dmg").unwrap(),
            false,
        ))
        .unwrap();
        let mut pos = egui::Pos2::ZERO;
        for frame in 0..10 {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 600.))),
                ..Default::default()
            };
            input.events.push(egui::Event::PointerMoved(pos));
            if frame == 5 || frame == 6 {
                input.events.push(egui::Event::PointerButton {
                    pos,
                    pressed: frame == 5,
                    button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                });
            }
            let mut out = ctx.run_ui(input, |ui| {
                renderer.show_notices(ui, &mut state);
                assert!(!updater.show(ui.ctx(), &mut state));
            });
            out.textures_delta.clear();
            if frame == 3 {
                pos = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == "Update available" => {
                            Some(t.pos + t.galley.size() * 0.5)
                        }
                        _ => None,
                    })
                    .unwrap();
            }
            if frame == 9 {
                assert!(state.update_open);
                assert!(out
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains("Download ·"))));
            }
        }
        state.update_open = false;
        state.settings.auto_update_enabled = false;
        let (tx, rx) = mpsc::channel();
        updater.job = Some(rx);
        tx.send(Event::Progress(2)).unwrap();
        updater.poll(&mut state);
        assert_eq!(updater.received, 2);
        tx.send(Event::Ready).unwrap();
        updater.poll(&mut state);
        assert!(updater.ready);
        assert!(state.update_label.unwrap().contains("ready to install"));
        assert!(state.notices[0].1.contains("Open installer"));
    }

    #[test]
    fn update_dialog_shows_notes_download_and_installer() {
        let ctx = Context::default();
        let mut state = ShellState::new();
        state.settings.auto_update_enabled = false;
        state.update_open = true;
        let mut updater = Updater {
            started: true,
            release: parse(&fixture("Valor.dmg"), "1.1.4", "Valor.dmg"),
            ..Default::default()
        };
        for ready in [false, true] {
            updater.ready = ready;
            for frame in 0..4 {
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(540., 440.));
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ui| {
                        assert!(!updater.show(ui.ctx(), &mut state));
                    },
                );
                out.textures_delta.clear();
                if frame == 3 {
                    for label in [
                        "Remote playback",
                        if ready {
                            if cfg!(target_os = "macos") {
                                "Open installer"
                            } else {
                                "Quit and install"
                            }
                        } else {
                            "Download ·"
                        },
                    ] {
                        assert!(out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t)
                            if t.galley.text().contains(label) && screen.contains_rect(egui::Rect::from_min_size(t.pos,t.galley.size())))),"{label}");
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "Downloads the current GitHub release to a temporary folder"]
    fn live_installer_download() {
        let r = latest("1.1.4").unwrap();
        let p = r.package.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(INSTALLER);
        let mut response = agent().get(&p.url).call().unwrap();
        p.save(response.body_mut().as_reader(), &path, |_| true).unwrap();
        assert!(p.verified(&path));
        println!("Verified {} {} ({} bytes)", r.tag, INSTALLER, p.size);
    }
}
