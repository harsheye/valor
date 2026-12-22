# ZIP and torrent playback in Valor Web

Open **Select Media → Open ZIPs or torrent file**. Paste one direct archive URL per line (up to 16 independent archives), choose a .torrent file, or paste a magnet. The main Stream field also accepts a single link. The embedded player accepts an encoded URL through its usual url parameter.

The picker shows supported entries in episode order. Search by filename or folder. Use the file counter to reopen the list during playback. Previous, next and automatic advancement use the playable queue. A torrent with one playable file opens after confirmation. ZIP members inside a torrent open a second picker.

## Running the development app

Install JS dependencies with npm ci. Build the bundled peer helper with npm run build:swarm using Rust and Cargo, then use npm start. ZIP playback works independently of Cargo. The helper is a local child process communicating over standard input and output. It has no separate HTTP API. Run the app on loopback for peer playback. The helper is compiled for the host platform, so web assets alone do not include it.

- ZIP origins need public IPv4 resolution and exact identity-encoded HTTP 206 responses. Redirect targets are checked separately. OnlineZipViewer wrappers and Pixeldrain file shares are recognized. Ordinary video and playlist links keep their normal playback path.
- ZIP and ZIP64 support covers stored files and the fixed 32 KiB stored-block DEFLATE layout. Split, encrypted and generally compressed archives are unsupported. The directory limit is 8 MiB and 20,000 entries. Archives are never extracted to server paths.
- Video and audio decoding depends on the browser. Collection routes bypass the generic remote proxy and transcoder. Use browser-compatible video and audio codecs. Matching SRT, VTT, ASS and SSA files are loaded if available.
- Torrent playback requires a BitTorrent v1 info hash, metainfo or a compatible magnet. It can expose your IP and upload data to peers. Only open trusted material. Peer status reports transfer progress, separate from buffered playback time. Availability of metadata, the selected pieces and any nested archive directory determines playback.
- Browser storage holds progress by entry identity. Source links and uploaded metainfo stay in session storage by default. The remember checkbox writes them to local storage on this device, subject to browser limits. These values can include signed URLs and tracker parameters. Leaving it unchecked does not erase an older saved source. Clear site data to remove browser copies. A missing source requires a replacement. A ZIP fingerprint uses the full entry name and size, so different archives with identical paths and sizes can share a position.
- The in-memory page cache holds up to 96 pages of 2 MiB. Set VALOR_ZIP_CACHE_MB to a positive size for optional disk caching of strongly validated ZIP pages under .valor_data/zip-pages. Pages can persist after playback. Set VALOR_TORRENT_CACHE_MB to adjust the per-session temporary file limit (default 10240 MiB, zero disables). A periodic check stops an over-budget transfer. Temporary files are removed when the helper closes normally. Abandoned sessions expire after five minutes of inactivity. VALOR_TORRENT_DHT=0 disables DHT for isolated tests.

## Checks

- npm run test:collections runs deterministic ZIP and HTTP range tests.
- npm run test:swarm builds the helper and tests private offline metadata, IDs and selection.
- npm run test:collections:browser uses the running dev server, FFmpeg and Brave or BROWSER_PATH. It substitutes a generated ZIP at the archive byte source and tests the web UI, streaming, subtitles, seek, reload and embed.
- npm run build checks TypeScript and builds the web assets.
