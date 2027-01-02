# Build and install Valor subtitle plugins

Valor 1.3.4 supports two optional programs. **Speech recognition** generates captions from a video’s audio. **Translation** uses those captions to show a second language. Build speech recognition first. Skip the translation steps if you only need the original language.

## 1. Prepare the tools

Install Git, [stable Rust and Cargo](https://rustup.rs/), CMake, and a C/C++ compiler. Use a native toolchain for the computer that runs Valor.

- **macOS** — Install Xcode Command Line Tools with `xcode-select --install`. If you use Homebrew, run `brew install cmake`.
- **Windows** — Install Visual Studio Build Tools with Desktop development with C++, the Windows SDK and CMake. Use the Rust MSVC toolchain in Developer PowerShell.
- **Linux** — Install your distribution’s C/C++ build tools, CMake and pkg-config. For a source build of Valor, make sure FFmpeg is on your PATH.

From a new working directory, check out the version matching your app.

```sh
git clone --branch v1.3.4 --depth 1 https://github.com/harsheye/valor.git
cd valor
```

## 2. Build the executables

Run these commands from the repository root. Each plugin has its own Cargo workspace and lockfile. Building the desktop player alone skips both.

```sh
cargo build --locked --release --manifest-path plugins/valor-subtitles-asr/Cargo.toml
cargo build --locked --release --manifest-path plugins/valor-subtitles-translate/Cargo.toml
```

| Plugin | Default output path |
| --- | --- |
| Speech recognition | `plugins/valor-subtitles-asr/target/release/valor-subtitles-asr` |
| Translation | `plugins/valor-subtitles-translate/target/release/valor-subtitles-translate` |

On Windows, both names end in `.exe`. A custom `CARGO_TARGET_DIR` changes where Cargo writes these files. Keep the executable names unchanged.

## 3. Install and verify models

This example generates English captions and translates them into French. Run these commands from the repository root. In PowerShell, append `.exe` to each executable name.

```sh
./plugins/valor-subtitles-asr/target/release/valor-subtitles-asr models list
./plugins/valor-subtitles-asr/target/release/valor-subtitles-asr models install en
./plugins/valor-subtitles-asr/target/release/valor-subtitles-asr models verify en
./plugins/valor-subtitles-translate/target/release/valor-subtitles-translate models list
./plugins/valor-subtitles-translate/target/release/valor-subtitles-translate models install en-fr
./plugins/valor-subtitles-translate/target/release/valor-subtitles-translate models verify en-fr
```

Use a code shown by `models list` to change languages. Translation direction matters. English to French uses `en-fr`, while French to English uses `fr-en` and requires French speech recognition. For automatic speech language detection, install `tinylid` with the speech plugin as well as the speech packs you want to detect.

Downloads require network access. Wait for installation to finish and verification to succeed. The models are stored separately from the executables. Recognition and translation run locally, and local caption caches contain unencrypted text.

## 4. Add the plugins in Valor

1. Open **Settings → Integrations → Add plugin**.
2. Choose the speech executable from step 2. Confirm only if you trust the program. Native plugins run with your account permissions.
3. Repeat for translation. Check that both rows show **Detected**. This checks executable discovery only. Model verification is separate.
4. Play a local video with a selected internal audio track and no subtitle tracks. Open **AI subtitles**, enter `en` and choose **Generate subtitles**.
5. Once the language resolves, open **AI subtitles** again, choose French and select **Original**, **Translated** or **Both**. SRT and WebVTT export contains completed original captions.

## Troubleshooting

- **No AI subtitles button** — Check that speech recognition is detected. A video that already contains subtitle tracks is ineligible even if you switch the tracks off. Try a local video with a known duration.
- **Already installed** — Valor keeps the existing file. To replace it manually, quit Valor, back up the old executable, then copy the new build into the same folder and restart.
- **Development override** — `VALOR_ASR_PLUGIN` and `VALOR_TRANSLATE_PLUGIN` take absolute paths and override normal discovery. Clear the corresponding variable before using the installer.

| Platform | Default plugin folder |
| --- | --- |
| macOS | `~/Library/Application Support/Valor/plugins/ai-subtitles` |
| Windows | `%LOCALAPPDATA%\Valor\plugins\ai-subtitles` |
| Linux | `$XDG_DATA_HOME/Valor/plugins/ai-subtitles` or `~/.local/share/Valor/plugins/ai-subtitles` |

See the [speech recognition reference](valor-subtitles-asr/README.md) and [translation reference](valor-subtitles-translate/README.md) for pack details, tests and protocol examples.
