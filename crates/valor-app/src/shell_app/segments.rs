//! Public timestamp providers. Keep the numbering system of the source ID.
use serde_json::Value;
use valor_core::models::Bookmark;

#[derive(Default)]
pub(super) struct Lookup {
    pub tmdb: Option<u64>,
    pub imdb: Option<String>,
    pub tvdb: Option<u64>,
    pub rating: Option<f32>,
    pub mapping: Option<String>,
    pub introdb: bool,
    pub theintrodb: bool,
}

fn valid_imdb(id: &str) -> bool {
    id.strip_prefix("tt")
        .is_some_and(|s| (7..=12).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_digit()))
}

impl Lookup {
    pub fn tags(&mut self, name: &str) {
        for tag in name
            .split(['{', '['])
            .skip(1)
            .filter_map(|s| s.split_once(['}', ']']).map(|p| p.0))
        {
            let Some((kind, id)) = tag.split_once(['-', '=']) else {
                continue;
            };
            match kind.to_ascii_lowercase().as_str() {
                "imdb" if valid_imdb(id) => {
                    self.imdb.get_or_insert_with(|| id.to_owned());
                }
                "mapping"
                    if matches!(
                        id,
                        "default" | "official" | "dvd" | "alternate" | "absolute" | "regional"
                    ) =>
                {
                    self.mapping = Some(id.to_owned())
                }
                "tvdb" => self.tvdb = id.parse().ok().filter(|n| *n > 0),
                "tmdb" if self.tmdb.is_none() => self.tmdb = id.parse().ok().filter(|n| *n > 0),
                _ => {}
            }
        }
    }

    fn urls(
        &self,
        season: Option<u32>,
        episode: Option<u32>,
        duration: f64,
    ) -> (Option<String>, Option<String>) {
        let coordinates = match (season, episode) {
            (Some(s), Some(e)) => format!("&season={s}&episode={e}"),
            (None, None) => String::new(),
            _ => return (None, None),
        };
        let imdb = self.imdb.as_deref().filter(|s| valid_imdb(s));
        let public = imdb
            .filter(|_| self.introdb && (self.mapping.is_none() || coordinates.is_empty()))
            .map(|id| {
                let query = if coordinates.is_empty() {
                    "&is_movie=true"
                } else {
                    &coordinates
                };
                format!("https://api.introdb.app/segments?imdb_id={id}{query}")
            });
        let identity = self
            .tvdb
            .map(|id| format!("tvdb_id={id}"))
            .or_else(|| {
                self.tmdb
                    .filter(|id| *id > 0)
                    .map(|id| format!("tmdb_id={id}"))
            })
            .or_else(|| imdb.map(|id| format!("imdb_id={id}")));
        let v4 = identity.filter(|_| self.theintrodb).map(|id| {
            let mut url = format!("https://api.theintrodb.org/v4/media?{id}{coordinates}");
            if self.tvdb.is_some() && !coordinates.is_empty() {
                if let Some(mapping) = &self.mapping {
                    url.push_str(&format!("&mapping={mapping}"));
                }
            }
            if duration.is_finite() && duration > 1. {
                url.push_str(&format!("&duration_ms={:.0}", duration * 1000.));
            }
            url
        });
        (public, v4)
    }

    pub fn fetch(
        &self,
        fp: &str,
        season: Option<u32>,
        episode: Option<u32>,
        duration: f64,
        bookmarks: &mut Vec<Bookmark>,
    ) -> (Option<u64>, bool) {
        let (a, b) = self.urls(season, episode, duration);
        let (intro, v4) = std::thread::scope(|scope| {
            let worker = scope.spawn(|| a.as_deref().and_then(|url| super::http_get_json(url, "")));
            let v4 = b.as_deref().and_then(|url| super::http_get_json(url, ""));
            (worker.join().unwrap_or_default(), v4)
        });
        let expected = |v: &Value| match (season, episode) {
            (Some(s), Some(e)) => v["season"] == s && v["episode"] == e,
            (None, None) => v["is_movie"] == true || v["type"] == "movie",
            _ => false,
        };
        let intro = intro.filter(|v| {
            expected(v) && {
                v["imdb_id"]
                    .as_str()
                    .is_some_and(|id| Some(id) == self.imdb.as_deref())
            }
        });
        let v4 = v4.filter(|v| {
            expected(v) && {
                v["tvdb_id"]
                    .as_u64()
                    .is_some_and(|id| id > 0 && self.tvdb.is_none_or(|n| n == id))
            }
        });
        merge(fp, bookmarks, intro.as_ref(), v4.as_ref(), duration);
        (
            v4.as_ref().and_then(|v| v["tvdb_id"].as_u64()),
            intro.as_ref().is_some_and(|v| v["no_outro"] == true),
        )
    }
}

fn seconds(seg: &Value, ms: &str, sec: &str) -> Option<f64> {
    seg[ms]
        .as_f64()
        .map(|v| v / 1000.)
        .or_else(|| seg[sec].as_f64())
}

fn merge(
    fp: &str,
    out: &mut Vec<Bookmark>,
    intro: Option<&Value>,
    v4: Option<&Value>,
    duration: f64,
) {
    for (field, category, label) in [
        ("intro", "intro", "Intro"),
        ("recap", "recap", "Recap"),
        ("outro", "credits", "Credits"),
        ("preview", "preview", "Preview"),
        ("post_credits", "post_credits", "Post-credits scene"),
    ] {
        if out.iter().any(|b| b.category == category) {
            continue;
        }
        let confirmed_absent = intro.is_some_and(|v| v[format!("no_{field}")] == true);
        if confirmed_absent {
            continue;
        }
        // Keep all intervals from one source. Split credits may surround a scene.
        let key = if field == "outro" { "credits" } else { field };
        let entries = v4.and_then(|v| v[key].as_array()).into_iter().flatten();
        let fallback = intro
            .filter(|v| !(v["is_movie"] == true && matches!(field, "intro" | "recap")))
            .map(|v| &v[field])
            .filter(|v| v.is_object());
        let before = out.len();
        for (i, seg) in entries
            .enumerate()
            .map(|(i, s)| (Some(i), s))
            .chain(fallback.map(|s| (None, s)))
        {
            if i.is_none() && out.len() > before {
                break;
            }
            let start = seconds(seg, "start_ms", "start_sec")
                .or_else(|| (seg.get("start_ms") == Some(&Value::Null)).then_some(0.));
            let Some(start) = start.filter(|s| *s >= 0. && (duration <= 1. || *s < duration))
            else {
                continue;
            };
            let end = seconds(seg, "end_ms", "end_sec");
            if end.is_some_and(|e| e <= start)
                || (end.is_none()
                    && !(category == "credits" && seg.get("end_ms") == Some(&Value::Null)
                        || category == "post_credits"))
            {
                continue;
            }
            out.push(Bookmark {
                id: match i {
                    Some(i) => format!("tidb-{fp}-{category}-{i}"),
                    None => format!("introdb-{fp}-{category}"),
                },
                fingerprint: fp.to_owned(),
                title: label.into(),
                category: category.into(),
                start_secs: start,
                end_secs: end,
                created_at: chrono::Utc::now(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn provider_coordinates_and_movie_flags() {
        let mut lookup = Lookup {
            introdb: true,
            theintrodb: true,
            ..Default::default()
        };
        lookup.tags("Show [imdb-tt0903747] {tmdb-1396}");
        let (a, b) = lookup.urls(Some(0), Some(2), 100.125);
        assert!(a.unwrap().ends_with("imdb_id=tt0903747&season=0&episode=2"));
        assert!(b
            .unwrap()
            .ends_with("tmdb_id=1396&season=0&episode=2&duration_ms=100125"));
        assert!(lookup
            .urls(None, None, 0.)
            .0
            .unwrap()
            .ends_with("&is_movie=true"));
        assert_eq!(lookup.urls(Some(1), None, 0.), (None, None));
        lookup.tags("[tvdb-71663] [mapping-dvd]");
        let (public, v4) = lookup.urls(Some(1), Some(1), 0.);
        assert!(public.is_none());
        assert!(v4.unwrap().ends_with("&mapping=dvd"));
        assert!(lookup
            .urls(Some(1), Some(1), 0.)
            .1
            .unwrap()
            .contains("tvdb_id=71663"));
    }
    #[test]
    fn handles_split_credits_missing_boundaries_and_confirmed_absence() {
        let mut out = vec![];
        let intro = json!({"no_recap":true,"post_credits":{"start_sec":40,"end_sec":47},"outro":{"start_sec":30,"end_sec":59}});
        let v4 = json!({"intro":[{"start_ms":null,"end_ms":23000}],"credits":[{"start_ms":30000,"end_ms":40000},{"start_ms":47000,"end_ms":null}],"recap":[{"start_ms":0,"end_ms":2000}],"preview":[{"start_ms":8000,"end_ms":1000}]});
        merge("fp", &mut out, Some(&intro), Some(&v4), 60.);
        assert_eq!(out.len(), 4);
        assert_eq!((out[0].start_secs, out[0].end_secs), (0., Some(23.)));
        assert_eq!(out[2].end_secs, None);
        assert_eq!(out[3].category, "post_credits");
    }
}

#[test]
#[ignore = "Live public API check"]
fn public_timestamp_roundtrip() {
    let mut lookup = Lookup {
        introdb: true,
        theintrodb: true,
        ..Default::default()
    };
    lookup.tags("[imdb-tt0371746]");
    let mut bookmarks = vec![];
    let (tvdb, _) = lookup.fetch("movie", None, None, 7600., &mut bookmarks);
    assert!(tvdb.is_some());
    assert!(bookmarks.iter().any(|b| b.category == "post_credits"));
    assert!(!bookmarks
        .iter()
        .any(|b| b.id.starts_with("introdb-") && b.category == "intro"));
    lookup.tags("[tvdb-71663]");
    lookup.imdb = None;
    bookmarks.clear();
    assert_eq!(
        lookup.fetch("show", Some(1), Some(1), 0., &mut bookmarks).0,
        Some(71663)
    );
    assert!(bookmarks
        .iter()
        .any(|b| b.category == "intro" && b.start_secs == 0.));
}
