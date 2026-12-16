# Valor remote playback optimization plan

**Decision** — Measure the delay between a user action and the first correct frame before increasing cache sizes. Start with the direct-file path and quality changes. Keep remote playback, transfer, and encoder changes behind separate experiments. See the [implementation and test report](REMOTE_PLAYBACK_RESULTS.md) for the measured results and outstanding checks.

## Baseline on the development Mac

I ran the existing eight-client loopback benchmark in [valor_share.rs](../crates/valor-app/src/valor_share.rs) with FFmpeg. Each run shared one initial HLS session, redirected one viewer to 2.25 seconds in completed output, changed that viewer from 480p to 360p and fetched 64 cached segments from the original session. The test also checked the control endpoint during the reads.

| Actual encoder | Initial redirects for eight clients | Cached seek redirect | Segment fetch p95 |
| --- | ---: | ---: | ---: |
| VideoToolbox, auto | 361 ms | 0.43 ms | 1.40 ms |
| VideoToolbox, QSV fallback | 295 ms | 0.37 ms | 1.55 ms |
| libx264 | 128 ms | 0.46 ms | 1.70 ms |
| VideoToolbox, auto repeat | 286 ms | 0.61 ms | 1.49 ms |

These are server timings on one machine with a short synthetic file. The test waits for the encoder to finish before seeking. It cannot rank encoders for real libraries or establish first-frame delay, stalls, audio continuity or performance over Wi-Fi. Reproduce with the [share benchmark instructions](SHARE_PERFORMANCE.md).

## 1. Establish the playback baseline first

- Add an anonymous per-open trace spanning source selection, metadata lookup, access check, first response byte, playlist, first decodable segment, decoder ready, first presented frame and first audio. Record cache hit, encoder queue time and whether the source is direct, remuxed or transcoded. Exclude paths, URLs, credentials and titles.
- In [service.rs](../crates/valor-player/src/service.rs), sample buffer seconds, cache bytes, recent transfer rate, paused-for-cache, dropped frames and A/V drift at one-second intervals. Capture timestamps for each seek and switch. Distinguish a full idle cache from a stalled transfer. Use [mpv cache properties](https://mpv.io/manual/stable/#command-interface-demuxer-cache-state).
- Run 30 opens and seeks per case on Windows and macOS. Test cold and warm caches, one and eight viewers, direct MP4/MKV, HLS, music and network folders. Include a slow disk, 20 ms LAN, 100 ms WAN, a 20 → 3 → 20 Mbps change, 1% loss, disconnect and resume. Test subtitles, HDR, multi-audio and transcoder saturation separately.
- Compare median and p95 time to first frame, seek to correct frame, switch blackout, stalls per hour, stalled seconds per hour, switch reversals, unused bytes, peak memory and encoder CPU. Keep a baseline run with current defaults for each device.

## 2. Make partial reads and downloads reliable

**First change to try.** Audit parse_range and serve_file_range in [valor_share.rs](../crates/valor-app/src/valor_share.rs). The current code can return a whole file for an out-of-bounds request and takes the first range of a multipart request. Separate malformed, unsupported multipart and unsatisfiable cases. Test 0–0, suffix, open end, empty file, last byte and past EOF. Verify HEAD, 206, Content-Length, Content-Range and 416 with the correct total. Implement a strong representation validator and If-Range before permitting append. Follow [RFC 9110 range semantics](https://www.rfc-editor.org/rfc/rfc9110.html#section-14) and [If-Range](https://www.rfc-editor.org/rfc/rfc9110.html#section-13.1.5).

**Downloads.** Use an explicit offline action and a temporary file outside scanned roots. Persist the source identity, verified byte intervals, expected length and validator. Resume only on a matching 206 at the requested offset. Restart safely on 200 or changed content. On 416 verify completion before publishing. Reauthorize on retry, respect revoked access, cap concurrency and pause background transfers when the active player drains. Verify length and available digest, then atomically rename. Test interrupted writes, server replacement, expired credentials, cancellation and disk full. Never treat an HLS fragment as a complete download.

**File handling.** Compare pooled connections against the current per-response close. Keep control requests responsive under large reads. For remote folders measure directory listing, fingerprint reads and probe bytes separately. Batch listings where possible, reuse unchanged metadata and limit simultaneous probes per source. Prevent a failed listing from erasing a healthy catalog. Prefer direct play on compatible devices, then remux, then transcode only the incompatible tracks.

## 3. Reduce quality-switch gaps

[AutoQuality](../crates/valor-player/src/auto_quality.rs) already uses smoothed rate, buffer drain, encoder pressure and different up/down cooldowns. The desktop player calls restart_at_media_time when Auto selects a new rung. Measure that restart before tuning the thresholds.

1. Compare current restart with preparing just the next aligned segment while the current rendition continues. Switch only once the target has a decodable keyframe and matching presentation time. Cancel stale preparation on seek, new selection or quit. Keep the current rendition if preparation times out. Reserve a second encoder only when there is spare capacity.
2. Preserve position, paused state, rate, audio and subtitle choices. Skip the switch if the tail is fully buffered. Manual quality stays pinned until Auto is chosen. On decoder incompatibility fall back to the existing reopen path. Check [HLS variant alignment](https://www.rfc-editor.org/rfc/rfc8216.html#section-6.2.4) and [FFmpeg independent segments](https://ffmpeg.org/ffmpeg-formats.html#hls-2).
3. Replay measured traces through AutoQuality. Compare actual segment bytes per second with the existing height thresholds. Hold upgrades during encoder backpressure and distinguish encoder delay from a weak link. Reject a setting that improves average quality by causing more stalls.

## 4. Bound cache and improve smoothness

Current profiles include 120 seconds of cache with forward limits of 300 or 600 MiB and backward limits of 100 or 200 MiB. Measure resident memory and waste before changing these ceilings. Compare the existing 0.5-second startup gate with 1 and 2 seconds only on unstable links. Budget by bitrate and available memory, keep a small back-seek window, and reduce speculative reads after repeated seeks. See [mpv cache controls](https://mpv.io/manual/stable/#options-cache-pause-wait).

Keep the existing shared encoder and completed-segment reuse. Validate cache identity against actual source version, track selection, codec, HDR, subtitle and encoder options. Pin active sessions, enforce disk high/low watermarks, remove unfinished writes after crashes, and purge inaccessible private data. Review the current public immutable headers on protected segments. Require authorization before cache hits and never combine different representations. See [HTTP caching of partial responses](https://www.rfc-editor.org/rfc/rfc9111.html#section-3.3).

## Release gates

Proposed targets for controlled comparisons, not measured results. Require zero incorrect resumes, skipped scenes, lost tracks, unauthorized cache hits or corrupted downloads. Target at least 25% lower p95 switch blackout and 20% fewer stalled seconds on the constrained profile, without over 5% regression in LAN startup, peak memory or CPU. Roll out range handling, switch preparation and buffer policy independently, with a separate rollback switch for each. Repeat the eight-viewer test and verify the other seven viewers remain uninterrupted.
