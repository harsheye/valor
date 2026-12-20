use super::*;
use valor_player::remote_zip::{self, Source, Stream};
type Outcome = Result<Source, &'static str>;
#[derive(Default)]
pub(super) struct Network {
    pending: Option<mpsc::Receiver<Outcome>>,
    result: Option<Outcome>,
    pub(super) stream: Option<Stream>,
    input: String,
    remember: bool,
    entries: Vec<remote_zip::Entry>,
    saved: HashMap<String, Arc<String>>,
    remembered: std::collections::HashSet<String>,
    opening: bool,
    resume: Option<(String, f64)>,
}
impl Network {
    fn run(&mut self, f: impl FnOnce() -> Outcome + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.result = None;
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
    }
    pub(super) fn open(&mut self, input: String) {
        self.resume = None;
        self.submit(input);
    }
    pub(super) fn submit(&mut self, input: String) {
        self.remember = self.remembered.contains(&input);
        self.input = input.clone();
        self.entries.clear();
        self.opening = false;
        self.run(move || remote_zip::detect(input))
    }
    pub(super) fn cancel_resume(&mut self) {
        self.resume = None;
    }
    pub(super) fn busy(&self) -> bool {
        self.pending.is_some() || self.result.is_some()
    }
}

fn proxy_name(name: &str) -> String {
    name.rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect()
}
type Item = valor_ui::shell_state::ServerMediaItem;
const CATALOG: &str = "zip_library_v1";
fn identify(name: &str) -> valor_library::parser::ParsedFilename {
    valor_library::parser::parse_media_filename(name.rsplit(['/', '\\']).next().unwrap_or(name))
}
fn item(name: &str, size: u64, url: String) -> Item {
    let parsed = identify(name);
    let mut r = Item::default();
    let series = parsed.episode.is_some();
    r.title = parsed.title.trim_matches(['.', ' ', '·']).to_owned();
    r.series_name = series.then(|| r.title.clone());
    r.season_number = parsed.season;
    r.episode_number = parsed.episode;
    r.year = parsed.year;
    r.kind = if series { "episode" } else { "movie" }.into();
    r.server_kind = "network-zip".into();
    r.server_name = "Network streams".into();
    let hash = |value: &str| {
        hex::encode(ring::digest::digest(
            &ring::digest::SHA256,
            value.as_bytes(),
        ))
    };
    r.server_id = format!("zip-{}", hash(&r.title.to_lowercase()));
    r.fingerprint = format!("zip-{}", hash(&format!("{}|{}", name, size)));
    r.id = r.fingerprint.clone();
    r.file_name = Some(name.rsplit(['/', '\\']).next().unwrap_or(name).to_owned());
    r.stream_url = url;
    r.size_bytes = size;
    r
}
impl ValorShellApp {
    pub(super) fn restore_archives(&mut self) {
        let Ok(Some(json)) = self.db.get_kv(CATALOG) else {
            return;
        };
        let Ok((rows, links)) = serde_json::from_str::<(Vec<Item>, HashMap<String, String>)>(&json)
        else {
            return;
        };
        self.network.remembered = links.values().cloned().collect();
        self.network.saved = links.into_iter().map(|(k, v)| (k, Arc::new(v))).collect();
        self.state
            .all_remote_items
            .retain(|r| r.server_kind != "network-zip");
        for mut r in rows {
            if let Some(pos) = self.positions.get(&r.fingerprint) {
                r.duration_secs = pos.duration_secs;
            }
            self.state.set_server_connected(&r.server_id, true);
            self.state.all_remote_items.push(r);
        }
        self.state.bump_data_revision();
    }
    fn register_archives(&mut self) {
        let net = &mut self.network;
        let Some(stream) = net.stream.as_ref() else {
            return;
        };
        let input = Arc::new(net.input.clone());
        let mut persistent = vec![];
        for (e, url) in net.entries.iter().filter(|e| e.supported).zip(&stream.urls) {
            let mut r = item(&e.name, e.size, url.clone());
            if let Some(pos) = self.positions.get(&r.fingerprint) {
                r.duration_secs = pos.duration_secs;
            }
            self.state.set_server_connected(&r.server_id, true);
            self.state
                .all_remote_items
                .retain(|old| old.fingerprint != r.fingerprint);
            net.saved.insert(r.fingerprint.clone(), input.clone());
            persistent.push(r.fingerprint.clone());
            self.state.all_remote_items.push(r);
        }
        let rows: Vec<_> = self
            .state
            .all_remote_items
            .iter()
            .filter(|r| r.server_kind == "network-zip")
            .cloned()
            .map(|mut r| {
                r.stream_url = format!("http://127.0.0.1:0/valor-zip/{}", r.id);
                r
            })
            .collect();
        let mut remembered = self
            .db
            .get_kv(CATALOG)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str::<(Vec<Item>, HashMap<String, String>)>(&s).ok())
            .map(|x| x.1)
            .unwrap_or_default();
        for id in persistent {
            if net.remember {
                remembered.insert(id, net.input.clone());
            } else {
                remembered.remove(&id);
            }
        }
        net.remembered = remembered.values().cloned().collect();
        if let Ok(json) = serde_json::to_string(&(rows, remembered)) {
            let _ = self.db.set_kv(CATALOG, &json);
        }
        self.state.bump_data_revision();
    }
    pub(super) fn resume_archive(&mut self, path: &std::path::Path, secs: f64) -> bool {
        let Some(url) = path
            .to_str()
            .filter(|s| s.starts_with("http://127.0.0.1:") && s.contains("/valor-zip/"))
        else {
            return false;
        };
        self.opening_media = None;
        let basename = url.rsplit('/').next().unwrap_or_default();
        let mut candidates = self.state.all_remote_items.iter().filter(|r| {
            r.server_kind == "network-zip"
                && (r.matches_stream(url)
                    || r.file_name
                        .as_deref()
                        .is_some_and(|name| proxy_name(name) == basename))
        });
        let first = candidates.next();
        let matched = self
            .state
            .all_remote_items
            .iter()
            .find(|r| r.server_kind == "network-zip" && r.matches_stream(url))
            .or_else(|| first.filter(|_| candidates.next().is_none()));
        let target = matched
            .map_or(basename, |r| r.fingerprint.as_str())
            .to_owned();
        let seconds = if secs > 0. {
            secs
        } else {
            self.positions
                .get(&target)
                .filter(|p| !p.completed)
                .map_or(0., |p| p.position_secs)
        };
        self.network.resume = Some((target.clone(), seconds));
        if let Some(input) = self.network.saved.get(&target).cloned() {
            self.network.submit(input.as_ref().clone());
        } else {
            self.stream_bar = Some(clipboard::StreamBar::for_resume());
        }
        true
    }

}
impl ValorShellApp {
    pub(super) fn poll_network(&mut self, ctx: &egui::Context) {
        let net = &mut self.network;
        if let Some(rx) = &net.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(60))
                }
                r => {
                    net.pending = None;
                    net.result = Some(r.unwrap_or(Err("Unable to inspect this stream.")));
                }
            }
        }
        if net.resume.is_some()
            && matches!(net.result, Some(Ok(Source::List(_) | Source::Direct(_))))
        {
            let target = &net.resume.as_ref().unwrap().0;
            if let Some(Ok(Source::List(a))) = net.result.take() {
                let mut matches = a.entries.iter().enumerate().filter(|(_, e)| {
                    e.supported
                        && (item(&e.name, e.size, String::new()).fingerprint == *target
                            || proxy_name(&e.name) == *target)
                });
                if let Some((i, _)) = matches.next().filter(|_| matches.next().is_none()) {
                    net.entries = a.entries.clone();
                    net.opening = true;
                    net.run(move || a.select(i));
                    ctx.request_repaint();
                } else {
                    net.resume = None;
                    net.result = Some(Ok(Source::List(a)));
                }
            } else {
                net.result = Some(Err("Paste the original ZIP links to resume this episode."));
            }
        }
        if !net.busy() {
            return;
        }
        if matches!(net.result, Some(Ok(Source::Direct(_) | Source::Play(_)))) {
            let url = match net.result.take().unwrap().unwrap() {
                Source::Direct(url) => {
                    net.stream = None;
                    url
                }
                Source::Play(stream) => {
                    let url = stream.url.clone();
                    net.stream = Some(stream);
                    url
                }
                _ => unreachable!(),
            };
            self.register_archives();
            self.player_error = None;
            self.playback_started_at = chrono::Utc::now();
            self.begin_opening(valor_player::clean_remote_media_title(
                &valor_player::display_name_from_url(&url),
            ));
            if self.network.stream.is_none() {
                self.maybe_resolve_remote_name(&url);
            }
            let _ = self.player.send(PlayerCommand::Open {
                start_position_secs: self
                    .network
                    .resume
                    .take()
                    .map(|(_, secs)| secs)
                    .unwrap_or_else(|| self.resume_secs_for(std::path::Path::new(&url))),
                paths: self.network.stream.as_ref().map_or_else(
                    || vec![PathBuf::from(url)],
                    |s| s.urls.iter().map(PathBuf::from).collect(),
                ),
                start_index: self.network.stream.as_ref().map_or(0, |s| s.index),
                origin: valor_player::OpenOrigin::default(),
                server_started: false,
            });
            return;
        }
        let mut cancel = false;
        let mut pick = None;
        let mut edit = false;
        let accent = egui::Color32::from_rgb(244, 48, 64);
        let modal = egui::Modal::new(egui::Id::unique("network_contents"))
            .frame(
                egui::Frame::new()
                    .fill(self.tokens.chrome_bg)
                    .stroke(egui::Stroke::new(1., self.tokens.divider))
                    .inner_margin(20)
                    .corner_radius(14),
            )
            .show(ctx, |ui| {
                let listing = matches!(net.result, Some(Ok(Source::List(_))));
                ui.set_width(if listing { 550. } else { 360. });
                let text = egui::RichText::new;
                ui.horizontal(|ui| {
                    ui.label(text("NETWORK STREAM").size(11.).strong().color(accent));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui
                            .add(
                                egui::Button::new("Close")
                                    .corner_radius(14)
                                    .min_size(egui::vec2(64., 28.)),
                            )
                            .clicked();
                    });
                });
                ui.add_space(12.);
                match &net.result {
                    None => {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(29.).color(accent));
                            ui.add_space(8.);
                            ui.vertical(|ui| {
                                ui.label(
                                    text(if net.opening {
                                        "Preparing playback"
                                    } else {
                                        "Checking links"
                                    })
                                    .size(19.)
                                    .strong(),
                                );
                                ui.weak(if net.opening {
                                    "Reading the selected video…"
                                } else {
                                    "Looking for playable videos…"
                                });
                            });
                        });
                        ui.add_space(14.);
                    }
                    Some(Err(e)) => {
                        ui.heading("Stream unavailable");
                        ui.label(*e);
                        ui.add_space(12.);
                        edit = ui.button("Edit links").clicked();
                    }
                    Some(Ok(Source::List(a))) => {
                        let parts = a.entries.iter().map(|e| e.part).max().unwrap_or(0) + 1;
                        let first = identify(&a.entries[0].name);
                        ui.label(text(&first.title).strong().size(24.));
                        ui.horizontal(|ui| {
                            ui.weak(format!(
                                "{} videos   ·   {} ZIP {} ",
                                a.entries.len(),
                                parts,
                                if parts == 1 { "part" } else { "parts" }
                            ));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    edit = ui
                                        .add(
                                            egui::Button::new("+ Add part")
                                                .corner_radius(15)
                                                .min_size(egui::vec2(108., 32.)),
                                        )
                                        .clicked();
                                },
                            );
                        });
                        ui.add_space(10.);
                        egui::ScrollArea::vertical()
                            .max_height(ctx.viewport_rect().height() * 0.52)
                            .show_rows(ui, 56., a.entries.len(), |ui, range| {
                                for i in range {
                                    let e = &a.entries[i];
                                    let info = identify(&e.name);
                                    let mut label = if let Some(n) = info.episode {
                                        format!(
                                            "Season {}    ·    Episode {n:02}",
                                            info.season.unwrap_or(1)
                                        )
                                    } else {
                                        info.title
                                    };
                                    if let Some(progress) = self
                                        .positions
                                        .get(&item(&e.name, e.size, String::new()).fingerprint)
                                    {
                                        if progress.completed {
                                            label.push_str("     •     Watched")
                                        } else if progress.position_secs > 0. {
                                            label.push_str(&format!(
                                                "     •     Resume at {}:{:02}",
                                                progress.position_secs as u64 / 60,
                                                progress.position_secs as u64 % 60
                                            ));
                                        }
                                    }
                                    let (rect, response) = ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), 54.),
                                        if e.supported {
                                            egui::Sense::click()
                                        } else {
                                            egui::Sense::hover()
                                        },
                                    );
                                    let paint = ui.painter_at(rect);
                                    paint.rect_filled(
                                        rect,
                                        9,
                                        egui::Color32::from_gray(if response.hovered() {
                                            48
                                        } else {
                                            30
                                        }),
                                    );
                                    let center = rect.left_center() + egui::vec2(26., 0.);
                                    paint.circle_filled(
                                        center,
                                        15.,
                                        if e.supported {
                                            accent
                                        } else {
                                            egui::Color32::GRAY
                                        },
                                    );
                                    paint.add(egui::Shape::convex_polygon(
                                        vec![
                                            center + egui::vec2(-3., -6.),
                                            center + egui::vec2(-3., 6.),
                                            center + egui::vec2(6., 0.),
                                        ],
                                        egui::Color32::WHITE,
                                        egui::Stroke::NONE,
                                    ));
                                    let line = |y, txt: String, font, color| {
                                        paint.text(
                                            rect.left_center() + egui::vec2(54., y),
                                            egui::Align2::LEFT_CENTER,
                                            txt,
                                            egui::FontId::proportional(font),
                                            color,
                                        )
                                    };
                                    line(-9., label, 16., egui::Color32::WHITE);
                                    line(
                                        10.,
                                        if e.supported {
                                            format!(
                                                "Part {}    ·    {:.2} GB    ·    {}",
                                                e.part + 1,
                                                e.size as f64 / 1e9,
                                                info.resolution.unwrap_or_default()
                                            )
                                        } else {
                                            "Unsupported compression or encryption".into()
                                        },
                                        12.,
                                        egui::Color32::from_gray(177),
                                    );
                                    if response.on_hover_text(&e.name).clicked() {
                                        pick = Some(i)
                                    }
                                }
                            });
                        ui.add_space(12.);
                        ui.checkbox(&mut net.remember, "Remember links on this device");
                        if net.remember {
                            ui.weak("Links and access tokens are saved in the local database.");
                        }
                    }
                    _ => {}
                }
            });
        if edit {
            self.stream_bar = Some(clipboard::StreamBar::with_parts(&net.input));
            cancel = true;
        }
        if cancel || modal.should_close() {
            if !edit {
                net.resume = None;
            }
            net.pending = None;
            net.result = None;
        } else if let Some(i) = pick {
            if let Some(Ok(Source::List(a))) = net.result.take() {
                net.entries = a.entries.clone();
                net.opening = true;
                net.run(move || a.select(i));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zip_catalog_drives_library_and_player() {
        let mut state = valor_ui::shell_state::ShellState::default();
        for n in 1..=12 {
            let name=format!("Our.Sticky.Love.S01E{n:02}.Episode.{n}.2160p.NF.WEB-DL.MULTi.DDP5.1.Atmos.DV.HDR.H.265-4kHdHub.Com.mkv");
            let r = item(
                &name,
                123,
                format!("http://127.0.0.1:1234/valor-zip/secret/{n}/{name}"),
            );
            assert_eq!(r.title, "Our Sticky Love");
            assert_eq!(r.episode_number, Some(n));
            assert_eq!(
                r.fingerprint,
                item(&name, 123, "http://another".into()).fingerprint
            );
            state.set_server_connected(&r.server_id, true);
            state.all_remote_items.push(r);
        }
        state.ensure_library_models(&[], &Default::default());
        assert_eq!(state.library_cache.series.len(), 1);
        assert_eq!(state.library_cache.series[0].episodes.len(), 12);
        let path = std::path::Path::new(&state.all_remote_items[4].stream_url);
        let data = valor_ui::series_provider::build_series_data(
            Some(path),
            &[],
            &state.all_remote_items,
            &Default::default(),
            &[],
            &Default::default(),
        )
        .unwrap();
        assert!(data.has_episodes());
        assert_eq!(data.seasons[0].episodes.len(), 12);
    }
}
