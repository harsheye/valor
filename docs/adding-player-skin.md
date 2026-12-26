# Adding a Player Skin to Valor

Valor's player UI is decoupled from the playback engine (`valor-player`) through two abstractions in `valor-ui`:

1. **`PlayerController`** (`crates/valor-ui/src/player_controller.rs`) — Wraps `PlayerSnapshot`, `PlayerUiState`, and `PlayerCommand` into a uniform interface of playback state, commands (`play`, `pause`, `toggle`, `seek`, `skip`, `set_volume`, `set_muted`, `set_speed`, `set_audio`, `set_subtitle`, `play_item`, `next`, `toggle_fullscreen`, `exit`), and events (`TimeUpdate`, `Ended`, `ItemChanged`, `TracksChanged`).
2. **`PlayerSkin` & `SkinHost`** (`crates/valor-ui/src/skins/mod.rs`) — A trait and global registry (`register_skin`, `get_skin`, `list_skins`) that mounts the active skin over the video surface and unmounts it on switch without interrupting playback. Unknown skin IDs select the default skin. In builds with panic unwinding, `SkinHost` also attempts to render the default skin if custom rendering panics. Mount and unmount run outside that handler. Release builds use `panic = "abort"`, so a panic terminates the process.

## Steps to Add a New Skin

1. Create a folder under `crates/valor-ui/src/skins/<your_skin>/` with `mod.rs` (and optional `tokens.rs`, `icons.rs`, `panels.rs`).
2. Implement `PlayerSkin`:
   ```rust
   use crate::player_controller::PlayerController;
   use crate::skins::PlayerSkin;

   pub struct MySkin;

   impl PlayerSkin for MySkin {
       fn id(&self) -> &'static str { "my_skin" }
       fn name(&self) -> &'static str { "My Skin" }

       fn mount(&self, ctx: &egui::Context) { /* initialize temp state */ }

       fn render(&self, container: &mut egui::Ui, controller: &mut PlayerController<'_>) {
           if let Some(shape) = controller.take_video_shape() {
               container.painter().add(shape);
           }
           // Draw your overlay controls using controller state and commands.
       }

       fn unmount(&self, ctx: &egui::Context) { /* clean up temp state */ }
   }
   ```
3. Register it in `crates/valor-ui/src/skins/mod.rs` inside `registry()` (or call `valor_ui::skins::register_skin(Arc::new(MySkin))` at startup).
4. Wire the skin selection in `crates/valor-app/src/shell_app.rs` (for example, `CinemaSkin` is activated when `state.settings.skin_id == "netflix"`).
