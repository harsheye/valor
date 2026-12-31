use egui::{Color32, CornerRadius, Rect};

/// Exact color tokens exported from Figma (`design/tokens.css`).
///
/// Every named color in `design/screens/*.txt` maps 1:1 to a constant here
/// (e.g. `Dark/FG/A2` -> `--dark-fg-a2` -> `DARK_FG_A2`).
pub mod raw {
    use egui::Color32;

    const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
        Color32::from_rgba_unmultiplied_const(r, g, b, a)
    }

    // Dark theme tokens
    pub const DARK_FG_1: Color32 = rgba(0xEA, 0xEA, 0xEA, 0xFF);
    pub const DARK_FG_2: Color32 = rgba(0xC6, 0xC6, 0xC6, 0xFF);
    pub const DARK_FG_A1: Color32 = rgba(0x96, 0x96, 0x96, 0xFF);
    pub const DARK_FG_A2: Color32 = rgba(0x8F, 0x8F, 0x8F, 0xFF);
    pub const DARK_FG_A3: Color32 = rgba(0x6B, 0x6B, 0x6B, 0xFF);
    pub const DARK_FG_A4: Color32 = rgba(0x40, 0x40, 0x40, 0xFF);
    pub const DARK_FG_B1: Color32 = rgba(0x16, 0x16, 0x16, 0xFF);

    pub const DARK_ACCENT_MAIN: Color32 = rgba(0xD3, 0x79, 0x18, 0xFF);
    pub const DARK_ACCENT_BRIGHT: Color32 = rgba(0xFC, 0x97, 0x29, 0xFF);
    pub const DARK_ACCENT_DIM: Color32 = rgba(0xAB, 0x63, 0x14, 0xFF);
    pub const DARK_ACCENT_LOGO: Color32 = rgba(0xD3, 0x79, 0x18, 0xFF);
    pub const DARK_BG_ACCENT_BRIGHT: Color32 = rgba(0x37, 0x1F, 0x06, 0xFF);
    pub const DARK_BG_ACCENT_DARK: Color32 = rgba(0x1A, 0x16, 0x11, 0xFF);

    pub const DARK_BG_A1: Color32 = rgba(0x22, 0x22, 0x22, 0xFF);
    pub const DARK_BG_A2: Color32 = rgba(0x1F, 0x1F, 0x1F, 0xFF);
    pub const DARK_BG_A3: Color32 = rgba(0x1B, 0x1B, 0x1B, 0xFF);
    pub const DARK_BG_A4: Color32 = rgba(0x19, 0x19, 0x19, 0xFF);
    pub const DARK_BG_A5: Color32 = rgba(0x15, 0x15, 0x15, 0xFF);
    pub const DARK_BG_B1: Color32 = rgba(0x0E, 0x0E, 0x0E, 0xFF);
    pub const DARK_BG_B2: Color32 = rgba(0x09, 0x09, 0x09, 0xFF);

    pub const DARK_BG_A3_TRANSPARENT: Color32 = rgba(0x19, 0x19, 0x19, 0xF2);
    pub const DARK_BG_B1_TRANSPARENT: Color32 = rgba(0x0E, 0x0E, 0x0E, 0xF2);
    pub const DARK_BG_B2_TRANSPARENT: Color32 = rgba(0x00, 0x00, 0x00, 0xCC);

    pub const DARK_DIVIDER_BRIGHT: Color32 = rgba(0x37, 0x37, 0x37, 0xFF);
    pub const DARK_DIVIDER_DIM: Color32 = rgba(0x22, 0x22, 0x22, 0xFF);

    // Shared / standalone tokens
    pub const D37918: Color32 = rgba(0xD3, 0x79, 0x18, 0xFF);
    pub const ACCENT_DIM: Color32 = rgba(0x95, 0x5F, 0x24, 0xFF);
    pub const DRAGGABLE: Color32 = rgba(0x6B, 0x6B, 0x6B, 0xFF);

    // Light theme tokens
    pub const LIGHT_FG_1: Color32 = rgba(0xEA, 0xEA, 0xEA, 0xFF);
    pub const LIGHT_FG_2: Color32 = rgba(0xC6, 0xC6, 0xC6, 0xFF);
    pub const LIGHT_FG_A1: Color32 = rgba(0x3C, 0x3C, 0x3C, 0xFF);
    pub const LIGHT_FG_A2: Color32 = rgba(0x2E, 0x2E, 0x2E, 0xFF);
    pub const LIGHT_FG_A3: Color32 = rgba(0x6B, 0x6B, 0x6B, 0xFF);
    pub const LIGHT_FG_A4: Color32 = rgba(0x3B, 0x3B, 0x3B, 0xFF);
    pub const LIGHT_FG_B1: Color32 = rgba(0x16, 0x16, 0x16, 0xFF);

    pub const LIGHT_ACCENT_MAIN: Color32 = rgba(0xE8, 0x85, 0x1A, 0xFF);
    pub const LIGHT_ACCENT_BRIGHT: Color32 = rgba(0xFF, 0xA1, 0x3B, 0xFF);
    pub const LIGHT_ACCENT_LOGO: Color32 = rgba(0xC2, 0x71, 0x1A, 0xFF);
    pub const LIGHT_ACCENT_DIM: Color32 = rgba(0x96, 0x59, 0x16, 0xFF);
    pub const LIGHT_BG_ACCENT_BRIGHT: Color32 = rgba(0xD8, 0xBA, 0x9A, 0xFF);
    pub const LIGHT_BG_ACCENT_DARK: Color32 = rgba(0xC6, 0xAB, 0x89, 0xFF);

    pub const LIGHT_BG_A1: Color32 = rgba(0xED, 0xED, 0xED, 0xFF);
    pub const LIGHT_BG_A2: Color32 = rgba(0xDD, 0xDD, 0xDD, 0xFF);
    pub const LIGHT_BG_A3: Color32 = rgba(0xD5, 0xD5, 0xD5, 0xFF);
    pub const LIGHT_BG_A4: Color32 = rgba(0xB3, 0xB3, 0xB3, 0xFF);
    pub const LIGHT_BG_A5: Color32 = rgba(0x88, 0x88, 0x88, 0xFF);
    pub const LIGHT_BG_B1: Color32 = rgba(0xE7, 0xE7, 0xE7, 0xFF);
    pub const LIGHT_BG_B2: Color32 = rgba(0xDE, 0xDE, 0xDE, 0xFF);

    pub const LIGHT_BG_A3_TRANSPARENT: Color32 = rgba(0xD5, 0xD5, 0xD5, 0xBF);
    pub const LIGHT_BG_B1_TRANSPARENT: Color32 = rgba(0xE7, 0xE7, 0xE7, 0xCC);

    pub const LIGHT_DIVIDER_BRIGHT: Color32 = rgba(0x9B, 0x9B, 0x9B, 0xFF);
    pub const LIGHT_DIVIDER_DIM: Color32 = rgba(0xAC, 0xAC, 0xAC, 0xFF);

    /// Total number of tokens defined in `design/tokens.css`.
    pub const TOKEN_COUNT: usize = 52;

    /// Look up any exact CSS custom property (`--dark-fg-a2`) or Figma name (`Dark/FG/A2`).
    pub fn by_name(name: &str) -> Option<Color32> {
        let key = name.trim().to_ascii_lowercase().replace(['/', ' '], "-");
        let key = key.trim_start_matches("--");
        Some(match key {
            "dark-fg-a2" => DARK_FG_A2,
            "dark-accent-main" => DARK_ACCENT_MAIN,
            "dark-bg-accent-bright" => DARK_BG_ACCENT_BRIGHT,
            "dark-bg-b1" => DARK_BG_B1,
            "dark-bg-a4" => DARK_BG_A4,
            "dark-bg-b2" => DARK_BG_B2,
            "dark-bg-accent-dark" => DARK_BG_ACCENT_DARK,
            "dark-accent-logo" => DARK_ACCENT_LOGO,
            "d37918" => D37918,
            "dark-accent-bright" => DARK_ACCENT_BRIGHT,
            "dark-fg-a3" => DARK_FG_A3,
            "dark-divider-bright" => DARK_DIVIDER_BRIGHT,
            "dark-fg-b1" => DARK_FG_B1,
            "dark-divider-dim" => DARK_DIVIDER_DIM,
            "dark-fg-a1" => DARK_FG_A1,
            "dark-bg-a1" => DARK_BG_A1,
            "accent-dim" => ACCENT_DIM,
            "dark-accent-dim" => DARK_ACCENT_DIM,
            "dark-fg-a4" => DARK_FG_A4,
            "dark-bg-a3" => DARK_BG_A3,
            "dark-fg-1" => DARK_FG_1,
            "dark-bg-a5" => DARK_BG_A5,
            "dark-bg-a3-transparent" => DARK_BG_A3_TRANSPARENT,
            "dark-bg-b1-transparent" => DARK_BG_B1_TRANSPARENT,
            "dark-fg-2" => DARK_FG_2,
            "dark-bg-a2" => DARK_BG_A2,
            "draggable" => DRAGGABLE,
            "light-fg-1" => LIGHT_FG_1,
            "light-fg-2" => LIGHT_FG_2,
            "light-fg-a1" => LIGHT_FG_A1,
            "light-fg-a2" => LIGHT_FG_A2,
            "light-fg-a3" => LIGHT_FG_A3,
            "light-fg-a4" => LIGHT_FG_A4,
            "light-fg-b1" => LIGHT_FG_B1,
            "light-accent-main" => LIGHT_ACCENT_MAIN,
            "light-accent-bright" => LIGHT_ACCENT_BRIGHT,
            "light-accent-logo" => LIGHT_ACCENT_LOGO,
            "light-accent-dim" => LIGHT_ACCENT_DIM,
            "light-bg-accent-bright" => LIGHT_BG_ACCENT_BRIGHT,
            "light-bg-accent-dark" => LIGHT_BG_ACCENT_DARK,
            "light-bg-a1" => LIGHT_BG_A1,
            "light-bg-a2" => LIGHT_BG_A2,
            "light-bg-a3" => LIGHT_BG_A3,
            "light-bg-a4" => LIGHT_BG_A4,
            "light-bg-a5" => LIGHT_BG_A5,
            "light-bg-b1" => LIGHT_BG_B1,
            "light-bg-b2" => LIGHT_BG_B2,
            "light-bg-a3-transparent" => LIGHT_BG_A3_TRANSPARENT,
            "light-bg-b1-transparent" => LIGHT_BG_B1_TRANSPARENT,
            "light-divider-bright" => LIGHT_DIVIDER_BRIGHT,
            "light-divider-dim" => LIGHT_DIVIDER_DIM,
            "dark-bg-b2-transparent" => DARK_BG_B2_TRANSPARENT,
            _ => return None,
        })
    }
}

/// Complete Figma semantic token set for either Dark or Light mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VlcThemeTokens {
    pub is_dark: bool,
    pub fg_1: Color32,
    pub fg_2: Color32,
    pub fg_a1: Color32,
    pub fg_a2: Color32,
    pub fg_a3: Color32,
    pub fg_a4: Color32,
    pub fg_b1: Color32,

    pub accent_main: Color32,
    pub accent_bright: Color32,
    pub accent_dim: Color32,
    pub accent_logo: Color32,
    pub bg_accent_bright: Color32,
    pub bg_accent_dark: Color32,

    pub bg_a1: Color32,
    pub bg_a2: Color32,
    pub bg_a3: Color32,
    pub bg_a4: Color32,
    pub bg_a5: Color32,
    pub bg_b1: Color32,
    pub bg_b2: Color32,
    pub bg_a3_transparent: Color32,
    pub bg_b1_transparent: Color32,
    pub bg_b2_transparent: Color32,

    pub divider_bright: Color32,
    pub divider_dim: Color32,
    pub draggable: Color32,
}

impl VlcThemeTokens {
    pub const DARK: Self = Self {
        is_dark: true,
        fg_1: raw::DARK_FG_1,
        fg_2: raw::DARK_FG_2,
        fg_a1: raw::DARK_FG_A1,
        fg_a2: raw::DARK_FG_A2,
        fg_a3: raw::DARK_FG_A3,
        fg_a4: raw::DARK_FG_A4,
        fg_b1: raw::DARK_FG_B1,
        accent_main: raw::DARK_ACCENT_MAIN,
        accent_bright: raw::DARK_ACCENT_BRIGHT,
        accent_dim: raw::DARK_ACCENT_DIM,
        accent_logo: raw::DARK_ACCENT_LOGO,
        bg_accent_bright: raw::DARK_BG_ACCENT_BRIGHT,
        bg_accent_dark: raw::DARK_BG_ACCENT_DARK,
        bg_a1: raw::DARK_BG_A1,
        bg_a2: raw::DARK_BG_A2,
        bg_a3: raw::DARK_BG_A3,
        bg_a4: raw::DARK_BG_A4,
        bg_a5: raw::DARK_BG_A5,
        bg_b1: raw::DARK_BG_B1,
        bg_b2: raw::DARK_BG_B2,
        bg_a3_transparent: raw::DARK_BG_A3_TRANSPARENT,
        bg_b1_transparent: raw::DARK_BG_B1_TRANSPARENT,
        bg_b2_transparent: raw::DARK_BG_B2_TRANSPARENT,
        divider_bright: raw::DARK_DIVIDER_BRIGHT,
        divider_dim: raw::DARK_DIVIDER_DIM,
        draggable: raw::DRAGGABLE,
    };

    pub const LIGHT: Self = Self {
        is_dark: false,
        fg_1: raw::LIGHT_FG_B1,
        fg_2: raw::LIGHT_FG_A2,
        fg_a1: raw::LIGHT_FG_A1,
        fg_a2: raw::LIGHT_FG_A2,
        fg_a3: raw::LIGHT_FG_A3,
        fg_a4: raw::LIGHT_FG_A4,
        fg_b1: raw::LIGHT_FG_B1,
        accent_main: raw::LIGHT_ACCENT_MAIN,
        accent_bright: raw::LIGHT_ACCENT_BRIGHT,
        accent_dim: raw::LIGHT_ACCENT_DIM,
        accent_logo: raw::LIGHT_ACCENT_LOGO,
        bg_accent_bright: raw::LIGHT_BG_ACCENT_BRIGHT,
        bg_accent_dark: raw::LIGHT_BG_ACCENT_DARK,
        bg_a1: raw::LIGHT_BG_A1,
        bg_a2: raw::LIGHT_BG_A2,
        bg_a3: raw::LIGHT_BG_A3,
        bg_a4: raw::LIGHT_BG_A4,
        bg_a5: raw::LIGHT_BG_A3,
        bg_b1: raw::LIGHT_BG_B1,
        bg_b2: raw::LIGHT_BG_B2,
        bg_a3_transparent: raw::LIGHT_BG_A3_TRANSPARENT,
        bg_b1_transparent: raw::LIGHT_BG_B1_TRANSPARENT,
        bg_b2_transparent: raw::DARK_BG_B2_TRANSPARENT,
        divider_bright: raw::LIGHT_DIVIDER_BRIGHT,
        divider_dim: raw::LIGHT_DIVIDER_DIM,
        draggable: raw::DRAGGABLE,
    };

    pub const fn for_dark(is_dark: bool) -> Self {
        if is_dark {
            Self::DARK
        } else {
            Self::LIGHT
        }
    }
}

/// Resolved dark/light palette for the VLC Redesign UI, backed directly by
/// `design/tokens.css`.
#[derive(Debug, Clone, Copy)]
pub struct VlcPalette {
    pub is_dark: bool,
    pub tokens: VlcThemeTokens,
    pub accent: Color32,
    pub accent_dim: Color32,
    pub accent_soft: Color32,
    pub surface: Color32,
    pub panel: Color32,
    pub sidebar_bg: Color32,
    pub card: Color32,
    pub input_bg: Color32,
    pub hover: Color32,
    pub border: Color32,
    pub divider: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub track_bg: Color32,
    pub toggle_off: Color32,
    pub on_accent: Color32,
    pub icon_default: Color32,
}

pub fn import_colors(bytes: &[u8], file: &str) -> Result<valor_core::settings::VlcSkin, &'static str> {
    use valor_core::settings::VlcSkin;
    if bytes.len() > 262144 { return Err("Skin exceeds 256 KiB"); }
    let skin: crate::skin::ValorSkin = serde_json::from_slice(bytes).map_err(|_| "Invalid skin JSON")?;
    let rgb = |value: Option<String>| -> Result<Option<[u8; 3]>, &'static str> {
        value.map(|s| {
            let hex = s.trim().strip_prefix('#').unwrap_or(s.trim());
            if !hex.is_ascii() || !matches!(hex.len(), 6 | 8) { return Err("Invalid skin color"); }
            let color = crate::skin::parse_hex_color(hex).ok_or("Invalid skin color")?;
            if color.a() != 255 { return Err("Use opaque skin colors"); }
            Ok([color.r(), color.g(), color.b()])
        }).transpose()
    };
    let c = skin.colors;
    let result = VlcSkin {
        enabled: true, file: file.chars().filter(|c| !c.is_control()).take(128).collect(),
        accent: rgb(c.accent)?, surface: rgb(c.content_surface.or(c.window_bg))?,
        panel: rgb(c.chrome_bg)?, sidebar: rgb(c.nav_surface)?, card: rgb(c.card_fill)?,
        field: rgb(c.field_fill)?, primary: rgb(c.text_primary)?, secondary: rgb(c.text_secondary)?,
    };
    if [result.accent, result.surface, result.panel, result.sidebar, result.card, result.field,
        result.primary, result.secondary].iter().all(Option::is_none) {
        return Err("No supported skin colors");
    }
    Ok(result)
}

#[test]
fn vlc_skin_import_is_bounded_and_reversible() {
    let ctx = egui::Context::default();
    let mut skin = import_colors(br##"{"colors":{"accent":"#123456","nav_surface":"#334455"}}"##, "demo.json").unwrap();
    let resolve = |s: &valor_core::settings::VlcSkin| VlcPalette::custom(&ctx, "dark", raw::DARK_ACCENT_MAIN, s);
    assert_eq!(resolve(&skin).accent, Color32::from_rgb(18,52,86));
    assert_eq!(resolve(&skin).sidebar_bg, Color32::from_rgb(51,68,85));
    skin.enabled = false;
    assert_eq!(resolve(&skin).accent, raw::DARK_ACCENT_MAIN);
    assert!(import_colors(&vec![0; 262145], "big.json").is_err());
    assert!(import_colors(r#"{"colors":{"accent":"aé123"}}"#.as_bytes(), "bad.json").is_err());
    assert!(import_colors(b"{}", "empty.json").is_err());
}

impl VlcPalette {
    pub fn custom(ctx: &egui::Context, appearance: &str, accent: Color32, skin: &valor_core::settings::VlcSkin) -> Self {
        if !skin.enabled { return Self::resolve(ctx, appearance, accent); }
        let rgb = |[r,g,b]: [u8; 3]| Color32::from_rgb(r,g,b);
        let mut p = Self::resolve(ctx, appearance, skin.accent.map(rgb).unwrap_or(accent));
        p.tokens.accent_main = p.accent;
        for (color, field, token) in [
            (skin.surface, &mut p.surface, &mut p.tokens.bg_b1),
            (skin.panel, &mut p.panel, &mut p.tokens.bg_a3),
            (skin.sidebar, &mut p.sidebar_bg, &mut p.tokens.bg_a5),
            (skin.card, &mut p.card, &mut p.tokens.bg_a1),
            (skin.field, &mut p.input_bg, &mut p.tokens.bg_b2),
            (skin.primary, &mut p.text_primary, &mut p.tokens.fg_1),
            (skin.secondary, &mut p.text_secondary, &mut p.tokens.fg_a2),
        ] {
            if let Some(value) = color { *field = rgb(value); *token = *field; }
        }
        p
    }

    pub fn resolve(ctx: &egui::Context, appearance: &str, accent: Color32) -> Self {
        let is_dark = match appearance.to_ascii_lowercase().as_str() {
            "light" => false,
            "system" => !matches!(ctx.theme(), egui::Theme::Light),
            _ => true,
        };
        let tk = VlcThemeTokens::for_dark(is_dark);
        let on_accent = if (u32::from(accent.r()) * 299
            + u32::from(accent.g()) * 587
            + u32::from(accent.b()) * 114)
            / 1000
            > 150
        {
            raw::LIGHT_FG_B1
        } else {
            raw::DARK_FG_1
        };
        let (accent_dim, accent_soft) = if accent == tk.accent_main {
            (tk.bg_accent_bright, tk.bg_accent_dark)
        } else {
            (
                Color32::from_rgba_unmultiplied(
                    accent.r(),
                    accent.g(),
                    accent.b(),
                    if is_dark { 78 } else { 64 },
                ),
                Color32::from_rgba_unmultiplied(
                    accent.r(),
                    accent.g(),
                    accent.b(),
                    if is_dark { 40 } else { 32 },
                ),
            )
        };
        Self {
            is_dark,
            tokens: tk,
            accent,
            accent_dim,
            accent_soft,
            surface: tk.bg_b1,
            panel: tk.bg_a3,
            sidebar_bg: tk.bg_a5,
            card: tk.bg_a1,
            input_bg: tk.bg_b2,
            hover: tk.bg_a2,
            border: tk.divider_bright,
            divider: tk.divider_dim,
            text_primary: if is_dark { tk.fg_1 } else { tk.fg_a1 },
            text_secondary: if is_dark { tk.fg_a2 } else { tk.fg_a2 },
            text_muted: tk.fg_a3,
            track_bg: tk.bg_a4,
            toggle_off: tk.bg_a4,
            on_accent,
            icon_default: tk.fg_a2,
        }
    }
}

/// Geometry + palette for the VLC Classic player skin.
///
/// Mirrors VLC's redesign interface rather than a Valor-styled control bar:
/// a chrome bar docked at the bottom, seek line, transport buttons, volume
/// slider, and crisp exported vector icons. Everything scales from 1920x1080.
#[derive(Debug, Clone, Copy)]
pub struct VlcTokens {
    pub scale: f32,

    /// VLC orange (#D37918) or selected accent.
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
        Self {
            scale,
            accent,
            accent_dim: if accent == raw::DARK_ACCENT_MAIN {
                raw::DARK_ACCENT_DIM
            } else {
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 120)
            },
            bar_bg: raw::DARK_BG_A3_TRANSPARENT,
            bar_border: raw::DARK_DIVIDER_DIM,
            button_bg: Color32::TRANSPARENT,
            button_hover: raw::DARK_BG_A2,
            button_active: raw::DARK_BG_ACCENT_BRIGHT,
            text_primary: raw::DARK_FG_1,
            text_secondary: raw::DARK_FG_A2,
            text_disabled: raw::DARK_FG_A3,
            track_bg: raw::DARK_BG_B2,
            buffered_bg: raw::DARK_FG_A3,
            volume_track: raw::DARK_BG_A4,
            focus_ring: accent,

            bar_h: 54.0 * scale,
            seek_h: (4.0 * scale).max(2.0),
            seek_hover_h: (8.0 * scale).max(3.0),
            handle_r: (7.0 * scale).max(3.0),

            btn_size: 32.0 * scale,
            btn_icon: 24.0 * scale,
            btn_icon_stroke: (1.5 * scale).max(1.0),
            group_gap: 4.0 * scale,

            time_font: (14.0 * scale).max(9.0),
            title_font: (14.0 * scale).max(9.0),

            vol_track_w: 120.0 * scale,
            vol_track_h: (4.0 * scale).max(2.0),
            vol_handle_r: (6.0 * scale).max(3.0),

            pill_radius: CornerRadius::same((4.0 * scale).round().max(2.0) as u8),
            bar_radius: CornerRadius::ZERO,

            sub_font_size: (46.0 * scale).max(15.0),
            sub_bottom: 120.0 * scale,
        }
    }

    pub fn px(&self, base: f32) -> f32 {
        base * self.scale
    }
}

#[cfg(test)]
mod tests {
    use super::raw;

    #[test]
    fn all_tokens_css_entries_resolve() {
        let css = include_str!("../../../assets/vlc/tokens.css");
        let mut count = 0usize;
        for line in css.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("--") {
                if let Some((name, val)) = rest.split_once(':') {
                    let hex = val.trim().trim_end_matches(';').trim_start_matches('#');
                    let color = raw::by_name(name)
                        .unwrap_or_else(|| panic!("missing token --{name}"));
                    let expected = match hex.len() {
                        6 => egui::Color32::from_rgb(
                            u8::from_str_radix(&hex[0..2], 16).unwrap(),
                            u8::from_str_radix(&hex[2..4], 16).unwrap(),
                            u8::from_str_radix(&hex[4..6], 16).unwrap(),
                        ),
                        8 => egui::Color32::from_rgba_unmultiplied(
                            u8::from_str_radix(&hex[0..2], 16).unwrap(),
                            u8::from_str_radix(&hex[2..4], 16).unwrap(),
                            u8::from_str_radix(&hex[4..6], 16).unwrap(),
                            u8::from_str_radix(&hex[6..8], 16).unwrap(),
                        ),
                        _ => panic!("unexpected hex value #{hex} for --{name}"),
                    };
                    assert_eq!(color, expected, "token mismatch for --{name}");
                    count += 1;
                }
            }
        }
        assert_eq!(count, raw::TOKEN_COUNT);
    }
}
