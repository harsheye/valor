# VLC theme feature tracker

Status describes the implementation in Valor. EXISTS means a control reaches an existing action. PARTIAL means some behavior, states, or reference layouts remain outstanding. MISSING means the requested feature has no usable implementation.

## Screens

| Screen | Status | Current coverage and remaining work |
|---|---|---|
| Player and top actions | EXISTS | VLC cone logo, `...` menu (Open File(s)/Folder/Network/Disc/Capture/Convert/Recent + 8 classic submenus + Keyboard Shortcuts/Customize/Settings/About), sidebar toggle, Videos library pill, centered media title, and window controls. |
| Bottom controls and panels | EXISTS | Single-row (`Prev`/`Play`/`Next`, flanking timestamps, visible recessed seekbar with audio waveform bars, subtitle cue timeline markers, pill thumb + chapter/bookmark ticks, tapered wedge volume 0–200%, Effects, Subtitles, Settings, Queue/Lists, Fullscreen, chevron) and 2-row Figma customized bar (full-width Row 1 seekbar, Row 2 left custom slots capped at 8 + centered transport + right cluster). Right panel (`Queue` with inline Library picker, Clear, Save Playlist, move/remove rows; `Bookmarks`; `Chapters`) and Quick Effects popover (`Playback` with waveform, subtitle timeline, and reverse playback toggles; `Video` with Essential/Deband Range/Film Grain/Edge Crop/Color Filters; `Audio` with Output Device + custom track dropdown + Preamp + EQ curve sparklines; `Subtitles` with custom track dropdown + axis labels) implemented. |
| Sidebar | PARTIAL | Left slim icon rail (`Home`, `Videos`, `Music`, `Network`, `Playlists`, `Recent`, `+`) + collapsible drawer with search, playlist creation/deletion, add current playing item (`+`), `+Q`/`+P` quick queue/playlist buttons, and tag-grouped `Music` (`Songs`, `Albums`, `Artists`, `Genres` with drill-down breadcrumbs). Per-item cover thumbnails in drawer remain open. |
| Mini player | PARTIAL | `View → Mini player` opens in-app floating playback with exported VLC icons, resize handles, and VLC accent progress bar. Five reference mini-player variants remain to be visually compared. |
| General | PARTIAL | Figma two-column Global Settings layout: Dark/Light/System appearance selector, 9 persisted accent swatches, confirmation & auto-update toggles, and Welcome Tour launcher. Interface language selector and diagnostic log controls remain disabled (not implemented in engine). |
| Interface | PARTIAL | Always on top, show file in title, reduce motion, start-in-compact, current compact/advanced toolbar, fullscreen controls toggle, status overlay, audio meter, and Customize Player launcher. Custom external `.vlt` skin loader and window auto-resize remain open. |
| Privacy | PARTIAL | Save recently played, remember playback position, Clear history button, fetch metadata/art, Discord RPC, and Trakt toggles. History exclusion patterns and Last.fm scrobbling remain disabled. |
| Controls | PARTIAL | Searchable & filterable Keyboard Shortcuts modal, short skip duration, system media controls toggle. Per-action hotkey remapping and web remote control remain open. |
| Playback | EXISTS | Resume playback, default speed slider, auto-next, intro/outro skip, shuffle, repeat mode, and timeline hover preview. |
| Video | EXISTS | Hue/Brightness/Contrast/Saturation/Gamma/Sharpen/Deband/Deband Range/Film Grain sliders + reset, aspect ratio, ratio crop, independent Top/Bottom/Left/Right pixel Edge Crop, live Color Filters (`Negate`, `Posterize`, `Cartoon`, `Sepia`, `Color Extraction` + RGB tint/threshold via `ffmpeg` lavfi), snapshot, and viewing options. `Gradient` overlay remains disabled. |
| Audio | EXISTS | Output Device selector (`audio_devices`), Current track, preferred language, volume slider, delay slider, Equalizer toggle + 11 presets + Preamp (-12..+12 dB) + 10-band vertical EQ sliders, plus interactive Compressor, Spatializer, and Stereo Widener DSP drawers. |
| Subtitles | PARTIAL | Current track, preferred language, OpenSubtitles auto-download, delay slider, text size, position, bold, background box, text color, and add subtitle file. Subtitle speed, duration factor, and outline color remain disabled pending mpv property wiring. |
| Library | PARTIAL | Add media folder, rescan library folders, fetch metadata/artwork toggle. In-modal folder list management remains open. |
| Network | PARTIAL | Disk cache toggle and size slider (64–3000 MB). HTTP proxy configuration remains disabled. |
| Performance | PARTIAL | Hardware-accelerated decoding selector (`auto-safe`, `auto`, `no`). Manual decoder thread count and plugin rescan remain disabled. |
| Recording | PARTIAL | Stream recording start/stop and Cast renderer picker. Encoding presets and save-folder override remain open. |
| Extensions | MISSING | Page displays honest placeholder notice; extension discovery, installation, and scripting require a runtime implementation. |

## Features and suggested build order

| Order | Feature | Status | What remains | Main files under crates |
|---|---|---|---|---|
| 1 | Player layout, sidebar, mini-player variants | PARTIAL | Single-row player bar, icon rail + drawer, 3-tab Queue/Bookmarks/Chapters panel, and 4-tab Quick Effects popover built. Compare live rendered frames against reference PNGs at desktop/narrow widths | valor-ui/src/skins/vlc/bar.rs, panels.rs, mod.rs, valor-app/src/shell_app.rs |
| 2 | Accent colors | EXISTS | Nine persisted player accents applied across player bar, controls, sliders, toggles, settings, and VLC shell navigation/sidebar | valor-core/src/settings.rs, valor-ui/src/skins/vlc/data.rs, tokens.rs, shell/vlc.rs |
| 2 | Light theme | EXISTS | `VlcPalette::resolve` defines Dark, Light, and System contrast tokens across player chrome, menus, modals, Global Settings, and VLC settings pages | valor-ui/src/skins/vlc/tokens.rs, shell/vlc.rs, settings_page.rs |
| 3 | Control customization | EXISTS | Customize Player grid modal capped at 8 slots with active reorder strip (`‹` / `›` / remove), `Reset`, `Clear all`, and persisted `vlc_custom_controls`. Drag-and-drop reordering remains optional. |
| 3 | Settings | PARTIAL | All 13 Figma pages styled with sidebar search, grouped section cards matching Valor sizing/spacing, ON/OFF pills, custom sliders, and segmented controls. Engine-backed missing controls marked disabled | valor-ui/src/skins/vlc/panels.rs, settings_page.rs |
| 4 | Audio equalizer | EXISTS | Ten bands (32 Hz–16 kHz) with 11 presets, independent Preamp (-12..+12 dB), and vertical sliders in Audio Defaults and Quick Panel. | valor-ui/src/skins/vlc/panels.rs, valor-player/src/audio_graph.rs, valor-player/src/service.rs |
| 4 | Adjustable compressor | EXISTS | Expandable drawer with live enable toggle, RMS/Peak detection, Attack, Release, Threshold, Ratio, Knee radius, and Makeup gain wired via `acompressor` lavfi filter. | valor-player/src/audio_graph.rs, valor-player/src/service.rs, valor-ui/src/skins/vlc/panels.rs |
| 4 | Spatializer and stereo widener | EXISTS | Expandable drawers with live enable toggles and interactive parameters wired via `aecho`+`crossfeed` and `stereowiden` lavfi filters. | valor-player/src/audio_graph.rs, valor-player/src/service.rs, valor-ui/src/skins/vlc/panels.rs |
| 5 | Video essentials, crop, colors | EXISTS | Hue/Brightness/Contrast/Saturation/Gamma/Sharpness/Deband/Deband Range/Film Grain, aspect crop, pixel Edge Crop (`Top`/`Bottom`/`Left`/`Right`), and Color Filters (`Negate`, `Posterize`, `Cartoon`, `Sepia`, `Color Extraction` + RGB/threshold) wired via `ffmpeg` lavfi and `deband-range` | valor-ui/src/skins/vlc/mod.rs, panels.rs, valor-player/src/audio_graph.rs, service.rs |
| 5 | Subtitle controls | PARTIAL | Track, language, delay, scale, position, bold, background box, and color work; duration factor, speed, and outline color remain disabled | valor-ui/src/skins/vlc/panels.rs, valor-player/src/service.rs |
| 6 | Onboarding | EXISTS | 3-step VLC Welcome Tour modal (Folder -> Dark/Light/System & Accent -> Shortcuts) accessible from Help menu and General settings | valor-ui/src/skins/vlc/menus.rs, panels.rs |
| 6 | Right-click menus | EXISTS | Figma right-click context menu with accented icons, shortcuts, and submenus (`Playback`, `Video`, `Audio`, `Subtitle`, `More Settings`, `Playlist`, `Open Media`, `Quit VLC`) | valor-ui/src/skins/vlc/bar.rs, menus.rs |
| — | Play controls, seek, volume to 200%, shuffle, repeat, speed | EXISTS | Tapered wedge volume meter, pill playhead, remaining/total time toggle, and speed selector | valor-ui/src/skins/vlc/bar.rs, menus.rs, valor-ui/src/player_controller.rs |
| — | Chapters, bookmarks | EXISTS | Dedicated Bookmarks and Chapters tabs in right panel plus Bookmarks modal | valor-ui/src/skins/vlc/panels.rs, menus.rs |
| — | Queue editing and playlists | EXISTS | Queue tab with item count/total duration, jump, move up/down, remove, and New Playlist modal | valor-ui/src/skins/vlc/panels.rs, menus.rs, playlists_tab.rs, valor-app/src/shell_app.rs |
| — | Library sorting, views and search | EXISTS | Home, Movies, Series, Videos, Playlists, History, Search, and Folders views | valor-ui/src/shell/vlc.rs, search_overlay.rs |
| — | Network streams, snapshot and record | EXISTS | Figma Open Network Stream modal (multi-URL + optional playlist name), snapshot, and recording | valor-ui/src/skins/vlc/menus.rs, valor-app/src/shell_app.rs |
| — | Fullscreen, hidden UI and keyboard shortcuts | EXISTS | `Ctrl + \` toggles UI chrome, `Escape` restores, plus `Ctrl + P` (Settings), `Ctrl + Q` (Quit), `E`, `V`, `C`, `L`, `I`, `F`, `Space` | valor-ui/src/skins/vlc/mod.rs, bar.rs |

## Reference and verification scope

Design references come from the supplied 25-PNG archive and the 103-page Figma PDF export (`VLC Redesign (Community).pdf`), including all 13 Global Settings pages, Welcome onboarding, Customize Player, Keyboard Shortcuts, Open Network Stream, New Playlist, Quick Settings popover, Queue/Bookmarks/Chapters tabs, and right-click/top-left menus. The SVG component sheet from Figma node 42:356 (`valor-ui/assets/vlc-icons.svg`) now exposes 79 mapped icons normalized for dark and light theme tinting.

Headless egui tests verify icon rendering, all 8 header submenus, toolbar quick panel & right panel tabs, Global Settings navigation & Light theme switching, Customize Player persistence, Welcome tour navigation, sidebar filtering, and hidden UI restoration. Live video playback and visual frame review remain separate runtime checks.
