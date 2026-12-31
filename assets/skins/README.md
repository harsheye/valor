# Skin layout sheets

## Change a layout without rebuilding

In the directory containing Valor's `config.toml`, create one of these files.

- `skin-overrides/default/global.json` for Default or Custom (`amber-dark`)
- `skin-overrides/vlc/global.json` for VLC Classic
- `skin-overrides/netflix/global.json` for Netflix
- `skin-overrides/youtube/global.json` for YouTube Player
- `skin-overrides/cinema/global.json` for Cinema
- `skin-overrides/oled-black/global.json` for OLED Black

Save only the fields you want to change. Switch to another application
and return to Valor's main window to reload, or restart Valor. Delete the
override and refocus to restore the bundled sheet. No import is required.

Each override must be a regular JSON file of at most 64 KiB. If a file
fails validation, Valor keeps the previous working layout for that skin,
shows an error and logs the cause. On a fresh start the fallback is the
bundled layout. Overrides contain data only and cannot load code.

## Bundled defaults

Edit `default/global.json` for Default (also called `amber-dark`),
`vlc/global.json` for VLC Classic, `netflix/global.json` for Netflix,
`youtube/global.json` for YouTube Player, `cinema/global.json` for Cinema,
or `oled-black/global.json` for OLED Black. All inherit `base/global.json`.
Rebuild Valor after editing. Existing JSON manifests and imported bundles
still supply their own colors, icons and player options.

For example, to change video spacing and use the same spacing for square
tiles, merge these keys into the selected sheet, keeping its other tokens.

```json
{
  "tokens": { "spacing.tile": 12 },
  "tiles": { "square_gap": "@spacing.tile" }
}
```

The loader merges tokens by name and component fields individually before
resolving references. Fields accept a literal or a single `@token.name`
reference. A literal stays fixed when tokens change. For colors, use
`palette` to follow the current theme or `#RRGGBB` to fix a color.
For example, setting the `color.chrome` token affects both the sidebar and
header. Set `sidebar.background` to `palette` to exempt just the sidebar.

| Field | Values (sizes in egui points) | Applies to |
| --- | --- | --- |
| `tiles.gap` | 0–32 | Video rows and Classic media grids |
| `tiles.square_gap` | 0–32 | Square gallery tiles and Classic music and folder shelves |
| `sidebar.collapsed_width` | 56–96 | Collapsed navigation rail |
| `action_bar.height` | 40–64 | Shell header and content offset |
| `media.inset`, `media.wide_inset` | 0–48 | Library side padding below and from 1100 points wide. Classic uses the same token at both sizes. |
| `media.grid_gap`, `media.series_poster_gap` | 0–32 | Shared library grids and portrait series grids respectively. Classic shelves use the tile gaps above. |
| `media.poster_min_width` | 120–220 | Preferred minimum poster width. Narrow grids can shrink to one column. |
| `media.episode_gap` | 0–32 | Space between series detail episode tiles |
| `player.play_icon_scale` | 0.8–1.2 | Play and pause glyphs. Button hit areas stay fixed. |
| `player.notice_top` | 0–200 | Shared playback notice offset, reduced in short windows |
| `player.notice_radius`, `player.notice_text_size` | 0–24, 12–18 | Shared notice corners and font size |
| `player.notice_background`, `player.notice_text` | Color | Shared playback notices. VLC's custom track and skip overlays remain separate. |
| `tiles.radius` | 0–24 | Media cards and Classic placeholders and focus borders |
| `tiles.artwork_radius`, `tiles.square_radius` | 0–24 | Classic covers and square shelves. Inherit the tile radius if absent |
| `tiles.title_size` | 12–16 | Media card titles except file explorer rows, and Classic grid titles |
| `tiles.border_width` | 0.5–4 | Media card outline and Classic grid focus border |
| `tiles.title_color`, `tiles.focus_color` | Color | Media titles and focus highlights |
| `sidebar.background`, `action_bar.background` | Color | Navigation surface and shell header |
| `modals.radius`, `modals.notes_radius` | 0–24 | Settings dialogs and release notes respectively |
| `modals.background`, `modals.border_color` | Color | Settings integration, confirmation, shortcuts and release notes dialogs |
| `modals.border_width` | 0–4 | Settings dialog border, with zero hiding it |
| `modals.backdrop_alpha`, `modals.notes_backdrop_alpha` | 0–255 | Black backdrop opacity for dialogs and release notes respectively |

Invalid references, unknown component fields and out-of-range values log
an error and fall back to the base layout. Other skins retain their existing
dimensions. The reference tests in `crates/valor-ui/src/skin_layout.rs`
record the shipped sizes. Update their expectations for intentional changes.
