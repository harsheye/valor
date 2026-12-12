use egui::{Color32, CornerRadius, Rect};

/// Geometry + palette for the VLC Classic player skin.
///
/// Mirrors VLC's Qt interface (the skinnable "Dark" / default look) rather
/// than a Valor-styled control bar: a dark chrome bar docked at the bottom,
/// a thin yellow seek line directly above it, transport buttons grouped on
/// the left, a full-width volume slider on the right, and square, flat
/// buttons with no rounding. Everything scales from a 1920x1080 design.
#[derive(Debug, Clone, Copy)]
pub struct VlcTokens {
    pub scale: f32,

    /// VLC orange (#FF8800) - seek fill, active states, hover rings.
    pub accent: Color32,
    pub accent_dim: Color32,
    /// Control bar chrome.
    pub bar_bg: Color32,
    pub bar_border: Color32,
    /// Buttons.
    pub button_bg: Color32,
    pub button_hover: Color32,
    pub button_active: Color32,
    /// Text.
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_disabled: Color32,
    /// Seek line.
    pub track_bg: Color32,
    pub buffered_bg: Color32,
    /// Volume.
    pub volume_track: Color32,
    /// Fullscreen button hit sizes etc.
    pub focus_ring: Color32,

    pub bar_h: f32,
    pub seek_h: f32,
    pub seek_hover_h: f32,
    pub handle_r: f32,

    pub btn_size: f32,
    pub btn_icon: f32,
    pub btn_icon_stroke: f32,
    pub group_gap: f32,

    pub time_font: f32,
    pub title_font: f32,

    pub vol_track_w: f32,
    pub vol_track_h: f32,
    pub vol_handle_r: f32,

    pub pill_radius: CornerRadius,
    pub bar_radius: CornerRadius,

    pub sub_font_size: f32,
    pub sub_bottom: f32,
}

impl VlcTokens {
    pub const BASE_W: f32 = 1920.0;
    pub const BASE_H: f32 = 1080.0;

    pub fn compute_scale(viewport: Rect) -> f32 {
        let sx = (viewport.width() / Self::BASE_W).max(0.1);
        let sy = (viewport.height() / Self::BASE_H).max(0.1);
        sx.min(sy)
    }

    pub fn for_viewport(viewport: Rect, accent: Color32) -> Self {
        let scale = Self::compute_scale(viewport);
        // Honor the theme accent (VLC Classic theme token = #FF8800), but
        // keep the VLC chrome palette fixed: the skin is VLC, not a tint.
        let accent = accent;
        Self {
            scale,
            accent,
            accent_dim: Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 120),
            bar_bg: Color32::from_rgba_unmultiplied(0x25, 0x25, 0x26, 240),
            bar_border: Color32::from_rgb(0x3E, 0x3E, 0x42),
            button_bg: Color32::TRANSPARENT,
            button_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 22),
            button_active: Color32::from_rgba_unmultiplied(255, 136, 0, 46),
            text_primary: Color32::from_rgb(0xF0, 0xF0, 0xF0),
            text_secondary: Color32::from_rgb(0xB8, 0xB8, 0xB8),
            text_disabled: Color32::from_rgb(0x6E, 0x6E, 0x6E),
            track_bg: Color32::from_rgb(0x4A, 0x4A, 0x4F),
            buffered_bg: Color32::from_rgb(0x6A, 0x6A, 0x70),
            volume_track: Color32::from_rgb(0x3A, 0x3A, 0x3E),
            focus_ring: accent,

            bar_h: 64.0 * scale,
            seek_h: (4.0 * scale).max(2.0),
            seek_hover_h: (8.0 * scale).max(3.0),
            handle_r: (7.0 * scale).max(3.0),

            btn_size: 40.0 * scale,
            btn_icon: 17.0 * scale,
            btn_icon_stroke: (1.8 * scale).max(1.0),
            group_gap: 4.0 * scale,

            time_font: (13.0 * scale).max(9.0),
            title_font: (14.0 * scale).max(9.0),

            vol_track_w: 120.0 * scale,
            vol_track_h: (4.0 * scale).max(2.0),
            vol_handle_r: (6.0 * scale).max(3.0),

            pill_radius: CornerRadius::same((3.0 * scale).round().max(2.0) as u8),
            bar_radius: CornerRadius::ZERO,

            sub_font_size: (46.0 * scale).max(15.0),
            sub_bottom: 120.0 * scale,
        }
    }

    pub fn px(&self, base: f32) -> f32 {
        base * self.scale
    }
}
