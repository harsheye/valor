use egui::{Align2, Color32, Painter, Pos2, Response, Sense, Ui, Vec2};
use resvg::{tiny_skia, usvg};

pub use super::icon_data::{is_spacer, svg_bytes, ALL_SVG_ICONS};

/// Legacy enum wrapper kept so existing VLC skin callers compile while every
/// icon is rendered directly from the raw exported files under
/// `assets/vlc/icons/*.svg`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VlcIcon {
    VlcLogo,
    Record,
    Play,
    Pause,
    Stop,
    Prev,
    Next,
    Back10,
    Fwd10,
    Back15,
    Fwd15,
    VolumeHigh,
    VolumeLow,
    VolumeMuted,
    Playlist,
    Queue,
    Loop,
    Shuffle,
    Fullscreen,
    FullscreenExit,
    Subtitles,
    SubtitleAlt,
    Settings,
    PlaybackSettings,
    Preferences,
    Speed,
    Close,
    Menu,
    Effects,
    Pip,
    Back,
    Forward,
    Sidebar,
    SidebarRight,
    Interface,
    MouseCursor,
    Lists,
    Move,
    Home,
    Videos,
    Music,
    Network,
    Recent,
    Add,
    Remove,
    Folder,
    File,
    Open,
    Disc,
    CaptureDevice,
    Swap,
    Hotkeys,
    Paint,
    Info,
    Search,
    Sort,
    Grid,
    List,
    ChevronDown,
    ChevronRight,
    ChevronLeft,
    ChevronUp,
    Playback,
    Video,
    Audio,
    Privacy,
    Plugins,
    Bookmark,
    Bookmarks,
    Chapters,
    Favorite,
    Snapshot,
    Zoom,
    Hdr,
    Quit,
    Replay,
    Divider,
    Minimize,
    Maximize,
    Profile,
    Edit,
    Save,
    Refresh,
}

impl VlcIcon {
    pub const fn svg_name(self) -> &'static str {
        match self {
            Self::VlcLogo => "vlc",
            Self::Record => "record",
            Self::Play => "play",
            Self::Pause => "pause",
            Self::Stop => "stop",
            Self::Prev => "previous",
            Self::Next => "next",
            Self::Back10 => "backward-10-sec",
            Self::Fwd10 => "forward-10-sec",
            Self::Back15 => "backward-15-sec",
            Self::Fwd15 => "forward-15-sec",
            Self::VolumeHigh => "volume-high",
            Self::VolumeLow => "volume-low",
            Self::VolumeMuted => "volume-none",
            Self::Playlist => "playlist",
            Self::Queue => "queue",
            Self::Loop => "repeat-right",
            Self::Shuffle => "shuffle-right",
            Self::Fullscreen => "fullscreen",
            Self::FullscreenExit => "fullscreen-active",
            Self::Subtitles => "subtitles",
            Self::SubtitleAlt => "subtitle",
            Self::Settings => "settings",
            Self::PlaybackSettings => "playback-settings",
            Self::Preferences => "preferences",
            Self::Speed => "speed",
            Self::Close => "close",
            Self::Menu => "more",
            Self::Effects => "preferences",
            Self::Pip => "pip",
            Self::Back => "arrow-left",
            Self::Forward => "arrow-right",
            Self::Sidebar => "sidebar-left",
            Self::SidebarRight => "sidebar-right",
            Self::Interface => "ui",
            Self::MouseCursor => "interface",
            Self::Lists => "lists",
            Self::Move => "move",
            Self::Home => "home",
            Self::Videos => "videos",
            Self::Music => "music",
            Self::Network => "streaming",
            Self::Recent => "recent",
            Self::Add => "add",
            Self::Remove => "remove",
            Self::Folder => "folder",
            Self::File => "file",
            Self::Open => "open",
            Self::Disc => "disc",
            Self::CaptureDevice => "capture-device",
            Self::Swap => "swap",
            Self::Hotkeys => "hotkeys",
            Self::Paint => "paint",
            Self::Info => "info",
            Self::Search => "search",
            Self::Sort => "sort",
            Self::Grid => "grid",
            Self::List => "list",
            Self::ChevronDown => "chevron-down",
            Self::ChevronRight => "chevron-right",
            Self::ChevronLeft => "chevron-left",
            Self::ChevronUp => "chevron-up",
            Self::Playback => "playback",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Privacy => "privacy",
            Self::Plugins => "plugins",
            Self::Bookmark => "bookmark",
            Self::Bookmarks => "bookmarks",
            Self::Chapters => "chapters",
            Self::Favorite => "favorite",
            Self::Snapshot => "snapshot",
            Self::Zoom => "zoom",
            Self::Hdr => "hdr",
            Self::Quit => "quit",
            Self::Replay => "replay",
            Self::Divider => "divider",
            Self::Minimize => "minimize",
            Self::Maximize => "maximize",
            Self::Profile => "profile",
            Self::Edit => "edit",
            Self::Save => "save",
            Self::Refresh => "refresh",
        }
    }

    pub const fn two_tone_svg_name(self) -> Option<&'static str> {
        Some(match self {
            Self::Settings => "settings-two-tone",
            Self::Playlist => "playlist-two-tone",
            Self::Hotkeys => "hotkeys-two-tone",
            Self::Subtitles => "subtitles-two-tone",
            Self::Audio => "audio-two-tone",
            Self::Playback => "playback-two-tone",
            Self::Next => "next-two-tone",
            Self::Stop => "stop-two-tone",
            Self::Prev => "previous-two-tone",
            Self::Refresh => "refresh-two-tone",
            Self::Recent => "recent-two-tone",
            Self::Folder => "folder-two-tone",
            Self::Video => "video-two-tone",
            Self::Network => "streaming-two-tone",
            Self::Loop => "repeat-right-two-tone",
            Self::Shuffle => "shuffle-right-two-tone",
            Self::Profile => "profile-two-tone",
            Self::Info => "info-two-tone",
            Self::File => "file-two-tone",
            Self::Swap => "swap-two-tone",
            Self::Paint => "paint-two-tone",
            Self::Queue => "queue-two-tone",
            Self::Chapters => "chapters-two-tone",
            Self::Bookmarks => "bookmarks-two-tone",
            Self::Favorite => "favorite-two-tone",
            Self::Save => "save-two-tone",
            Self::Disc => "disc-two-tone",
            Self::CaptureDevice => "capture-device-two-tone",
            Self::Plugins => "plugins-two-tone",
            Self::Privacy => "privacy-two-tone",
            Self::Quit => "quit-two-tone",
            Self::Interface => "ui-two-tone",
            _ => return None,
        })
    }
}

fn normalize_key(name: &str) -> &str {
    let key = name.trim().strip_prefix("icons/").unwrap_or(name.trim());
    key.strip_suffix(".svg").unwrap_or(key)
}

struct CachedIcon {
    tex: egui::TextureHandle,
    mono: bool,
}

/// Rasterize an SVG export with 4x supersampling and premultiplied box-filter
/// downsampling so thin 1–1.5px strokes stay sharp with full anti-aliasing at
/// every DPI and icon size.
fn rasterize_svg(bytes: &[u8], px_size: u32) -> Result<(egui::ColorImage, bool), String> {
    let mono = bytes.windows(12).any(|s| s == b"currentColor");
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    let normalized = if mono {
        std::borrow::Cow::Owned(text.replace("currentColor", "white"))
    } else {
        std::borrow::Cow::Borrowed(text)
    };
    let tree = usvg::Tree::from_str(&normalized, &usvg::Options::default())
        .map_err(|e| e.to_string())?;

    let side = px_size.clamp(1, 512);
    const SS: u32 = 4;
    let w = side.checked_mul(SS).ok_or("icon too wide")?;
    let h = side.checked_mul(SS).ok_or("icon too tall")?;
    let mut pixmap = tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| "failed to allocate pixmap".to_string())?;

    let tree_size = tree.size();
    let sx = w as f32 / tree_size.width();
    let sy = h as f32 / tree_size.height();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(sx, sy),
        &mut pixmap.as_mut(),
    );

    let mut pixels = Vec::with_capacity((side * side) as usize);
    let stride = w as usize * 4;
    let samples = (SS * SS) as u16;
    for rows in pixmap.data().chunks_exact(stride * SS as usize) {
        for x in 0..side as usize {
            let mut sum = [0u16; 4];
            let start = x * SS as usize * 4;
            for row in rows.chunks_exact(stride) {
                for rgba in row[start..start + SS as usize * 4].as_chunks::<4>().0 {
                    for (total, ch) in sum.iter_mut().zip(rgba) {
                        *total += u16::from(*ch);
                    }
                }
            }
            let [r, g, b, a] = sum.map(|v| ((v + samples / 2) / samples) as u8);
            pixels.push(Color32::from_rgba_premultiplied(r, g, b, a));
        }
    }
    Ok((
        egui::ColorImage {
            size: [side as usize, side as usize],
            source_size: Vec2::new(side as f32, side as f32),
            pixels,
        },
        mono,
    ))
}

pub fn draw_svg_icon(painter: &Painter, center: Pos2, size: f32, color: Color32, name: &str) {
    let key = normalize_key(name);
    if is_spacer(key) || size <= 0.0 {
        return;
    }
    let ctx = painter.ctx();
    let ppp = ctx.pixels_per_point();
    let px_size = (size * ppp).round().clamp(1.0, 512.0) as u32;
    let id = egui::Id::unique(("vlc-svg-tex", key, px_size));
    let cached = ctx.data(|d| d.get_temp::<Option<std::sync::Arc<CachedIcon>>>(id));
    let entry = match cached {
        Some(v) => v,
        None => {
            let v = svg_bytes(key)
                .ok_or_else(|| "missing SVG".to_owned())
                .and_then(|bytes| rasterize_svg(bytes, px_size))
                .map(|(image, mono)| {
                    let tex = ctx.load_texture(
                        format!("vlc-icon-{key}-{px_size}"),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    std::sync::Arc::new(CachedIcon { tex, mono })
                })
                .map_err(|cause| {
                    tracing::warn!(icon = key, px_size, %cause, "Cannot render VLC icon");
                })
                .ok();
            ctx.data_mut(|d| d.insert_temp(id, v.clone()));
            v
        }
    };
    let color = if key.ends_with("-active") {
        super::palette_from_ctx(ctx).accent
    } else {
        color
    };
    if let Some(entry) = entry {
        let half = size * 0.5;
        let min_x = ((center.x - half) * ppp).round() / ppp;
        let min_y = ((center.y - half) * ppp).round() / ppp;
        let extent = px_size as f32 / ppp;
        let rect = egui::Rect::from_min_size(Pos2::new(min_x, min_y), Vec2::splat(extent));
        let tint = if entry.mono {
            color
        } else {
            Color32::from_white_alpha(color.a())
        };
        painter.image(
            entry.tex.id(),
            rect,
            egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            tint,
        );
    }
    if key == "hdr" {
        painter.text(
            center,
            Align2::CENTER_CENTER,
            "HDR",
            super::fonts::inter_bold(size * 7.47 / 24.),
            color,
        );
    }
}

pub fn draw_svg_icon_recolored(painter:&Painter,center:Pos2,size:f32,fg:Color32,_accent:Color32,name:&str){
    draw_svg_icon(painter,center,size,fg,name);
}

/// Allocate an exact `size × size` layout slot and render an exported SVG icon
/// inside it. Keeps spec icon box dimensions without altering padding or gaps.
pub fn svg_icon(ui: &mut Ui, name: &str, size: f32, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    if ui.is_rect_visible(rect) {
        draw_svg_icon(ui.painter(), rect.center(), size, color, name);
    }
    resp
}

/// Backwards-compatible helper drawing a `VlcIcon` from the corresponding raw
/// SVG file under `assets/vlc/icons/`.
pub fn draw_vlc_icon(
    painter: &Painter,
    center: Pos2,
    size: f32,
    _stroke_w: f32,
    color: Color32,
    icon: VlcIcon,
) {
    draw_svg_icon(painter, center, size, color, icon.svg_name());
}

/// Backwards-compatible helper drawing a two-tone `VlcIcon` from its exported
/// `*-two-tone.svg` file with theme-aware fg/accent recoloring.
pub fn draw_vlc_icon_two_tone(
    painter: &Painter,
    center: Pos2,
    size: f32,
    color: Color32,
    accent: Color32,
    icon: VlcIcon,
) {
    if let Some(name) = icon.two_tone_svg_name() {
        draw_svg_icon_recolored(painter, center, size, color, accent, name);
    } else {
        draw_vlc_icon(painter, center, size, 1.5, color, icon);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_exports_rasterize_cleanly() {
        assert_eq!(ALL_SVG_ICONS.len(), 210);
        for name in ALL_SVG_ICONS {
            let (img, _mono) =
                rasterize_svg(svg_bytes(name).unwrap(), 40).unwrap_or_else(|e| panic!("{name}: {e}"));
            if !is_spacer(name) {
                assert!(
                    img.pixels.iter().any(|p| p.a() > 0),
                    "{name} produced an empty image"
                );
            }
        }
    }
    #[test]
    fn all_vlc_enum_icons_map_to_real_svgs() {
        let icons = [
            VlcIcon::VlcLogo,
            VlcIcon::Record,
            VlcIcon::Play,
            VlcIcon::Pause,
            VlcIcon::Stop,
            VlcIcon::Prev,
            VlcIcon::Next,
            VlcIcon::Back10,
            VlcIcon::Fwd10,
            VlcIcon::Back15,
            VlcIcon::Fwd15,
            VlcIcon::VolumeHigh,
            VlcIcon::VolumeLow,
            VlcIcon::VolumeMuted,
            VlcIcon::Playlist,
            VlcIcon::Queue,
            VlcIcon::Loop,
            VlcIcon::Shuffle,
            VlcIcon::Fullscreen,
            VlcIcon::FullscreenExit,
            VlcIcon::Subtitles,
            VlcIcon::SubtitleAlt,
            VlcIcon::Settings,
            VlcIcon::PlaybackSettings,
            VlcIcon::Preferences,
            VlcIcon::Speed,
            VlcIcon::Close,
            VlcIcon::Menu,
            VlcIcon::Effects,
            VlcIcon::Pip,
            VlcIcon::Back,
            VlcIcon::Forward,
            VlcIcon::Sidebar,
            VlcIcon::SidebarRight,
            VlcIcon::Interface,
            VlcIcon::MouseCursor,
            VlcIcon::Lists,
            VlcIcon::Move,
            VlcIcon::Home,
            VlcIcon::Videos,
            VlcIcon::Music,
            VlcIcon::Network,
            VlcIcon::Recent,
            VlcIcon::Add,
            VlcIcon::Remove,
            VlcIcon::Folder,
            VlcIcon::File,
            VlcIcon::Open,
            VlcIcon::Disc,
            VlcIcon::CaptureDevice,
            VlcIcon::Swap,
            VlcIcon::Hotkeys,
            VlcIcon::Paint,
            VlcIcon::Info,
            VlcIcon::Search,
            VlcIcon::Sort,
            VlcIcon::Grid,
            VlcIcon::List,
            VlcIcon::ChevronDown,
            VlcIcon::ChevronRight,
            VlcIcon::ChevronLeft,
            VlcIcon::ChevronUp,
            VlcIcon::Playback,
            VlcIcon::Video,
            VlcIcon::Audio,
            VlcIcon::Privacy,
            VlcIcon::Plugins,
            VlcIcon::Bookmark,
            VlcIcon::Bookmarks,
            VlcIcon::Chapters,
            VlcIcon::Favorite,
            VlcIcon::Snapshot,
            VlcIcon::Zoom,
            VlcIcon::Hdr,
            VlcIcon::Quit,
            VlcIcon::Replay,
            VlcIcon::Divider,
            VlcIcon::Minimize,
            VlcIcon::Maximize,
            VlcIcon::Profile,
            VlcIcon::Edit,
            VlcIcon::Save,
            VlcIcon::Refresh,
        ];
        for icon in icons {
            assert!(
                svg_bytes(icon.svg_name()).is_some(),
                "VlcIcon::{icon:?} missing SVG {}",
                icon.svg_name()
            );
            if let Some(tt) = icon.two_tone_svg_name() {
                assert!(
                    svg_bytes(tt).is_some(),
                    "VlcIcon::{icon:?} missing two-tone SVG {tt}"
                );
            }
        }
    }

    #[test]
    fn spacers_are_recognized() {
        assert!(is_spacer("icons/0.svg"));
        assert!(is_spacer("0.svg"));
        assert!(is_spacer("icons/check.svg"));
        assert!(!is_spacer("icons/check-active.svg"));
        assert!(!is_spacer("icons/audio-active.svg"));
    }
}
