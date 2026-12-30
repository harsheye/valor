use egui::{pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, Id, Sense, Stroke, Ui};

use super::super::fonts;
use super::super::icons::draw_svg_icon;
use super::super::tokens::VlcThemeTokens;
use super::eq::EQ_BANDS;
use super::{color_hex_box, slider, text_input, toggle};

/// Shared collapsible container matching all 7 `Audio - *` and `Video - *` specs (360px wide).
///
/// - Collapsed: `h=48`, `bg=Dark/BG/B2`, r6, `"Expand Settings"` + `icons/chevron-right.svg`
/// - Expanded: `bg=Dark/BG/A3`, r6, `"Collapse Settings"` + `icons/chevron-down.svg` + body
pub fn expandable_section(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    id: Id,
    width: f32,
    expanded: &mut bool,
    body: impl FnOnce(&mut Ui),
) {
    let bg = if *expanded { tk.bg_a3 } else { tk.bg_b2 };
    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin {
            left: 0,
            right: 0,
            top: 0,
            bottom: if *expanded { 10 } else { 0 },
        })
        .show(ui, |ui| {
            ui.set_width(width);
            let (hdr, resp) = ui.allocate_exact_size(vec2(width, 48.0), Sense::click());
            let (label, icon) = if *expanded {
                ("Collapse Settings", "icons/chevron-down.svg")
            } else {
                ("Expand Settings", "icons/chevron-right.svg")
            };
            ui.painter().text(
                pos2(hdr.left() + 16.0, hdr.center().y),
                Align2::LEFT_CENTER,
                label,
                fonts::inter_regular(14.0),
                tk.fg_a3,
            );
            draw_svg_icon(
                ui.painter(),
                pos2(hdr.right() - 10.0 - 12.0, hdr.center().y),
                24.0,
                tk.fg_a3,
                icon,
            );
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                *expanded = !*expanded;
            }
            if *expanded {
                body(ui);
            }
        });
    let _ = id;
}

fn section_divider(ui: &mut Ui, tk: &VlcThemeTokens, width: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter()
        .hline(r.x_range(), r.center().y, Stroke::new(1.0, tk.divider_dim));
}

fn labeled_slider_row(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    id: Id,
    width: f32,
    label: &str,
    value_text: Option<&str>,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    ticks: usize,
) -> bool {
    let inner_w = width - 32.0;
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add_space(16.0);
        ui.vertical(|ui| {
            ui.set_width(inner_w);
            ui.spacing_mut().item_spacing.y = 5.0;
            let (lbl_r, _) = ui.allocate_exact_size(vec2(inner_w, 37.0), Sense::hover());
            ui.painter().text(
                pos2(lbl_r.left(), lbl_r.center().y),
                Align2::LEFT_CENTER,
                label,
                fonts::inter_regular(14.0),
                tk.fg_a3,
            );
            if let Some(vt) = value_text {
                ui.painter().text(
                    pos2(lbl_r.right(), lbl_r.center().y),
                    Align2::RIGHT_CENTER,
                    vt,
                    fonts::inter_regular(14.0),
                    tk.fg_a3,
                );
            }
            changed = slider(ui, tk, id, inner_w, value, range, ticks);
            ui.add_space(5.0);
        });
    });
    changed
}

/// `Audio - Equalizer` (`design/screens/audio-equalizer.txt`).
#[derive(Debug, Clone)]
pub struct AudioEqualizerState {
    pub expanded: bool,
    pub preamp: f64,
    pub bands: [f64; 10],
}

impl Default for AudioEqualizerState {
    fn default() -> Self {
        Self {
            expanded: false,
            preamp: 12.0,
            bands: [0.0; 10],
        }
    }
}

pub fn audio_equalizer_section(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    id: Id,
    width: f32,
    state: &mut AudioEqualizerState,
) -> bool {
    let mut changed = false;
    expandable_section(ui, tk, id, width, &mut state.expanded, |ui| {
        let inner_w = width - 32.0;
        let labels = std::iter::once(("Preamp", &mut state.preamp))
            .chain(EQ_BANDS.iter().copied().zip(state.bands.iter_mut()));
        for (idx, (lbl, val)) in labels.enumerate() {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.vertical(|ui| {
                    ui.set_width(inner_w);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.horizontal(|ui| {
                        let (lr, _) = ui.allocate_exact_size(vec2((inner_w - 140.0).max(60.0), 56.0), Sense::hover());
                        ui.painter().text(
                            pos2(lr.left(), lr.center().y),
                            Align2::LEFT_CENTER,
                            lbl,
                            fonts::inter_regular(14.0),
                            tk.fg_a3,
                        );
                        let mut txt = format!("{val:.1} dB");
                        ui.vertical(|ui| {
                            ui.add_space(10.0);
                            if text_input(ui, tk, 140.0, 36.0, &mut txt, "0.0 dB", true).changed() {
                                if let Ok(v) = txt.trim().trim_end_matches("dB").trim().parse::<f64>() {
                                    *val = v.clamp(-20.0, 20.0);
                                    changed = true;
                                }
                            }
                        });
                    });
                    if slider(ui, tk, id.with(("aeq", idx)), inner_w, val, -20.0..=20.0, 0) {
                        changed = true;
                    }
                    ui.add_space(10.0);
                });
            });
        }
    });
    changed
}

/// `Audio - Compressor Settings` (`design/screens/audio-compressor-settings.txt`).
/// Preserves literal `"FM5 / Peak"` verbatim from Figma.
#[derive(Debug, Clone)]
pub struct AudioCompressorState {
    pub expanded: bool,
    pub rms_peak: f64,
    pub attack: f64,
    pub release: f64,
    pub threshold: f64,
    pub ratio: f64,
    pub knee_radius: f64,
    pub makeup_gain: f64,
}

impl Default for AudioCompressorState {
    fn default() -> Self {
        Self {
            expanded: false,
            rms_peak: 0.2,
            attack: 25.0,
            release: 100.0,
            threshold: -11.0,
            ratio: 4.0,
            knee_radius: 5.0,
            makeup_gain: 7.0,
        }
    }
}

pub fn audio_compressor_section(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    id: Id,
    width: f32,
    s: &mut AudioCompressorState,
) -> bool {
    let mut changed = false;
    expandable_section(ui, tk, id, width, &mut s.expanded, |ui| {
        changed |= labeled_slider_row(ui, tk, id.with("fm5"), width, "FM5 / Peak", Some(&format!("{:.1}", s.rms_peak)), &mut s.rms_peak, 0.0..=1.0, 0);
        changed |= labeled_slider_row(ui, tk, id.with("att"), width, "Attack", Some(&format!("{:.1} ms", s.attack)), &mut s.attack, 1.5..=400.0, 0);
        changed |= labeled_slider_row(ui, tk, id.with("rel"), width, "Release", Some(&format!("{:.1} ms", s.release)), &mut s.release, 2.0..=800.0, 0);
        changed |= labeled_slider_row(ui, tk, id.with("thr"), width, "Threshold", Some(&format!("{:.1} dB", s.threshold)), &mut s.threshold, -30.0..=0.0, 0);
        changed |= labeled_slider_row(ui, tk, id.with("rat"), width, "Ratio", Some(&format!("{:.1} : 1", s.ratio)), &mut s.ratio, 1.0..=20.0, 0);
        changed |= labeled_slider_row(ui, tk, id.with("kne"), width, "Knee Radius", Some(&format!("{:.1} dB", s.knee_radius)), &mut s.knee_radius, 1.0..=10.0, 0);
        changed |= labeled_slider_row(ui, tk, id.with("mak"), width, "Makeup Gain", Some(&format!("{:.1} dB", s.makeup_gain)), &mut s.makeup_gain, 0.0..=24.0, 0);
    });
    changed
}

/// `Audio - Spatializer Settings` (`design/screens/audio-spatializer-settings.txt`).
#[derive(Debug, Clone)]
pub struct AudioSpatializerState {
    pub expanded: bool,
    pub size: f64,
    pub width: f64,
    pub wet: f64,
    pub dry: f64,
    pub damp: f64,
}

impl Default for AudioSpatializerState {
    fn default() -> Self {
        Self {
            expanded: false,
            size: 8.0,
            width: 10.0,
            wet: 4.0,
            dry: 5.0,
            damp: 5.0,
        }
    }
}

pub fn audio_spatializer_section(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    id: Id,
    width: f32,
    s: &mut AudioSpatializerState,
) -> bool {
    let mut changed = false;
    expandable_section(ui, tk, id, width, &mut s.expanded, |ui| {
        changed |= labeled_slider_row(ui, tk, id.with("sz"), width, "Size", Some(&format!("{:.1}", s.size)), &mut s.size, 0.0..=10.0, 10);
        changed |= labeled_slider_row(ui, tk, id.with("wd"), width, "Width", Some(&format!("{:.1}", s.width)), &mut s.width, 0.0..=10.0, 10);
        changed |= labeled_slider_row(ui, tk, id.with("wt"), width, "Wet", Some(&format!("{:.1}", s.wet)), &mut s.wet, 0.0..=10.0, 10);
        changed |= labeled_slider_row(ui, tk, id.with("dr"), width, "Dry", Some(&format!("{:.1}", s.dry)), &mut s.dry, 0.0..=10.0, 10);
        changed |= labeled_slider_row(ui, tk, id.with("dm"), width, "Damp", Some(&format!("{:.1}", s.damp)), &mut s.damp, 0.0..=10.0, 10);
    });
    changed
}

/// `Audio - Stereo Widener` (`design/screens/audio-stereo-widener.txt`).
#[derive(Debug, Clone)]
pub struct AudioStereoWidenerState {
    pub expanded: bool,
    pub delay_time: f64,
    pub feedback_gain: f64,
    pub crossfeed: f64,
    pub dry_mix: f64,
}

impl Default for AudioStereoWidenerState {
    fn default() -> Self {
        Self {
            expanded: false,
            delay_time: 20.0,
            feedback_gain: 0.2,
            crossfeed: 0.3,
            dry_mix: 0.8,
        }
    }
}

pub fn audio_stereo_widener_section(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    id: Id,
    width: f32,
    s: &mut AudioStereoWidenerState,
) -> bool {
    let mut changed = false;
    expandable_section(ui, tk, id, width, &mut s.expanded, |ui| {
        changed |= labeled_slider_row(ui, tk, id.with("dl"), width, "Delay Time", Some(&format!("{:.1} ms", s.delay_time)), &mut s.delay_time, 1.0..=100.0, 0);
        changed |= labeled_slider_row(ui, tk, id.with("fb"), width, "Feedback Gain", Some(&format!("{:.1} %", s.feedback_gain)), &mut s.feedback_gain, 0.0..=1.0, 0);
        changed |= labeled_slider_row(ui, tk, id.with("cf"), width, "Crossfeed", Some(&format!("{:.1} %", s.crossfeed)), &mut s.crossfeed, 0.0..=1.0, 0);
        changed |= labeled_slider_row(ui, tk, id.with("dm"), width, "Dry Mix", Some(&format!("{:.1} %", s.dry_mix)), &mut s.dry_mix, 0.0..=1.0, 0);
    });
    changed
}

/// `Video - Essential` (`design/screens/video-essential.txt`).
#[derive(Debug, Clone)]
pub struct VideoEssentialState {
    pub expanded: bool,
    pub hue: f64,
    pub brightness: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub gamma: f64,
    pub sharpen_sigma: f64,
    pub banding_radius: f64,
    pub film_grain: f64,
}

impl Default for VideoEssentialState {
    fn default() -> Self {
        Self {
            expanded: false,
            hue: 0.0,
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            gamma: 0.0,
            sharpen_sigma: 0.0,
            banding_radius: 16.0,
            film_grain: 0.0,
        }
    }
}

pub fn video_essential_section(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    id: Id,
    width: f32,
    s: &mut VideoEssentialState,
) -> bool {
    let mut changed = false;
    expandable_section(ui, tk, id, width, &mut s.expanded, |ui| {
        changed |= labeled_slider_row(ui, tk, id.with("hue"), width, "Hue", None, &mut s.hue, -180.0..=180.0, 10);
        changed |= labeled_slider_row(ui, tk, id.with("bri"), width, "Brightness", None, &mut s.brightness, -100.0..=100.0, 10);
        changed |= labeled_slider_row(ui, tk, id.with("con"), width, "Contrast", None, &mut s.contrast, -100.0..=100.0, 10);
        changed |= labeled_slider_row(ui, tk, id.with("sat"), width, "Saturation", None, &mut s.saturation, -100.0..=100.0, 10);
        changed |= labeled_slider_row(ui, tk, id.with("gam"), width, "Gamma", None, &mut s.gamma, -100.0..=100.0, 10);
        changed |= labeled_slider_row(ui, tk, id.with("shp"), width, "Sharpen Sigma", None, &mut s.sharpen_sigma, 0.0..=2.0, 4);
        changed |= labeled_slider_row(ui, tk, id.with("bnd"), width, "Banding Removal Radius", None, &mut s.banding_radius, 1.0..=64.0, 7);
        changed |= labeled_slider_row(ui, tk, id.with("fgr"), width, "Film Grain Variance", None, &mut s.film_grain, 0.0..=60.0, 10);
    });
    changed
}

/// `Video - Crop` (`design/screens/video-crop.txt`).
#[derive(Debug, Clone, Default)]
pub struct VideoCropState {
    pub expanded: bool,
    pub top: i32,
    pub bottom: i32,
    pub link_tb: bool,
    pub left: i32,
    pub right: i32,
    pub link_lr: bool,
}

fn crop_pill(ui: &mut Ui, tk: &VlcThemeTokens, width: f32, label: &str, val: &mut i32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click_and_drag());
    let mut changed = false;
    if resp.dragged() {
        let next = val.saturating_add(resp.drag_delta().x.round() as i32).clamp(0, 500);
        changed = next != *val;
        *val = next;
    }
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(6), tk.bg_b2);
        p.text(
            pos2(rect.left() + 12.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            fonts::inter_regular(14.0),
            tk.fg_a3,
        );
        p.text(
            rect.right_center() - vec2(8.,0.),
            Align2::RIGHT_CENTER,
            format!("{val} px"),
            fonts::inter_regular(14.0),
            tk.fg_a2,
        );
    }
    changed
}

pub fn video_crop_section(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    id: Id,
    width: f32,
    s: &mut VideoCropState,
) -> bool {
    let mut changed = false;
    expandable_section(ui, tk, id, width, &mut s.expanded, |ui| {
        let pill_w = ((width - 32.0 - 30.0 - 16.0) * 0.5).max(80.0);
        for (a_lbl, a, b_lbl, b, linked) in [
            ("Top", &mut s.top, "Bottom", &mut s.bottom, &mut s.link_tb),
            ("Left", &mut s.left, "Right", &mut s.right, &mut s.link_lr),
        ] {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.spacing_mut().item_spacing.x = 8.0;
                if crop_pill(ui, tk, pill_w, a_lbl, a) {
                    if *linked {
                        *b = *a;
                    }
                    changed = true;
                }
                if crop_pill(ui, tk, pill_w, b_lbl, b) {
                    if *linked {
                        *a = *b;
                    }
                    changed = true;
                }
                let link_col = if *linked { tk.accent_main } else { tk.fg_a2 };
                let (lr, lresp) = ui.allocate_exact_size(vec2(30.0, 32.0), Sense::click());
                if lresp.hovered() || *linked {
                    ui.painter().rect_filled(
                        lr,
                        CornerRadius::same(4),
                        if *linked {
                            tk.bg_accent_bright
                        } else {
                            tk.bg_a3
                        },
                    );
                }
                draw_svg_icon(ui.painter(), lr.center(), 24.0, link_col, "icons/link.svg");
                if lresp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    *linked = !*linked;
                    if *linked && *a != *b {
                        *b = *a;
                        changed = true;
                    }
                }
            });
            ui.add_space(10.0);
        }
    });
    changed
}

/// `Video - Colors` (`design/screens/video-colors.txt`).
#[derive(Debug, Clone)]
pub struct VideoColorsState {
    pub expanded: bool,
    pub color_extraction: bool,
    pub extraction_hex: String,
    pub color_threshold: bool,
    pub threshold_hex: String,
    pub saturation: f64,
    pub similarity: f64,
    pub negate_colors: bool,
    pub posterize: bool,
    pub gradient: bool,
    pub gradient_mode: String,
    pub gradient_color: bool,
    pub gradient_cartoon: bool,
    pub sepia_intensity: f64,
}

impl Default for VideoColorsState {
    fn default() -> Self {
        Self {
            expanded: false,
            color_extraction: false,
            extraction_hex: "#FF0000".into(),
            color_threshold: false,
            threshold_hex: "#FF0000".into(),
            saturation: 0.2,
            similarity: 0.2,
            negate_colors: false,
            posterize: false,
            gradient: false,
            gradient_mode: "Gradient".into(),
            gradient_color: false,
            gradient_cartoon: false,
            sepia_intensity: 0.35,
        }
    }
}

pub fn video_colors_section(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    id: Id,
    width: f32,
    s: &mut VideoColorsState,
) -> bool {
    let mut changed = false;
    expandable_section(ui, tk, id, width, &mut s.expanded, |ui| {
        let inner_w = width - 32.0;
        // Color Extraction
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.set_width(inner_w);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let (lr, _) = ui.allocate_exact_size(vec2((inner_w - 200.0).max(60.0), 32.0), Sense::hover());
                ui.painter().text(lr.left_center(), Align2::LEFT_CENTER, "Color Extraction", fonts::inter_regular(14.0), tk.fg_a3);
                color_hex_box(ui, tk, &s.extraction_hex, Color32::from_rgb(0xFF, 0x00, 0x00));
                if toggle(ui, tk, &mut s.color_extraction).clicked() {
                    changed = true;
                }
            });
        });
        ui.add_space(14.0);
        section_divider(ui, tk, width);
        ui.add_space(14.0);

        // Color Threshold
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let (lr, _) = ui.allocate_exact_size(vec2((inner_w - 200.0).max(60.0), 32.0), Sense::hover());
                ui.painter().text(lr.left_center(), Align2::LEFT_CENTER, "Color Threshold", fonts::inter_regular(14.0), tk.fg_a3);
                color_hex_box(ui, tk, &s.threshold_hex, Color32::from_rgb(0xFF, 0x00, 0x00));
                if toggle(ui, tk, &mut s.color_threshold).clicked() {
                    changed = true;
                }
            });
        });
        changed |= labeled_slider_row(ui, tk, id.with("csat"), width, "Saturation", None, &mut s.saturation, 0.0..=1.0, 0);
        changed |= labeled_slider_row(ui, tk, id.with("csim"), width, "Similarity", None, &mut s.similarity, 0.0..=1.0, 0);

        section_divider(ui, tk, width);
        ui.add_space(10.0);
        for (lbl, val) in [
            ("Negate Colors", &mut s.negate_colors),
            ("Posterize", &mut s.posterize),
        ] {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                let (lr, _) = ui.allocate_exact_size(vec2((inner_w - 76.0).max(60.0), 32.0), Sense::hover());
                ui.painter().text(lr.left_center(), Align2::LEFT_CENTER, lbl, fonts::inter_regular(14.0), tk.fg_a3);
                if toggle(ui, tk, val).clicked() {
                    changed = true;
                }
            });
            ui.add_space(10.0);
            section_divider(ui, tk, width);
            ui.add_space(10.0);
        }

        // Gradient group
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            let (lr, _) = ui.allocate_exact_size(vec2((inner_w - 76.0).max(60.0), 32.0), Sense::hover());
            ui.painter().text(lr.left_center(), Align2::LEFT_CENTER, "Gradient", fonts::inter_regular(14.0), tk.fg_a3);
            if toggle(ui, tk, &mut s.gradient).clicked() {
                changed = true;
            }
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            let (dr, _) = ui.allocate_exact_size(vec2(inner_w, 48.0), Sense::click());
            ui.painter().rect_filled(dr, CornerRadius::same(6), tk.bg_b1);
            ui.painter().rect_filled(dr.shrink(2.0), CornerRadius::same(4), tk.bg_a4);
            ui.painter().text(
                pos2(dr.left() + 18.0, dr.center().y),
                Align2::LEFT_CENTER,
                &s.gradient_mode,
                fonts::inter_regular(14.0),
                tk.fg_a3,
            );
            draw_svg_icon(ui.painter(), pos2(dr.right() - 26.0, dr.center().y), 24.0, tk.fg_a3, "icons/chevron-down.svg");
        });
        ui.add_space(10.0);
        for (lbl, val) in [
            ("Color", &mut s.gradient_color),
            ("Cartoon", &mut s.gradient_cartoon),
        ] {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                let (lr, _) = ui.allocate_exact_size(vec2((inner_w - 76.0).max(60.0), 32.0), Sense::hover());
                ui.painter().text(lr.left_center(), Align2::LEFT_CENTER, lbl, fonts::inter_regular(14.0), tk.fg_a3);
                if toggle(ui, tk, val).clicked() {
                    changed = true;
                }
            });
            ui.add_space(10.0);
        }
        section_divider(ui, tk, width);
        changed |= labeled_slider_row(ui, tk, id.with("sep"), width, "Sepia Intensity", None, &mut s.sepia_intensity, 0.0..=1.0, 3);
    });
    changed
}
