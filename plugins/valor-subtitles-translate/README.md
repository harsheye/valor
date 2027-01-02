# valor-subtitles-translate

Standalone, local CPU subtitle translation for Valor Rusti. The Rust executable uses ct2rs 0.12, native CTranslate2 INT8 inference, two CPU threads, beam width four and sentencepiece-rs. It does not require Python, a browser or a local HTTP service.

## Setup

Use recent stable Rust, CMake and a C++ toolchain. From this project run the following commands.

```sh
cargo build --locked --release
target/release/valor-subtitles-translate models list
target/release/valor-subtitles-translate models install en-fr
target/release/valor-subtitles-translate models verify en-fr
```

For local development, set VALOR_TRANSLATE_PLUGIN to the absolute executable path in the environment of the new Rusti process. For normal discovery put the executable next to valor-subtitles-asr in the local application data directory under Valor/plugins/ai-subtitles. On macOS this is ~/Library/Application Support/Valor/plugins/ai-subtitles. On Windows use LocalAppData and .exe extensions. Restart Rusti. The player needs its separate ASR plugin and an installed speech model.

Start AI subtitles on a video without subtitles. After the source language resolves, open the AI subtitles panel and select a target with an installed pack. Choose Original, Translated or Both. Stop translation unloads the worker. Pending or unavailable translations fall back to the original. SRT and WebVTT export in the player remains for the original captions.

## Models and storage

The six directions are en-fr, fr-en, en-hi, hi-en, en-es and en-ru. Each download is about 76–79 MiB. Only models install contacts Hugging Face. Downloads use pinned revisions and SHA-256 verification for each file, retry and report progress. Ctrl+C interrupts installation. Run install again to reuse completed files. Run models remove en-fr to remove one model. No weights ship in this repository.

The default local application data subdirectory is Valor/translation. Override it with VALOR_TRANSLATE_DIR. The models directory holds verified packs. The cache directory contains unencrypted translations by direction, model revision, processing version and SHA-256 of normalized input text. Cached sentences can be reused across videos and after removing packs. Remove the corresponding cache subdirectory with the plugin stopped to clear saved translations.

The [manifest](packs.json) pins third-party OPUS-MT CTranslate2 conversions by manancode on Hugging Face. The six repositories declare Apache-2.0. The filenames use an Android suffix but the tested French and Hindi files work with desktop CTranslate2. CTranslate2 and ct2rs use MIT licenses. sentencepiece-rs uses Apache-2.0. Preserve the applicable notices when distributing binaries and packs.

## Protocol 1

Run valor-subtitles-translate serve --stdio. Write one UTF-8 JSON object per line, at most 1 MiB. Each translate request accepts up to 256 ordered non-overlapping cues. Only text, timing and identifiers are required.

```json
{"command":"translate","session":1,"source":"en","target":"fr","final":true,"cues":[{"id":1,"start_ms":0,"end_ms":2800,"text":"The train leaves at seven."}]}
{"command":"shutdown"}
```

The translated response retains the session, source, target, cue IDs and timestamps. Each cue has original and text fields. The response also includes consumed, sentences and cache_hits. Errors use an error event with message. Send final false while more context is expected and resubmit the suffix after consumed with new cues. The default is final true. Sentence boundaries use punctuation, pauses and length limits. The engine distributes words across the source timings proportionally, favoring nearby clause breaks. This is approximate alignment. Names, numbers and context can be mistranslated. Rusti discards replies from old seek sessions.

## Tests

Run cargo test and cargo clippy --all-targets -- -D warnings. To test video, set ASR and TR to the two absolute executable paths. Install en in ASR and en-fr or en-hi in the translator. Run python3 tests/video.py /path/to/video.mp4 fr or replace fr with hi. The fixture needs English speech in the first 30 seconds and no subtitle track. FFmpeg and FFprobe must be on PATH. The test starts a fresh translator to verify reuse and compares IDs and timestamps. Python is only used for the test driver.

With VALOR_TRANSLATE_PLUGIN set and en-fr installed, run cargo test -p valor-app translation_modes_and_seek -- --ignored from the Valor workspace for the Rusti host test.
