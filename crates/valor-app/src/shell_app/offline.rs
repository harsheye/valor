//! One sequential, resumable original-file download. Credentials live only
//! in the current request. Never append unless the server proves continuity.
use ring::digest::{Context, SHA256};
use std::{
    fs::{File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Write},
    path::Path,
    process::Stdio,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

pub(crate) fn digest(reader: &mut impl Read) -> io::Result<String> {
    let mut hash = Context::new(&SHA256);
    let mut buf = vec![0; 256 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hex::encode(hash.finish().as_ref()))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Partial {
    tag: String,
    total: u64,
}

fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}
pub(crate) fn transfer(
    url: &str,
    base: &Path,
    dest: &Path,
    stop: &AtomicBool,
    draining: impl Fn() -> bool,
    progress: impl Fn(u64, u64),
) -> io::Result<()> {
    if url.contains(['"', '\\', '\r', '\n']) || !url.contains("/api/valor/stream/") {
        return Err(invalid("Expected a Valor original"));
    }
    if stop.load(Ordering::Relaxed) {
        return Err(io::Error::other("Download paused"));
    }
    if draining() {
        return Err(io::Error::from(io::ErrorKind::WouldBlock));
    }
    if dest.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Choose a new file name. Existing files are preserved.",
        ));
    }
    let original = valor_player::service::valor_stream_url_with(url, 0., Some("original"));
    let url = original.as_str();
    let part = base.with_extension("part");
    let meta = base.with_extension("json");
    let old = std::fs::read(&meta)
        .ok()
        .and_then(|data| serde_json::from_slice::<Partial>(&data).ok())
        .filter(|p| p.tag.len() == 64 && p.tag.bytes().all(|b| b.is_ascii_hexdigit()));
    let mut offset = part.metadata().map(|m| m.len()).unwrap_or_default();
    let mut config = format!("url = \"{url}\"\n");
    if let Some(saved) = &old {
        if offset > 0 && offset <= saved.total {
            config.push_str(&format!(
                "header = \"If-Range: \\\"{}\\\"\"\nrange = \"{}-\"\n",
                saved.tag, offset
            ));
        } else {
            offset = 0
        }
    } else {
        offset = 0
    }
    let mut child = super::silent_curl()
        .args([
            "-q",
            "--silent",
            "--no-buffer",
            "--globoff",
            "--proto",
            "=http,https",
            "--suppress-connect-headers",
            "--connect-timeout",
            "8",
            "--speed-time",
            "600",
            "--speed-limit",
            "1",
            "-i",
            "-H",
            "X-Valor-Offline: 1",
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let mut body = BufReader::new(child.stdout.take().unwrap());
    // A remote disk can spend minutes hashing a large file before sending headers.
    // Interrupt the pipe read on pause, including during that initial wait.
    std::thread::scope(|scope| {
        let (done, rx) = std::sync::mpsc::channel();
        scope.spawn(move || {
            while !stop.load(Ordering::Relaxed)
                && matches!(
                    rx.recv_timeout(Duration::from_millis(150)),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                )
            {}
            let _ = child.kill();
            let _ = child.wait();
        });
        let result = (|| -> io::Result<()> {
            input.write_all(config.as_bytes())?;
            drop(input);
            let mut header = String::new();
            loop {
                let n = body.by_ref().take(16384).read_line(&mut header)?;
                if n == 0 || header.len() > 16384 {
                    return Err(invalid("Invalid server response"));
                }
                if header.ends_with("\r\n\r\n") {
                    break;
                }
            }
            let status = header.split_whitespace().nth(1).unwrap_or("");
            let field = |key: &str| {
                header
                    .lines()
                    .filter_map(|l| l.split_once(':'))
                    .find(|(k, _)| k.eq_ignore_ascii_case(key))
                    .map(|(_, v)| v.trim())
                    .unwrap_or("")
            };
            if matches!(status, "401" | "403") {
                return Err(invalid(
                    "Access denied. Reconnect to the server before retrying.",
                ));
            }
            let tag = field("etag")
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or_else(|| invalid("Server does not support verified downloads"))?;
            let length = field("content-length")
                .parse::<u64>()
                .map_err(|_| invalid("Unknown length"))?;
            let total = offset
                .checked_add(length)
                .ok_or_else(|| invalid("Invalid size"))?;
            let resume = offset > 0 && old.is_some_and(|p| p.total == total && p.tag == tag);
            let total = match status {
                "200" if length > 0 => {
                    offset = 0;
                    length
                }
                "206"
                    if resume
                        && length > 0
                        && field("content-range")
                            == format!("bytes {}-{}/{}", offset, total - 1, total) =>
                {
                    total
                }
                "416"
                    if resume
                        && length == 0
                        && field("content-range") == format!("bytes */{total}") =>
                {
                    total
                }
                _ => return Err(invalid("Server did not confirm the requested byte range")),
            };
            let mut file = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(offset == 0)
                .open(&part)?;
            use std::io::Seek;
            file.seek(io::SeekFrom::Start(offset))?;
            std::fs::write(
                &meta,
                serde_json::to_vec(&Partial {
                    tag: tag.into(),
                    total,
                })?,
            )?;
            let mut buf = vec![0; 128 * 1024];
            while offset < total {
                if stop.load(Ordering::Relaxed) {
                    return Err(io::Error::other(
                        "Paused. Choose Save offline again to resume.",
                    ));
                }
                if draining() {
                    // Release the network connection while buffering, then reauthorize
                    // and validate the saved prefix before reading any further.
                    return Err(io::Error::from(io::ErrorKind::WouldBlock));
                }
                let n = body.read(&mut buf)?;
                if n == 0 || n as u64 > total - offset {
                    return Err(io::Error::other("Incomplete download. Retry to resume."));
                }
                file.write_all(&buf[..n])?;
                offset += n as u64;
                progress(offset, total);
            }
            file.sync_all()?;
            drop(file);
            // Verify exactly the bytes staged at the destination in one pass.
            let mut output = tempfile::Builder::new()
                .suffix(".part")
                .tempfile_in(dest.parent().ok_or_else(|| invalid("Choose a folder"))?)?;
            let mut source = File::open(&part)?;
            let mut hash = Context::new(&SHA256);
            let mut copied = 0;
            loop {
                if stop.load(Ordering::Relaxed) {
                    return Err(io::Error::other("Download paused"));
                }
                let n = source.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                output.write_all(&buf[..n])?;
                hash.update(&buf[..n]);
                copied += n as u64;
            }
            drop(source);
            if copied != total || hex::encode(hash.finish().as_ref()) != tag {
                let _ = std::fs::remove_file(&meta);
                return Err(invalid(
                    "Checksum mismatch. Retry to download a fresh copy.",
                ));
            }
            output.as_file().sync_all()?;
            if stop.load(Ordering::Relaxed) {
                return Err(io::Error::other("Download paused"));
            }
            output.persist_noclobber(dest).map_err(|e| e.error)?;
            let _ = std::fs::remove_file(part);
            let _ = std::fs::remove_file(meta);
            Ok(())
        })();
        let _ = done.send(());
        if result.is_err() && stop.load(Ordering::Relaxed) {
            return Err(io::Error::other(
                "Paused. Choose Save offline again to resume.",
            ));
        }
        result
    })
}

fn suggested_name(url: &str, title: Option<&str>) -> String {
    let leaf = url
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .split_once("://")
        .and_then(|(_, rest)| rest.split_once('/'))
        .and_then(|(_, path)| path.rsplit('/').next())
        .unwrap_or_default();
    let name = title
        .filter(|t| !t.trim().is_empty() && !t.contains("://"))
        .unwrap_or(leaf);
    let clean: String = name
        .chars()
        .filter(|c| !c.is_control() && !"/\\:*?\"<>|".contains(*c))
        .take(140)
        .collect();
    let clean = clean.trim_matches([' ', '.']);
    let mut result = if clean.is_empty() {
        "Media".to_owned()
    } else {
        clean.to_owned()
    };
    let media_ext = |s: &str| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "mp4"
                | "mkv"
                | "avi"
                | "mov"
                | "m4v"
                | "webm"
                | "ts"
                | "m2ts"
                | "flac"
                | "mp3"
                | "aac"
                | "m4a"
                | "ogg"
                | "opus"
                | "wav"
        )
    };
    if !result
        .rsplit_once('.')
        .is_some_and(|(_, ext)| media_ext(ext))
    {
        result.push('.');
        result.push_str(
            leaf.rsplit_once('.')
                .map(|(_, ext)| ext)
                .filter(|ext| media_ext(ext))
                .unwrap_or("media"),
        );
    }
    result
}

fn save_media(
    url: &str,
    dest: &Path,
    stop: &AtomicBool,
    playback: Option<&valor_player::SharedSnapshot>,
    progress: impl Fn(u64, Option<u64>, usize) + Sync,
) -> Result<(), &'static str> {
    let mut output = tempfile::Builder::new()
        .suffix(".part")
        .tempfile_in(dest.parent().ok_or("Choose a folder")?)
        .map_err(|_| "Cannot write to this folder")?;
    valor_player::download::save_with_playback(url, output.as_file_mut(), stop, playback, progress)?;

    output
        .as_file()
        .sync_all()
        .map_err(|_| "Could not finish saving")?;
    if stop.load(Ordering::Relaxed) {
        return Err("Download cancelled");
    }
    output
        .persist_noclobber(dest)
        .map_err(|_| "Cannot save. Choose a new name")?;
    Ok(())
}

pub(super) struct Job {
    pub(super) resumable: bool,
    stop: Arc<AtomicBool>,
    pub result: std::sync::mpsc::Receiver<String>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
impl super::ValorShellApp {
    pub(super) fn start_download(&mut self, server: String, fp: String) {
        if self.download.is_some() {
            return;
        }
        let Some(item) = self
            .state
            .connected_items()
            .find(|r| r.server_kind == "valor" && r.server_id == server && r.fingerprint == fp)
            .cloned()
        else {
            return;
        };
        let name = item
            .file_name
            .as_deref()
            .unwrap_or(&item.title)
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("media");
        let Some(dest) = rfd::FileDialog::new().set_file_name(name).save_file() else {
            return;
        };
        let Some(dirs) = directories::ProjectDirs::from("com", "valor", "Valor") else {
            return;
        };
        let folder = dirs.cache_dir().join("downloads");
        if self.folders.iter().any(|root| folder.starts_with(root))
            || std::fs::create_dir_all(&folder).is_err()
        {
            self.state.download_message = "Choose a library outside the app cache".into();
            return;
        }
        let key = hex::encode(ring::digest::digest(
            &SHA256,
            format!("{server}/{fp}").as_bytes(),
        ));
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.download = Some(Job {
            resumable: true,
            stop: stop.clone(),
            result: rx,
        });
        self.state.downloading = true;
        self.state.download_message = "Verifying original…".into();
        let snap = self.player.snapshot();
        std::thread::spawn(move || {
            let progress = std::cell::Cell::new(0);
            let r = loop {
                let attempt = transfer(
                    &item.stream_url,
                    &folder.join(&key),
                    &dest,
                    &stop,
                    || valor_player::download::worker_budget(&snap.read()) == 0,
                    |a, b| {
                        let pct = a.saturating_mul(100) / b;
                        if progress.replace(pct) != pct {
                            let _ = tx.send(format!("Saving offline · {pct}%"));
                        }
                    },
                );
                if !matches!(&attempt,Err(e) if e.kind()==io::ErrorKind::WouldBlock) {
                    break attempt;
                }
                let _ = tx.send("Waiting for playback to recover…".into());
                loop {
                    std::thread::sleep(Duration::from_millis(400));
                    if stop.load(Ordering::Relaxed)
                        || valor_player::download::worker_budget(&snap.read()) > 0
                    {
                        break;
                    }
                }
                if stop.load(Ordering::Relaxed) {
                    break Err(io::Error::other("Download paused"));
                }
            };
            let _ = tx.send(
                r.map(|_| "Saved offline".into())
                    .unwrap_or_else(|e| e.to_string()),
            );
        });
    }
    pub(super) fn download_current(
        &mut self,
        url: &str,
        title: Option<&str>,
        peer_index: Option<usize>,
    ) {
        let peer = peer_index.and_then(|i| self.state.all_remote_items.get(i));
        if url.contains("/api/valor/") {
            if let Some(item) = peer.filter(|r| r.server_kind == "valor") {
                self.start_download(item.server_id.clone(), item.fingerprint.clone());
            } else {
                self.state.download_message = "Reconnect to save the original".into();
            }
            return;
        }
        let source_name = peer
            .and_then(|r| r.file_name.as_deref())
            .or_else(|| self.remote_name_cache.get(url).and_then(|n| n.as_deref()));
        let name = suggested_name(url, source_name.or(title));
        let Some(dest) = rfd::FileDialog::new().set_file_name(name).save_file() else {
            return;
        };
        if dest.exists() {
            self.state.download_message = "Choose a new file name".into();
            return;
        }
        let url = url.to_owned();
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.download = Some(Job {
            resumable: false,
            stop: stop.clone(),
            result: rx,
        });
        self.state.downloading = true;
        self.state.download_message = "Connecting…".into();
        let playback = self.player.snapshot();
        std::thread::spawn(move || {
            let last = std::sync::Mutex::new(None::<std::time::Instant>);
            let result = save_media(&url, &dest, &stop, Some(&playback), |done, total, count| {
                let mut at = last.lock().unwrap();
                if at.is_some_and(|t| t.elapsed() < Duration::from_millis(250))
                    && total != Some(done)
                {
                    return;
                }
                *at = Some(std::time::Instant::now());
                let amount = total.filter(|&n| n > 0).map_or_else(
                    || valor_ui::media_stats::fmt_bytes(done),
                    |n| format!("{}%", done.saturating_mul(100) / n),
                );
                let unit = if count == 1 {
                    "connection"
                } else {
                    "connections"
                };
                let _ = tx.send(format!("{amount} · {count} {unit}"));
            });
            let message = result.err().unwrap_or("Download complete");
            let _ = tx.send(message.to_owned());
        });
    }

    pub(super) fn poll_download(&mut self, ctx: &eframe::egui::Context) {
        if let Some(job) = &self.download {
            if self.state.pause_download {
                job.stop.store(true, Ordering::Relaxed);
                self.state.pause_download = false;
            }
            loop {
                match job.result.try_recv() {
                    Ok(msg) => self.state.download_message = msg,
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(_) => {
                        self.state.downloading = false;
                        self.download = None;
                        break;
                    }
                }
            }
            ctx.request_repaint_after(Duration::from_millis(300));
        }
    }
}

#[cfg(test)]
mod media_download_tests {
    use super::*;
    use std::{net::TcpListener, thread, time::Instant};

    fn request(stream: &mut std::net::TcpStream) -> Option<(usize, usize)> {
        stream
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        let mut range = None;
        for line in BufReader::new(stream).lines() {
            let line = line.unwrap();
            if line.is_empty() {
                break;
            }
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                let (a, b) = value.split_once('-').unwrap();
                range = Some((a.parse().unwrap(), b.parse().unwrap()));
            }
        }
        range
    }

    fn accept(listener: &TcpListener) -> std::net::TcpStream {
        listener.set_nonblocking(true).unwrap();
        let start = Instant::now();
        loop {
            if let Ok((stream, _)) = listener.accept() {
                stream.set_nonblocking(false).unwrap();
                return stream;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "Missing connection"
            );
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn cancelled_download_removes_staging_file_and_preserves_destination() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("movie.mkv");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let mut s = accept(&listener);
            request(&mut s);
            write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ntest"
            )
            .unwrap();
        });
        let stop = AtomicBool::new(false);
        let result = save_media(&url, &dest, &stop, None, |_, _, _| {
            stop.store(true, Ordering::Relaxed)
        });
        server.join().unwrap();
        assert!(result.is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        assert_eq!(
            suggested_name("https://example.org/movie.mkv?token=secret", None),
            "movie.mkv"
        );
    }

    #[test]
    fn download_rechecks_playback_between_range_batches() {
        use valor_player::{PlaybackState, SharedSnapshot};
        let snapshot = SharedSnapshot::default();
        snapshot.write().path = Some("https://example.invalid/playing".into());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/movie", listener.local_addr().unwrap());
        let total = 11 * 1024 * 1024 + 1;
        let mut file = tempfile::tempfile().unwrap();
        let counts = std::sync::Mutex::new(Vec::new());
        thread::scope(|scope| {
            scope.spawn(|| {
                let mut received = 0;
                while received < total {
                    let mut conn = accept(&listener);
                    let (a, b) = request(&mut conn).unwrap();
                    let n = b - a + 1;
                    if a > 0 {
                        snapshot.write().state = PlaybackState::Playing;
                    }
                    write!(conn, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{total}\r\nETag: \"v1\"\r\nContent-Length: {n}\r\nConnection: close\r\n\r\n").unwrap();
                    conn.write_all(&vec![42; n]).unwrap();
                    received += n;
                }
            });
            valor_player::download::save_with_playback(&url, &mut file, &AtomicBool::new(false),
                Some(&snapshot), |_, _, n| counts.lock().unwrap().push(n)).unwrap();
        });
        assert_eq!(file.metadata().unwrap().len(), total as u64);
        let counts = counts.into_inner().unwrap();
        assert_eq!(counts.first(), Some(&4));
        assert_eq!(counts.last(), Some(&1));
    }

    #[test]
    fn four_concurrent_ranges_reassemble_out_of_order() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file.mkv", listener.local_addr().unwrap());
        let data = (0..4 * 1024 * 1024 + 19)
            .map(|i| (i % 251) as u8)
            .collect::<Vec<_>>();
        let mut file = tempfile::tempfile().unwrap();
        thread::scope(|scope| {
            scope.spawn(|| {
                let total=data.len();
                let mut probe=accept(&listener);
                assert_eq!(request(&mut probe),Some((0,0)));
                write!(probe,"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-0/{total}\r\nContent-Length: 1\r\nConnection: close\r\n\r\n\0").unwrap();
                drop(probe);
                // Hold all four requests until they are concurrently in flight.
                let mut pending = Vec::new();
                for _ in 0..4 {
                    let mut s=accept(&listener);
                    let (a,b)=request(&mut s).unwrap();
                    pending.push((a,b,s));
                }
                pending.sort_by_key(|p|p.0);
                for (a,b,mut s) in pending.into_iter().rev() {
                    write!(s,"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",b-a+1).unwrap();
                    s.write_all(&data[a..=b]).unwrap();
                }
            });
            valor_player::download::save(&url, &mut file, &AtomicBool::new(false), |_, _, n| {
                assert_eq!(n, 4)
            })
            .unwrap();
        });
        use std::io::Seek;
        file.rewind().unwrap();
        let mut got = Vec::new();
        file.read_to_end(&mut got).unwrap();
        assert!(got == data);
    }

    #[test]
    fn ignored_range_and_changed_response_fall_back_to_one_complete_file() {
        for changed in [false, true] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/file", listener.local_addr().unwrap());
            let server = thread::spawn(move || {
                let mut s = accept(&listener);
                assert_eq!(request(&mut s), Some((0, 0)));
                if changed {
                    write!(s,"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-0/9\r\nContent-Length: 1\r\nConnection: close\r\n\r\nx").unwrap();
                    drop(s);
                    s = accept(&listener);
                    assert_eq!(request(&mut s), Some((1, 8)));
                    write!(
                        s,
                        "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc"
                    )
                    .unwrap();
                    drop(s);
                    s = accept(&listener);
                    assert_eq!(request(&mut s), None);
                }
                write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ntest"
                )
                .unwrap();
            });
            let mut file = tempfile::tempfile().unwrap();
            valor_player::download::save(&url, &mut file, &AtomicBool::new(false), |_, _, n| {
                assert_eq!(n, 1)
            })
            .unwrap();
            server.join().unwrap();
            use std::io::Seek;
            file.rewind().unwrap();
            let mut data = String::new();
            file.read_to_string(&mut data).unwrap();
            assert_eq!(data, "test");
        }
    }
}
