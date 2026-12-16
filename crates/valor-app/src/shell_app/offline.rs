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

pub(super) struct Job {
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
                    || {
                        let s = snap.read();
                        s.state == valor_player::PlaybackState::Buffering
                            || (s.state == valor_player::PlaybackState::Playing
                                && s.remote_starving)
                    },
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
                    let s = snap.read();
                    if stop.load(Ordering::Relaxed)
                        || !(s.state == valor_player::PlaybackState::Buffering
                            || (s.state == valor_player::PlaybackState::Playing
                                && s.remote_starving))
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
