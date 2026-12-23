# One Valor Share address for multiple players

Valor chooses the response format for each request. The same machine can run several players at once. No per-device mode, user-agent guess or separate port is needed.

| Incoming request | Response |
|---|---|
| Valor peer using `/api/valor/` | Existing encrypted handshake, incremental catalog, changes feed, native playback and bounded connection reuse for range reads |
| Jellyfin routes at the root or under `/jellyfin/` or `/emby/` | Jellyfin-style JSON, direct media URLs and profile-based playback negotiation. The prefix alias covers the shared routes only |
| Plex library, identity and media routes | Plex XML or JSON according to the HTTP Accept header, original parts and a video HLS endpoint |
| WebDAV PROPFIND or a virtual media path | Read-only XML folder listing or the requested media bytes |

Automatic detection defaults to on for active password shares. An existing saved off setting is respected. Turn off **Network → This PC → Auto-detect media clients** for native-only access. Starting Valor Share remains a separate choice. Unknown proprietary protocols require their own adapters.

## Connect a device

1. Start Valor Share. In **Network → Share media**, create a password-protected share with a username and password. Leave one-play mode off. Start with one folder if you want to check exactly what guests see.
2. Copy the server address in **Network → This PC**, including the port. Leave **Auto-detect media clients** on. The default is `http://<host-LAN-IP>:9472`. Use the server root without `/api/valor`.
3. In a Jellyfin client, add that address manually. Use the share credentials. A matching username and password can unlock several active rules. For a password rule with a blank username, use any nonempty username.
4. In a direct Plex client, select **Copy Plex token** beside the intended rule in Valor, then enter the address and token in the client. This token grants the single chosen rule. Apps that only offer plex.tv account sign-in cannot connect this way.
5. For another player with WebDAV support, choose WebDAV over HTTP, enter the same address, use `/` for the path and supply the share login. Browse **Movies**, **TV** and **Music**. Only nonempty folders appear. File names are derived from titles and opaque IDs. The server supports folder listings, HEAD and GET with byte ranges. Writes are disabled.

**Use a trusted network.** Third-party clients use HTTP on the Share listener. A network observer can read passwords, bearer tokens and media. Use a unique share password, keep copied tokens private and avoid forwarding this port to the Internet. An HTTPS reverse proxy must protect the connection if you need TLS. Some clients put tokens in query strings, so avoid logging request URLs. Anyone able to play original media can save the bytes.

Tokens last up to seven days. Stopping Share, restarting Valor, turning compatibility off or changing the rule list clears the compatibility sessions and their in-memory watch data. Rule expiry applies to the next request, including seeks. A response already streaming can finish. Sign in again or issue another Plex token when necessary.

## What Caramel does and how Valor differs

Reviewed [Caramel at 051d7f4](https://github.com/Zouhairmaj/caramel/tree/051d7f489224dc0c024af040f7f7d611a6c0e798), including its [Jellyfin implementation](https://github.com/Zouhairmaj/caramel/tree/051d7f489224dc0c024af040f7f7d611a6c0e798/crates/caramel-server/src/jellyfin), [route tests](https://github.com/Zouhairmaj/caramel/blob/051d7f489224dc0c024af040f7f7d611a6c0e798/crates/caramel-server/tests/jellyfin_compat.rs) and [compatibility scenarios](https://github.com/Zouhairmaj/caramel/tree/051d7f489224dc0c024af040f7f7d611a6c0e798/tools/jellyfin-compat). Caramel separates scanning, probing, metadata, database, streaming and HTTP into Rust crates. Its web interface and Jellyfin handlers use the same underlying media. Valor uses that design principle with its existing desktop library.

| Capability | Caramel | Native Valor Share | Valor third-party connections |
|---|---|---|---|
| Host | Self-hosted media server with a web player | Desktop app with background hosting, LAN discovery and peer sync | Same running Share server, manual URL, no extra process or scan |
| Catalog | Scanner, probe, metadata providers, persistent library and accounts | Desktop matches, filename fallback, telemetry and incremental catalog changes | Per-rule catalog with movie, series, season, episode and audio entries. Existing thumbnails, genres, year and TMDB identifiers where available |
| Identity | Caramel accounts translated into Jellyfin identities | Rule-based access, native encrypted peer handshake, signed stream URLs | Separate expiring bearer sessions for eligible password rules. No native token reuse |
| Playback | Device profiles, direct play, container and audio adaptation, HDR handling, subtitle delivery and fallback conversion | Original files, range requests, HLS and FFmpeg processing, encoder selection | Direct byte ranges, [Dolby Vision adaptation, remux and HLS fallback](PLAYBACK_COMPARISON.md) for supported requests |
| Watch activity | Account progress and playback sessions | Native peer progress, activity and SyncPlay | Jellyfin progress, resume, watched state, basic next-up and favorites in memory. Plex browsing and playback only |
| API coverage | Jellyfin 12.4 compatibility layer, legacy routes, automated comparison with Jellyfin | Valor-specific routes under `/api/valor/` and client integrations for external servers | Jellyfin 10.11-style routes, direct Plex XML/JSON and read-only WebDAV |

Caramel's route implementation includes playback profile decisions, trickplay and Quick Connect code. Its README still lists some gaps. Source presence alone does not demonstrate that every app supports those paths. Valor does not implement Quick Connect, provide a Jellyfin web UI, register with plex.tv, or emulate full server administration, Live TV, WebSockets, subtitle extraction or trickplay. Music support is basic track listing and original-file playback. Remote streaming links, archive contents and torrent sessions are outside this local-file catalog.

## Request flow

- [valor_share.rs](../crates/valor-app/src/valor_share.rs) handles the socket, request limits, gzip and native routes. Native requests bypass translation. Requests outside the native namespace enter [share_compat.rs](../crates/valor-app/src/share_compat.rs).
- Jellyfin sign-in uses the existing password verifier with a per-IP attempt limit. The host can separately mint a Plex-only token. A login token also works on direct Plex routes. Tokens use random bytes and stay in a separate session table.
- The catalog checks active rules and applies Valor’s existing file-over-folder-over-library precedence. Only a winning rule granted to the session can contribute an item. Open and single-play rules do not grant third-party access. A narrower unmatched rule can hide a file even under a shared parent folder.
- Up to four recent catalogs are cached by snapshot revision, active rules and session grants. Clients with identical grants reuse the same metadata across protocols. The adapter assigns opaque IDs and constructs folders from authorized leaves. It retains paths internally and sends synthetic filenames. Image and stream requests must resolve to entries in that same authorized catalog.
- [share_plex.rs](../crates/valor-app/src/share_plex.rs) maps those entries to Plex sections, rating keys, metadata, media and parts. PlexAPI video clients can request HLS through `/video/:/transcode/universal/start.m3u8` with an authorized metadata ID. It returns XML by default or JSON for `Accept: application/json`. Thumbnail requests resolve locally.
- [share_dav.rs](../crates/valor-app/src/share_dav.rs) accepts HTTP Basic credentials, checks active grants on every request and resolves virtual names through a catalog index. It stores a keyed login tag for up to one minute to avoid password verification on every seek. Changing the rules clears this cache.
- Original files use the native bounded file sender. [share_playback.rs](../crates/valor-app/src/share_playback.rs) selects an alternative when a client supplies a supported playback profile. Allow transcoding must be enabled for alternate HLS output. Playback reports from Jellyfin are keyed by the guest identity and grants, separate from the desktop user's positions.

### Supported request families

| Protocol | Main routes |
|---|---|
| [Jellyfin](https://api.jellyfin.org/) | `/System/Info/Public`, `/Users/AuthenticateByName`, `/Users/Me`, `/UserViews`, `/Users/{id}/Views`, `/Items`, item detail, primary images, latest and resume, `/Shows/{id}/Seasons`, episodes and next-up |
| Jellyfin playback | `/Items/{id}/PlaybackInfo`, `/Videos/{id}/stream.ext`, `/Audio/{id}/stream.ext`, `/Sessions/Playing`, progress, stopped, logout, played and favorite updates |
| [Plex](https://developer.plex.tv/) | `/identity`, server root, `/library/sections`, section listings, metadata, children, leaves, thumbnails, `/library/parts/{id}/file.ext` |

The adapters support common filters, pagination and client auth headers. Some optional fields, sorts and query flags are ignored. The version strings identify the protocol dialect. They do not certify feature parity.

## Reproduce the interoperability test

Run from the repository root with FFmpeg including libx264 on PATH. On macOS with Homebrew, set `LIBRARY_PATH="$(brew --prefix)/lib"` in the environment if needed.

```sh
python3 -m venv /tmp/valor-share-sdk
/tmp/valor-share-sdk/bin/pip install jellyfin-apiclient-python==1.21.0 PlexAPI==4.18.3 webdavclient3==3.14.7
PYTHON=/tmp/valor-share-sdk/bin/python cargo test -p valor-app --lib valor_share::compat -- --include-ignored
```

The Rust fixture opens only a loopback socket and uses temporary files. The [Python test](../scripts/share_sdk_test.py) interleaves native handshakes with WebDAV listings, verifies write rejection, signs in to Jellyfin, browses shows, opens playback information, checks byte ranges and logout, and uses a separate scoped Plex token. FFmpeg seeks into a generated H.264 movie and decodes one frame through Jellyfin, Plex and WebDAV. These tests do not exercise individual TV, mobile or desktop app interfaces.
