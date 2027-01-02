<p align="center">
  <img src="assets/valor.png" width="88" alt="Valor">
</p>

<h1 align="center">Valor</h1>

<p align="center">
  <strong>A desktop media player for local libraries, network streams and archives.</strong><br>
  Open a folder, paste a link or choose an episode inside a remote ZIP. Resume from your library.
</p>

<p align="center">
  <a href="https://github.com/harsheye/valor/releases/latest"><img src="https://img.shields.io/github/v/release/harsheye/valor?label=release&amp;color=cb2535" alt="Latest release"></a>
  <a href="#build-from-source"><img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20libmpv-364152" alt="Built with Rust and libmpv"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Valor%20Source%201.0-364152" alt="Valor Source License 1.0"></a>
</p>

<p align="center">
  <a href="#install"><strong>Download</strong></a> &nbsp; · &nbsp;
  <a href="#first-playback">Quick start</a> &nbsp; · &nbsp;
  <a href="#interface">Gallery</a> &nbsp; · &nbsp;
  <a href="docs/releases/v1.3.3.md">Release notes</a> &nbsp; · &nbsp;
  <a href="#build-from-source">Build</a> &nbsp; · &nbsp;
  <a href="#license">License</a>
</p>

![Valor home showing Night Crossing, playback actions and recently added titles](docs/screenshots/new-home.png)

## Install

| Platform | Download | Installation |
| --- | --- | --- |
| macOS · Apple Silicon | [Disk image](https://github.com/harsheye/valor/releases/latest/download/Valor.dmg) | Quit Valor, open the DMG and drag Valor into Applications. |
| Windows · x64 | [Installer](https://github.com/harsheye/valor/releases/latest/download/Valor-Setup.exe) | Quit Valor from the system tray and run Setup. |
| Windows · x64 portable | [ZIP archive](https://github.com/harsheye/valor/releases/latest/download/Valor-Windows-x64-Portable.zip) | Extract the entire folder and run `valor-app.exe`. |
| Linux | [Build instructions](#build-from-source) | Build against your distribution’s libmpv. |

The [v1.3.3 release](https://github.com/harsheye/valor/releases/tag/v1.3.3) includes [SHA-256 checksums](https://github.com/harsheye/valor/releases/download/v1.3.3/SHA256SUMS). The Mac app is ad hoc signed and has not been notarized by Apple. The Windows builds are unsigned.

## First playback

1. **Open media.** Drop a file onto Valor or add a folder to your library. For a network source, copy a direct video or ZIP link and press **⌘V** on macOS or **Ctrl+V** on Windows and Linux.
2. **Choose what to play.** Select an episode from the archive preview. Use **Find match** or **Change match** to correct the title or year before starting.
3. **Set your tracks.** Choose audio and subtitles in the player. Set a preferred audio language in Settings for new network files and refreshed links.
4. **Pick up later.** Return to **Continue Watching** or open **History**. If a signed URL expires, use **Refresh link** on the existing item to keep its progress.

**From a browser on macOS** · Install [Valor Handoff](https://github.com/harsheye/valor/releases/latest/download/Valor-Handoff.zip) and follow the [native helper setup](extensions/valor-handoff/README.md). Keep Valor open, then choose **Play in Valor** on a supported download. To save the file instead, choose **Download in browser**.

## Interface

| Series and episodes | Network sources |
| --- | --- |
| ![Series details with season selector and episode list](docs/screenshots/new-series.png) | ![Nearby devices, saved servers and remote folders](docs/screenshots/cin-network.png) |
| **VLC Classic · playlist** | **VLC Classic · audio** |
| ![Playback controls with the playlist open](website/assets/v130-vlc-playlist.png) | ![Audio settings with track, delay and volume controls](website/assets/v130-vlc-audio.png) |

Choose a theme in **Settings → Appearance**. Use **Export theme** to save a `.valorskin` archive, then edit its palette in `skin.json`. The [skin guide](docs/skin-studio.md) walks through a layout change using the [starter kit](https://github.com/harsheye/valor/releases/latest/download/Valor-Skins.zip).

## What’s new in 1.3.3

- **Queue undo.** Undo a browser queue addition from the confirmation shown for four seconds.
- **Audio recovery.** New and refreshed streams recover from an empty track selection. VLC Classic and OLED can remember an output device. Netflix follows the system output.
- **Buffering.** The progress indicator keeps its last measured value through brief gaps in reporting.
- **Browser handoff.** Repeat Drive handoffs replace older pending links for the same file. A freshly pasted URL takes precedence over an older saved signature.
- **Feedback.** Open **Settings → General → Suggest a feature** to review a draft on GitHub before posting. The optional GitHub star reminder can be snoozed or dismissed permanently.

See the [full release notes](docs/releases/v1.3.3.md) for extension update instructions and playback changes.

## Playback and library

| Task | What Valor supports |
| --- | --- |
| Organize a library | Incremental folder scans, full-text search, TMDB matching, watch history and Trakt sync |
| Stream media | Direct HTTP(S) links, playlists, supported ZIP entries, multipart archives, magnets and torrent files |
| Tune playback | Hardware decoding, HDR tone mapping, subtitle styling, audio delay, equalizer and speed controls |
| Watch across devices | Network folders, Jellyfin, Plex, casting and synchronized playback |
| Inspect a stream | Codec, decoder, throughput, buffered time and seek information in Stream Stats |

<details>
<summary><strong>Keyboard shortcuts</strong></summary>

| Key | Action |
| --- | --- |
| Space | Play or pause |
| ← / → | Seek backward or forward |
| ↑ / ↓ · M | Change volume · Toggle mute |
| B / V | Cycle audio / subtitle tracks |
| C | Cycle picture fit |
| [ / ] | Slow down / speed up |
| K | Open bookmarks |
| F / F11 | Toggle fullscreen |
| / | Focus search |
| Esc | Close the current overlay or leave fullscreen |

</details>

## Troubleshooting

**A download works in the browser but playback fails.** A browser download and a player request can use different cookies, permissions and byte ranges. Refresh the link or retry through [Handoff](extensions/valor-handoff/README.md). If the host declines streaming, open the completed local file. Keep signed URLs and cookies out of public bug reports.

**A ZIP is slow to start or seek.** Remote seeking depends on HTTP range support and the archive layout. Torrent playback also depends on available peers. See [ZIP and torrent playback](docs/ZIP_AND_TORRENT_PLAYBACK.md) for storage and seeking behavior.

**An audio track is selected but silent.** Check mute, volume and the system output device. In VLC Classic or OLED, try **Autoselect device** if a saved device is disconnected.

**Windows cannot find libmpv.** Keep `libmpv-2.dll` beside `valor-app.exe`. For the portable build, extract all files before launching.

## Build from source

Install Git and [stable Rust](https://rustup.rs/), then clone the repository.

```sh
git clone https://github.com/harsheye/valor.git
cd valor
```

### macOS

```sh
brew install mpv ffmpeg
LIBRARY_PATH="$(brew --prefix)/lib" cargo run --locked --release -p valor-app
```

### Windows

Install Visual Studio Build Tools with Desktop development with C++ and [7-Zip](https://www.7-zip.org/). Run these commands in PowerShell.

```powershell
powershell -ExecutionPolicy Bypass -File .\download-mpv.ps1
powershell -ExecutionPolicy Bypass -File .\download-ffmpeg.ps1
cargo run --locked --release -p valor-app
```

### Debian and Ubuntu

```sh
sudo apt-get install build-essential pkg-config libmpv-dev libgl1-mesa-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev libasound2-dev ffmpeg
cargo run --locked --release -p valor-app
```

### Command line

```sh
valor-app [files-or-folders...] [--width 1920] [--height 1080] [--scale 1.5]
```

An existing instance receives new paths. The size and scale options control the initial window.

## Development

Start with the [architecture guide](docs/ARCHITECTURE.md). The desktop shell lives in [valor-app](crates/valor-app), rendering in [valor-ui](crates/valor-ui), and libmpv integration and stream caching in [valor-player](crates/valor-player).

- [Remote ZIP architecture and tests](docs/REMOTE_ZIP_PLAYBACK.md)
- [Connected services and network folders](docs/CONNECTED_SERVICES.md)
- [Adding a player skin](docs/adding-player-skin.md)

Before opening a pull request, describe the affected platforms, include reproduction steps for bug fixes and attach screenshots for interface changes. Run the workspace checks from the repository root.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets
cargo test --locked --workspace
```

[Report a bug](https://github.com/harsheye/valor/issues/new) with your Valor version, operating system, theme and media type. Remove private paths, tokens and account information.

## License

The [Valor Source License 1.0](LICENSE) allows use, study, modification and free redistribution of covered code, including forks. Keep the notices and identify your changes.

- **No paid copies or licenses.** You may not sell Valor or a modified build, charge for activation or require a subscription to access it.
- **No feature paywalls.** A fork may not charge to unlock a previously free Valor feature or to remove a limit imposed on it.
- **Optional support and donations are allowed** when declining to pay leaves access unchanged.

This is a custom source-available license. Earlier copies released under [MIT](packaging/licenses/Valor-prior-MIT.txt), including v1.3.3, retain those permissions. [Third-party components](packaging/licenses) and [shaders](assets/shaders/LICENSE.txt) retain their own terms.
