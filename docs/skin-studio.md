# Make a Valor skin

Start with the [seven-skin starter kit](https://github.com/harsheye/valor/releases/download/v1.3.1/Valor-Skins.zip) or open **Settings → Appearance → Export theme**. Keep the original file as a backup. A `.valorskin` file is a ZIP, so you can inspect every part before importing it.

## Pick the right file

| Goal | Edit | How to see the change |
| --- | --- | --- |
| Change the accent, navigation surface, card fill, text or timeline colors | `skin.json` → `colors` | Import the manifest or bundle |
| Describe navigation, bar position and controls | `shell_layout` and `player_layout` in the manifest | Reimport and check the selected renderer. Specialized players draw some controls themselves |
| Change poster density, sidebar width, player notices, dialogs or shelf order | A built-in skin’s local `global.json` override | Switch away from Valor and back |
| Give your bundle a visual identity | Include your original cover and SVG icons alongside the manifest | Show the cover in the bundle README. The desktop player does not automatically replace its icons |

### Make your first palette

1. Unpack a copy of the starter closest to your design. Choose Default for a sidebar, VLC Classic for compact controls, Tissuepaper for a black library with mint accents, Netflix for browsing, YouTube Player for a video-first layout, Cinema for playback, or OLED Black for dark surfaces.
2. In `skin.json`, give the copy a unique lowercase ID, a display name, author and version. Keep the exported field names. Try changing `accent`, `accent_hover`, `scrubber_fill` and `scrubber_knob` together. Use `#RRGGBB` or `#RRGGBBAA`. Check the text, focus ring and hover state against every surface.
3. Import the edited `skin.json` from **Settings → Appearance → Import theme**. Check a library page, settings, and a playing video. A custom import uses the custom renderer path, so it may differ from the built-in skin.
4. From inside your working folder, package the files at the archive root. On macOS, run `zip -r ../my-theme.valorskin skin.json global.json README.md icons` if you included an icons folder. Omit `icons` otherwise. On Windows, select the files inside the folder and compress them to ZIP. Import the ZIP directly if Windows rejects the renamed archive.
5. Import the finished archive from its permanent location. Valor remembers the file path. Keep the editable originals because export writes the manifest, a layout reference and the built-in README, and leaves out extra artwork.

### Try a denser Classic home screen

Select **VLC Classic**. Beside Valor’s `config.toml`, back up any existing `skin-overrides/vlc/global.json`. Merge the following fields into that file. The first row becomes Folders, the shelf style becomes compact, and the tile gap shrinks from 17 to 12 points.

```json
{
  "tokens": { "spacing.tile": 12 },
  "views": {
    "classic_home": ["folders", "continue_watching", "music"],
    "classic_shelves": "compact"
  },
  "player": { "play_icon_scale": 1.1 }
}
```

Refocus the main window. To undo, restore your backup or remove only the override you created and refocus. Overrides must be regular JSON files of at most 64 KiB. If a value is rejected, the last valid layout remains active. The [field reference](https://github.com/harsheye/valor/blob/v1.3.1/assets/skins/README.md) lists limits and the seven supported folders. A custom bundle’s embedded `global.json` is a reference sheet in 1.3.1. Import does not install it as a live override.

### Bring your own icons

Keep your original art in `icons/` with consistent view boxes and optical alignment. An optional `"icons": { "play": "icons/play.svg" }` map records the intended artwork. Include a preview in the README and state the license. Valor 1.3.1 reads the map as metadata. For live replacements, a developer must wire the specific renderer to the artwork and rebuild. Start with `crates/valor-ui/src/icons.rs` for shared icons or `crates/valor-ui/src/skins/vlc/icons.rs` for VLC. An in-app skin cannot change the operating system’s app icon.

Only import trusted archives. Use relative paths, plain JSON and static artwork. Leave out scripts, symlinks, external URLs, credentials and machine-specific paths.

## Copy this into your coding agent

```text
Create a shareable Valor 1.3.1 skin using my attached export and artwork.
Ask me for the name, palette and preferred starting skin if missing.
Work in a new folder. Preserve the original and all unknown manifest fields.
Choose a unique ID. Update the name, author, version and description.
Coordinate the accent, hover, navigation, card, text and scrubber colors.
Check contrast, focus, disabled controls, empty states and narrow windows.
Keep my original icons under icons/ with relative paths, attribution and
a README preview. Record the icon map as metadata. Do not claim it replaces
the live player icons. Flag any change that requires a native renderer.
Create a separate optional global.json override for my chosen built-in
skin. Check each value against Valor’s layout reference. Explain where
to install it, how to refocus the app and how to restore my old layout.
Produce a ZIP named after the skin with the .valorskin extension. Put
skin.json, global.json and README.md at the root alongside icons/.
Validate JSON and archive paths. Test a fresh import, library, player,
hover and focus states if Valor is available. Report untested behavior.
Return the archive, unpacked sources, preview and installation guide.
```
