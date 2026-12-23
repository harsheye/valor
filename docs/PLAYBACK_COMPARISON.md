# Valor Share playback comparison

**The main improvement is compatibility.** A Jellyfin client that cannot play the original MKV can now receive fragmented MP4, adapted audio, a Dolby Vision 8.1 stream or H.264 video. Compatible clients still get original bytes. The comparison below uses Caramel’s actual media library on both sides, so small timing differences mainly reflect the HTTP and session layers.

## Release measurements

Apple M6, 16 GiB RAM, arm64 macOS, December 22, 2026. All times are milliseconds. Lower is faster. First segment measures the time from the first request to receipt of the first complete media fragment, including playlists and initialization. It does not include client decode or display latency.

| Workload | Clip | Valor total | Caramel total | Valor first segment | Caramel first segment | Valor clip duration ÷ elapsed |
|---|---:|---:|---:|---:|---:|---:|
| 1080p MKV → fMP4, H.264 and AAC copied | 12 s | 8.120 | 7.503 | 3.784 | 3.277 | 1477.8× |
| 1080p H.264 copied, 7.1 PCM → FLAC | 12 s | 61.965 | 61.553 | 23.808 | 22.950 | 193.7× |
| 360p HEVC → H.264 | 2 s | 86.207 | 86.265 | 86.189 | 86.232 | 23.2× |
| 2160p 10-bit PQ HEVC → 720p SDR H.264 | 1 s | 213.950 | 213.378 | 213.934 | 213.372 | 4.7× |

These are the medians of five warm trials after one initial run, alternating order and opening a new HLS session each time. Valor’s times include the Jellyfin PlaybackInfo request and its per-request authentication checks. Caramel runs its upstream Axum master, playlist, init and fragment handlers without its user database or authentication middleware. Both use the same generated source files, process, loopback network and Python client. This is a handler comparison. A real server serving full films over Wi-Fi, with concurrent users, can behave differently.

**Startup matters.** The first 7.1 run took 92.96 ms in Valor and 61.00 ms through the Caramel handlers. The first 4K run took 261.00 and 209.88 ms respectively. Valor performs a cached FFprobe lookup. The reference harness already knows the required output. The first transcoding session can also pay shared process initialization costs. These trials do not isolate the cost of each factor. One second of synthetic 4K input cannot establish sustained throughput or concurrent stream capacity.

### Direct delivery

| Request | Valor median ms | Caramel median ms |
|---|---:|---:|
| First 64 KiB | 0.379 | 0.387 |
| First 1 MiB | 0.840 | 0.877 |
| Entire 8,001,069-byte file as a range | 4.317 | 4.202 |
| 7,731-byte DV 7 → 8.1 synthetic sample | 0.536 | 0.412 |

The three file sizes use 15 measured requests with fresh connections after warmup. The Dolby sample uses 15 requests with a prepared Valor playback session. The two implementations returned identical bytes in each comparison. None of the differences establishes a general winner. [Raw measurements and definitions](PLAYBACK_MEASUREMENTS.txt) include the individual HLS trials and the separate in-process Caramel and FFmpeg CLI results.

### Output size

| 12-second 1080p workload | Input bytes | Output bytes | Change |
|---|---:|---:|---:|
| H.264 and AAC remux | 8,001,069 | 8,005,835 | +0.06% |
| H.264 and 7.1 PCM → FLAC | 21,635,721 | 11,110,619 | −48.65% |
| H.264 and 7.1 PCM → LPCM | 21,635,721 | 21,640,303 | +0.02% |

These totals count initialization and media bytes, excluding HTTP and playlist overhead. The tones are highly compressible. Real soundtracks will have different compression ratios. A separate FFmpeg 9.1 command-line process took 37.32 ms to remux and 88.10 ms to convert the surround sample to FLAC. Its fragmentation, encoder settings and startup cost differ from the embedded engine.


## What changed in Valor

Valor's old probe looked for the word Dolby and assigned profile 5 whenever it matched. That could miss an FFprobe `DOVI configuration record` or misclassify a Profile 7 disc. The probe now reads the profile, base-layer compatibility ID and channel counts. A missing profile remains unknown. The code recognizes HDR10+ when FFprobe reports stream side data. It does not scan every frame for dynamic metadata.

The existing Valor peer route still uses encrypted catalog updates, range reads and the native FFmpeg pipeline. The prior Jellyfin adapter always offered the original file. The [new playback adapter](../crates/valor-app/src/share_playback.rs) uses the MIT-licensed Caramel 0.5.0 streamer pinned at [051d7f4](https://github.com/Zouhairmaj/caramel/tree/051d7f489224dc0c024af040f7f7d611a6c0e798/crates/caramel-streamer/src/remux), including its patched Dolby parser. These products now share the same core media algorithms. Their server, session, caching and device-selection code differ.

1. A compatible Jellyfin profile receives the original file. An unprofiled client keeps the original path. If a client rejects the enhancement layer and accepts HDR10-compatible Dolby Vision, Valor tries the same-size Profile 8.1 Matroska reader. Each range still uses Valor’s ordinary sender.
2. When the container is incompatible, a supported HLS request gets fragmented MP4. The video can stay untouched while the audio changes. Lossless PCM sources prefer LPCM if the client lists it. FLAC, AAC and Opus are selected for supported input and output combinations. The upstream AAC conversion path tops out at 5.1. Opus supports 7.1 on supported inputs such as TrueHD. A DTS core may only have six channels.
3. An incompatible video codec, depth or size can trigger H.264 encoding. Supported HDR inputs use Caramel’s [BT.2390 tone mapper](https://github.com/Zouhairmaj/caramel/blob/051d7f489224dc0c024af040f7f7d611a6c0e798/crates/caramel-streamer/src/remux/tone_map.rs). Profile 5 has no ordinary HDR10 base and this adapter declines that fallback. PlaybackInfo can return NoCompatibleStream for unsupported combinations.
4. HLS reserves up to 16 sessions, up to 3 simultaneous segment jobs and one speculative next-segment job across viewers. A session retains at most 2 recent fragments totaling 8 MiB, a 128 MiB ceiling for retained fragment payloads across 16 sessions. Decoder, index and in-flight memory are additional. Repeat requests share work. The server skips speculative video re-encoding. It checks the session, current grants and item on each request.
5. Plex direct clients can still read original parts. [PlexAPI’s getStreamURL](https://github.com/pkkid/python-plexapi/blob/4.18.3/plexapi/base.py) also gets a video HLS entry point using H.264/AAC with a stereo limit. The implementation accepts a resolution height and a known library ID. It does not emulate plex.tv, Plex’s complete decision API, DASH, arbitrary offset and bitrate controls or universal device detection. WebDAV serves the original bytes.

### What the tests prove

- **Dolby Vision.** The upstream synthetic Profile 7 sample and the 8.1 output each measured 7,731 bytes. The full output and all 69 overlapping ranges matched Caramel’s reference. The decoder configuration and RPU change, the enhancement layer is removed and filler preserves offsets. The original file stays intact. Profile 8.1 cannot reproduce the full enhancement layer of a FEL disc. The fixture tests structure and seeking, not display accuracy, TV signaling or movie-length throughput.
- **Video integrity.** The 12-second H.264/AAC and H.264/PCM cases produced byte-identical fMP4 output to the upstream engine when concatenating initialization data and fragments. FFmpeg also confirmed the same decoded video hash before and after both operations.
- **7.1 audio.** Eight distinct tones at 48 kHz and 24 bits produced 13,824,000 PCM bytes. The LPCM route returned exactly that sequence. FLAC preserved every source sample and rounded its final block up to 13,860,864 decoded bytes. The extra 36,864 zero bytes equal 1,536 eight-channel sample frames, or 32 ms. Channel count does not establish Dolby Atmos object preservation. Keep the original TrueHD bitstream when the receiver supports it.
- **HDR.** A generated 3840×2160, 10-bit, PQ-tagged HEVC clip decoded as 1280×720 8-bit BT.709 H.264 after conversion. This verifies conversion and output tags. It does not measure color error or display quality. Dolby Vision to HDR10+ and HDR10+ to 8.1 paths are wired for explicit range constraints and supported sources. Only upstream synthetic tests covered these metadata transforms.
- **Coverage.** Caramel’s upstream streamer library passed 189 tests. Its direct Dolby suite passed 18 and skipped one requiring a real disc file. Valor’s normal app, cast, core and UI suites passed 350 tests. The release interoperability run additionally exercised the Python Jellyfin, Plex and WebDAV libraries, authenticated HLS, FFmpeg decoding and the benchmark. No physical TV or AVR was tested.

## Comparison with Jellyfin and Plex

| Decision | Valor Share now | Caramel 0.5 | Jellyfin | Plex |
|---|---|---|---|---|
| Compatible media | Original bytes, native range reads | Direct file handler | Direct Play | Direct Play |
| Incompatible container | MKV or MP4 into fMP4 HLS where supported | Rust MKV/MP4 remux | FFmpeg remux | Direct Stream |
| Unsupported audio | Can copy picture and convert sound | Same media engine, broader client profiles | Per-profile conversion and stream copy | Partial transcode |
| Dolby Vision 7 | Same-size MKV 8.1 or adapted HLS for eligible Jellyfin requests | Direct and HLS, additional device rules | Reviewed code can remove DV metadata when the client needs HDR10 | No equivalent same-size 7 to 8.1 algorithm established by reviewed public docs |
| 7.1 | Original, FLAC, LPCM or supported Opus paths | Eight-channel output for eligible codecs | Default transcoding ceiling of 8, subject to client and codec | Desktop settings support up to 7.1, output depends on device |
| HDR video fallback | H.264/SDR for supported profiles, native FFmpeg routes remain | Software or hardware H.264 and tone mapping | Hardware or software HDR to SDR | HDR to SDR where supported |
| Subtitles and device handling | Limited compatibility profiles. No new external subtitle burn-in | More subtitle, track and dynamic range rules | Detailed codec, bitrate, container and subtitle policy | Client-specific direct stream and subtitle burn-in |
| Server scope | Desktop Share, per-rule grants, temporary guest progress | Self-hosted accounts, web UI and library | Full media server and account system | Full server, account discovery and clients |

[Jellyfin’s playback documentation](https://jellyfin.org/docs/general/post-install/transcoding/), [StreamBuilder](https://github.com/jellyfin/jellyfin/blob/248e0dbfa8125a092f998a0a8abcf3837a030e9e/MediaBrowser.Model/Dlna/StreamBuilder.cs) and [EncodingHelper](https://github.com/jellyfin/jellyfin/blob/248e0dbfa8125a092f998a0a8abcf3837a030e9e/MediaBrowser.Controller/MediaEncoding/EncodingHelper.cs#L1446-L1558) explain the client checks and metadata removal. See also [Jellyfin’s audio channel policy](https://github.com/jellyfin/jellyfin/blob/248e0dbfa8125a092f998a0a8abcf3837a030e9e/MediaBrowser.Controller/MediaEncoding/EncodingHelper.cs#L3035).

For Plex the evidence is the client code and official [Direct Play and Direct Stream](https://support.plex.tv/articles/200250387-streaming-media-direct-play-and-direct-stream/?mobile_site=true), [desktop audio configuration](https://support.plex.tv/articles/configuration-and-usage-options/) and [tone mapping](https://support.plex.tv/articles/hdr-to-sdr-tone-mapping/) documentation. Plex Media Server internals were unavailable. Neither Plex Media Server nor Jellyfin Server was timed. FFmpeg CLI startup and conversion timings are separate measurements and cannot substitute for either server.

## Repeat the measurements

Run from the repository root with Rust 1.100.1, FFmpeg and FFprobe 9.1 on PATH. The test creates temporary clips and binds loopback sockets only.

```sh
python3 -m venv /tmp/valor-bench
/tmp/valor-bench/bin/pip install jellyfin-apiclient-python==1.21.0 PlexAPI==4.18.3 webdavclient3==3.14.7
export LIBRARY_PATH="$(brew --prefix)/lib"
PYTHON=/tmp/valor-bench/bin/python cargo test --release --locked -p valor-app --lib valor_share::compat -- --include-ignored --nocapture
```

[Benchmark client](../scripts/share_playback_bench.py) · [Server fixtures](../crates/valor-app/src/share_compat.rs) · [Connection guide](SHARE_COMPATIBILITY.md)
