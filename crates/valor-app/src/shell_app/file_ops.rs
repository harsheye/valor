use super::ValorShellApp;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Instant,
};
use valor_core::path_utils::path_is_within;

type Job = (PathBuf, Option<PathBuf>);
#[derive(Default)]
pub(super) struct Report {
    done: Vec<Job>,
    errors: Vec<String>,
}

fn execute(jobs: Vec<Job>) -> Report {
    let mut report = Report::default();
    for (src, dest) in jobs {
        match change(&src, dest.as_deref()) {
            Ok(()) => report.done.push((src, dest)),
            Err(e) => report.errors.push(format!("{} — {e}", src.display())),
        }
    }
    report
}

fn import(paths: Vec<PathBuf>, folder: &Path) -> Report {
    let mut report = Report::default();
    for src in paths {
        let Some(name) = src.file_name() else {
            report.errors.push("Missing file name".into());
            continue;
        };
        let dest = folder.join(name);
        if !src.is_absolute()
            || !src.symlink_metadata().is_ok_and(|m| m.is_file())
            || !valor_library::scanner::is_media_file(&src)
        {
            report
                .errors
                .push(format!("{} — drop a regular media file", src.display()));
            continue;
        }
        match copy_exclusive(&src, &dest) {
            Ok(()) => {
                if dest
                    .metadata()
                    .is_ok_and(|m| !valor_library::scanner::passes_size_floor(&dest, m.len()))
                {
                    report.errors.push(format!(
                        "{} was copied but is below the library size limit.",
                        dest.display()
                    ));
                }
                report.done.push((src, Some(dest)));
            }
            Err(e) => report.errors.push(format!("{} — {e}", dest.display())),
        }
    }
    report
}

pub(super) enum Dialog {
    Destination(Vec<PathBuf>),
    Copying(PathBuf, usize, mpsc::Receiver<Report>),
    Rename(PathBuf, String, bool),
    Delete(Vec<PathBuf>),
    Busy(usize, bool, mpsc::Receiver<Report>),
    Error(String),
}

impl Dialog {
    pub(super) fn rename(path: PathBuf) -> Self {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        Self::Rename(path, name, true)
    }
}

fn trash_confirmation(
    ui: &mut egui::Ui,
    icons: &valor_ui::icons::IconRegistry,
    paths: &[PathBuf],
) -> (bool, bool) {
    use egui::{vec2, Align, Button, Color32, Frame, Label, Layout, RichText, Stroke};
    let palette = valor_ui::ui_kit::palette(ui.ctx());
    let bin = if cfg!(windows) {
        "Recycle Bin"
    } else {
        "Trash"
    };
    let danger = Color32::from_rgb(255, 112, 116);
    let title = if paths.len() == 1 {
        format!("Move file to {bin}?")
    } else {
        format!("Move {} files to {bin}?", paths.len())
    };
    ui.set_width((ui.ctx().content_rect().width() - 80.).clamp(292., 400.));
    ui.spacing_mut().item_spacing.y = 0.;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.;
        let (badge, _) = ui.allocate_exact_size(vec2(38., 38.), egui::Sense::hover());
        ui.painter()
            .circle_filled(badge.center(), 19., danger.gamma_multiply(0.14));
        icons.paint_icon(ui, "trash", badge.shrink(9.), danger);
        ui.label(RichText::new(title).size(18.).strong().color(palette.text));
    });
    ui.add_space(14.);
    Frame::new()
        .fill(palette.bg)
        .stroke(Stroke::new(1., palette.line))
        .corner_radius(10)
        .inner_margin(12)
        .show(ui, |ui| {
            let width = ui.available_width();
            ui.set_min_width(width);
            egui::ScrollArea::vertical()
                .max_height(190.)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (index, path) in paths.iter().enumerate() {
                        if index > 0 {
                            ui.add_space(6.);
                            ui.separator();
                            ui.add_space(6.);
                        }
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        let folder = path.parent().unwrap_or(Path::new("")).display().to_string();
                        ui.add(
                            Label::new(RichText::new(name).size(14.).strong().color(palette.text))
                                .truncate(),
                        )
                        .on_hover_text(path.display().to_string());
                        ui.add_space(4.);
                        ui.add(
                            Label::new(RichText::new(&folder).size(12.).color(palette.text_2))
                                .truncate(),
                        )
                        .on_hover_text(folder);
                    }
                });
        });
    ui.add_space(12.);
    ui.label(
        RichText::new(format!(
            "You can restore {} from the {bin} before emptying it.",
            if paths.len() == 1 {
                "this file"
            } else {
                "these files"
            }
        ))
        .size(13.)
        .color(palette.text_2),
    );
    ui.add_space(20.);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 10.;
        let submit = ui
            .add_enabled(
                !paths.is_empty(),
                Button::new(
                    RichText::new(valor_ui::media_pages::TRASH_LABEL)
                        .strong()
                        .color(Color32::WHITE),
                )
                .min_size(vec2(if cfg!(windows) { 162. } else { 138. }, 37.))
                .fill(Color32::from_rgb(191, 43, 56))
                .stroke(Stroke::NONE)
                .corner_radius(9),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked();
        let cancel = ui
            .add(
                Button::new(RichText::new("Cancel").color(palette.text))
                    .min_size(vec2(90., 37.))
                    .fill(palette.card_hover)
                    .stroke(Stroke::new(1., palette.line))
                    .corner_radius(9),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked();
        (submit, cancel)
    })
    .inner
}

impl ValorShellApp {
    pub(super) fn import_files(&mut self, paths: Vec<PathBuf>, folder: Option<PathBuf>) {
        if paths.is_empty() || self.file_op.is_some() {
            return;
        }
        let Some(folder) = folder else {
            self.file_op = Some(if self.folders.is_empty() {
                Dialog::Error("Add a local library folder before importing files.".into())
            } else {
                Dialog::Destination(paths)
            });
            return;
        };
        if !folder.is_absolute()
            || !self
                .folders
                .iter()
                .any(|f| valor_core::path_utils::directory_in_root(&folder, f))
            || self.state.is_path_excluded(&folder)
            || folder
                .canonicalize()
                .is_ok_and(|p| self.state.is_path_excluded(&p))
        {
            self.file_op = Some(Dialog::Error(
                "Choose an available, non-excluded local library folder.".into(),
            ));
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.file_op = Some(Dialog::Copying(folder.clone(), paths.len(), rx));
        std::thread::spawn(move || {
            let _ = tx.send(import(paths, &folder));
        });
    }

    pub(super) fn move_files(&mut self, paths: Vec<PathBuf>, folder: Option<PathBuf>) {
        let Some(first) = paths.first() else { return };
        let Some(dir) = folder.or_else(|| {
            rfd::FileDialog::new()
                .set_title(format!("Move {} selected to folder", paths.len()))
                .set_directory(first.parent().unwrap_or(first))
                .pick_folder()
        }) else {
            return;
        };
        let jobs = paths
            .into_iter()
            .map(|path| {
                let dest = dir.join(path.file_name().unwrap_or_default());
                (path, Some(dest))
            })
            .collect();
        self.begin_change(jobs);
    }

    fn begin_change(&mut self, mut jobs: Vec<Job>) {
        let library: std::collections::HashSet<_> =
            self.items.iter().map(|i| Path::new(&i.file_path)).collect();
        let mut seen = std::collections::HashSet::new();
        jobs.retain(|(src, dest)| dest.as_ref() != Some(src) && seen.insert(src.clone()));
        if jobs.is_empty() {
            return;
        }
        if jobs
            .iter()
            .any(|(src, _)| !src.is_absolute() || !library.contains(src.as_path()))
        {
            self.file_op = Some(Dialog::Error(
                "Selection contains a file that is no longer in the library.".into(),
            ));
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.file_op = Some(Dialog::Busy(jobs.len(), jobs[0].1.is_some(), rx));
        std::thread::spawn(move || {
            let _ = tx.send(execute(jobs));
        });
    }

    pub(super) fn render_file_operation(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.file_op.take() else {
            return;
        };
        let mut destination = None;
        let mut submit = false;
        let mut cancel = false;
        let mut modal = egui::Modal::new(egui::Id::unique("file_action"));
        if matches!(dialog, Dialog::Delete(_)) {
            let palette = valor_ui::ui_kit::palette(ctx);
            modal = modal.backdrop_color(egui::Color32::from_black_alpha(165))
                .frame(egui::Frame::popup(&ctx.global_style()).fill(palette.card)
                    .stroke(egui::Stroke::new(1., palette.line)).corner_radius(18).inner_margin(22));
        }
        let modal = modal.show(ctx, |ui| {
            if !matches!(dialog, Dialog::Delete(_)) {
                ui.set_width(390.);
            }
            match &mut dialog {
                Dialog::Destination(paths) => {
                    ui.heading(format!("Copy {} selected to…", paths.len()));
                    egui::ScrollArea::vertical()
                        .max_height(300.)
                        .show(ui, |ui| {
                            for folder in &self.folders {
                                if ui.button(folder.display().to_string()).clicked() {
                                    destination = Some(folder.clone());
                                }
                            }
                        });
                }
                Dialog::Copying(folder, count, _) => {
                    ui.spinner();
                    ui.label(format!("Copying {count} selected to {}", folder.display()));
                    return;
                }
                Dialog::Rename(path, name, first) => {
                    ui.heading("Rename file");
                    ui.label(path.display().to_string());
                    let field = ui.text_edit_singleline(name);
                    if *first {
                        field.request_focus();
                        *first = false;
                    }
                    let valid = valid_name(name);
                    if !valid {
                        ui.label("Enter a file name without a folder path.");
                    }
                    submit = ui.add_enabled(valid, egui::Button::new("Rename")).clicked()
                        || (valid && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                }
                Dialog::Delete(paths) => {
                    (submit, cancel) = trash_confirmation(ui, &self.icons, paths);
                    return;
                }
                Dialog::Error(msg) => {
                    ui.heading("File operation report");
                    egui::ScrollArea::vertical()
                        .max_height(240.)
                        .show(ui, |ui| {
                            ui.label(msg.as_str());
                        });
                    cancel = ui.button("Close").clicked();
                    return;
                }
                Dialog::Busy(count, moving, _) => {
                    ui.spinner();
                    ui.label(format!(
                        "{} {} selected…",
                        if *moving { "Moving" } else { "Deleting" },
                        count
                    ));
                    return;
                }
            }
            cancel = ui.button("Cancel").clicked();
        });
        if let Dialog::Copying(folder, _, rx) = &dialog {
            match rx.try_recv() {
                Ok(report) => {
                    if !report.done.is_empty() {
                        if self.scanning.contains(folder) {
                            if let Some(root) = self.folders.iter().find(|r| folder.starts_with(r))
                            {
                                self.pending_scans.insert(root.clone());
                            }
                        } else {
                            self.start_scan(folder.clone());
                        }
                    }
                    let summary = format!("Copied {} to {}", report.done.len(), folder.display());
                    if report.errors.is_empty() {
                        self.state.status_toast = Some((summary, Instant::now()));
                    } else {
                        self.file_op = Some(Dialog::Error(format!(
                            "{summary}\n{}",
                            report.errors.join("\n")
                        )));
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    self.file_op = Some(dialog);
                }
                Err(_) => self.file_op = Some(Dialog::Error("Import stopped unexpectedly.".into())),
            }
            return;
        }
        if let Some(folder) = destination {
            if let Dialog::Destination(paths) = dialog {
                self.import_files(paths, Some(folder));
            }
            return;
        }
        if let Dialog::Busy(_, moving, rx) = &dialog {
            let mut report = match rx.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    self.file_op = Some(dialog);
                    return;
                }
                Err(_) => {
                    self.file_op = Some(Dialog::Error("File worker stopped unexpectedly.".into()));
                    return;
                }
            };
            for (src, dest) in &report.done {
                let indexed = dest.as_ref().filter(|p| {
                    self.folders.iter().any(|f| path_is_within(p, f))
                        && !self
                            .state
                            .excluded_paths
                            .iter()
                            .any(|f| path_is_within(p, f))
                });
                let title = indexed
                    .filter(|p| p.file_name() != src.file_name())
                    .map(|p| {
                        valor_library::parser::parse_media_filename(&p.to_string_lossy()).title
                    });
                if let Err(e) = self.db.apply_file_change(
                    &src.to_string_lossy(),
                    indexed.and_then(|p| p.to_str()),
                    title.as_deref(),
                ) {
                    report.errors.push(format!(
                        "{} changed on disk. Rescan the library. {e}",
                        src.display()
                    ));
                }
            }
            if !report.done.is_empty() {
                if let Err(e) = self.db.rebuild_folder_media_counts() {
                    report.errors.push(e.to_string());
                }
                self.state.selected_media.clear();
                self.state.pc_anchor = None;
                self.state.select_mode = false;
                self.refresh_library_data();
            }
            let summary = format!(
                "{} {} {}",
                report.done.len(),
                if report.done.len() == 1 {
                    "file"
                } else {
                    "files"
                },
                if *moving { "moved" } else { "deleted" }
            );
            if report.errors.is_empty() {
                self.state.status_toast = Some((summary, Instant::now()));
            } else {
                self.file_op = Some(Dialog::Error(format!(
                    "{summary}\n{}",
                    report.errors.join("\n")
                )));
            }
            return;
        }
        if cancel || modal.should_close() {
            return;
        }
        if submit {
            match dialog {
                Dialog::Rename(path, name, _) => {
                    let dest = path.with_file_name(name);
                    self.begin_change(vec![(path, Some(dest))]);
                }
                Dialog::Delete(paths) => {
                    self.begin_change(paths.into_iter().map(|p| (p, None)).collect())
                }
                _ => {}
            }
        } else {
            self.file_op = Some(dialog)
        }
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && !name.contains(['/', '\\', '\0', ':'])
        && Path::new(name).file_name() == Some(name.as_ref())
}

fn change(src: &Path, dest: Option<&Path>) -> Result<(), String> {
    if !src.symlink_metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Only regular files can be changed.".into());
    }
    let Some(dest) = dest else {
        return trash::delete(src).map_err(|e| e.to_string());
    };
    if dest.to_str().is_none() {
        return Err("Unsupported destination path.".into());
    }
    match rename_exclusive(src, dest) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            copy_move(src, dest).map_err(|e| e.to_string())
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(format!(
            "{} already exists. Choose another name or folder.",
            dest.display()
        )),
        Err(e) => Err(e.to_string()),
    }
}

fn copy_exclusive(src: &Path, dest: &Path) -> io::Result<()> {
    if dest.try_exists()? {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "File already exists",
        ));
    }
    let mut input = fs::File::open(src)?;
    let meta = input.metadata()?;
    let mut tmp = tempfile::NamedTempFile::new_in(dest.parent().unwrap())?;
    let bytes = io::copy(&mut input, &mut tmp)?;
    tmp.as_file().set_permissions(meta.permissions())?;
    tmp.as_file().sync_all()?;
    let now = src.symlink_metadata()?;
    if bytes != meta.len() || now.len() != bytes || now.modified()? != meta.modified()? {
        return Err(io::Error::other("Source changed during copy."));
    }
    tmp.persist_noclobber(dest).map_err(|e| e.error)?;
    Ok(())
}

fn copy_move(src: &Path, dest: &Path) -> io::Result<()> {
    copy_exclusive(src, dest)?;
    fs::remove_file(src).map_err(|e| {
        io::Error::other(format!(
            "Copied the file, but could not remove the original. {e}"
        ))
    })
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn rename_exclusive(src: &Path, dest: &Path) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let from = CString::new(src.as_os_str().as_bytes())?;
    let to = CString::new(dest.as_os_str().as_bytes())?;
    // Both nul-terminated strings remain alive throughout the syscall.
    #[cfg(target_os = "macos")]
    let result = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
    #[cfg(target_os = "linux")]
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
#[cfg(windows)]
fn rename_exclusive(src: &Path, dest: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{core::PCWSTR, Win32::Storage::FileSystem::MoveFileW};
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let (src, dest) = (wide(src), wide(dest));
    // MoveFileW fails if the destination exists.
    unsafe { MoveFileW(PCWSTR(src.as_ptr()), PCWSTR(dest.as_ptr())) }
        .map_err(|e| io::Error::from_raw_os_error(e.code().0 & 0xffff))
}
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn rename_exclusive(src: &Path, dest: &Path) -> io::Result<()> {
    fs::hard_link(src, dest)?;
    fs::remove_file(src)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trash_confirmation_separates_cancel_and_submit() {
        use egui::{vec2, Event, PointerButton, Pos2, RawInput, Rect};
        let ctx = egui::Context::default();
        let icons = valor_ui::icons::IconRegistry::new();
        let paths = [PathBuf::from(
            "/Users/Example/Downloads/Screen Recording.mp4",
        )];
        let mut frame = |click: Option<(Pos2, bool)>| {
            let mut choice = (false, false);
            let events = click
                .map(|(pos, pressed)| {
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            pressed,
                            button: PointerButton::Primary,
                            modifiers: Default::default(),
                        },
                    ]
                })
                .unwrap_or_default();
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 600.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::Modal::new(egui::Id::unique("test_trash")).show(ui.ctx(), |ui| {
                        choice = trash_confirmation(ui, &icons, &paths);
                    });
                },
            );
            out.textures_delta.clear();
            let labels = out
                .shapes
                .into_iter()
                .filter_map(|shape| {
                    if let egui::Shape::Text(t) = shape.shape {
                        Some((t.galley.text().to_owned(), t.pos + t.galley.size() / 2.))
                    } else {
                        None
                    }
                })
                .collect::<std::collections::HashMap<_, _>>();
            (choice, labels)
        };
        frame(None);
        frame(None);
        let (choice, labels) = frame(None);
        assert_eq!(choice, (false, false));
        let cancel = labels["Cancel"];
        let submit = labels[valor_ui::media_pages::TRASH_LABEL];
        assert!(cancel.x < submit.x && (cancel.y - submit.y).abs() < 1.);
        assert!(labels["Screen Recording.mp4"].y < labels["/Users/Example/Downloads"].y);
        for (button, expected) in [(cancel, (false, true)), (submit, (true, false))] {
            frame(Some((button, true)));
            assert_eq!(frame(Some((button, false))).0, expected);
        }
    }

    #[test]
    #[ignore = "Uses the system Trash"]
    fn trash_disposable_file() {
        let dir = tempfile::tempdir().unwrap();
        let jobs = (0..2)
            .map(|_| {
                let file = tempfile::Builder::new()
                    .prefix("valor-trash-test-")
                    .tempfile_in(dir.path())
                    .unwrap();
                let (_, path) = file.keep().unwrap();
                (path, None)
            })
            .collect();
        let report = execute(jobs);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(report.done.len(), 2);
        assert!(report.done.iter().all(|(p, _)| !p.exists()));
    }

    #[test]
    fn finder_copy_keeps_sources_and_conflicts() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("library");
        fs::create_dir(&dest).unwrap();
        let files = ["a.mp3", "b.flac", "c.mp3", "notes.txt"].map(|name| {
            let path = dir.path().join(name);
            fs::write(&path, name).unwrap();
            path
        });
        fs::write(dest.join("c.mp3"), "original").unwrap();
        let report = import(files.to_vec(), &dest);
        assert_eq!(report.done.len(), 2);
        assert_eq!(report.errors.len(), 2);
        assert!(files.iter().all(|f| f.exists()));
        assert_eq!(fs::read(dest.join("c.mp3")).unwrap(), b"original");
        assert_eq!(fs::read(dest.join("a.mp3")).unwrap(), b"a.mp3");
        assert_eq!(fs::read(dest.join("b.flac")).unwrap(), b"b.flac");
        assert!(!dest.join("notes.txt").exists());
    }

    #[test]
    fn batch_move_skips_conflicts() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        fs::create_dir(&out).unwrap();
        fs::write(out.join("b"), "keep").unwrap();
        let jobs = ["a", "b", "c"]
            .into_iter()
            .map(|name| {
                let src = dir.path().join(name);
                fs::write(&src, name).unwrap();
                (src, Some(out.join(name)))
            })
            .collect();
        let report = execute(jobs);
        assert_eq!(report.done.len(), 2);
        assert_eq!(report.errors.len(), 1);
        assert_eq!(fs::read(out.join("b")).unwrap(), b"keep");
        assert_eq!(fs::read(dir.path().join("b")).unwrap(), b"b");
        for name in ["a", "c"] {
            assert_eq!(fs::read(out.join(name)).unwrap(), name.as_bytes());
            assert!(!dir.path().join(name).exists());
        }
    }

    #[test]
    fn file_changes() {
        for bad in ["", "..", ".", "../bad", "a/b", "a\\b", "C:bad"] {
            assert!(!valid_name(bad))
        }
        assert!(valid_name("New movie.mp4"));
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.mp4");
        let b = dir.path().join("b.mp4");
        fs::write(&a, b"test").unwrap();
        change(&a, Some(&b)).unwrap();
        assert!(!a.exists());
        fs::write(&a, b"other").unwrap();
        assert!(change(&b, Some(&a)).is_err());
        assert_eq!(fs::read(&a).unwrap(), b"other");
        let sub = dir.path().join("sub");
        fs::create_dir(&sub).unwrap();
        assert!(change(&sub, None).is_err());
        let c = sub.join("b.mp4");
        copy_move(&b, &c).unwrap();
        assert!(!b.exists());
        assert_eq!(fs::read(c).unwrap(), b"test");
    }
}
