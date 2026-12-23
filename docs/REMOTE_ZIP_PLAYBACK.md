# Play one video from a remote ZIP

See [ZIP, torrent and magnet playback](ZIP_AND_TORRENT_PLAYBACK.md) for the current architecture and nested ZIP flow. The feasibility notes below describe earlier experiments.

## Network series

Use Add part or paste up to 16 HTTP(S) ZIP links on separate lines in Network Stream and click Play. Choose a starting episode. Valor sorts SxxExx names across the archives and queues supported videos in the player. Each route resolves to its own archive and entry. With Auto Next enabled, the idle downloader can cache up to one playable minute of the next episode using the shared ZIP cache budget. The Library saves episode identities using archive entry names and sizes. Continue Watching uses these identities to find progress after a URL changes. Choose Remember links on this device to keep the original links in the local database, including any access tokens. Otherwise re-enter the links after restarting. Expired links need replacement.

### Episode handoff

When Auto Next is on, the last two minutes before EOF or a terminal credits skip trigger read-ahead for the next queue item. The opening plan excludes enabled intro and recap ranges from the first 60 playable seconds. Estimated byte ranges guide downloads only. A shared worker pool handles speculative page reads. All ZIP downloads share 16 origin permits. At most 15 can be speculative, and waiting playback reads get priority. When a decoder needs a queued page, it upgrades the existing request. Concurrency ramps while work remains, independent of measured throughput. A failed page waits five seconds before speculative retry while other pages continue.

Seeking invalidates queued work and releases its scheduling slots immediately. Active HTTP reads check for cancellation between blocking reads and before writing to disk. A blocked socket can hold its permit until the read returns or times out.

In the last 30 seconds, Valor reads staged pages into the shared RAM budget and starts a paused libmpv decoder. Its requests use a generation ID so probing and seeking leave the playing episode active. A leading skip sets an exact media timestamp. The demuxer selects the keyframe and decodes forward. A scene before an intro still plays.

EOF and the automatic credits action use the same queue transition. Valor checks the destination and decoder readiness before transferring the disk lease and swapping render contexts. If preparation was cancelled or is still incomplete, the ordinary open path reuses available pages.

The two supplied ZIPs have separate central directories and six episodes each. The live pair test checked episodes 1 through 12 in order and decoded frames from 5, 6 and 11 across both origins. Run `cargo test -p valor-player live_pair -- --ignored --nocapture` with ZIP_TEST and SECOND set to the direct URLs. True split volumes that share a central directory are unsupported.

## Implementation status

Network Stream accepts direct ZIP links and Online ZIP Viewer links. The picker opens one selected video through a private loopback HTTP server. Supported layouts include stored entries and the regular 32 KiB uncompressed DEFLATE blocks described below. Valor checks each fetched block, uses about a quarter of the configured RAM buffer for two-MiB pages of the active entry plus in-flight reads, and optionally reuses pages from disk. Variable compression, encryption, and multi-disk archives remain unsupported.

The live test selected episode 9 and decoded frames at 0, 1200 and 120 seconds. A separate headless mpv session played through both seeks. To rerun the ignored FFmpeg test, supply the original direct archive URL as ZIP_TEST in the environment and run `cargo test -p valor-player live_seek -- --ignored --nocapture`. Treat the URL as sensitive.

## Original feasibility investigation

The supplied link worked for partial reads. The origin returned HTTP 206 and a strong ETag. A 65,557-byte suffix included the ZIP64 end records and all 2,638 bytes of the central directory. The 52,978,660,179-byte archive reports one disk despite its part1 filename. It contains six unencrypted MKVs (episodes 6, 7, 8, 9, 10 and 12). The signed URL is intentionally omitted.

[Online ZIP Viewer’s worker](https://onlinezipviewer.com/_astro/zip.worker-BaB7JYEI.js) reads the tail, fetches any missing directory bytes, and uses the local file header to locate an entry. For unencrypted stored files (method 0) without an auth token, its [service worker](https://onlinezipviewer.com/sw.js) translates video requests into archive ranges under a virtual /__zipmedia path. For remote DEFLATE (method 8) its extraction path fetches the whole selected compressed entry and inflates it into an array buffer. That could exhaust memory for these episodes.

All six entries use method 8. In each, the first, middle and final sampled blocks were [uncompressed DEFLATE blocks](https://www.rfc-editor.org/rfc/rfc1951.html#section-3.2.4). Each entry's compressed size matches five overhead bytes per 32 KiB of payload, including a short final block. This is a promising optimization specific to this layout. DEFLATE does not guarantee that pattern.

### Episode 9 seek experiment

- Read the local header at archive byte 7,648,870,783. The DEFLATE stream starts 411 bytes later. Confirmed the Matroska signature after raw inflation.
- Followed the MKV SeekHead to virtual byte 10,250,077,951 in a 10,250,223,195-byte video. A single 32,773-byte range contained the expected Cues ID (1C53BB6B).
- Followed one cue back to virtual byte 1,192,870,411. A second range contained the Cluster ID (1F43B675) and the matching timestamp 393268. No intervening video bytes were required. This validates sampled addressing only. Frame decoding and sustained playback remain to be tested.

## Implementation order

1. **Open and list.** In valor-app's clipboard and play_any_source routing, accept a direct HTTP(S) ZIP or parse the url query parameter once on the exact Online ZIP Viewer host. Preserve signed parameters. Fetch directly from the origin without a third-party relay. Redact secrets in logs, cache manifests and history. Probe asynchronously with identity encoding and a suffix range. Require [206 and a consistent Content-Range](https://www.rfc-editor.org/rfc/rfc9110.html#section-14), byte counts, total size and stable validators. Cancel a 200 before buffering its body. On 401/403 offer Open in browser or a fresh link. Revalidate redirects and discard cross-origin credentials.
2. **Build the picker.** Parse [ZIP and ZIP64](https://pkware.cachefly.net/webdocs/casestudies/APPNOTE.TXT) using checked 64-bit offsets. Bound directory bytes, entry counts and name lengths. Reject multi-disk archives and encrypted directories. Show playable entries sorted naturally with folder, size and seek support. Disable unsupported entries with a reason. Identify duplicates by directory index. Never use an archive path as a local path. Only fetch selected payload bytes after selection. Use the entry title for metadata, subtitles, resume and Trakt.
3. **Serve stored media first.** Extend valor-player/src/disk_cache.rs with an entry source behind Session::start_with_resume. Reuse its private loopback route and bounded cache. Validate local signature, flags and method. Compute data start from local offset + 30 + local name and extra lengths. Use directory sizes for data descriptors. Reject overlaps and out-of-bounds spans. Translate method 0 offsets by adding data start. Answer HEAD, GET, suffix ranges and 416 in entry coordinates. Keep all retries inside the selected span. Disable raw URL fallback and eager full downloads. Key cached chunks by hashed archive identity, validator and entry index. Cancel outstanding reads on seek or close.
4. **Prototype the sample's block layout.** For virtual byte x, request from data start + floor(x / 32768) × 32773, then skip the five-byte header and x modulo 32768 payload bytes. Batch consecutive blocks in bounded reads. Require compatible total lengths and verify every fetched block's type, final bit, LEN and NLEN before stripping headers. Test beginning, middle, end and actual MKV cue destinations. A guessed header inside arbitrary compressed data can look valid. Treat this as experimental until boundaries are independently established by a trusted index or a sequential scan. On mismatch invalidate speculative data and switch to sequential mode or stop with an explanation.
5. **Handle general DEFLATE.** Stream only the selected entry through a bounded raw inflater. Offer progressive playback with seeks limited to buffered data when the demuxer allows it. Prevent end probes from forcing complete inflation. For arbitrary seeks build checkpoints with bit position and dictionary while reading, or use a trusted external index. If playback needs unavailable end metadata, offer explicit extraction of just that file with a size estimate. Enforce output and resource limits. Check CRC on complete reads only.
6. **Verify before shipping.** Generate local fixtures for stored, fixed-block and ordinary DEFLATE, including ZIP64 offsets above 4 GiB, corrupted blocks, mixed sizes and duplicate names. Compare random ranges to reference extraction. Test ignored ranges, malformed headers, changed ETags, expired links, cancellation and cache isolation. Log byte counts on a test server. Require first frame before the selected file finishes, successful forward and backward seeks on supported layouts, bounded memory and no neighboring payload requests beyond archive discovery. Test on macOS and Windows.
