# Valor v1.1.2 Release Notes

## What Was Broken
- **Stalled HTTP requests held connection permits after seeks and episode switches**: When seeking within a remote ZIP or promoting/cancelling a next episode, obsolete HTTP range requests stayed alive until their socket timeouts expired (20s header / 25s read), starving new playback reads of permits.
- **False `VAL-102` ("Access denied") on Google Drive / Cloudflare Worker streams**: Open-ended `Range: bytes=0-` requests to Drive-backed workers triggered `HTTP 403 downloadQuotaExceeded`, causing Valor to fail immediately and tell users to sign in even though bounded byte-range requests succeeded.
- **Sequential single-connection downloads for direct remote URLs**: Non-ZIP remote movies and series only pulled sequentially over a single `ureq` connection without parallel gap filling or seek cancellation.
- **Long 2-minute prefetch gaps & raw RAM retention**: Speculative readers jumped 2 minutes ahead before filling the nearest playback gaps, and raw downloaded ZIP pages were retained in RAM even when the disk cache was active.
- **Multi-link selector lacked context**: Alternate sources did not show the actual URL or which link was last used.
- **No direct-link TMDB tagging prompt**: Pasting a direct HTTP/HTTPS stream URL started playback without offering a way to search TMDB and assign metadata.

## What's Fixed
- **Immediate HTTP request cancellation on seeks and episode promotion**:
  - `Request::cancel_speculative()` cancels non-demand in-flight requests on seek/reset without interrupting promoted decoder reads.
  - `Media::retire()` marks retired episodes, bumps the epoch, and cancels all pending requests (both speculative and demand) when promoting to another episode or discarding an obsolete `Next` episode.
  - Cancelled `tokio::select!` tasks drop their `reqwest` futures immediately and release `ORIGIN` permits without waiting for socket timeouts, preserving unrestricted bandwidth.
  - Added stalled-origin unit tests (`seek_cancels_stalled_origin_and_releases_permits` and `promotion_cancels_stalled_old_and_obsolete_next_requests`).
- **Bounded byte-range fallback for `VAL-102` / HTTP 403**:
  - Direct stream opens now retry transient `403` responses with bounded 8 MiB ranges (`bytes={at}-{at + 8 MiB - 1}`) and remember `bounded_ranges = true` for subsequent requests before emitting `VAL-102`.
- **Priority & stride tuning**:
  - Shortened prefetch stride from **120s** to **60s**.
  - The **first 2 connections** now always prioritize the earliest missing pages/blocks closest to the playhead before additional connections stripe every 60 seconds.
- **RAM cache strictly for the decoded queue**:
  - `Media::remember()` skips storing raw downloaded ZIP pages in RAM when the disk cache is active, leaving RAM reserved for decoded frames/packets.

## What's Added New
- **Multi-connection cancellable range pool for normal remote URLs (`DirectPool`)**:
  - Direct HTTP/HTTPS movies and series now use the same up-to-16-connection cancellable range prefetcher with first-2-block priority, 60s striping, immediate `CancellationToken` cancellation on seek/stop, and transient `403` retries.
- **Netflix-style Next Episode end screen**:
  - Keeps the existing **5-second countdown timer** unchanged.
  - Dims the screen around a **top-left live-video PiP cutout** (click it or **Watch Credits** to return to credits).
  - Shows the next episode's `SxxExx · Title` and description with a **Next Episode** button featuring an animated **circular countdown ring**.
  - Adds interactive **0–5 star rating icons** (`Rate this episode`; click the active star to clear back to `0`).
- **Pre-decode standby pipeline**:
  - Uses the paused standby `libmpv` decoder to pre-open and decode the next episode during the lead-in window for instant swapping without reloading or buffering.
- **Multi-link selector improvements**:
  - Displays the **link URL** (truncated cleanly with full URL on hover) and a **`Last used`** badge with relative age on the most recently played source.
- **Direct-link TMDB tagging prompt**:
  - Pasting a direct stream URL starts playback immediately and opens the TMDB matcher modal pre-filled with the guessed title so you can search/tag it (auto force-syncing metadata) or dismiss with `×`.
- **Share compatibility & packaging updates**:
  - Updated macOS DMG bundle (`dist/macos/Valor.dmg`) with 50 shared libraries bundled and verified.
