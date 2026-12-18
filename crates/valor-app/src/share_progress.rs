// Mobile history is isolated from the host's personal watch history.
use super::*;

#[derive(Deserialize)]
struct Packet {
    nonce: String,
    ciphertext: String,
}

#[derive(Deserialize)]
struct Exchange {
    device: String,
    items: Vec<String>,
    updates: HashMap<String, Mark>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
struct Mark {
    seconds: f64,
    completed: bool,
    modified: i64,
}

type Marks = HashMap<String, Mark>;

pub(super) fn handle(
    stream: &mut TcpStream,
    snapshot: &Arc<RwLock<ValorShareSnapshot>>,
    headers: &HashMap<String, String>,
    body: &[u8],
    now: i64,
) {
    let result = exchange(snapshot, headers, body, now);
    match result {
        Ok(value) => write_json_gz(stream, "200 OK", &value, false),
        Err(status) => write_simple(stream, status, "text/plain", b"Progress sync unavailable"),
    }
}

fn exchange(
    snapshot: &Arc<RwLock<ValorShareSnapshot>>,
    headers: &HashMap<String, String>,
    body: &[u8],
    now: i64,
) -> Result<serde_json::Value, &'static str> {
    const BAD: &str = "400 Bad Request";
    const DENIED: &str = "401 Unauthorized";
    const IO: &str = "503 Service Unavailable";
    let token = headers.get("x-valor-token").ok_or(DENIED)?;
    let snap = snapshot.read();
    let session = snap
        .sessions
        .get(token)
        .filter(|s| s.expires_at > now)
        .ok_or(DENIED)?;
    let key = session.aead_key;
    let packet: Packet = serde_json::from_slice(body).map_err(|_| BAD)?;
    let plain = aead_open(
        &key,
        b"valor-progress-write-v1",
        &packet.nonce,
        &packet.ciphertext,
    )
    .map_err(|_| DENIED)?;
    let req: Exchange = serde_json::from_slice(&plain).map_err(|_| BAD)?;
    if req.items.len() > 128 || req.updates.len() > 128 || req.device.len() != 36 {
        return Err(BAD);
    }
    let auth = ParsedAuth {
        session_token: Some(token.clone()),
        creds: None,
        stream_st: None,
    };
    let mut allowed = Vec::new();
    for fp in &req.items {
        let Some((item, rule)) = authorized_item(&snap, now, &auth, fp) else {
            continue;
        };
        let owner = if rule.access_mode == "password" {
            &rule.username
        } else {
            &req.device
        };
        let identity = serde_json::to_vec(&(&snap.settings.instance_id, &rule.id, owner, fp))
            .map_err(|_| BAD)?;
        let id = hex::encode(ring::digest::digest(&ring::digest::SHA256, &identity));
        let desktop = snap.positions.get(fp).map(|p| Mark {
            seconds: p.position_secs,
            completed: p.completed,
            modified: p.updated_at.timestamp_millis(),
        });
        allowed.push((fp, id, item.duration, desktop));
    }
    drop(snap);
    #[cfg(test)]
    let dir = std::env::temp_dir().join(format!("valor-test-progress-{}", std::process::id()));
    #[cfg(not(test))]
    let dir = directories::ProjectDirs::from("com", "valor", "Valor")
        .ok_or(IO)?
        .data_local_dir()
        .join("mobile-progress");
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock();
    let mut reply = Marks::new();
    for (fp, id, duration, desktop) in allowed {
        let path = dir.join(id);
        let stored: Option<Mark> = match std::fs::read(&path) {
            Ok(data) => Some(serde_json::from_slice(&data).map_err(|_| IO)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return Err(IO),
        };
        let mut latest = stored.into_iter().chain(desktop).max_by_key(|m| m.modified);
        if let Some(mark) = req.updates.get(fp) {
            if mark.seconds < 0.0 || mark.modified <= 0 || mark.modified > (now + 300) * 1000 {
                return Err(BAD);
            }
            if latest
                .as_ref()
                .is_none_or(|old| mark.modified > old.modified)
            {
                let mut mark = mark.clone();
                if duration > 0.0 {
                    mark.seconds = mark.seconds.min(duration);
                }
                std::fs::create_dir_all(&dir).map_err(|_| IO)?;
                let mut tmp = tempfile::NamedTempFile::new_in(&dir).map_err(|_| IO)?;
                serde_json::to_writer(&mut tmp, &mark).map_err(|_| IO)?;
                tmp.persist(path).map_err(|_| IO)?;
                latest = Some(mark);
            }
        }
        if let Some(mark) = latest {
            reply.insert(fp.clone(), mark);
        }
    }
    let data = serde_json::to_vec(&reply).map_err(|_| IO)?;
    let (nonce, ciphertext) = aead_seal(&key, b"valor-progress-read-v1", &data).map_err(|_| IO)?;
    Ok(serde_json::json!({"encrypted": true, "nonce": nonce, "ciphertext": ciphertext}))
}
