# valor-subtitles-asr

See the [Valor plugin guide](../README.md) for release builds and installation through Settings. This optional plugin runs locally. Includes native TinyASR, a local PCM service and model management. Build with a recent stable Rust toolchain.

```sh
cargo build --locked
target/debug/valor-subtitles-asr models list
target/debug/valor-subtitles-asr models install en
target/debug/valor-subtitles-asr models verify en
target/debug/valor-subtitles-asr models remove en
```

Each stdout line is a JSON event. List reports exact bytes, selectable codes, dependencies and on-disk verification status. Supply a code or full filename. Removing a pack affects all its languages. Shared Silero VAD installs automatically for speech packs and can be removed separately after all speech packs are gone. TinyLID and TinyPAR are optional.

Only install contacts the model host. Each file is checked against the compressed SHA-256 and size before atomic publication. A progress value of 100 still requires an installed event. Verified files emit cached. Failed downloads retry twice from the beginning. Ctrl+C cancels the active download with exit 130. Already verified files remain. Other errors exit 1.

Storage defaults to Valor/models/tinyasr under the OS local data directory. Override with VALOR_ASR_MODEL_DIR. No weights ship with this project.

Catalog from [TelegramMessenger/TinyASR](https://huggingface.co/TelegramMessenger/TinyASR/tree/688bb321efd4609a4ff1378647faba0a6ce4e48e) with minimum engine version 10. Model repository license is Apache-2.0. Silero VAD is MIT.

Run cargo test for offline checks. After cargo build, run python3 tests/live.py on macOS from this directory for network and cancellation tests in temporary storage. The live test downloads approximately 70 MiB.

## Rusti playback

Build the plugin with cargo build --locked. Install a language using the same user account as Valor. On macOS, the optional plugin location is ~/Library/Application Support/Valor/plugins/ai-subtitles/valor-subtitles-asr. Windows uses the Valor/plugins/ai-subtitles directory under LocalAppData and the .exe extension. Alternatively set VALOR_ASR_PLUGIN to the absolute executable path in the environment of the newly built Rusti process. Restart Rusti after changing the path. FFmpeg must be next to Valor, in its tools directory or on PATH.

For a video with a known duration, selected internal audio and no subtitle track, show the playback controls and choose AI subtitles. Enter an installed language code and select Generate subtitles. The default lead is 30 seconds. Press AI subtitles on or Catching up… to stop. A change of media or selected audio ends the session. Select Generate subtitles again after reopening to reuse the saved ranges. Enabling the plugin remains opt-in. No automatic downloads or translation are performed.

For automatic detection, install a speech pack and run `valor-subtitles-asr models install tinylid`. Select Detect language with TinyLID. The candidate set is limited to installed speech packs, so an unsupported language can be misclassified. The score is relative to those candidates. The plugin samples up to three 12-second slices, using VAD and up to 30 seconds of speech. Scores under 0.60 trigger more sampling when possible. Scores under 0.50 at the end require manual selection. Use Apply language and lookahead to switch languages without deleting prior captions. Manual selection can also override a script variant.

Choose Export SRT or Export WebVTT in the active AI subtitles panel. The file contains all finalized cues for that language and audio track, including previously generated ranges outside the current playback window. Gaps are left at their original positions. Exporting does not transcribe the rest of the video.

## Saved ranges

Rusti fingerprints local files with Valor’s existing file fingerprint and hashes the exact playback URL for remote sources. A changed URL can therefore miss the cache. The plugin adds the audio track, duration, recognition engine version, segmentation settings, language, pack and VAD digests. Each finalized range is atomically saved as a checksummed JSON file, including silence. The native recognition model is only loaded on a miss. TinyLID decisions are cached separately by candidate set and helper versions.

The cache is local, unencrypted and contains subtitle text. It stores no PCM. Its directory is Valor/subtitles/generated under the OS local data directory, or VALOR_ASR_CACHE_DIR. With the plugin stopped, remove that directory to clear all generated subtitles. Removing a speech pack does not clear the captions.

The Rusti host reads the playback path independently with FFmpeg. Use a local video for initial testing. Remote access requires a directly readable, seekable source. The decoder does not inherit mpv authentication headers or share its buffering policy. Live streams and server-started streams are excluded. The plugin receives PCM only. No media paths, URLs or credentials are included in the protocol.

## Protocol 1

Run valor-subtitles-asr serve --stdio. Each command is UTF-8 JSON followed by LF. Only pcm has a binary payload immediately following LF. Stdout is newline-delimited JSON. Start a new stream for each source or audio change. Timeline values are integer milliseconds up to seven days.

```json
{"command":"start","session":1,"media_id":"opaque-media-fingerprint","audio_track":0,"language":"en","position_ms":0,"duration_ms":100000,"lookahead_ms":30000}
{"command":"pcm","session":1,"position_ms":0,"bytes":32000}
{"command":"tick","session":1,"position_ms":500}
{"command":"seek","session":2,"position_ms":60000}
{"command":"export","session":2,"format":"vtt"}
{"command":"cancel","session":2}
{"command":"shutdown"}
```

Supply a stable opaque media_id and an audio_track ordinal to persist coverage. Omitting media_id keeps the session in memory. Use language auto or an exact catalog code. A detected event carries the language and confidence for a new decision. A restored decision is reported in ready.language. Export accepts srt or vtt and returns an export event with text, count, language, format and complete. The caller writes the file.

The example shows headers only. Wait for ready and need_pcm before sending audio. Supply the exact half-open interval from start_ms to end_ms as mono 16 kHz normalized Float32 little-endian PCM. Each millisecond is 64 bytes. Packets must contain 1–1000 whole milliseconds and be contiguous. The host uses 500 ms. At media EOF pad a short final packet with silence to cover the requested interval.

A segment event contains start_ms, end_ms, cached and a cues array with absolute start_ms, end_ms and text. An empty array covers silence. Progress states are catching_up, generating and idle. Tick advances the playhead. The requested lead is a target, rounded up to a 10-second segment boundary, capped at EOF. Each side gets up to 1200 ms of context. Only the segment containing a word midpoint owns it. Timing is estimated and boundary errors remain possible. The host ignores stale replies immediately and aborts pending decoding on seek. A native inference call already running finishes before the plugin reads the next command. Seek requires an increasing session number and retains finalized ranges. Cancel drops the stream. Protocol errors terminate the process.

## Reproduction

Run cargo test and cargo clippy --all-targets -- -D warnings. With an installed English model and FFmpeg, run python3 tests/video.py /absolute/path/to/spoken-video.mp4 on a video over 90 seconds. For the Phase 4 integration test run `python3 tests/reload.py /path/to/video.mp4` with the English train narration fixture, the en-ru-uk pack and TinyLID. The Rusti host test uses VALOR_ASR_PLUGIN, VALOR_ASR_VIDEO and an empty temporary VALOR_ASR_CACHE_DIR and runs with cargo test -p valor-app video_seek -- --ignored from the Valor checkout.

Native sources under vendor/tinyasr are copied unchanged from [TinyASR 82df8aaa](https://github.com/dkaraush/tinyasr/tree/82df8aaa266baacd80f54f80459028dd24e55b31) under the included Apache-2.0 license. They exclude model packs and the web demo.
