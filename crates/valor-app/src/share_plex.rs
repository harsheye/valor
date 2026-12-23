//! Direct Plex clients request XML by default or JSON by content negotiation.
//! Translate the same scoped catalog, including all file lookups.
use super::*;

fn xml(tag: &str, data: &Value, out: &mut String) {
    out.push('<');
    out.push_str(tag);
    let Some(fields) = data.as_object() else {
        return;
    };
    for (k, v) in fields {
        if v.is_null() || v.is_array() {
            continue;
        }
        let raw = match v {
            Value::String(s) => s.clone(),
            Value::Bool(b) => (*b as u8).to_string(),
            _ => v.to_string(),
        };
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        out.push_str(
            &raw.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;"),
        );
        out.push('"');
    }
    out.push('>');
    for (k, v) in fields {
        if let Some(children) = v.as_array() {
            for child in children {
                let name = match (k.as_str(), child["type"].as_str()) {
                    ("Metadata", Some("movie" | "episode")) => "Video",
                    ("Metadata", Some("track")) => "Track",
                    ("Metadata", _) => "Directory",
                    _ => k,
                };
                xml(name, child, out);
            }
        }
    }
    out.push_str("</");
    out.push_str(tag);
    out.push('>');
}
// Plex defaults to XML. Prefer the first explicitly requested format at
// the highest quality, even when another format appears later in Accept.
fn wants_json(accept: &str) -> bool {
    let mut best = 0.;
    let mut json = false;
    for part in accept.split(',') {
        let mut fields = part.split(';').map(str::trim);
        let is_json = match fields
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "application/json" => true,
            "application/xml" | "text/xml" => false,
            _ => continue,
        };
        let q = fields
            .filter_map(|f| f.split_once('='))
            .find(|(k, _)| k.eq_ignore_ascii_case("q"))
            .map_or(1., |(_, v)| v.parse::<f32>().unwrap_or(0.));
        if q > best && q <= 1. {
            best = q;
            json = is_json
        }
    }
    json
}
fn container(h: &Params, data: Value) -> Reply {
    if wants_json(param(h, "accept")) {
        return Reply::Json(json!({"MediaContainer":data}));
    }
    let mut out = String::new();
    xml("MediaContainer", &data, &mut out);
    Reply::Xml(out)
}
pub(super) fn identity(server: &str, h: &Params) -> Reply {
    container(
        h,
        json!({"size":0,"machineIdentifier":server,"version":"1.41.0","claimed":false}),
    )
}
fn rating(e: &Entry) -> String {
    rating_id(e.key())
}
pub(super) fn rating_id(key: &str) -> String {
    u64::from_str_radix(&key[..13], 16).unwrap().to_string()
}
pub(super) fn find<'a>(c: &'a Catalog, k: &str) -> Option<&'a Entry> {
    c.plex_ids.get(k).map(|i| &c.rows[*i])
}
fn metadata(c: &Catalog, e: &Entry, mark: Mark) -> Value {
    let d = &e.data;
    let k = rating(e);
    let kind = match e.kind() {
        "Series" => "show",
        "Season" => "season",
        "Episode" => "episode",
        "Audio" => "track",
        _ => "movie",
    };
    let ms = d["RunTimeTicks"].as_u64().unwrap_or(0) / 10000;
    let mut data = json!({
        "ratingKey": k,
        "key": format!("/library/metadata/{k}"),
        "type": kind,
        "title": d["Name"],
        "year": d["ProductionYear"],
        "rating": d["CommunityRating"],
        "summary": d["Overview"],
        "contentRating": d["OfficialRating"],
        "viewOffset": mark.ticks / 10000,
        "viewCount": u8::from(mark.played),
        "lastViewedAt": (mark.changed > 0).then_some(mark.changed),
        "guid": format!("local://{k}"),
        "librarySectionID": e.section+1,
        "librarySectionTitle": SECTIONS[e.section].0,
        "duration": ms,
        "index": d["IndexNumber"],
        "parentIndex": d["ParentIndexNumber"],
        "childCount": d["ChildCount"]
    });
    if let Some(parent) = d["ParentId"]
        .as_str()
        .and_then(|id| c.get(id))
        .filter(|p| p.kind() != "CollectionFolder")
    {
        data["parentRatingKey"] = json!(rating(parent));
        data["parentTitle"] = parent.data["Name"].clone();
        if kind == "episode" {
            data["grandparentTitle"] = d["SeriesName"].clone();
            if let Some(show) = d["SeriesId"].as_str().and_then(|id| c.get(id)) {
                data["grandparentRatingKey"] = json!(rating(show))
            }
        }
    }
    if let Some(genres) = d["Genres"].as_array() {
        data["Genre"] = Value::Array(genres.iter().map(|g| json!({"tag":g})).collect());
    }
    if let Some(people) = d["People"].as_array() {
        data["Director"] = Value::Array(
            people
                .iter()
                .filter(|p| p["Type"] == "Director")
                .map(|p| json!({"tag":p["Name"]}))
                .collect(),
        );
        data["Role"] = Value::Array(
            people
                .iter()
                .filter(|p| p["Type"] == "Actor")
                .map(|p| json!({"tag":p["Name"],"role":p["Role"]}))
                .collect(),
        );
    }
    let ids: Vec<_> = ["Tmdb", "Imdb"]
        .iter()
        .filter_map(|name| {
            d["ProviderIds"][*name]
                .as_str()
                .map(|v| json!({"id":format!("{}://{v}",name.to_lowercase())}))
        })
        .collect();
    if !ids.is_empty() {
        data["Guid"] = Value::Array(ids);
    }
    if e.image.is_some() {
        data["thumb"] = json!(format!("/library/metadata/{k}/thumb"))
    }
    if e.path.is_some() {
        let ext = d["Container"].as_str().unwrap_or("bin");
        let src = &d["MediaSources"][0];
        let first = &src["MediaStreams"][0];
        let (video, audio) = if kind == "track" {
            (&Value::Null, first)
        } else {
            (first, &src["MediaStreams"][1])
        };
        let streams: Vec<_> = src["MediaStreams"].as_array().into_iter().flatten().map(|st| {
            let mut stream = json!({"id":st["Index"].as_u64().unwrap_or(0)+1,"index":st["Index"],
                "streamType":if st["Type"]=="Video"{1}else{2},"codec":st["Codec"],
                "width":st["Width"],"height":st["Height"],"selected":true,"default":st["IsDefault"]});
            stream.as_object_mut().unwrap().retain(|_,v|!v.is_null());
            stream
        }).collect();
        data["Media"] = json!([{"id":k,"bitrate":src["Bitrate"].as_u64().map(|b|b/1000),"container":ext,"duration":ms,"width":video["Width"],"height":video["Height"],"videoCodec":video["Codec"],"audioCodec":audio["Codec"],
 "Part":[{"Stream":streams,"id":k,"key":format!("/library/parts/{k}/file.{ext}"),"container":ext,"file":src["Path"],"duration":ms,"size":src["Size"]}]}]);
    }
    data.as_object_mut().unwrap().retain(|_, v| !v.is_null());
    data
}
pub(super) fn route(
    c: &Catalog,
    server: &str,
    name: &str,
    path: &[&str],
    q: &Params,
    h: &Params,
    history: &HashMap<String, Mark>,
) -> Reply {
    match path {
        ["library", "parts", k, ..] => {
            return find(c, k)
                .and_then(|e| e.path.clone())
                .map(Reply::File)
                .unwrap_or(MISSING)
        }
        ["library", "metadata", k, "thumb", ..] => {
            return find(c, k)
                .and_then(|e| e.image.clone())
                .map(Reply::File)
                .unwrap_or(MISSING)
        }
        ["photo", ":", "transcode"] => {
            let local = param(q, "url")
                .split('?')
                .next()
                .unwrap_or("")
                .trim_matches('/')
                .split('/')
                .collect::<Vec<_>>();
            if let ["library", "metadata", k, "thumb", ..] = local.as_slice() {
                return find(c, k)
                    .and_then(|e| e.image.clone())
                    .map(Reply::File)
                    .unwrap_or(MISSING);
            }
            return MISSING;
        }
        _ => {}
    }
    let mut rows: Vec<&Entry> = c
        .rows
        .iter()
        .filter(|e| e.kind() != "CollectionFolder")
        .collect();
    match path {
        [""] => {
            return container(
                h,
                json!({
                    "size": 1,
                    "machineIdentifier": server,
                    "friendlyName": name,
                    "version": "1.41.0",
                    "platform": "Valor",
                    "transcoderVideo": false,
                    "Directory": [{"key": "library",
                    "title": "Library"}]
                }),
            )
        }
        ["library"] | ["library", "sections"] => {
            let sections:Vec<_>=SECTIONS.iter().enumerate().filter(|(i,_)|rows.iter().any(|e|e.section==*i)).map(|(i,(label,kind,t))|json!({"key":(i+1).to_string(),"title":label,"type":t,"uuid":id(kind),"allowSync":false})).collect();
            return container(h, json!({"size":sections.len(),"Directory":sections}));
        }
        ["library", "sections", section, "all" | "allleaves"] => {
            let Ok(n) = section.parse::<usize>() else {
                return MISSING;
            };
            let filter = param(q, "type");
            rows.retain(|e| {
                e.section + 1 == n
                    && match filter {
                        "1" => e.section == 0,
                        "2" => e.kind() == "Series",
                        "3" => e.kind() == "Season",
                        "4" => e.kind() == "Episode",
                        "10" => e.kind() == "Audio",
                        _ if path.last() == Some(&"allleaves") => e.path.is_some(),
                        _ => e.kind() != "Season" && e.kind() != "Episode",
                    }
            });
        }
        ["search"] | ["library", "search"] => {
            let query = param(q, "query").to_lowercase();
            rows.retain(|e| {
                e.data["Name"]
                    .as_str()
                    .unwrap_or("")
                    .to_lowercase()
                    .contains(&query)
            });
        }
        ["library", "ondeck"] => {
            rows.retain(|e| {
                history
                    .get(e.key())
                    .is_some_and(|m| m.ticks > 0 && !m.played)
            });
            rows.sort_by_key(|e| std::cmp::Reverse(history[e.key()].changed));
        }
        ["library", "recentlyadded"] => {
            rows.retain(|e| e.path.is_some());
            rows.sort_by_key(|e| std::cmp::Reverse(e.data["DateCreated"].as_str()));
        }
        ["library", "metadata", k] => {
            let Some(e) = find(c, k) else { return MISSING };
            rows = vec![e];
        }
        ["library", "metadata", k, op @ ("children" | "allleaves")] => {
            let Some(parent) = find(c, k) else {
                return MISSING;
            };
            rows.retain(|e| {
                if *op == "children" {
                    e.data["ParentId"] == parent.key()
                } else {
                    e.path.is_some()
                        && (e.data["SeriesId"] == parent.key()
                            || e.data["ParentId"] == parent.key())
                }
            });
            rows.sort_by_key(|e| {
                (
                    e.data["ParentIndexNumber"].as_u64(),
                    e.data["IndexNumber"].as_u64(),
                )
            });
        }
        _ => return MISSING,
    }
    let count = rows.len();
    let start = number(
        q,
        "x-plex-container-start",
        number(h, "x-plex-container-start", 0),
    );
    let limit = number(
        q,
        "x-plex-container-size",
        number(h, "x-plex-container-size", count),
    );
    let items: Vec<_> = rows
        .into_iter()
        .skip(start)
        .take(limit)
        .map(|e| metadata(c, e, history.get(e.key()).copied().unwrap_or_default()))
        .collect();
    container(
        h,
        json!({
            "size": items.len(),
            "totalSize": count,
            "offset": start,
            "identifier": "com.plexapp.plugins.library",
            "Metadata": items
        }),
    )
}
