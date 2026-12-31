<p align="center">
  <img src="assets/valor.png" alt="Valor logo" width="120">
</p>

<h1 align="center">Valor</h1>

<p align="center">
  <strong>A native desktop media player built with Rust and libmpv.</strong><br>
  Browse your folders, play a link or a ZIP of episodes, and pick up where you left off.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Version-1.3.1-E50914" alt="Valor v1.3.1">
  <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust" alt="Rust 2021">
  <img src="https://img.shields.io/badge/UI-eframe%20%2F%20egui-blue" alt="eframe / egui">
  <img src="https://img.shields.io/badge/Video-libmpv-green" alt="libmpv">
  <img src="https://img.shields.io/badge/Platforms-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey" alt="Windows, macOS, Linux">
  <img src="https://img.shields.io/badge/License-MIT-yellow" alt="MIT License">
</p>

<p align="center">
  <a href="https://github.com/harsheye/valor/releases/tag/v1.3.1"><strong>Download v1.3.1</strong></a> ·
  <a href="docs/releases/v1.3.1.md">Release Notes</a> ·
  <a href="docs/skin-studio.md">Make a skin</a> ·
  <a href="#-how-to-use">How to Use</a> ·
  <a href="#-quick-start">Build from Source</a>
</p>

---

## Play a GoFile video from your browser

On macOS, open Valor and click **Download** on a GoFile video you can access. The optional [Valor Handoff extension](extensions/valor-handoff/README.md) passes the authorized request to the running player so playback can start before the whole file downloads. Turn off automatic handoff to choose **Send latest download** yourself. GoFile still controls access.

## Make Valor yours

Open **Settings → Appearance → Export theme** to get an editable ZIP called `.valorskin`. Change the palette in `skin.json`, or try layout changes on a built-in skin by editing its local override. [The skin guide](docs/skin-studio.md) includes seven starting points, a working layout example, and a prompt you can give a coding agent.

| Default library | Netflix library |
| --- | --- |
| ![Default theme preview](docs/screenshots/theme-default.png) | ![Netflix theme preview](docs/screenshots/theme-netflix.png) |

These earlier previews illustrate the two layouts. See [v1.3.1 changes by skin](docs/releases/v1.3.1.md#skin-by-skin) for the current details, including VLC Classic’s smoother volume gestures, percentage overlay, compact settings and picture-in-picture controls.

## Previous highlights from 1.2.1

In the Netflix theme, paste a video or ZIP link to preview the title, resume playback or choose an episode. Remote videos, ZIPs and torrents now share the same loading layout. Valor checks the full title and year before selecting a match.

Open **Settings → Playback → Downloader tester** to compare Adaptive and Conservative on your link. You can set a preferred downloader or lock your choice. Direct and ZIP streams can fall back to a limited memory cache when disk space runs low.

## Screenshots

![Valor Home with a film backdrop and Continue watching](website/assets/v120-home.png)

| Local folders | Watch history |
| --- | --- |
| ![This Mac with folder sizes and play buttons](website/assets/v120-folders.png) | ![History filters, resume actions and daily activity](website/assets/v120-history.png) |
| **Open a stream** | **Choose an episode** |
| ![Stream dialog for video, playlist, torrent and ZIP links](website/assets/v120-stream.png) | ![ZIP preview with four episodes and the Find match action](website/assets/v120-archive.png) |
| **Network sources** | **Playback settings** |
| ![Nearby devices and server connection form](website/assets/v120-network.png) | ![Playback controls and settings search](website/assets/v120-settings.png) |

Captured in Valor 1.2.0 on macOS with a sample library. Select any screenshot to see it at full size.

## ✨ Features

### ▶️ Cinema Player (Netflix Theme)
- **Top-right utility bar** — quick access to **Mini-player**, **Stream Stats (`?`)**, **Zoom to fill**, and **Cast**.
- **In-app Mini-player** — minimize playback into a draggable `336×189` floating live video overlay with play/pause, expand, close, and progress bar while browsing your library.
- **Stream Stats (`?`)** — native scrollable drawer displaying resolution, frame rate, codec & hardware decoder (`HEVC`, `H.264`, `AV1`, `VT`, `NVDEC`, etc.), audio format, file size, throughput, buffer ahead, playback speed, seek mode, and **masked URL / token / expiry** info for remote links.
- **Per-series audio & subtitle memory** — automatically remembers your chosen audio and subtitle tracks across episodes of the same series, including distinguishing duplicate-language tracks (e.g., a 2nd English subtitle) and respecting explicit subtitle-off choices.
- **Instant, non-blocking track switching** — audio and subtitle changes run off the UI thread with no intrusive top tooltip pill.
- **Exact PTS buffer bar** — the timeline shows buffered RAM and disk data accurately against playback time, with a red indicator during buffering.
- **Always on Top** — pins regular playback windows (no window size cap) as well as compact viewing.
- **Animated Now Playing indicator** — live equalizer bars in the Episodes drawer mark the active episode, and duplicate episode titles matching the series name are suppressed.
- **Full playback engine** — hardware decoding (`hwdec=auto-safe`), HDR tone mapping (Reinhard, BT.2390, BT.2446a, Hable) + HDR boost, libass subtitles, up to 200% volume boost with peak limiter, 10-band equalizer, skip-intro/outro, auto-next countdown, frame stepping, picture controls, and `0.25×–4×` pitch-corrected speed.

### 🌐 Network streams and remote ZIPs

- Paste a direct HTTP(S) video, an archive or multiple ZIP parts. Valor can identify links without filename extensions.
- Play supported archive entries over HTTP range requests. Seek and switch episodes without waiting for the entire archive to download.
- Use **Find match** or **Change match** on the preview. Title and numeric ID searches show selectable results. Spelling suggestions are optional.
- Keep links on this device for later playback, or replace expired links from the recovery window. Saved episode progress stays separate from the series match.

### 📚 Library, TMDB &amp; History
- **Incremental scanning &amp; BLAKE3 fingerprinting** — add folders once; unchanged files are skipped and resume positions survive renames and moves.
- **Clean Netflix-style tabs** — browse **Movies**, **Shows**, **Videos**, and **Playlists** with sticky tab selection, deduplicated **Continue Watching**, and full-bleed hero backdrops & synopses for both local and remote/ZIP series.
- **Redesigned TMDB Search &amp; Rematch** — search with **All / Movies / TV Shows** tabs (powered by `/search/multi`), numeric ID lookup across endpoints, auto-search, and full **Show ↔ Movie rematching** for both local and remote/ZIP items.
- **History retention &amp; Trakt sync** — keeps metadata snapshots for removed files (marked **Missing** / **Temporary**), backs up sessions to local JSON, and syncs watched state with Trakt.
- **Instant FTS5 search** — SQLite full-text search across your entire library.

### 🎵 Music, Casting &amp; Valor Share
- **Music player** — dedicated view with **Tracks**, **Favourites**, **Queue**, and **Playlists**, audio formats (`FLAC`, `WAV`, `ALAC`, `MP3`, `OGG`/`Opus`, `AAC`, `M4B`), 10-band EQ presets (**Flat**, **Bass**, **Vocals**, **Bright**), cover art, credits, lyrics, and play stats.
- **Cast to TV** — DLNA, Chromecast, Roku, and AirPlay discovery (or add by IP) with Direct Play, Remux, or HLS transcoding and HDR passthrough/tone-mapping.
- **SyncPlay (Watch Together)** — synchronized rooms across connected Valor instances.
- **Valor Share server** — built-in LAN media server (HTTP `9472`, discovery `9473`) with encrypted X25519 + AEAD handshake, granular folder/credential/expiry rules, adaptive HLS/AAC streaming, and background tray hosting.
- **[Playback measurements](docs/PLAYBACK_COMPARISON.md)** cover 4K HDR fallback, 7.1 audio, Dolby Vision Profile 7 conversion and container remuxing.
- **[Automatic client detection](docs/SHARE_COMPATIBILITY.md)** keeps native Valor peer sync and serves Jellyfin, direct Plex and read-only WebDAV clients on the same address for password-protected shares.
- **External servers &amp; integrations** — Jellyfin/Emby, Plex, Valor Peers, SFTP/FTP/FTPS/SMB/WebDAV (`rclone`/mounts), TMDB/OMDB, OpenSubtitles, Trakt.tv, TheIntroDB v4 / IntroDB, Discord Rich Presence, and magnet and torrent playback via embedded `librqbit`.

## 🧭 How to Use

### 1. Download &amp; Install
- **Apple Silicon Mac** — [Download the DMG](https://github.com/harsheye/valor/releases/download/v1.3.1/Valor.dmg). Drag Valor into Applications. The app is signed locally and has not been notarized by Apple.
- **Windows x64** — [Installer](https://github.com/harsheye/valor/releases/download/v1.3.1/Valor-Setup.exe) or [portable ZIP](https://github.com/harsheye/valor/releases/download/v1.3.1/Valor-Windows-x64-Portable.zip). Quit Valor from the system tray before updating. Extract the entire portable archive before running `valor-app.exe`.
- **Optional downloads** — [Browser extension for macOS](https://github.com/harsheye/valor/releases/download/v1.3.1/Valor-Handoff.zip) and [skin starter kit](https://github.com/harsheye/valor/releases/download/v1.3.1/Valor-Skins.zip).
- Verify downloads using the `SHA256SUMS` file attached to the corresponding release.

### 2. Enable the Netflix Theme &amp; Cinema Player
1. Open **Settings → Appearance** and select the **Netflix** theme.
2. Select the **Cinema** player skin for the matching hover drawers, red timeline, and top-right utility bar.

### 3. Add local media or a server

1. Drop a folder onto **This Mac** or **This PC**. Open the card to browse its contents or press play to start the folder.
2. For a network library, open **Network → Sources**. Enter the server details or use **Scan nearby** under **Nearby devices** to find a Valor Share server.
3. Select a title to play it in Valor. Use **Network → Your server** to manage what you share.

### 4. Stream a video or a ZIP

1. Press **Ctrl+V** or **⌘V** on macOS with a link on the clipboard. You can also use **Open stream** on the Network page.
2. For multiple ZIP parts, paste one URL per line. Wait for the movie or episode preview.
3. Check the title, adjust **Remember links on this device** and choose **Play movie** or an episode. The list shows which episodes are played, in progress or unplayed.
4. If the URL expires, paste fresh links into Resume. A different direct video opens with its own playback position.

### Torrent and magnet playback
Paste a magnet or an HTTP(S) .torrent link into Network Stream, or open a local .torrent file. Choose a video from the collection. Valor also supports audio-only torrents, matching subtitle files and compatible ZIPs inside torrents. Playback depends on available peers. See [ZIP and torrent playback](docs/ZIP_AND_TORRENT_PLAYBACK.md) for seeking, storage and resume behavior.

### 5. Use the Player Controls
- **Mini-player (top-right):** Click the picture-in-picture-style minimize icon beside `?` to browse the rest of Valor while keeping live video playing in a draggable corner card. Click the card or expand icon to return to full playback.
- **Stream Stats (`?`):** Hover or click `?` beside **Zoom to fill** to inspect video quality, codec/hwdec, throughput, buffer ahead, and masked link/token expiry details. Scroll inside the panel for full details.
- **Audio &amp; Subtitles:** Hover or click the Audio/Subtitles icon in the bottom-right bar to switch tracks. For series, your choice is saved automatically and carried over to subsequent episodes.
- **Episodes:** Hover or click the Episodes icon to jump between episodes with live **Now Playing** equalizer bars.
- **Zoom to fill &amp; Cast:** Fill ultrawide/cropped screens or send playback to a discovered TV device.
- **Always on Top:** Toggle in player controls to keep windowed playback above other apps.

### 6. Fix or Change Metadata (TMDB)
1. Open a movie or series menu (`⋯`) and choose **Change TMDB ID…** (works for local files, direct streams, and remote ZIPs).
2. Switch between **All**, **Movies**, and **TV Shows** tabs to search across types — including rematching a show to a movie or vice versa.
3. Enter a title or a numeric TMDB ID directly and pick the right card to update artwork, cast, and episode details.

### 7. Tune Network Caching
Open **Settings → Playback → Network Media Handler** to:
- Drag the sliders to split rewind vs. read-ahead separately for **disk** and **RAM**.
- Adjust the retention timer (0–60 minutes) controlling how long disk cache and active ZIP RAM streams stay alive after closing the player.
- Toggle disk caching on or off for direct HTTP/HTTPS streams.

### 8. Keyboard Shortcuts
| Shortcut | Action |
|---|---|
| `Space` | Play / pause |
| `←` / `→` | Skip back / forward (default 10s, configurable) |
| `↑` / `↓` | Volume up / down |
| `M` | Mute / unmute |
| `B` / `V` | Cycle audio track / cycle subtitle track |
| `C` | Cycle picture fit |
| `K` | Bookmarks panel |
| `[` / `]` | Playback speed down / up (`0.5×–2×` in `0.25` steps) |
| `Ctrl+V` / `⌘V` | Open a link or media path from the clipboard |
| `Ctrl+O` / `Ctrl+Shift+O` | Open file / multiple files |
| `Ctrl+Q` | Queue panel |
| `F` / `F11` | Toggle fullscreen |
| `/` | Focus search |
| `Esc` | Close overlay / leave fullscreen / exit player |

## 🚀 Quick Start

### Prerequisites

| Requirement | Windows | Linux | macOS |
|---|---|---|---|
| Rust toolchain | `rustup` (stable) | `rustup` (stable) | `rustup` (stable) |
| libmpv | `download-mpv.ps1` (needs [7-Zip](https://www.7-zip.org/)) | `libmpv-dev` | `brew install mpv` |
| ffmpeg (casting/transcoding) | `download-ffmpeg.ps1` | optional on `PATH` | `brew install ffmpeg` |

### Build &amp; Run

```powershell
# Windows
git clone https://github.com/harsheye/valor.git
cd valor
powershell -ExecutionPolicy Bypass -File .\download-mpv.ps1
powershell -ExecutionPolicy Bypass -File .\download-ffmpeg.ps1  # optional
cargo run -p valor-app --release
```

```bash
# Linux (Debian/Ubuntu)
sudo apt-get install -y libmpv-dev libgl1-mesa-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev libasound2-dev
git clone https://github.com/harsheye/valor.git
cd valor
cargo run -p valor-app --release
```

```bash
# macOS
brew install mpv ffmpeg
git clone https://github.com/harsheye/valor.git
cd valor
LIBRARY_PATH="$(brew --prefix)/lib" cargo run -p valor-app --release
```

> **Windows note:** `libmpv-2.dll` must sit next to `valor-app.exe` at runtime.

### Command Line

```bash
valor-app [files-or-folders...] [--width 1920] [--height 1080] [--scale 1.5]
```

Passing paths opens them directly (forwarding to any already-running instance). `--width`/`--height` set initial window size; `--scale` overrides UI scale.

## 🧱 Architecture

The Cargo workspace contains seven crates used by the desktop application and one standalone skin model crate.

| Crate | Responsibility |
|---|---|
| `valor-app` | Binary entry point, single-instance IPC, Network Stream &amp; Source Picker, TMDB rematching, Valor Share server, Music, tray/power integration. |
| `valor-ui` | egui interface: Home/Library/History/Servers/Settings pages, JSON skin loading, theme tokens, player skin registry, Stream Stats (`?`), Mini-player chrome. |
| `valor-player` | `libmpv` playback engine, OpenGL render target, rolling HTTP disk cache, seekable remote ZIP proxy (`remote_zip.rs`), speed probing, queue. |
| `valor-library` | Incremental folder scanner, filename parser, file watcher, thumbnails, web-export importer. |
| `valor-core` | SQLite database (WAL + FTS5), History JSON backup, BLAKE3 fingerprinting, models, settings (`config.toml`). |
| `valor-cast` | LAN discovery (DLNA/Chromecast/Roku/AirPlay), probing, Direct Play/Remux/HLS transcode planning, embedded `librqbit` torrent engine and loopback range server. |
| `valor-skins` | Standalone skin manifest and token types with CSS and SVG sanitizers. The desktop app loads skins through `valor-ui`. |
| `valor-walkthrough` | First-run guided walkthrough helpers. |

**Data locations** (per-user via `directories`):

| Data | Location |
|---|---|
| Settings | OS config dir → `com.valor.Valor/config.toml` |
| Library database | OS data dir → `valor.db` (SQLite WAL mode) |
| Cache (shaders, HTTP disk cache) | OS cache dir |

## 🛠️ Development

```bash
cargo build --workspace --release
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

On macOS, pass `LIBRARY_PATH=/opt/homebrew/opt/mpv/lib` if `ld` cannot locate `libmpv`.

CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)) runs formatting, clippy, tests, and release builds on **Windows, Ubuntu, and macOS**.

## 🔧 Troubleshooting

- **`libmpv-2.dll` not found (Windows):** keep `libmpv-2.dll` beside `valor-app.exe` or re-run `download-mpv.ps1`.
- **Nothing plays on Linux:** install `libmpv-dev` (not just `mpv`) and rebuild.
- **Casting/transcoding missing tools:** run `download-ffmpeg.ps1` on Windows (or add `ffmpeg`/`ffprobe` to `PATH`); install via your package manager on macOS/Linux.
- **Black video with audio:** change hardware-decoding mode in Settings and update GPU drivers.
- **Expired ZIP link:** Valor keeps your episode identities and resume positions; paste fresh archive links in **Network Stream** to pick up where you left off.

## 📖 Documentation

- [`docs/releases/v1.3.1.md`](docs/releases/v1.3.1.md) — latest release notes.
- [`docs/REMOTE_ZIP_PLAYBACK.md`](docs/REMOTE_ZIP_PLAYBACK.md) — remote ZIP archive streaming architecture and tests.
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — toolkit decisions, database schema, HDR analysis, benchmarks.
- [`docs/SHELL_SPEC.md`](docs/SHELL_SPEC.md) — shell layout, surfaces, typography, and spacing tokens.
- [`docs/CURRENT_PLAYER_WORKFLOW.md`](docs/CURRENT_PLAYER_WORKFLOW.md) — player workflows and behaviors.
- [`docs/CONNECTED_SERVICES.md`](docs/CONNECTED_SERVICES.md) — timestamp providers and network folder setup.
- [`docs/adding-player-skin.md`](docs/adding-player-skin.md) — building custom player skins.

## 🤝 Contributing

1. Fork the repo and branch from the default branch.
2. Run `cargo fmt`, `cargo clippy -- -D warnings`, and `cargo test --workspace`.
3. Keep PRs focused and describe *why* alongside *what*.

## 📄 License

Valor is released under the **MIT License** — see [`LICENSE`](LICENSE). Bundled third-party assets retain their own licences (e.g., [`assets/shaders/LICENSE.txt`](assets/shaders/LICENSE.txt)).

---

*Valor is an independent project and is not affiliated with Netflix, YouTube, VLC/VideoLAN, Plex, Jellyfin, Trakt, TMDB, or Discord. Theme names describe their visual inspiration only.*
