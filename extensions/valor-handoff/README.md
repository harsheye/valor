# Valor Handoff for macOS

Start a GoFile video in Valor from Chrome, Brave or Chromium. You need Valor 1.3.1 open in its normal window and permission to download the file. This is an unpacked Chromium extension with a local helper. The supplied helper installer is for macOS only.

## Connect once

1. Install Valor in Applications. Extract [Valor-Handoff.zip](https://github.com/harsheye/valor/releases/download/v1.3.1/Valor-Handoff.zip) to a permanent folder.
2. Open `chrome://extensions` or `brave://extensions`. Enable **Developer mode**, choose **Load unpacked**, and select the folder containing `manifest.json`. Copy the 32-letter extension ID shown on the card.
3. In Terminal, open that folder and run the following commands. Paste the ID when prompted.

   ```bash
   read -r EXTENSION_ID
   bash ./install-native-host.sh "$EXTENSION_ID" "/Applications/Valor.app/Contents/MacOS/Valor"
   ```

4. Reload the extension, then open Valor. On GoFile, sign in if required and click **Download** on a video such as an MKV or MP4. Check the extension popup for the result.

## Choose when Valor takes over

Automatic handoff starts enabled. Once the helper forwards a request, the extension asks the browser to cancel the download and remove its history entry. **Sent stream to Valor** confirms delivery only. If you need to keep a local copy, turn off **Send video downloads to Valor** before clicking Download, then choose **Send latest download**. This leaves the browser download alone.

If the popup says the host is unavailable, recheck the ID and app location, rerun the installer, and restart the browser. If the latest item disappeared after the browser worker went idle, trigger the download again. If GoFile returns an HTML page, an expired link or an account restriction, recheck access in the browser. The extension cannot grant Premium access.

## What leaves the browser

The downloads permission exposes download events. The extension filters for HTTPS GoFile video downloads and uses web requests and cookies to supply the URL, Cookie, Referer, Origin and User-Agent when available. Native messaging sends these to the local Valor process. The extension stores the automatic setting locally and keeps captured headers in worker memory for reuse for up to five minutes. Valor limits its header cache to 32 entries with a one-hour lifetime. Treat URLs and headers as private. Never paste them into public issues.

To disconnect, remove the extension and delete the `io.valor.handoff.json` files at the paths printed by the installer. If no other browser uses the helper, remove `~/.valor/native-host/valor-handoff` too.
