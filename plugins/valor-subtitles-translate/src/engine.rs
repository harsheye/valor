use super::*;
use ct2rs::{ComputeType, Config, Tokenizer, TranslationOptions, Translator};
use sentencepiece_rs::SentencePieceProcessor as Sp;
use std::io::{self, BufRead, Read};

struct Pieces {
    src: Sp,
    dst: Sp,
}
impl Tokenizer for Pieces {
    fn encode(&self, input: &str) -> Result<Vec<String>> {
        let mut pieces = self.src.encode(input)?;
        pieces.push("</s>".into());
        Ok(pieces)
    }
    fn decode(&self, tokens: Vec<String>) -> Result<String> {
        Ok(self.dst.decode(&tokens)?)
    }
}
#[derive(Default)]
struct Engine {
    loaded: Option<(String, Translator<Pieces>)>,
}
fn digest(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
fn normalize_clock(text: &str) -> String {
    let mut prev = None;
    let mut out = vec![];
    for word in text.split_whitespace() {
        let marker = word.trim_end_matches([',', '.', ';', '!', '?']);
        let suffix = &word[marker.len()..];
        let phrase = match (prev, marker) {
            (Some(1..=11), "AM") => Some("in the morning"),
            (Some(1..=4), "PM") => Some("in the afternoon"),
            (Some(5..=8), "PM") => Some("in the evening"),
            (Some(9..=11), "PM") => Some("at night"),
            _ => None,
        };
        out.push(
            phrase
                .map(|p| format!("{p}{suffix}"))
                .unwrap_or_else(|| word.to_owned()),
        );
        prev = word
            .split_once(':')
            .map_or(word, |(h, _)| h)
            .parse::<u8>()
            .ok();
    }
    out.join(" ")
}
fn boundary(words: &[&str], suggested: usize, low: usize, high: usize) -> usize {
    let best = suggested.clamp(low, high);
    if high == words.len() {
        return high;
    }
    (low.max(best.saturating_sub(2))..=high.min(best + 2))
        .filter(|&n| words[n - 1].ends_with([',', ';', ':', '،']))
        .min_by_key(|n| n.abs_diff(best))
        .unwrap_or(best)
}
impl Engine {
    fn sentence(&mut self, pair: &str, text: &str) -> Result<(String, bool)> {
        let (dir, data) = pack(pair)?;
        let cache = root()?
            .join("cache")
            .join(pair)
            .join(data["revision"].as_str().unwrap())
            .join("v2");
        let normalized;
        let text = if pair == "en-hi" {
            normalized = normalize_clock(text);
            normalized.as_str()
        } else {
            text
        };
        let key = digest(text);
        let path = cache.join(&key);
        if let Ok(bytes) = fs::read(&path)
            && let Ok(v) = serde_json::from_slice::<Value>(&bytes)
            && let Some(t) = v["translation"].as_str()
            && v["checksum"] == digest(&format!("{key}{t}"))
        {
            return Ok((t.into(), true));
        }
        if self.loaded.as_ref().is_none_or(|(p, _)| p != pair) {
            check(&dir, &data)
                .with_context(|| format!("Install or repair the {pair} translation pack"))?;
            let tokenizer = Pieces {
                src: Sp::open(dir.join("source.spm"))?,
                dst: Sp::open(dir.join("target.spm"))?,
            };
            let config = Config {
                compute_type: ComputeType::INT8,
                num_threads_per_replica: 2,
                ..Default::default()
            };
            self.loaded = None;
            let tr = Translator::with_tokenizer(&dir, tokenizer, &config)?;
            self.loaded = Some((pair.to_owned(), tr));
        }
        let options = TranslationOptions {
            beam_size: 4,
            max_decoding_length: 256,
            ..Default::default()
        };
        let translated = self
            .loaded
            .as_ref()
            .unwrap()
            .1
            .translate_batch(&[text], &options, None)?
            .pop()
            .context("Missing translation")?
            .0;
        ensure!(!translated.trim().is_empty(), "Empty translation");
        fs::create_dir_all(&cache)?;
        let mut tmp = tempfile::NamedTempFile::new_in(&cache)?;
        serde_json::to_writer(
            &mut tmp,
            &json!({"translation":translated,"checksum":digest(&format!("{key}{translated}"))}),
        )?;
        tmp.persist(path)?;
        Ok((translated, false))
    }
    fn translate(&mut self, v: &Value) -> Result<Value> {
        let source = v["source"].as_str().context("Missing source")?;
        let target = v["target"].as_str().context("Missing target")?;
        let pair = format!("{source}-{target}");
        pack(&pair)?;
        let cues = v["cues"].as_array().context("Missing cues")?;
        ensure!(cues.len() <= 256, "Batch exceeds 256 cues");
        let mut end = 0;
        let mut result = cues.clone();
        for cue in &mut result {
            let a = cue["start_ms"].as_u64().context("Missing start_ms")?;
            let b = cue["end_ms"].as_u64().context("Missing end_ms")?;
            ensure!(
                a >= end && b > a,
                "Cues must be ordered and non-overlapping"
            );
            end = b;
            let text = cue["text"].as_str().context("Missing text")?;
            ensure!(
                !text.trim().is_empty() && text.chars().count() <= 512,
                "Invalid cue length"
            );
            cue["original"] = cue["text"].take();
            cue["text"] = json!("");
        }
        let mut parts: Vec<(usize, String)> = vec![];
        let mut hits = 0;
        let mut sentences = 0;
        let mut flush = |parts: &mut Vec<(usize, String)>| -> Result<()> {
            if parts.is_empty() {
                return Ok(());
            }
            let joined = parts
                .iter()
                .map(|(_, s)| s.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let (t, cached) = self.sentence(&pair, &joined)?;
            sentences += 1;
            hits += usize::from(cached);
            let words = t.split_whitespace().collect::<Vec<_>>();
            let total = parts.iter().map(|(_, s)| s.chars().count()).sum::<usize>();
            let mut used = 0;
            let mut cursor = 0;
            let count = parts.len();
            for (i, (idx, part)) in parts.drain(..).enumerate() {
                used += part.chars().count();
                let split = (used * words.len() + total / 2) / total;
                let next = if words.len() >= count {
                    boundary(&words, split, cursor + 1, words.len() - (count - i - 1))
                } else {
                    split
                };
                let piece = words[cursor..next].join(" ");
                let before = result[idx]["text"].as_str().unwrap();
                result[idx]["text"] = json!(format!("{before} {piece}").trim());
                cursor = next;
            }
            Ok(())
        };
        for (i, cue) in cues.iter().enumerate() {
            let text = cue["text"]
                .as_str()
                .unwrap()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if i > 0
                && (cue["start_ms"].as_u64().unwrap() - cues[i - 1]["end_ms"].as_u64().unwrap()
                    > 1200
                    || parts.iter().map(|p| p.1.len()).sum::<usize>() + text.len() > 600)
            {
                flush(&mut parts)?
            }
            for token in text.split_whitespace() {
                if let Some((idx, s)) = parts.last_mut()
                    && *idx == i
                {
                    s.push(' ');
                    s.push_str(token)
                } else {
                    parts.push((i, token.into()))
                }
                if token
                    .trim_end_matches(['"', '”', '’', ')'])
                    .ends_with(['.', '!', '?', '。', '？', '！', '।', '…'])
                {
                    flush(&mut parts)?
                }
            }
        }
        let mut consumed = cues.len();
        if v["final"] == false && !parts.is_empty() {
            consumed = parts[0].0;
            while consumed > 0
                && !cues[consumed - 1]["text"]
                    .as_str()
                    .unwrap()
                    .trim_end()
                    .ends_with(['.', '!', '?', '。', '？', '！', '।', '…'])
                && cues[consumed]["start_ms"].as_u64().unwrap()
                    - cues[consumed - 1]["end_ms"].as_u64().unwrap()
                    <= 1200
            {
                consumed -= 1
            }
            if consumed == 0 && cues.len() >= 8 {
                flush(&mut parts)?;
                consumed = cues.len()
            }
        } else {
            flush(&mut parts)?
        }
        result.truncate(consumed);
        Ok(
            json!({"event":"translated","session":v["session"],"source":source,"target":target,"cues":result,"sentences":sentences,"cache_hits":hits,"consumed":consumed}),
        )
    }
}
pub fn serve() -> Result<()> {
    let mut engine = Engine::default();
    let mut input = io::stdin().lock();
    loop {
        let mut line = String::new();
        if (&mut input).take(1048577).read_line(&mut line)? == 0 {
            return Ok(());
        }
        ensure!(line.len() <= 1048576, "Frame too large");
        let v: Value = serde_json::from_str(&line)?;
        match v["command"].as_str() {
            Some("shutdown") => return Ok(()),
            Some("translate") => match engine.translate(&v) {
                Ok(event) => println!("{event}"),
                Err(e) => println!(
                    "{}",
                    json!({"event":"error","session":v["session"],"message":format!("{e:#}")})
                ),
            },
            _ => println!("{}", json!({"event":"error","message":"Unknown command"})),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clock() {
        assert_eq!(
            normalize_clock("at 7 AM, later at 5 PM."),
            "at 7 in the morning, later at 5 in the evening."
        );
        assert_eq!(
            normalize_clock("I AM ready at 12 PM."),
            "I AM ready at 12 PM."
        );
    }
    #[test]
    fn incomplete() {
        let mut e = Engine::default();
        let mut r = json!({"source":"en","target":"fr","final":false,"cues":[{"start_ms":10,"end_ms":1000,"text":"To be continued"}]});
        assert_eq!(e.translate(&r).unwrap()["consumed"], 0);
        r["cues"][0]["start_ms"] = json!(2000);
        assert!(e.translate(&r).is_err());
        assert!(pack("../en-fr").is_err());
    }
    #[test]
    fn clause_boundary() {
        let words = ["on", "se", "voit", "demain,", "à", "Paris."];
        assert_eq!(boundary(&words, 3, 1, 5), 4);
    }
}
