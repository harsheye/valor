use super::*;
use std::fs;

pub(super) fn root(v: &Value, duration: u64) -> Result<Option<PathBuf>> {
    let Some(id) = v["media_id"].as_str() else {
        return Ok(None);
    };
    ensure!(!id.trim().is_empty(), "Empty media ID");
    let base = match std::env::var_os("VALOR_ASR_CACHE_DIR") {
        Some(p) => PathBuf::from(p),
        None => directories::BaseDirs::new()
            .context("Missing data directory")?
            .data_local_dir()
            .join("Valor/subtitles/generated"),
    };
    let key = json!([
        1,
        id,
        v["audio_track"],
        duration,
        tinyasr::version(),
        STEP,
        PAD
    ]);
    Ok(Some(base.join(digest(&key))))
}
fn digest(v: &Value) -> String {
    format!("{:x}", Sha256::digest(v.to_string().as_bytes()))
}
pub(super) fn language_dir(root: &Path, code: &str) -> Result<PathBuf> {
    let packs = catalog()?;
    let p = resolve(&packs, code)?;
    ensure!(
        p.file.ends_with(".tzf.gz") && p.codes.iter().any(|c| c == code),
        "Use a selectable language code"
    );
    Ok(root.join(digest(&json!([
        code,
        p.file,
        p.hash,
        resolve(&packs, "silero-vad")?.hash
    ]))))
}
pub(super) fn save(path: &Path, v: &Value) -> Result<()> {
    let dir = path.parent().context("Missing parent")?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut tmp, &json!({"data":v,"digest":digest(v)}))?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}
pub(super) fn read(path: &Path) -> Option<Value> {
    let mut v: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    (v["digest"] == digest(&v["data"])).then(|| v["data"].take())
}
pub(super) fn restore(dir: &Path, duration: u64) -> Result<BTreeMap<u64, Vec<Value>>> {
    let mut out = BTreeMap::new();
    if !dir.try_exists()? {
        return Ok(out);
    }
    for item in fs::read_dir(dir)? {
        let path = item?.path();
        let Some(at) = path
            .file_stem()
            .and_then(|x| x.to_str()?.parse::<u64>().ok())
        else {
            continue;
        };
        if at >= duration
            || !at.is_multiple_of(STEP)
            || path.extension().is_none_or(|e| e != "json")
        {
            continue;
        }
        if let Some(v) = read(&path)
            && v["start_ms"] == at
            && v["end_ms"] == (at + STEP).min(duration)
            && let Some(cues) = v["cues"].as_array()
        {
            out.insert(at, cues.clone());
        }
    }
    Ok(out)
}

fn timestamp(t: u64, vtt: bool) -> String {
    format!(
        "{:02}:{:02}:{:02}{}{:03}",
        t / 3600000,
        t / 60000 % 60,
        t / 1000 % 60,
        if vtt { '.' } else { ',' },
        t % 1000
    )
}
pub(super) fn render(cache: &BTreeMap<u64, Vec<Value>>, format: &str) -> Result<String> {
    ensure!(matches!(format, "srt" | "vtt"), "Expected srt or vtt");
    let vtt = format == "vtt";
    let mut output = if vtt {
        "WEBVTT\n\n".to_owned()
    } else {
        String::new()
    };
    for (i, c) in cache.values().flatten().enumerate() {
        let text = c["text"]
            .as_str()
            .context("Missing cue text")?
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        if !vtt {
            output.push_str(&format!("{}\n", i + 1))
        }
        output.push_str(&format!(
            "{} --> {}\n{text}\n\n",
            timestamp(number(c, "start_ms")?, vtt),
            timestamp(number(c, "end_ms")?, vtt)
        ));
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn silent_range_survives_reload_and_corruption_is_skipped() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("0.json");
        save(&path, &json!({"start_ms":0,"end_ms":10000,"cues":[]}))?;
        assert_eq!(restore(dir.path(), 20000)?.get(&0), Some(&Vec::new()));
        fs::write(path, b"truncated")?;
        assert!(restore(dir.path(), 20000)?.is_empty());
        Ok(())
    }
    #[test]
    fn formats_long_timestamps_and_text() -> Result<()> {
        let cache = BTreeMap::from([(
            36000000,
            vec![json!({"start_ms":36001234,"end_ms":36003234,"text":"A & B\n<hello>"})],
        )]);
        assert_eq!(
            render(&cache, "vtt")?,
            "WEBVTT\n\n10:00:01.234 --> 10:00:03.234\nA &amp; B\n&lt;hello&gt;\n\n"
        );
        assert!(render(&cache, "srt")?.starts_with("1\n10:00:01,234 --> 10:00:03,234\n"));
        assert!(render(&cache, "ass").is_err());
        Ok(())
    }
    #[test]
    fn isolate_media_and_languages() -> Result<()> {
        let a = root(&json!({"media_id":"one","audio_track":0}), 20000)?.unwrap();
        let b = root(&json!({"media_id":"two","audio_track":0}), 20000)?.unwrap();
        assert_ne!(a, b);
        assert_ne!(language_dir(&a, "en")?, language_dir(&a, "ru")?);
        assert!(root(&json!({}), 20000)?.is_none());
        Ok(())
    }
}
