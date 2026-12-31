use super::{egui, Color32, Duration, Instant, Path};
use std::{io::Read, process::{Child, Command, Stdio}, sync::mpsc};
use valor_core::settings::VlcWindow;

const RATE: usize = 16000;
const SECONDS: usize = 16;

struct ReadAhead {
    child: Child,
    started: Instant,
    samples: mpsc::Receiver<std::io::Result<Vec<u8>>>,
}

impl Drop for ReadAhead {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn read_ahead(path: &Path, start: f64) -> std::io::Result<ReadAhead> {
    let binary = valor_cast::find_binary("ffmpeg").ok_or(std::io::ErrorKind::NotFound)?;
    let mut child = Command::new(binary)
        .args(["-nostdin", "-v", "error", "-protocol_whitelist", "file", "-ss"])
        .arg(start.to_string()).arg("-i").arg(path)
        .args(["-map", "0:a:0", "-vn", "-ac", "1", "-ar", "16000", "-t", "16", "-f", "s16le", "pipe:1"])
        .stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let (tx, samples) = mpsc::channel();
    let pipe = child.stdout.take();
    let job = ReadAhead { child, started: Instant::now(), samples };
    let pipe = pipe.ok_or(std::io::ErrorKind::BrokenPipe)?;
    std::thread::Builder::new().name("valor-audio-analysis".into()).spawn(move || {
        let mut bytes = Vec::new();
        let result = pipe.take((RATE * SECONDS * 2) as u64).read_to_end(&mut bytes);
        let _ = tx.send(result.map(|_| bytes));
    })?;
    Ok(job)
}

#[derive(Default)]
pub(super) struct Analyzer {
    expanded: bool,
    pending: Option<ReadAhead>,
    start: f64,
    samples: Vec<f32>,
    failed: bool,
}

fn display_size(available: egui::Vec2, scale: f32, preset: u8) -> egui::Vec2 {
    let max_height = match preset {
        1 => 720.,
        2 => 1080.,
        _ => return available,
    };
    let height = (max_height / scale).min(available.y).min(available.x * 9. / 16.);
    egui::vec2(height * 16. / 9., height)
}

fn magnitude(samples: &[f32], hz: f32) -> f32 {
    let step = std::f32::consts::TAU * hz / RATE as f32;
    let (mut re, mut im) = (0., 0.);
    for (i, sample) in samples.iter().enumerate() {
        let (sin, cos) = (step * i as f32).sin_cos();
        re += sample * cos;
        im += sample * sin;
    }
    (2. * re.hypot(im) / samples.len().max(1) as f32).clamp(0., 1.)
}

impl Analyzer {
    pub(super) fn reset(&mut self) { *self = Self::default(); }

    pub(super) fn tick(&mut self) {
        if let Err(error) = self.poll() {
            tracing::warn!(cause = ?error.kind(), "Music analysis failed");
            self.pending = None;
            self.failed = true;
        }
    }

    fn poll(&mut self) -> std::io::Result<()> {
        let Some(job) = &mut self.pending else { return Ok(()) };
        if job.started.elapsed() > Duration::from_secs(5) {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        let Some(status) = job.child.try_wait()? else { return Ok(()) };
        if !status.success() { return Err(std::io::ErrorKind::InvalidData.into()); }
        match job.samples.try_recv() {
            Ok(result) => {
                let bytes = result?;
                if bytes.is_empty() { return Err(std::io::ErrorKind::UnexpectedEof.into()); }
                self.samples = bytes.chunks_exact(2).map(|v|
                    f32::from(i16::from_le_bytes([v[0], v[1]])) / 32768.).collect();
                self.pending = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(_) => return Err(std::io::ErrorKind::BrokenPipe.into()),
        }
        Ok(())
    }

    pub(super) fn draw(&mut self, ui: &egui::Ui, path: &str, pos: f64, w: VlcWindow,
                       rect: egui::Rect, color: Color32, panel: Color32) -> bool {
        if self.failed || !pos.is_finite() || pos < 0. || !Path::new(path).is_absolute() { return false; }
        if self.pending.is_none() && (self.samples.is_empty() || pos < self.start || pos >= self.start + SECONDS as f64) {
            self.start = pos;
            self.samples.clear();
            match read_ahead(Path::new(path), pos) {
                Ok(job) => self.pending = Some(job),
                Err(error) => {
                    tracing::warn!(cause = ?error.kind(), "Music visualizer unavailable");
                    self.failed = true;
                    return false;
                }
            }
        }
        if self.pending.is_some() { ui.ctx().request_repaint_after(Duration::from_millis(40)); }
        let offset = ((pos - self.start) * RATE as f64) as usize;
        let samples = self.samples.get(offset..).unwrap_or_default();
        let samples = &samples[..1024.min(samples.len())];
        if !samples.is_empty() {
            Self::paint(ui, rect, color, samples, w.visualizer);
            let open = ui.interact(rect, egui::Id::unique("music_visualizer_open"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Expand visualizer");
            if open.hovered() || open.has_focus() {
                ui.painter().rect_stroke(rect, ui.visuals().widgets.hovered.corner_radius,
                    ui.visuals().selection.stroke, egui::StrokeKind::Inside);
            }
            if open.clicked() { self.expanded = true; }
        }
        if self.expanded {
            let size = display_size(ui.ctx().content_rect().size(), ui.ctx().pixels_per_point(), w.visualization_size);
            let modal = egui::Modal::new(egui::Id::unique("music_visualizer"))
                .frame(egui::Frame::NONE.fill(panel))
                .show(ui.ctx(), |ui| {
                    let (area, close) = ui.allocate_exact_size(size, egui::Sense::click());
                    if samples.is_empty() {
                        ui.put(area, egui::Spinner::new().color(color));
                    } else {
                        Self::paint(ui, area, color, samples, w.visualizer);
                    }
                    close.on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Click or press Escape to close").clicked()
                });
            if modal.inner || modal.should_close() { self.expanded = false; }
        }
        !samples.is_empty()
    }

    fn paint(ui: &egui::Ui, rect: egui::Rect, color: Color32, samples: &[f32], mode: u8) {
        let paint = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let y = rect.center().y;
        let h = rect.height() / 2.;
        let x = |i: usize, n: usize| rect.left() + rect.width() * i as f32 / n as f32;
        if mode == 2 {
            let points = samples.iter().enumerate().map(|(i,s)| egui::pos2(x(i, samples.len()), y - h * s)).collect();
            paint.add(egui::Shape::line(points, egui::Stroke::new(1., color)));
        } else {
            let count = 32;
            for i in 0..count {
                let level = if mode == 4 {
                    let slice = &samples[i*samples.len()/count..(i+1)*samples.len()/count];
                    slice.iter().fold(0_f32, |v,s| v.max(s.abs()))
                } else {
                    magnitude(samples, 62.5 * 2_f32.powf(i as f32 / 4.5)).sqrt()
                };
                let (top, bottom) = match mode {
                    1 | 4 => (y - h * level, y + h * level),
                    _ => (rect.bottom() - rect.height() * level, rect.bottom()),
                };
                paint.vline(x(i, count), top..=bottom, egui::Stroke::new(rect.width() / count as f32 * 0.75, color));
            }
        }
    }
}

#[test]
fn vlc_visualizer_expanded_size_respects_dpi_and_bounds() {
    use egui::vec2;
    let screen = vec2(1600., 1000.);
    assert_eq!(display_size(screen, 2., 0), screen);
    assert_eq!(display_size(screen, 2., 1), vec2(640., 360.));
    assert_eq!(display_size(screen, 2., 2), vec2(960., 540.));
    assert_eq!(display_size(vec2(800., 600.), 1., 2), vec2(800., 450.));
}

#[test]
fn vlc_visualizer_frequency_and_silence() {
    let samples: Vec<_> = (0..720).map(|i| (std::f32::consts::TAU * 1000. * i as f32 / RATE as f32).sin()).collect();
    assert!(magnitude(&samples, 1000.) > 0.99);
    assert!(magnitude(&samples, 2000.) < 0.001);
    assert_eq!(magnitude(&[0.; 1080], 500.), 0.);
}

#[test]
fn vlc_visualizer_decodes_local_tone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    assert!(Command::new(valor_cast::find_binary("ffmpeg").unwrap())
        .args(["-v", "error", "-f", "lavfi", "-i", "sine=frequency=1000:duration=1"])
        .arg(&path).status().unwrap().success());
    let mut analyzer = Analyzer { pending: Some(read_ahead(&path, 0.5).unwrap()), ..Default::default() };
    while analyzer.pending.is_some() {
        analyzer.poll().unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!((7998..=8002).contains(&analyzer.samples.len()));
    assert!(magnitude(&analyzer.samples[..720], 1000.) > 0.1);
    analyzer.reset();
    assert!(analyzer.samples.is_empty());
}
