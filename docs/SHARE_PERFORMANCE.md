# Valor Share performance checks

Run the checks from the repository root. The HTTP tests use a temporary media folder and loopback connections. The benchmark starts a local server and creates a synthetic five-second clip with audio.

## Windows setup

Install libmpv and the FFmpeg tools as described in the [README](../README.md). The local tools folders are relative to the Valor executable. Cargo places test executables in a separate directory, so add the tools to the test shell's PATH.

```powershell
$env:PATH = (Resolve-Path target/debug/tools).Path + ";" + (Resolve-Path libmpv).Path + ";" + $env:PATH
ffmpeg -version
ffprobe -version
```

If the FFmpeg log reports that NVENC requires API 13.1 and found 13.0, the optional compatibility build is available via `.\download-ffmpeg.ps1 -Nvenc13`. Adding `-Force` replaces existing local tools. Restart Valor to refresh hardware detection.

## CPU-only hosts

Choose **CPU (x264)** under the Share or cast encoder settings to force software encoding. Auto also selects x264 when dedicated encoders are unavailable. Install FFmpeg with libx264 and ffprobe. Compatible direct play still bypasses encoding.

Valor sizes FFmpeg decoder, filter and encoder pools from the logical processors available to the process. Set `VALOR_TRANSCODE_THREADS` to a positive integer before starting Valor to lower the sizing input. This is a planning budget, not an OS limit on the number of threads. Share admits one active CPU job for 1–5 processors, two for 6–11, three for 12–19 and four above that. A cached seek or shared rendition can reuse an existing job.

Desktop Auto changes one rendition at a time. Browser Auto can encode the top and 360p variants together with at least 6 processors for 480p, 8 for 720p or 12 for 1080p. Above 30 fps the thresholds double. Burned subtitles, embedded subtitle outputs and HDR tone mapping use a single CPU rendition.

The following test uses a three-minute generated source and exercises encoder backpressure, a quality switch, browser Auto and pipe decoding. Run it in a fresh PowerShell window with the tools on PATH.

```powershell
$env:VALOR_TRANSCODE_THREADS = "2"
cargo test --locked -p valor-app --lib cpu_stream_throttles_resumes_and_switches -- --ignored --nocapture
Remove-Item Env:VALOR_TRANSCODE_THREADS
```

## Checks

```powershell
cargo test --locked -p valor-app --lib shell_app::lan::tests
cargo test --locked -p valor-player --lib
cargo test --locked -p valor-app --test share_transcode -- --include-ignored --nocapture --test-threads=1
cargo test --locked -p valor-app --lib benchmark_concurrent_share -- --ignored --nocapture --test-threads=1
```

The media tests skip unavailable tools or adapters. Check the output for the actual encoder used. The optional hardware test needs enough encoder sessions to create the full adaptive ladder at once.

The eight-client benchmark opens the same file simultaneously, checks that the viewers share an encoder, seeks within completed output, then switches one viewer to another quality. The other viewers read the original segments while the server answers a control request.

| Measurement | What it covers |
| --- | --- |
| Hardware probe | One-time availability checks. CUDA scaling can finish warming up later. |
| Cold | Time until all clients receive the initial playlist redirect for uncached media. |
| Cached seek | Time to redirect a seek into already encoded output. |
| p95 | The 95th percentile of 64 completed segment downloads on loopback. |
| Bytes | Media payload sent during the segment download phase. |

These measurements exclude time to first displayed frame and physical network latency. Compare runs on the same machine, with the same FFmpeg build, after compiling the app.

## Transcoding and playback

Auto assigns independent jobs using active encoder counts and measured encoding speed. A multivariant job counts once per output. A healthy, less busy adapter takes priority. A slow adapter or one already running six contexts can give way to x264 if a CPU slot is available. These signals describe Valor workloads, so GPU load from other applications may only show up as slower progress. An explicit encoder preference takes priority. A failed hardware start can fall back to x264.

Share writes two-second HLS segments. The normal encoding lead is 60 seconds. New jobs starting with two or more busy sessions use a 36-second window. The encoder can pause above the window and resume below half of it on hosts that support process suspension. This limits speculative work while retaining enough data for forward playback. Completed, single-rendition TS streams starting at zero can be reused across server restarts. Reuse checks the source path, size, modification time, stream policy, playlist duration and segment sizes. Partial output, subtitle jobs and adaptive playlists are excluded. The 4 GiB cleanup target excludes active sessions.

Desktop Auto watches throughput, the buffer trend, stalls and recent encoder slowdowns. It requires sustained headroom to upgrade and leaves fully buffered endings alone. Another item on the same server can start with 80% of a recent healthy throughput estimate. Estimates expire after five minutes and reset on network changes. Fixed quality bypasses this logic.

## Discovery and polling

| Situation | Behavior |
| --- | --- |
| Server appears or stops | Public servers send a rescan hint on UDP 9474. Discovery verifies the source separately. Private sharing suppresses announcements. |
| Idle discovery | A safety scan runs every five minutes with a notification listener or every two minutes without one. A ten-second minimum separates hint-triggered scans. |
| Network changes | Windows address notifications and a local outbound route check trigger rediscovery. A remembered device must match the server identity before URLs are updated. |
| Subscribed Valor peer | One persistent notification stream signals changes. Catalog refreshes stay separate and encrypted. The client checks every four minutes even with a working subscription. |
| No notification stream | Catalog checks back off through 15, 30, 60 and 90 seconds when nothing changes. Failures retry after 2, 5, 10, 30 and then 60 seconds per peer. |
| Slow or offline peer | At most three peer syncs run concurrently. A missing heartbeat expires a subscription after 30 seconds. Manual refresh can request a full sync. |
| Active cast | Receiver status checks run every second while buffering, every two seconds during playback and every six seconds while paused. A disconnected worker waits for commands. |

Large catalog replies negotiate gzip before encryption. An unchanged revision skips title enumeration. Changed rows update in place and removed fingerprints are scoped to the server. Pending writes to the local remote-media cache coalesce into a single waiting snapshot. Up to three thumbnail downloads run concurrently.

## Additional benchmarks

```powershell
cargo test --locked -p valor-app --lib benchmark_catalog_polling -- --ignored --nocapture
cargo test --locked -p valor-app --lib sustained_independent_streams -- --ignored --nocapture
cargo test --locked -p valor-app -p valor-player -p valor-core -p valor-cast --lib --test share_transcode -- --include-ignored --nocapture --test-threads=1
```

The catalog benchmark verifies 5,000 encrypted entries, 50 unchanged polls and a rename plus a deletion. Compression measurements exclude the encryption envelope and HTTP headers. The one-minute playback test reads a segment every two seconds from one software stream and up to two hardware streams. It checks that control requests continue to succeed and that the sessions are released on shutdown. Run hardware checks on an otherwise quiet machine. Review the actual encoder names in the log since unsupported adapters are skipped.

## Local validation on 13 December 2026

The Windows test host reported 16 logical processors. FFmpeg exposed x264, Intel Quick Sync and NVIDIA NVENC. The following samples used generated media, loopback HTTP and debug test binaries. A release build was running concurrently. Use these as functional measurements. They do not establish a speedup over a prior release or predict Wi-Fi latency.

| Eight clients sharing one 480p rendition | All redirects ready | Cached seek | Segment p95 |
| --- | ---: | ---: | ---: |
| CPU x264 | 734 ms | 4.36 ms | 11.96 ms |
| Intel Quick Sync | 1,125 ms | 5.07 ms | 9.72 ms |
| Auto on NVIDIA, first run | 803 ms | 3.77 ms | 13.05 ms |
| Auto on NVIDIA, second run | 655 ms | 3.49 ms | 13.38 ms |

- Independent x264, NVENC and Quick Sync sessions ran together for one minute. Across 30 control requests the 95th percentile was 3.33 ms and the maximum was 6.41 ms. Shutdown released all three session handles.
- With a two-processor planning budget, software encoding reached 66.8 seconds of output in 5.00 seconds of wall time on the generated 540p source. The server paused, resumed, switched resolution, rejected a competing CPU job at capacity and used a single browser rendition. This run used the same physical host.
- A 5,000-title catalog shrank from 5,363,995 to 225,022 bytes before encryption. An initial fetch and decode took 856 ms. The 95th percentile of 50 unchanged checks was 1.62 ms. Fetching one rename and one removal took 27.34 ms.
- A synthetic 2.5-second, 4K 10-bit PQ source produced 720p BT.709 8-bit output on all three encoders. This tests metadata and format conversion. It does not measure sustained 4K performance or visual tone-mapping accuracy.

### Repeat after compilation

The same debug benchmarks ran with the release folder's FFmpeg and libmpv on PATH. The one-time hardware check took 1.23 seconds. The initial catalog took 776 ms, compressed from 5,363,996 to 224,881 bytes. Unchanged polls took 1.76 ms at the 95th percentile. The rename and deletion took 18.71 ms.

| Eight clients sharing one 480p rendition | All redirects ready | Cached seek | Segment p95 |
| --- | ---: | ---: | ---: |
| CPU x264 | 446 ms | 6.51 ms | 19.52 ms |
| Intel Quick Sync | 948 ms | 4.14 ms | 30.65 ms |
| Auto on NVIDIA, first run | 764 ms | 5.03 ms | 17.62 ms |
| Auto on NVIDIA, second run | 498 ms | 4.21 ms | 15.50 ms |

In a separate run under heavy compilation load, the adapter check took 9.91 seconds and the first Auto redirect batch took 4.48 seconds. The hardware check runs in the background. An early Auto request may still have to wait for it. Track cold starts separately from warm seeks and segment throughput.

## Remaining optimization opportunities

| Priority | What to measure next | Decision the result supports |
| --- | --- | --- |
| 1 | Record first displayed frame, stalls, quality-switch delay and recovery during real Wi-Fi loss, roaming and address changes. Include an external cast receiver. | Tune the buffer thresholds and decide whether to replace the desktop rendition restart with in-player switching. |
| 2 | Run an overnight mixed workload with seeks, disconnects and repeated server restarts. Track private memory, GPU memory, open handles, FFmpeg processes and cache bytes. | Check resource growth, adjust cache retention and assess whether to add a free-space floor. |
| 3 | Benchmark representative 4K HDR movies, high frame rates and burned subtitles on CPU-only hosts, Intel, NVIDIA, AMD and Apple hardware. | Compare hardware-native tone mapping, scaling, encoding quality and per-adapter capacity before enabling more GPU-specific paths. |
| 4 | Measure repeated requests on high-latency links and profile merging and persisting changes in 50,000-title libraries. | Evaluate HTTP connection reuse for segment and thumbnail transfers, paged initial catalogs and incremental SQLite updates. |
| 5 | Measure startup, scan latency and idle wakeups across Ethernet, Wi-Fi, VPNs and multiple adapters. | Compare native Windows adapter enumeration with the existing ipconfig path and tune the fallback scan cadence. |

## Checks on two devices

1. Play a long shared file in Auto. Check the current resolution, playhead and audio selection.
2. Reduce available bandwidth on the test link. Check for a downshift during low buffer, then restore bandwidth and watch for sustained recovery. Brief idle periods with a full buffer should leave quality stable.
3. Change the server address while keeping the same server identity. Check the current item, a queued item and a new library poll after rediscovery.
4. Have two players open the same rendition. Seek or lower quality on one player and check that the other continues. After both switch away, check that the unused encoder exits.
5. Repeat with a fixed resolution. Verify that the chosen quality stays fixed.
