# Offline subtitle plugins

Build each plugin independently from its own directory with `cargo build --release --locked`. Valor does not bundle model weights or require either plugin to start.

1. [Speech recognition](valor-subtitles-asr/README.md) generates subtitles for videos without subtitle tracks. Install a language with `valor-subtitles-asr models install en`.
2. [Translation](valor-subtitles-translate/README.md) adds translated and bilingual display. Install a direction with `valor-subtitles-translate models install en-fr`.

Place the executables in the local application data folder under `Valor/plugins/ai-subtitles` and restart Valor. On macOS this is `~/Library/Application Support/Valor/plugins/ai-subtitles`. For development, set `VALOR_ASR_PLUGIN` and `VALOR_TRANSLATE_PLUGIN` to absolute executable paths. Run `models list` on each executable to inspect packs.

Audio and subtitles stay on the device. Model installation uses the network. Local caches contain unencrypted text.
