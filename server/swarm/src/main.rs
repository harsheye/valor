// One private process per collection. No inbound HTTP listener.
use anyhow::{ensure, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use librqbit::{AddTorrent, AddTorrentOptions, Session, SessionOptions};
use serde_json::{json, Value};
use std::{io::SeekFrom, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncSeekExt, BufReader},
    time::timeout,
};

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    let mut input = BufReader::new(tokio::io::stdin()).lines();
    let src = input.next_line().await?.unwrap_or_default();
    let mut dht = SessionOptions::default().dht;
    if let Some(config) = dht.as_mut() {
        config.persistence = None;
    }
    if std::env::var("VALOR_TORRENT_DHT").as_deref() == Ok("0") {
        dht = None;
    }
    let session = Session::new_with_opts(
        std::env::current_dir()?,
        SessionOptions {
            dht,
            persistence: None,
            fastresume: false,
            disable_local_service_discovery: true,
            ..Default::default()
        },
    )
    .await?;
    let add = if src.starts_with("magnet:?") {
        AddTorrent::from_url(&src)
    } else {
        AddTorrent::from_bytes(STANDARD.decode(src)?)
    };
    let limit = Duration::from_secs(90);
    let h = timeout(
        limit,
        session.add_torrent(
            add,
            Some(AddTorrentOptions {
                only_files: Some(vec![]),
                overwrite: true,
                ..Default::default()
            }),
        ),
    )
    .await??
    .into_handle()
    .ok_or_else(|| anyhow::anyhow!("Missing metadata"))?;
    timeout(limit, h.wait_until_initialized()).await??;
    let entries = h.with_metadata(|m| {
        m.file_infos
            .iter()
            .enumerate()
            .map(|(id, file)| {
                let name = file.relative_filename.to_string_lossy().replace('\\', "/");
                json!({ "id": id, "name": name, "size": file.len })
            })
            .collect::<Vec<_>>()
    })?;
    ensure!(entries.len() <= 20000);
    println!(
        "{}",
        json!({"seq": 0, "result": {
            "hash": h.info_hash().as_string(), "entries": entries
        }})
    );

    while let Some(line) = input.next_line().await? {
        let msg: Value = serde_json::from_str(&line)?;
        let handle = h.clone();
        let session = session.clone();
        tokio::spawn(async move {
            let result = request(&session, handle, &msg).await;
            println!("{}", json!({"seq": msg["seq"], "result": result.ok()}));
        });
    }
    Ok(())
}

async fn request(
    session: &std::sync::Arc<Session>,
    h: std::sync::Arc<librqbit::ManagedTorrent>,
    msg: &Value,
) -> Result<Value> {
    if msg["op"] == "stats" {
        let stats = h.stats();
        let (rate, peers) = stats
            .live
            .as_ref()
            .map(|live| {
                (
                    live.download_speed.as_bytes(),
                    live.snapshot.peer_stats.live,
                )
            })
            .unwrap_or_default();
        return Ok(json!({
           "rate": rate, "peers": peers, "files": stats.file_progress,
           "bytes": stats.progress_bytes, "total": stats.total_bytes
        }));
    }
    if msg["op"] == "focus" {
        let ids = serde_json::from_value(msg["ids"].clone())?;
        session.update_only_files(&h, &ids).await?;
        return Ok(Value::Bool(true));
    }
    let id = serde_json::from_value(msg["id"].clone())?;
    let start = serde_json::from_value(msg["start"].clone())?;
    let len: usize = serde_json::from_value(msg["len"].clone())?;
    ensure!(len <= 8 * 1024 * 1024);
    let mut stream = h.stream(id).await?;
    stream.seek(SeekFrom::Start(start)).await?;
    let mut data = vec![0; len];
    for buf in data.chunks_mut(256 * 1024) {
        stream.read_exact(buf).await?;
    }
    Ok(Value::String(STANDARD.encode(data)))
}
