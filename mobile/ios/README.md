# Valor for iPhone

Open Valor.xcodeproj in Xcode 16 or later with the iOS SDK installed. Select the Valor scheme and an iPhone running iOS 17 or later. For device signing choose a team and replace app.valor.mobile with an available identifier if necessary.

## Connect

1. Enable Valor Share on the desktop and share a folder or file. Use a trusted private Wi-Fi network and allow incoming connections on the configured TCP port.
2. Enter the host's private IPv4 address or single-label .local name. The port defaults to 9472. On the simulator use 127.0.0.1 for a server on the same Mac.
3. Alternatively run `./Tools/pair.sh 192.168.1.10:9472` from this directory on a Mac, substituting the host address. Scan the displayed code on a supported iPhone. Review the address before connecting. The code only supplies the address.
4. For an open share leave both fields blank. Otherwise use the share rule's username and password. Tap Connect and grant local network access.
5. Open Home, Library or Search. Tap a title to see its details and choose an episode or play a movie. Reopen the app to restore the session. Disconnect removes the local Keychain entry. It does not revoke the session on the host.

## Transport and scope

ShareClient implements the Rust server's v1 handshake, auth and encrypted items requests with CryptoKit. The URL, bearer token and session key are persisted in a device-only Keychain item. An expired session requires sign-in. Catalog refresh requests the full list. Watch positions for shared videos are synchronized with updated Valor Share servers. Disconnecting preserves device copies and local history.

## Playback and interface

Use an updated Valor desktop build with FFmpeg and HLS transcoding enabled for incompatible video formats. The client tries direct playback for common Apple-compatible containers and codecs. Other videos prefer the signed HLS route. The server accepts client=avplayer on auto streams for codec conversion even at the source resolution. The Swift client resolves the playlist before handing it to AVPlayer. Resuming HLS requests a new timeline starting near the saved position. Direct playback seeks on the original timeline.

Home uses server thumbnails with local placeholders when absent. Animation includes spring feedback, staggered entrances, matched tab selection, and transitions that respect Reduce Motion. App icons use Google Material Icons Round SVGs from https://github.com/google/material-design-icons under the Apache 2.0 license in Material-LICENSE.txt. System playback controls retain their native appearance.

Use only on trusted LANs. The HTTP handshake lacks server identity verification and the token is exposed in the auth envelope's aad and request headers. QR entry does not authenticate a server. Do not expose the port to the internet.

## Verification

From the repository root with the desktop build dependencies installed on macOS, run

```sh
LIBRARY_PATH="$(brew --prefix)/lib" VALOR_TEST_SWIFT=1 cargo test -p valor-app --lib x25519_chacha20poly1305 -- --nocapture
```

This runs the Swift client inside the existing Rust loopback test on port 19474. It checks address parsing, wrong credentials, encrypted login, session serialization, authorized catalog contents and rejection of an invalid session. No existing user data or running server is needed.

On device also verify camera access and denial, manual entry, local network permission, open shares, relaunch, a server restart, and disconnect followed by relaunch.


To run the separate macOS AVPlayer test with FFmpeg on PATH, use

```sh
LIBRARY_PATH="$(brew --prefix)/lib" cargo test -p valor-app --lib avplayer_loopback -- --ignored --nocapture
```

This creates an eight-second silent test video in a temporary directory, starts the real loopback Share server and checks video output on direct, HLS and resumed HLS requests. It does not exercise iOS UI. On an iPhone, check narrow screens, landscape playback, Reduce Motion, VoiceOver labels, season switching, library refresh, close and resume, and recovery when the host goes offline.

## Music

Share an audio folder from Valor Desktop. Music groups tracks by the relative folders and file titles supplied by the Share catalog. Use the menu beside a track to play it next, append it to the queue, or add it to a playlist. Favourites and playlists store fingerprints locally per server address. They survive disconnects, are shared across logins to that address on this installation, and only resolve tracks visible in the current catalog. The queue lasts for the connected session.

Tap the mini-player to open Now Playing. Use the queue button to select, remove, reorder or clear entries. Shuffle in Now Playing randomizes the remaining queue. Repeat cycles through off, all and one. Opening video pauses music. Starting music again restores the audio controls. Direct streams support seeking. The server's optional AAC conversion is sequential and requires FFmpeg and transcoding enabled.

The iOS target declares background audio. On a physical iPhone, verify continued playback and automatic advancement after locking the screen, Control Center and headphone commands, interruption recovery, pausing on headphone removal, and disconnect. Also check the compact controls with Reduce Motion and VoiceOver.

Run the macOS music test from the repository root with FFmpeg on PATH.

```sh
LIBRARY_PATH="$(brew --prefix)/lib" cargo test -p valor-app --lib music_deck_loopback -- --ignored --nocapture
```

It uses temporary silent WAV, M4A and Ogg files, a loopback Share server, and the app's AVPlayer engine. It checks direct playback, AAC conversion, automatic advancement, queue edits, repeat, playlist persistence and removal of access on catalog refresh.

## On device

Open the folder button beside Refresh, or use On device on the connection screen without signing in. Use the upload button to copy audio and video from Files. Only files playable by AVFoundation are accepted. Imported files and their watch history stay on the device.

Download from movie details, individual episodes or the Music tracks list. The phone requests the original with X-Valor-Offline and checks the server SHA-256 ETag before indexing it. Single-play shares and servers with VALOR_DISABLE_OFFLINE enabled decline downloads. Keep Valor open while transferring. Two simultaneous transfers are supported. Cancel or retry from the original title. Interrupted transfers restart from the beginning. Files requiring server transcoding may stream successfully but cannot be saved for offline playback.

On device shows space used by media, available space, ongoing transfers and watch sync status. Removing a copy leaves the source untouched. Downloads and imports remain available on this installation after logout. Remove them before sharing the phone. Downloaded originals are excluded from backup. The saved catalog omits signed playback, detail and thumbnail URLs.

### Watch history

Rebuild and restart the desktop app to enable POST /api/valor/progress. Each encrypted request checks the current session and item access and exchanges up to 128 fingerprints. Mobile history is stored in the desktop application's mobile-progress data directory, separately from the desktop owner's history. Password shares use the server instance, rule, username and fingerprint. Open shares use the installation identifier instead of a username.

Newer timestamps win, including completion and restart events. Keep device clocks aligned. Newer desktop progress can seed the phone. Mobile writes do not change the desktop owner's Continue Watching row. Connect or refresh to pull history. Pending changes survive relaunch and retry every 20 seconds while active. Reconnect using the same host address and username if the session has expired. Older servers still support streaming while progress remains pending. Music playback does not sync video watch positions.

The Stream and Music loopback tests above also verify offline copies, playback, import, removal, pending history after restart, merging older updates and completion. On a physical iPhone, test Files access, cancelling a large download, cold launch in Airplane Mode, reconnecting, and removing copies with Reduce Motion enabled.
