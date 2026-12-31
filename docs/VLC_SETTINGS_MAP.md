# VLC settings in Valor

This inventory covers the 182 added rows rendered through `setting_row_spec`. Existing Valor controls such as **Clear watch history** use the separate search terms in [settings_page.rs](../crates/valor-ui/src/settings_page.rs). Clear history opens General → Privacy and still requires confirmation.

The [search index](../crates/valor-ui/src/skins/vlc/catalog.rs) links each added label to a global category and, where rendered, a player page. The VLC column lists related options inspected in [VideoLAN’s core configuration](https://github.com/videolan/vlc/blob/master/src/libvlc-module.c) and [image adjustment filter](https://github.com/videolan/vlc/blob/master/modules/video_filter/adjust.c). These are reference points. Units and available modes differ in libmpv. A dash means no verified upstream match. For example, time-shift granularity controls chunk size and cannot directly limit total storage.

**180 of 182 rows have bindings.** Certificate verification is fixed on and additional command line options are skipped. File indicates the player modal only. Global indicates defaults. Short skip is shared. The HTTPS remote is off by default.

## Disc menus and subtitle shadows

On macOS, install the signed VideoLAN VLC 3 application at `/Applications/VLC.app`. Valor loads its engine in process for **Open Disc** in the VLC skin. Select English or System language before opening a mounted DVD or Blu-ray directory or a local ISO. The disc determines which languages and menus are available. Use the arrow keys and Return to navigate, M for the menu, Space to pause and Escape to close. Normal video playback continues through libmpv.

For directional shadows in normal playback, enable Shadow, use a transparent subtitle background and select Ignore styling in ASS and SSA subtitles. Angles run clockwise from right. The default 45° uses mpv’s native diagonal shadow. Other angles use an ASS overlay for plain text cues up to 16 KiB. Bitmap subtitles retain their original appearance.

## Authenticated HTTPS proxies on macOS

In Keychain Access create a generic password named `Valor HTTPS Proxy`. Set its account to the exact proxy URL including port, such as `https://proxy.example:443`. Enter the username and password separated by a colon in the password field. Change or delete the item in Keychain Access. In Valor Network settings enter only the same proxy URL and press Enter.

The next direct HTTPS media file uses Basic authentication inside a verified TLS connection to the proxy. The media server also needs a trusted certificate. Missing credentials, redirects and failed verification stop the request. Use a direct file URL, as the local relay does not proxy playlist segments. Restart playback after changing credentials.

## VLC settings language packs

English and Spanish cover the catalog row labels and search. Other interface text remains in English. To install a trusted translation, open the configuration folder, create a `languages` subfolder and place a file such as `fr.json` containing `{"Brightness":"Luminosité"}` there. Use the English catalog labels as keys. Rescan under Performance, then select the language under General. Remove the file and rescan to unload it. Startup discovery is opt-in under Integrations.

Only local JSON dictionaries are supported. Scripts and native code are never loaded. Use 2–32 ASCII letters or hyphens for the filename stem, up to 64 KiB per file and 16 external packs. Missing labels fall back to English.

## Last.fm setup on macOS

1. [Register a Last.fm API account](https://www.last.fm/api/account/create) for Valor with the callback URL `http://127.0.0.1:47653/lastfm/`. Valor uses [Web Auth](https://www.last.fm/api/webauth) and adds a random state parameter for each sign-in. The callback listens only on this computer for up to five minutes.
2. In Keychain Access, create two password items in the login keychain. Set the item name to `Valor Last.fm` for both. Use account `api-key` with the API key as its password and account `shared-secret` with the application secret as its password. Keep the credentials out of source code, shell history and Valor settings.
3. In VLC settings, search for **Last.fm browser authorization**. Choose **Connect**, approve Valor in the browser and verify the displayed username. Turn on **Submit played tracks to Last.fm** separately. Valor stores the returned session under the Keychain account `session`.
4. The music player sends tagged artist, title and start time over HTTPS once the [listening threshold](https://www.last.fm/api/scrobbling) is reached. Tracks must be longer than 30 seconds. Listen for half the duration or four minutes, whichever comes first. Excluded paths, missing tags and seeks do not count. Failed submissions are reported in settings and are not stored for offline replay.
5. **Disconnect** stops submissions and removes the local session. To revoke authorization at Last.fm, use [Connected applications](https://www.last.fm/settings/applications). The two application credentials remain in Keychain Access until you remove them.

## How changes reach playback

1. [Global settings](../crates/valor-ui/src/settings_page/vlc.rs) seed controls from typed settings. A change sets the existing pending-save flag. [File profiles](../crates/valor-app/src/shell_app/file_preferences.rs) load by hashed identity and inherit defaults when created. Missing seek overrides follow the global value.
2. [Player settings](../crates/valor-ui/src/skins/vlc/menus.rs) read the current file state, compare edited values, and dispatch only the changed commands for the active playback token. Picture and audio edits preserve unrelated filter parameters. [The timeline](../crates/valor-ui/src/skins/vlc/slider_bar.rs) rejects nonfinite targets and preserves exact positioning for constrained windows.
3. [The player service](../crates/valor-player/src/service.rs) handles commands through libmpv. File changes use the existing debounced SQLite save path. Session-only fields, including passwords, are excluded from this profile.


## [render_global_content](../crates/valor-ui/src/skins/vlc/settings.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Interface language | — | Global and player VLC settings labels and search |
| Developer mode | — | Add playback token, state and decoder to the player status overlay. |
| Save a log | — | Opt-in local diagnostics, capped at 5 MiB per file. Records timestamps, severity, module, line and numeric playback IDs only. |
| Log file | — | Use a new absolute .log, .txt or .html file, or default to the config folder. Existing names receive a numeric suffix. |
| Log details | `verbose` | Errors, warnings, info or debug threshold for file events. |
| Show minor warnings | — | Show player warning locations at most once every five seconds. |
| Additional command line options | — | Skipped to avoid unrestricted engine arguments |
| Log format | — | Plain text or escaped HTML. |
| Collect playback statistics | — | Global and player · sample decoder drops, packet bitrates and decoder buffer in memory. Disabling clears samples and keeps transfer controls available. |
| Open configurations folder | — | Open the parent directory of Valor’s config.toml in the system file manager |
| Reset all settings | — | Both panels open the global confirmation. Confirming restores Valor defaults, including credentials, servers and sharing rules. Per-file overrides are retained. |
| Write to the system log | — | Unix syslog with the same restricted event fields. |
| Include debug messages in the system log | — | Allow debug-level events in Unix syslog. |
| System log identity | — | Validated application tag prefix, default Valor. |
| System log facility | — | User, Daemon or Local0 on Unix. |

## [render_interface_content](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Use a custom skin | — | Toggle imported palette overrides for VLC Home and player without changing the layout. |
| Skin file | — | Import supported opaque colors from a Valor JSON skin up to 256 KiB. Saves colors locally. Archive and icon imports are unsupported here. |
| Auto-hide the controls | — | Global and file · fullscreen only, always or never |
| Hide after | — | Global and file · 0–10 seconds |
| Show a system tray icon | — | Valor tray independent of sharing |
| Start minimized to the tray | — | Hide on first frame only with working tray and no active media |
| Show a popup when the track changes | — | Non-activating desktop notification on music and video transitions. Minimized, always or never. |
| Popup duration | — | Half-second steps up to ten seconds. Zero suppresses notifications. |
| Show the playlist as a tree | `playlist-tree` | Player queue · collapsible local folders, up to four levels. Drag and playback use the original queue indices. |
| Window opacity | — | macOS · apply 10–100% to the main window. PiP uses full opacity. |
| Pause video when window is minimized | — | Pause on minimize transition outside PiP |
| Bring VLC to the front when playback starts | — | Focus once per token, respecting minimized windows |
| Show cover art in the window when playing audio | — | Show or hide the current cover in the music transport and Now Playing card. |
| Show the file browser inside the open dialog | — | Controls the Browse button in Disc, Convert and Stream dialogs. |
| Allow the app icon to change | — | Global, opt-in play and pause badges on the macOS Dock icon for VLC video and music playback |
| Fullscreen controls opacity | — | Fullscreen toolbar alpha, 10–100% |
| Fullscreen controls sensitivity | — | Motion threshold and top-edge distance |

## [render_privacy_content](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Never remember items matching | — | Exclude path fragments or * patterns from new local watch sessions, play counts, watch time and skips. Separate rules with semicolons. Resume data, library indexing, saved links, per-file preferences and Trakt remain independent. |
| Submit played tracks to Last.fm | — | Global, opt-in scrobbling in the music player on macOS |
| Last.fm username | — | Read-only account name from the authorized session |
| Last.fm browser authorization | — | Replaces the password field with Connect, Cancel and Disconnect |
| Last.fm submission URL | — | Read-only official HTTPS endpoint, redirects disabled |

## [render_controls_content](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Reset all shortcuts | — | Clear shared custom shortcut bindings |
| Very short skip | `extrashort-jump-size` | Global and file · Shift + Left/Right |
| Short skip | `short-jump-size` | Global and player · skip_secs, 1–3600 seconds |
| Medium skip | `medium-jump-size` | Global and file · Command/Ctrl + Left/Right |
| Long skip | `long-jump-size` | Global and file · Command/Ctrl + Shift + Left/Right |
| Single click on the video | `mouse-pause-policy` | Global and file · pause toggle after the double-click interval or ignore |
| Double click on the video | — | Global and file · fullscreen or play/pause |
| Scroll wheel | `hotkeys-y-wheel-mode` | Global and file · volume or short seek over video |
| Horizontal scroll | `hotkeys-x-wheel-mode` | Global and file · short seek or volume over video |
| Reverse scroll direction | — | Global and file · video and timeline wheel direction |
| Web remote control | — | Global, HTTPS playback controls on one private IPv4 subnet. Check the certificate SHA-256 fingerprint against Valor before entering the session token. Turn off to revoke all clients. |
| Port | `http-port` | Global, 1024–65535, default 8080. Change while the remote is off. |

## [render_playback_content](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Seek precisely | `input-fast-seek` | Global and file · invert fast seek, preserve bounded stream seeks |
| Default optical drive | `dvd` | Prefills Open Disc with an absolute local drive or image path from either settings panel. |
| Repair damaged AVI files | — | Bypass the existing index on local AVI playback, on explicit retry in Ask mode, or retain normal index behavior. No source file writes. |
| Load matching .mkv files from the same folder | — | Local MKV linked segments via ordered chapters. Disabled for ZIP and network inputs. |
| Time-shift buffer folder | `input-timeshift-path` | Opt-in disk storage for RTP and RTSP. Blank or invalid paths use memory. |
| Time-shift buffer size | `input-timeshift-granularity` | Soft threshold of 256, 512 or 1024 MiB. Polling switches future writes to memory. Disk usage may overshoot before the next check. |

## [render_video_content](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Hue | `hue` | Global and file · hue degrees divided by 1.8 |
| Brightness | `brightness` | Global and file · lighting |
| Contrast | `contrast` | Global and file · contrast |
| Saturation | `saturation` | Global and file · vibrance |
| Gamma | `gamma` | Shared picture shadows control via libmpv gamma |
| Deinterlacing | `deinterlace` | Automatic, on or off with per-file restore |
| Method | `deinterlace-mode` | Automatic, YADIF or BWDIF. Automatic deinterlacing filters flagged frames only. On filters every frame. Off removes the filter. |
| Aspect ratio | `aspect-ratio` | File · viewing_options_command |
| Crop | `crop` | File · SetCrop |
| Scale video to the window | `autoscale` | Toggle unscaled playback |
| Zoom | `zoom` | Fit, Fill or native scale |
| Position in the window | `align` | Vertical alignment via video-align-y |
| Save to | `snapshot-path` | Existing folder for automatic export or ask each time |
| File name prefix | `snapshot-prefix` | Validated prefix without path components |
| Format | `snapshot-format` | PNG, JPEG or WebP encoding |
| Size | `snapshot-width` | Original or fit within displayed video bounds |
| Number files sequentially | `snapshot-sequential` | Exclusive numbered or timestamped output |
| Show a preview after capture | `snapshot-preview` | Three-second thumbnail for the active playback token |
| Custom aspect ratios | `custom-aspect-ratios` | Validated W:H presets in Settings, menus and keyboard cycling |
| Custom crop ratios | `custom-crop-ratios` | Validated W:H presets and per-file crop |
| Monitor pixel aspect ratio | `monitor-par` | Validated monitorpixelaspect from 1:32 to 32:1 |

## [render_audio_content](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Normalize loudness | — | Dynamic normalization via dynaudnorm |
| Target level | — | Validated RMS target in dBFS converted to linear amplitude |
| Night mode | — | Dynamic range compression |
| Replay gain | `audio-replay-gain-mode` | Track or album metadata via replaygain |
| Replay gain preamp | `audio-replay-gain-preamp` | Bounded ±15 dB adjustment |
| Equalizer | — | Bypass the ten bands without erasing gains |
| Two-pass | — | Cascade two EQ passes at half band gain |
| Spatial audio | — | Global and file · spatializer_enabled |
| Spatial audio mode | — | Headphone crossfeed or stereo to 5.1 surround |
| Stereo widening | — | Global and file · widener_enabled |
| Compressor | — | Global and file · compressor_enabled |
| Pitch shift | — | Resampling and inverse tempo correction, ±12 semitones |
| Chorus/flanger | — | Chorus modulation |
| Karaoke | — | Stereo center cancellation |
| Audio delay | `audio-desync` | Global and file · SetAudioDelay, ±10 s |
| Visualizer | `audio-visual` | Four local music views from 16 kHz mono samples. Remote tracks keep their cover art. |
| Pass compressed audio to the receiver | `spdif` | AC3, DTS and EAC3 passthrough on supported devices |
| Detect Dolby Surround | `force-dolby-surround` | Passive four-channel matrix decoding for stereo. Automatic relies on track title hints. Disabled for passthrough, spatializer, karaoke and non-stereo tracks. |
| Resampling quality | `audio-resampler` | Resampler filter sizes 16, 32 and 8 |
| Media role | `role` | Partial. Video and music enable automatic classification on matching engines where supported. Communication sets the mixer client name only. |
| Visualization size | — | Click the Music preview to expand. Match window or fit 720p/1080p within the available physical pixels. |

## [render_subtitles_content](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Load subtitle files automatically | `sub-autodetect-file` | Local subtitle discovery only, disabled for remote playback |
| File name matching | `sub-autodetect-fuzzy` | Off, Any and Contains use native discovery. Rust scans local folders for title prefixes or exact stems, skipping symlinks and limiting scans to 20,000 entries and 64 matches. |
| Size values | `sub-text-scale` | sub-scale-with-window and sub-scale-by-window |
| Bold | — | sub-bold |
| Text opacity | — | sub-color alpha |
| Outline thickness | — | sub-outline-size |
| Outline color | — | sub-outline-color |
| Shadow | — | sub-shadow-offset without a box |
| Shadow color | — | sub-back-color without a box |
| Shadow distance | — | sub-shadow-offset without a box |
| Background | — | sub-border-style |
| Background color | — | sub-back-color with box |
| Background opacity | — | sub-back-color alpha with box |
| Vertical position | `sub-margin` | sub-pos respecting timeline clearance |
| Subtitle delay | `sub-delay` | Global and file · SetSubDelay, ±5 s |
| Show feedback for shortcuts | `osd` | Global + file, shortcut messages and play/skip overlays |
| Show feedback for | — | Global + file, 0.5–5 seconds |
| Show filename when a video starts | `video-title-show` | Global + file, local video basename once per playback token |
| Show filename for | `video-title-timeout` | Global + file, 1–10 seconds |
| Load subtitles from these folders | `sub-autodetect-path` | Up to eight local subfolder names separated by semicolons |
| Ignore styling in ASS and SSA subtitles | — | sub-ass-override |
| Shadow angle | — | Text subtitle shadow direction, 0–359 degrees |
| Text direction | — | Partial. Direction marks on manually added local UTF-8 SRT cues up to 2 MiB. Embedded and automatically loaded subtitles retain their direction. |
| Monospace font | — | Custom family for Mono subtitles. Stored per file with a global default and system monospace fallback. |

## [render_library_content](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Only allow one VLC window | `one-instance` | Reuse the primary instance on subsequent launches. Independent launches leave the primary IPC endpoint intact. |
| Apply to files opened from the file manager | `one-instance-when-started-from-file` | Apply instance reuse to file launches. Finder can start a separate player when an existing queue is active. |
| Add to the playlist instead of replacing it | `playlist-enqueue` | Global and player · append file selections to active queues |
| When opening a folder | `recursive` | Global and player · player folder picker, recursive or current only, up to 100,000 entries |
| Show hidden files | `show-hiddenfiles` | Global and player · include dotfiles and dotfolders in the player folder picker |
| Use the media library | `media-library` | Global, controls local folder registration, scans and watchers. Keeps saved entries, history and direct folder playback. Explicit sharing and mounts are separate. |

## [render_network_content](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Buffering | — | Normal, low latency or high · time multiplier 1, 0.5 or 2 |
| Local files | `file-caching` | Local read-ahead scaling within the packet memory budget |
| Discs | `disc-caching` | Read-ahead scaling for disc URLs and ISO sources |
| Network streams | `network-caching` | Direct stream read-ahead, preserving ZIP staging limits |
| Live capture | `live-caching` | Capture read-ahead for device URLs |
| HTTP proxy | `http-proxy` | Enter http://host:port without credentials and press Enter. Clear for defaults. Applies on the next direct HTTP(S) video open through libmpv. Proxied playback bypasses the disk downloader. ZIP, loopback and /api/valor/ sources are excluded. |
| HTTP proxy password | `http-proxy-pwd` | macOS Keychain for HTTPS proxies only. See setup above. |
| Verify certificates against the system trust store | — | Always on. Direct playback sets libmpv tls-verify with no certificate exceptions. |
| Cipher preference | — | Global and player. Strict restricts new Valor media cache and archive clients to TLS 1.3 suites. Balanced uses rustls defaults. Existing clients, direct libmpv streams and external tools retain their policies. |

## [render_performance_content](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Video post-processing | — | Enable debanding independently of picture controls, except during Dolby Vision conversion. |
| Skip the H.264 loop filter | — | vd-lavc-skiploopfilter default, nonref or all for software decoding |
| Decoding threads | — | vd-lavc-threads · automatic or 1–64 |
| Drop frames when the system can't keep up | `drop-late-frames` | framedrop vo or no |
| Give VLC real-time priority | `rt-priority` | macOS only. Requests latency-critical timers and I/O during active music or video playback. Releases on pause, stop, skin change or exit. No guaranteed real-time CPU scheduling. |
| Process priority | `high-priority` | Unix, next VLC skin launch. Default inherits priority. Nice values 1–19 can only lower scheduling priority. |
| Rescan plugins | `plugins-scan` | Reload local language packs |
| Encoder | `encoder` | Global, shares the cast video encoder for future transcodes |
| Decoder | `codec` | Global, shares the playback hardware decoding mode |
| Clock synchronisation | `clock-synchro` | Audio master by default, smoothed audio timing when enabled, independent system video clock when disabled. |
| Clock jitter | `clock-jitter` | RTP and RTSP packet reordering delay from 0 to 30000 ms via FFmpeg max_delay. Blank restores automatic timing. |
| Clock reference averaging | `cr-average` | Audio delay smoothing factor 0–1000 when clock sync is enabled. |

## [render_recording_content](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Save recordings to | `input-record-path` | Initial folder for the recording save dialog |
| Record without re-encoding when possible | `input-record-native` | Direct capture by default. When disabled, stopping converts a new MKV to H.264/AAC with FFmpeg. Keep Valor open during conversion. Failure retains the original. |
| Play locally while streaming | `sout-display` | When off, pause matching local video once the cast receiver starts playing. |
| Include audio | `sout-audio` | Cast stream selection. Omitting audio requires HLS and disables the direct file route. |
| Include video | `sout-video` | Cast audio alone via HLS without video or subtitles. At least one track type is required. |
| Encoding preset | — | Software x264 casts · medium, fast or slow. Hardware and direct playback retain native settings. |
| Tuning | — | Software x264 casts · none, film or animation. |

## [render_extensions_content](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Load add-ons on startup | — | Opt-in language pack discovery |

## [startup](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Continue where you left off | `restore-playback-pos` | Always, Ask or Never for saved checkpoints. Explicit seeks take priority. |
| Default playback speed | `rate` | Global · playback_speed, 0.25–2× for new profiles |
| Pause when another app uses audio | `playlist-cork` | Global, opt-in on macOS with Core Audio process support. New output activity pauses playback or music. Existing activity is ignored on start and manual resume. |

## [tracks](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Preferred video quality | `preferred-resolution` | Choose highest embedded video resolution up to target, falling back to lowest above. Excludes artwork. |
| Preferred menu language | `menu-language` | Global. English or system language for the next embedded disc session on macOS |
| Default audio track | `audio-track` | One-based embedded audio index with saved file choice taking precedence |
| Default subtitle track | `sub-track` | One-based embedded subtitle index or −1 for off, with per-file override |

## [order](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Shuffle | `random` | New queues · shuffle from selected item |
| Stop after each item | `play-and-stop` | Natural EOF stops before queue advancement |

## [video_output](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Enable video | `video` | Set vid on load |
| Start videos in fullscreen | `fullscreen` | Enter once per playback token outside PiP |
| Stop the screensaver during playback | `disable-screensaver` | stop-screensaver |
| Play video as desktop wallpaper | `video-wallpaper` | Global, macOS. Mirrors the current video frame behind primary desktop icons during playback and pause. Off by default. Native placement still needs visual verification. |

## [audio_output](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Enable audio | `audio` | Mute gate while disabled |
| Speaker setup | `mix-mode` | audio-channels · auto-safe, stereo, 5.1, 7.1 |

## [volume](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Maximum volume | — | 100–200% · player and service limit |
| Startup volume | `volume-save` | Restore file volume or use a fixed percentage |
| Volume step | `volume-step` | Global · 1–100 percentage points per keyboard or wheel step |

## [encoding](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Text encoding | — | sub-codepage for subsequent loads |

## [casting](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Discover cast devices | `services-discovery` | Automatic discovery on picker open and network change. Manual scans remain available. |
| Cast quality | — | Automatic uses existing limits. High caps at 1080p / 8 Mbps and Medium at 720p / 4 Mbps, respecting lower limits. |

## [window](../crates/valor-ui/src/skins/vlc/settings_pages.rs)

| Control | Related VLC option | Valor binding |
| --- | --- | --- |
| Play video inside main window | `embedded-video` | Global. Embedded by default. Turn off for a separate native window sharing the player and queue. Closing that window leaves the library open. Hosts without native viewports keep embedded playback. |
| Resize window to fit video | — | Fit once per playback token using display scale and monitor bounds |
| Remember window size and position | — | Save normal window geometry and clamp to startup screen on restore |
| Show window decorations | `video-deco` | Request native decorations through the egui viewport |
| Open fullscreen on | — | macOS · move the window onto the primary display before entering fullscreen, or retain its current display. |
