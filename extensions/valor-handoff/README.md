# Valor Handoff for macOS

Start a ZIP or video link in Valor from Chrome, Brave or Chromium. Use the native helper and desktop player from the same build as this extension. Keep Valor open in its normal window and permission to download the file. This is an unpacked Chromium extension with a local helper. The supplied helper installer is for macOS only.

## Connect once

1. Install Valor in Applications. Keep this extension folder in a permanent location.
2. Open `chrome://extensions` or `brave://extensions`. Enable **Developer mode**, choose **Load unpacked**, and select the folder containing `manifest.json`. Copy the 32-letter extension ID shown on the card.
3. In Terminal, open that folder and run the following commands. Paste the ID when prompted.

   ```bash
   read -r EXTENSION_ID
   bash ./install-native-host.sh "$EXTENSION_ID" "/Applications/Valor.app/Contents/MacOS/Valor"
   ```

4. Reload the extension, refresh your open media tabs, then open Valor. Allow site access for direct links. Check the extension popup for the result.

## Choose how to open media

Supported HTTP and HTTPS video, audio and ZIP links open Valor Handoff on the page. Choose **Play in Valor** to send the link or **Download in browser** to save the file. Right-click a link and choose **Open with Valor Handoff…** to open the same chooser manually.

For redirects and script-generated media downloads, Valor opens the chooser on the originating page. Once the page accepts the chooser, Valor cancels the initial transfer. A canceled entry may remain in browser history. Closing the chooser leaves it canceled. **Download in browser** starts a fresh request. If the source tab cannot be identified or the page cannot display the chooser, the original download continues.

Private windows, browser-flagged unsafe downloads, extension-initiated downloads and browser-local blob URLs are excluded from download interception. Sites that require a login, a one-use link or a POST request may require manual handling. If the extension was reloaded, refresh the site before trying again.

The chooser fills **Media filename** from the download or link. For an opaque URL, enter a recognizable filename before playing. **Match on TMDB** suggests a search title from the filename. Search, select a result, then click **Play in Valor**. Episode filenames such as `Show.S02E04.mkv` use TV search and retain the season and episode. TMDB search uses the local helper and Valor’s TMDB settings.

With playback progress enabled, reopening the same meaningful filename restores its saved position across changed URLs. Select the same TMDB match on both handoffs to resume across different release filenames.

**Send latest selection** retries the most recent selection for five minutes, or a newly detected download. For Drive, use Play in Valor from the browser to include the original browser request context. Pasting a link into Valor starts a separate request.

If the popup says the host is unavailable, recheck the ID and app location, rerun the installer, and restart the browser. If the latest item disappeared after the browser worker went idle, trigger the download again. If a site returns an HTML page, an expired link or an account restriction, recheck access in the browser.

## What leaves the browser

The downloads permission exposes download events. The extension filters for HTTP and HTTPS ZIP and media downloads and uses web requests and cookies to supply the URL, Cookie, Referer, Origin and User-Agent when available. Native messaging sends these, the filename, and the selected title and TMDB ID to the local Valor process. Clicking Search sends the entered title to Valor’s configured TMDB lookup service. The extension keeps captured headers in worker memory for reuse for up to five minutes. Valor limits its header cache to 32 entries with a one-hour lifetime. Treat URLs and headers as private. Never paste them into public issues.

To disconnect, remove the extension and delete the `io.valor.handoff.json` files at the paths printed by the installer. If no other browser uses the helper, remove `~/.valor/native-host/valor-handoff` too.
