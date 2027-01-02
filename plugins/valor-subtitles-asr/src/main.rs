mod engine;
use anyhow::{Context, Result, bail, ensure};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

struct Pack {
    file: String,
    codes: Vec<String>,
    bytes: u64,
    hash: String,
    url: String,
}
fn catalog() -> Result<Vec<Pack>> {
    let mut packs = Vec::new();
    for row in csv::Reader::from_reader(include_bytes!("../packs.csv").as_slice()).records() {
        let r = row?;
        ensure!(&r[5] == "10", "Unsupported model revision");
        packs.push(Pack {
            file: r[0].into(),
            codes: r[1].split_whitespace().map(String::from).collect(),
            bytes: r[2].parse()?,
            hash: r[4].into(),
            url: r[6].into(),
        });
    }
    Ok(packs)
}
fn resolve<'a>(packs: &'a [Pack], key: &str) -> Result<&'a Pack> {
    packs
        .iter()
        .find(|p| p.file == key || p.codes.iter().any(|c| c.eq_ignore_ascii_case(key)))
        .context("Unknown pack. Run models list for exact filenames and language codes")
}
impl Pack {
    fn status(&self, dir: &Path) -> Result<&'static str> {
        let path = dir.join(&self.file);
        if !path.try_exists()? {
            return Ok("missing");
        }
        let mut f = File::open(path)?;
        if f.metadata()?.len() != self.bytes {
            return Ok("corrupt");
        }
        let mut hash = Sha256::new();
        std::io::copy(&mut f, &mut hash)?;
        Ok(if format!("{:x}", hash.finalize()) == self.hash {
            "verified"
        } else {
            "corrupt"
        })
    }
    async fn download(&self, dir: &Path, client: &reqwest::Client) -> Result<()> {
        let mut response = client.get(&self.url).send().await?.error_for_status()?;
        ensure!(response.status() == 200, "Expected full download");
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        let mut hash = Sha256::new();
        let mut received = 0;
        let mut previous = None;
        while let Some(chunk) = response.chunk().await? {
            received += chunk.len() as u64;
            ensure!(received <= self.bytes, "Oversized pack");
            tmp.write_all(&chunk)?;
            hash.update(&chunk);
            let percent = received * 100 / self.bytes;
            if previous != Some(percent) {
                println!(
                    "{}",
                    json!({"event":"progress","file":self.file,"received":received,"total":self.bytes,"percent":percent})
                );
                previous = Some(percent);
            }
        }
        ensure!(
            received == self.bytes && format!("{:x}", hash.finalize()) == self.hash,
            "Pack size or SHA-256 mismatch"
        );
        tmp.as_file().sync_all()?;
        tmp.persist(dir.join(&self.file))?;
        Ok(())
    }
    async fn install(&self, dir: &Path) -> Result<()> {
        if self.status(dir)? == "verified" {
            println!("{}", json!({"event":"cached","file":self.file}));
            return Ok(());
        }
        let client = reqwest::Client::builder()
            .https_only(true)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30))
            .build()?;
        for attempt in 1..=3 {
            println!(
                "{}",
                json!({"event":"downloading","file":self.file,"attempt":attempt,"total":self.bytes})
            );
            match self.download(dir, &client).await {
                Ok(()) => {
                    println!("{}", json!({"event":"installed","file":self.file}));
                    return Ok(());
                }
                Err(e) if attempt < 3 => {
                    println!(
                        "{}",
                        json!({"event":"retry","file":self.file,"message":e.to_string()})
                    );
                    tokio::time::sleep(Duration::from_secs(attempt)).await;
                }
                Err(e) => return Err(e),
            }
        }
        unreachable!()
    }
}
fn directory() -> Result<PathBuf> {
    if let Some(d) = std::env::var_os("VALOR_ASR_MODEL_DIR") {
        ensure!(!d.is_empty(), "Empty model directory");
        return Ok(d.into());
    }
    Ok(directories::BaseDirs::new()
        .context("Missing application data directory")?
        .data_local_dir()
        .join("Valor/models/tinyasr"))
}
async fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let packs = catalog()?;
    let dir = directory()?;
    match args.as_slice() {
        ["serve", "--stdio"] => return tokio::task::spawn_blocking(engine::serve).await?,
        ["version"] | ["--version"] => println!(
            "{}",
            json!({"version":env!("CARGO_PKG_VERSION"),"protocol":1,"minimum_runtime":10})
        ),
        [] | ["--help"] => println!(
            "valor-subtitles-asr models list | models <install|verify|remove> <code|filename> | serve --stdio | version"
        ),
        ["models", "list"] => {
            for p in &packs {
                println!(
                    "{}",
                    json!({"event":"pack","file":p.file,"codes":p.codes,"bytes":p.bytes,"sha256":p.hash,"status":p.status(&dir)?,"requires":if p.file.ends_with(".tzf.gz"){vec!["silero-vad"]}else{vec![]}})
                );
            }
        }
        ["models", cmd @ ("install" | "remove" | "verify"), key] => {
            let p = resolve(&packs, key)?;
            if *cmd == "verify" {
                let status = p.status(&dir)?;
                println!(
                    "{}",
                    json!({"event":"verification","file":p.file,"status":status})
                );
                ensure!(status == "verified", "Run models install {key} to repair");
                return Ok(());
            }
            std::fs::create_dir_all(&dir)?;
            let lock = File::options()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(dir.join(".lock"))?;
            lock.try_lock()
                .context("Another pack operation is active")?;
            if *cmd == "remove" {
                if p.codes[0] == "silero-vad" {
                    ensure!(
                        !packs
                            .iter()
                            .any(|x| x.file.ends_with(".tzf.gz") && dir.join(&x.file).exists()),
                        "Remove speech packs before shared VAD"
                    );
                }
                std::fs::remove_file(dir.join(&p.file))?;
                println!(
                    "{}",
                    json!({"event":"removed","file":p.file,"codes":p.codes})
                );
            } else {
                if p.file.ends_with(".tzf.gz") {
                    resolve(&packs, "silero-vad")?.install(&dir).await?;
                }
                p.install(&dir).await?;
            }
        }
        _ => bail!("Invalid arguments. See --help"),
    }
    Ok(())
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    tokio::select! {
        biased;
        _=tokio::signal::ctrl_c()=>{println!("{}",json!({"event":"cancelled"}));130.into()}
        result=run()=>match result{
            Ok(())=>0.into(),
            Err(e)=>{println!("{}",json!({"event":"error","message":format!("{e:#}")}));1.into()}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pinned_inventory() -> Result<()> {
        let packs = catalog()?;
        assert_eq!(packs.len(), 40);
        let mut codes = std::collections::HashSet::new();
        for p in &packs {
            assert_eq!(
                p.url,
                format!(
                    "https://huggingface.co/TelegramMessenger/TinyASR/resolve/688bb321efd4609a4ff1378647faba0a6ce4e48e/models/{}",
                    p.file
                )
            );
            assert_eq!(Path::new(&p.file).components().count(), 1);
            assert_eq!(p.hash.len(), 64);
            assert!(p.hash.bytes().all(|c| c.is_ascii_hexdigit()));
            for code in &p.codes {
                assert!(codes.insert(code));
            }
        }
        assert_eq!(codes.len(), 97);
        assert_eq!(resolve(&packs, "EN")?.file, resolve(&packs, "uk")?.file);
        assert!(resolve(&packs, "../en").is_err());
        Ok(())
    }
    #[test]
    fn detects_damage() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut p = catalog()?.remove(0);
        p.bytes = 3;
        p.hash = format!("{:x}", Sha256::digest(b"abc"));
        assert_eq!(p.status(dir.path())?, "missing");
        for (data, status) in [("ab", "corrupt"), ("xyz", "corrupt"), ("abc", "verified")] {
            std::fs::write(dir.path().join(&p.file), data)?;
            assert_eq!(p.status(dir.path())?, status);
        }
        Ok(())
    }
}
