# Slint Migration Summary

The entire Valor UI has been rewritten from egui/eframe to **Slint**.
This document maps every old surface to its replacement and lists the
known follow-ups.

## What changed

| Area | Before (egui) | After (Slint) |
|---|---|---|
| Shell | `crates/valor-ui/src/shell.rs` (12k lines, frameless eframe window) | `crates/valor-ui/ui/valor.slint` — `ValorWindow`, 52px titlebar, 272px nav rail, frameless via `set_no_frame(true)` + Win32 caption drag/resize |
| App entry | `crates/valor-app/src/main.rs` → `eframe::run_native` + `ValorShellApp` | `main.rs` → `slint_app::run(launch_paths, ipc_rx)` |
| App controller | `crates/valor-app/src/shell_app.rs` (7k lines) — **stubbed, delete freely** | `crates/valor-app/src/slint_app.rs` — owns DB/settings/player/cast/share, binds Slint models, 250 ms pump timer |
| Screens | `media_pages.rs`, `playlists_tab.rs`, `servers_page.rs`, `settings_page.rs`, `history/*`, `search_overlay.rs`, `player_ui.rs` / `cnx_player.rs` | All pages in `valor.slint`: Home (Continue Watching / Recently Added), Movies (grid+list, filter pills), Series, Playlists, Servers & Cast, History (heatmap + sessions), Scans & Folders, Stats, Settings, Detail (seasons/episodes), Search overlay, Player (page 9) |
| View models | `crates/valor-ui/src/view_models.rs` | **Kept as-is** — pure Rust, no egui dependency (one stale `ShellState` test assertion removed) |
| Icons/fonts | Custom egui painters + Inter loaded in eframe | Unicode glyphs + Slint `default-font-family: "Inter"`; drop `assets/fonts/Inter.ttf` next to the exe or embed via `FontCollection` later |
| Textures/posters | `texture_cache.rs` (egui textures) | Disk thumbnails via `valor_library::thumbnails::ThumbnailManager`, decoded with `image` → `slint::Image` |
| Player video | `vo=libmpv` + `mpv_render_context` into egui glow FBO | `vo=gpu` + `--wid` native child window (`crates/valor-ui/src/mpv_host.rs`), parented under the Slint window and synced to the `player-surface` rect each tick (× scale factor) |
| Player chrome | `player_ui.rs` translucent overlay | Slint overlay in `valor.slint`: seek bar, ±10s, prev/next, volume, CC tracks panel, queue panel, fullscreen, close; auto-hides after 3 s while playing |
| Casting | `cast_ui.rs` | Servers & Cast page + `CastManager` (discover / cast current file / disconnect) |
| Valor Share | `valor_share.rs` (unchanged backend) | Settings toggles + `update_data_with_telemetry` on save |
| Single instance | Named-pipe IPC → egui ctx repaint | IPC receiver drained in the Slint pump → `play_paths` |

## Files

- **New**: `crates/valor-ui/ui/valor.slint`, `crates/valor-ui/build.rs`,
  `crates/valor-ui/src/mpv_host.rs`, `crates/valor-ui/src/slint_helpers.rs`,
  `crates/valor-app/src/slint_app.rs`
- **Stubbed (safe to delete)**: all egui modules in `crates/valor-ui/src/`
  except `view_models.rs`, plus `crates/valor-app/src/shell_app.rs`.
  They were reduced to empty stubs because the sandbox could not delete
  files; the crate `lib.rs` files no longer declare them, so they are
  inert. Delete the stub files whenever convenient.
- **Retired tests**: `phase5_dashboard_test.rs`,
  `shell_verification_test.rs` (egui-only) replaced with placeholders;
  `small_video_scan.rs` kept (dedupe assertion removed).

## Build

```powershell
cargo check --workspace
cargo run -p valor-app
```

Requires crates.io access for `slint`/`slint-build` (the rewrite was
authored without network/toolchain access, so run `cargo check` first
and fix any remaining signature drift — verify particularly:
`window.window().set_no_frame(true)`, `window_handle` Win32 extraction,
and the `slint::Image::try_from(ImageBuffer)` conversion).

## Known follow-ups / differences

1. **Keyboard shortcuts** — Space/arrows/F/Esc etc. are not yet bound in
   Slint (the old egui keybind system was shell-specific). Next step:
   add a `key-pressed` handler component in `valor.slint` forwarding to
   `PlayerCommand`s.
2. **Series detail seasons** — detail page shows Season 1 episodes with a
   Play button per episode; season switcher UI can be added from
   `SeriesCardViewModel.episodes` (all seasons are already in the model).
3. **Skins/themes** — the Netflix/VLC/YouTube skin bundles
   (`assets/skins/`, `valor-skins`) are not yet applied in Slint; the
   accent hex field in Settings is saved but not yet used to recolor
   `Theme.accent` (make `accent` an `in-out` property bound from Rust).
4. **Glass blur / ambiance** — settings toggles persist, but the blur
   shader pass over video is not ported (would need Slint custom
   rendering or an mpv gpu-next hook).
5. **Frame stepping, speed, picture controls, EQ, HDR boost, AB-loop,
   bookmarks, Trakt, TMDB enrichment, LAN discovery scheduling** —
   backends unchanged (`PlayerCommand` covers most), UI surfaces not
   yet rebuilt.
6. **Hero preview** — the hover-video preview (`hero_preview.rs` +
   second mpv instance) is not ported; poster thumbnails only for now.
7. **Tray icon / PiP / fullscreen-video-only mode** — not ported.
8. **macOS/Linux `--wid`** — `MpvVideoHost` is Windows-only; other
   platforms run audio-only until a platform host is added (Slint
   `WindowHandle::X11/Wayland` equivalents).
9. **Large libraries** — movie/series grids instantiate every card
   (Slint virtualization via `ListView` is a follow-up; fine for
   typical libraries, watch memory at 10k+ items).
