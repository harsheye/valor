pub mod badge;
pub mod cast_ui;
pub mod cnx_kit;
pub mod cnx_player;
pub mod cnx_theme;
pub mod components;
pub mod design_tokens;
pub mod hero_preview;
pub mod history;
pub mod icons;
pub mod layout;
mod exclusion_picker;
mod pc_browser;
mod more;
mod pc_selection;
pub mod media_pages;
pub mod media_stats;
pub mod netflix_library;
pub mod music_eq;
pub mod playback_dialog;
mod page_style;
pub mod video_grid;

pub mod player_controller;
pub mod player_ui;
pub mod playlists_tab;
pub mod poster_card;
pub mod search_overlay;
pub mod series_provider;
pub mod servers_page;
pub mod settings_components;
pub mod settings_page;
pub mod shell;
mod showcase;
pub mod motion;
pub mod title_art;
pub mod shell_state;
pub mod shell_tokens;
pub mod skin;
pub mod skin_bundle;
mod skin_layout;
pub use skin_layout::reload_skin_layouts;
pub mod skins;
pub(crate) use skins::vlc::languages::translate as tr;
pub mod spinner;
pub mod texture_cache;
pub mod theme;
pub mod ui_helpers;
pub mod ui_kit;
pub mod dialog_style;
pub mod view_models;

pub use badge::{Badge, BadgeKind};
pub use player_ui::{
    draw_tooltip, EdgeButton, OverlayButton, OverlayButtonStyle, TooltipPlacement,
};
pub use playlists_tab::{render as render_playlists_tab, LibraryCtx};
pub use poster_card::{letter_avatar_color, ListRow, ListRowProps, PosterCard, PosterCardProps};
pub use texture_cache::LruTextureCache;
pub use theme::{Theme, ValorTheme};


