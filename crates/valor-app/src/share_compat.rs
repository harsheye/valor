//! Automatic Jellyfin, Plex and read-only WebDAV responses on the existing Share listener.
//! No native peer tokens, host paths or host watch history cross this boundary.
use super::*;
use serde_json::{json, Value};
type Params = HashMap<String, String>;
const TICKS: u64 = 10_000_000;

#[derive(Default)]
pub(super) struct State {
    sessions: HashMap<String, Session>,
    playback: playback::Registry,
    attempts: HashMap<std::net::IpAddr, (i64, u32)>,
    history: HashMap<String, HashMap<String, Mark>>,
    catalogs: std::collections::VecDeque<CachedCatalog>,
    dav_logins: HashMap<[u8; 32], Session>,
}
struct CachedCatalog {
    revision: u64,
    active: Vec<usize>,
    grants: Vec<usize>,
    data: Arc<Catalog>,
}
#[derive(Clone)]
struct Session {
    name: String,
    user: String,
    grants: Vec<usize>,
    expires: i64,
    plex_only: bool,
}
#[derive(Clone, Copy, Default)]
struct Mark {
    ticks: u64,
    played: bool,
    favorite: bool,
    changed: i64,
}
fn id(key: &str) -> String {
    hex::encode(&ring::digest::digest(&ring::digest::SHA256, key.as_bytes()).as_ref()[..16])
}
fn token<'a>(h: &'a Params, q: &'a Params) -> Option<&'a str> {
    for k in ["x-emby-token", "x-mediabrowser-token", "x-plex-token"] {
        if let Some(t) = h.get(k) {
            return Some(t);
        }
    }
    for k in ["authorization", "x-emby-authorization"] {
        if let Some(s) = h.get(k) {
            let fields = s.split_once(' ').map_or(s.as_str(), |(_, v)| v);
            for field in fields.split(',') {
                if let Some((key, t)) = field.split_once('=') {
                    if key.trim().eq_ignore_ascii_case("token") {
                        return Some(t.trim().trim_matches('"'));
                    }
                }
            }
        }
    }
    q.get("api_key")
        .or_else(|| q.get("x-plex-token"))
        .map(String::as_str)
}
fn user(s: &Session, server: &str, allow: bool) -> Value {
    json!({
        "Name": s.name,
        "Id": s.user,
        "ServerId": server,
        "HasPassword": true,
        "HasConfiguredPassword": true,
        "HasConfiguredEasyPassword": false,
        "Configuration": {"PlayDefaultAudioTrack": true,
        "SubtitleMode": "Default",
        "OrderedViews": [],
        "MyMediaExcludes": [],
        "LatestItemsExcludes": [],
        "EnableNextEpisodeAutoPlay": true},
        "Policy": {"IsAdministrator": false,
        "IsDisabled": false,
        "IsHidden": true,
        "EnableMediaPlayback": true,
        "EnableAudioPlaybackTranscoding": allow,
        "EnableVideoPlaybackTranscoding": allow,
        "EnablePlaybackRemuxing": allow,
        "EnableContentDeletion": false,
        "EnableContentDownloading": false,
        "EnableAllFolders": true}
    })
}
enum Reply {
    Playback(Box<playback::Request>),
    Json(Value),
    Xml(String),
    MultiStatus(String),
    Challenge,
    Directory,
    Empty,
    Error(&'static str),
    File(PathBuf),
}
const DENIED: Reply = Reply::Error("401 Unauthorized");
const MISSING: Reply = Reply::Error("404 Not Found");
fn eligible(r: &ValorShareRule, now: i64) -> bool {
    r.is_active_at(now) && !r.one_play_only && r.access_mode == "password" && !r.password.is_empty()
}

fn available(snap: &ValorShareSnapshot, now: i64) -> bool {
    snap.settings.enabled
        && snap.settings.client_compatibility
        && snap.settings.rules.iter().any(|r| eligible(r, now))
}

fn authenticate(
    snap: &ValorShareSnapshot,
    server: &str,
    ip: std::net::IpAddr,
    name: &str,
    pass: &str,
    now: i64,
) -> Result<Session, Reply> {
    {
        let mut state = snap.compat.lock();
        state.attempts.retain(|_, (until, _)| *until > now);
        let (_, count) = state.attempts.entry(ip).or_insert((now + 60, 0));
        if *count >= 5 {
            return Err(Reply::Error("429 Too Many Requests"));
        }
        *count += 1;
    }
    if name.is_empty() || name.len() > 128 || pass.is_empty() || pass.len() > 1024 {
        return Err(DENIED);
    }
    let creds = (name.to_owned(), pass.to_owned());
    let grants: Vec<_> = snap
        .settings
        .rules
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            eligible(r, now)
                && (r.username.trim().is_empty() || r.username.trim().eq_ignore_ascii_case(name))
                && credentials_match_rule(r, Some(&creds))
        })
        .map(|(i, _)| i)
        .collect();
    if grants.is_empty() {
        return Err(DENIED);
    }
    let s = Session {
        name: name.into(),
        user: id(&format!(
            "{server}:{}:{grants:?}",
            name.to_ascii_lowercase()
        )),
        grants,
        expires: now + 86400 * 7,
        plex_only: false,
    };
    snap.compat.lock().attempts.remove(&ip);
    Ok(s)
}

fn login(
    snap: &ValorShareSnapshot,
    server: &str,
    ip: std::net::IpAddr,
    body: &Value,
    now: i64,
) -> Reply {
    let name = body["Username"]
        .as_str()
        .or_else(|| body["username"].as_str())
        .unwrap_or("")
        .trim();
    let pass = body["Pw"].as_str().unwrap_or("");
    let s = match authenticate(snap, server, ip, name, pass, now) {
        Ok(s) => s,
        Err(reply) => return reply,
    };
    let mut state = snap.compat.lock();
    let Some(key) = state.issue(s.clone(), now) else {
        return Reply::Error("503 Service Unavailable");
    };
    Reply::Json(json!({
        "AccessToken": key,
        "ServerId": server,
        "User": user(&s,server,snap.settings.allow_transcoding),
        "SessionInfo": {"Id": id(&key),
        "UserId": s.user,
        "UserName": name,
        "ServerId": server,
        "SupportsRemoteControl": false}
    }))
}

impl State {
    fn issue(&mut self, session: Session, now: i64) -> Option<String> {
        let mut secret = [0; 32];
        SystemRandom::new().fill(&mut secret).ok()?;
        let key = hex::encode(secret);
        self.sessions.retain(|_, s| s.expires > now);
        if self.sessions.len() >= 256 {
            return None;
        }
        self.sessions.insert(key.clone(), session);
        Some(key)
    }
}

fn plex_key(snap: &ValorShareSnapshot, index: usize, rule_id: &str, now: i64) -> Option<String> {
    let r = snap.settings.rules.get(index)?;
    if !snap.settings.enabled
        || !snap.settings.client_compatibility
        || r.id != rule_id
        || !r.is_active_at(now)
        || r.one_play_only
        || r.access_mode != "password"
        || r.password.is_empty()
    {
        return None;
    }
    let session = Session {
        name: r.username.clone(),
        user: id(&format!("plex:{index}:{rule_id}")),
        grants: vec![index],
        expires: now + 7 * 86400,
        plex_only: true,
    };
    snap.compat.lock().issue(session, now)
}
impl ValorShareManager {
    pub(crate) fn plex_token(&self, index: usize, rule_id: &str) -> Option<String> {
        self.running_port?;
        plex_key(
            &self.snapshot.read(),
            index,
            rule_id,
            chrono::Utc::now().timestamp(),
        )
    }
}

struct Entry {
    data: Value,
    path: Option<PathBuf>,
    image: Option<PathBuf>,
    section: usize,
}
impl Entry {
    fn key(&self) -> &str {
        self.data["Id"].as_str().unwrap()
    }
    fn kind(&self) -> &str {
        self.data["Type"].as_str().unwrap()
    }
    fn dto(&self, mark: Mark) -> Value {
        let mut d = self.data.clone();
        let duration = d["RunTimeTicks"].as_u64().unwrap_or(0);
        d["UserData"] = json!({
            "Key": self.key(),
            "ItemId": self.key(),
            "PlaybackPositionTicks": mark.ticks,
            "Played": mark.played,
            "PlayedPercentage": if mark.played{100.}else{100.*mark.ticks as f64/duration.max(1) as f64},
            "PlayCount": mark.played as u8,
            "IsFavorite": mark.favorite
        });
        d
    }
}
#[derive(Default)]
struct Catalog {
    rows: Vec<Entry>,
    index: HashMap<String, usize>,
    dav_paths: HashMap<String, usize>,
    plex_ids: HashMap<String, usize>,
}
const SECTIONS: [(&str, &str, &str); 3] = [
    ("Movies", "movies", "movie"),
    ("TV Shows", "tvshows", "show"),
    ("Music", "music", "artist"),
];
impl Catalog {
    fn add(
        &mut self,
        mut data: Value,
        path: Option<PathBuf>,
        image: Option<PathBuf>,
        section: usize,
        server: &str,
    ) {
        let key = data["Id"].as_str().unwrap().to_owned();
        if self.index.contains_key(&key) {
            return;
        }
        data["SortName"] = data["Name"].clone();
        data["ServerId"] = json!(server);
        data["IsFolder"] = json!(path.is_none());
        data["ImageTags"] = if image.is_some() {
            json!({"Primary":key})
        } else {
            json!({})
        };
        data["BackdropImageTags"] = json!([]);
        data["LocationType"] = json!("FileSystem");
        data.as_object_mut().unwrap().retain(|_, v| !v.is_null());
        if path.is_some() {
            self.dav_paths
                .insert(dav::virtual_path(&data, section), self.rows.len());
        }
        self.plex_ids.insert(plex::rating_id(&key), self.rows.len());
        self.index.insert(key, self.rows.len());
        self.rows.push(Entry {
            data,
            path,
            image,
            section,
        });
    }
    fn get(&self, key: &str) -> Option<&Entry> {
        self.index.get(key).map(|i| &self.rows[*i])
    }
    fn build(snap: &ValorShareSnapshot, server: &str, active: &[usize], s: &Session) -> Self {
        let mut c = Self::default();
        let rules = &snap.settings.rules;
        let enabled: Vec<_> = active.iter().map(|i| &rules[*i]).collect();
        for item in &snap.items {
            let winners = winning_rules(&enabled, item);
            if !winners
                .iter()
                .any(|r| s.grants.iter().any(|i| std::ptr::eq(*r, &rules[*i])))
            {
                continue;
            }
            let path = Path::new(&item.file_path);
            if !path.is_absolute() || item.is_missing {
                continue;
            }
            let m = shared_match(snap, item);
            let audio = valor_core::path_utils::audio_mime(path).is_some();
            let section = if audio {
                2
            } else if m.series.is_some() {
                1
            } else {
                0
            };
            let (label, collection, _) = SECTIONS[section];
            let root = id(collection);
            c.add(json!({"Id":root,"Name":label,"Type":"CollectionFolder","CollectionType":collection}),None,None,section,server);
            let fp = &item.fingerprint;
            let key = id(&format!("item:{fp}"));
            let image = snap
                .thumb_dir
                .as_ref()
                .filter(|_| {
                    fp.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                })
                .map(|d| d.join(format!("{fp}.jpg")))
                .filter(|p| p.is_file());
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .filter(|e| e.bytes().all(|b| b.is_ascii_alphanumeric()))
                .unwrap_or("bin")
                .to_ascii_lowercase();
            let duration = (item.duration * TICKS as f64) as u64;
            let kind = if audio { "Audio" } else { m.wire_kind() };
            let mut streams = vec![];
            if !audio {
                streams.push(json!({
                    "Type": "Video",
                    "Index": 0,
                    "Codec": item.video_codec,
                    "Width": item.width,
                    "Height": item.height,
                    "IsDefault": true,
                    "IsExternal": false,
                    "IsInterlaced": false
                }))
            }
            if audio || item.audio_codec.is_some() {
                streams.push(json!({"Type":"Audio","Index":streams.len(),"Codec":item.audio_codec,"IsDefault":true,"IsExternal":false}))
            }
            let bitrate = (item.duration > 0.)
                .then(|| (item.size_bytes as f64 * 8. / item.duration).round() as u64);
            let source = json!({
                "Bitrate": bitrate,
                "Id": key,
                "Name": m.title,
                "Type": "Default",
                "Protocol": "File",
                "Path": format!("{key}.{ext}"),
                "Container": ext,
                "Size": item.size_bytes,
                "RunTimeTicks": duration,
                "SupportsDirectPlay": true,
                "SupportsDirectStream": true,
                "SupportsTranscoding": false,
                "IsRemote": false,
                "MediaStreams": streams,
                "MediaAttachments": [],
                "RequiredHttpHeaders": {}
            });
            let mut providers = m
                .metadata
                .tmdb_id
                .map(|n| json!({"Tmdb":n.to_string()}))
                .unwrap_or(json!({}));
            let details = &m.details;
            if let Some(imdb) = &details.imdb {
                providers["Imdb"] = json!(imdb);
            }
            let people: Vec<_> = details
                .directors
                .iter()
                .map(|name| json!({"Name":name,"Type":"Director"}))
                .chain(
                    details
                        .cast
                        .iter()
                        .map(|(name, role)| json!({"Name":name,"Role":role,"Type":"Actor"})),
                )
                .collect();
            let mut data = json!({
                "Overview": if m.series.is_some() { &details.episode_overview } else { &details.overview },
                "People": people,
                "OfficialRating": details.certification,
                "Id": key,
                "Name": m.episode_title.as_ref().unwrap_or(&m.title),
                "Type": kind,
                "ParentId": root,
                "ProductionYear": m.metadata.year,
                "MediaType": if audio{"Audio"}else{"Video"},
                "DateCreated": item.created_at,
                "DateLastMediaAdded": item.updated_at,
                "Width": item.width,
                "Height": item.height,
                "Bitrate": bitrate,
                "Size": item.size_bytes,
                "Container": ext,
                "MediaSources": [source],
                "MediaStreams": streams,
                "RunTimeTicks": duration,
                "ProviderIds": providers,
                "CommunityRating": snap.telemetry.get(fp).map(|t|t.vote_average).filter(|v|*v>0.).or_else(|| (details.rating>0.).then_some(details.rating)),
                "Genres": snap.telemetry.get(fp).map(|t|t.genres.as_slice()).filter(|g|!g.is_empty()).unwrap_or(&details.genres),
                "PlayAccess": "Full"
            });
            if let Some(series) = m.series {
                let show = id(&format!(
                    "series:{}",
                    m.metadata
                        .tmdb_id
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| series.to_lowercase())
                ));
                let n = m.season.unwrap_or(1);
                let season = id(&format!("{show}:{n}"));
                let title = if n == 0 {
                    "Specials".into()
                } else {
                    format!("Season {n}")
                };
                c.add(
                    json!({
                        "Id": show,
                        "Name": series,
                        "Type": "Series",
                        "Overview": details.overview,
                        "People": people,
                        "OfficialRating": details.certification,
                        "Genres": data["Genres"],
                        "CommunityRating": data["CommunityRating"],
                        "ParentId": root,
                        "ProviderIds": providers,
                        "ProductionYear": m.metadata.year
                    }),
                    None,
                    image.clone(),
                    section,
                    server,
                );
                c.add(
                    json!({
                        "Id": season,
                        "Name": title,
                        "Type": "Season",
                        "ParentId": show,
                        "SeriesId": show,
                        "SeriesName": series,
                        "IndexNumber": n
                    }),
                    None,
                    image.clone(),
                    section,
                    server,
                );
                data["SeriesName"] = json!(series);
                data["SeriesId"] = json!(show);
                data["SeasonId"] = json!(season);
                data["ParentId"] = json!(season);
                data["SeasonName"] = json!(title);
                data["ParentIndexNumber"] = json!(n);
                data["IndexNumber"] = json!(m.episode);
                data["ProviderIds"] = json!({});
            }
            c.add(data, Some(path.into()), image, section, server);
        }
        for i in 0..c.rows.len() {
            if let Some(p) = c.rows[i].data["ParentId"]
                .as_str()
                .and_then(|k| c.index.get(k))
            {
                let d = &mut c.rows[*p].data;
                d["ChildCount"] = json!(d["ChildCount"].as_u64().unwrap_or(0) + 1);
            }
        }
        c
    }
}

fn param<'a>(q: &'a Params, k: &str) -> &'a str {
    q.get(k).map(String::as_str).unwrap_or("")
}
fn number(q: &Params, k: &str, default: usize) -> usize {
    param(q, k).parse().unwrap_or(default)
}
fn stream(c: &Catalog, key: &str) -> Reply {
    c.get(key)
        .and_then(|e| e.path.clone())
        .map(Reply::File)
        .unwrap_or(MISSING)
}
fn list(c: &Catalog, path: &[&str], q: &Params, history: &HashMap<String, Mark>) -> Reply {
    let mut parent = param(q, "parentid");
    let mut types = param(q, "includeitemtypes");
    let recursive = param(q, "recursive").eq_ignore_ascii_case("true");
    let latest = path == ["items", "latest"];
    let resume = path == ["items", "resume"];
    let next = path == ["shows", "nextup"];
    match path {
        ["views"] | ["userviews"] | ["library", "mediafolders"] => types = "CollectionFolder",
        ["shows", show, "seasons"] => {
            types = "Season";
            parent = show;
        }
        ["shows", show, "episodes"] => {
            types = "Episode";
            parent = show;
        }
        ["shows", "nextup"] => {
            types = "Episode";
            parent = param(q, "seriesid");
        }
        ["items"]
            if parent.is_empty()
                && types.is_empty()
                && !recursive
                && !q.contains_key("ids")
                && !q.contains_key("searchterm")
                && !q.contains_key("filters") =>
        {
            types = "CollectionFolder"
        }
        ["search", "hints"] | ["items"] | ["items", "resume"] | ["items", "latest"] => {}
        _ => return MISSING,
    }
    let search = param(q, "searchterm").to_lowercase();
    let ids = param(q, "ids");
    let filters = param(q, "filters").to_lowercase();
    let mut rows: Vec<_> = c
        .rows
        .iter()
        .filter(|e| {
            let d = &e.data;
            let mark = history.get(e.key()).copied().unwrap_or_default();
            (types.is_empty() && e.kind() != "CollectionFolder"
                || types.split(',').any(|t| t.eq_ignore_ascii_case(e.kind())))
                && (parent.is_empty()
                    || d["ParentId"] == parent
                    || ((recursive || latest || resume || next || types == "Episode")
                        && (d["SeriesId"] == parent
                            || c.get(parent).is_some_and(|p| {
                                p.kind() == "CollectionFolder"
                                    && p.section == e.section
                                    && e.key() != parent
                            }))))
                && (param(q, "seasonid").is_empty() || d["SeasonId"] == param(q, "seasonid"))
                && (param(q, "season").is_empty()
                    || d["ParentIndexNumber"].as_u64() == param(q, "season").parse().ok())
                && (ids.is_empty() || ids.split(',').any(|v| v == e.key()))
                && (search.is_empty()
                    || ["Name", "SeriesName"]
                        .iter()
                        .any(|k| d[k].as_str().unwrap_or("").to_lowercase().contains(&search)))
                && (!latest || e.path.is_some())
                && (!resume || mark.ticks > 0 && !mark.played)
                && (!next || !mark.played)
                && (!filters.contains("isfavorite") && param(q, "isfavorite") != "true"
                    || mark.favorite)
                && (!filters.contains("isunplayed") || !mark.played)
        })
        .collect();
    if latest {
        rows.sort_by_key(|e| std::cmp::Reverse(e.data["DateCreated"].as_str()));
    } else if resume {
        rows.sort_by_key(|e| std::cmp::Reverse(history[e.key()].changed));
    } else if types == "Season" || types == "Episode" {
        rows.sort_by_key(|e| {
            (
                e.data["ParentIndexNumber"].as_u64(),
                e.data["IndexNumber"].as_u64(),
            )
        });
        if next {
            let started: std::collections::HashSet<_> = c
                .rows
                .iter()
                .filter(|e| {
                    history
                        .get(e.key())
                        .is_some_and(|m| m.played || m.ticks > 0)
                })
                .filter_map(|e| e.data["SeriesId"].as_str())
                .collect();
            let mut seen = std::collections::HashSet::new();
            rows.retain(|e| {
                e.data["SeriesId"]
                    .as_str()
                    .is_some_and(|k| started.contains(k) && seen.insert(k))
            });
        }
    } else {
        rows.sort_by_cached_key(|e| e.data["Name"].as_str().unwrap_or("").to_lowercase())
    }
    if !latest && !resume && param(q, "sortorder").eq_ignore_ascii_case("descending") {
        rows.reverse()
    }
    let count = rows.len();
    let start = number(q, "startindex", 0);
    let items: Vec<_> = rows
        .into_iter()
        .skip(start)
        .take(number(q, "limit", if latest { 16 } else { count }))
        .map(|e| e.dto(history.get(e.key()).copied().unwrap_or_default()))
        .collect();
    Reply::Json(if path == ["search", "hints"] {
        let hints: Vec<_> = items
            .into_iter()
            .map(|mut d| {
                d["ItemId"] = d["Id"].clone();
                d["PrimaryImageTag"] = d["ImageTags"]["Primary"].clone();
                d.as_object_mut().unwrap().retain(|k, v| {
                    !v.is_null()
                        && matches!(
                            k.as_str(),
                            "Id" | "ItemId"
                                | "Name"
                                | "Type"
                                | "MediaType"
                                | "ProductionYear"
                                | "Series"
                                | "SeriesName"
                                | "SeriesId"
                                | "IndexNumber"
                                | "ParentIndexNumber"
                                | "PrimaryImageTag"
                                | "RunTimeTicks"
                        )
                });
                d
            })
            .collect();
        json!({"SearchHints":hints,"TotalRecordCount":count})
    } else if latest {
        json!(items)
    } else {
        json!({"Items":items,"StartIndex":start,"TotalRecordCount":count})
    })
}

// A client switching between formats can reuse the same authorized rows.
// Keep a bounded number of scopes so multiple viewers don't continually rescan.
fn catalog(
    snap: &ValorShareSnapshot,
    server: &str,
    active: Vec<usize>,
    s: &Session,
) -> Arc<Catalog> {
    {
        let mut state = snap.compat.lock();
        state
            .catalogs
            .retain(|entry| entry.revision == snap.revision && entry.active == active);
        if let Some(i) = state
            .catalogs
            .iter()
            .position(|entry| entry.grants == s.grants)
        {
            let hit = state.catalogs.remove(i).unwrap();
            let data = hit.data.clone();
            state.catalogs.push_front(hit);
            return data;
        }
    }
    let data = Arc::new(Catalog::build(snap, server, &active, s));
    let mut state = snap.compat.lock();
    state.catalogs.retain(|entry| entry.grants != s.grants);
    state.catalogs.push_front(CachedCatalog {
        revision: snap.revision,
        active,
        grants: s.grants.clone(),
        data: data.clone(),
    });
    state.catalogs.truncate(4);
    data
}

pub(super) fn dav_options(
    socket: &mut TcpStream,
    snapshot: &RwLock<ValorShareSnapshot>,
    path: &str,
) -> bool {
    if !dav::matches_path(path) || !available(&snapshot.read(), chrono::Utc::now().timestamp()) {
        return false;
    }
    let _=socket.write_all(b"HTTP/1.1 200 OK\r\nDAV: 1\r\nAllow: OPTIONS, PROPFIND, GET, HEAD\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: OPTIONS, PROPFIND, GET, HEAD\r\nAccess-Control-Allow-Headers: Authorization, Depth, Content-Type, Range, X-Plex-Token, X-Plex-Client-Identifier, X-Plex-Product, X-Plex-Version\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    true
}

#[allow(clippy::too_many_arguments)]
fn route(
    snap: &ValorShareSnapshot,
    ip: std::net::IpAddr,
    method: &str,
    path: &str,
    q: &Params,
    h: &Params,
    body: &Value,
    now: i64,
) -> Reply {
    if !available(snap, now) {
        if snap.settings.enabled && snap.settings.client_compatibility && token(h, q).is_some() {
            return DENIED;
        }
        return MISSING;
    }
    let server = id(&snap.settings.instance_id);
    if dav::matches_path(path)
        && (method == "PROPFIND"
            || path != "/"
            || param(h, "authorization")
                .to_ascii_lowercase()
                .starts_with("basic "))
    {
        return dav::route(snap, &server, ip, method, path, h, now);
    }
    let info = json!({
        "ServerName": snap.settings.server_name,
        "Version": "10.11.11",
        "ProductName": "Jellyfin Server",
        "Id": server,
        "StartupWizardCompleted": true,
        "OperatingSystem": std::env::consts::OS
    });
    let lower = path.trim_matches('/').to_ascii_lowercase();
    let parts: Vec<_> = lower
        .strip_prefix("jellyfin/")
        .or_else(|| lower.strip_prefix("emby/"))
        .unwrap_or(&lower)
        .split('/')
        .collect();
    let path = parts.as_slice();
    match path {
        ["system", "info", "public"] => return Reply::Json(info),
        ["system", "ping"] => return Reply::Json(json!("Jellyfin Server")),
        ["users", "public"] => return Reply::Json(json!([])),
        ["quickconnect", "enabled"] => return Reply::Json(json!(false)),
        ["branding", "configuration"] => return Reply::Json(json!({})),
        ["users", "authenticatebyname"] if method == "POST" => {
            return login(snap, &server, ip, body, now)
        }
        ["identity"] => return plex::identity(&server, h),
        _ => {}
    }
    let Some(key) = token(h, q) else {
        return DENIED;
    };
    let mut state = snap.compat.lock();
    let Some(s) = state.sessions.get(key).filter(|s| s.expires > now).cloned() else {
        return DENIED;
    };
    let plex_video = matches!(
        path,
        ["video", ":", "transcode", "universal", "start.m3u8"]
            | ["video", ":", "transcode", "universal", "session", _, _, _]
    );
    if s.plex_only
        && !plex_video
        && !matches!(
            path,
            [":", "timeline" | "progress" | "scrobble" | "unscrobble"] | ["search"]
        )
        && (!matches!(path, ["" | "library" | "photo", ..]) || path == ["library", "mediafolders"])
    {
        return DENIED;
    }
    let active: Vec<_> = snap
        .settings
        .rules
        .iter()
        .enumerate()
        .filter(|(_, r)| r.is_active_at(now))
        .map(|(i, _)| i)
        .collect();
    if !s.grants.iter().any(|i| active.contains(i)) {
        return DENIED;
    }
    let path = match path {
        ["users", uid, rest @ ..] if *uid == "me" || *uid == s.user => {
            if rest.is_empty() {
                return Reply::Json(user(&s, &server, snap.settings.allow_transcoding));
            }
            rest
        }
        ["users", ..] => return DENIED,
        ["system", "info"] => return Reply::Json(info),
        ["sessions", "logout"] if method == "POST" => {
            state.sessions.remove(key);
            state.playback.remove(key);
            return Reply::Empty;
        }
        ["sessions", "capabilities", ..] if method == "POST" => return Reply::Empty,
        ["displaypreferences", k] => {
            return Reply::Json(
                json!({"Id":k,"CustomPrefs":{},"SortBy":"SortName","SortOrder":"Ascending","ViewType":"Poster"}),
            )
        }
        _ => path,
    };
    drop(state);
    let c = catalog(snap, &server, active, &s);
    match path {
        ["videos" | "audio", k, part]
            if *part == "stream"
                || part.starts_with("stream.")
                || part.starts_with("original.") =>
        {
            for play in [q.get("mediasourceid"), q.get("playsessionid")]
                .into_iter()
                .flatten()
            {
                if let Some(req) = playback::lookup(snap, &c, key, k, play, "stream") {
                    return req;
                }
                if play.starts_with("dv81-") {
                    return MISSING;
                }
            }
            return stream(&c, k);
        }
        ["items", k, "images", "primary", ..] => {
            return c
                .get(k)
                .and_then(|e| e.image.clone())
                .map(Reply::File)
                .unwrap_or(MISSING)
        }
        ["video", ":", "transcode", "universal", "start.m3u8"] if method == "GET" => {
            // Resolve only Plex metadata IDs from the authorized catalog.
            let Some(rating) = param(q, "path").strip_prefix("/library/metadata/") else {
                return MISSING;
            };
            let Some(e) =
                plex::find(&c, rating).filter(|e| e.path.is_some() && e.kind() != "Audio")
            else {
                return MISSING;
            };
            if !snap.settings.allow_transcoding {
                return Reply::Error("403 Forbidden");
            }
            let height = param(q, "videoresolution")
                .split_once('x')
                .and_then(|(_, h)| h.parse::<u32>().ok())
                .filter(|n| *n >= 2);
            let cap = snap.settings.max_stream_height;
            return Reply::Playback(Box::new(playback::Request::Info {
                item: e.key().into(),
                source: e.data["MediaSources"][0].clone(),
                path: e.path.clone().unwrap(),
                owner: key.into(),
                allow: true,
                max_height: height.map_or(cap, |n| if cap == 0 { n } else { n.min(cap) }),
                plex: true,
            }));
        }
        ["video", ":", "transcode", "universal", "session", k, play, part] => {
            return playback::lookup(snap, &c, key, k, play, part).unwrap_or(MISSING)
        }
        ["items", k, "playbackinfo"] => {
            let Some(e) = c.get(k).filter(|e| e.path.is_some()) else {
                return MISSING;
            };
            return Reply::Playback(Box::new(playback::Request::Info {
                item: k.to_string(),
                source: e.data["MediaSources"][0].clone(),
                path: e.path.clone().unwrap(),
                owner: key.into(),
                allow: snap.settings.allow_transcoding,
                max_height: snap.settings.max_stream_height,
                plex: false,
            }));
        }
        ["videos", k, "valor", play, part] => {
            return playback::lookup(snap, &c, key, k, play, part).unwrap_or(MISSING)
        }
        ["sessions", "playing"] | ["sessions", "playing", "progress" | "stopped"]
            if method == "POST" =>
        {
            let Some(e) = body["ItemId"]
                .as_str()
                .and_then(|k| c.get(k))
                .filter(|e| e.path.is_some())
            else {
                return MISSING;
            };
            if path.last() == Some(&"stopped") {
                if let Some(play) = body["PlaySessionId"].as_str() {
                    snap.compat.lock().playback.stop(key, play);
                }
            }
            if let Some(t) = body["PositionTicks"].as_u64() {
                let duration = e.data["RunTimeTicks"].as_u64().unwrap_or(0);
                let mut state = snap.compat.lock();
                let mark = state
                    .history
                    .entry(s.user)
                    .or_default()
                    .entry(e.key().to_owned())
                    .or_default();
                mark.changed = now;
                if path.last() == Some(&"stopped") && duration > 0 && t >= duration - duration / 10
                {
                    mark.played = true;
                    mark.ticks = 0
                } else {
                    mark.ticks = t;
                    if t > 0 {
                        mark.played = false
                    }
                }
            }
            return Reply::Empty;
        }
        [op @ ("playeditems" | "favoriteitems"), k] if matches!(method, "POST" | "DELETE") => {
            let Some(e) = c.get(k) else { return MISSING };
            let mut state = snap.compat.lock();
            let m = state
                .history
                .entry(s.user)
                .or_default()
                .entry(e.key().to_owned())
                .or_default();
            if *op == "playeditems" {
                m.played = method == "POST";
                m.ticks = 0
            } else {
                m.favorite = method == "POST"
            }
            return Reply::Json(e.dto(*m)["UserData"].take());
        }
        ["items", "counts"] => {
            let count = |kind| c.rows.iter().filter(|e| e.kind() == kind).count();
            return Reply::Json(
                json!({"MovieCount":count("Movie"),"SeriesCount":count("Series"),
                "EpisodeCount":count("Episode"),"SongCount":count("Audio"),"VideoCount":count("Video")}),
            );
        }
        [":", op @ ("timeline" | "progress" | "scrobble" | "unscrobble")] => {
            let rating = q
                .get("ratingkey")
                .or_else(|| q.get("key"))
                .map(String::as_str)
                .unwrap_or("");
            let Some(e) = plex::find(&c, rating).filter(|e| e.path.is_some()) else {
                return MISSING;
            };
            let duration = e.data["RunTimeTicks"].as_u64().unwrap_or(0);
            let mut state = snap.compat.lock();
            let mark = state
                .history
                .entry(s.user)
                .or_default()
                .entry(e.key().to_owned())
                .or_default();
            match *op {
                "scrobble" | "unscrobble" => {
                    mark.played = *op == "scrobble";
                    mark.ticks = 0;
                }
                _ => {
                    let Ok(ms) = param(q, "time").parse::<u64>() else {
                        return Reply::Empty;
                    };
                    let ticks = ms.saturating_mul(10_000);
                    if duration > 0
                        && ticks >= duration - duration / 10
                        && param(q, "state") == "stopped"
                    {
                        mark.played = true;
                        mark.ticks = 0;
                    } else if ticks > 0 || !mark.played {
                        mark.ticks = if duration > 0 {
                            ticks.min(duration)
                        } else {
                            ticks
                        };
                    }
                }
            }
            mark.changed = now;
            return Reply::Empty;
        }
        ["" | "library" | "photo" | ":", ..] | ["search"]
            if path != ["library", "mediafolders"] =>
        {
            let history = snap
                .compat
                .lock()
                .history
                .get(&s.user)
                .cloned()
                .unwrap_or_default();
            return plex::route(
                &c,
                &server,
                &snap.settings.server_name,
                path,
                q,
                h,
                &history,
            );
        }
        _ => {}
    }
    let history = snap
        .compat
        .lock()
        .history
        .get(&s.user)
        .cloned()
        .unwrap_or_default();
    if let ["items", k] = path {
        if !matches!(*k, "latest" | "resume") {
            return c
                .get(k)
                .map(|e| Reply::Json(e.dto(history.get(*k).copied().unwrap_or_default())))
                .unwrap_or(MISSING);
        }
    }
    list(&c, path, q, &history)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn handle(
    socket: &mut TcpStream,
    snapshot: &RwLock<ValorShareSnapshot>,
    method: &str,
    path: &str,
    q: &Params,
    h: &Params,
    body: &[u8],
    now: i64,
) {
    let Ok(peer) = socket.peer_addr() else { return };
    let body = serde_json::from_slice(body).unwrap_or(Value::Null);
    let snap = snapshot.read();
    let result = route(&snap, peer.ip(), method, path, q, h, &body, now);
    let (opens, active, bytes) = (
        snap.stream_opens.clone(),
        snap.active_streams.clone(),
        snap.bytes_sent.clone(),
    );
    drop(snap);
    match result {
        Reply::Playback(request) => {
            let Some(_slot) = StreamCounterGuard::try_enter(&opens, SHARE_WORKERS - 3) else {
                return write_simple(
                    socket,
                    "503 Service Unavailable",
                    "text/plain",
                    b"Server busy",
                );
            };
            playback::send(
                *request, socket, snapshot, &body, method, h, &active, &bytes,
            );
        }
        Reply::Challenge => {
            let _=socket.write_all(b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"Valor Share\", charset=\"UTF-8\"\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
        Reply::MultiStatus(xml) => write_simple(
            socket,
            "207 Multi-Status",
            "application/xml; charset=utf-8",
            xml.as_bytes(),
        ),
        Reply::Json(v) => write_json_gz(socket, "200 OK", &v, accepts_gzip(h)),
        Reply::Xml(v) => write_simple(
            socket,
            "200 OK",
            "application/xml; charset=utf-8",
            v.as_bytes(),
        ),
        Reply::Error(status) => write_simple(socket, status, "text/plain", status.as_bytes()),
        Reply::Directory => write_simple(socket, "200 OK", "httpd/unix-directory", b""),
        Reply::Empty => write_simple(socket, "204 No Content", "text/plain", b""),
        Reply::File(path) => {
            if !matches!(method, "GET" | "HEAD") {
                return write_simple(socket, "405 Method Not Allowed", "text/plain", b"");
            }
            let Some(_open) = StreamCounterGuard::try_enter(&opens, SHARE_WORKERS - 3) else {
                return write_simple(socket, "503 Service Unavailable", "text/plain", b"");
            };
            serve_file_range(
                socket,
                &path,
                RangeRequest {
                    head_only: method == "HEAD",
                    range_hdr: h.get("range").map(String::as_str),
                    if_range: h.get("if-range").map(String::as_str),
                },
                false,
                false,
                StreamCounters { active_streams: &active, bytes_sent: &bytes },
            );
        }
    }
}

#[path = "share_dav.rs"]
mod dav;
#[path = "share_playback.rs"]
mod playback;
#[path = "share_plex.rs"]
mod plex;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::valor_share::tests::mk_item;
    fn fixture(tmp: &Path) -> ValorShareSnapshot {
        let mut snap = ValorShareSnapshot::default();
        snap.settings.enabled = true;
        assert!(snap.settings.client_compatibility);
        snap.settings.rules = vec![ValorShareRule {
            id: "all".into(),
            access_mode: "password".into(),
            username: "alice".into(),
            password: ValorShareRule::hash_password("example"),
            ..Default::default()
        }];
        for (fp, name) in [
            ("movie", "Film.mp4"),
            ("episode", "Example.S01E02.mkv"),
            ("hidden", "Private.mp4"),
        ] {
            let path = tmp.join(name);
            std::fs::write(&path, b"0123456789ABCDEF").unwrap();
            let mut item = mk_item(fp, path.to_str().unwrap());
            item.size_bytes = 16;
            item.video_codec = Some("h264".into());
            item.audio_codec = Some("aac".into());
            if fp == "hidden" {
                snap.settings.rules.push(ValorShareRule {
                    id: "blocked".into(),
                    scope_kind: "item".into(),
                    target_path: item.file_path.clone(),
                    one_play_only: true,
                    ..snap.settings.rules[0].clone()
                });
            }
            snap.items.push(item);
        }
        snap
    }
    fn call(snap: &ValorShareSnapshot, path: &str, token: &str, body: Value) -> Reply {
        let (p, q) = path.split_once('?').unwrap_or((path, ""));
        route(
            snap,
            "127.0.0.1".parse().unwrap(),
            if body.is_null() { "GET" } else { "POST" },
            p,
            &parse_query_params(q),
            &Params::from([(
                "authorization".into(),
                format!("MediaBrowser Client=\"Test\", Token=\"{token}\""),
            )]),
            &body,
            100,
        )
    }
    #[test]
    fn automatic_protocols_require_an_active_password_share() {
        let mut snap = ValorShareSnapshot {
            settings: serde_json::from_str(r#"{"enabled":true}"#).unwrap(),
            ..Default::default()
        };
        assert!(snap.settings.client_compatibility);
        let mut rule = ValorShareRule::default();
        snap.settings.rules.push(rule.clone());
        assert!(!available(&snap, 100));
        rule.access_mode = "password".into();
        rule.password = "example".into();
        rule.expires_at_unix = Some(120);
        snap.settings.rules[0] = rule;
        assert!(available(&snap, 100));
        assert!(!available(&snap, 120));
        snap.settings.rules[0].one_play_only = true;
        assert!(!available(&snap, 100));
        snap.settings =
            serde_json::from_str(r#"{"enabled":true,"client_compatibility":false}"#).unwrap();
        assert!(!snap.settings.client_compatibility);
    }

    #[test]
    fn permissions_and_history() {
        let dir = tempfile::tempdir().unwrap();
        let mut snap = fixture(dir.path());
        let login = json!({"Username":"alice","Pw":"example"});
        snap.settings.client_compatibility = false;
        assert!(matches!(
            call(&snap, "/Users/AuthenticateByName", "", login.clone()),
            Reply::Error("404 Not Found")
        ));
        snap.settings.client_compatibility = true;
        assert!(matches!(
            call(
                &snap,
                "/Users/AuthenticateByName",
                "",
                json!({"Username":"alice","Pw":"no"})
            ),
            Reply::Error("401 Unauthorized")
        ));
        let Reply::Json(result) = call(&snap, "/Users/AuthenticateByName", "", login) else {
            panic!()
        };
        let key = result["AccessToken"].as_str().unwrap();
        assert!(snap.sessions.is_empty());
        let plex = plex_key(&snap, 0, "all", 100).unwrap();
        assert!(plex_key(&snap, 1, "blocked", 100).is_none());
        assert!(matches!(
            call(&snap, "/Items", &plex, Value::Null),
            Reply::Error("401 Unauthorized")
        ));
        assert!(matches!(
            call(&snap, "/library/sections", &plex, Value::Null),
            Reply::Xml(_)
        ));
        assert!(matches!(
            call(&snap, "/Items", "invalid", Value::Null),
            Reply::Error("401 Unauthorized")
        ));
        let Reply::Json(items) = call(
            &snap,
            "/Items?IncludeItemTypes=Movie,Episode&Recursive=true",
            key,
            Value::Null,
        ) else {
            panic!()
        };
        assert_eq!(items["TotalRecordCount"], 2);
        assert!(!items.to_string().contains(dir.path().to_str().unwrap()));
        let hidden = id("item:hidden");
        assert!(matches!(
            call(&snap, &format!("/Videos/{hidden}/stream"), key, Value::Null),
            Reply::Error("404 Not Found")
        ));
        let movie = id("item:movie");
        let path = format!("/Videos/{movie}/stream.mp4");
        assert!(matches!(
            call(&snap, &path, key, Value::Null),
            Reply::File(_)
        ));
        assert!(matches!(
            call(
                &snap,
                "/Sessions/Playing/Progress",
                key,
                json!({"ItemId":movie,"PositionTicks":500})
            ),
            Reply::Empty
        ));
        let Reply::Json(resume) = call(&snap, "/Items/Resume", key, Value::Null) else {
            panic!()
        };
        assert_eq!(resume["Items"][0]["UserData"]["PlaybackPositionTicks"], 500);
        assert!(snap.positions.is_empty());
        snap.settings.rules[0].expires_at_unix = Some(100);
        assert!(matches!(
            call(&snap, &path, key, Value::Null),
            Reply::Error("401 Unauthorized")
        ));
    }
    #[test]
    #[ignore = "Requires ffmpeg, plexapi, webdavclient3 and jellyfin-apiclient-python"]
    fn client_sdks() {
        let dir = tempfile::tempdir().unwrap();
        let mut data = fixture(dir.path());
        let movie = &mut data.items[0];
        let generated = std::process::Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=24",
                "-t",
                "3",
                "-c:v",
                "libx264",
                "-movflags",
                "+faststart",
                &movie.file_path,
            ])
            .status()
            .unwrap();
        assert!(generated.success());
        movie.size_bytes = std::fs::metadata(&movie.file_path).unwrap().len();
        movie.duration = 3.;
        // A three-second clip normally falls under OtherMedia. Exercise a host match.
        data.matches.insert(
            movie.fingerprint.clone(),
            LibraryMatch {
                metadata: PeerMetadata {
                    category: MediaCategory::Movie,
                    tmdb_id: Some(123),
                    year: Some(2020),
                },
                details: SharedDetails {
                    overview: "A & B <test>".into(),
                    directors: vec!["Director Example".into()],
                    cast: vec![("Actor Example".into(), "Lead".into())],
                    genres: vec!["Drama".into()],
                    imdb: Some("tt1234567".into()),
                    ..Default::default()
                },
                title: "Test & Film".into(),
                series: None,
                season: None,
                episode: None,
                episode_title: None,
            },
        );
        movie.width = Some(320);
        movie.height = Some(180);
        movie.audio_codec = None;
        test_listener(data, "share_sdk_test.py", dir.path());
    }

    #[test]
    #[ignore = "Playback measurements with FFmpeg, ffprobe and Python requests"]
    fn playback_benchmark() {
        let dir = tempfile::tempdir().unwrap();
        let mut data = fixture(dir.path());
        data.items.clear();
        let python = std::env::var("PYTHON").unwrap_or("python3".into());
        let status = std::process::Command::new(&python)
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../scripts/share_playback_bench.py"
            ))
            .arg("generate")
            .arg(dir.path())
            .status()
            .unwrap();
        assert!(status.success());
        for name in ["valor-p7", "remux", "surround", "hevc", "uhd"] {
            let path = dir.path().join(format!("{name}.mkv"));
            let mut it = mk_item(name, path.to_str().unwrap());
            it.video_codec = Some(
                if matches!(name, "valor-p7" | "hevc" | "uhd") {
                    "hevc"
                } else {
                    "h264"
                }
                .into(),
            );
            it.size_bytes = path.metadata().unwrap().len();
            data.items.push(it);
        }
        playback::bench(dir.path());
        test_listener(data, "share_playback_bench.py", dir.path());
    }

    fn test_listener(data: ValorShareSnapshot, script: &str, dir: &Path) {
        let plex = plex_key(&data, 0, "all", chrono::Utc::now().timestamp()).unwrap();
        let snap = Arc::new(RwLock::new(data));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, _rx) = std::sync::mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let worker = std::thread::spawn(move || {
            for stream in listener.incoming() {
                if flag.load(Ordering::Relaxed) {
                    break;
                }
                handle_http_client(stream.unwrap(), snap.clone(), Default::default(), &tx, 0);
            }
        });
        // Reference HTTP requests use the upstream stream handler. No library,
        // database or production credentials are involved in either fixture.
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let reference = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let reference_addr = reference.local_addr().unwrap();
        let media = dir.join("remux.mkv");
        let dv = dir.join("valor-p7.mkv");
        let app = axum::Router::new()
            .route(
                "/direct",
                axum::routing::get(move |h: axum::http::HeaderMap| async move {
                    caramel_streamer::stream_media_file(&media, &h, false).await
                }),
            )
            .route(
                "/dv",
                axum::routing::get(move |h: axum::http::HeaderMap| async move {
                    caramel_streamer::stream_media_file_as(
                        &dv,
                        &h,
                        false,
                        caramel_streamer::DirectPlayBytes::DolbyVisionP7To81,
                    )
                    .await
                }),
            );
        // New upstream session on every master request, identical input files.
        let root = dir.to_path_buf();
        let sessions = Arc::new(Mutex::new(HashMap::new()));
        let app = app.route(
            "/{name}/{part}",
            axum::routing::get(
                move |axum::extract::Path((name, part)): axum::extract::Path<(String, String)>| {
                    let root = root.clone();
                    let sessions = sessions.clone();
                    async move {
                        use axum::http::StatusCode;
                        use caramel_streamer::remux::*;
                        if !matches!(name.as_str(), "remux" | "surround" | "hevc" | "uhd") {
                            return Err(StatusCode::NOT_FOUND);
                        }
                        if part == "master.m3u8" {
                            let mut options = HlsOptions::default();
                            if name == "surround" {
                                options.audio_to_opus = true;
                                options.audio_output_codec = AudioOutputCodec::Flac
                            }
                            if matches!(name.as_str(), "uhd" | "hevc") {
                                options.video_transcode = Some(Default::default())
                            }
                            let session = HlsSession::open_with_options(
                                &root.join(format!("{name}.mkv")),
                                options,
                            )
                            .map_err(|_| StatusCode::UNSUPPORTED_MEDIA_TYPE)?;
                            let result = serve_hls_master_session(&session);
                            sessions.lock().insert(name, Arc::new(session));
                            return Ok(result);
                        }
                        let session = sessions
                            .lock()
                            .get(&name)
                            .cloned()
                            .ok_or(StatusCode::NOT_FOUND)?;
                        if part == "media.m3u8" {
                            return Ok(serve_hls_media_session(&session));
                        }
                        if part == "init.mp4" {
                            return serve_hls_init_session(session)
                                .await
                                .map_err(|_| StatusCode::BAD_GATEWAY);
                        }
                        let index = part
                            .strip_prefix("seg_")
                            .and_then(|v| v.strip_suffix(".m4s"))
                            .and_then(|v| v.parse().ok())
                            .ok_or(StatusCode::NOT_FOUND)?;
                        serve_hls_segment_session(session, index)
                            .await
                            .map_err(|_| StatusCode::BAD_GATEWAY)
                    }
                },
            ),
        );
        runtime.spawn(async move { axum::serve(reference, app).await.unwrap() });
        let status =
            std::process::Command::new(std::env::var("PYTHON").unwrap_or("python3".into()))
                .arg(
                    Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../../scripts")
                        .join(script),
                )
                .env("VALOR_MEDIA_DIR", dir)
                .arg(format!("http://{addr}"))
                .env("TEST_PLEX_KEY", plex)
                .env("REFERENCE_SERVER", format!("http://{reference_addr}"))
                .status()
                .unwrap();
        stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(addr);
        worker.join().unwrap();
        assert!(status.success());
    }
}
