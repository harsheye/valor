//! Read-only WebDAV at the Share root. Paths are catalog keys, never filesystem input.
use super::*;
use std::fmt::Write as _;
const FOLDERS: [&str; 3] = ["Movies", "TV", "Music"];

pub(super) fn matches_path(path: &str) -> bool {
    path == "/" || FOLDERS.contains(&path.trim_start_matches('/').split('/').next().unwrap_or(""))
}

pub(super) fn virtual_path(data: &Value, section: usize) -> String {
    let name = data["Name"].as_str().unwrap_or("Media");
    let title = if section == 1 {
        format!(
            "{} S{:02}E{:02} {}",
            data["SeriesName"].as_str().unwrap_or("TV"),
            data["ParentIndexNumber"].as_u64().unwrap_or(0),
            data["IndexNumber"].as_u64().unwrap_or(0),
            name
        )
    } else {
        name.to_string()
    };
    let safe: String = title
        .chars()
        .take(48)
        .map(|ch| {
            if ch.is_alphanumeric() || " -_.".contains(ch) {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let key = data["Id"].as_str().unwrap();
    let ext = data["Container"].as_str().unwrap_or("bin");
    format!("/{}/{}-{}.{ext}", FOLDERS[section], safe.trim(), &key[..16])
}

fn property(out: &mut String, path: &str, file: Option<&Entry>) {
    let display = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let display = if display.is_empty() {
        "Valor Share"
    } else {
        display
    };
    out.push_str("<D:response><D:href>");
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            out.push(b as char)
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    let _ = write!(
        out,
        "</D:href><D:propstat><D:prop><D:displayname>{display}</D:displayname>"
    );
    if let Some(e) = file {
        let size = e.data["MediaSources"][0]["Size"].as_u64().unwrap_or(0);
        let mime = mime_for_path(e.path.as_ref().unwrap());
        let _=write!(out,"<D:resourcetype/><D:getcontentlength>{size}</D:getcontentlength><D:getcontenttype>{mime}</D:getcontenttype>");
    } else {
        out.push_str("<D:resourcetype><D:collection/></D:resourcetype>")
    }
    out.push_str("</D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>");
}

fn session(
    snap: &ValorShareSnapshot,
    server: &str,
    ip: std::net::IpAddr,
    h: &Params,
    now: i64,
) -> Result<Session, Reply> {
    let (scheme, encoded) = param(h, "authorization")
        .split_once(' ')
        .ok_or(Reply::Challenge)?;
    if !scheme.eq_ignore_ascii_case("basic") {
        return Err(Reply::Challenge);
    }
    // Consecutive range reads repeat Basic auth. Cache only a keyed tag and
    // rule indexes, with a short lifetime and the same revocation as tokens.
    let key = hmac::Key::new(hmac::HMAC_SHA256, &snap.hmac_secret);
    let tag: [u8; 32] = hmac::sign(&key, encoded.as_bytes())
        .as_ref()
        .try_into()
        .unwrap();
    {
        let mut state = snap.compat.lock();
        state.dav_logins.retain(|_, s| s.expires > now);
        if let Some(s) = state.dav_logins.get(&tag) {
            return Ok(s.clone());
        }
    }
    let raw = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()
        .and_then(|v| String::from_utf8(v).ok())
        .ok_or(Reply::Challenge)?;
    let (user, password) = raw.split_once(':').ok_or(Reply::Challenge)?;
    let mut s =
        authenticate(snap, server, ip, user.trim(), password, now).map_err(|e| match e {
            Reply::Error("401 Unauthorized") => Reply::Challenge,
            _ => e,
        })?;
    s.expires = now + 60;
    let mut state = snap.compat.lock();
    if state.dav_logins.len() < 128 {
        state.dav_logins.insert(tag, s.clone());
    }
    Ok(s)
}

pub(super) fn route(
    snap: &ValorShareSnapshot,
    server: &str,
    ip: std::net::IpAddr,
    method: &str,
    path: &str,
    h: &Params,
    now: i64,
) -> Reply {
    if !matches!(method, "PROPFIND" | "GET" | "HEAD") {
        return Reply::Error("405 Method Not Allowed");
    }
    let s = match session(snap, server, ip, h, now) {
        Ok(s) => s,
        Err(e) => return e,
    };
    let active: Vec<_> = snap
        .settings
        .rules
        .iter()
        .enumerate()
        .filter(|(_, r)| r.is_active_at(now))
        .map(|(i, _)| i)
        .collect();
    if !s.grants.iter().any(|i| active.contains(i)) {
        return Reply::Challenge;
    }
    let c = catalog(snap, server, active, &s);
    let path = percent_decode(path);
    let entry = c.dav_paths.get(&path).map(|i| &c.rows[*i]);
    if let Some(e) = entry {
        if method != "PROPFIND" {
            return stream(&c, e.key());
        }
    }
    let section = FOLDERS
        .iter()
        .position(|name| *name == path.trim_matches('/'));
    if entry.is_none()
        && path != "/"
        && !section.is_some_and(|i| c.rows.iter().any(|e| e.section == i))
    {
        return MISSING;
    }
    if method == "HEAD" {
        return Reply::Directory;
    }
    if method != "PROPFIND" {
        return Reply::Error("405 Method Not Allowed");
    }
    let mut xml =
        String::from(r#"<?xml version="1.0" encoding="utf-8"?><D:multistatus xmlns:D="DAV:">"#);
    if entry.is_some() {
        property(&mut xml, &path, entry)
    } else {
        let dir = format!("{}/", path.trim_end_matches('/'));
        property(&mut xml, &dir, None);
        if param(h, "depth") != "0" {
            if let Some(section) = section {
                let mut files: Vec<_> = c
                    .dav_paths
                    .iter()
                    .filter(|(_, i)| c.rows[**i].section == section)
                    .collect();
                files.sort_unstable_by_key(|(p, _)| *p);
                for (p, i) in files {
                    property(&mut xml, p, Some(&c.rows[*i]))
                }
            } else {
                for (i, name) in FOLDERS.iter().enumerate() {
                    if c.rows.iter().any(|e| e.section == i) {
                        property(&mut xml, &format!("/{name}/"), None)
                    }
                }
            }
        }
    }
    xml.push_str("</D:multistatus>");
    Reply::MultiStatus(xml)
}
