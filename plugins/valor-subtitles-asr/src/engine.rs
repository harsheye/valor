mod language;
mod store;
use super::*;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Read},
};
use tinyasr::{Files, Models, Transcription};

const STEP: u64 = 10_000;
const PAD: u64 = 1200;
const LIMIT: u64 = 604_800_000;
fn number(v: &Value, k: &str) -> Result<u64> {
    v[k].as_u64()
        .filter(|n| *n <= LIMIT)
        .with_context(|| format!("Invalid {k}"))
}
fn unpack(dir: &Path, p: &Pack) -> Result<Vec<u8>> {
    ensure!(p.status(dir)? == "verified", "Install {} first", p.file);
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(File::open(dir.join(&p.file))?).read_to_end(&mut bytes)?;
    Ok(bytes)
}
struct Window {
    start: u64,
    end: u64,
    pcm: Vec<f32>,
}
struct Stream {
    models: Option<Models>,
    root: Option<PathBuf>,
    dir: Option<PathBuf>,
    decision: Option<PathBuf>,
    candidates: Vec<String>,
    sample: Vec<f32>,

    lang: String,
    duration: u64,
    lead: u64,
    position: u64,
    session: u64,
    cache: BTreeMap<u64, Vec<Value>>,
    pending: Option<Window>,
}
impl Stream {
    fn start(v: &Value) -> Result<Self> {
        let lang = v["language"].as_str().context("Missing language")?;
        ensure!(tinyasr::version() >= 10, "Unsupported runtime");
        let duration = number(v, "duration_ms")?;
        let position = number(v, "position_ms")?;
        let lead = if v.get("lookahead_ms").is_some() {
            number(v, "lookahead_ms")?
        } else {
            30000
        };
        ensure!(
            position < duration && (1000..=120000).contains(&lead),
            "Invalid timeline"
        );
        let root = store::root(v, duration)?;
        let candidates = if lang == "auto" {
            language::candidates()?
        } else {
            vec![]
        };
        let decision = if lang == "auto" {
            root.as_deref()
                .map(|r| language::decision(r, &candidates))
                .transpose()?
        } else {
            None
        };
        let mut stream = Self {
            models: None,
            root,
            dir: None,
            decision,
            candidates,
            sample: vec![],
            lang: lang.into(),
            duration,
            lead,
            position,
            session: number(v, "session")?,
            cache: BTreeMap::new(),
            pending: None,
        };
        if lang != "auto" {
            stream.select(lang)?
        } else if let Some(v) = stream.decision.as_deref().and_then(store::read)
            && let Some(code) = v["language"].as_str()
        {
            stream.select(code)?
        }
        Ok(stream)
    }
    fn select(&mut self, lang: &str) -> Result<()> {
        let packs = catalog()?;
        let p = resolve(&packs, lang)?;
        ensure!(
            p.file.ends_with(".tzf.gz") && p.codes.iter().any(|c| c == lang),
            "Use a selectable language code"
        );
        self.lang = lang.into();
        if let Some(root) = &self.root {
            let dir = store::language_dir(root, lang)?;
            self.cache = store::restore(&dir, self.duration)?;
            self.dir = Some(dir);
        }
        Ok(())
    }
    fn load(&mut self) -> Result<()> {
        if self.models.is_none() {
            let dir = directory()?;
            let packs = catalog()?;
            self.models = Some(
                Models::load(Files {
                    asr: &unpack(&dir, resolve(&packs, &self.lang)?)?,
                    vad: &unpack(&dir, resolve(&packs, "silero-vad")?)?,
                })
                .map_err(anyhow::Error::msg)?,
            );
        }
        Ok(())
    }
    fn schedule(&mut self, replay: bool) {
        let mut at = self.position / STEP * STEP;
        let goal = (self.position + self.lead).min(self.duration);
        if replay {
            for (&start, cues) in self.cache.range(at..goal) {
                self.emit(start, cues, true)
            }
        }
        if self.lang == "auto" {
            if self.pending.is_none() {
                let start = (self.position + self.sample.len() as u64 / 16)
                    .min(self.duration.saturating_sub(1));
                let end = (start + 12000).min(self.duration);
                self.pending = Some(Window {
                    start,
                    end,
                    pcm: vec![],
                });
                println!(
                    "{}",
                    json!({"event":"need_pcm","purpose":"detection","session":self.session,"start_ms":start,"end_ms":end})
                );
            }
            return;
        }
        while at < goal {
            let Some(_) = self.cache.get(&at) else {
                break;
            };

            at += STEP;
        }
        let covered = at.min(self.duration).max(self.position);
        let state = if covered >= goal {
            "idle"
        } else if covered == self.position {
            "catching_up"
        } else {
            "generating"
        };
        println!(
            "{}",
            json!({"event":"progress","session":self.session,"state":state,"through_ms":covered})
        );
        if at < goal && self.pending.is_none() {
            let start = at.saturating_sub(PAD);
            let end = (at + STEP + PAD).min(self.duration);
            self.pending = Some(Window {
                start,
                end,
                pcm: vec![],
            });
            println!(
                "{}",
                json!({"event":"need_pcm","session":self.session,"start_ms":start,"end_ms":end})
            );
        }
    }
    fn emit(&self, at: u64, cues: &[Value], cached: bool) {
        println!(
            "{}",
            json!({"event":"segment","session":self.session,"start_ms":at,"end_ms":(at+STEP).min(self.duration),"cached":cached,"cues":cues})
        );
    }
    fn packet(&mut self, v: &Value, bytes: &[u8]) -> Result<()> {
        let w = self.pending.as_mut().context("No PCM requested")?;
        ensure!(
            number(v, "position_ms")? == w.start + w.pcm.len() as u64 / 16,
            "Noncontiguous PCM"
        );
        for b in bytes.as_chunks::<4>().0 {
            let s = f32::from_le_bytes(*b);
            ensure!(s.is_finite(), "Invalid PCM");
            w.pcm.push(s.clamp(-1., 1.));
        }
        let length = (w.end - w.start) as usize * 16;
        ensure!(w.pcm.len() <= length, "Excess PCM");
        if w.pcm.len() < length {
            return Ok(());
        }
        let w = self.pending.take().unwrap();
        if self.lang == "auto" {
            self.sample.extend_from_slice(&w.pcm);
            let result = language::detect(&self.sample, &self.candidates);
            if w.end < self.duration
                && self.sample.len() < 30 * 16000
                && !matches!(&result,Ok((_,p)) if *p>=0.60)
            {
                self.schedule(false);
                return Ok(());
            }
            let (code, confidence) = result?;
            ensure!(
                confidence >= 0.50,
                "Language uncertain. Choose a language manually."
            );
            self.select(&code)?;
            let data = json!({"language":code,"confidence":confidence});
            if let Some(path) = &self.decision {
                store::save(path, &data)?;
            }
            self.sample = vec![];
            println!(
                "{}",
                json!({"event":"detected","session":self.session,"language":code,"confidence":confidence})
            );
            self.schedule(true);
            return Ok(());
        }
        self.load()?;
        let at = if w.start == 0 { 0 } else { w.start + PAD };
        let mut t = Transcription::new(self.models.as_ref().unwrap(), &self.lang, 4)
            .map_err(anyhow::Error::msg)?;
        t.push(&w.pcm);
        t.finish();
        let cues = compose(t.flatten(), w.start, at, (at + STEP).min(self.duration));
        if let Some(dir) = &self.dir {
            store::save(
                &dir.join(format!("{at}.json")),
                &json!({"start_ms":at,"end_ms":(at+STEP).min(self.duration),"cues":cues}),
            )?;
        }
        self.emit(at, &cues, false);
        self.cache.insert(at, cues);
        self.schedule(false);
        Ok(())
    }
}

fn compose(
    words: impl Iterator<Item = tinyasr::Word>,
    offset: u64,
    left: u64,
    right: u64,
) -> Vec<Value> {
    let mut cues = vec![];
    let mut text = String::new();
    let (mut start, mut end) = (left, left);
    let flush = |text: &mut String, start: u64, end: u64, cues: &mut Vec<Value>| {
        if !text.is_empty() && start < end {
            cues.push(json!({"start_ms":start,"end_ms":end,"text":text.trim()}));
        }
        text.clear();
    };
    for word in words {
        let a = offset + (word.start * 1000.).round() as u64;
        let b = offset + (word.end * 1000.).round() as u64;
        if !(left..right).contains(&((a + b) / 2)) {
            continue;
        }
        let a = a.max(left);
        let b = b.min(right);
        if !text.is_empty()
            && (b > start + 7000
                || a > end + 850
                || (end >= start + 1000 && text.ends_with(['.', '?', '!', '。', '！', '？'])))
        {
            flush(&mut text, start, end.max(start + 1000).min(a), &mut cues);
        }
        for (i, part) in word.text.chars().collect::<Vec<_>>().chunks(42).enumerate() {
            let space = i == 0 && !word.join && !text.is_empty();
            if text.lines().last().unwrap_or("").chars().count() + usize::from(space) + part.len()
                > 42
            {
                if text.contains('\n') {
                    flush(&mut text, start, end.min(a), &mut cues)
                } else {
                    text.push('\n')
                }
            } else if space {
                text.push(' ')
            }
            if text.is_empty() {
                start = a
            }
            text.extend(part);
            end = b.min(start + 7000);
        }
    }
    flush(
        &mut text,
        start,
        end.max(start + 1000).min(right),
        &mut cues,
    );
    let mut next = right;
    for cue in cues.iter_mut().rev() {
        let start = cue["start_ms"].as_u64().unwrap();
        let end = cue["end_ms"].as_u64().unwrap().min(next);
        let start = start.min(end.saturating_sub(1000)).max(left);
        cue["start_ms"] = start.into();
        cue["end_ms"] = end.min(start + 7000).into();
        next = start;
    }
    cues
}

pub fn serve() -> Result<()> {
    let mut input = io::stdin().lock();
    let mut stream: Option<Stream> = None;
    loop {
        let mut line = String::new();
        if (&mut input).take(8193).read_line(&mut line)? == 0 {
            return Ok(());
        }
        ensure!(line.len() <= 8192, "Oversized header");
        let v: Value = serde_json::from_str(&line)?;
        let cmd = v["command"].as_str().context("Missing command")?;
        if cmd == "shutdown" {
            return Ok(());
        }
        if cmd == "start" {
            let mut s = Stream::start(&v)?;
            println!(
                "{}",
                json!({"event":"ready","session":s.session,"runtime":tinyasr::version(),"rate":16000,"language":s.lang,"saved_segments":s.cache.len()})
            );
            s.schedule(true);
            stream = Some(s);
            continue;
        }
        let s = stream.as_mut().context("Start first")?;
        let id = number(&v, "session")?;
        if cmd == "pcm" {
            let n = number(&v, "bytes")?;
            ensure!(n > 0 && n <= 64000 && n % 64 == 0, "Invalid PCM length");
            let mut bytes = vec![0; n as usize];
            input.read_exact(&mut bytes)?;
            if id == s.session {
                s.packet(&v, &bytes)?
            }
        } else if cmd == "seek" && id > s.session {
            s.session = id;
            s.pending = None;
            s.sample.clear();
            s.position = number(&v, "position_ms")?.min(s.duration);
            s.schedule(true)
        } else if id == s.session {
            match cmd {
                "export" => {
                    let format = v["format"].as_str().context("Missing format")?;
                    let text = store::render(&s.cache, format)?;
                    println!(
                        "{}",
                        json!({"event":"export","session":id,"language":s.lang,"format":format,"text":text,"count":s.cache.values().map(Vec::len).sum::<usize>(),"complete":s.cache.len() as u64==s.duration.div_ceil(STEP)})
                    );
                }
                "tick" => {
                    if s.lang == "auto" {
                        continue;
                    }
                    let old_goal = (s.position + s.lead).div_ceil(STEP);
                    s.position = number(&v, "position_ms")?.min(s.duration);
                    for i in old_goal..(s.position + s.lead).div_ceil(STEP) {
                        if let Some(cues) = s.cache.get(&(i * STEP)) {
                            s.emit(i * STEP, cues, true)
                        }
                    }
                    s.schedule(false)
                }
                "cancel" => {
                    stream = None;
                    println!("{}", json!({"event":"cancelled","session":id}))
                }
                _ => bail!("Unexpected command or seek session"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn word(text: &str, start: f32, end: f32) -> tinyasr::Word {
        tinyasr::Word {
            text: text.into(),
            start,
            end,
            join: false,
        }
    }
    #[test]
    fn seam_has_one_owner() {
        let left = compose([word("Hello", 9.8, 10.2)].into_iter(), 0, 0, 10000);
        let right = compose([word("Hello", 1., 1.4)].into_iter(), 8800, 10000, 20000);
        assert!(left.is_empty());
        assert_eq!(right.len(), 1);
        assert_eq!(right[0]["start_ms"], 10000);
        assert_eq!(right[0]["end_ms"], 11000);
    }
    #[test]
    fn readable_cues() {
        let words = (0..40).map(|i| word("speaker", i as f32 * 0.24, (i + 1) as f32 * 0.24));
        let cues = compose(words, 0, 0, 10000);
        let mut last = 0;
        let mut count = 0;
        for cue in cues {
            let start = cue["start_ms"].as_u64().unwrap();
            let end = cue["end_ms"].as_u64().unwrap();
            assert!(start >= last && (1000..=7000).contains(&(end - start)));
            let text = cue["text"].as_str().unwrap();
            assert!(text.lines().count() <= 2 && text.lines().all(|l| l.chars().count() <= 42));
            last = end;
            count += text.split_whitespace().count();
        }
        assert_eq!(count, 40);
    }
    #[test]
    fn short_tail_uses_available_time() {
        let cues = compose([word("End.", 9.8, 9.9)].into_iter(), 0, 0, 10000);
        assert_eq!(cues[0]["start_ms"], 9000);
        assert_eq!(cues[0]["end_ms"], 10000);
    }
}
