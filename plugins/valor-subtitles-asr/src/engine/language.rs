use super::*;

pub(super) fn candidates() -> Result<Vec<String>> {
    let dir = directory()?;
    let mut seen = std::collections::HashSet::new();
    let mut codes = vec![];
    for p in catalog()? {
        if !p.file.ends_with(".tzf.gz") || !dir.join(p.file).is_file() {
            continue;
        }
        for code in p.codes {
            let base = code.split('-').next().unwrap().to_string();
            if seen.insert(base.clone()) {
                codes.push(if base == "ku" { base } else { code })
            }
        }
    }
    ensure!(!codes.is_empty(), "Install a speech pack first");
    Ok(codes)
}
pub(super) fn detect(pcm: &[f32], codes: &[String]) -> Result<(String, f32)> {
    let dir = directory()?;
    let packs = catalog()?;
    let mut lid = tinyasr::lid::Model::from_bytes(&unpack(&dir, resolve(&packs, "tinylid")?)?)
        .map_err(anyhow::Error::msg)?;
    lid.set_vad(&unpack(&dir, resolve(&packs, "silero-vad")?)?)
        .map_err(anyhow::Error::msg)?;
    lid.detect(pcm, &codes.iter().map(String::as_str).collect::<Vec<_>>())
        .context("No speech detected. Seek to dialogue or choose a language.")
}
pub(super) fn decision(root: &Path, codes: &[String]) -> Result<PathBuf> {
    let packs = catalog()?;
    let hash = Sha256::digest(
        json!([
            codes,
            resolve(&packs, "tinylid")?.hash,
            resolve(&packs, "silero-vad")?.hash
        ])
        .to_string()
        .as_bytes(),
    );
    Ok(root.join(format!("auto-{hash:x}.json")))
}
