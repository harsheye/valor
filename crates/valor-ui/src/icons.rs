

use egui::{Color32, ColorImage, Context, Pos2, Rect, TextureHandle, TextureOptions, Ui};
use std::collections::HashMap;
use std::sync::RwLock;
use tracing::{info, warn};

pub struct Icon;

impl Icon {
    pub fn set_theme(ctx:&Context, skin:&str){
        ctx.data_mut(|d|d.insert_temp(egui::Id::unique("valor_icon_theme"),skin.eq_ignore_ascii_case("vlc")));
    }

    pub fn is_vlc(ctx: &Context) -> bool {
        ctx.data(|d| d.get_temp::<bool>(egui::Id::unique("valor_icon_theme"))).unwrap_or(false)
    }

    pub fn resolve_vlc_key(id: &str) -> Option<&str> {
        Some(match id {
            "settings.tmdb" | "settings.omdb" | "settings.trakt" | "settings.discord"
            | "settings.opensubtitles" | "settings.introdb" | "settings.theintrodb"
            | "logo.valor" => return None,
            "nav.stream" | "network" | "globe" | "remote-wifi" | "screencast" => "streaming",
            "nav.library" => "videos",
            "nav.select_media" => "home",
            "nav.this_pc" | "computer" => "folder",
            "nav.history" => "recent",
            "nav.playlists" => "playlist",
            "nav.favourites" | "heart" => "favorite",
            "nav.theme" => "paint",
            "nav.scans" | "arrows-clockwise" => "refresh",
            "view-grid" => "grid",
            "view-list" => "list",
            "menu" | "hamburger" | "more-horizontal" | "more-vertical"
            | "action.dots_vertical" | "action.dots_horizontal"
            | "dots-three" | "dots-three-vertical" => "more",
            "action.back" | "back" => "arrow-left",
            "action.folder_plus" | "folder-plus" => "new-folder",
            "action.chevron_left" | "caret-left" => "chevron-left",
            "action.chevron_right" | "caret-right" => "chevron-right",
            "action.chevron_up" => "chevron-up",
            "action.chevron_down" | "caret-down" => "chevron-down",
            "action.plus" | "plus" => "add",
            "minus" | "trash" | "action.trash" => "remove",
            "action.check" | "check" => "check-active",
            "heart-fill" => "favorite-active",
            "heart-break" | "heart-break-fill" => "heart-broken",
            "skip-back" => "previous",
            "skip-forward" | "dock.autonext" => "next",
            "dock.fast_forward" | "transport.forward_10" => "forward-10-sec",
            "transport.rewind_10" => "backward-10-sec",
            "shuffle" => "shuffle-right",
            "repeat" => "repeat-right",
            "sliders" | "settings.sliders" | "dock.studio" => "eq",
            "filter" | "arrow-up-down" => "sort",
            "settings.external" => "open",
            "settings.info_circle" => "info",
            "settings.integrations" | "settings.puzzle" => "plugins",
            "settings.shield" | "settings.permissions" => "privacy",
            "settings.keyboard" => "hotkeys",
            "settings.picture" | "settings.clapper" | "dock.picture" | "film-strip" => "video",
            "settings.pointer" => "interface",
            "settings.power" => "quit",
            "settings.wifi" | "settings.signal" => "streaming",
            "settings.layers" => "lists",
            "transport.volume" => "volume-high",
            "transport.volume_mute" | "speaker-simple-slash" => "volume-none",
            "transport.exit_fullscreen" => "fullscreen-active",
            "picture-in-picture" => "pip",
            "music-note-simple" => "music",
            "magnifying-glass" => "search",
            "speedometer" => "speed",
            "restart" => "replay",
            "action.bookmark" => "bookmark",
            "bookmark-fill" => "bookmarks",
            "restore" => "window",
            "sidebar-collapse" => "collapse-sidebar",
            "sidebar-expand" => "expand-sidebar",
            other => other.rsplit('.').next().unwrap_or(other),
        })
    }

    fn paint(painter:&egui::Painter,rect:Rect,id:&str,color:Color32)->bool{
        if !painter.ctx().data(|d|d.get_temp::<bool>(egui::Id::unique("valor_icon_theme")).unwrap_or(false)){
            return false;
        }
        let Some(key) = Self::resolve_vlc_key(id) else {
            return false;
        };
        let size = rect.width().min(rect.height());
        crate::skins::vlc::icons::draw_svg_icon(painter, rect.center(), size, color, key);
        true
    }
}

pub struct IconRegistry {
    svg_overrides: RwLock<HashMap<String, String>>,
    texture_cache: RwLock<HashMap<(String, u32, u32), TextureHandle>>,
}

impl Default for IconRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl IconRegistry {
    pub fn new() -> Self {
        Self {
            svg_overrides: RwLock::new(HashMap::new()),
            texture_cache: RwLock::new(HashMap::new()),
        }
    }

    pub fn register_override(&self, semantic_id: &str, svg_content: &str) {
        let mut overrides = self.svg_overrides.write().unwrap();
        overrides.insert(semantic_id.to_string(), svg_content.to_string());
        let mut cache = self.texture_cache.write().unwrap();
        cache.retain(|(k, _, _), _| k != semantic_id);
    }

    pub fn get_icon(
        &self,
        ctx: &Context,
        semantic_id: &str,
        width: u32,
        height: u32,
    ) -> Option<TextureHandle> {
        let key = (semantic_id.to_string(), width, height);
        {
            let cache = self.texture_cache.read().unwrap();
            if let Some(tex) = cache.get(&key) {
                return Some(tex.clone());
            }
        }

        let image = {
            let overrides = self.svg_overrides.read().unwrap();
            if let Some(custom) = overrides.get(semantic_id) {
                render_svg_to_image(custom, width, height).ok()?
            } else if let Some(svg) = supplied(semantic_id) {
                render_svg_to_image(&svg.replace("#000000", "white"), width, height).ok()?
            } else if let Some(bytes) = seek_png(semantic_id) {
                png_mask(bytes, width, height)?
            } else {
                match get_builtin_svg(semantic_id) {
                    Some(s) => render_svg_to_image(s, width, height).ok()?,
                    None => {
                        warn!("Icon semantic ID '{}' not found in registry", semantic_id);
                        return None;
                    }
                }
            }
        };

        let handle = ctx.load_texture(
            format!("icon_{}_{}x{}", semantic_id, width, height),
            image,
            TextureOptions::LINEAR,
        );
        self.texture_cache.write().unwrap().insert(key, handle.clone());
        Some(handle)
    }

    pub fn paint_icon(&self, ui: &mut Ui, semantic_id: &str, rect: Rect, tint: Color32) {
        if Icon::paint(ui.painter(),rect,semantic_id,tint){return;}
        let rect = caret_bounds(rect, semantic_id);
        let (rect, size) = icon_pixels(ui.ctx(), rect);
        if let Some(tex) = self.get_icon(ui.ctx(), semantic_id, size, size) {
            ui.painter().image(
                tex.id(),
                rect,
                Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                tint,
            );
        }
    }

    pub fn verify_icons_integrity(&self) -> Result<(), Vec<String>> {
        let required_ids = [
            "logo.valor",
            "nav.select_media",
            "nav.this_pc",
            "nav.history",
            "nav.library",
            "nav.stream",
            "nav.engine",
            "nav.theme",
            "nav.settings",
            "hamburger",
            "chevron-right",
            "chevron-down",
            "chevron-left",
            "chevron-up",
            "folder",
            "folder-plus",
            "folder-open",
            "computer",
            "search",
            "settings",
            "sort",
            "filter",
            "view-grid",
            "view-list",
            "select",
            "more-horizontal",
            "minimize",
            "maximize",
            "restore",
            "close",
            "warning",
            "action.cloud_upload",
            "action.folder",
            "action.drive",
            "action.close",
            "action.back",
            "action.search",
            "action.chevron_right",
            "action.chevron_down",
            "action.chevron_left",
            "action.pin",
            "action.bookmark",
            "action.trash",
            "action.edit",
            "transport.play",
            "transport.pause",
            "transport.rewind_10",
            "transport.forward_10",
            "transport.forward_30",
            "transport.volume",
            "transport.volume_mute",
            "transport.fullscreen",
            "transport.pip",
            "transport.subtitles",
            "transport.audio",
            "transport.speed",
            "transport.boost",
            "transport.playlist",
            "dock.ambiance",
            "dock.hdr",
            "dock.layers",
            "dock.subtitles",
            "dock.autonext",
            "dock.timer",
            "dock.studio",
            "dock.boost",
            "dock.crop",
            "dock.speed",
            "dock.coffee",
            "dock.skip_intro",
            "dock.block_seek",
            "dock.fast_forward",
            "dock.lock",
            "dock.collapse",
        ];

        let mut missing = Vec::new();
        for id in required_ids {
            if get_builtin_svg(id).is_none() {
                missing.push(id.to_string());
            }
        }

        if missing.is_empty() {
            info!(
                "All {} required semantic icons verified present",
                required_ids.len()
            );
            Ok(())
        } else {
            warn!("Missing {} semantic icons: {:?}", missing.len(), missing);
            Err(missing)
        }
    }
}

fn render_svg_to_image(svg: &str, width: u32, height: u32) -> Result<ColorImage, String> {
    use resvg::tiny_skia;
    use resvg::usvg;

    let normalized_svg = svg.replace("currentColor", "white");
    let opt = usvg::Options::default();
    let tree = usvg::Tree::from_str(&normalized_svg, &opt).map_err(|e| e.to_string())?;

    // Average full pixel coverage before uploading. GPU bilinear filtering
    // samples only four texels, missing thin strokes during minification.
    const SS: u32 = 4;
    let w = width.checked_mul(SS).ok_or("icon too wide")?;
    let h = height.checked_mul(SS).ok_or("icon too tall")?;
    let mut pixmap = tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| "Failed to allocate pixmap".to_string())?;

    let tree_size = tree.size();
    let sx = w as f32 / tree_size.width();
    let sy = h as f32 / tree_size.height();
    let transform = tiny_skia::Transform::from_scale(sx, sy);

    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // tiny-skia already premultiplies RGB by alpha. Filter in that space.
    let mut pixels = Vec::with_capacity(width as usize * height as usize);
    let stride = w as usize * 4;
    let samples = (SS * SS) as u16;
    for rows in pixmap.data().chunks_exact(stride * SS as usize) {
        for x in 0..width as usize {
            let mut sum = [0u16; 4];
            let start = x * SS as usize * 4;
            for row in rows.chunks_exact(stride) {
                for rgba in row[start..start + SS as usize * 4].as_chunks::<4>().0 {
                    for (total, channel) in sum.iter_mut().zip(rgba) {
                        *total += u16::from(*channel);
                    }
                }
            }
            let [r, g, b, a] = sum.map(|v| ((v + samples / 2) / samples) as u8);
            pixels.push(Color32::from_rgba_premultiplied(r, g, b, a));
        }
    }
    Ok(ColorImage::new([width as usize, height as usize], pixels))
}

fn get_builtin_svg(id: &str) -> Option<&'static str> {
    match id {
        "logo.valor" => Some(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 512 512"><defs><linearGradient id="pf" x1="0" y1="0" x2="0.5" y2="1"><stop offset="0%" stop-color="#FF6B7D"/><stop offset="50%" stop-color="#ED2B45"/><stop offset="100%" stop-color="#B50E27"/></linearGradient><linearGradient id="pb" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#7D0B1B"/><stop offset="100%" stop-color="#3E040D"/></linearGradient></defs><g transform="translate(256,256) scale(0.92) translate(-511,-512)"><polygon points="502,342 568,296 568,548 502,592" fill="url(#pb)" stroke="#FF6B7D" stroke-opacity="0.25" stroke-width="2"/><polygon points="502,342 568,383 568,424 502,382" fill="#290107" opacity="0.65"/><polygon points="468,728 554,728 752,498 752,432 568,548 502,592" fill="url(#pb)" stroke="#FF6B7D" stroke-opacity="0.25" stroke-width="2"/><polygon points="568,296 752,409 752,498 502,342" fill="url(#pf)" stroke="#FFA6B2" stroke-opacity="0.65" stroke-width="2.5" stroke-linejoin="round"/><polygon points="270,296 364,296 554,728 468,728" fill="url(#pf)" stroke="#FFA6B2" stroke-opacity="0.65" stroke-width="2.5" stroke-linejoin="round"/></g></svg>"##,
        ),
        "nav.select_media" | "home" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m3 9 9-7 9 7v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><polyline points="9 22 9 12 15 12 15 22"/></svg>"#,
        ),
        "nav.this_pc" | "computer" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="14" x="2" y="3" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/><line x1="12" x2="12" y1="17" y2="21"/></svg>"#,
        ),
        "hamburger" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="4" x2="20" y1="12" y2="12"/><line x1="4" x2="20" y1="6" y2="6"/><line x1="4" x2="20" y1="18" y2="18"/></svg>"#,
        ),
        "nav.settings" | "settings" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></svg>"#,
        ),
        "action.folder" | "folder" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"#,
        ),
        "action.folder_plus" | "folder-plus" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 10v6"/><path d="M9 13h6"/><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"#,
        ),
        "folder-open" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2"/></svg>"#,
        ),
        "action.chevron_right" | "chevron-right" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="9 4 17 12 9 20"/></svg>"#,
        ),
        "action.chevron_down" | "chevron-down" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#,
        ),
        "action.chevron_left" | "chevron-left" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 4 7 12 15 20"/></svg>"#,
        ),
        "action.grid" | "view-grid" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="7" height="7" x="3" y="3" rx="1"/><rect width="7" height="7" x="14" y="3" rx="1"/><rect width="7" height="7" x="14" y="14" rx="1"/><rect width="7" height="7" x="3" y="14" rx="1"/></svg>"#,
        ),
        "action.list" | "view-list" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="8" x2="21" y1="6" y2="6"/><line x1="8" x2="21" y1="12" y2="12"/><line x1="8" x2="21" y1="18" y2="18"/><line x1="3" x2="3.01" y1="6" y2="6"/><line x1="3" x2="3.01" y1="12" y2="12"/><line x1="3" x2="3.01" y1="18" y2="18"/></svg>"#,
        ),
        "action.check" | "check" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>"#,
        ),
        "action.dots_horizontal" | "more-horizontal" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><circle cx="5" cy="12" r="2.4"/><circle cx="12" cy="12" r="2.4"/><circle cx="19" cy="12" r="2.4"/></svg>"#,
        ),
        "sort" | "arrow-up-down" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m3 16 4 4 4-4"/><path d="M7 20V4"/><path d="m21 8-4-4-4 4"/><path d="M17 4v16"/></svg>"#,
        ),
        "select" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"/><polyline points="9 11 12 14 22 4"/></svg>"#,
        ),
        "minimize" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="5" x2="19" y1="12" y2="12"/></svg>"#,
        ),
        "maximize" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"/></svg>"#,
        ),
        "restore" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="14" height="14" x="7" y="3" rx="1"/><path d="M3 7v14h14"/></svg>"#,
        ),
        "action.close" | "x" | "close" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"#,
        ),
        "warning" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3Z"/><line x1="12" x2="12" y1="9" y2="13"/><line x1="12" x2="12.01" y1="17" y2="17"/></svg>"#,
        ),
        "nav.history" | "history" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><polyline points="12 7 12 12 15 15"/></svg>"#,
        ),
        "nav.library" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="7" height="7" x="3" y="3" rx="1"/><rect width="7" height="7" x="14" y="3" rx="1"/><rect width="7" height="7" x="14" y="14" rx="1"/><rect width="7" height="7" x="3" y="14" rx="1"/></svg>"#,
        ),
        "nav.stream" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="6 3 20 12 6 21 6 3"/></svg>"#,
        ),
        "nav.engine" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"/></svg>"#,
        ),
        "nav.theme" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/></svg>"#,
        ),
        "action.cloud_upload" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 14.899A7 7 0 1 1 15.71 8h1.79a4.5 4.5 0 0 1 2.5 8.242"/><path d="M12 12v9"/><path d="m16 16-4-4-4 4"/></svg>"#,
        ),
        "action.drive" | "hard-drive" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="8" x="2" y="14" rx="2"/><path d="M6 18h.01"/><path d="M10 18h.01"/></svg>"#,
        ),
        "action.back" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 19-7-7 7-7"/><path d="M19 12H5"/></svg>"#,
        ),
        "action.plus" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="M12 5v14"/></svg>"#,
        ),
        "action.dots_vertical" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="1"/><circle cx="12" cy="5" r="1"/><circle cx="12" cy="19" r="1"/></svg>"#,
        ),
        "action.chevron_up" | "chevron-up" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m18 15-6-6-6 6"/></svg>"#,
        ),
        "action.pin" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="12" x2="12" y1="17" y2="22"/><path d="M5 17h14v-1.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V6h1a2 2 0 0 0 0-4H8a2 2 0 0 0 0 4h1v4.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24Z"/></svg>"#,
        ),
        "action.bookmark" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M6 4.75A1.75 1.75 0 0 1 7.75 3h8.5A1.75 1.75 0 0 1 18 4.75V21l-6-4-6 4z"/></svg>"#,
        ),
        "action.search" | "search" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>"#,
        ),
        "action.trash" | "trash" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/></svg>"#,
        ),
        "action.edit" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z"/></svg>"#,
        ),
        "transport.play" | "play" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><polygon points="7 4 19 12 7 20 7 4"/></svg>"#,
        ),
        "filter" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="22 3 2 3 10 12.46 10 19 14 21 14 12.46 22 3"/></svg>"#,
        ),
        "calendar" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="4" rx="2" ry="2"/><line x1="16" x2="16" y1="2" y2="6"/><line x1="8" x2="8" y1="2" y2="6"/><line x1="3" x2="21" y1="10" y2="10"/></svg>"#,
        ),
        "transport.pause" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><rect x="5.5" y="4" width="4.5" height="16" rx="0.8"/><rect x="14" y="4" width="4.5" height="16" rx="0.8"/></svg>"#,
        ),
        "transport.rewind_10" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M12 4a8 8 0 1 0 7.8 6.2" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round"/><polygon points="12 0.5 12 7.5 7.5 4" fill="currentColor"/></svg>"#,
        ),
        "transport.forward_30" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M12 4a8 8 0 1 1-7.8 6.2" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round"/><polygon points="12 0.5 12 7.5 16.5 4" fill="currentColor"/></svg>"#,
        ),
        "transport.forward_10" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M12 4a8 8 0 1 1-7.8 6.2" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round"/><polygon points="12 0.5 12 7.5 16.5 4" fill="currentColor"/></svg>"#,
        ),
        "transport.volume" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M3.5 9v6h4l5.5 4.5V4.5L7.5 9h-4z" fill="currentColor"/><path d="M16 8.2a5 5 0 0 1 0 7.6M19 5a9 9 0 0 1 0 14" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/></svg>"#,
        ),
        "transport.volume_mute" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M3.5 9v6h4l5.5 4.5V4.5L7.5 9h-4z" fill="currentColor"/><line x1="16" y1="9" x2="22" y2="15" stroke="currentColor" stroke-width="2.3" stroke-linecap="round"/><line x1="22" y1="9" x2="16" y2="15" stroke="currentColor" stroke-width="2.3" stroke-linecap="round"/></svg>"#,
        ),
        "transport.fullscreen" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"/></svg>"#,
        ),
        "transport.exit_fullscreen" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5"/></svg>"#,
        ),
        "transport.pip" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><rect width="18" height="14" x="3" y="5" rx="1.5" fill="none" stroke="currentColor" stroke-width="2.2"/><rect width="7.5" height="5.5" x="11.5" y="11.5" rx="0.6" fill="currentColor"/></svg>"#,
        ),
        "transport.subtitles" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M20 4H4c-1.1 0-2 .9-2 2v10c0 1.1.9 2 2 2h3v3l4-3h9c1.1 0 2-.9 2-2V6c0-1.1-.9-2-2-2zm-1 12H5c-.55 0-1-.45-1-1V7c0-.55.45-1 1-1h14c.55 0 1 .45 1 1v8c0 .55-.45 1-1 1z" fill="currentColor"/><rect x="6" y="8" width="12" height="1.8" rx="0.5" fill="currentColor"/><rect x="6" y="12" width="7" height="1.8" rx="0.5" fill="currentColor"/></svg>"#,
        ),
        "transport.audio" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 18v-6a9 9 0 0 1 18 0v6"/><path d="M21 19a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3zM3 19a2 2 0 0 0 2 2h1a2 2 0 0 0 2-2v-3a2 2 0 0 0-2-2H3z"/></svg>"#,
        ),
        "transport.speed" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/></svg>"#,
        ),
        "transport.boost" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M13 2 3 14h9l-1 8 10-12h-9l1-8z"/></svg>"#,
        ),
        "transport.playlist" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><line x1="8" x2="21" y1="6" y2="6"/><line x1="8" x2="21" y1="12" y2="12"/><line x1="8" x2="21" y1="18" y2="18"/><line x1="3" x2="3.01" y1="6" y2="6"/><line x1="3" x2="3.01" y1="12" y2="12"/><line x1="3" x2="3.01" y1="18" y2="18"/></svg>"#,
        ),
        "dock.ambiance" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/><path d="M20 3v4"/><path d="M22 5h-4"/></svg>"#,
        ),
        "dock.hdr" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/></svg>"#,
        ),
        "dock.layers" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83Z"/><path d="m22 17.65-9.17 4.16a2 2 0 0 1-1.66 0L2 17.65"/><path d="m22 12.65-9.17 4.16a2 2 0 0 1-1.66 0L2 12.65"/></svg>"#,
        ),
        "dock.subtitles" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 7 4 4 20 4 20 7"/><line x1="9" x2="15" y1="20" y2="20"/><line x1="12" x2="12" y1="4" y2="20"/></svg>"#,
        ),
        "dock.autonext" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"/><polygon points="10 8 16 12 10 16 10 8"/></svg>"#,
        ),
        "dock.timer" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/></svg>"#,
        ),
        "dock.studio" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="4" x2="4" y1="21" y2="14"/><line x1="4" x2="4" y1="10" y2="3"/><line x1="12" x2="12" y1="21" y2="12"/><line x1="12" x2="12" y1="8" y2="3"/><line x1="20" x2="20" y1="21" y2="16"/><line x1="20" x2="20" y1="12" y2="3"/><line x1="1" x2="7" y1="14" y2="14"/><line x1="9" x2="15" y1="8" y2="8"/><line x1="17" x2="23" y1="16" y2="16"/></svg>"#,
        ),
        "dock.boost" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/></svg>"#,
        ),
        "dock.crop" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 2v14a2 2 0 0 0 2 2h14"/><path d="M18 22V8a2 2 0 0 0-2-2H2"/></svg>"#,
        ),
        "dock.speed" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"/></svg>"#,
        ),
        "dock.coffee" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 2v2"/><path d="M14 2v2"/><path d="M16 8a1 1 0 0 1 1 1v8a4 4 0 0 1-4 4H7a4 4 0 0 1-4-4V9a1 1 0 0 1 1-1h12Z"/><path d="M6 2v2"/><path d="M17 10h1a3 3 0 0 1 0 6h-1"/></svg>"#,
        ),
        "dock.skip_intro" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="5 4 15 12 5 20 5 4"/><line x1="19" x2="19" y1="5" y2="19"/></svg>"#,
        ),
        "dock.block_seek" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="m4.93 4.93 14.14 14.14"/></svg>"#,
        ),
        "dock.fast_forward" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="13 19 22 12 13 5 13 19"/><polygon points="2 19 11 12 2 5 2 19"/></svg>"#,
        ),
        "dock.lock" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/></svg>"#,
        ),
        "dock.collapse" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#,
        ),
        "settings.playback" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><polygon points="6 4 20 12 6 20 6 4"/></svg>"#,
        ),
        "settings.picture" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="14" x="3" y="5" rx="2"/><circle cx="8.5" cy="10" r="1.5"/><path d="m21 15-4.5-4.5L7 19"/></svg>"#,
        ),
        "settings.permissions" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10"/><path d="m9 12 2 2 4-4"/></svg>"#,
        ),
        "settings.tmdb" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M20.2 6 3 11l-.9-2.4c-.3-1.1.3-2.2 1.3-2.5l13.5-4c1.1-.3 2.2.3 2.5 1.3Z"/><path d="m6.2 5.3 3.1 3.9"/><path d="m12.4 3.4 3.1 4"/><path d="M3 11h18v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z"/></svg>"#,
        ),
        "settings.omdb" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><ellipse cx="12" cy="5" rx="8" ry="3"/><path d="M4 5v14c0 1.66 3.58 3 8 3s8-1.34 8-3V5"/><path d="M4 12c0 1.66 3.58 3 8 3s8-1.34 8-3"/></svg>"#,
        ),
        "settings.trakt" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m4 14 7-7 3 3-7 7z"/><path d="m10 20 10-10-3-3-10 10z"/></svg>"#,
        ),
        "settings.discord" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M18.5 6.5a12.5 12.5 0 0 0-3.2-1l-.4.8a11 11 0 0 0-5.8 0l-.4-.8a12.5 12.5 0 0 0-3.2 1C3.3 9.7 2.8 12.9 3 16a13 13 0 0 0 3.9 2l.8-1.3a8.5 8.5 0 0 1-1.3-.6l.3-.3a9.2 9.2 0 0 0 10.6 0l.3.3c-.4.2-.8.4-1.3.6l.8 1.3a13 13 0 0 0 3.9-2c.3-3.5-.4-6.7-2.5-9.5Z"/><circle cx="9.2" cy="12.5" r="1.2" fill="currentColor"/><circle cx="14.8" cy="12.5" r="1.2" fill="currentColor"/></svg>"#,
        ),
        "settings.opensubtitles" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/><circle cx="8.5" cy="10" r="1" fill="currentColor"/><circle cx="12" cy="10" r="1" fill="currentColor"/><circle cx="15.5" cy="10" r="1" fill="currentColor"/></svg>"#,
        ),
        "settings.introdb" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M7 3v18"/><path d="M17 3v18"/><path d="M3 7.5h4"/><path d="M3 12h18"/><path d="M3 16.5h4"/><path d="M17 7.5h4"/><path d="M17 16.5h4"/></svg>"#,
        ),
        "settings.theintrodb" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M20.2 6 3 11l-.9-2.4c-.3-1.1.3-2.2 1.3-2.5l13.5-4c1.1-.3 2.2.3 2.5 1.3Z"/><path d="M3 11h18v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z"/><polygon points="10 13.5 15 16 10 18.5 10 13.5" fill="currentColor"/></svg>"#,
        ),
        "settings.lrclib" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></svg>"#,
        ),
        "settings.musicbrainz" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><polygon points="12 2 20 7 20 17 12 22 4 17 4 7 12 2"/><circle cx="12" cy="12" r="2.2" fill="currentColor"/><path d="M12 2v8"/><path d="M20 17l-6.2-3.6"/><path d="M4 17l6.2-3.6"/></svg>"#,
        ),
        "settings.power" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2v10"/><path d="M18.4 6.6a9 9 0 1 1-12.77.04"/></svg>"#,
        ),
        "settings.layers" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><polygon points="12 2 2 7 12 12 22 7 12 2"/><polyline points="2 12 12 17 22 12"/><polyline points="2 17 12 22 22 17"/></svg>"#,
        ),
        "settings.usb" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect width="10" height="11" x="7" y="9" rx="2"/><path d="M9 9V4h6v5"/><path d="M12 20v2"/></svg>"#,
        ),
        "settings.signal" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="2"/><path d="M16.24 7.76a6 6 0 0 1 0 8.49m-8.48-.01a6 6 0 0 1 0-8.49m11.31-2.82a10 10 0 0 1 0 14.14m-14.14 0a10 10 0 0 1 0-14.14"/></svg>"#,
        ),
        "settings.external" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/></svg>"#,
        ),
        "settings.eyedropper" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="m2 22 1-1h3l9-9"/><path d="M3 21v-3l9-9"/><path d="m15 6 3.4-3.4a2.1 2.1 0 1 1 3 3L18 9l.4.4a2.1 2.1 0 1 1-3 3l-3.8-3.8a2.1 2.1 0 1 1 3-3l.4.4Z"/></svg>"#,
        ),
        "settings.download" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" x2="12" y1="15" y2="3"/></svg>"#,
        ),
        "settings.wifi" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20h.01"/><path d="M8.5 16.429a5 5 0 0 1 7 0"/><path d="M5 12.859a10 10 0 0 1 14 0"/></svg>"#,
        ),
        "settings.integrations" | "globe" | "network" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M3.6 9h16.8"/><path d="M3.6 15h16.8"/><path d="M11.5 3a17 17 0 0 0 0 18"/><path d="M12.5 3a17 17 0 0 1 0 18"/></svg>"#,
        ),
        "settings.sliders" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><line x1="6" y1="4" x2="6" y2="20"/><line x1="12" y1="4" x2="12" y2="20"/><line x1="18" y1="4" x2="18" y2="20"/><line x1="3.5" y1="9" x2="8.5" y2="9"/><line x1="9.5" y1="15" x2="14.5" y2="15"/><line x1="15.5" y1="10" x2="20.5" y2="10"/></svg>"#,
        ),
        "settings.shield" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/></svg>"#,
        ),
        "settings.keyboard" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="5" width="20" height="14" rx="2"/><line x1="6" y1="9" x2="6.01" y2="9"/><line x1="10" y1="9" x2="10.01" y2="9"/><line x1="14" y1="9" x2="14.01" y2="9"/><line x1="18" y1="9" x2="18.01" y2="9"/><line x1="6" y1="13" x2="6.01" y2="13"/><line x1="18" y1="13" x2="18.01" y2="13"/><line x1="8" y1="15" x2="16" y2="15"/></svg>"#,
        ),
        "settings.clapper" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2"/><line x1="3" y1="10" x2="21" y2="10"/><line x1="8" y1="4" x2="6" y2="10"/><line x1="13" y1="4" x2="11" y2="10"/><line x1="18" y1="4" x2="16" y2="10"/></svg>"#,
        ),
        "settings.waveform" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><line x1="4" y1="10" x2="4" y2="14"/><line x1="8" y1="6" x2="8" y2="18"/><line x1="12" y1="3" x2="12" y2="21"/><line x1="16" y1="7" x2="16" y2="17"/><line x1="20" y1="10" x2="20" y2="14"/></svg>"#,
        ),
        "settings.subtitles" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="5" width="20" height="14" rx="2"/><line x1="6" y1="11" x2="14" y2="11"/><line x1="17" y1="11" x2="18" y2="11"/><line x1="6" y1="15" x2="10" y2="15"/><line x1="13" y1="15" x2="18" y2="15"/></svg>"#,
        ),
        "settings.record" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="3.5" fill="currentColor" stroke="none"/></svg>"#,
        ),
        "settings.puzzle" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M19.439 7.85c-.049.322.059.648.289.878l1.568 1.568c.47.47.706 1.087.706 1.704s-.235 1.233-.706 1.704l-1.611 1.611a.98.98 0 0 1-.837.276c-.47-.07-.802-.48-.968-.925a2.501 2.501 0 1 0-3.214 3.214c.446.166.855.497.925.968a.979.979 0 0 1-.276.837l-1.61 1.61a2.404 2.404 0 0 1-1.705.707 2.402 2.402 0 0 1-1.704-.706l-1.568-1.568a1.026 1.026 0 0 0-.877-.29c-.493.074-.84.504-1.02.968a2.5 2.5 0 1 1-3.237-3.237c.464-.18.894-.527.967-1.02a1.026 1.026 0 0 0-.289-.877l-1.568-1.568A2.402 2.402 0 0 1 1.998 12c0-.617.236-1.234.706-1.704L4.23 8.77c.24-.24.581-.353.917-.303.515.077.877.528 1.073 1.01a2.5 2.5 0 1 0 3.259-3.259c-.482-.196-.933-.558-1.01-1.073-.05-.336.062-.676.303-.917l1.525-1.525A2.402 2.402 0 0 1 12 1.998c.617 0 1.234.236 1.704.706l1.568 1.568c.23.23.556.338.877.29.493-.074.84-.504 1.02-.968a2.5 2.5 0 1 1 3.237 3.237c-.464.18-.894.527-.967 1.02Z"/></svg>"#,
        ),
        "settings.info_circle" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9.5"/><line x1="12" y1="11" x2="12" y2="16.5"/><circle cx="12" cy="7.8" r="0.8" fill="currentColor" stroke="none"/></svg>"#,
        ),
        "settings.pointer" => Some(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m4 4 7 17 2.5-7.5L21 11 4 4z"/></svg>"#,
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_icons_integrity() {
        let registry = IconRegistry::new();
        if let Err(missing) = registry.verify_icons_integrity() {
            panic!("Missing icons in registry: {:?}", missing);
        }
    }
}

// Embed the supplied monochrome icons so installations need no asset directory.
macro_rules! icon_assets {
    ($($name:literal),* $(,)?) => {
        fn asset(name: &str) -> Option<&'static str> {
            match name {
                $($name => Some(include_str!(concat!("../../../assets/icons/", $name, ".svg"))),)*
                _ => None,
            }
        }
        #[cfg(test)]
        #[test]
        fn supplied_icons_render_as_tintable_masks() {
            for name in [$($name),*] {
                let svg = asset(name).unwrap().replace("#000000", "white");
                let image = render_svg_to_image(&svg, 64, 64).unwrap();
                assert!(image.pixels.iter().any(|p| *p == Color32::WHITE), "{name}");
                assert!(image.pixels.iter().any(|p| *p == Color32::TRANSPARENT), "{name}");
            }
        }
    };
}
icon_assets! {
    "heart",
    "heart-fill",
    "heart-break",
    "heart-break-fill",
    "plugs",
    "clipboard",
    "eye",
    "eye-slash",
    "image",
    "airplay",
    "arrow-left",
    "arrows-clockwise",
    "arrows-clockwise-fill",
    "arrows-in-simple",
    "bookmark-simple",
    "bookmark-fill",
    "books",
    "camera",
    "caret-down",
    "caret-left",
    "caret-right",
    "caret-up",
    "caret-up-down",
    "check",
    "clock-counter-clockwise",
    "cloud",
    "cloud-check",
    "cloud-slash",
    "cloud-warning",
    "corners-in",
    "corners-out",
    "desktop",
    "dots-three",
    "dots-three-outline",
    "dots-three-outline-vertical",
    "dots-three-vertical",
    "film-strip",
    "flag",
    "folder",
    "folder-open",
    "folder-plus",
    "four-k",
    "frame-corners",
    "gear-six",
    "house-line",
    "info",
    "list",
    "lock-simple",
    "magnifying-glass",
    "minus",
    "music-note-simple",
    "pause",
    "pencil-simple",
    "picture-in-picture",
    "play",
    "plus",
    "push-pin",
    "queue",
    "repeat",
    "screencast",
    "shuffle",
    "skip-back",
    "skip-forward",
    "sliders",
    "speaker-simple-high",
    "speaker-simple-low",
    "speaker-simple-none",
    "speaker-simple-slash",
    "speaker-simple-x",
    "speaker-slash",
    "speedometer",
    "squares-four",
    "stop",
    "subtitles",
    "subtitles-slash",
    "television-simple",
    "trash",
    "x",
}

fn supplied(id: &str) -> Option<&'static str> {
    match id {
        "heart" => return Some(include_str!("../../../assets/icons/valor-icons/actions/favourite.svg")),
        "dots-three" | "action.dots_horizontal" | "more-horizontal" => return Some(include_str!("../../../assets/icons/valor-icons/actions/more.svg")),
        "queue" | "transport.playlist" => return Some(include_str!("../../../assets/icons/valor-icons/actions/queue.svg")),
        "restart" => return Some(include_str!("../../../assets/icons/valor-icons/actions/restart.svg")),
        "play" | "transport.play" => return Some(include_str!("../../../assets/icons/valor-icons/actions/resume.svg")),
        "wishlist" => return Some(include_str!("../../../assets/icons/valor-icons/actions/wishlist.svg")),
        "4k" => return Some(include_str!("../../../assets/icons/valor-icons/badges/4k.svg")),
        "remote-wifi" => return Some(include_str!("../../../assets/icons/valor-icons/badges/remote-wifi.svg")),
        "episodes" => return Some(include_str!("../../../assets/icons/valor-icons/player/episodes.svg")),
        "picture-in-picture" | "transport.pip" => return Some(include_str!("../../../assets/icons/valor-icons/player/pip.svg")),
        "speedometer" | "transport.speed" | "dock.speed" => return Some(include_str!("../../../assets/icons/valor-icons/player/speed.svg")),
        "subtitles" | "transport.subtitles" | "dock.subtitles" => return Some(include_str!("../../../assets/icons/valor-icons/player/subtitles.svg")),
        "sidebar-collapse" => return Some(include_str!("../../../assets/icons/valor-icons/sidebar/collapse.svg")),
        "nav.favourites" => return Some(include_str!("../../../assets/icons/valor-icons/sidebar/favourites.svg")),
        "nav.history" | "history" => return Some(include_str!("../../../assets/icons/valor-icons/sidebar/history.svg")),
        "nav.library" => return Some(include_str!("../../../assets/icons/valor-icons/sidebar/library.svg")),
        "nav.lists" => return Some(include_str!("../../../assets/icons/valor-icons/sidebar/lists.svg")),
        "nav.stream" | "globe" | "network" => return Some(include_str!("../../../assets/icons/valor-icons/sidebar/network.svg")),
        "nav.playlists" => return Some(include_str!("../../../assets/icons/valor-icons/sidebar/playlists.svg")),
        "nav.scans" => return Some(include_str!("../../../assets/icons/valor-icons/sidebar/scans.svg")),
        "nav.this_pc" | "computer" => return Some(include_str!("../../../assets/icons/valor-icons/sidebar/this-mac.svg")),
        "fix-match" => return Some(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="14" width="8" height="8" rx="2"/><rect x="14" y="2" width="8" height="8" rx="2" stroke-dasharray="2 5"/><path d="M10 2H9a3 3 0 0 0-3 3v5m-3-3 3 3 3-3"/></svg>"#),
        _ => {}
    }
    asset(match id {
        "settings.integrations" => "plugs",
        "nav.select_media" | "home" => "house-line",
        "hamburger" | "menu" | "action.list" | "view-list" => "list",
        "nav.settings" | "settings" => "gear-six",
        "filter" => "sliders",
        "action.back" | "back" => "arrow-left",
        "action.folder" => "folder",
        "action.folder_plus" => "folder-plus",
        "action.grid" | "view-grid" => "squares-four",
        "action.chevron_left" | "chevron-left" => "caret-left",
        "action.chevron_right" | "chevron-right" => "caret-right",
        "action.chevron_up" | "chevron-up" => "caret-up",
        "action.chevron_down" | "chevron-down" => "caret-down",
        "sort" | "arrow-up-down" => "caret-up-down",
        "action.pin" => "push-pin",
        "action.plus" => "plus",
        "action.bookmark" => "bookmark-simple",
        "action.edit" => "pencil-simple",
        "transport.audio" => "music-note-simple",
        "dock.lock" => "lock-simple",
        "video" => "film-strip",
        "tv" => "television-simple",
        "action.search" | "search" => "magnifying-glass",
        "action.dots_vertical" | "more-vertical" => "dots-three-vertical",
        "action.close" | "close" => "x",
        "action.trash" => "trash",
        "minimize" => "minus",
        "maximize" => "frame-corners",
        "restore" => "arrows-in-simple",
        "transport.pause" => "pause",
        "transport.volume" => "speaker-simple-high",
        "transport.volume_mute" => "speaker-simple-slash",
        "transport.fullscreen" => "corners-out",
        "transport.exit_fullscreen" => "corners-in",
        "cast" => "screencast",
        "refresh" => "arrows-clockwise",
        other => other,
    })
}

// Carets have generous whitespace in their square SVG view boxes.
fn caret_bounds(rect: Rect, name: &str) -> Rect {
    if name.contains("chevron") || name.starts_with("caret-") || name == "sort" {
        let side = rect.width().max(rect.height()).clamp(18., 32.);
        Rect::from_center_size(rect.center(), egui::Vec2::splat(side))
    } else {
        rect
    }
}

// Align the texture to device pixels so fractional placement doesn't
// filter the antialiased edges a second time.
fn icon_pixels(ctx: &Context, rect: Rect) -> (Rect, u32) {
    let scale = ctx.pixels_per_point();
    let min = (rect.min * scale).round();
    let extent = (rect.size() * scale).round().max(egui::Vec2::splat(1.0));
    let size = extent.x.max(extent.y).min(512.0) as u32;
    (Rect::from_min_size(min / scale, extent / scale), size)
}

pub fn paint_asset(painter: &egui::Painter, rect: Rect, name: &'static str, tint: Color32) -> bool {
    if Icon::paint(painter,rect,name,tint){return true;}
    let rect = caret_bounds(rect, name);
    let ctx = painter.ctx();
    let (rect, size) = icon_pixels(ctx, rect);
    let key = egui::Id::unique(("valor_svg", name, size));
    let texture = ctx.data(|d| d.get_temp::<TextureHandle>(key)).or_else(|| {
        let image = if let Some(bytes) = seek_png(name) {
            png_mask(bytes, size, size)?
        } else if name == "trakt-glyph" {
            let svg = include_str!("../../../assets/icons/trakt.svg")
                .replace(
                    r#"<rect width="48" height="48" rx="10.8" fill="oklch(49% .217 289)"/>"#,
                    "",
                )
                .replace(
                    r#"transform="translate(9.600000000000001 9.600000000000001) scale(0.47213)""#,
                    r#"transform="translate(4 3) scale(0.68)""#,
                )
                .replace("#fff", "white");
            render_svg_to_image(&svg, size, size).ok()?
        } else if matches!(name, "trakt" | "trakt-watched") {
            // resvg does not parse the supplied OKLCH fill.
            let svg = include_str!("../../../assets/icons/trakt.svg").replace(
                "oklch(49% .217 289)", if name == "trakt" { "#6035d5" } else { "#000000" });
            render_svg_to_image(&svg, size, size).ok()?
        } else {
            let svg = supplied(name).or_else(|| asset(name)).or_else(|| get_builtin_svg(name))?.replace("#000000", "white");
            render_svg_to_image(&svg, size, size).ok()?
        };
        let texture = ctx.load_texture(name, image, TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(key, texture.clone()));
        Some(texture)
    });
    let Some(texture) = texture else { return false };
    painter.image(texture.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)), tint);
    true
}

fn seek_png(name: &str) -> Option<&'static [u8]> {
    match name {
        "transport.rewind_10" => Some(include_bytes!("../../../assets/icons/backward_9364327.png")),
        "transport.forward_10" => Some(include_bytes!("../../../assets/icons/forward_9446582.png")),
        _ => None,
    }
}

fn png_mask(bytes: &[u8], width: u32, height: u32) -> Option<ColorImage> {
    let rgba = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?.into_rgba8();
    let scaled = image::imageops::resize(&rgba, width, height, image::imageops::FilterType::Lanczos3);
    Some(ColorImage::new(
        [width as usize, height as usize],
        scaled.pixels().map(|p| Color32::from_white_alpha(p[3])).collect(),
    ))
}

#[test]
fn seek_icons_are_distinct_tintable_masks() {
    let masks = ["transport.rewind_10", "transport.forward_10"].map(|name| {
        let mask = png_mask(seek_png(name).unwrap(), 64, 64).unwrap();
        assert!(mask.pixels.contains(&Color32::WHITE));
        assert!(mask.pixels.contains(&Color32::TRANSPARENT));
        mask.pixels
    });
    assert_ne!(masks[0], masks[1]);
}

#[test]
fn trakt_glyph_renders_as_transparent_tintable_mark() {
    let svg = include_str!("../../../assets/icons/trakt.svg")
        .replace(
            r#"<rect width="48" height="48" rx="10.8" fill="oklch(49% .217 289)"/>"#,
            "",
        )
        .replace(
            r#"transform="translate(9.600000000000001 9.600000000000001) scale(0.47213)""#,
            r#"transform="translate(4 3) scale(0.68)""#,
        )
        .replace("#fff", "white");
    let img = render_svg_to_image(&svg, 48, 48).unwrap();
    // Corners must be transparent (no square background rect left behind).
    assert_eq!(img[(0, 0)].a(), 0);
    assert_eq!(img[(47, 47)].a(), 0);
    assert!(img.pixels.iter().any(|p| p.a() > 200));
}

pub(crate) fn love_icon(saved: bool, hovered: bool, pressed: bool) -> &'static str {
    match (saved, hovered, pressed) {
        (true, true, true) => "heart-break-fill",
        (true, true, _) => "heart-break",
        (true, _, _) | (false, true, _) => "heart-fill",
        _ => "heart",
    }
}

pub(crate) fn round_trakt_action(
    ui: &mut Ui,
    label: &str,
    watched: bool,
    accent: Color32,
    on_accent: Color32,
) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(egui::Vec2::splat(42.), egui::Sense::click());
    let hover = response.hovered();
    let fg = if watched { on_accent } else { accent };
    let fill = if watched {
        accent
    } else if hover {
        accent.gamma_multiply(0.22)
    } else {
        Color32::from_black_alpha(85)
    };
    let stroke = if watched || hover {
        accent
    } else {
        accent.gamma_multiply(0.65)
    };
    ui.painter().circle_filled(r.center(), 20., fill);
    ui.painter().circle_stroke(r.center(), 20., egui::Stroke::new(1., stroke));
    paint_asset(ui.painter(), r.shrink(10.), "trakt-glyph", fg);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

pub(crate) fn round_action(
    ui: &mut Ui,
    icon: &'static str,
    label: &str,
    selected: bool,
    tint: Color32,
) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(egui::Vec2::splat(42.), egui::Sense::click());
    let fg = if selected { Color32::BLACK } else { tint };
    let fill = if selected {
        tint
    } else if response.hovered() {
        Color32::from_white_alpha(40)
    } else {
        Color32::from_black_alpha(85)
    };
    ui.painter().circle_filled(r.center(), 20., fill);
    ui.painter().circle_stroke(
        r.center(),
        20.,
        egui::Stroke::new(1., tint.gamma_multiply(0.5)),
    );
    paint_asset(ui.painter(), r.shrink(10.), icon, fg);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

pub(crate) fn love_button(ui: &mut Ui, saved: bool, tint: Color32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(42.), egui::Sense::click());
    let hover = response.hovered();
    let color = if saved || hover { Color32::from_rgb(255, 74, 99) } else { tint };
    ui.painter().circle_filled(rect.center(), 20., Color32::from_black_alpha(85));
    ui.painter().circle_stroke(rect.center(), 20., egui::Stroke::new(1., color.gamma_multiply(0.5)));
    paint_asset(ui.painter(), rect.shrink(10.), love_icon(saved, hover, response.is_pointer_button_down_on()), color);
    let label = if saved { "Remove from favourites" } else { "Add to favourites" };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(label)
}

#[test]
fn svg_edges_keep_partial_coverage_and_premultiplied_color() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="4">
        <rect x="3" width="2" height="4" fill="white"/>
    </svg>"#;
    let image = render_svg_to_image(svg, 2, 1).unwrap();
    assert_eq!(image.pixels, vec![Color32::from_white_alpha(64); 2]);
}

#[test]
fn every_supplied_svg_has_smooth_edges_at_control_sizes() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icons");
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) != Some("svg") {
            continue;
        }
        let svg = std::fs::read_to_string(&path).unwrap()
            .replace("#000000", "white")
            .replace("oklch(49% .217 289)", "#6035d5");
        for size in [16, 20, 24, 32] {
            let image = render_svg_to_image(&svg, size, size).unwrap();
            assert!(image.pixels.iter().any(|p| matches!(p.a(), 1..=254)),
                "missing edge coverage at {size}px for {}", path.display());
        }
    }
}


#[test]
fn valor_icons_render_at_menu_size() {
    for id in ["heart", "dots-three", "queue", "restart", "play", "wishlist", "4k", "remote-wifi", "episodes", "picture-in-picture", "speedometer", "subtitles", "sidebar-collapse", "nav.favourites", "nav.history", "nav.library", "nav.lists", "nav.stream", "nav.playlists", "nav.scans", "nav.this_pc", "fix-match"] {
        let image = render_svg_to_image(supplied(id).unwrap(), 20, 20).unwrap();
        assert!(image.pixels.iter().any(|pixel| pixel.a() > 128), "{id}");
    }
}

#[test]
fn vlc_icon_mappings_resolve_to_bundled_svgs() {
    for preserved in [
        "settings.tmdb",
        "settings.omdb",
        "settings.trakt",
        "settings.discord",
        "settings.opensubtitles",
        "settings.introdb",
        "settings.theintrodb",
        "logo.valor",
    ] {
        assert_eq!(Icon::resolve_vlc_key(preserved), None, "{preserved}");
    }

    for id in [
        "nav.stream",
        "nav.library",
        "nav.select_media",
        "nav.this_pc",
        "nav.history",
        "nav.playlists",
        "nav.favourites",
        "nav.theme",
        "nav.scans",
        "nav.lists",
        "heart",
        "heart-fill",
        "heart-break",
        "heart-break-fill",
        "settings.eyedropper",
        "settings.download",
        "settings.external",
        "settings.info_circle",
        "settings.integrations",
        "settings.shield",
        "settings.keyboard",
        "settings.picture",
        "settings.pointer",
        "settings.power",
        "settings.sliders",
        "settings.layers",
        "dock.autonext",
        "dock.fast_forward",
        "dock.picture",
        "dock.studio",
        "transport.volume",
        "transport.volume_mute",
        "transport.exit_fullscreen",
        "transport.forward_10",
        "transport.rewind_10",
        "caret-left",
        "caret-right",
        "caret-down",
        "arrows-clockwise",
        "dots-three",
        "dots-three-vertical",
        "speaker-simple-slash",
        "music-note-simple",
        "magnifying-glass",
        "film-strip",
        "picture-in-picture",
        "remote-wifi",
        "screencast",
        "speedometer",
        "restart",
        "action.bookmark",
        "bookmark-fill",
        "sidebar-collapse",
        "sidebar-expand",
    ] {
        let key = Icon::resolve_vlc_key(id).unwrap_or_else(|| panic!("unmapped: {id}"));
        assert!(
            crate::skins::vlc::icons::svg_bytes(key).is_some(),
            "{id} -> {key} has no bundled VLC SVG"
        );
    }
}
