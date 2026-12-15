use chrono::{DateTime, Local};
use nom_exif::{read_track, TrackInfoTag};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};
use valor_ui::video_grid::VideoMetadata;

// Independent of connectivity. Only consider settlements within ~12 km.
fn nearby_city(lat: f64, lon: f64) -> Option<String> {
    type City = (f64, f64, &'static str);
    static CITIES: std::sync::OnceLock<Vec<City>> = std::sync::OnceLock::new();
    let cities = CITIES.get_or_init(|| {
        include_str!("../../../assets/cities.tsv").lines().skip(1).filter_map(|line| {
            let mut fields = line.splitn(3, '\t');
            Some((fields.next()?.parse().ok()?, fields.next()?.parse().ok()?, fields.next()?))
        }).collect()
    });
    let x = lat.to_radians().cos();
    let start = cities.partition_point(|c| c.0 < lat - 0.11);
    cities[start..].iter().take_while(|c| c.0 <= lat + 0.11)
        .map(|&(a,b,name)| ((a-lat).powi(2) + ((b-lon)*x).powi(2), name))
        .filter(|(d,_)| *d <= 0.0116)
        .min_by(|a,b| a.0.total_cmp(&b.0))
        .map(|(_,name)| name.to_owned())
}

#[test]
fn location_uses_nearby_names_only() {
    assert!(nearby_city(30.755,76.618).is_some());
    assert!(nearby_city(0.,0.).is_none());
}

pub fn read(path: &Path, thumbnail: &Path) -> VideoMetadata {
    let modified = path
        .metadata()
        .ok()
        .and_then(|m| m.modified().ok())
        .map(DateTime::<Local>::from);
    let track = read_track(path).ok();
    let tag = |k| track.as_ref()?.get(k);
    let recorded = tag(TrackInfoTag::CreateDate)
        .and_then(|v| v.as_datetime())
        .map(|d| d.into_naive())
        .filter(|d| d.and_utc().timestamp() > 0);
    let date = recorded
        .map(|d| d.format("%d %b %Y").to_string())
        .or_else(|| modified.map(|d| format!("Modified {}", d.format("%d %b %Y"))))
        .unwrap_or_default();
    let location = track
        .as_ref()
        .and_then(|t| t.gps_info())
        .and_then(|g| Some((g.latitude_decimal()?, g.longitude_decimal()?)))
        .and_then(|(lat, lon)| nearby_city(lat, lon));
    let size = tag(TrackInfoTag::Width)
        .and_then(|v| v.as_u32())
        .zip(tag(TrackInfoTag::Height).and_then(|v| v.as_u32()))
        .filter(|(w, h)| *w > 0 && *h > 0);
    let thumb = image::image_dimensions(thumbnail).ok();
    let turn = if path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "mp4" | "mov" | "m4v" | "3gp"
        )
    }) {
        File::open(path)
            .ok()
            .and_then(|mut f| {
                let len = f.metadata().ok()?.len();
                quarter_turn(&mut f, len, 0, &mut 1024)
            })
            .unwrap_or(0)
    } else {
        0
    };
    // Windows' thumbnail provider may have applied the display matrix already.
    let rotate = match (size, thumb) {
        (Some((w, h)), Some((tw, th))) if (w > h) == (tw > th) => turn,
        _ => 0,
    };
    let display = thumb
        .map(|(w, h)| if rotate != 0 { (h, w) } else { (w, h) })
        .or_else(|| size.map(|(w, h)| if turn != 0 { (h, w) } else { (w, h) }));
    VideoMetadata {
        date,
        recorded,
        modified,
        location,
        rotate,
        aspect: display.map(|(w, h)| w as f32 / h as f32),
        size,
    }
}

// nom-exif reports encoded dimensions. Inspect only moov/trak/tkhd for
// camera orientation, skipping media payloads and audio-only tracks.
fn quarter_turn(
    f: &mut (impl Read + Seek),
    end: u64,
    depth: usize,
    budget: &mut usize,
) -> Option<i8> {
    let mut start = f.stream_position().ok()?;
    while end.checked_sub(start)? >= 8 && *budget > 0 {
        *budget -= 1;
        let mut header = [0; 8];
        f.read_exact(&mut header).ok()?;
        let mut len = u32::from_be_bytes(header[..4].try_into().ok()?) as u64;
        if len == 1 {
            let mut wide = [0; 8];
            f.read_exact(&mut wide).ok()?;
            len = u64::from_be_bytes(wide);
        }
        let next = if len == 0 {
            end
        } else {
            start.checked_add(len)?
        };
        let body = f.stream_position().ok()?;
        if next < body || next > end {
            return None;
        }
        if &header[4..] == [b"moov", b"trak", b"tkhd"][depth] {
            if depth < 2 {
                if let Some(t) = quarter_turn(f, next, depth + 1, budget) {
                    return Some(t);
                }
            } else if next - body >= 84 {
                let mut version = [0];
                f.read_exact(&mut version).ok()?;
                let matrix = body + if version[0] == 1 { 52 } else { 40 };
                if next - matrix < 44 {
                    return None;
                }
                f.seek(SeekFrom::Start(matrix)).ok()?;
                let mut m = [0; 44];
                f.read_exact(&mut m).ok()?;
                let word = |n: usize| i32::from_be_bytes(m[n..n + 4].try_into().unwrap());
                if word(36) != 0 && word(40) != 0 {
                    return Some(match (word(0), word(4), word(12)) {
                        (0, 65536, -65536) => 1,
                        (0, -65536, 65536) => -1,
                        _ => 0,
                    });
                }
            }
        }
        f.seek(SeekFrom::Start(next)).ok()?;
        start = next;
    }
    None
}

#[test]
fn portrait_matrix_after_audio_track() {
    fn atom(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
        [
            ((data.len() + 8) as u32).to_be_bytes().as_slice(),
            name,
            data,
        ]
        .concat()
    }
    let mut body = [0; 84];
    body[44..48].copy_from_slice(&65536i32.to_be_bytes());
    body[52..56].copy_from_slice(&(-65536i32).to_be_bytes());
    body[76] = 1;
    body[80] = 1;
    let movie = atom(
        b"moov",
        &[
            atom(b"trak", &atom(b"tkhd", &[0; 84])),
            atom(b"trak", &atom(b"tkhd", &body)),
        ]
        .concat(),
    );
    let len = movie.len() as u64;
    assert_eq!(
        quarter_turn(&mut std::io::Cursor::new(movie), len, 0, &mut 32),
        Some(1)
    );
}
