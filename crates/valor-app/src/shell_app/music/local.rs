use super::*;
use lofty::{
    file::{AudioFile, TaggedFileExt},
    picture::PictureType,
    tag::{Accessor, ItemKey},
};
use std::collections::{HashSet, VecDeque};

#[derive(Clone, Default)]
pub(super) struct Lyrics {
    timed: Vec<(f64, String)>,
    plain: Vec<String>,
}
impl Lyrics {
    pub(super) fn parse(text: &str) -> Self {
        let mut result = Self::default();
        let mut offset = 0.;
        for line in text
            .trim_start_matches('\u{feff}')
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if let Some(value) = line
                .strip_prefix("[offset:")
                .and_then(|s| s.strip_suffix(']'))
            {
                offset = value.trim().parse::<i32>().unwrap_or_default() as f64 / 1000.;
                continue;
            }
            let mut rest = line;
            let mut stamps = vec![];
            while let Some((tag, next)) = rest.strip_prefix('[').and_then(|s| s.split_once(']')) {
                let Some((m, s)) = tag.split_once(':') else {
                    break;
                };
                let (Ok(m), Ok(s)) = (m.parse::<u32>(), s.parse::<f64>()) else {
                    break;
                };
                if !(0.0..60.).contains(&s) {
                    break;
                }
                stamps.push(m as f64 * 60. + s);
                rest = next;
            }
            if stamps.is_empty() {
                if !line.starts_with('[') {
                    result.plain.push(line.to_owned());
                }
            } else {
                for stamp in stamps {
                    result.timed.push((stamp, rest.trim().to_owned()));
                }
            }
        }
        result.timed.sort_by(|a, b| a.0.total_cmp(&b.0));
        for cue in &mut result.timed {
            cue.0 -= offset;
        }
        result
    }
    pub(super) fn empty(&self) -> bool {
        self.timed.is_empty() && self.plain.is_empty()
    }
    pub(super) fn line(&self, elapsed: f64, duration: f64) -> &str {
        if !self.timed.is_empty() {
            let i = self.timed.partition_point(|(at, _)| *at <= elapsed);
            return i.checked_sub(1).map_or("", |i| self.timed[i].1.as_str());
        }
        // Untimed lyrics follow approximate progress, including after a seek.
        let i = (elapsed / duration.max(1.) * self.plain.len() as f64) as usize;
        self.plain
            .get(i.min(self.plain.len().saturating_sub(1)))
            .map_or("", String::as_str)
    }
}

fn sidecar(path: &Path, ext: &str) -> Option<Lyrics> {
    let p = path.with_extension(ext);
    if std::fs::metadata(&p).ok()?.len() > 512 * 1024 {
        return None;
    }
    let lines = Lyrics::parse(&std::fs::read_to_string(p).ok()?);
    (!lines.empty()).then_some(lines)
}

pub(super) fn read(path: &Path, ctx: &egui::Context) -> Info {
    let mut info = Info {
        lyrics: sidecar(path, "lrc")
            .or_else(|| sidecar(path, "LRC"))
            .unwrap_or_default(),
        ..Default::default()
    };
    if let Ok(file) = lofty::read_from_path(path) {
        info.duration = file.properties().duration().as_secs_f64();
        if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
            info.title = tag.title().unwrap_or_default().into_owned();
            info.artist = tag.artist().map(|s| s.into_owned()).unwrap_or_else(|| {
                tag.get_string(&ItemKey::AlbumArtist)
                    .unwrap_or_default()
                    .into()
            });
            info.album = tag.album().unwrap_or_default().into_owned();
            info.genre = tag.genre().unwrap_or_default().into_owned();
            info.year = tag.year().map(|y| y.to_string()).unwrap_or_default();
            if info.lyrics.empty() {
                if let Some(text) = tag.get_string(&ItemKey::Lyrics) {
                    info.lyrics = Lyrics::parse(text);
                }
            }
            info.cover = tag
                .get_picture_type(PictureType::CoverFront)
                .or_else(|| tag.pictures().first())
                .filter(|p| p.data().len() < 8_388_608)
                .and_then(|p| artwork(p.data(), ctx));
        }
    }
    if info.lyrics.empty() {
        info.lyrics = sidecar(path, "lyrics.txt").unwrap_or_default();
    }
    if info.cover.is_none() {
        info.cover = local_cover(path.to_owned(), ctx);
    }
    info
}

#[derive(Default)]
pub(super) struct Cache {
    entries: VecDeque<(String, Info)>,
    waiting: HashSet<String>,
    worker: Option<MetadataWorker>,
}
type MetadataWorker = (mpsc::SyncSender<Song>, mpsc::Receiver<(String, Info)>);

impl Cache {
    pub(super) fn poll(&mut self) {
        if let Some((_, rx)) = &self.worker {
            while let Ok((key, info)) = rx.try_recv() {
                self.waiting.remove(&key);
                self.entries.push_front((key, info));
                self.entries.truncate(128);
            }
        }
    }
    pub(super) fn request(&mut self, song: &Song, ctx: &egui::Context) -> Option<&Info> {
        if !song.key.starts_with("file:") {
            return None;
        }
        if let Some(idx) = self.entries.iter().position(|(k, _)| k == &song.key) {
            if idx > 0 {
                let entry = self.entries.remove(idx)?;
                self.entries.push_front(entry);
            }
            return Some(&self.entries.front()?.1);
        }
        if self.waiting.contains(&song.key) {
            return None;
        }
        let (tx, _) = self.worker.get_or_insert_with(|| {
            let (tx, rx) = mpsc::sync_channel::<Song>(32);
            let (out, results) = mpsc::channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                while let Ok(song) = rx.recv() {
                    let info = read(Path::new(&song.path), &ctx);
                    if out.send((song.key, info)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
            (tx, results)
        });
        if tx.try_send(song.clone()).is_ok() {
            self.waiting.insert(song.key.clone());
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cues_follow_seeks_repeated_tags_and_gaps() {
        let l =
            Lyrics::parse("[ar:sample]\n[offset:100]\n[00:02.50][01:03]A\n[00:04.00]\n[00:10]B");
        assert_eq!(l.line(2., 70.), "");
        assert_eq!(l.line(2.41, 70.), "A");
        assert_eq!(l.line(5., 70.), "");
        assert_eq!(l.line(63., 70.), "A");
        assert_eq!(l.line(12., 70.), "B");
        assert_eq!(Lyrics::parse("A\nB").line(8., 10.), "B");
    }
}
