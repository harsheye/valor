//! Pace a single HTTP 200 response. Closing it can cost the entire prefix.
use super::*;

#[derive(Default)]
pub(super) struct Pacer {
    next: Option<Instant>,
    cursor: u64,
    last_progress: Option<Instant>,
}

impl Pacer {
    // Give the decoder full speed until 80% of its forward allowance is ready.
    // From 80% to 90%, taper from 2x to 0.1x and hold there until full.
    // If the decoder stops reading, stretch the remaining
    // space over several minutes, even for a small in-memory cache.
    pub(super) fn rate(
        &mut self,
        now: Instant,
        offset: u64,
        ready: u64,
        capacity: u64,
        bitrate: f64,
        paused: bool,
    ) -> Option<f64> {
        if self.cursor != offset || self.last_progress.is_none() {
            self.cursor = offset;
            self.last_progress = Some(now);
        }
        let free = capacity.saturating_sub(ready);
        if free * 5 > capacity {
            self.next = None;
            return None;
        }
        let fraction = (free * 10).saturating_sub(capacity) as f64 / capacity.max(1) as f64;
        let rate = bitrate * (0.1 + 1.9 * fraction);
        if paused
            || self
                .last_progress
                .is_some_and(|t| now.duration_since(t) >= Duration::from_secs(2))
        {
            return Some(rate.min((free as f64 / 300.).max(1024.)));
        }
        Some(rate)
    }

    pub(super) fn wait(&self, now: Instant) -> Option<Duration> {
        self.next.and_then(|at| at.checked_duration_since(now))
    }

    pub(super) fn consumed(&mut self, start: Instant, bytes: usize, rate: Option<f64>) {
        self.next = rate.map(|r| start + Duration::from_secs_f64(bytes as f64 / r));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taper_tracks_forward_fill_and_releases_on_drain() {
        let mut p = Pacer::default();
        let t = Instant::now();
        let cap = 100 * BLOCK;
        let speed = 3_000_000.;
        assert_eq!(p.rate(t, 0, 79 * BLOCK, cap, speed, false), None);
        assert_eq!(
            p.rate(t, 0, 80 * BLOCK, cap, speed, false),
            Some(2. * speed)
        );
        assert_eq!(
            p.rate(t, 0, 85 * BLOCK, cap, speed, false),
            Some(1.05 * speed)
        );
        assert!(p.rate(t, 0, 90 * BLOCK - 1, cap, speed, false).unwrap() > speed / 10.);
        assert_eq!(
            p.rate(t, 0, 90 * BLOCK, cap, speed, false),
            Some(speed / 10.)
        );
        assert_eq!(
            p.rate(t, 0, 99 * BLOCK, cap, speed, false),
            Some(speed / 10.)
        );
        let slow = p.rate(t, 0, 90 * BLOCK, cap, speed, true).unwrap();
        assert!(slow > 0. && slow < 20_000.);
        assert_eq!(
            p.rate(t + Duration::from_secs(3), 0, 90 * BLOCK, cap, speed, false),
            Some(slow)
        );
        p.consumed(t, 1024, Some(slow));
        assert!(p.wait(t).is_some());
        assert_eq!(
            p.rate(
                t + Duration::from_secs(3),
                22 * BLOCK,
                68 * BLOCK,
                cap,
                speed,
                false
            ),
            None
        );
        assert!(p.wait(t).is_none());
    }
}

#[cfg(test)]
mod connection_tests {
    use super::*;
    use std::io::BufRead;

    fn request(stream: &TcpStream) -> String {
        let mut lines = std::io::BufReader::new(stream).lines().map(Result::unwrap);
        lines
            .by_ref()
            .take_while(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
            .to_lowercase()
    }

    #[test]
    fn sequential_pause_keeps_one_connection_and_resumes_fast() {
        let _guard = test_root_lock();
        let origin = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!("http://{}/slow.bin", origin.local_addr().unwrap());
        let config = NetworkCache {
            disk_mb: 64,
            disk_forward_pct: 10,
            retention_minutes: 0,
            ..Default::default()
        };
        let cap = Limits::from(config).ahead;
        let session = Session::start(&url, config).unwrap();
        session.shared.state.lock().paused = true;
        let (mut sock, _) = origin.accept().unwrap();
        let _ = request(&sock);
        let server = thread::spawn(move || {
            write!(
                sock,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                cap * 3
            )
            .unwrap();
            let _ = sock.write_all(&vec![1; (cap * 3) as usize]);
        });
        let wait_for = |threshold| {
            let start = Instant::now();
            while session.shared.meter.stats().bytes < threshold {
                assert!(start.elapsed() < Duration::from_secs(4));
                thread::sleep(Duration::from_millis(10));
            }
        };
        wait_for(cap * 8 / 10);
        let before = session.shared.meter.stats().bytes;
        thread::sleep(Duration::from_millis(550));
        let after = session.shared.meter.stats().bytes;
        assert!(after > before && after - before < 64 * 1024 && after < cap);
        {
            let mut state = session.shared.state.lock();
            state.offset = cap / 2;
            state.paused = false;
        }
        session.shared.wake.notify_all();
        wait_for(cap + cap / 4);
        origin.set_nonblocking(true).unwrap();
        assert_eq!(
            origin.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        drop(session);
        server.join().unwrap();
    }

    #[test]
    fn sequential_reconnect_requests_gap_and_refuses_large_replay() {
        let _guard = test_root_lock();
        for partial in [false, true] {
            let origin = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let url = format!(
                "http://{}/replay-{partial}.bin",
                origin.local_addr().unwrap()
            );
            let gap = 9 * 1024 * 1024;
            let total = gap + 32;
            let session = Session::start(
                &url,
                NetworkCache {
                    retention_minutes: 0,
                    ..Default::default()
                },
            )
            .unwrap();
            let (mut sock, _) = origin.accept().unwrap();
            let _ = request(&sock);
            write!(
                sock,
                "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            sock.write_all(&vec![1; gap]).unwrap();
            drop(sock);
            origin.set_nonblocking(true).unwrap();
            let start = Instant::now();
            let mut retry = loop {
                if let Ok((s, _)) = origin.accept() {
                    break s;
                }
                assert!(start.elapsed() < Duration::from_secs(4));
                thread::sleep(Duration::from_millis(10));
            };
            assert!(request(&retry).contains(&format!("range: bytes={gap}-")));
            if partial {
                write!(retry,"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {gap}-{}/{total}\r\nContent-Length: 32\r\nConnection: close\r\n\r\n",total-1).unwrap();
            } else {
                write!(
                    retry,
                    "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
            }
            let _ = retry.write_all(&[2; 32]);
            drop(retry);
            while session.issue().is_none() && session.shared.meter.stats().bytes < total as u64 {
                assert!(start.elapsed() < Duration::from_secs(5));
                thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(session.issue(), (!partial).then_some("VAL-121"));
            assert_eq!(
                session.shared.meter.stats().bytes,
                if partial { total } else { gap } as u64
            );
        }
    }

    #[test]
    fn sequential_resume_discards_prefix_until_old_buffer_then_saves() {
        let _guard = test_root_lock();
        let dir = root();
        let _ = fs::remove_dir_all(&dir);
        let origin = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!("http://{}/resume-mid.bin", origin.local_addr().unwrap());
        let block = BLOCK as usize;
        // 5 blocks total: 0..2 missing, 2..4 cached from prior session (with partial block 4), 4 tail uncached.
        let partial_len = 128 * 1024;
        let total = 5 * block;
        let mut payload = vec![0u8; total];
        for i in 0..5 {
            let start = i * block;
            payload[start..start + block].fill((i + 1) as u8);
        }
        let key = cache_key(&url, total as u64, "", "");
        let url_hash = blake3::hash(url.as_bytes()).to_hex().to_string();
        let meta = meta_path(&dir, &url_hash);
        let manifest = Manifest {
            size: total as u64,
            ranges: false,
            key: key.clone(),
            etag: String::new(),
            last_modified: String::new(),
        };
        let config = NetworkCache {
            disk_mb: 64,
            disk_forward_pct: 50,
            retention_minutes: 60,
            ..Default::default()
        };
        let limits = Limits::from(config);
        {
            let mut store = Store::open_media(dir.clone(), key.clone(), limits, total as u64).unwrap();
            store.meta_path = Some(meta.clone());
            manifest.save(&meta).unwrap();
            store.append(2 * BLOCK, &payload[2 * block..3 * block]).unwrap();
            store.append(3 * BLOCK, &payload[3 * block..4 * block]).unwrap();
            store.append(4 * BLOCK, &payload[4 * block..4 * block + partial_len]).unwrap();
            // Simulate exiting while playing inside block 3.
            store.resume_point = Some((60.0, 3 * BLOCK + 512 * 1024));
        }
        // Verify Drop persisted resume_point even for sequential (!ranges) media.
        assert!(Manifest::resume_start(&meta, 60.0, total as u64).is_some());

        let server = thread::spawn(move || {
            let (mut sock, _) = origin.accept().unwrap();
            let _ = request(&sock);
            write!(
                sock,
                "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            let _ = sock.write_all(&payload);
        });

        let session = Session::start_at(&url, config, 60.0).unwrap();
        // Exposed window must include the old cached buffer 2..4+partial (not (0, 0)).
        let win = session.sequential_window(100.0).unwrap();
        assert!(win.0 <= 40.1 && win.1 >= 80.0, "unexpected window: {win:?}");

        // Playback reads from the old buffer while the prefix 0..2 is downloaded & discarded.
        let mut req = ureq::get(&session.url)
            .header("Range", format!("bytes={}-{}", 2 * block, 2 * block + 64 * 1024 - 1))
            .call()
            .unwrap();
        let got = req.body_mut().read_to_vec().unwrap();
        assert_eq!(got, vec![3u8; 64 * 1024]);

        // Wait until the download has caught up past the old buffer and saved the rest of block 4.
        let deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < deadline {
            let done = {
                let s = session.shared.state.lock();
                s.store
                    .as_ref()
                    .is_some_and(|st| st.sizes.get(&4) == Some(&BLOCK))
            };
            if done {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        {
            let s = session.shared.state.lock();
            let store = s.store.as_ref().unwrap();
            // Prefix blocks 0 and 1 must NOT have been saved to disk.
            assert!(!store.sizes.contains_key(&0), "block 0 should have been discarded");
            assert!(!store.sizes.contains_key(&1), "block 1 should have been discarded");
            // Old buffer blocks 2 and 3 must still be intact.
            assert_eq!(store.sizes.get(&2), Some(&BLOCK));
            assert_eq!(store.sizes.get(&3), Some(&BLOCK));
            // Block 4 tail after the old buffer must have been saved.
            assert_eq!(
                store.sizes.get(&4),
                Some(&BLOCK),
                "issue={:?} handshake_failed={} frontier={} offset={} meter={} sizes={:?}",
                s.issue,
                s.handshake_failed,
                s.frontier,
                s.offset,
                session.shared.meter.stats().bytes,
                store.sizes
            );
            let mut tail = vec![0u8; 64];
            let read_pos = 4 * BLOCK + partial_len as u64;
            assert_eq!(store.read(read_pos, &mut tail).unwrap(), 64);
            assert_eq!(tail, vec![5u8; 64]);
        }
        drop(session);
        server.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }
}
