mod engine;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};
fn root() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("VALOR_TRANSLATE_DIR") {
        ensure!(!p.is_empty(), "Empty translation directory");
        return Ok(p.into());
    }
    Ok(directories::BaseDirs::new()
        .context("No data directory")?
        .data_local_dir()
        .join("Valor/translation"))
}
fn catalog() -> Value {
    serde_json::from_str(include_str!("../packs.json")).unwrap()
}
fn pack(pair: &str) -> Result<(PathBuf, Value)> {
    let mut packs = catalog();
    let data = packs
        .get_mut(pair)
        .context("Unsupported direction. Run models list")?
        .take();
    Ok((
        root()?
            .join("models")
            .join(pair)
            .join(data["revision"].as_str().unwrap()),
        data,
    ))
}
fn verify(path: &Path, spec: &Value) -> Result<()> {
    let mut f = File::open(path)?;
    ensure!(spec[0] == f.metadata()?.len(), "Size mismatch");
    let mut hash = Sha256::new();
    std::io::copy(&mut f, &mut hash)?;
    ensure!(
        spec[1] == format!("{:x}", hash.finalize()),
        "SHA-256 mismatch"
    );
    Ok(())
}
fn check(dir: &Path, data: &Value) -> Result<()> {
    for (name, spec) in data["files"].as_object().unwrap() {
        verify(&dir.join(name), spec)?
    }
    Ok(())
}
async fn install(dir: &Path, data: &Value) -> Result<()> {
    let client = reqwest::Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(45))
        .build()?;
    fs::create_dir_all(dir)?;
    for (name, spec) in data["files"].as_object().unwrap() {
        let path = dir.join(name);
        if verify(&path, spec).is_ok() {
            continue;
        }
        let url = format!(
            "https://huggingface.co/{}/resolve/{}/{}",
            data["repo"].as_str().unwrap(),
            data["revision"].as_str().unwrap(),
            name
        );
        for attempt in 1..=3 {
            let result:Result<()>=async{
 let mut file=tempfile::NamedTempFile::new_in(dir)?;
 let mut res=client.get(&url).send().await?.error_for_status()?;
 let total=spec[0].as_u64().unwrap();
 let mut count=0;
 let mut last=None;
 while let Some(bytes)=res.chunk().await?{
 count+=bytes.len() as u64;
 ensure!(count<=total,"Unexpected download length");
 file.write_all(&bytes)?;
 let percent=count*100/total;
 if last!=Some(percent){println!("{}",json!({"event":"progress","file":name,"percent":percent,"bytes":count,"total":total}));last=Some(percent)}
 }
 file.as_file().sync_all()?;
 verify(file.path(),spec)?;
 file.persist(&path)?;
 Ok(())
 }.await;
            match result {
                Ok(()) => break,
                Err(e) if attempt == 3 => return Err(e),
                Err(_) => {
                    println!("{}", json!({"event":"retry","file":name}));
                    tokio::time::sleep(Duration::from_secs(attempt)).await
                }
            }
        }
    }
    check(dir, data)
}
async fn run() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["serve", "--stdio"] => return engine::serve(),
        ["version"] | ["--version"] => println!(
            "{}",
            json!({"version":env!("CARGO_PKG_VERSION"),"protocol":1,"engine":"CTranslate2","compute":"int8"})
        ),
        ["models", "list"] => {
            for (pair, data) in catalog().as_object().unwrap() {
                let (dir, _) = pack(pair)?;
                let bytes = data["files"]
                    .as_object()
                    .unwrap()
                    .values()
                    .map(|v| v[0].as_u64().unwrap())
                    .sum::<u64>();
                println!(
                    "{}",
                    json!({"event":"pack","pair":pair,"bytes":bytes,"installed":check(&dir,data).is_ok(),"license":data["license"],"revision":data["revision"]})
                );
            }
        }
        ["models", cmd @ ("install" | "verify" | "remove"), pair] => {
            let (dir, data) = pack(pair)?;
            let base = root()?;
            fs::create_dir_all(&base)?;
            let lock = File::options()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(base.join(".lock"))?;
            lock.try_lock().context("Pack operation in progress")?;
            let event = match *cmd {
                "install" => {
                    tokio::select! {r=install(&dir,&data)=>r?,_=tokio::signal::ctrl_c()=>bail!("Download cancelled")};
                    "installed"
                }
                "verify" => {
                    check(&dir, &data)?;
                    "verified"
                }
                _ => {
                    for name in data["files"].as_object().unwrap().keys() {
                        let p = dir.join(name);
                        if p.try_exists()? {
                            fs::remove_file(p)?
                        }
                    }
                    "removed"
                }
            };
            println!("{}", json!({"event":event,"pair":pair}));
        }
        [] | ["--help"] => println!(
            "valor-subtitles-translate models list | models <install|verify|remove> <pair> | serve --stdio | version"
        ),
        _ => bail!("Invalid arguments. See --help"),
    }
    Ok(())
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    match run().await {
        Ok(()) => 0.into(),
        Err(e) => {
            println!("{}", json!({"event":"error","message":format!("{e:#}")}));
            1.into()
        }
    }
}
