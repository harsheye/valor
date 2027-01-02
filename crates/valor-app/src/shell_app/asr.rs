mod host;
mod translation;
use host::{Clock, Job};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::mpsc::{self, Receiver},
    time::Duration,
};
use tokio::sync::watch;
use translation::Translation;
use valor_player::{PlaybackState, PlayerSnapshot};

struct Active {
    translation: Translation,
    clock: watch::Sender<Clock>,
    events: Receiver<Value>,
    export: tokio::sync::mpsc::Sender<String>,
    resolved: String,
    notice: String,
    saved: u64,
    segments: BTreeMap<u64, Vec<Value>>,
    last: u64,
    seeking: bool,
}
pub(super) struct Captions {
    plugin: Option<PathBuf>,
    translator: Option<PathBuf>,
    active: Option<Active>,
    identity: Option<(u64, PathBuf, usize)>,
    language: String,
    automatic: bool,
    seconds: u64,
    panel: bool,
    status: String,
}
impl Default for Captions {
    fn default() -> Self {
        let plugin = std::env::var_os("VALOR_ASR_PLUGIN")
            .map(PathBuf::from)
            .or_else(|| {
                Some(
                    directories::BaseDirs::new()?
                        .data_local_dir()
                        .join("Valor/plugins/ai-subtitles")
                        .join(format!(
                            "valor-subtitles-asr{}",
                            std::env::consts::EXE_SUFFIX
                        )),
                )
            })
            .filter(|p| p.is_absolute() && p.is_file());
        Self {
            plugin,
            translator: Translation::plugin(),
            active: None,
            identity: None,
            language: "en".into(),
            automatic: false,
            seconds: 30,
            panel: false,
            status: String::new(),
        }
    }
}
fn eligible(s: &PlayerSnapshot) -> Option<(u64, PathBuf, usize)> {
    if !matches!(
        s.state,
        PlaybackState::Playing
            | PlaybackState::Paused
            | PlaybackState::Seeking
            | PlaybackState::Buffering
    ) || s.duration_secs <= 0.
        || s.video_width <= 0
        || s.server_started_stream
        || !s.duration_secs.is_finite()
    {
        return None;
    }
    let audio = host::eligible_audio(
        s.tracks
            .iter()
            .map(|t| (t.kind.as_str(), t.selected, t.external)),
    )?;
    let path = s.path.as_ref()?;
    if !path.is_absolute()
        && !path
            .to_str()
            .is_some_and(|p| p.starts_with("https://") || p.starts_with("http://"))
    {
        return None;
    }
    Some((s.token, path.clone(), audio))
}
fn time(s: &PlayerSnapshot) -> u64 {
    (s.position_secs * 1000.) as u64
}
impl Captions {
    fn start(&mut self, s: &PlayerSnapshot) {
        let Some((_, source, audio)) = self.identity.clone() else {
            return;
        };
        let Some(plugin) = self.plugin.clone() else {
            return;
        };
        let job = Job {
            plugin,
            source,
            audio,
            lang: if self.automatic {
                "auto".into()
            } else {
                self.language.trim().into()
            },
            duration: (s.duration_secs * 1000.) as u64,
            lead: self.seconds * 1000,
        };
        let (tx, events) = mpsc::channel();
        let last = time(s);
        let (clock, rx) = watch::channel(Clock {
            session: 1,
            position: last,
        });
        let (export, requests) = tokio::sync::mpsc::channel(1);
        std::thread::spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .and_then(|rt| rt.block_on(job.run(rx, tx.clone(), requests)));
            if let Err(e) = result {
                let _ = tx.send(serde_json::json!({"event":"error","message":e.to_string()}));
            }
        });
        self.active = Some(Active {
            translation: Default::default(),
            clock,
            events,
            export,
            resolved: String::new(),
            notice: String::new(),
            saved: 0,
            segments: BTreeMap::new(),
            last,
            seeking: false,
        });
        self.status = "Loading speech model…".into();
        self.panel = false;
    }
    pub(super) fn update(&mut self, s: &PlayerSnapshot) {
        if self.plugin.is_none() {
            return;
        }
        let key = eligible(s);
        if key != self.identity {
            self.identity = key;
            self.active = None;
            self.panel = false;
            self.status.clear();
        }
        let Some(run) = self.active.as_mut() else {
            return;
        };
        let pos = time(s);
        let seeking = s.state == PlaybackState::Seeking;
        let seek =
            pos.abs_diff(run.last) > 1100 || pos + 100 < run.last || (run.seeking && !seeking);
        run.seeking = seeking;
        if seek || pos.abs_diff(run.last) >= 250 {
            run.last = pos;
            run.clock.send_modify(|t| {
                t.position = pos;
                if seek {
                    t.session += 1
                }
            });
        }
        let session = run.clock.borrow().session;
        while let Ok(e) = run.events.try_recv() {
            if e["event"] == "error" {
                self.status = e["message"]
                    .as_str()
                    .unwrap_or("Subtitle plugin unavailable")
                    .into();
                self.active = None;
                self.panel = true;
                return;
            }
            if e["event"] == "export" {
                run.notice = save_export(&e).unwrap_or_else(|e| format!("Export failed. {e}"));
                continue;
            }
            if e["event"] == "ready" || e["event"] == "detected" {
                run.resolved = e["language"].as_str().unwrap_or_default().into();
                run.saved = e["saved_segments"].as_u64().unwrap_or(0);
            }
            if e["session"] != session {
                continue;
            }
            if e["event"] == "segment" {
                if let (Some(at), Some(cues)) = (e["start_ms"].as_u64(), e["cues"].as_array()) {
                    run.segments.insert(at, cues.clone());
                }
            }
        }
        run.translation.update(
            &run.segments,
            &run.resolved,
            session,
            pos,
            (s.duration_secs * 1000.) as u64,
        );
        self.status = if run.resolved == "auto" {
            "Detecting language…"
        } else if run.segments.contains_key(&(pos / 10000 * 10000)) {
            "AI subtitles on"
        } else {
            "Catching up…"
        }
        .into();
    }
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        s: &PlayerSnapshot,
        controls: bool,
    ) {
        if self.identity.is_none() {
            return;
        }
        let pos = time(s);
        if let Some(run) = &self.active {
            ui.ctx().request_repaint_after(Duration::from_millis(80));
            if let Some(text) = run
                .segments
                .range(..=pos)
                .next_back()
                .and_then(|(_, list)| {
                    list.iter().find(|c| {
                        c["start_ms"].as_u64().is_some_and(|t| t <= pos)
                            && c["end_ms"].as_u64().is_some_and(|t| pos < t)
                    })
                })
                .and_then(|c| run.translation.text(c))
            {
                let painter = ui.painter().with_clip_rect(rect);
                let font = egui::FontId::proportional((rect.width() / 31.).clamp(14., 36.));
                let galley = painter.layout(text, font, egui::Color32::WHITE, rect.width() * 0.92);
                let base = rect.center_bottom()
                    - egui::vec2(0., if controls { 110. } else { rect.height() * 0.09 });
                let bounds = egui::Align2::CENTER_BOTTOM.anchor_size(base, galley.size());
                painter.rect_filled(
                    bounds.expand2(egui::vec2(9., 4.)),
                    5.,
                    egui::Color32::from_black_alpha(190),
                );
                painter.galley(bounds.min, galley, egui::Color32::WHITE);
            }
        }
        if self.panel {
            let mut open = true;
            egui::Window::new("AI subtitles")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    if !self.status.is_empty() {
                        ui.label(&self.status);
                    }
                    if let Some(run) = &mut self.active {
                        if !run.resolved.is_empty() && run.resolved != "auto" {
                            ui.label(format!(
                                "Language · {}   Saved ranges on open · {}",
                                run.resolved, run.saved
                            ));
                            if let Some(path) = &self.translator {
                                run.translation.controls(ui, path, &run.resolved);
                            }
                            ui.label("Export includes completed original subtitles.");
                            ui.horizontal(|ui| {
                                for (label, fmt) in
                                    [("Export SRT", "srt"), ("Export WebVTT", "vtt")]
                                {
                                    if ui.button(label).clicked()
                                        && run.export.try_send(fmt.into()).is_ok()
                                    {
                                        run.notice = "Preparing export…".into()
                                    }
                                }
                            });
                            if !run.notice.is_empty() {
                                ui.label(&run.notice);
                            }
                        }
                        if ui.button("Stop generating").clicked() {
                            self.active = None;
                            self.panel = false;
                            self.status.clear();
                            return;
                        }
                        ui.separator();
                    }
                    ui.checkbox(&mut self.automatic, "Detect language with TinyLID");
                    if self.automatic {
                        ui.label(
                            "Uses installed packs. Choose a code manually to correct the result.",
                        );
                    } else {
                        ui.horizontal(|ui| {
                            ui.label("Installed language code");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.language).desired_width(90.),
                            );
                        });
                    }
                    ui.add(egui::Slider::new(&mut self.seconds, 1..=120).text("seconds ahead"));
                    let label = if self.active.is_some() {
                        "Apply language and lookahead"
                    } else {
                        "Generate subtitles"
                    };
                    if ui.button(label).clicked() {
                        self.start(s)
                    }
                });
            self.panel &= open;
        } else if controls || self.status == "Catching up…" {
            egui::Area::new(egui::Id::unique("valor_ai_captions"))
                .order(egui::Order::Foreground)
                .movable(false)
                .pivot(egui::Align2::RIGHT_TOP)
                .fixed_pos(rect.right_top() + egui::vec2(-20., 74.))
                .show(ui.ctx(), |ui| {
                    let label = if self.status.is_empty() {
                        "AI subtitles"
                    } else {
                        &self.status
                    };
                    if ui.button(label).clicked() {
                        self.panel = true;
                    }
                });
        }
    }
}

fn save_export(e: &Value) -> std::io::Result<String> {
    use std::io::{Error, Write};
    if e["count"] == 0 {
        return Ok("No completed cues to export yet.".into());
    }
    let fmt = match e["format"].as_str() {
        Some("vtt") => "vtt",
        Some("srt") => "srt",
        _ => return Err(Error::other("Unsupported subtitle format")),
    };
    let text = e["text"]
        .as_str()
        .ok_or_else(|| Error::other("Missing subtitles"))?;
    let Some(path) = rfd::FileDialog::new()
        .add_filter("Subtitles", &[fmt])
        .set_file_name(format!("captions.{fmt}"))
        .save_file()
    else {
        return Ok(String::new());
    };
    let mut file = tempfile::NamedTempFile::new_in(
        path.parent()
            .ok_or_else(|| Error::other("Missing destination"))?,
    )?;
    file.write_all(text.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(format!(
        "Saved {} cues{}",
        e["count"],
        if e["complete"] == true {
            "."
        } else {
            " (partial video)."
        }
    ))
}
