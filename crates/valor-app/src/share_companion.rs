// Never accept a player path or a signed URL from a controller.
use super::*;
use valor_player::{PlaybackState, PlayerCommand, PlayerSnapshot};

const BAD: &str = "400 Bad Request";
const DENIED: &str = "403 Forbidden";
const GONE: &str = "404 Not Found";
const BUSY: &str = "409 Conflict";

#[derive(Default)]
pub(super) struct Bridge {
    pin: String,
    cached_path: Option<(PathBuf, u64, String)>,
    current: State,
    pending: Option<Pending>,
    rooms: HashMap<String, Room>,
    desktop_room: String,
}
struct Pending {
    token: String,
    request: Request,
    expires: std::time::Instant,
    ack: std::sync::mpsc::SyncSender<bool>,
}
struct Room {
    host: String,
    state: State,
    guests: HashMap<String, i64>,
    touched: i64,
}
#[derive(Deserialize)]
struct Packet {
    nonce: String,
    ciphertext: String,
}
#[derive(Deserialize)]
struct Request {
    action: String,
    #[serde(default)]
    pin: String,
    #[serde(default)]
    code: String,
    #[serde(default)]
    fp: String,
    #[serde(default)]
    seconds: f64,
    #[serde(default)]
    playing: bool,
}
#[derive(Default, Clone, Serialize)]
struct State {
    fp: String,
    seconds: f64,
    duration: f64,
    playing: bool,
    code: String,
    participants: usize,
}
pub(crate) struct Dispatch {
    pub command: PlayerCommand,
    ack: std::sync::mpsc::SyncSender<bool>,
}
impl Dispatch {
    pub fn finish(self, send: impl FnOnce(PlayerCommand) -> bool) {
        let _ = self.ack.send(send(self.command));
    }
}
fn permitted<'a>(
    s: &'a ValorShareSnapshot,
    token: &str,
    fp: &str,
    now: i64,
) -> Option<&'a MediaItem> {
    s.sessions.get(token).filter(|v| v.expires_at > now)?;
    let auth = ParsedAuth {
        session_token: Some(token.into()),
        creds: None,
        stream_st: None,
    };
    let (it, rule) = authorized_item(s, now, &auth, fp)?;
    let path = Path::new(&it.file_path);
    (!rule.one_play_only
        && !it.is_missing
        && path.is_absolute()
        && valor_core::path_utils::audio_mime(path).is_none())
    .then_some(it)
}
impl ValorShareManager {
    pub(crate) fn mobile_guests(&self, code: &str) -> usize {
        self.snapshot
            .read()
            .bridge
            .rooms
            .get(code)
            .map_or(0, |room| room.guests.len())
    }

    pub(crate) fn companion_tick(
        &self,
        pin: &str,
        code: &str,
        player: &PlayerSnapshot,
    ) -> Option<Dispatch> {
        let mut s = self.snapshot.write();
        if s.bridge.pin != pin {
            s.bridge.pending = None;
            s.bridge.pin = pin.into();
        }
        let active_path = player.path.as_ref().filter(|_| {
            matches!(
                player.state,
                PlaybackState::Playing
                    | PlaybackState::Paused
                    | PlaybackState::Seeking
                    | PlaybackState::Buffering
            )
        });
        // Re-resolve only when playback or the catalog changes.
        let fp = if let Some(path) = active_path {
            if let Some((_, _, id)) = s
                .bridge
                .cached_path
                .as_ref()
                .filter(|(p, revision, _)| p == path && *revision == s.revision)
            {
                id.clone()
            } else {
                let id = s
                    .items
                    .iter()
                    .find(|it| Path::new(&it.file_path) == path)
                    .map(|it| it.fingerprint.clone())
                    .unwrap_or_default();
                s.bridge.cached_path = Some((path.clone(), s.revision, id.clone()));
                id
            }
        } else {
            String::new()
        };
        let now = chrono::Utc::now().timestamp();
        let current = State {
            fp: fp.clone(),
            seconds: player.position_secs.max(0.),
            duration: player.duration_secs.max(0.),
            playing: player.state == PlaybackState::Playing,
            ..Default::default()
        };
        s.bridge.current = current.clone();
        if s.bridge.desktop_room != code {
            let old = std::mem::take(&mut s.bridge.desktop_room);
            if !old.is_empty() {
                s.bridge.rooms.remove(&old);
            }
            s.bridge.desktop_room = code.into();
        }
        if !code.is_empty() {
            let room = s.bridge.rooms.entry(code.into()).or_insert_with(|| Room {
                host: String::new(),
                state: State::default(),
                guests: HashMap::new(),
                touched: now,
            });
            room.state = current;
            room.state.code = code.into();
            room.touched = now;
            room.guests.retain(|_, t| now - *t < 15);
        }
        let pending = s.bridge.pending.take()?;
        let req = pending.request;
        if pin.is_empty() || pending.expires < std::time::Instant::now() || req.pin != pin {
            return None;
        }
        let item = permitted(&s, &pending.token, &req.fp, now)?;
        let token = player.token;
        let seconds = if item.duration > 0. {
            req.seconds.min(item.duration)
        } else {
            req.seconds
        };
        let command = match req.action.as_str() {
            "open" => PlayerCommand::Open {
                paths: vec![PathBuf::from(&item.file_path)],
                start_index: 0,
                start_position_secs: seconds,
                origin: Default::default(),
                server_started: false,
            },
            _ if fp != req.fp => return None,
            "play" => PlayerCommand::Play { token },
            "pause" => PlayerCommand::Pause { token },
            "seek" => PlayerCommand::Seek {
                token,
                seconds,
                exact: true,
            },
            _ => return None,
        };
        Some(Dispatch {
            command,
            ack: pending.ack,
        })
    }
}

pub(super) fn handle(
    stream: &mut TcpStream,
    snapshot: &Arc<RwLock<ValorShareSnapshot>>,
    headers: &HashMap<String, String>,
    body: &[u8],
    now: i64,
) {
    match exchange(snapshot, headers, body, now) {
        Ok(json) => write_json_gz(stream, "200 OK", &json, false),
        Err(status) => write_simple(
            stream,
            status,
            "text/plain",
            b"Companion request unavailable",
        ),
    }
}

fn exchange(
    snapshot: &Arc<RwLock<ValorShareSnapshot>>,
    headers: &HashMap<String, String>,
    body: &[u8],
    now: i64,
) -> Result<serde_json::Value, &'static str> {
    if body.len() > 8192 {
        return Err(BAD);
    }
    let token = headers.get("x-valor-token").ok_or(DENIED)?;
    let key = snapshot
        .read()
        .sessions
        .get(token)
        .filter(|v| v.expires_at > now)
        .ok_or(DENIED)?
        .aead_key;
    let packet: Packet = serde_json::from_slice(body).map_err(|_| BAD)?;
    let data = aead_open(
        &key,
        b"valor-companion-v1",
        &packet.nonce,
        &packet.ciphertext,
    )
    .map_err(|_| DENIED)?;
    let req: Request = serde_json::from_slice(&data).map_err(|_| BAD)?;
    if !(0.0..=31_536_000.).contains(&req.seconds) || req.code.len() > 16 {
        return Err(BAD);
    }
    let mut s = snapshot.write();
    let session = s
        .sessions
        .get_mut(token)
        .filter(|v| v.expires_at > now && v.aead_key == key)
        .ok_or(DENIED)?;
    if req.action != "state" && req.action != "watch" {
        let mut seen = session.companion_nonces.lock();
        if seen.len() >= 65536 || !seen.insert(packet.nonce.clone()) {
            return Err(BUSY);
        }
    }
    s.bridge.rooms.retain(|_, room| now - room.touched < 45);
    let reply = match req.action.as_str() {
        "state" | "open" | "play" | "pause" | "seek" => {
            if s.bridge.pin.is_empty() || s.bridge.pin != req.pin {
                return Err(DENIED);
            }
            let mut state = s.bridge.current.clone();
            if permitted(&s, token, &state.fp, now).is_none() {
                state = State::default();
            }
            if req.action != "state" {
                if permitted(&s, token, &req.fp, now).is_none() {
                    return Err(DENIED);
                }
                if req.action != "open" && req.fp != state.fp {
                    return Err(BUSY);
                }
                if s.bridge.pending.is_some() {
                    return Err(BUSY);
                }
                let (tx, rx) = std::sync::mpsc::sync_channel(1);
                s.bridge.pending = Some(Pending {
                    token: token.clone(),
                    request: req,
                    expires: std::time::Instant::now() + Duration::from_secs(2),
                    ack: tx,
                });
                drop(s);
                if rx.recv_timeout(Duration::from_secs(3)) != Ok(true) {
                    return Err(BUSY);
                }
            }
            state
        }
        "create" => {
            let duration = permitted(&s, token, &req.fp, now).ok_or(DENIED)?.duration;
            if s.bridge.rooms.len() >= 64 {
                return Err(BUSY);
            }
            let code = generate_random_hex(5).to_uppercase();
            let state = State {
                fp: req.fp,
                seconds: req.seconds,
                playing: req.playing,
                duration,
                code: code.clone(),
                participants: 1,
            };
            s.bridge.rooms.retain(|_, r| r.host != *token);
            s.bridge.rooms.insert(
                code,
                Room {
                    host: token.clone(),
                    state: state.clone(),
                    guests: HashMap::new(),
                    touched: now,
                },
            );
            state
        }
        "leave" => {
            if let Some(room) = s.bridge.rooms.get_mut(&req.code) {
                if room.host == *token {
                    s.bridge.rooms.remove(&req.code);
                } else {
                    room.guests.remove(token);
                }
            }
            State::default()
        }
        "join" | "watch" | "publish" => {
            let existing = s.bridge.rooms.get(&req.code).ok_or(GONE)?;
            let fp = &existing.state.fp;
            if !existing.host.is_empty() && permitted(&s, &existing.host, fp, now).is_none() {
                return Err(GONE);
            }
            permitted(&s, token, fp, now).ok_or(DENIED)?;
            let room = s.bridge.rooms.get_mut(&req.code).ok_or(GONE)?;
            room.guests.retain(|_, t| now - *t < 15);
            if req.action == "publish" {
                if room.host != *token || room.state.fp != req.fp {
                    return Err(DENIED);
                }
                room.state.seconds = req.seconds;
                room.state.playing = req.playing;
                room.touched = now;
            } else {
                if room.host == *token {
                    return Err(BUSY);
                }
                if req.action == "watch" && !room.guests.contains_key(token) {
                    return Err(GONE);
                }
                if room.guests.len() >= 32 && !room.guests.contains_key(token) {
                    return Err(BUSY);
                }
                room.guests.insert(token.clone(), now);
            }
            let desktop_count = s
                .sync_rooms
                .get(&req.code)
                .map_or(1, |r| r.participants.len().max(1));
            let room = s.bridge.rooms.get_mut(&req.code).ok_or(GONE)?;
            room.state.participants = room.guests.len() + desktop_count;
            room.state.clone()
        }
        _ => return Err(BAD),
    };
    let data = serde_json::to_vec(&reply).map_err(|_| BAD)?;
    let (nonce, ciphertext) = aead_seal(&key, packet.nonce.as_bytes(), &data).map_err(|_| BAD)?;
    Ok(serde_json::json!({"encrypted":true,"nonce":nonce,"ciphertext":ciphertext}))
}
