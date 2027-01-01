# Valor Handoff for macOS

Start a ZIP or video link in Valor from Chrome, Brave or Chromium. You need Valor 1.3.1 open in its normal window and permission to download the file. This is an unpacked Chromium extension with a local helper. The supplied helper installer is for macOS only.

## Connect once

1. Install Valor in Applications. Keep this extension folder in a permanent location.
2. Open `chrome://extensions` or `brave://extensions`. Enable **Developer mode**, choose **Load unpacked**, and select the folder containing `manifest.json`. Copy the 32-letter extension ID shown on the card.
3. In Terminal, open that folder and run the following commands. Paste the ID when prompted.

   ```bash
   read -r EXTENSION_ID
   bash ./install-native-host.sh "$EXTENSION_ID" "/Applications/Valor.app/Contents/MacOS/Valor"
   ```

4. Reload the extension, refresh your open media tabs, then open Valor. Allow access to the sites where you want the chooser, then click a ZIP or video link. Check the extension popup for the result.

## Choose when Valor takes over

Click a ZIP, video, or marked download link on an HTTP or HTTPS page to open the chooser. **Play in Valor** sends the link to the running player. **Download in browser** starts a browser download. Cancel or press Escape to dismiss the chooser. If playback handoff fails, the chooser stays open so you can retry or select Download.

For an embedded video or a link with an opaque address, right-click and choose **Open with Valor Handoff…**.

For a download started outside a supported link click, such as through the browser context menu, **Send latest download** in the extension popup can also open a detected file in Valor. The browser download continues in that case.

If the popup says the host is unavailable, recheck the ID and app location, rerun the installer, and restart the browser. If the latest item disappeared after the browser worker went idle, trigger the download again. If a site returns an HTML page, an expired link or an account restriction, recheck access in the browser.

## What leaves the browser

The downloads permission exposes download events. The extension filters for HTTP and HTTPS ZIP and media downloads and uses web requests and cookies to supply the URL, Cookie, Referer, Origin and User-Agent when available. Native messaging sends these to the local Valor process. The extension keeps captured headers in worker memory for reuse for up to five minutes. Valor limits its header cache to 32 entries with a one-hour lifetime. Treat URLs and headers as private. Never paste them into public issues.

To disconnect, remove the extension and delete the `io.valor.handoff.json` files at the paths printed by the installer. If no other browser uses the helper, remove `~/.valor/native-host/valor-handoff` too.
