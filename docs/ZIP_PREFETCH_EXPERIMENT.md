# ZIP streaming under buffer pressure

## Release comparison on 28 December 2026

Keep adaptive scheduling opt-in for release. The live median must be below 3 seconds and every seek must finish within 8 seconds. Eight of the 45 fixed-policy seeks exceeded 8 seconds.

Five mixed-order runs per policy, with VALOR_ADAPTIVE_RANGES=1, used a fresh headless release player for each run. Each player opened the same 4K ZIP and sought to 73, 8 and 58 seconds. The [recorded timings and hashes](landing-trials.csv) include startup separately. The table excludes startup. Worker counts are scheduler targets. Demand reads and a delayed duplicate can increase the socket count.

| Requested ranges | Ordered 8 MiB median | Moving video median | Slowest seek |
|---|---:|---:|---:|
| One up to 32 MiB | 3.126 s | 5.58 s | 11.25 s |
| Four × 4 MiB | 2.426 s | 4.89 s | 13.52 s |
| Eight × 4 MiB | 2.737 s | 3.93 s | 8.08 s |

Ordered time ends when the proxy has written a continuous 8 MiB to the playback socket. Moving time requires advancing libmpv timestamps with a video track and no cache pause. The 8-second seek read from the same offset as startup. Each of the three distinct BLAKE3 hashes matched separately fetched and unpacked origin bytes. No 403 or 429 was observed.

One adaptive run reached moving video in 11.88, 2.14 and 8.76 seconds respectively, with zero cache pauses over ten minutes after the last seek. At 73 seconds, ordered delivery took 5.492 seconds. The additional 6.39 seconds before moving video warrants tracing the next read, keyframe decoding and player cache wait separately. This run preceded the final cap on how far helpers could refill beyond a blocked gap. A short adaptive retest after that cap measured 12.55, 5.01 and 11.35 seconds to moving video with a median of 5.981 seconds for ordered delivery. Both runs matched the independent checksums.

A separate synthetic 32 Mbps ZIP over a shared 7 MB/s connection gave median moving times of 1.75, 3.01 and 4.25 seconds in the same table order. All sampled byte ranges matched the original local media. A separate ten-minute 12 Mbps local run had no cache pauses. The controlled comparisons demonstrate why a single concurrency setting is insufficient.

To repeat the live comparison, build the release test executable with `cargo test --release --locked -p valor-player --lib --no-run`. Run `python3 scripts/landing-trials.py PLAYER_TEST_BINARY PRIVATE_URL_FILE OUTPUT.jsonl` with a new output path. Add `--soak` for the ten-minute adaptive run. The harness returns failure when the acceptance checks fail, even if libmpv completes playback.

## Adaptive streaming implementation

Both direct HTTP and ZIP playback use [the same range planner](../crates/valor-player/src/range_plan.rs). Divide the selected media bytes by duration in seconds, multiply by five and round up to 4, 8, 16 or 32 MiB. For example, 3.8 MiB/s needs about 19 MiB for five seconds, so the target is 32 MiB. This is an average for variable bitrate media. ZIP headers and other entries are excluded. Cache blocks remain 512 KiB and are released to playback as they arrive.

### Recovery rules

1. For files of at least 64 MiB, estimate media bytes per second from the selected file size and duration. ZIP uses unpacked video bytes. Assume 2 MiB/s until duration arrives. Round the normal five-second request up to 4, 8, 16 or 32 MiB.
2. At startup or after a seek, discard old speed samples, cancel obsolete transfers and keep completed cache pages. Start one request of up to 32 MiB at the first missing block. Cache boundaries, EOF, ownership, memory and skip limits can shorten it.
3. Sample how far the first gap advances each second. Under ten seconds ready, add one helper per positive sample below 1.5× media rate, up to three. Give helpers adjacent missing ranges of at most 8 MiB. Reduce helper demand as the gap advances faster. Out-of-order traffic cannot inflate this measurement.
4. With no first payload after two seconds, allow one duplicate for the landing if capacity permits. Cancel the loser before publishing. Honor 429 and 503 cooldowns across seeks, including Retry-After seconds and HTTP dates.
5. Between ten and thirty seconds ready, target two to four workers. Above thirty seconds, step down after two growing samples and increase by one if the buffer stops growing. Scrubbing, throttling and resource limits can reduce the target. Measure contiguous cache from the reader for scheduling, and packet time from the player for staging and save decisions.

Debug builds enable this trial. Set `VALOR_ADAPTIVE_RANGES=0` before launch to use conservative scheduling, or `VALOR_ADAPTIVE_RANGES=1` to opt in on release builds.

Use the current mode for the workspace source. The fixed modes reproduce historical worker and batch settings on today's code, so timings can differ from the original experiment.

## Decoder validation

For a private file containing one direct or ZIP URL, use a seekable video longer than 90 seconds. The test opens it through PlayerService and libmpv with headless output. It checks video width, seeking, buffering and advancing timestamps at startup, then at 73, 8 and 58 seconds. The last interval defaults to five seconds.

```sh
VALOR_PLAYBACK_SOURCE=/path/to/private-url-file VALOR_PLAYBACK_SECONDS=14 \
  cargo test --locked -p valor-player --lib live_remote_playback_and_seeks -- --ignored --nocapture
```

The first live 3840-wide ZIP trial reached all three targets with two startup stalls. The provider returned HTTP 403 during a later trial. That test predates the final range sizing. Local tests used a 96-second, 32 Mbit/s synthetic video, both directly and wrapped in a ZIP with stored DEFLATE blocks. A throttled run reached all targets with zero direct rebuffer events and three ZIP rebuffer events. A faster run advanced 14 seconds after the final seek with no rebuffer events across either path. Server response delays and payload limits differ from a public origin.

## Initial experiment

Trial larger contiguous requests and adaptive concurrency in the current ZIP scheduler. Keep the player, saved positions, entry mapping and localhost playback interface intact. The experiment changes only temporary copies. No shipping settings were changed.

[Free Download Manager lists parallel connections, resume and traffic control](https://www.freedownloadmanager.org/features.htm). The exact FDM scheduler and the browser extension's connection count are unknown. This test uses standard HTTP byte ranges and measures ordered media delivery through Valor.

## Results on one 25,990,764,883-byte ZIP

[Sanitized CLI output](ZIP_PREFETCH_RESULTS.txt) includes all six proxy trials and the independent range tests. The decoded 32 MiB matched across runs.

| Forced buffering policy | First 4 MiB | 32 MiB elapsed | Delivered MB/s |
|---|---:|---:|---:|
| Stock, one background worker, 512 KiB | 5.20–13.09 s | 63.99–66.96 s | 0.50–0.52 |
| One worker, 4 MiB | 1.81 s | 14.66 s | 2.29 |
| Eight workers, 4 MiB | 1.81–1.90 s | 1.97–2.72 s | 12.36–17.03 |

Inspection added 1.49–3.20 seconds. One uninterrupted curl range delivered 9.69 MB/s. Repeated reads can benefit from upstream caches and changing network conditions. The fixed eight-worker setting isolates a mechanism and needs adaptive limits before release. This sample does not measure full-film throughput, FDM itself or actual decoder stalls.

## Reproduce on macOS

Use an authorized HTTPS ZIP whose first video is a supported stored-block DEFLATE MKV larger than 32 MiB. Install the existing Valor build dependencies including libmpv. Copy the link to the clipboard before running the commands. The benchmark reads it from standard input. Avoid putting signed links in command history or reports.

```sh
export LIBRARY_PATH="$(brew --prefix)/lib:$(brew --prefix mpv)/lib"
cargo build --locked -p valor-player --example zip_proxy_bench
pbpaste | python3 scripts/zip-proxy-ab.py current stock batch parallel
pbpaste | python3 scripts/zip-range-bench.py single 1 2 4 8 priority
```

The first script builds disposable copies offline from the local Cargo cache. Each run supplies a fixed Buffering snapshot with a synthetic 6,200-second duration, samples active requests every 50 ms and consumes the first 32 MiB from the real loopback server. The disk cache is isolated and limited to 128 MB. Background read-ahead, retries and inspection can transfer additional bytes. Reported speeds count only the ordered payload delivered to the client, in decimal MB/s. Timing starts after inspection and selection. The 4 MiB time measures available bytes, not decoded frames.

The second script tests the origin independently. It checks HTTP 206, exact Content-Range, length and stable ETag, validates 32 KiB stored blocks, removes their five-byte headers, and hashes the MKV in order. Each range uses a fresh curl process. Single uses one large transfer. Numbered modes use eight 4 MiB ranges. Priority splits the opening 4 MiB into four smaller jobs, then fetches the remaining seven 4 MiB ranges. A completed later range never advances the ready prefix across a gap.

## Original bottlenecks

- [Playback update](../crates/valor-player/src/remote_zip.rs#L1599) groups buffering, starvation and seeking together. The disk window also depends on playback state and known duration.
- [Disk read-ahead](../crates/valor-player/src/remote_zip/prefetch.rs#L441) forces one background worker under pressure and bypasses batching. Each 512 KiB page then pays request latency. Healthy playback can already combine pages and ramp up to six workers.
- [Admission control](../crates/valor-player/src/remote_zip/scheduler.rs) caps requests globally at 16. Demand reads and other activity also count, so the displayed number is not the background worker target.
- [The transfer meter](../crates/valor-player/src/transfer.rs#L62) sums a rolling second. A brief gap can show a much lower rate than a whole download average.

## Original proposal

1. **Separate startup, rebuffering and seeking.** Once the ZIP layout and selected entry are verified, allow bounded sequential reads before duration is known. Serve the first missing decoder page immediately. On seek, cancel obsolete work using the existing epoch and prioritize the new offset. Suppress distant speculation and next-episode work during starvation.
2. **Fill the earliest gap first.** Keep 512 KiB cache pages. Combine adjacent misses into 4 MiB requests, publish each verified page as it arrives and let decoder requests join pending work. Never wait for a whole batch before publishing the first page. For high latency, test smaller first ranges. Preserve multipart boundaries, skip markers and entry limits.
3. **Adapt per origin.** Start with two to four workers. Probe up to eight while contiguous bytes ahead grow faster and first-page latency stays low. Keep the existing global limit and reserved demand capacity. Reduce concurrency on stalls, repeated retries, flat delivery or rate limiting. Honor Retry-After. Prefer a long sequential read when it performs as well.
4. **Bound storage and traffic.** Count pending batches against the memory and disk budgets. Stop at the configured forward limit, on cancellation or when a paused player has sufficient buffer. With disk disabled use a smaller RAM window. Keep the existing source validators, range checks and block parsing. Never mix changed versions or download a full archive when the host ignores Range.
5. **Measure what the viewer gets.** Show origin traffic separately from contiguous playable bytes, buffered seconds, active requests, retries and cache hits. Avoid treating out-of-order downloads as playable time. Keep actual decoder timestamps authoritative.
6. **Roll out behind a switch.** Compare against stock on a local throttled server, then multiple real origins. Test delayed first ranges, out-of-order completion, expired URLs, 429/503, missing ranges, changed validators, low disk, cancellation, rapid seeking and next-episode handoff. Require identical checksums, no stale frames, bounded cache use, fewer stalls and no regression in time to first frame or seek recovery. Verify sustained 4K playback for at least ten minutes before enabling by default. Evaluate direct media separately.
