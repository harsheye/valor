# Remote playback checks

These results are from Apple Silicon macOS. The comparison uses headless libmpv, a public HTTPS video, and temporary servers bound to loopback. No private server credentials, mounted files, or media samples ship with the application.

## What changed

- Valor handles single byte ranges, HEAD, unsatisfiable ranges and If-Range. Unsupported multipart and malformed ranges fall back to a full response. Explicit keep-alive clients can reuse the socket for up to eight sequential reads, each with a new access check. At most three sockets can wait for another read, each for 200 ms.
- The offline action serializes transfers. A cache key binds a contiguous partial file to its server and fingerprint. The client requires the same strong ETag, offset and size before appending. It verifies the staged file with SHA-256 even after a 416 response. Buffer starvation interrupts background transfers and playback recovery triggers a new authorized request.
- On compatible Valor servers, a desktop quality change can prepare a second rendition without releasing the first viewer. Preparation needs a spare slot or a cache hit. The server checks the independent-segment declaration, playlist timing and the published TS file. The client reopens at the advancing playhead, retains track choices, rate and pause, and can restore the previous rendition on load failure. Old servers and urgent downgrades use immediate reopening. This still uses a single player decoder.
- Shared transcoding retains the existing route planner and encoder pressure feedback. Completed reusable archives include source version, encoding policy and track selection in the key. Other sessions use transient storage. Cleanup protects active sessions and aims for 80% of the high watermark.
- Managed mounts use read-only rclone profiles. The scanner reuses unchanged records. Probe requests for identical files coalesce and probes for the same managed mount are serialized. Failed directory reads leave cached database records intact.

## Current desktop playback decisions

- A server-started stream can seek locally if mpv reports seeking support and the current time and destination share one retained packet range. The target needs 0.5 seconds of preroll and one second of packets after it. Otherwise Valor requests a new stream at the absolute media time. Disk timeline estimates alone cannot authorize this fast path.
- The HTTP cache prioritizes the first missing bytes after the decoder cursor. Below five seconds of contiguous data it can displace the farthest speculative request to make room for the gap. The worker ceiling is five. An idle link does not trigger the four-worker slow-link boost. A four-second stall restarts the missing range at the last written byte.
- The disk ring favors the active read block and an estimated presentation block derived from mpv's stream position and queued bytes. ZIP cache trimming protects the page containing the playhead. ZIP readers restart with one prefetch worker after a seek and measure throughput again before increasing concurrency.
- HTTP 429 and 503 responses slow down requests. Numeric Retry-After delays are capped at 60 seconds. ZIP readers share the cooldown for an entry. HTTP 401 and 403 indicate an access failure.
- Regular remote playback starts with a two-second cache threshold. Repeated stalls can raise this to ten and fifteen seconds. When the paused decoder accumulates at least two seconds of packets at 1.5 media seconds per wall second or faster, the recovery threshold drops to at most two seconds. ZIP windows and short tails can lower it further.
- Background saves yield during remote loading, buffering and skip transitions. Low packet reserves normally pause saves below three seconds of playback and allow them again at seven seconds. A fully buffered tail or enough contiguous disk data can release the pause sooner. Ordinary downloads with a validator recheck the worker budget after batches of up to 2 MiB per worker. Healthy remote playback allows one worker, while paused or local playback allows up to four. Existing responses can still have bytes in flight.

## Playback scheduling checks

The app, player and UI library suites passed 439 tests with 20 opt-in tests skipped in the default run. Separate loopback checks passed for Valor Share original playback and prepared 360p playback, plus forward and backward seeks on HTTP sources with and without range support. The suites also exercised interrupted transfers, throttling, stalled ranges, cache pruning, ZIP handoffs and changing download concurrency.

A separate headless decoder check used a generated 480p H.264 clip with silent AAC audio. The loopback fixture delayed response bodies by 40 ms and paced 64 KiB writes every 44 ms for the first 512 KiB, then every 21 ms per connection. Across 30 opens and exact seeks, median / p95 times were 183 / 212 ms for opening and 395 / 506 ms for seeking. These measure libmpv playback restart. They do not establish a before-and-after speedup or predict real Wi-Fi performance.

## Earlier benchmark evidence

The [W3C-hosted Sintel trailer](https://media.w3.org/2010/05/sintel/trailer.mp4) completed 30 opens and 30 exact seeks. The final HTTPS run measured 130.51 ms median and 156.40 ms p95 for open, and 48.05 ms median and 69.08 ms p95 for seek. These measurements end at libmpv playback restart. They exclude display presentation latency.

A loopback HTTP fixture delayed each response by 20 or 100 ms and paced writes at 20 Mbps, 3 Mbps between 0.25 and 1.25 seconds, then 20 Mbps again. Each cell below gives median / p95 in milliseconds over 30 operations. The fixed run preceded the dynamic run. Local caching, encoder load and concurrent compilation can influence the measurements.

| Source | Fixed open | Dynamic open | Fixed seek | Dynamic seek |
| --- | ---: | ---: | ---: | ---: |
| MP4, 20 ms delay | 124 / 215 | 120 / 161 | 183 / 1138 | 176 / 1178 |
| MP4, 100 ms delay | 361 / 491 | 361 / 400 | 364 / 1222 | 357 / 1214 |
| MKV | 5 / 51 | 3 / 15 | 47 / 48 | 46 / 48 |
| HLS | 4 / 52 | 4 / 4 | 48 / 51 | 48 / 50 |
| Mounted MP4 | 3 / 5 | 4 / 50 | 48 / 50 | 47 / 50 |

Three more alternating pairs of 30 mounted opens each produced p95 values of 49.82–52.16 ms for fixed caching and 50.02–51.54 ms for dynamic caching. The initial difference did not reproduce. The slow 20 ms profile seeks still warrant investigation. Mounted paths normally use the local playback profile. The comparison harness explicitly applied the remote profile to that file.

- The actual Valor share test played the original trailer and prepared 360p output using mpv. ffprobe confirmed a leading keyframe. A seek reused the prepared session. Changing the rule denied subsequent cached reads. For 64 reads of 16 KiB each, one run took 11.44 ms with a new connection per request and 6.33 ms with reuse.
- The download test covered invalid credentials, 206 resume, matching 416 completion, replacement content, pause, starvation, a corrupt prefix and verified publication.
- Eight clients shared a 480p encoder. One switched to 360p while the other viewers retained their original playlist. Across four runs preparation took 61–271 ms and the subsequent server redirect took 0.32–0.56 ms. Cached segment p95 was 1.39–1.79 ms. A separate 60 second test used simultaneous VideoToolbox and libx264 streams. Control request p95 was 1.64 ms.
- SFTP, FTP, SMB and WebDAV all mounted through the macOS driverless path, indexed MP4 and WAV data, rescanned and unmounted. An SMB run took 202 ms and 1.84 ms for the two scans. The second scan read zero fingerprint bytes. These tests used local servers and temporary profiles.

## Reproduction

For a disposable read-only profile with a WAV and an MP4 over the scanner size floor, set `VALOR_TEST_PROFILE` to its rclone source. Set `VALOR_TEST_VIDEO` to a local H.264 MP4 taller than 360p with audio and `VALOR_TEST_STREAM` to a seekable test URL. Put rclone, mpv, FFmpeg, ffprobe and curl on PATH. On Apple Silicon with Homebrew, set `LIBRARY_PATH=/opt/homebrew/lib`.

```sh
cargo test --locked -p valor-app -p valor-ui -p valor-cast -p valor-library -p valor-player -p valor-core --lib -- --include-ignored --test-threads=1
```

Set `VALOR_REMOTE_TRACE=1` for opt-in timing, cache, throughput, frame-drop, A/V drift and scan diagnostics. To isolate changes, set individual environment variables before launching the relevant process. Unset them to restore normal behavior.

| Variable | Effect |
| --- | --- |
| VALOR_FIXED_CACHE | Keep the old player cache profile |
| VALOR_IMMEDIATE_SWITCH | Skip rendition preparation |
| VALOR_CLOSE_RANGES | Close after each range request |
| VALOR_FULL_READS | Ignore Range and send the entire original |
| VALOR_DISABLE_OFFLINE | Disable verified offline copies on the server |

## Remaining validation

Windows runtime and WinFsp, physical NAS and Wi-Fi, packet loss, disk exhaustion, HDR, subtitle and multi-audio hardware combinations remain unverified. The tests do not establish the proposed blackout, stalled-seconds, CPU or peak-memory targets. The trace observes rendered frames and audio timestamps within the player. It cannot measure physical display or speaker output. The server checks playlist-level alignment and TS integrity during preparation. Packet-level keyframe verification is a test check. No claim of gapless switching is made.
