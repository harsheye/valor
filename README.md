<p align="center">
  <img src="assets/valor.png" alt="Valor logo" width="120">
</p>

<h1 align="center">Valor</h1>

<p align="center">
  <strong>A fast, native Rust desktop media player and library.</strong><br>
  Designed around a sleek Netflix-inspired interface — scan your folders, stream remote videos and multi-part ZIP archives, pick up right where you left off, or cast to your TV.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Version-1.1.0-E50914" alt="Valor v1.1.0">
  <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust" alt="Rust 2021">
  <img src="https://img.shields.io/badge/UI-eframe%20%2F%20egui-blue" alt="eframe / egui">
  <img src="https://img.shields.io/badge/Video-libmpv-green" alt="libmpv">
  <img src="https://img.shields.io/badge/Platforms-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey" alt="Windows, macOS, Linux">
  <img src="https://img.shields.io/badge/License-MIT-yellow" alt="MIT License">
</p>

<p align="center">
  <a href="https://github.com/harsheye/valor/releases/tag/v1.1.0"><strong>Download v1.1.0</strong></a> ·
  <a href="docs/releases/v1.1.0.md">Release Notes</a> ·
  <a href="#-how-to-use">How to Use</a> ·
  <a href="#-quick-start">Build from Source</a>
</p>

---

Valor is a **native Rust** media player. Video is decoded by **libmpv** and rendered directly into the app's OpenGL surface with the egui interface drawn in the same frame — zero browser engine, near-zero idle CPU, and support for virtually every container and codec FFmpeg can decode.

This guide showcases the **Netflix theme** and **Cinema player** — Valor's flagship interface with flat `#141414` surfaces, `#E50914` accents, hover-animated drawers, full-bleed hero banners, and distraction-free playback controls.

## 🖼️ Screenshots

### Player
<p align="center">
  <img src="docs/screenshots/player-playback.jpg" alt="Valor Netflix Cinema Player" width="100%">
</p>

### Player Controls & Remote ZIP Streaming
<table>
  <tr>
    <td align="center" width="33%"><strong>Stream Stats (<code>?</code>)</strong></td>
    <td align="center" width="33%"><strong>Audio &amp; Subtitles</strong></td>
    <td align="center" width="34%"><strong>Remote ZIP Episode Picker</strong></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/player-stats.png" alt="Valor Stream Stats Panel"></td>
    <td><img src="docs/screenshots/player-tracks.jpg" alt="Valor Audio and Subtitles Drawer"></td>
    <td><img src="docs/screenshots/network-zip-picker.jpg" alt="Valor Remote ZIP Episode Picker"></td>
  </tr>
</table>

### Home &amp; Continue Watching
<p align="center">
  <img src="docs/screenshots/theme-netflix.png" alt="Valor Netflix Theme Home Screen" width="100%">
</p>

## ✨ Features

### ▶️ Cinema Player (Netflix Theme)
- **Top-right utility bar** — quick access to **Mini-player**, **Stream Stats (`?`)**, **Zoom to fill**, and **Cast**.
- **In-app Mini-player** — minimize playback into a draggable `336×189` floating live video overlay with play/pause, expand, close, and progress bar while browsing your library.
- **Stream Stats (`?`)** — native scrollable drawer displaying resolution, frame rate, codec & hardware decoder (`HEVC`, `H.264`, `AV1`, `VT`, `NVDEC`, etc.), audio format, file size, throughput, buffer ahead, playback speed, seek mode, and **masked URL / token / expiry** info for remote links.
- **Per-series audio & subtitle memory** — automatically remembers your chosen audio and subtitle tracks across episodes of the same series, including distinguishing duplicate-language tracks (e.g., a 2nd English subtitle) and respecting explicit subtitle-off choices.
- **Instant, non-blocking track switching** — audio and subtitle changes run off the UI thread with no intrusive top tooltip pill.
- **Exact PTS buffer bar** — the timeline shows buffered RAM and disk data accurately against playback time, with a clean red circular ring when buffering or opening media.
- **Always on Top** — pins regular playback windows (no window size cap) as well as compact viewing.
- **Animated Now Playing indicator** — live equalizer bars in the Episodes drawer mark the active episode, and duplicate episode titles matching the series name are suppressed.
- **Full playback engine** — hardware decoding (`hwdec=auto-safe`), HDR tone mapping (Reinhard, BT.2390, BT.2446a, Hable) + HDR boost, libass subtitles, up to 200% volume boost with peak limiter, 10-band equalizer, skip-intro/outro, auto-next countdown, frame stepping, picture controls, and `0.25×–4×` pitch-corrected speed.

### 🌐 Network Streams &amp; Remote ZIP Streaming
- **Stream directly from remote ZIP archives** — paste up to **16 HTTP(S) ZIP links** (or `onlinezipviewer.com` wrappers) in **Network Stream**. Valor parses ZIP and ZIP64 central directories, sorts `SxxExx` episodes across multi-part archives, and streams supported entries (stored and regular 32 KiB stored-DEFLATE layouts) with full seeking over a private loopback proxy.
- **Persistent remembered links** — links are remembered by default so remote archives survive restarts without re-pasting; resuming starts playback immediately while validating links in the background.
- **Keep-alive ZIP cache** — leaving the player back to the library keeps the active ZIP stream and its RAM page cache (up to 96 × 2 MiB pages, playhead-nearest eviction) warm until `retention_minutes` expires, another stream opens, or Valor closes.
- **Active-page-first prefetching** — serves the current playhead page before starting ahead prefetches, preventing speculative requests from stalling or popping ahead of playback.
- **Rolling disk cache for direct HTTP streams** — enabled by default (3,000 MB split between rewind and read-ahead, configurable in **Settings → Playback → Network Media Handler**).
- **Multi-link consolidation &amp; Source Picker** — playing multiple links for the same movie or show groups them under **one TMDB entry** while keeping every distinct URL. Resuming displays saved **speed, latency, and quality** stats with live background probing so you can pick the fastest or highest-quality source.

### 📚 Library, TMDB &amp; History
- **Incremental scanning &amp; BLAKE3 fingerprinting** — add folders once; unchanged files are skipped and resume positions survive renames and moves.
- **Clean Netflix-style tabs** — browse **Movies**, **Shows**, **Videos**, and **Playlists** with sticky tab selection, deduplicated **Continue Watching**, and full-bleed hero backdrops & synopses for both local and remote/ZIP series.
- **Redesigned TMDB Search &amp; Rematch** — search with **All / Movies / TV Shows** tabs (powered by `/search/multi`), numeric ID lookup across endpoints, auto-search, and full **Show ↔ Movie rematching** for both local and remote/ZIP items.
- **History retention &amp; Trakt sync** — keeps metadata snapshots for removed files (marked **Missing** / **Temporary**), backs up sessions to local JSON, and syncs watched state with Trakt.
- **Instant FTS5 search** — SQLite full-text search across your entire library.
- **Flat Netflix-style modals** — **Network Stream**, **Choose Source**, and **TMDB Search &amp; Rematch** all match the `#141414` / `#303030` / `#E50914` theme.

### 🎵 Music, Casting &amp; Valor Share
- **Music player** — dedicated view with **Tracks**, **Favourites**, **Queue**, and **Playlists**, lossless formats (`FLAC`, `WAV`, `ALAC`, `MP3`, `OGG`/`Opus`, `AAC`, `M4B`), 10-band EQ presets (**Flat**, **Bass**, **Vocals**, **Bright**), cover art, credits, lyrics, and play stats.
- **Cast to TV** — DLNA, Chromecast, Roku, and AirPlay discovery (or add by IP) with Direct Play, Remux, or HLS transcoding and HDR passthrough/tone-mapping.
- **SyncPlay (Watch Together)** — synchronized rooms across connected Valor instances.
- **Valor Share server** — built-in LAN media server (HTTP `9472`, discovery `9473`) with encrypted X25519 + AEAD handshake, granular folder/credential/expiry rules, adaptive HLS/AAC streaming, and background tray hosting.
- **[Playback measurements](docs/PLAYBACK_COMPARISON.md)** cover 4K HDR fallback, 7.1 audio, Dolby Vision Profile 7 conversion and container remuxing.
- **[Automatic client detection](docs/SHARE_COMPATIBILITY.md)** keeps native Valor peer sync and serves Jellyfin, direct Plex and read-only WebDAV clients on the same address for password-protected shares.
- **External servers &amp; integrations** — Jellyfin/Emby, Plex, Valor Peers, SFTP/FTP/FTPS/SMB/WebDAV (`rclone`/mounts), TMDB/OMDB, OpenSubtitles, Trakt.tv, TheIntroDB v4 / IntroDB, Discord Rich Presence, and magnet and torrent playback via embedded `librqbit`.

## 🧭 How to Use

### 1. Download &amp; Install
Grab the latest builds from [**Releases (v1.1.0)**](https://github.com/harsheye/valor/releases/tag/v1.1.0):
- **Apple Silicon Mac:** Open `Valor.dmg` and drag **Valor** into **Applications**. (Ad hoc signed, not notarized.)
- **Windows x64 (Installer):** Run `Valor-Setup.exe`. Choose **Install** on a fresh PC, or **Update** if Valor is already in `%LOCALAPPDATA%\Valor` (quit from the system tray first — your library, history, and settings stay intact).
- **Windows x64 (Portable):** Extract `Valor-Windows-x64-Portable.zip` and run `valor-app.exe` keeping `libmpv-2.dll` and `tools\` beside it.
- Verify downloads using the attached `SHA256SUMS`.

### 2. Enable the Netflix Theme &amp; Cinema Player
1. Open **Settings → Appearance** and select the **Netflix** theme.
2. Select the **Cinema** player skin for the matching hover drawers, red timeline, and top-right utility bar.

### 3. Add Local Media
1. Open **Library** and click **Add folder**, or drag-and-drop files/folders directly into Valor.
2. Browse **Movies**, **Shows**, **Videos**, and **Playlists** from the top tab bar.
3. Click any card to view its poster, synopsis, cast, and episode list, or click **Resume** to jump straight back into playback.

### 4. Stream Remote Videos &amp; Multi-Part ZIPs
1. Open **Network Stream** (cloud icon in the sidebar or top bar).
2. Paste a direct HTTP(S) video link, an `onlinezipviewer.com` link, or **up to 16 ZIP archive links** (one per line, or via **+ Add part**).
3. Click **Play** — for ZIP archives, pick a starting episode from the sorted list (`S01E01`, `S01E02`, etc.) showing part number, file size, resolution, and saved resume position.
4. Valor remembers your links by default and keeps your active ZIP stream cached in RAM when you return to the library (until your configured retention timer expires).
5. If you play multiple links for the same movie or show, clicking **Resume** opens the **Choose Source** picker comparing saved speed, latency, and quality across every link so you can choose the best one.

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

- [`docs/releases/v1.1.0.md`](docs/releases/v1.1.0.md) — latest release notes.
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
