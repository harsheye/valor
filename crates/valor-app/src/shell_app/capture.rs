use super::{egui, PlayerService};
use image::{DynamicImage, ImageFormat};
use std::{path::{Path, PathBuf}, sync::mpsc, time::Duration};
use valor_core::settings::CaptureSettings;

type Saved = Result<Option<egui::ColorImage>, &'static str>;

#[derive(Default)]
pub(super) struct Capture {
    pending: Option<(u64, mpsc::Receiver<Saved>)>,
}

fn folder(value: &str) -> Result<Option<PathBuf>, &'static str> {
    if value.is_empty() { return Ok(None); }
    let path = PathBuf::from(value);
    if !path.is_absolute() || !path.is_dir() {
        return Err("Choose an existing capture folder in Settings.");
    }
    Ok(Some(path))
}

fn encoding(format: u8) -> (&'static str, ImageFormat) {
    match format {
        1 => ("jpg", ImageFormat::Jpeg),
        2 => ("webp", ImageFormat::WebP),
        _ => ("png", ImageFormat::Png),
    }
}

fn name(prefix: &str, seq: bool, ext: &str, index: u32) -> String {
    if seq {
        format!("{prefix}-{index:05}.{ext}")
    } else {
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f");
        format!("{prefix}-{stamp}-{index}.{ext}")
    }
}

pub(super) fn recording(settings: &CaptureSettings) -> Result<Option<PathBuf>, &'static str> {
    let mut dialog = rfd::FileDialog::new().set_file_name("Recording.mkv");
    if let Some(dir) = folder(&settings.recording_folder)? {
        dialog = dialog.set_directory(dir);
    }
    Ok(dialog.save_file())
}

fn export(frame: DynamicImage, settings: &CaptureSettings, dir: &Path, explicit: Option<&Path>,
    video_size: (u32, u32), token: u64) -> Saved {
    let (ext, format) = encoding(settings.format);
    let frame = if settings.original {
        frame
    } else {
        frame.thumbnail(video_size.0.clamp(1, 8192), video_size.1.clamp(1, 8192))
    };
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|error| {
        tracing::warn!(token, cause = ?error.kind(), "Snapshot destination unavailable");
        "Cannot write to the snapshot folder."
    })?;
    DynamicImage::ImageRgb8(frame.to_rgb8()).write_to(file.as_file_mut(), format).map_err(|error| {
        tracing::warn!(token, %error, "Snapshot encoding failed");
        "Could not encode the snapshot."
    })?;
    if let Some(path) = explicit {
        file.persist_noclobber(path).map_err(|error| {
            tracing::warn!(token, cause = ?error.error.kind(), "Snapshot save failed");
            "Choose a new snapshot filename in a writable folder."
        })?;
    } else {
        let mut index = 1;
        loop {
            let path = dir.join(name(settings.prefix.trim(), settings.sequential, ext, index));
            match file.persist_noclobber(path) {
                Ok(_) => break,
                Err(err) if err.error.kind() == std::io::ErrorKind::AlreadyExists && index < 100_000 => {
                    index += 1;
                    file = err.file;
                }
                Err(err) => {
                    tracing::warn!(token, cause = ?err.error.kind(), "Could not allocate snapshot filename");
                    return Err("Could not save the snapshot. Check the folder and available space.");
                }
            }
        }
    }
    tracing::debug!(token, ext, "Saved video snapshot");
    Ok(settings.preview.then(|| {
        let thumb = frame.thumbnail(320, 180).to_rgba8();
        egui::ColorImage::from_rgba_unmultiplied([thumb.width() as usize, thumb.height() as usize], &thumb)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_formats_dimensions_and_numbering() {
        let tmp = tempfile::tempdir().unwrap();
        let mut settings = CaptureSettings::default();
        for (idx, ext) in ["png", "jpg", "webp"].into_iter().enumerate() {
            settings.format = idx as u8;
            for i in 1..=2 {
                settings.original = i == 1;
                settings.preview = i == 1;
                let frame = DynamicImage::new_rgb8(640, 360);
                let thumb = export(frame, &settings, tmp.path(), None, (320, 200), 44).unwrap();
                assert_eq!(thumb.is_some(), i == 1);
                let path = tmp.path().join(format!("Snapshot-{i:05}.{ext}"));
                assert_eq!(image::image_dimensions(&path).unwrap(), if i == 1 { (640, 360) } else { (320, 180) });
                assert_eq!(image::guess_format(&std::fs::read(path).unwrap()).unwrap(), encoding(idx as u8).1);
            }
        }
    }

    #[test]
    fn capture_rejects_escape_and_overwrite() {
        let tmp = tempfile::tempdir().unwrap();
        let mut settings = CaptureSettings::default();
        let path = tmp.path().join("existing.png");
        std::fs::write(&path, b"existing").unwrap();
        assert!(export(DynamicImage::new_rgb8(10, 10), &settings, tmp.path(), Some(&path), (5, 5), 2).is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"existing");
        assert!(folder("../folder").is_err());
        for bad in ["../x", "/absolute", "a:b", "a\\b", "", ".."] {
            settings.prefix = bad.into();
            assert!(!settings.valid_prefix());
        }
    }
}

impl Capture {
    pub(super) fn start(&mut self, player: &PlayerService, settings: CaptureSettings, token: u64,
        video_size: (u32, u32), ctx: &egui::Context) -> Result<(), &'static str> {
        if self.pending.is_some() { return Err("A snapshot is already being saved."); }
        if !settings.valid_prefix() { return Err("Choose a valid snapshot prefix in Settings."); }
        let (ext, _) = encoding(settings.format);
        let (dir, explicit) = match folder(&settings.folder)? {
            Some(dir) => (dir, None),
            None => {
                let Some(path) = rfd::FileDialog::new().add_filter("Snapshot", &[ext])
                    .set_file_name(name(settings.prefix.trim(), settings.sequential, ext, 1)).save_file()
                    else { return Ok(()); };
                let path = path.with_extension(ext);
                (path.parent().ok_or("Invalid save location.")?.to_owned(), Some(path))
            }
        };
        let temp = tempfile::tempdir().map_err(|error| {
            tracing::warn!(token, cause = ?error.kind(), "Snapshot staging failed");
            "Cannot create a temporary snapshot."
        })?;
        let path = temp.path().join("frame.png");
        player.save_video_thumbnail(&path).map_err(|error| {
            tracing::warn!(token, %error, "Video snapshot failed");
            "Cannot capture this frame."
        })?;
        let (tx, rx) = mpsc::channel();
        let repaint = ctx.clone();
        std::thread::Builder::new().name("snapshot-export".into()).spawn(move || {
            let _temp = temp;
            let result = image::open(path).map_err(|error| {
                tracing::warn!(token, %error, "Snapshot decoding failed");
                "Could not read the captured frame."
            }).and_then(|frame| export(frame, &settings, &dir, explicit.as_deref(), video_size, token));
            let _ = tx.send(result);
            repaint.request_repaint();
        }).map_err(|error| {
            tracing::warn!(token, %error, "Could not start snapshot worker");
            "Could not start saving the snapshot."
        })?;
        self.pending = Some((token, rx));
        Ok(())
    }

    pub(super) fn poll(&mut self, ctx: &egui::Context, active: u64) -> Option<&'static str> {
        let (token, rx) = self.pending.as_ref()?;
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(100));
                return None;
            }
            Err(_) => {
                tracing::warn!(token = *token, "Snapshot worker stopped");
                Err("Saving the snapshot was interrupted.")
            }
        };
        let same = *token == active;
        self.pending = None;
        match result {
            Ok(Some(image)) if same => {
                let texture = ctx.load_texture("vlc_snapshot", image, Default::default());
                ctx.data_mut(|d| d.insert_temp(egui::Id::unique("vlc_snapshot_preview"),
                    (active, texture, std::time::Instant::now() + Duration::from_secs(3))));
                Some("Snapshot saved")
            }
            Ok(_) => Some("Snapshot saved"),
            Err(message) => Some(message),
        }
    }
}
