# ZIP, torrent and magnet playback in Valor

A remote ZIP is a collection of files addressed by byte offset. A torrent describes files assembled from pieces supplied by peers. A magnet is another way to open a torrent. Once Valor knows which file to play, both engines expose that file as a seekable HTTP resource on the user's computer. The same libmpv player handles decoding, playback controls and the queue.

## Lifecycle

```mermaid
flowchart TD
    Input[Network Stream, paste, open file or history] --> Shell[valor-app source routing]
    Shell -->|HTTP archive| Inspect[Read ZIP directory with HTTP ranges]
    Shell -->|Magnet or .torrent| Engine[valor-cast / librqbit session]
    Engine --> Files[Torrent collection and file IDs]
    Files -->|Video or audio| TorrentProxy[Torrent loopback HTTP server]
    Files -->|ZIP member| TorrentProxy
    TorrentProxy -->|ZIP bytes| Inspect
    Inspect --> Select[Select episode across ZIP entries]
    Select --> ZipProxy[ZIP loopback HTTP server]
    ZipProxy -->|Virtual media file| Queue[PlayerCommand::Open with queue and start time]
    TorrentProxy -->|Direct media file| Queue
    Queue --> MPV[valor-player / libmpv]
    MPV -->|Events and snapshots| UI[Player, subtitles and Stream Stats]
    UI -->|Position by fingerprint| DB[(SQLite)]
    DB -->|Reopen source and find original entry| Shell
```

Arrows show the opening sequence. During playback libmpv initiates reads in the reverse direction. It requests file bytes from a loopback server, which fetches missing data from the archive host or the torrent swarm.

| Stage | Remote ZIP | Torrent or magnet |
|---|---|---|
| Discovery | HTTP range probe and ZIP/ZIP64 directory | Local or remote metainfo, or metadata acquired from peers |
| Selection | Supported video entry, ordered across parts | Original torrent file ID, with matching subtitle IDs |
| Read unit | 2 MiB media pages | Peer pieces managed by librqbit |
| Seek | Map file offset to an archive range | Seek the torrent file reader |
| Stable identity | Hash of full entry name and uncompressed size | Torrent info hash and original file ID |
| Cold resume | Re-read the directory and match the entry | Resolve the saved source and verify hash and file ID |
| Primary dependency | Origin supports consistent partial reads | Metadata and required pieces are available |

## 1. Routing and ownership

[The shell](../crates/valor-app/src/shell_app.rs) receives a paste, Network Stream submission, file selection or playback action. [Clipboard validation](../crates/valor-app/src/shell_app/clipboard.rs) checks input. The source classifier recognizes magnets, local torrent files, HTTP(S) torrent URLs including query parameters, direct streams, HLS and local files.

The shell owns the active ZIP stream and torrent collection. Background workers return results over channels, and the UI polls them on subsequent frames. The pending indicator can be dismissed with × or Escape. Dropping a result receiver prevents the corresponding completion from controlling the UI. An already running network operation can still finish.

## 2. Remote ZIP

[Network state and picker](../crates/valor-app/src/shell_app/network.rs) → [archive reader and proxy](../crates/valor-player/src/remote_zip.rs) → [page storage](../crates/valor-player/src/disk_cache.rs).

1. **Identify the archive.** Valor accepts direct ZIPs and supported wrapper links. For an extensionless HTTP link it can inspect the first four bytes. Known video and playlist paths bypass ZIP detection. The picker can combine up to 16 independent archives. A split ZIP sharing one directory across disks is unsupported.
2. **Find the index.** The reader requests identity encoding, HTTP 206 and an exact Content-Range. A strong ETag, when available, is sent back in If-Match. It reads at most 69,729 suffix bytes, locates the end record, checks the declared comment length and accepts up to 4,096 trailing zero bytes. It follows the ZIP64 locator for 64-bit sizes and offsets. Directory bytes already in the suffix are reused. The parser limits entry count to 20,000 and individual fetches to 8 MiB.
3. **Select an item.** Natural sorting and season/episode parsing provide the display order. Unsupported entries stay out of the playback queue. The selected directory index is converted to the index among playable entries. Valor verifies the local header, flags, compression method and bounds, then skips the filename and extra fields to find the payload.
4. **Expose the file.** A temporary server binds to 127.0.0.1 on an assigned port. A random session key and queue index identify each route under `/valor-zip/`. The server handles GET, HEAD and individual byte ranges. Changing episodes opens a different entry and releases the previous disk lease.
5. **Read and seek.** For a stored entry, media offset 10 MiB maps to payload start plus 10 MiB. For the supported DEFLATE layout each 32 KiB uncompressed block has a five-byte header. The reader jumps to the containing block, checks the final flag, length and complement, then returns the requested slice. It samples the start, middle and end before opening this layout. General compressed DEFLATE and encrypted entries are unsupported.
6. **Cache and recover.** Concurrent readers share a single in-flight result per page. ZIP pages use about a quarter of the configured RAM buffer, rounded down to whole pages. The remaining budget goes to mpv’s packet queues. The default 40 MiB gives ZIP five pages and mpv 30 MiB. Outstanding reads, socket buffers and decoder memory are additional. Eviction favors the playhead and weights both directions by the configured split. Without disk caching, the server reads ahead at most three pages. A failed playback range read gets four delayed retries at 250, 750, 1,500 and 2,500 ms. A failed page leaves the cache so later reads can try again.

With Auto Next enabled, the last two minutes before the end or a terminal credits skip can warm **up to 60 seconds of playable video** from the next queued ZIP entry. The player needs up to eight seconds of buffered video and an idle downloader. Shuffle, repeat-one and nonterminal skips disable this preload. The active episode keeps priority. Both entries share the forward disk budget and one directory lease. With disk caching disabled, the player uses available forward RAM pages and retains at least one page for current playback.

The first page supplies the container header. Further reads wait for the next episode’s marker lookup when Auto Skip Intro is enabled. The player excludes known intro and recap intervals from the minute. It estimates whole 2 MiB pages using the next file’s duration from its Matroska or MP4 header or stored metadata. If duration is unavailable, only the header page is warmed. Variable bitrate and shared boundary pages can change the actual buffered time. Playback still seeks by timestamp.

During an opening marker lookup the player limits read-ahead for up to five seconds. Stall recovery stays below the active read-ahead window. For known intro, recap, credits, outro and preview markers with auto-skip enabled, the player limits mpv read-ahead as the marker approaches and pauses speculative ZIP requests near it. Playback seeks at the marker and respects post-credit scenes. A terminal credits marker can advance the queue when Auto Next is on. A short decode buffer, shared boundary pages, index probes, in-flight reads and data fetched before markers arrive can still include skipped bytes.

Capacity and split changes apply during playback. ZIP disk storage counts actual page bytes, including short final pages. Dragging either slider right increases the forward share. The disk reader fills that share independently of mpv and moves the window as playback advances. The remaining share favors recently played pages during eviction. Disk shading estimates times from byte offsets and stays separate from mpv’s packet timestamps.

[ZIP read-ahead](../crates/valor-player/src/remote_zip/prefetch.rs) starts with one reader. If the contiguous buffer stays short or transfer falls below twice the average media rate, it adds concurrent 2 MiB requests at roughly two-minute intervals within the forward window. Up to 15 background requests leave room for playback under a 16-request ceiling. Speculative failures trigger a five-second cooldown. A full window, an upcoming skip or the end of the file can bring upstream speed to zero. Switching off disk caching releases the active cache and leaves retained files subject to expiry.

When enabled, the disk page cache uses archive URL, length, validator and entry layout to identify bytes. A refreshed URL can preserve watch progress while missing the old disk cache. The ZIP stream stays available after leaving playback until the configured idle timer expires. The default is five minutes. Zero releases it at the next idle check.

## 3. Torrent and magnet

[Collection UI](../crates/valor-app/src/shell_app/torrent_ui.rs) → [embedded torrent engine](../crates/valor-cast/src/torrent.rs) → [player service](../crates/valor-player/src/service.rs).

1. **Resolve.** A lazy two-worker Tokio runtime hosts a librqbit session and a loopback TCP listener. Local .torrent files supply metainfo from disk. HTTP(S) .torrent URLs supply it remotely. A magnet identifies the torrent and can require peer discovery before the file list is known. Adding and initializing the torrent each have a separate 90-second timeout. The session can reuse a managed handle.
2. **Build the collection.** Each entry keeps its original metadata index, relative path, filename, length, media kind and loopback URL. Display sorting never renumbers files. Videos take precedence, with audio used for audio-only collections. One playable file without archives opens automatically. Multiple choices open the episode/folder picker. A single ZIP with no playable siblings goes directly to ZIP inspection.
3. **Play and advance.** The player receives all playable URLs and the chosen queue index. On ItemChanged the shell matches the live URL, asks librqbit to focus on the active file and matching sidecars, and schedules subtitles. Filename stems and SxxExx codes are used for matching. The shell sends LoadSubtitle only when the expected URL reaches Playing or Paused. A focus request is asynchronous and does not guarantee that other pieces have never downloaded.
4. **Serve ranges.** A route under `/valor-torrent/<info-hash>/<file-id>/<name>` selects a managed handle and file. The proxy checks the range and optional If-Match, opens the file reader, seeks to the requested offset and writes up to 256 KiB per iteration. A missing piece can stall a seek even when most of the torrent is available. The 90-second reader tracker records recent positions. It does not itself pin pieces.
5. **Track progress.** The picker polls file progress about every 600 ms while open. The player uses swarm bytes, throughput and peer counts for the active hash. A torrent completion percentage describes the transfer. It cannot tell the player how many consecutive seconds are buffered at a specific timestamp.
6. **Manage storage.** librqbit writes files under Valor's torrent directory, normally `~/.cache/valor/torrents` on macOS. The default quota is 10 GB. Zero disables the quota. After resolution a worker checks file sizes and removes older files first if over budget. This is a periodic check at resolution, so disk use can exceed the setting during a transfer. Clearing the torrent cache drops the engine and removes its files. Stopping progress tracking alone leaves the session running. Engine persistence and fast resume are disabled.

A separate `/valor-torrent-archive/` route can serve a downloadable TAR for a collection or folder. Playback does not require that export.

## 4. When the torrent contains a ZIP

The torrent proxy exposes the chosen ZIP as a byte-addressable file. The ZIP reader asks that proxy for the tail and directory, then exposes the selected video through a second loopback URL. One player seek can therefore involve two range translations.

```text
libmpv → video range → ZIP proxy → archive range → torrent proxy → file pieces → peers
```

This path depends on both a supported ZIP layout and available pieces, including the archive tail. A torrent can have enough data for its first episode yet lack the directory needed to locate it. RAR, 7z and other compressed formats have no equivalent streaming reader. Reopening a nested ZIP after restart can require reopening the parent torrent because its saved loopback port is temporary.

## 5. Player, library and resume

[PlayerService](../crates/valor-player/src/service.rs) sends the chosen URL to libmpv. ZIP and torrent proxy routes bypass the ordinary HTTP disk-cache proxy, avoiding duplicate downloads and competing read-ahead. libmpv still buffers demuxed data. The shell reads player snapshots and events, including loading, buffering, playing, seeking and terminal errors. The player can retry eligible remote load failures up to three times after 0.8, 2 and 4 seconds. Metadata lookup and page retries have separate budgets.

A saved position describes media time. The player seeks to that time after opening, and the demuxer chooses which file bytes it needs. A stored byte offset would be unreliable for variable-bitrate media.

| Record | What survives an app restart |
|---|---|
| `zip_library_v1` | Entry metadata, placeholder routes and remembered source links by ZIP fingerprint |
| `torrent_library_v1` | Collection rows, placeholder routes and remembered sources by torrent fingerprint |
| Playback history | Position and completion keyed by the stable media fingerprint |
| Active proxy URLs | Temporary. Port zero is a lookup placeholder that the shell must resolve before playback |

For example, episodes with torrent file IDs 2 and 7 can share one magnet. [History](../crates/valor-ui/src/history/data.rs) carries the requested file ID through resume. If the collection is still active, the shell selects that ID immediately. Otherwise it reopens the saved source, checks the info hash and file ID, then restores the timestamp. A raw magnet alone opens the collection without guessing an episode.

ZIP resume uses a live route when possible and rechecks the saved source in the background. A cold reopen searches for a unique matching entry. An ambiguous match returns to the picker. A missing or expired source may require a replacement link. Different files with identical entry names and sizes can share a ZIP fingerprint.

**Storage and privacy.** Remembered links can contain query tokens, tracker parameters or local paths. Treat the library database as sensitive. Turning off remembering keeps the current source available for the session. It does not erase previously recorded history, downloads or older statistics. Torrent playback joins a peer network and can upload pieces. The loopback address only describes the connection between the player and Valor.

## 6. Verification and diagnosis

Run the offline suites from the workspace root with the native player dependencies installed.

```sh
cargo test -p valor-app -p valor-player -p valor-cast -p valor-ui --lib --no-fail-fast
```

For a remote archive, supply a direct URL through the ZIP_TEST environment variable and run the targeted check below. It reads the directory and local headers. It does not decode all entries.

```sh
cargo test -p valor-player --lib live_directory_and_local_headers -- --ignored --nocapture
```

| Symptom | First check |
|---|---|
| ZIP directory rejected | Confirm the server returns the requested suffix, a complete end record and valid ZIP64 offsets |
| ZIP lists a file but cannot stream it | Check encryption, compression layout and the selected local header |
| Magnet has no file list | Check metadata acquisition and peer discovery before debugging the player |
| Torrent starts but stalls on a seek | Check availability of pieces near the target and any end-of-file index |
| Wrong episode after restart | Compare the saved fingerprint with the re-resolved entry and check that the route retains the original file ID |
| Nested ZIP fails on reopen | Reopen the parent torrent and choose the ZIP again to establish a fresh route |

For an end-to-end torrent check, use a controlled, seeded collection containing two videos and a sidecar. Open the same collection from a .torrent and its magnet, choose the second video, seek, advance the queue and verify subtitle changes. Restart Valor and resume the second video through History. Repeat with a stored ZIP inside the collection. These live-peer checks are separate from the offline suite.
