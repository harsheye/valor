# Connected services

## Skip timestamps

**Settings → Integrations** has independent switches for [TheIntroDB v4](https://theintrodb.org/openapi.yaml) and [IntroDB](https://api.introdb.app/). Both lookups are enabled by default. Use **Check all connections** to probe the enabled services with a sample episode. Reads use no account or API key. These switches control lookups, not submissions. Playback settings control auto-skip.

- Valor uses available metadata or filename tags such as `Movie [imdb-tt0371746].mkv`. IntroDB receives the IMDb ID and episode coordinates or a movie flag. A TMDB key can help resolve missing IMDb IDs.
- TheIntroDB receives one identifier, episode coordinates when both are known and duration in milliseconds when available. Its returned TVDB identity is kept separately from the TMDB match. A show with TMDB numbering keeps its TMDB identifier on the request.
- For episodes explicitly numbered in TVDB order, use `Show [tvdb-71663] S01E01.mkv`. For DVD numbering use `Show [tvdb-71663] [mapping-dvd] S01E01.mkv`. Other supported orders are default, official, alternate, absolute and regional. Explicit order tags suppress IMDb episode queries to avoid sending coordinates in the wrong order.
- Empty data is normal. Credits can contain several intervals. A post-credits scene is a bookmark to preserve when skipping, never a skip target in its own right.

## Network folders

Open **Network → Servers → Network folders**. If Finder or Windows Explorer already sees a mounted share, choose **Add mounted folder** and select it like a local folder. The OS manages its credentials and connection.

For a read-only connection managed by Valor, install a [mount-capable rclone build](https://rclone.org/commands/rclone_mount/) and configure a remote. Windows requires WinFsp. macOS uses macFUSE when installed. Without it, Valor serves the remote through a temporary loopback-only WebDAV URL with a random path and mounts it using the macOS WebDAV client. On macOS use the official rclone binary in `/usr/local/bin` or on the app's PATH. On Windows ensure rclone is on the app's PATH.

1. Use `rclone config` to create a named [SFTP](https://rclone.org/sftp/), [FTP or FTPS](https://rclone.org/ftp/), [SMB](https://rclone.org/smb/) or [WebDAV](https://rclone.org/webdav/) profile. Prefer encrypted transports. Configure SFTP host verification in the profile. Valor runs rclone noninteractively.
2. Confirm the profile is visible to `rclone listremotes --long`. Use a profile name containing letters, numbers, spaces, hyphens or underscores.
3. Enter a profile and folder such as `HomeNAS:Movies` in Valor and select **Connect**. Keep credentials in rclone. URLs and inline connection strings are unsupported.
4. The selected tree is scanned recursively and follows existing library sharing rules. Select only folders you intend to include. Valor remembers the source, attempts to mount it at startup, and schedules incremental scans every minute while mounted. Large remote libraries can incur network reads for fingerprinting and metadata.
5. Use **Reconnect** after restoring an unavailable source. **Remove** unregisters the library folder and stops the managed mount. Remote files and the rclone profile remain intact.


## Offline copies

In **Network → Servers**, browse a connected Valor server and right-click a media card. Choose **Save offline** and select a new file name. The server must support verified downloads. Use **Pause download** to keep the partial file. Repeat **Save offline** for the same item to resume. Reconnect first if access expired. One-play shares are excluded.

Valor downloads the original file and verifies SHA-256 before publishing it. The source is hashed before the first byte, which can take time for large files. Allow room for a partial copy in the app cache and a staged copy at the destination. The final file never overwrites another file. The checksum detects corruption. Use a trusted connection because a checksum delivered by the same HTTP server cannot authenticate that server.

See [remote playback checks](REMOTE_PLAYBACK_RESULTS.md) for test coverage and diagnostic settings.
