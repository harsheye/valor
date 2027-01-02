use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, BufReader, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
};

#[derive(Default, PartialEq, Clone, Copy)]
enum Display {
    #[default]
    Original,
    Translated,
    Both,
}
struct Worker {
    tx: Sender<Value>,
    rx: Receiver<io::Result<Value>>,
    target: String,
    busy: bool,
    last: Option<(u64, u64, usize, bool)>,
    translated: BTreeMap<u64, String>,
}
fn exchange(
    plugin: PathBuf,
    requests: Receiver<Value>,
    responses: &Sender<io::Result<Value>>,
) -> io::Result<()> {
    let mut cmd = Command::new(plugin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .args(["serve", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let result = (|| {
        for request in requests {
            writeln!(input, "{request}")?;
            let mut line = String::new();
            if output.read_line(&mut line)? == 0 {
                return Err(io::Error::other("Translation plugin exited"));
            }
            let event: Value = serde_json::from_str(&line)?;
            if event["event"] != "translated" {
                return Err(io::Error::other(
                    event["message"]
                        .as_str()
                        .unwrap_or("Invalid translation response")
                        .to_owned(),
                ));
            }
            if event["session"] != request["session"] || event["target"] != request["target"] {
                return Err(io::Error::other("Unexpected translation session"));
            }
            if responses.send(Ok(event)).is_err() {
                break;
            }
        }
        Ok(())
    })();
    let _ = child.kill();
    let _ = child.wait();
    result
}
impl Worker {
    fn start(plugin: PathBuf, target: String) -> Self {
        let (tx, requests) = mpsc::channel();
        let (responses, rx) = mpsc::channel();
        std::thread::spawn(move || {
            if let Err(e) = exchange(plugin, requests, &responses) {
                let _ = responses.send(Err(e));
            }
        });
        Self {
            tx,
            rx,
            target,
            busy: false,
            last: None,
            translated: BTreeMap::new(),
        }
    }
    fn poll(
        &mut self,
        segments: &BTreeMap<u64, Vec<Value>>,
        source: &str,
        session: u64,
        pos: u64,
        duration: u64,
    ) -> io::Result<()> {
        while let Ok(result) = self.rx.try_recv() {
            self.busy = false;
            let event = result?;
            if event["session"] != session {
                continue;
            }
            for c in event["cues"]
                .as_array()
                .ok_or_else(|| io::Error::other("Missing translated cues"))?
            {
                if let (Some(at), Some(text)) = (c["start_ms"].as_u64(), c["text"].as_str()) {
                    self.translated.insert(at, text.to_string());
                }
            }
        }
        if self.busy {
            return Ok(());
        }
        let mut at = pos / 10000 * 10000;
        let mut batch = vec![];
        while let Some(segment) = segments.get(&at) {
            for c in segment {
                let Some(start) = c["start_ms"].as_u64() else {
                    continue;
                };
                if self.translated.contains_key(&start) {
                    if !batch.is_empty() {
                        break;
                    }
                    continue;
                }
                batch.push(c);
            }
            at += 10000;
            if batch.len() >= 32 || at > pos + 120000 {
                break;
            }
        }
        let Some(first) = batch.first() else {
            return Ok(());
        };
        let end = batch.last().unwrap()["end_ms"].as_u64().unwrap_or(0);
        let finished = at >= duration || at.saturating_sub(end) > 1200 || pos + 1200 >= end;
        let key = (
            session,
            first["start_ms"].as_u64().unwrap(),
            batch.len(),
            finished,
        );
        if self.last == Some(key) {
            return Ok(());
        }
        self.last = Some(key);
        self.tx.send(json!({"command":"translate","session":session,"source":source,"target":self.target,"cues":batch,"final":finished})).map_err(|_|io::Error::other("Translation worker unavailable"))?;
        self.busy = true;
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Translation {
    mode: Display,
    worker: Option<Worker>,
    error: String,
}
impl Translation {
    pub fn plugin() -> Option<PathBuf> {
        std::env::var_os("VALOR_TRANSLATE_PLUGIN")
            .map(PathBuf::from)
            .or_else(|| {
                Some(
                    directories::BaseDirs::new()?
                        .data_local_dir()
                        .join("Valor/plugins/ai-subtitles")
                        .join(format!(
                            "valor-subtitles-translate{}",
                            std::env::consts::EXE_SUFFIX
                        )),
                )
            })
            .filter(|p| p.is_absolute() && p.is_file())
    }
    pub fn update(
        &mut self,
        segments: &BTreeMap<u64, Vec<Value>>,
        source: &str,
        session: u64,
        pos: u64,
        duration: u64,
    ) {
        if let Some(worker) = &mut self.worker {
            if let Err(e) = worker.poll(segments, source, session, pos, duration) {
                self.error = e.to_string();
                self.worker = None;
                self.mode = Display::Original;
            }
        }
    }
    pub fn text(&self, cue: &Value) -> Option<String> {
        let original = cue["text"].as_str()?;
        let translated = self
            .worker
            .as_ref()
            .and_then(|w| w.translated.get(&cue["start_ms"].as_u64()?))
            .filter(|t| !t.is_empty());
        Some(match (self.mode, translated) {
            (Display::Translated, Some(t)) => t.clone(),
            (Display::Both, Some(t)) => format!("{original}\n{t}"),
            _ => original.to_owned(),
        })
    }
    pub fn controls(&mut self, ui: &mut egui::Ui, plugin: &std::path::Path, source: &str) {
        let pairs: &[(&str, &str)] = match source {
            "en" => &[
                ("fr", "French"),
                ("hi", "Hindi"),
                ("es", "Spanish"),
                ("ru", "Russian"),
            ],
            "hi" | "fr" => &[("en", "English")],
            _ => &[],
        };
        ui.separator();
        if pairs.is_empty() {
            ui.label("No translation pack for this source language.");
            return;
        }
        ui.label("Translate locally with an installed pack");
        ui.horizontal_wrapped(|ui| {
            for &(code, name) in pairs {
                let selected = self.worker.as_ref().is_some_and(|w| w.target == code);
                if ui.selectable_label(selected, name).clicked() && !selected {
                    self.worker = Some(Worker::start(plugin.to_owned(), code.into()));
                    self.mode = Display::Translated;
                    self.error.clear();
                }
            }
        });
        if let Some(worker) = &self.worker {
            if worker.busy {
                ui.label("Translating…");
            }
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.mode, Display::Original, "Original");
                ui.selectable_value(&mut self.mode, Display::Translated, "Translated");
                ui.selectable_value(&mut self.mode, Display::Both, "Both");
            });
            if ui.button("Stop translation").clicked() {
                *self = Self::default()
            }
        }
        if !self.error.is_empty() {
            ui.label(&self.error);
        }
        ui.separator();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Requires VALOR_TRANSLATE_PLUGIN and en-fr"]
    fn translation_modes_and_seek() {
        let mut display = Translation {
            mode: Display::Translated,
            worker: Some(Worker::start(Translation::plugin().unwrap(), "fr".into())),
            error: String::new(),
        };
        let cue = json!({"start_ms":0,"end_ms":3000,"text":"The train leaves at seven."});
        let later = json!({"start_ms":60000,"end_ms":63000,"text":"Good morning!"});
        let segments = BTreeMap::from([(0, vec![cue.clone()]), (60000, vec![later.clone()])]);
        display.update(&segments, "en", 1, 0, 90000);
        for (id, pos, c) in [(2, 60000, &later), (3, 0, &cue)] {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(25);
            loop {
                display.update(&segments, "en", id, pos, 90000);
                assert!(display.error.is_empty(), "{}", display.error);
                if display.text(c).unwrap() != c["text"] {
                    break;
                }
                assert!(std::time::Instant::now() < until);
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        }
        let french = display.text(&cue).unwrap();
        assert!(french.contains("train"));
        display.mode = Display::Original;
        assert_eq!(display.text(&cue).unwrap(), cue["text"]);
        display.mode = Display::Both;
        assert_eq!(
            display.text(&cue).unwrap(),
            format!("The train leaves at seven.\n{french}")
        );
    }
}
