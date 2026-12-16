<p align="center">
  <img src="assets/valor.png" alt="Valor logo" width="120">
</p>

<h1 align="center">Valor</h1>

<p align="center">
  <strong>A fast, native Rust desktop media player and library.</strong><br>
  Scan your folders, pick up right where you left off, and play anything —<br>
  locally, over your home network, or on your TV.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust" alt="Rust 2021">
  <img src="https://img.shields.io/badge/UI-eframe%20%2F%20egui-blue" alt="eframe / egui">
  <img src="https://img.shields.io/badge/Video-libmpv-green" alt="libmpv">
  <img src="https://img.shields.io/badge/Platforms-Windows%20%7C%20Linux%20%7C%20macOS-lightgrey" alt="Windows, Linux, macOS">
  <img src="https://img.shields.io/badge/License-MIT-yellow" alt="MIT License">
</p>

---

Valor is a **100% native Rust** media player — no Electron, no Tauri, no WebView, no HTML/CSS/JS runtime. Video is decoded by **libmpv** and rendered straight into the application's own OpenGL context, with the egui interface drawn on top in the same frame. The result is a media library that feels instant, idles at near-zero CPU, and plays virtually every container and codec FFmpeg supports.

> **Status:** Valor is in active development (v1.0.0). Expect rough edges, and contributions and bug reports are very welcome.

## 🖼️ Screenshots

<table>
  <tr>
    <td align="center"><strong>Default Theme</strong></td>
    <td align="center"><strong>Netflix Theme</strong></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/theme-default.png" alt="Valor Default Theme"></td>
    <td><img src="docs/screenshots/theme-netflix.png" alt="Valor Netflix Theme"></td>
  </tr>
</table>

## ✨ Features

### 📚 Library & metadata
- **Folder scanning** — add folders once; Valor scans them incrementally (unchanged files are skipped entirely), watches them for changes, and keeps your library up to date automatically.
- **Smart filename parsing** — titles, seasons/episodes, release groups, and codecs are extracted from real-world file and folder names.
- **BLAKE3 fingerprinting** — each file is identified by a content fingerprint (file size + head/middle/tail samples), so resume positions and metadata survive renames and moves.
- **Instant search** — the library is indexed in SQLite with FTS5 full-text search for millisecond lookups across your whole collection.
- **Posters & thumbnails** — generated locally with a headless libmpv worker pool. No external `ffmpeg`/`ffprobe` needed for scanning.
- **History & stats** — continue-watching shelves, a watch-history heatmap, per-file playback positions, bookmarks (Intro / Outro / scenes), and collections/playlists.

### ▶️ Player
- **Hardware decoding** (`hwdec=auto-safe`) with HDR tone mapping (Reinhard, BT.2390, BT.2446a, Hable, and more) and an HDR-boost mode for SDR displays.
- **Everything mpv can play** — MKV, MP4, AVI, MOV, WebM, TS/M2TS, ISO, and many more containers, with libass subtitle rendering.
- **Queue, chapters, and tracks** — shuffle/repeat, chapter navigation, and audio/subtitle track selection with per-series language preferences that carry across episodes.
- **Audio done properly** — up to 200% volume boost through a peak limiter (no clipping), a 10-band equalizer, audio-device selection, and audio/subtitle delay offsets.
- **Picture controls** — brightness, contrast, sharpness, vibrance, hue, deband, crop, aspect/rotation/flip, and zoom-to-fill.
- **Skip-intro/outro**, auto-next countdown, resume prompt, frame stepping, and 0.25×–4× pitch-corrected speed.
- **Magnet links** — paste a `magnet:` link and stream it in-player via a local aria2 daemon (optional dependency, fails gracefully if absent).
- **Single-instance behaviour** — launching Valor again (or opening a file with it) forwards playback to the running instance instead of opening a second window. Files can also be opened by drag-and-drop.

### 🎵 Music player
- **Dedicated Music view** — browse local audio files and remote Valor Share music tracks across **Tracks**, **Favourites**, **Queue**, and **Playlists** tabs.
- **Lossless & compressed formats** — plays `MP3`, `FLAC`, `WAV`, `OGG` / `Opus`, `M4A` / `ALAC`, `AAC`, and `M4B` on a dedicated `libmpv` audio pipeline (with optional `AAC` transcoding for remote server tracks).
- **10-band equalizer & presets** — switch between **Flat**, **Bass**, **Vocals**, and **Bright**, or dial in custom band gains (`-12 dB` to `+12 dB`) saved persistently.
- **Artwork, credits, lyrics & stats** — automatic cover-art loading, track credits and lyrics lookup, favourites, custom playlists, repeat/shuffle controls, and play-count / listening-time tracking.

### 📺 Casting & sharing
- **Cast to your TV** — discover DLNA, Chromecast, Roku and AirPlay devices on your LAN, or add a device manually by IP.
- **Direct Play, Remux, or HLS transcode** — Valor probes the source and the target and picks the cheapest route that works. HDR is passed through untouched to HDR-capable screens and tone-mapped to SDR only when the target needs it.
- **SyncPlay (Watch Together)** — create rooms and send peer invites to keep playback synchronized across connected Valor instances.

### 🗄️ Valor Share server & integrations
- **Built-in Valor Share media server** — host your local library over your LAN (default HTTP port `9472`, UDP multicast/broadcast discovery on port `9473`) with an X25519/ECDH + AEAD encrypted handshake and token authentication.
- **Granular access rules** — share your whole library or individual folders with optional username/password credentials, expiry windows, and one-play-only links.
- **Adaptive server streaming** — serves Direct Play HTTP byte-range streams or cached multi-quality **HLS** transcodes (with automatic hardware-to-`libx264` fallback), plus `AAC` audio streaming.
- **Background tray hosting** — enable *Run in background* (and optional *Launch at login*) so Valor Share stays online in the system tray / menu bar even after closing the window.
- **External servers & mounts** — connect **Jellyfin / Emby**, **Plex**, other **Valor Peers** on the LAN, or remote **SFTP / FTP / FTPS / SMB / WebDAV** folders via existing mounts or configured `rclone` profiles. See the [remote playback optimization plan](docs/REMOTE_PLAYBACK_PLAN.md).
- **Optional metadata & services** — **TMDB** (and **OMDB**) for posters and series info, **OpenSubtitles** hash-matched subtitles, **Trakt.tv** scrobbling/ratings sync, **TheIntroDB v4 / IntroDB** skip timestamps (see [timestamp and network folder setup](docs/CONNECTED_SERVICES.md)), and **Discord Rich Presence**.

### 🎨 Skins & themes
- **Player skins** — switch the whole player chrome between **Default**, **Cinema** (streaming-style), and **VLC Classic** without interrupting playback; a broken skin safely falls back to the default.
- **Window themes & skin bundles** — token-based themes (JSON) you can install or author yourself, including the bundled Netflix-, YouTube-, and VLC-inspired packs in [`assets/skins/`](assets/skins/).
- Deep appearance settings: accent colour, icon packs, animation speed, reduced motion, interface brightness, and text scaling.

## 🚀 Quick start

### Prerequisites

| Requirement | Windows | Linux | macOS |
|---|---|---|---|
| Rust toolchain | `rustup` (stable) | `rustup` (stable) | `rustup` (stable) |
| libmpv | run `download-mpv.ps1` (needs [7-Zip](https://www.7-zip.org/)) | `libmpv-dev` (see below) | `brew install mpv` |
| ffmpeg (for casting/transcoding) | optional, add to `PATH` | optional | `brew install ffmpeg` |

### Build & run

```powershell
# Windows — fetch libmpv into .\libmpv first
git clone https://github.com/harsheye/valor.git
cd valor
powershell -ExecutionPolicy Bypass -File .\download-mpv.ps1
powershell -ExecutionPolicy Bypass -File .\download-ffmpeg.ps1  # optional for casting and Valor Share transcoding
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
cargo run -p valor-app --release
```

On Linux/macOS you can also run `./download-mpv.sh` to install libmpv via your package manager.

> **Windows note:** `libmpv-2.dll` must sit next to `valor-app.exe` at runtime. The debug build step in CI copies it for you; for a manual release build, copy it from `libmpv\` (or `target\release\`) next to the `.exe` you run.

### First run

1. Launch Valor and **add your media folders** (Library → add folder, or drag-and-drop files/folders onto the window).
2. Valor scans in the background — your library fills in as files are fingerprinted and indexed. A 20,000-file library scans cold at roughly 1,000 files/sec and re-scans (unchanged) in under a second on a typical SSD.
3. Click anything to play. Positions, history, and bookmarks are saved automatically.
4. Optional: open **Settings** to add a TMDB token for posters/metadata, connect Jellyfin/Plex, sign in to Trakt, or enable Valor Share.

### Command line

```bash
valor-app [files-or-folders...] [--width 1920] [--height 1080] [--scale 1.5]
```

Paths passed on the command line are opened (and forwarded to the already-running instance, if any). `--width`/`--height` set the initial window size; `--scale` overrides the UI scaling factor.

### Keyboard shortcuts

| Shortcut | Action |
|---|---|
| `Space` (`K` = bookmarks panel) | Play / pause |
| `←` / `→` | Skip back / forward (default 10s, configurable) |
| `↑` / `↓` | Volume up / down |
| `M` / `B` / `V` / `C` | Mute · cycle audio track · cycle subtitle track · cycle picture fit |
| `Ctrl+O` | Open file (`Ctrl+Shift+O` for multiple files) |
| `F` / `F11` | Fullscreen |
| `[` / `]` | Playback speed down / up (0.5×–2× in 0.25 steps) |
| `Ctrl+Q` | Queue panel |
| `/` | Focus search |
| `Esc` | Close overlay / leave fullscreen / exit player |

## 🧱 Architecture

Valor is a Cargo workspace of seven crates:

| Crate | Responsibility |
|---|---|
| `valor-app` | The binary: window setup, single-instance IPC, file associations, background workers, Valor Share server, tray/power integration. |
| `valor-ui` | All egui interface code: shell, Home/Library/History/Servers/Settings pages, player skins, design tokens. |
| `valor-player` | libmpv playback engine: command/event queue, `mpv_render_context` rendering into the egui/OpenGL surface, audio graph, queue. |
| `valor-library` | Folder scanning (incremental, cancellable), filename parsing, file watching, thumbnails, web-export importer. |
| `valor-core` | SQLite database (WAL + FTS5), BLAKE3 fingerprinting, models, settings (`config.toml`). |
| `valor-cast` | LAN device discovery (DLNA/Chromecast/Roku/AirPlay/Web), source probing, transcode planning (DirectPlay/Remux/HLS), torrent streaming via aria2. |
| `valor-skins` | Skin token model, bundle loading, and sanitisation for installable JSON themes. |

**How rendering works:** libmpv renders video frames directly into an OpenGL framebuffer inside the same window that egui draws to — there is no video-element, IPC, or frame copy in between. The UI sleeps when idle (≈0.05% CPU while paused), waking only for input or mpv events.

**Database & config** (per-user, via the `directories` crate):

| Data | Location |
|---|---|
| Settings | OS config dir → `com.valor.Valor/config.toml` |
| Library database | OS data dir → `valor.db` (SQLite, WAL mode) |
| Cache (mpv shaders, etc.) | OS cache dir |

## 🛠️ Development

```bash
cargo build --workspace --release   # build everything
cargo test --workspace              # unit + integration tests
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)) runs formatting, clippy with warnings denied, the full test suite, and a release build on **Windows, Ubuntu, and macOS** for every push and pull request.

Guidelines for contributors:

- Keep platform-specific code behind `#[cfg(windows)]` / `#[cfg(unix)]` — the workspace builds on all three OSes.
- A skin that panics must not take the player down: `SkinHost` falls back to the default skin automatically, so feel free to experiment.
- New to the codebase? Start with [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) (design decisions, schema, benchmarks) and [`docs/adding-player-skin.md`](docs/adding-player-skin.md).

## 🔧 Troubleshooting

- **`libmpv-2.dll` not found (Windows):** copy `libmpv\libmpv-2.dll` next to `valor-app.exe`, or re-run `download-mpv.ps1`.
- **`7z.exe` required:** the Windows libmpv fetch script extracts a `.7z` archive — install 7-Zip and make sure it's on your `PATH` (or at `C:\Program Files\7-Zip\7z.exe`).
- **Nothing plays on Linux:** make sure the `libmpv-dev` package (not just the `mpv` player) is installed, then rebuild.
- **Casting and transcoding** use `ffmpeg` and `ffprobe`. On Windows x64, `download-ffmpeg.ps1` verifies the archive checksum and installs both in `target\debug\tools` and `target\release\tools`. Restart Valor after installation. On other systems install both tools on your `PATH`. Magnet streaming also uses `aria2c`.
- **NVENC API 13.0 on Windows** can use the pinned FFmpeg 8.1.1 compatibility build. Run `.\download-ffmpeg.ps1 -Nvenc13` and add `-Force` only when replacing existing local tools. Use `.\download-ffmpeg.ps1 -Force` to return to the default build.
- **Black video but audio works:** try a different hardware-decoding mode in Settings, and update your GPU drivers.

## 📖 Documentation

- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — toolkit decision record, database schema, HDR analysis, scanner benchmarks.
- [`docs/SHELL_SPEC.md`](docs/SHELL_SPEC.md) — shell layout, surfaces, typography, and spacing tokens.
- [`docs/CURRENT_PLAYER_WORKFLOW.md`](docs/CURRENT_PLAYER_WORKFLOW.md) — current player behaviour and flows.
- [`docs/adding-player-skin.md`](docs/adding-player-skin.md) — how to build and register a new player skin.

## 🤝 Contributing

Issues and pull requests are welcome! Please:

1. Fork the repo and branch from the default branch.
2. Run `cargo fmt`, `cargo clippy -- -D warnings`, and `cargo test --workspace` before submitting — CI enforces all three on Windows, Linux, and macOS.
3. Keep changes focused, and describe *why* in your PR, not just *what*.

## 📄 License

Valor is released under the **MIT License** — see the `license` field in [`Cargo.toml`](Cargo.toml). Bundled third-party assets keep their own licences (see e.g. [`assets/shaders/LICENSE.txt`](assets/shaders/LICENSE.txt)).

---

*Valor is an independent project and is not affiliated with Netflix, YouTube, VLC/VideoLAN, Plex, Jellyfin, Trakt, TMDB, or Discord. Bundled skin names describe their visual inspiration only.*
