//! Resolve component references after merging embedded and local sheets.
use parking_lot::RwLock;
use serde::Deserialize;
use std::{collections::HashMap, sync::LazyLock};
use std::{fs, io::Read, path::Path};

const BASE: &str = include_str!("../../../assets/skins/base/global.json");
const DEFAULT: &str = include_str!("../../../assets/skins/default/global.json");
const CLASSIC: &str = include_str!("../../../assets/skins/vlc/global.json");
const TISSUEPAPER: &str = include_str!("../../../assets/skins/tissuepaper/global.json");
const NETFLIX: &str = include_str!("../../../assets/skins/netflix/global.json");
const YOUTUBE: &str = include_str!("../../../assets/skins/youtube/global.json");
const CINEMA: &str = include_str!("../../../assets/skins/cinema/global.json");
const OLED_BLACK: &str = include_str!("../../../assets/skins/oled-black/global.json");

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Layout {
    pub views: Views,
    pub player: PlayerStyle,
    pub media: MediaLayout,
    pub modals: ModalStyle,
    pub tile_gap: f32,
    pub square_gap: f32,
    pub rail_width: f32,
    pub bar_height: f32,
    pub tile_radius: u8,
    pub artwork_radius: u8,
    pub square_radius: u8,
    pub title_size: f32,
    pub border_width: f32,
    pub title_color: Option<egui::Color32>,
    pub focus_color: Option<egui::Color32>,
    pub sidebar_bg: Option<egui::Color32>,
    pub bar_bg: Option<egui::Color32>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Size {
    Value(f32),
    Token(String),
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Tiles {
    gap: Option<Size>,
    square_gap: Option<Size>,
    radius: Option<Size>,
    artwork_radius: Option<Size>,
    square_radius: Option<Size>,
    title_size: Option<Size>,
    border_width: Option<Size>,
    title_color: Option<String>,
    focus_color: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Sidebar {
    collapsed_width: Option<Size>,
    background: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct ActionBar {
    height: Option<Size>,
    background: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct ModalSheet {
    radius: Option<Size>,
    notes_radius: Option<Size>,
    background: Option<String>,
    border_color: Option<String>,
    border_width: Option<Size>,
    backdrop_alpha: Option<Size>,
    notes_backdrop_alpha: Option<Size>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ModalStyle {
    radius: u8,
    notes_radius: u8,
    background: Option<egui::Color32>,
    border_color: Option<egui::Color32>,
    border_width: f32,
    backdrop_alpha: u8,
    notes_backdrop_alpha: u8,
}

impl ModalStyle {
    fn frame(self, fill: egui::Color32, edge: egui::Color32, radius: u8) -> egui::Frame {
        egui::Frame::new()
            .fill(self.background.unwrap_or(fill))
            .stroke(egui::Stroke::new(
                self.border_width,
                self.border_color.unwrap_or(edge),
            ))
            .corner_radius(radius)
            .inner_margin(22)
    }

    pub fn dialog(self, id: egui::Id, tokens: &crate::shell_tokens::ShellTokens) -> egui::Modal {
        egui::Modal::new(id)
            .backdrop_color(egui::Color32::from_black_alpha(self.backdrop_alpha))
            .frame(self.frame(tokens.card_fill, tokens.card_border, self.radius))
    }

    pub fn release_notes(self, fill: egui::Color32, edge: egui::Color32) -> egui::Modal {
        egui::Modal::new(egui::Id::unique("valor_whats_new_modal"))
            .backdrop_color(egui::Color32::from_black_alpha(self.notes_backdrop_alpha))
            .frame(self.frame(fill, edge, self.notes_radius))
    }
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct MediaSheet {
    inset: Option<Size>,
    wide_inset: Option<Size>,
    grid_gap: Option<Size>,
    series_poster_gap: Option<Size>,
    episode_gap: Option<Size>,
    poster_min_width: Option<Size>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MediaLayout {
    inset: f32,
    wide_inset: f32,
    grid_gap: f32,
    series_poster_gap: f32,
    pub episode_gap: f32,
    poster_min_width: f32,
}

impl MediaLayout {
    pub fn page_inset(self, width: f32) -> f32 {
        let inset = if width >= 1100. {
            self.wide_inset
        } else {
            self.inset
        };
        inset.min((width - 1.).max(0.) / 2.)
    }

    pub fn grid(self, width: f32, posters: bool, series: bool, netflix: bool) -> (usize, f32, f32) {
        let gap = if posters && series {
            self.series_poster_gap
        } else {
            self.grid_gap
        };
        let (min, max) = match (posters, netflix, series) {
            (true, _, _) => (self.poster_min_width, if netflix { 225. } else { 240. }),
            (_, true, _) => (210., 380.),
            (_, _, true) => (206., 400.),
            _ => (190., 400.),
        };
        let columns = (((width + gap) / (min + gap)).floor() as usize).max(1);
        let card = crate::ui_kit::tile_width(width, columns, gap).min(max);
        (columns, card, gap)
    }
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct PlayerSheet {
    play_icon_scale: Option<Size>,
    notice_top: Option<Size>,
    notice_radius: Option<Size>,
    notice_text_size: Option<Size>,
    notice_background: Option<String>,
    notice_text: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PlayerStyle {
    pub play_icon_scale: f32,
    notice_top: f32,
    pub notice_radius: u8,
    pub notice_text_size: f32,
    pub notice_background: Option<egui::Color32>,
    pub notice_text: Option<egui::Color32>,
}

impl PlayerStyle {
    pub fn notice_offset(self, height: f32) -> f32 {
        self.notice_top.min(height - 44.).max(0.)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Shelf {
    ContinueWatching,
    Music,
    Folders,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ShelfStyle {
    Square,
    Compact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Views {
    pub gallery: crate::shell_state::GalleryLayout,
    pub classic_home: [Shelf; 3],
    pub classic_shelves: ShelfStyle,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct ViewSheet {
    gallery: Option<crate::shell_state::GalleryLayout>,
    classic_home: Option<[Shelf; 3]>,
    classic_shelves: Option<ShelfStyle>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Sheet {
    views: ViewSheet,
    player: PlayerSheet,
    media: MediaSheet,
    modals: ModalSheet,
    tokens: HashMap<String, Size>,
    tiles: Tiles,
    sidebar: Sidebar,
    action_bar: ActionBar,
}

fn resolve(overlay: &str) -> Result<Layout, String> {
    let skin: Sheet = serde_json::from_str(overlay).map_err(|e| e.to_string())?;
    resolve_sheet(skin)
}

fn resolve_sheet(skin: Sheet) -> Result<Layout, String> {
    let mut base: Sheet = serde_json::from_str(BASE).map_err(|e| e.to_string())?;
    base.tokens.extend(skin.tokens);
    let color = |field: &str, input: Option<String>| {
        let raw = input.ok_or_else(|| format!("missing {field}"))?;
        let value = match raw.strip_prefix('@') {
            Some(key) => match base.tokens.get(key) {
                Some(Size::Token(value)) => value.as_str(),
                _ => return Err(format!("{field}: invalid color token {key}")),
            },
            None => raw.as_str(),
        };
        if value == "palette" {
            return Ok(None);
        }
        if let Some(hex) = value.strip_prefix('#') {
            if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Ok(crate::skin::parse_hex_color(value));
            }
        }
        Err(format!("{field}: expected palette or #RRGGBB"))
    };
    let size = |field: &str, input: Option<Size>, min: f32, max: f32| {
        let value = match input {
            Some(Size::Value(v)) => v,
            Some(Size::Token(key)) => key
                .strip_prefix('@')
                .and_then(|name| match base.tokens.get(name) {
                    Some(Size::Value(n)) => Some(*n),
                    _ => None,
                })
                .ok_or_else(|| format!("{field}: invalid size token {key}"))?,
            None => return Err(format!("missing {field}")),
        };
        (min..=max)
            .contains(&value)
            .then_some(value)
            .ok_or_else(|| format!("{field}: {value} outside {min}..={max}"))
    };
    let radius = size(
        "tiles.radius",
        skin.tiles.radius.or(base.tiles.radius),
        0.,
        24.,
    )?;
    let variant = |name, input: Option<Size>| {
        size(name, Some(input.unwrap_or(Size::Value(radius))), 0., 24.).map(|v| v.round() as u8)
    };
    let m = skin.modals;
    let b = base.modals;
    let media = skin.media;
    let defaults = base.media;
    let p = skin.player;
    let fallback = base.player;
    let order = skin.views.classic_home.or(base.views.classic_home)
        .ok_or("missing views.classic_home")?;
    if order.iter().enumerate().any(|(i, shelf)| order[..i].contains(shelf)) {
        return Err("views.classic_home must include each shelf exactly once".into());
    }
    Ok(Layout {
        views: Views {
            gallery: skin.views.gallery.or(base.views.gallery).ok_or("missing views.gallery")?,
            classic_home: order,
            classic_shelves: skin.views.classic_shelves.or(base.views.classic_shelves)
                .ok_or("missing views.classic_shelves")?,
        },
        player: PlayerStyle {
            play_icon_scale: size(
                "player.play_icon_scale",
                p.play_icon_scale.or(fallback.play_icon_scale),
                0.8,
                1.2,
            )?,
            notice_top: size(
                "player.notice_top",
                p.notice_top.or(fallback.notice_top),
                0.,
                200.,
            )?,
            notice_radius: size(
                "player.notice_radius",
                p.notice_radius.or(fallback.notice_radius),
                0.,
                24.,
            )?
            .round() as u8,
            notice_text_size: size(
                "player.notice_text_size",
                p.notice_text_size.or(fallback.notice_text_size),
                12.,
                18.,
            )?,
            notice_background: color(
                "player.notice_background",
                p.notice_background.or(fallback.notice_background),
            )?,
            notice_text: color("player.notice_text", p.notice_text.or(fallback.notice_text))?,
        },
        media: MediaLayout {
            inset: size("media.inset", media.inset.or(defaults.inset), 0., 48.)?,
            wide_inset: size(
                "media.wide_inset",
                media.wide_inset.or(defaults.wide_inset),
                0.,
                48.,
            )?,
            grid_gap: size(
                "media.grid_gap",
                media.grid_gap.or(defaults.grid_gap),
                0.,
                32.,
            )?,
            series_poster_gap: size(
                "media.series_poster_gap",
                media.series_poster_gap.or(defaults.series_poster_gap),
                0.,
                32.,
            )?,
            episode_gap: size(
                "media.episode_gap",
                media.episode_gap.or(defaults.episode_gap),
                0.,
                32.,
            )?,
            poster_min_width: size(
                "media.poster_min_width",
                media.poster_min_width.or(defaults.poster_min_width),
                120.,
                220.,
            )?,
        },
        modals: ModalStyle {
            radius: size("modals.radius", m.radius.or(b.radius), 0., 24.)?.round() as u8,
            notes_radius: size(
                "modals.notes_radius",
                m.notes_radius.or(b.notes_radius),
                0.,
                24.,
            )?
            .round() as u8,
            background: color("modals.background", m.background.or(b.background))?,
            border_color: color("modals.border_color", m.border_color.or(b.border_color))?,
            border_width: size(
                "modals.border_width",
                m.border_width.or(b.border_width),
                0.,
                4.,
            )?,
            backdrop_alpha: size(
                "modals.backdrop_alpha",
                m.backdrop_alpha.or(b.backdrop_alpha),
                0.,
                255.,
            )?
            .round() as u8,
            notes_backdrop_alpha: size(
                "modals.notes_backdrop_alpha",
                m.notes_backdrop_alpha.or(b.notes_backdrop_alpha),
                0.,
                255.,
            )?
            .round() as u8,
        },
        tile_radius: radius.round() as u8,
        artwork_radius: variant(
            "tiles.artwork_radius",
            skin.tiles.artwork_radius.or(base.tiles.artwork_radius),
        )?,
        square_radius: variant(
            "tiles.square_radius",
            skin.tiles.square_radius.or(base.tiles.square_radius),
        )?,
        title_size: size(
            "tiles.title_size",
            skin.tiles.title_size.or(base.tiles.title_size),
            12.,
            16.,
        )?,
        border_width: size(
            "tiles.border_width",
            skin.tiles.border_width.or(base.tiles.border_width),
            0.5,
            4.,
        )?,
        title_color: color(
            "tiles.title_color",
            skin.tiles.title_color.or(base.tiles.title_color),
        )?,
        focus_color: color(
            "tiles.focus_color",
            skin.tiles.focus_color.or(base.tiles.focus_color),
        )?,
        sidebar_bg: color(
            "sidebar.background",
            skin.sidebar.background.or(base.sidebar.background),
        )?,
        bar_bg: color(
            "action_bar.background",
            skin.action_bar.background.or(base.action_bar.background),
        )?,
        tile_gap: size("tiles.gap", skin.tiles.gap.or(base.tiles.gap), 0., 32.)?,
        square_gap: size(
            "tiles.square_gap",
            skin.tiles.square_gap.or(base.tiles.square_gap),
            0.,
            32.,
        )?,
        rail_width: size(
            "sidebar.collapsed_width",
            skin.sidebar
                .collapsed_width
                .or(base.sidebar.collapsed_width),
            56.,
            96.,
        )?,
        bar_height: size(
            "action_bar.height",
            skin.action_bar.height.or(base.action_bar.height),
            40.,
            64.,
        )?,
    })
}

const LEGACY: Layout = Layout {
    views: Views {
        gallery: crate::shell_state::GalleryLayout::River,
        classic_home: [Shelf::ContinueWatching, Shelf::Music, Shelf::Folders],
        classic_shelves: ShelfStyle::Square,
    },
    player: PlayerStyle {
        play_icon_scale: 1.,
        notice_top: 74.,
        notice_radius: 14,
        notice_text_size: 13.5,
        notice_background: None,
        notice_text: None,
    },
    media: MediaLayout {
        inset: 20.,
        wide_inset: 28.,
        grid_gap: 16.,
        series_poster_gap: 18.,
        episode_gap: 14.,
        poster_min_width: 152.,
    },
    modals: ModalStyle {
        radius: 14,
        notes_radius: 14,
        background: None,
        border_color: None,
        border_width: 1.,
        backdrop_alpha: 175,
        notes_backdrop_alpha: 192,
    },
    tile_radius: 4,
    artwork_radius: 4,
    square_radius: 4,
    title_size: 13.,
    border_width: 1.,
    title_color: None,
    focus_color: None,
    sidebar_bg: None,
    bar_bg: None,
    tile_gap: 8.,
    square_gap: 16.,
    rail_width: crate::layout::RAIL_W,
    bar_height: crate::shell_tokens::dimensions::TITLEBAR_HEIGHT,
};

fn load(id: &str, overlay: &str) -> Layout {
    resolve(overlay).unwrap_or_else(|error| {
        tracing::error!(skin = id, %error, "Invalid global.json layout");
        resolve("{}").unwrap_or(LEGACY)
    })
}

const MAX_BYTES: u64 = 64 * 1024;

// Only fixed, built-in IDs reach the filesystem. Bundles cannot choose a path.
fn read_override(path: &Path, builtin: &str) -> Result<Layout, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return resolve(builtin),
        Err(e) => return Err(e.to_string()),
    };
    if !metadata.is_file() || metadata.len() > MAX_BYTES {
        return Err("expected a regular global.json of at most 64 KiB".into());
    }
    let mut data = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut data))
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > MAX_BYTES {
        return Err("global.json exceeds 64 KiB".into());
    }
    // Sheet sections are flat maps. Merge their fields independently, including
    // tokens, so a local token can change an inherited component reference.
    type Sections = HashMap<String, serde_json::Map<String, serde_json::Value>>;
    let local: Sections = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    let mut merged: serde_json::Value = serde_json::from_str(builtin).map_err(|e| e.to_string())?;
    for (section, fields) in local {
        if fields.values().any(serde_json::Value::is_null) {
            return Err(format!("null override in {section}"));
        }
        if merged[&section].is_null() {
            merged[&section] = serde_json::Value::Object(fields);
        } else {
            merged[&section]
                .as_object_mut()
                .ok_or("invalid section")?
                .extend(fields);
        }
    }
    resolve_sheet(serde_json::from_value(merged).map_err(|e| e.to_string())?)
}

static AMBER: LazyLock<RwLock<Layout>> = LazyLock::new(|| RwLock::new(load("default", DEFAULT)));
static VLC: LazyLock<RwLock<Layout>> = LazyLock::new(|| RwLock::new(load("vlc", CLASSIC)));
static TISSUEPAPER_LAYOUT: LazyLock<RwLock<Layout>> =
    LazyLock::new(|| RwLock::new(load("tissuepaper", TISSUEPAPER)));
static NETFLIX_LAYOUT: LazyLock<RwLock<Layout>> =
    LazyLock::new(|| RwLock::new(load("netflix", NETFLIX)));
static YOUTUBE_LAYOUT: LazyLock<RwLock<Layout>> =
    LazyLock::new(|| RwLock::new(load("youtube", YOUTUBE)));
static CINEMA_LAYOUT: LazyLock<RwLock<Layout>> =
    LazyLock::new(|| RwLock::new(load("cinema", CINEMA)));
static OLED_BLACK_LAYOUT: LazyLock<RwLock<Layout>> =
    LazyLock::new(|| RwLock::new(load("oled-black", OLED_BLACK)));

fn refresh(root: &Path, id: &str, builtin: &str, active: &RwLock<Layout>) -> bool {
    match read_override(&root.join(id).join("global.json"), builtin) {
        Ok(next) => {
            let mut current = active.write();
            if *current != next {
                *current = next;
                tracing::info!(skin = id, "Updated skin layout");
            }
            true
        }
        Err(error) => {
            tracing::warn!(skin = id, %error, "Keeping previous skin layout");
            false
        }
    }
}

/// Called on startup and focus gain. An invalid sheet leaves its last good layout active.
pub fn reload_skin_layouts() -> bool {
    let Some(dirs) = directories::ProjectDirs::from("com", "valor", "Valor") else {
        tracing::warn!("Cannot locate the skin configuration directory");
        return false;
    };
    let root = dirs.config_dir().join("skin-overrides");
    let amber = refresh(&root, "default", DEFAULT, &AMBER);
    let classic = refresh(&root, "vlc", CLASSIC, &VLC);
    let tissuepaper = refresh(&root, "tissuepaper", TISSUEPAPER, &TISSUEPAPER_LAYOUT);
    let netflix = refresh(&root, "netflix", NETFLIX, &NETFLIX_LAYOUT);
    let youtube = refresh(&root, "youtube", YOUTUBE, &YOUTUBE_LAYOUT);
    let cinema = refresh(&root, "cinema", CINEMA, &CINEMA_LAYOUT);
    let oled = refresh(&root, "oled-black", OLED_BLACK, &OLED_BLACK_LAYOUT);
    amber && classic && tissuepaper && netflix && youtube && cinema && oled
}

pub(crate) fn for_skin(id: &str) -> Layout {
    if id.eq_ignore_ascii_case("vlc") {
        *VLC.read()
    } else if id.eq_ignore_ascii_case("tissuepaper") {
        *TISSUEPAPER_LAYOUT.read()
    } else if id.eq_ignore_ascii_case("netflix") {
        *NETFLIX_LAYOUT.read()
    } else if id.eq_ignore_ascii_case("youtube") {
        *YOUTUBE_LAYOUT.read()
    } else if id.eq_ignore_ascii_case("cinema") {
        *CINEMA_LAYOUT.read()
    } else if id.eq_ignore_ascii_case("oled-black") {
        *OLED_BLACK_LAYOUT.read()
    } else if id.eq_ignore_ascii_case("default") || id.eq_ignore_ascii_case("amber-dark") {
        *AMBER.read()
    } else {
        LEGACY
    }
}

/// Returns the effective `global.json` sheet text for export (local override if present,
/// otherwise the bundled sheet for built-in skins, or `base/global.json`).
pub(crate) fn global_sheet_json(id: &str) -> String {
    let key = if id.eq_ignore_ascii_case("vlc") {
        Some(("vlc", CLASSIC))
    } else if id.eq_ignore_ascii_case("tissuepaper") {
        Some(("tissuepaper", TISSUEPAPER))
    } else if id.eq_ignore_ascii_case("netflix") {
        Some(("netflix", NETFLIX))
    } else if id.eq_ignore_ascii_case("youtube") {
        Some(("youtube", YOUTUBE))
    } else if id.eq_ignore_ascii_case("cinema") {
        Some(("cinema", CINEMA))
    } else if id.eq_ignore_ascii_case("oled-black") {
        Some(("oled-black", OLED_BLACK))
    } else if id.eq_ignore_ascii_case("default") || id.eq_ignore_ascii_case("amber-dark") {
        Some(("default", DEFAULT))
    } else {
        None
    };
    if let Some((folder, builtin)) = key {
        if let Some(dirs) = directories::ProjectDirs::from("com", "valor", "Valor") {
            let path = dirs.config_dir().join("skin-overrides").join(folder).join("global.json");
            if let Ok(meta) = fs::symlink_metadata(&path) {
                if meta.is_file() && meta.len() <= MAX_BYTES {
                    if let Ok(raw) = fs::read_to_string(&path) {
                        if read_override(&path, builtin).is_ok() {
                            return raw;
                        }
                    }
                }
            }
        }
        return builtin.to_string();
    }
    BASE.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skin_views_validate_order_and_variants() {
        let sheet = r#"{"views":{"gallery":"square","classic_home":["folders","continue_watching","music"],"classic_shelves":"compact"}}"#;
        let views = resolve(sheet).unwrap().views;
        assert_eq!(views.gallery, crate::shell_state::GalleryLayout::Square);
        assert_eq!(views.classic_shelves, ShelfStyle::Compact);
        assert_eq!(views.classic_home, [Shelf::Folders, Shelf::ContinueWatching, Shelf::Music]);
        for bad in [
            r#"{"views":{"classic_home":["music","music","folders"]}}"#,
            r#"{"views":{"classic_home":["music","folders"]}}"#,
            r#"{"views":{"gallery":"unsupported"}}"#,
        ] {
            assert!(resolve(bad).is_err());
        }
    }

    #[test]
    fn runtime_skin_reloads_inherits_and_recovers() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let active = RwLock::new(LEGACY);
        let reload = || refresh(root, "vlc", CLASSIC, &active);
        assert!(reload());
        let shipped = *active.read();
        fs::create_dir(root.join("vlc")).unwrap();
        let file = root.join("vlc/global.json");
        fs::write(
            &file,
            r#"{"tokens":{"spacing.tile":22},"tiles":{"square_radius":3}}"#,
        )
        .unwrap();
        assert!(reload());
        let changed = *active.read();
        assert_eq!(
            changed,
            Layout {
                tile_gap: 22.,
                square_radius: 3,
                ..shipped
            }
        );
        for bad in [
            "{",
            r#"{"tiles":{"radius":null}}"#,
            r#"{"tiles":{"gap":"@missing"}}"#,
            r#"{"unknown":{}}"#,
            r#"{"player":{"play_icon_scale":9}}"#,
        ] {
            fs::write(&file, bad).unwrap();
            assert!(!reload());
            assert_eq!(*active.read(), changed);
        }
        fs::write(&file, vec![b' '; MAX_BYTES as usize + 1]).unwrap();
        assert!(!reload());
        assert_eq!(*active.read(), changed);
        fs::remove_file(file).unwrap();
        assert!(reload());
        assert_eq!(*active.read(), shipped);
    }

    #[test]
    fn global_layout_preserves_reference_skins() {
        assert_eq!(resolve(DEFAULT).unwrap(), LEGACY);
        assert_eq!(for_skin("amber-dark"), for_skin("default"));
        assert_eq!(
            resolve(CLASSIC).unwrap(),
            Layout {
                media: MediaLayout {
                    wide_inset: 20.,
                    ..LEGACY.media
                },
                modals: ModalStyle {
                    notes_radius: 10,
                    ..LEGACY.modals
                },
                tile_gap: 17.,
                square_gap: 16.,
                rail_width: 60.,
                bar_height: 40.,
                tile_radius: 8,
                artwork_radius: 9,
                square_radius: 6,
                title_size: 15.,
                border_width: 2.,
                ..LEGACY
            }
        );
        assert_eq!(for_skin("VLC"), resolve(CLASSIC).unwrap());
        assert_eq!(for_skin("tissuepaper"), resolve(TISSUEPAPER).unwrap());
        assert_eq!(for_skin("Tissuepaper"), for_skin("tissuepaper"));
        assert_eq!(
            for_skin("netflix"),
            Layout {
                tile_radius: 6,
                artwork_radius: 6,
                square_radius: 6,
                ..LEGACY
            }
        );
        assert_eq!(for_skin("Netflix"), for_skin("netflix"));
        assert_eq!(
            for_skin("youtube"),
            Layout {
                tile_radius: 10,
                artwork_radius: 10,
                square_radius: 10,
                ..LEGACY
            }
        );
        assert_eq!(for_skin("YouTube"), for_skin("youtube"));
        assert_eq!(for_skin("cinema"), LEGACY);
        assert_eq!(for_skin("Cinema"), for_skin("cinema"));
        assert_eq!(for_skin("oled-black"), LEGACY);
        assert_eq!(for_skin("OLED-BLACK"), for_skin("oled-black"));
        assert_eq!(for_skin("unknown-skin"), LEGACY);
    }

    #[test]
    fn player_sheet_bounds_icons_and_notices() {
        let style = resolve(
            r##"{"tokens":{"scale.play_icon":1.1,"type.notice":15},
            "player":{"notice_top":120,"notice_background":"#123456","notice_radius":8}}"##,
        )
        .unwrap()
        .player;
        assert_eq!(style.play_icon_scale, 1.1);
        assert_eq!(style.notice_text_size, 15.);
        assert_eq!(style.notice_radius, 8);
        assert_eq!(
            style.notice_background,
            Some(egui::Color32::from_rgb(18, 52, 86))
        );
        assert_eq!(style.notice_offset(720.), 120.);
        assert_eq!(style.notice_offset(100.), 56.);
        assert_eq!(style.notice_offset(32.), 0.);
        assert!(resolve(r#"{"player":{"play_icon_scale":3}}"#).is_err());
        assert_eq!(for_skin("cinema").player, LEGACY.player);
    }

    #[test]
    fn media_sheet_bounds_grids_and_inherits_spacing() {
        let media = resolve(r#"{"tokens":{"spacing.library":24},"media":{"series_poster_gap":"@spacing.library","poster_min_width":180}}"#).unwrap().media;
        assert_eq!(media.grid(588., true, true, false), (3, 180., 24.));
        assert_eq!(media.grid(587., true, false, false).0, 2);
        assert_eq!(media.page_inset(1099.), 20.);
        assert_eq!(media.page_inset(1100.), 28.);
        assert_eq!(for_skin("vlc").media.page_inset(1100.), 20.);
        assert!(resolve(r#"{"media":{"poster_min_width":0}}"#).is_err());
        for width in [1., 80., 310., 960., 5120.] {
            for posters in [false, true] {
                for series in [false, true] {
                    let (n, card, gap) = media.grid(width, posters, series, false);
                    assert!(card > 0. && card * n as f32 + gap * (n - 1) as f32 <= width + 0.01);
                }
            }
        }
    }

    #[test]
    fn modal_sheet_preserves_palette_and_resolves_frame_overrides() {
        use egui::Color32;
        let default = for_skin("amber-dark").modals;
        let original = default.frame(Color32::WHITE, Color32::BLACK, default.radius);
        assert_eq!(original.fill, Color32::WHITE);
        assert_eq!(original.stroke.color, Color32::BLACK);
        let custom = resolve(
            r##"{"tokens":{"shape.modal_radius":7,"color.modal":"#112233"},
            "modals":{"border_width":2,"border_color":"#ffffff","backdrop_alpha":128}}"##,
        )
        .unwrap()
        .modals;
        let frame = custom.frame(Color32::BLACK, Color32::BLACK, custom.notes_radius);
        assert_eq!(frame.fill, Color32::from_rgb(17, 34, 51));
        assert_eq!(frame.stroke, egui::Stroke::new(2., Color32::WHITE));
        assert_eq!(frame.corner_radius, egui::CornerRadius::same(7));
        assert_eq!(
            (custom.backdrop_alpha, custom.notes_backdrop_alpha),
            (128, 192)
        );
        assert!(resolve(r#"{"modals":{"backdrop_alpha":256}}"#).is_err());
    }

    #[test]
    fn global_layout_styles_inherit_and_override_independently() {
        let sheet = r##"{"tokens":{"color.chrome":"#112233","shape.tile_radius":10,
            "type.tile_title":14,"border.tile":1.5},"sidebar":{"background":"palette"},
            "tiles":{"focus_color":"@color.chrome","title_color":"#ffffff"}}"##;
        let layout = resolve(sheet).unwrap();
        assert_eq!(layout.bar_bg, Some(egui::Color32::from_rgb(17, 34, 51)));
        assert_eq!(layout.focus_color, layout.bar_bg);
        assert_eq!((layout.artwork_radius, layout.square_radius), (10, 10));
        assert_eq!(layout.sidebar_bg, None);
        assert_eq!(layout.title_color, Some(egui::Color32::WHITE));
        assert_eq!(
            (layout.tile_radius, layout.title_size, layout.border_width),
            (10, 14., 1.5)
        );
        for bad in [
            r#"{"tiles":{"title_color":"@size.bar"}}"#,
            r#"{"tiles":{"radius":"@color.title"}}"#,
            r#"{"tiles":{"border_width":0}}"#,
            r#"{"tiles":{"title_size":99}}"#,
            r##"{"sidebar":{"background":"#aébbb"}}"##,
        ] {
            assert!(resolve(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn global_layout_merges_before_resolving() {
        let sheet = r#"{"tokens":{"spacing.tile":12},"tiles":{"square_gap":"@spacing.tile"},"action_bar":{"height":48}}"#;
        let layout = resolve(sheet).unwrap();
        assert_eq!(
            (layout.tile_gap, layout.square_gap, layout.bar_height),
            (12., 12., 48.)
        );
        assert_eq!(layout.rail_width, LEGACY.rail_width);
        assert!(resolve(r#"{"tiles":{"gap":"@missing"}}"#).is_err());
        assert!(resolve(r#"{"sidebar":{"collapsed_width":-1}}"#).is_err());
        assert!(resolve(r#"{"tiles":{"gapp":12}}"#).is_err());
        assert_eq!(load("broken", "{"), LEGACY);
    }
}
