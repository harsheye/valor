# Valor remote download and playback rules

This is a source-level reference for the Rust desktop player. It covers direct HTTP media, supported ZIP entries, and the separate file-save path. The final sections describe the boundary with Valor Share and other sources. Values are compiled defaults and decision thresholds. A user's saved settings, provider and current buffer can change the observed behavior.

**Read the counters separately.** Downloaded bytes can belong to a later part of the file. Contiguous bytes reach only as far as the next gap. The player still has to parse the container, find a usable video frame and advance its playback clock.

| Stage | Direct file | ZIP entry |
|---|---|---|
| Identify | Probe the file or use a compatible cached result | Inspect the archive directory and select a supported entry |
| Fetch | Request file byte ranges or read sequentially | Map entry bytes to archive ranges |
| Store | Write partial and complete blocks to the disk store when enabled | Validate and publish pages to RAM and optionally disk |
| Deliver | Local HTTP endpoint when eligible, otherwise the source URL | Local HTTP endpoint exposing the selected video |
| Play | libmpv demuxes, buffers, decodes and presents | Same player sees a seekable media file |

## 1. Classify the source

[Inspection and routing](../crates/valor-player/src/remote_zip.rs) · [Clipboard](../crates/valor-app/src/shell_app/clipboard.rs) · [Network UI](../crates/valor-app/src/shell_app/network.rs)

- A single link can be direct media or a ZIP. A previous title or TMDB match is separate from transport detection. Keep signed URL parameters intact. Normalize supported provider links such as Pixeldrain.
- Filename and URL hints guide which probe to try first. A normal HTTP media preview requests bytes 0–32,767. ZIP magic, a ZIP attachment name or a ZIP MIME type can switch it to archive inspection. A ZIP-looking link that returns identifiable media can switch to direct playback.
- A known ZIP tries a tail of up to 69,729 bytes for the directory footer. A usable size hint can turn this into an explicit range. If necessary, probe the first four bytes. Unknown files can use the full 32 KiB prefix.
- For multiple archive links, check the 16-link limit before deduplication. Probe unique links concurrently, merge in input order and cancel siblings on fatal failure or a non-archive. This combines separate archives, without concatenating arbitrary files into one ZIP.
- Direct preview allows three attempts with delays of 0, 250 and 1,000 ms. Skip the third if five seconds have already elapsed before that attempt. Transport failures, 408 and server errors can retry. Archive detection retries range or connection errors twice, after 250 and 600 ms.
- Distinguish permission errors, missing or expired resources, host limits, blocked hotlinks, web pages, unsupported files and connectivity failures. Check up to 2,048 body bytes for recognized denial or quota responses. A web page can trigger a supported direct-link conversion followed by a fresh media check.
- Reject recognized non-media responses including images, PDF, RAR, 7z, executable formats and plain text without a playlist header. A successful browser download alone does not establish random-access support.
- A complete, valid direct prefix can seed playback and avoid fetching those bytes again. The one-use seed map retains up to 16 entries for under 30 seconds.
- Direct disk caching excludes non-HTTP(S) URLs, line breaks, M3U/M3U8/DASH paths, existing Valor ZIP and torrent loopback routes and server-started streams. With disk disabled, the ordinary direct path bypasses the disk proxy. GoFile has a special resolver exception.
- ZIP directory reuse requires positive retention, a timestamp no later than now and age strictly below the retention interval.

## 2. Validate the archive

[Archive reader](../crates/valor-player/src/remote_zip.rs) · [HTTP reader](../crates/valor-player/src/remote_zip/origin.rs)

- Require random-access HTTP responses for remote ZIP reads. Validate 206, exact Content-Range, absent or identity encoding and Content-Length when supplied. Use the stored validator where available. Do not accept an unsolicited whole archive as the requested piece.
- Parse standard ZIP and ZIP64. Check directory bounds, signatures, disk fields, offsets and lengths. Accept at most 20,000 directory entries and up to 4,096 trailing zero bytes after a valid footer and comment.
- Video candidates use MKV, MP4, MOV, AVI, WebM, M4V, TS, M2TS, WMV, FLV, MPG or MPEG extensions. Being listed does not guarantee the entry is streamable.
- Require a nonempty unencrypted entry. Method 0 requires equal packed and unpacked sizes. Method 8 requires the supported stored-block layout, with five header bytes per 32 KiB of payload including the final partial block. Arbitrary variable-compression DEFLATE cannot use this mapping.
- Check the local header, method, encryption flags, name and extra-field offsets, archive end and overlap with later entries. Validate stored blocks and strip their headers before exposing media bytes. The player sees byte zero of the video, not byte zero of the ZIP.
- Buffered metadata reads have an 8 MiB + 8 KiB ceiling. Streamed reads allow 32 MiB of payload plus up to 5,120 bytes of block headers. Publish each 512 KiB cache page as it becomes available. The last page may be shorter.

## 3. Select request size and concurrency

[Shared calculation](../crates/valor-player/src/range_plan.rs) · [Direct scheduler](../crates/valor-player/src/disk_cache.rs) · [ZIP scheduler](../crates/valor-player/src/remote_zip/prefetch.rs)

**Automatic selection.** Both desktop profiles start with adaptive scheduling for direct and ZIP media of at least 64 MiB. Each source compares the algorithms independently. The [selector](../crates/valor-player/src/range_plan/switching.rs) measures progress at the first gap over four-second windows, capped by the bytes actually received. It uses a recent high rate on that source as an estimate of available capacity.

When that estimate is at least twice the media rate, five consecutive positive samples below both 40% of that estimate and 1.5 times the media rate trigger a trial. Three more samples must show at least a 25% gain to retain the other strategy. A 60-second cooldown limits repeat trials. Seeks, full windows and throttle waits interrupt comparisons. Neither policy changes the playhead, cache ownership or server limits. Enable VALOR_REMOTE_TRACE to inspect trials and outcomes.

Conservative direct scheduling uses 8 MiB segments and at most five requested workers. Conservative ZIP scheduling uses one worker under pressure and at most six otherwise, with individual pages under pressure or without disk and up to eight pages per normal batch.

1. For files of at least 64 MiB, estimate media bytes per second from the selected file size and duration. ZIP uses unpacked video bytes. Assume 2 MiB/s until duration arrives. Round the normal five-second request up to 4, 8, 16 or 32 MiB.
2. At startup or after a seek, discard old speed samples, cancel obsolete transfers and keep completed cache pages. Start one request of up to 32 MiB at the first missing block. Cache boundaries, EOF, ownership, memory and skip limits can shorten it.
3. Sample how far the first gap advances each second. Under ten seconds ready, add one helper per positive sample below 1.5× media rate, up to three. Give helpers adjacent missing ranges of at most 8 MiB. Reduce helper demand as the gap advances faster. Out-of-order traffic cannot inflate this measurement.
4. With no first payload after two seconds, allow one duplicate for the landing if capacity permits. Cancel the loser before publishing. Honor 429 and 503 cooldowns across seeks, including Retry-After seconds and HTTP dates.
5. Between ten and thirty seconds ready, target two to four workers. Above thirty seconds, step down after two growing samples and increase by one if the buffer stops growing. Scrubbing, throttling and resource limits can reduce the target. Measure contiguous cache from the reader for scheduling, and packet time from the player for staging and save decisions.

## 4. Direct file scheduling

[Range pool, sequential store and local server](../crates/valor-player/src/disk_cache.rs)

- A valid 206 response establishes ranged access. A usable 200 response with a positive known length can enter sequential mode. Reject unsuitable content types, nonidentity transformations and invalid size metadata. Unsupported disk sessions can fall back to the original player path.
- Respect cache identity, size and validators before reusing data. Preserve the initial header and protect the presentation position and reader cursor during trimming. A resume with existing blocks initially limits forward work to 8 MiB.
- Plan around the reader offset. Stop planning new work at EOF, the configured forward budget or a valid future outro boundary. An already started segment can extend past the soft time horizon up to the hard byte limits.

The following concurrency column applies to the conservative planner. Adaptive playback uses the worker rules above.

| Contiguous media ahead | Soft planning horizon | Requested concurrency before other caps |
|---|---|---|
| Under 5 s during warmup or with positive speed | 30 s | Up to 8 |
| Otherwise under 30 s | 30 s | 4 when warm and downloading below 1.5× media rate with positive speed, otherwise 2 |
| 30 to under 60 s | 60 s | 3 |
| 60 s or more | At least 90 s or current contiguous bytes plus 64 MiB, whichever is larger | Up to 8 |

- Warmup is 250 ms. Files under 64 MiB use at most 8 MiB per request and use 8 MiB before duration is known. Assign one owner per block. Resume interrupted blocks at the first unwritten byte.
- While actively scrubbing, allow one worker and suppress nonurgent new work. Prioritize a slow seek landing until about two seconds or 8 MiB, whichever is smaller, have arrived, bounded by EOF. Count bytes already delivered. This priority applies below 1.5× media rate.
- Protect the request covering the first gap. Reserve capacity for a missing urgent owner and preempt distant unprotected work when needed. Cancel a transfer immediately when a seek would require waiting through earlier blocks in that transfer.
- Cancel the first-gap request after four seconds without activity. A genuine stall reduces the parallel ceiling to two and delays probing for six seconds.
- Conservative mode samples aggregate transfer every two seconds. Step down if no data arrives, if speed falls below 70% with at least as many active requests, or if adding workers gains less than 10%. Delay probing for six seconds. Otherwise try one more worker within the current limits.
- Require partial responses to match the requested start and total size. Compare ETag if both a validator and a returned tag exist. Stop writing at the assigned end. Superseded workers cannot write over a new owner.
- HTTP 401 ends access. HTTP 404/410 marks the source unavailable. During ranged reads 403 can lower the session ceiling. Four distinct forbidden waves at one connection terminate with VAL-102 or VAL-115 depending on rate-limit evidence. Initial probe handling can reject a denial earlier.
- HTTP 429/503 lowers concurrency. Group throttle responses within 250 ms. Back off 0.5, 1, 2, 4 and up to 8 seconds. Retry-After on 429 or 503 can extend that time. After successful delivery and 30 seconds without another throttle, restore one slot at a time up to the session ceiling.
- Failed blocks can requeue immediately or use 200, 400, 800 and 1,600 ms delays. A cancelled block releases its ownership. The sequential path has a separate retry loop with delays capped at four seconds.
- A sequential stream cannot seek arbitrarily beyond the downloaded frontier. A cached span may still be readable. Missing data behind the frontier cannot be recreated by pretending the host supports ranges.

## 5. ZIP scheduling and retries

[Prefetch](../crates/valor-player/src/remote_zip/prefetch.rs) · [Request gate](../crates/valor-player/src/remote_zip/scheduler.rs) · [Origin](../crates/valor-player/src/remote_zip/origin.rs)

- Opening an archive preview does not authorize downloading the entire movie. On selection, read the 30-byte local header unless its position is cached. For method 8, check distinct first, middle and final blocks in parallel. These checks retry range errors after 250 and 600 ms.
- A long playback GET can establish the initial window before duration is known. A tiny footer or index probe must not replace the main reader. The newest long reader owns the cursor. Standby preparation uses its own generation.
- Ignore an absent window or one older than two seconds. During an origin cooldown, drop to one worker and hold further probing for ten seconds. A new streaming GET resets the adaptive window. A nonstreaming focus change over four pages also resets speculative state. Tag work with a generation so obsolete transfers cannot publish into a new window.
- Align focus to a page. Adaptive streaming follows the actual reader cursor. Skip cached RAM and disk pages, pending requests, running pages and retry boundaries. Fill the first gap. If the window is full, reset the sampling baseline and yield capacity.
- Limit forward prefetch to the least of remaining media, available forward cache and the larger of 32 MiB or 180 seconds of estimated media. Near a skip, subtract a safety margin of 10% of time to the marker, clamped to 3–20 seconds. Round the remaining reach down to full pages.
- Treat an unknown rate, buffering, seeking, player starvation or under ten contiguous seconds as urgent. A fresh healthy large-entry wave starts with at least two workers. An urgent adaptive wave uses the shared worker calculation unless cooling down.
- Under 64 MiB, ZIP entries use individual 512 KiB pages. In RAM-only mode, divide available forward pages across workers. With disk, combine adjacent gaps up to the target. Shorten a group at any cached, claimed or cooling page. Unrelated retries do not force every adaptive group down to one page.
- The shared ZIP gate permits 16 concurrent origin requests. Speculation can occupy at most 15 and yields when a demand reader is waiting. The background job pool has 16 threads and a 32-job queue. A demand reader can promote and join a pending request. Adaptive playback targets up to four workers. The fixed comparison can use eight. Demand, staging and duplicate requests can raise the socket count.
- For small entries, conservative mode and staging, sample aggregate bytes over two-second intervals. Establish a baseline first. A single worker can probe a second. Add one for at least 15% improvement. Reduce by one when current speed × 1.10 falls below baseline, after two flat samples or after a zero-byte interval. Respect a ten-second probe cooldown and then refresh the baseline.
- A failed background batch reduces the worker count by one, cools the failed offset for five seconds and pauses probing for ten seconds. Publish completed pages independently and wake waiting readers even on failure. Foreground range or cancellation recovery has up to five attempts with delays of 0, 250, 750, 1,500 and 2,500 ms. Stop on retirement, reader replacement or a terminal error.
- Probe response headers have a 15-second timeout and probe chunks a ten-second timeout. Landing ranges allow six seconds for headers and first payload, other ranges twenty seconds. Metered chunks have a four-second gap limit. These are separate limits.
- ZIP 401 means denied access. A 403 after successful data permits one exclusive retry before reporting denial. ZIP 404/410 means missing. ZIP 429/503 defers metered work for Retry-After with a one-second floor and default. Keep the later deadline if throttles overlap.

## 6. Cache ownership and retention

[Defaults](../crates/valor-core/src/settings.rs) · [Storage](../crates/valor-player/src/disk_cache.rs) · [ZIP RAM reservation](../crates/valor-player/src/remote_zip.rs)

| Setting | Default | Accepted range |
|---|---:|---:|
| Disk cache | Enabled | On or off |
| Disk size | 3,000 MB | 64–3,000 MB |
| Disk forward share | 50% | 10–90% |
| RAM | 256 MiB on eligible desktops, otherwise 40 MiB | 16–1,024 MiB |
| RAM forward share | 80% | 10–90% |
| Retention | 5 minutes | 0–60 minutes |
| Separate torrent cache | 10 GB | 0–100 GB |

- Disk MB are decimal. Reserve 1% for metadata, round down to whole 512 KiB slots and preserve at least one slot on each side. At defaults this is 5,664 slots, with 2,832 ahead and 2,832 behind.
- Existing budgets are preserved. New budgets use 256 MiB on macOS with at least 8 GiB installed or Linux with at least 4 GiB available. At 40 MiB, direct RAM splits into 32 MiB forward and 8 MiB backward. ZIP reserves 2 MiB per whole 8 MiB of configured RAM, with at least two such reservations. Respect the forward split and leave room for the player. At 40 MiB, ZIP holds 20 raw pages totaling 10 MiB and leaves 24 MiB forward and 6 MiB backward for libmpv.
- Keep direct blocks in order within each block. A write must begin at the already stored length. Reject gaps, stale owners and overflow. Trim distant unprotected data first. Preserve the header when possible, the decoder cursor, the presentation block and in-flight ownership.
- For ZIP, reuse an available RAM page or pending read, then staged data or disk before a new origin fetch. Keep near-reader pages hot. Far-ahead disk writes must not evict the current RAM window. Reserve space for a staged next episode from the existing budget.
- Changing cache settings can resize and trim live stores. Zero retention disables retained-cache reuse after the session. Retention governs temporary storage, independently of playback history, remembered URLs and explicit offline copies.

## 7. Deliver bytes to libmpv

[Direct server](../crates/valor-player/src/disk_cache.rs) · [ZIP server](../crates/valor-player/src/remote_zip.rs)

1. Bind the playback proxy to loopback. The direct listener uses an ephemeral port and random route. The ZIP listener resolves a route to one selected entry. Keep the original source distinct from this local address.
2. Serve GET and HEAD. Bound request headers to 16 KiB. Direct sockets use three-second read and 15-second write timeouts. ZIP sockets use four-second read and 300-second write timeouts, with a requested 128 KiB send buffer to limit extra queued data.
3. Send 200 for full reads, 206 with byte bounds for ranges and 416 for unsatisfiable requests. Advertise byte ranges, content length and binary data. HEAD returns no body. ZIP accepts a single bounded, open-ended or suffix range.
4. A failed direct session without cached bytes can return 422 for a known issue or redirect with 307 to its selected source when ordinary fallback is possible. Do not pass a provider error page into the decoder as a video file.
5. Direct reads use a 128 KiB copy buffer. ZIP reads slice the requested bytes from each verified page, including partial first and last pages. Serve in increasing byte order even when requests complete out of order. Do not expose ZIP headers, substitute zeroes for gaps or declare EOF just because a worker is late.
6. A new playback reader supersedes the old one. Closing an old socket can produce a broken-pipe log on a successful seek. Confirm success using the new reader, decoded video and advancing media timestamps.
7. libmpv demultiplexes the byte stream into timestamped packets, then decodes and presents audio/video. File-size arithmetic is useful for planning. Packet timestamps and the player clock determine actual playback and seek completion.

## 8. Buffering, playback and seek recovery

[Player service](../crates/valor-player/src/service.rs) · [Remote pressure logic](../crates/valor-player/src/remote.rs)

| Player setting | With active disk buffering | Without disk buffering |
|---|---:|---:|
| Normal remote cache target | 30 s | 180 s |
| Normal direct demuxer read-ahead | 20 s | 60 s |
| ZIP demuxer read-ahead | Up to 20 s | Up to 20 s |
| Remote network timeout | 90 s | 90 s |

- Byte budgets still apply. Disable donating unused forward capacity to history. The remote profile sets high-resolution seek off. Individual seek commands can request specific behavior.
- Both schedulers use the same initial cache pause and playback rules. ZIP opens with a six-second window. Queued ZIP playback with disk can grow to 40 seconds so the 30-second staging threshold is reachable. The window follows the next marker when it is closer.
- Sample remote packet-buffer health at most once every 500 ms. Divide available time and remaining time by playback speed clamped to 0.1–4×. Enter pressure below three seconds and stay under pressure until seven seconds. A cache pause also signals pressure. Avoid triggering low-buffer pressure if the remaining media is covered within 0.25 seconds. Missing duration telemetry alone does not stop background saving.
- With at least one second of packet buffer, at least five seconds of estimated disk coverage and no active stall, clear playback pressure.
- Recovery targets are 5, 10 and 15 seconds, subject to available capacity, remaining time and the ZIP read window.

- A completed stall advances the profile up to the third level. An unstalled sample with more than 15 seconds buffered can lower it by one level. Seeking resets the stall count, previous samples, switching state and ZIP disk estimate. Invalidate old ZIP work once on entering seek. While seeking, refill from active decoder reads instead of the prior playback clock. Keep packet-cache timestamps distinct from estimated disk spans.
- A load that has never become ready reaches its watchdog after 70 seconds. Without a known terminal issue, libmpv codes −13, −20, −1 and −16 are retryable. Allow three retries per remote path, after 800, 2,000 and 4,000 ms. Local files get one retry. Do not stack duplicate pending retries. Manual retry resets the budget. This is separate from individual HTTP retries and the CLI test timeout.

## 9. Skip markers and next episodes

[Opening planner](../crates/valor-player/src/remote_zip/opening.rs) · [Playlist and handoff](../crates/valor-player/src/remote_zip.rs)

- Prepare skip landings only inside the current media. Estimate the landing page and avoid scheduling the same landing twice. Warm up to six pages with at most two lanes, visiting offsets 0, −1, +1, −2, +2 and +3 when valid and missing.
- An opening skip may advance only through a contiguous prefix. Preserve a cold open before an intro. Always include the container header. Pending metadata or missing usable duration limits the opening plan to the header.
- Plan at most the first 60 playable seconds past valid skips, capped at 2,048 pages. Prefer a parsed header duration when available. The estimated plan does not seek the decoder.
- Consider the next distinct valid ZIP route within the last 120 seconds with auto-next enabled, playback started, shuffle off and repeat-one off. Only terminal skips shorten the effective episode end.
- Both schedulers require at least 30 seconds of packet coverage and no starvation before staging the next episode.
- Use spare forward disk or RAM capacity. Next-entry capacity is limited by three minus current active transfers, plus its own worker and space limits. Allow decoder preparation within 35 seconds when at least 30 seconds are buffered. Preserve a qualifying handoff for up to three seconds while the new route opens. Cancel obsolete staging and keep validated pages on promotion.

## 10. Save a file while watching

[Download engine](../crates/valor-player/src/download.rs) · [Offline jobs](../crates/valor-app/src/shell_app/offline.rs)

The Save action uses its own transfer engine. Changing the five-second playback algorithm does not change the save engine's range sizes.

| Current playback | Shared save-worker budget |
|---|---:|
| Remote loading, seeking or buffering | 0 |
| Remote playing with a pending seek, starvation or under ten seconds buffered for known-duration adaptive media | 0 |
| Remote playing normally | 1 |
| Other states or non-network playback | 4 |

- A new save acquires a shared permit. Wait 100 ms between zero-budget checks and 25 ms between busy-permit checks. Recheck before reading chunks. A positive budget reduction limits new work but need not cancel already admitted transfers immediately.
- Request identity encoding and probe byte 0. Try a recognized direct alternative when a provider page is returned. Reject text, HTML, JSON, XML, playlists, DASH manifests and transformed response bodies.
- A normal 200 response can be copied sequentially. Parallel saving needs a valid 206 response for byte 0 with a positive total. On missing range support, use a whole-file GET. Prefer a strong ETag, otherwise Last-Modified. With playback-aware saving and no usable validator, use a single transfer for a multi-byte file.
- Choose the smaller of the budget and the remaining MiB rounded up. With playback awareness and a validator, schedule up to 2 MiB per worker per wave. Divide that wave into contiguous ranges. Without playback-aware waves, split the remaining file among the workers.
- Require exact 206 ranges, ETag and Last-Modified consistency on parallel parts. Use a 256 KiB copy buffer. Seek to each part's file offset under a shared write lock. Reject short, empty and oversized bodies.
- Range failures, incomplete parts or connection failures can abort the wave, truncate the partial output and restart sequentially. Distinguish permission, rate limit, write and cancellation errors. A sequential save requires 200 without Content-Range.
- Standard saves write a temporary .part in the destination directory, sync it and finalize without overwriting an existing file. The ordinary UI job is nonresumable.
- A Valor Share original uses a separate resumable job keyed to the connected server and item. Validate the original route, saved offset, total and 64-character hexadecimal content tag. Check 200, resumed 206 and already-complete 416 cases separately. Release the connection under playback pressure, recheck at 400 ms intervals and revalidate before continuing.
- Read the shared original in 128 KiB chunks. Verify final length and SHA-256 before publishing without overwrite. A mismatched saved transfer loses its resume metadata. Reconnect if the original cannot be associated with a connected Valor server.

## 11. Server quality and source boundaries

[Auto quality](../crates/valor-player/src/auto_quality.rs) · [Player selection](../crates/valor-player/src/service.rs) · [LAN file link](../crates/valor-player/src/download/lan_link.rs)

- A fixed direct file or ZIP video keeps its original encoded quality. Byte-range adaptation changes how data arrives. It cannot turn a 4K file into a lower-bitrate rendition.
- For eligible Valor Share Auto streams, evaluate roughly once per second. Smooth positive bandwidth samples with 65% previous and 35% new weight. The target uses the lower of smoothed and current rate. Keep a separate recent origin-specific bandwidth seed for under five minutes.
- Nominal targets in kbps are 360p through 1,400, 480p through 3,000, 720p through 8,000 and 1080p above that, subject to the source and configured ceiling.
- Treat a stall or under one second with zero throughput as starvation. Treat missing or under five seconds as low. A drop over 0.35 seconds counts as falling. Under seven seconds is at risk after three falling samples or when a slow encoder coincides with falling or low buffer. An encoder warning lasts five seconds.
- Require two weak samples and at least two seconds since the last switch to downgrade. A risk-driven step can choose the next lower level. A bandwidth-driven downgrade can skip levels. Require six strong samples and at least eight seconds before a one-level upgrade.
- Stable upgrades require no encoder warning, stall or falling buffer, at least five seconds when known, and both bandwidth readings at or above 2,000 kbps for current height through 360, 5,000 through 480 or 10,000 above 480.
- A server-started quality change can reopen at a media-time offset. Retain the movie's timeline across retries. HLS, DASH, torrents and server transcodes have distinct upstream protocols outside the direct-file range pool.
- The separate LAN download-link helper accepts HTTP(S) without embedded credentials, excludes Valor API and playlist paths, and serves authorized GET/HEAD routes. Its socket timeouts are five seconds each. It is separate from the private playback loopback server.

## 12. Interpret the stats and test results

[Meter](../crates/valor-player/src/transfer.rs) · [Shell reporting](../crates/valor-app/src/shell_app.rs) · [Stats panel](../crates/valor-ui/src/skins/cinema/panels.rs)

- Metered speed is the sum of bytes received in a rolling one-second window. Samples within 50 ms can be grouped. Idle speed can reach zero while buffered video keeps playing. Total transferred bytes persist as the speed decays.
- Current ZIP speed can include next-episode traffic. The cumulative byte count stays attributed to the current episode. Active ZIP connections can include demand reads and staging beyond the current prefetch worker count. The direct display can show the configured ceiling even when throttling imposes a lower live cap.
- A cache hit or retry is an event count. Transferred bytes can include retries, ZIP overhead and material skipped later. They do not measure unique playable media.
- Direct contiguous bytes run from the reader cursor to its next gap. ZIP combines cached RAM and published disk page offsets around the active reader. Disk offsets are refreshed periodically, generally every 250 ms. Late pages beyond a gap cannot extend this prefix.
- The ZIP timeline converts merged byte spans into estimated time. The shell allows up to one second of start tolerance when estimating disk coverage for recovery. The stats panel uses a tighter 0.01-second tolerance and uses packet ranges alone when separate range stats are present. Disk coverage and packet buffer can therefore disagree.
- Verify a seek with new decoded video, the seek flag cleared, no cache pause and an advancing player timestamp. A requested position or a Playing label alone is insufficient. The headless CLI test checks startup, then 73, 8 and 58 seconds. Its per-step deadline is requested advancement plus 45 seconds. It counts observed cache-pause transitions after landing separately from waiting for the first frame.
- Compare identical payload regions and elapsed wall time when benchmarking. A parallel transfer can show high aggregate speed while an earlier hole delays playback. The prior 1 MiB experiment is historical evidence, not the current adaptive recovery rule.
