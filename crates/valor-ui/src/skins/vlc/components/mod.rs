pub mod effects;
pub mod eq;
pub mod menus;

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Rect, Response, Sense,
    Stroke, StrokeKind, TextEdit, Ui,
};

use super::fonts;
use super::icons::{draw_svg_icon, is_spacer};
use super::tokens::VlcThemeTokens;

/// Visual state for `option` rows (`design/screens/option.txt`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionState {
    Default,
    Hover,
    Selected,
}

/// Right-side slot of an `option` row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionRight<'a> {
    None,
    Check,
    Icon(&'a str),
    Text(&'a str),
}

/// Descriptor for a single item in a `Dropdown` component.
#[derive(Debug, Clone, Copy)]
pub struct DropdownItem<'a> {
    pub label: &'a str,
    pub icon: Option<&'a str>,
    pub muted: bool,
}

impl<'a> DropdownItem<'a> {
    pub const fn text(label: &'a str) -> Self {
        Self {
            label,
            icon: None,
            muted: false,
        }
    }

    pub const fn with_icon(label: &'a str, icon: &'a str) -> Self {
        Self {
            label,
            icon: Some(icon),
            muted: false,
        }
    }

    pub const fn muted_with_icon(label: &'a str, icon: &'a str) -> Self {
        Self {
            label,
            icon: Some(icon),
            muted: true,
        }
    }
}

/// Paint helper for exact-spec `Toggle` (`design/screens/toggle.txt`: 68×32).
pub fn paint_toggle(painter: &egui::Painter, rect: Rect, tk: &VlcThemeTokens, on: bool) {
    painter.rect_filled(rect, CornerRadius::same(6), tk.bg_b2);
    if on {
        let track = Rect::from_min_size(rect.min + vec2(3.0, 3.0), vec2(33.0, 26.0));
        let thumb = Rect::from_min_size(rect.min + vec2(39.0, 3.0), vec2(26.0, 26.0));
        painter.rect_filled(track, CornerRadius::same(3), tk.bg_accent_bright);
        painter.rect_filled(thumb, CornerRadius::same(3), tk.accent_dim);
        painter.text(
            track.center(),
            Align2::CENTER_CENTER,
            "ON",
            fonts::inter_regular(12.0),
            tk.accent_main,
        );
    } else {
        let thumb = Rect::from_min_size(rect.min + vec2(3.0, 3.0), vec2(26.0, 26.0));
        let track = Rect::from_min_size(rect.min + vec2(32.0, 3.0), vec2(33.0, 26.0));
        painter.rect_filled(track, CornerRadius::same(3), tk.bg_a4);
        painter.rect_filled(thumb, CornerRadius::same(3), tk.fg_a4);
        painter.text(
            track.center(),
            Align2::CENTER_CENTER,
            "OFF",
            fonts::inter_regular(12.0),
            tk.fg_a3,
        );
    }
}

/// Interactive `Toggle` component (`design/screens/toggle.txt`: 68×32).
pub fn toggle(ui: &mut Ui, tk: &VlcThemeTokens, value: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(68.0, 32.0), Sense::click());
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        paint_toggle(ui.painter(), rect, tk, *value);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Non-interactive display variant of `Toggle` (for component gallery / previews).
pub fn toggle_static(ui: &mut Ui, tk: &VlcThemeTokens, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(68.0, 32.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_toggle(ui.painter(), rect, tk, on);
    }
    resp
}

/// `Button` component (`design/screens/button.txt`: H=32, r4, gap6, icon 20×20).
///
/// - Default: `bg=Dark/BG/B2`, text=`Dark/FG/A3`
/// - Variant2 (hover/active): `bg=Dark/BG/A4`, text=`Dark/FG/A2`
pub fn button(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    width: f32,
    icon: Option<&str>,
    label: &str,
    variant2: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let hovered = variant2 || resp.hovered();
    let bg = if hovered { tk.bg_a4 } else { tk.bg_b2 };
    let fg = if hovered { tk.fg_a2 } else { tk.fg_a3 };
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(4), bg);
        let font = fonts::inter_regular(14.0);
        let galley = p.layout_no_wrap(label.to_owned(), font, fg);
        let icon_w = if icon.is_some() { 20.0 + 6.0 } else { 0.0 };
        let total_w = icon_w + galley.size().x;
        let mut x = rect.center().x - total_w * 0.5;
        if let Some(name) = icon {
            draw_svg_icon(p, pos2(x + 10.0, rect.center().y), 20.0, fg, name);
            x += 26.0;
        }
        p.galley(pos2(x, rect.center().y - galley.size().y * 0.5), galley, fg);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// `Icon Wrapper` component (`design/screens/icon-wrapper.txt`: 30×32, pad 4, r4, icon 24×24).
pub fn icon_wrapper(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    icon: &str,
    force_hover: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 32.0), Sense::click());
    let hovered = force_hover || resp.hovered();
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if hovered {
            p.rect_filled(
                rect,
                CornerRadius::same(4),
                Color32::from_rgba_unmultiplied(255, 255, 255, 15), // #FFFFFF @ 0.06
            );
        }
        draw_svg_icon(p, rect.center(), 24.0, tk.fg_a2, icon);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// `setting category` component (`design/screens/setting-category.txt`: compact 188×34, r4, pad 8, gap 8).
///
/// Uses `icon_active` when `selected == true` (`selected=yes`) and `icon` when `false` (`selected=no`).
pub fn setting_category(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    width: f32,
    icon: &str,
    icon_active: &str,
    label: &str,
    selected: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if selected {
            p.rect_filled(rect, CornerRadius::same(4), tk.bg_a1);
        } else if resp.hovered() {
            p.rect_filled(rect, CornerRadius::same(4), tk.bg_a2);
        }
        let icon_name = if selected { icon_active } else { icon };
        let fg = if selected { tk.fg_1 } else { tk.fg_a2 };
        let icon_center = pos2(rect.left() + 10.0 + 10.0, rect.center().y);
        draw_svg_icon(p, icon_center, 20.0, if selected { tk.accent_main } else { tk.fg_a2 }, icon_name);
        p.text(
            pos2(rect.left() + 38.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            fonts::inter_regular(13.5),
            fg,
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// `option` row component (`design/screens/option.txt`).
///
/// Default height is `48.0`; `Setting Preset` passes `38.0`, closed `Dropdown` passes `44.0`.
#[allow(clippy::too_many_arguments)]
pub fn option_row(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    width: f32,
    height: f32,
    left_icon: Option<&str>,
    reserve_left_icon: bool,
    label: &str,
    label_color: Option<Color32>,
    right: OptionRight<'_>,
    state: OptionState,
    bg_override: Option<Color32>,
    radius: u8,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let effective_state = if state == OptionState::Default && (resp.hovered() || resp.has_focus()) {
        OptionState::Hover
    } else {
        state
    };
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let bg = bg_override.or(match effective_state {
            OptionState::Default => None,
            OptionState::Hover | OptionState::Selected => Some(tk.bg_a2),
        });
        if let Some(fill) = bg {
            p.rect_filled(rect, CornerRadius::same(radius), fill);
        }

        let mut x = rect.left() + 14.0;
        if let Some(icon) = left_icon {
            if !is_spacer(icon) {
                draw_svg_icon(p, pos2(x + 12.0, rect.center().y), 24.0, tk.fg_a2, icon);
            }
            x += 34.0; // 24px icon + 10px gap
        } else if reserve_left_icon {
            x += 34.0;
        }

        let text_color = label_color.unwrap_or(tk.fg_a2);
        let right_reserve = match right {
            OptionRight::None => 14.0,
            OptionRight::Check | OptionRight::Icon(_) => 14.0 + 24.0 + 10.0,
            OptionRight::Text(text) => 24. + p.layout_no_wrap(text.to_owned(), fonts::inter_regular(14.), tk.fg_a2).size().x,
        };
        let max_text_w = (rect.right() - right_reserve - x).max(20.0);
        let galley = layout_clipped(p, label, fonts::inter_regular(14.0), text_color, max_text_w);
        p.galley(
            pos2(x, rect.center().y - galley.size().y * 0.5),
            galley,
            text_color,
        );

        match right {
            OptionRight::None => {}
            OptionRight::Check => {
                if effective_state == OptionState::Selected {
                    draw_svg_icon(
                        p,
                        pos2(rect.right() - 14.0 - 12.0, rect.center().y),
                        24.0,
                        tk.accent_main,
                        "icons/check-active.svg",
                    );
                }
            }
            OptionRight::Icon(icon) => {
                if !is_spacer(icon) {
                    draw_svg_icon(
                        p,
                        pos2(rect.right() - 14.0 - 12.0, rect.center().y),
                        24.0,
                        tk.fg_a2,
                        icon,
                    );
                }
            }
            OptionRight::Text(shortcut) => {
                p.text(
                    pos2(rect.right() - 14.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    shortcut,
                    fonts::inter_regular(14.0),
                    tk.fg_a3,
                );
            }
        }
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

pub(crate) fn layout_clipped(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping {
        max_width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    painter.layout_job(job)
}

/// Draw an open dropdown options container (`Options` layer in `dropdown.txt`).
pub fn dropdown_options_panel(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    width: f32,
    row_height: f32,
    items: &[DropdownItem<'_>],
    selected: usize,
    reserve_left_icon: bool,
) -> Option<usize> {
    let mut picked = None;
    let total_h = 4.0 + items.len() as f32 * row_height + items.len().saturating_sub(1) as f32 * 2.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, total_h), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(6), tk.bg_a3);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink(2.0))
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.spacing_mut().item_spacing = vec2(0.0, 2.0);
    let inner_w = width - 4.0;
    for (i, item) in items.iter().enumerate() {
        let st = if i == selected {
            OptionState::Selected
        } else {
            OptionState::Default
        };
        let label_col = if item.muted { tk.fg_a3 } else { tk.fg_a2 };
        let resp = option_row(
            &mut child,
            tk,
            inner_w,
            row_height,
            item.icon,
            reserve_left_icon,
            item.label,
            Some(label_col),
            OptionRight::Check,
            st,
            None,
            4,
        );
        if resp.clicked() {
            picked = Some(i);
        }
    }
    picked
}

/// Interactive `Dropdown` component (`design/screens/dropdown.txt`: H=48, bg=B2, r6, pad 2).
#[allow(clippy::too_many_arguments)]
pub fn dropdown(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    id: Id,
    width: f32,
    items: &[DropdownItem<'_>],
    selected: &mut usize,
    open_upward: bool,
    reserve_left_icon: bool,
) -> bool {
    let row_h = 34.0;
    let outer_h = row_h + 4.0;
    let is_open = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let cur = items.get(*selected).or_else(|| items.first());
    let cur_label = cur.map(|i| i.label).unwrap_or("");
    let cur_icon = cur.and_then(|i| i.icon);
    let chevron = if open_upward {
        "icons/chevron-up.svg"
    } else {
        "icons/chevron-down.svg"
    };

    let (outer_rect, _) = ui.allocate_exact_size(vec2(width, outer_h), Sense::hover());
    ui.painter()
        .rect_filled(outer_rect, CornerRadius::same(6), tk.bg_a4);
    let mut trigger_ui = ui.new_child(egui::UiBuilder::new().max_rect(outer_rect.shrink(2.0)));
    let trigger_bg = Some(if is_open { tk.bg_a1 } else { tk.bg_a4 });
    let resp = option_row(
        &mut trigger_ui,
        tk,
        width - 4.0,
        row_h,
        cur_icon,
        reserve_left_icon,
        cur_label,
        Some(tk.fg_a2),
        OptionRight::Icon(chevron),
        OptionState::Default,
        trigger_bg,
        4,
    );
    if resp.clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(id, !is_open));
    }

    let mut changed = false;
    if is_open {
        let list_h = 4.0
            + items.len() as f32 * row_h
            + items.len().saturating_sub(1) as f32 * 2.0;
        let max_list_h = list_h.min(360.0);
        let popup_pos = if open_upward {
            pos2(outer_rect.left(), outer_rect.top() - max_list_h - 4.0)
        } else {
            pos2(outer_rect.left(), outer_rect.bottom() + 4.0)
        };
        let area_resp = egui::Area::new(id.with("popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(popup_pos)
            .show(ui.ctx(), |ui| {
                if list_h > max_list_h {
                    egui::ScrollArea::vertical()
                        .id_salt(id.with("scroll"))
                        .max_height(max_list_h)
                        .show(ui, |ui| {
                            dropdown_options_panel(
                                ui,
                                tk,
                                width,
                                row_h,
                                items,
                                *selected,
                                reserve_left_icon,
                            )
                        })
                        .inner
                } else {
                    dropdown_options_panel(
                        ui,
                        tk,
                        width,
                        row_h,
                        items,
                        *selected,
                        reserve_left_icon,
                    )
                }
            });
        if let Some(pick) = area_resp.inner {
            if pick != *selected {
                *selected = pick;
                changed = true;
            }
            ui.ctx().data_mut(|d| d.insert_temp(id, false));
        } else if ui.input(|i| i.pointer.any_click())
            && !resp.hovered()
            && !area_resp.response.hovered()
        {
            ui.ctx().data_mut(|d| d.insert_temp(id, false));
        }
    }
    changed
}

/// Exact items for `Setting Preset` (`design/screens/setting-preset.txt`).
pub const SETTING_PRESETS: &[DropdownItem<'static>] = &[
    DropdownItem::muted_with_icon("New Preset", "icons/add.svg"),
    DropdownItem::with_icon("Custom Preset 01", "icons/more.svg"),
    DropdownItem::with_icon("Custom Preset 02", "icons/more.svg"),
    DropdownItem::with_icon("Anime", "icons/more.svg"),
    DropdownItem::with_icon("Loud and then Quiet Movies", "icons/more.svg"),
    DropdownItem::text("Default Preset"),
];

/// Exact items for `EQ presets` (`design/screens/eq-presets.txt`).
/// Preserves literal `"Full base"` and `"Full base & treble"` verbatim from Figma.
pub const EQ_PRESETS: &[DropdownItem<'static>] = &[
    DropdownItem::text("None"),
    DropdownItem::with_icon("Flat", "icons/eq.svg"),
    DropdownItem::with_icon("Classical", "icons/eq-classical.svg"),
    DropdownItem::with_icon("Club", "icons/eq-club.svg"),
    DropdownItem::with_icon("Dance", "icons/eq-dance.svg"),
    DropdownItem::with_icon("Full base", "icons/eq-full-bass.svg"),
    DropdownItem::with_icon("Full base & treble", "icons/eq-full-bass-and-treble.svg"),
    DropdownItem::with_icon("Full treble", "icons/eq-full-treble.svg"),
    DropdownItem::with_icon("Headphones", "icons/eq-headphones.svg"),
    DropdownItem::with_icon("Large hall", "icons/eq-large-hall.svg"),
    DropdownItem::with_icon("Live", "icons/eq-live.svg"),
    DropdownItem::with_icon("Party", "icons/eq-party.svg"),
    DropdownItem::with_icon("Pop", "icons/eq-pop.svg"),
    DropdownItem::with_icon("Reggae", "icons/eq-reggae.svg"),
    DropdownItem::with_icon("Rock", "icons/eq-rock.svg"),
    DropdownItem::with_icon("Ska", "icons/eq-ska.svg"),
    DropdownItem::with_icon("Soft", "icons/eq-soft.svg"),
    DropdownItem::with_icon("Soft rock", "icons/eq-soft-rock.svg"),
    DropdownItem::with_icon("Techno", "icons/eq-techno.svg"),
];

/// Exact items for `Audio Visualizer` (`design/screens/audio-visualizer.txt`).
/// Preserves literal `"Spectometer"` verbatim from Figma.
pub const AUDIO_VISUALIZERS: &[DropdownItem<'static>] = &[
    DropdownItem::text("Disabled"),
    DropdownItem::with_icon("Spectometer", "icons/spectometer-two-tone.svg"),
    DropdownItem::with_icon("Scope", "icons/scope-two-tone.svg"),
    DropdownItem::with_icon("Spectrum", "icons/spectrum-two-tone.svg"),
    DropdownItem::with_icon("Waveform", "icons/waveform-two-tone.svg"),
];

/// Exact items for `HDR Options` (`design/screens/hdr-options.txt`).
pub const HDR_OPTIONS: &[DropdownItem<'static>] = &[
    DropdownItem::text("Auto"),
    DropdownItem::text("Off"),
    DropdownItem::text("HDR10"),
    DropdownItem::text("HDR10+"),
    DropdownItem::text("Dolby Vision"),
    DropdownItem::text("HLG"),
];

/// Exact items for `sub filename` (`design/screens/sub-filename.txt`).
pub const SUB_FILENAME_OPTIONS: &[DropdownItem<'static>] = &[
    DropdownItem::text("Off"),
    DropdownItem::text("Any title"),
    DropdownItem::text("Contains title"),
    DropdownItem::text("Title with extra characters"),
    DropdownItem::text("Exact title match"),
];

/// Segmented `Values` picker (`design/screens/values.txt`: H=44, 2 or 3 options, r6 outer, r4 inner).
pub fn values_segmented(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    width: f32,
    options: &[&str],
    selected: &mut usize,
) -> bool {
    values_segmented_height(ui,tk,width,44.,options,selected)
}

pub(super) fn values_segmented_height(ui:&mut Ui,tk:&VlcThemeTokens,width:f32,height:f32,options:&[&str],selected:&mut usize)->bool {
    let n = options.len().max(1);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(6), tk.bg_b2);
    let gap = 2.0;
    let inner_w = (width - 4.0 - gap * (n - 1) as f32) / n as f32;
    let mut changed = false;
    for (i, label) in options.iter().enumerate() {
        let cell = Rect::from_min_size(
            pos2(rect.left() + 2.0 + i as f32 * (inner_w + gap), rect.top() + 2.0),
            vec2(inner_w, height-4.),
        );
        let resp = ui
            .interact(cell, ui.scope_id().with(("seg_opt", i, *label)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let active = i == *selected;
        let bg = if active { tk.bg_accent_bright } else { tk.bg_a4 };
        let fg = if active { tk.accent_main } else { tk.fg_a3 };
        ui.painter().rect_filled(cell, CornerRadius::same(4), bg);
        ui.painter().text(
            cell.center(),
            Align2::CENTER_CENTER,
            *label,
            fonts::inter_regular(14.0),
            fg,
        );
        if resp.clicked() && !active {
            *selected = i;
            changed = true;
        }
    }
    changed
}

/// Stacked `Values` picker with inline value box (`design/screens/values-2.txt`: 320×78).
pub fn values_stacked(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    id: Id,
    width: f32,
    first_label: &str,
    second_label: &str,
    value_text: &mut String,
    use_second: &mut bool,
) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 78.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(6), tk.bg_b2);
    let inner_w = width - 4.0;
    let top = Rect::from_min_size(rect.min + vec2(2.0, 2.0), vec2(inner_w, 36.0));
    let bot = Rect::from_min_size(rect.min + vec2(2.0, 40.0), vec2(inner_w, 36.0));
    let mut changed = false;

    let top_resp = ui
        .interact(top, id.with("top"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let bot_resp = ui
        .interact(bot, id.with("bot"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if top_resp.clicked() && *use_second {
        *use_second = false;
        changed = true;
    }
    if bot_resp.clicked() && !*use_second {
        *use_second = true;
        changed = true;
    }

    let (top_bg, top_fg, bot_bg, bot_fg) = if !*use_second {
        (tk.bg_accent_bright, tk.accent_main, tk.bg_a4, tk.fg_a3)
    } else {
        (tk.bg_a4, tk.fg_a3, tk.bg_accent_bright, tk.accent_main)
    };
    ui.painter().rect_filled(top, CornerRadius::same(4), top_bg);
    ui.painter().text(
        pos2(top.left() + 12.0, top.center().y),
        Align2::LEFT_CENTER,
        first_label,
        fonts::inter_regular(14.0),
        top_fg,
    );

    ui.painter().rect_filled(bot, CornerRadius::same(4), bot_bg);
    ui.painter().text(
        pos2(bot.left() + 12.0, bot.center().y),
        Align2::LEFT_CENTER,
        second_label,
        fonts::inter_regular(14.0),
        bot_fg,
    );

    let input_w = (inner_w - 134.0).max(80.0);
    let input_rect = Rect::from_min_size(
        pos2(bot.right() - 2.0 - input_w, bot.top() + 2.0),
        vec2(input_w, 32.0),
    );
    ui.painter()
        .rect_filled(input_rect, CornerRadius::same(2), tk.bg_b2);
    let text_col = if *use_second {
        tk.fg_a2
    } else {
        Color32::from_rgba_unmultiplied(tk.fg_a2.r(), tk.fg_a2.g(), tk.fg_a2.b(), 102) // 0.4 opacity
    };
    let mut input_ui = ui.new_child(egui::UiBuilder::new().max_rect(input_rect.shrink2(vec2(10.0, 4.0))));
    let te = input_ui.add(
        TextEdit::singleline(value_text)
            .frame(egui::Frame::NONE)
            .font(fonts::inter_regular(14.0))
            .text_color(text_col)
            .desired_width(input_w - 20.0),
    );
    if te.changed() {
        *use_second = true;
        changed = true;
    }
    changed
}

/// Horizontal slider matching Figma specs (`range`: H=16 r6 `bg_b2`, fill `bg_accent_bright` r4,
/// optional ticks `2px` `bg_accent_dark` `h=6`, thumb `8×24` `accent_dim` r4).
pub fn slider(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    id: Id,
    width: f32,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    tick_divisions: usize,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click_and_drag());
    let lo = *range.start();
    let hi = *range.end();
    let span = (hi - lo).max(1e-9);
    let mut changed = false;

    if (resp.clicked() || resp.dragged()) && rect.width() > 8.0 {
        if let Some(pointer) = resp.interact_pointer_pos() {
            let t = ((pointer.x - rect.left() - 4.0) / (rect.width() - 8.0)).clamp(0.0, 1.0);
            let next = lo + f64::from(t) * span;
            if (next - *value).abs() > 1e-9 {
                *value = next;
                changed = true;
            }
        }
    }

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let track = Rect::from_min_size(pos2(rect.left(), rect.top() + 4.0), vec2(width, 16.0));
        p.rect_filled(track, CornerRadius::same(6), tk.bg_b2);

        let frac = ((*value - lo) / span).clamp(0.0, 1.0) as f32;
        let inner_w = (track.width() - 4.0).max(0.0);
        let fill_w = (frac * inner_w).max(0.0);
        if fill_w > 0.0 {
            let fill = Rect::from_min_size(track.min + vec2(2.0, 2.0), vec2(fill_w, 12.0));
            p.rect_filled(fill, CornerRadius::same(4), tk.bg_accent_bright);
        }

        if tick_divisions > 1 {
            for i in 1..tick_divisions {
                let x = track.left() + 2.0 + (i as f32 / tick_divisions as f32) * inner_w;
                p.line_segment(
                    [pos2(x, track.center().y - 3.0), pos2(x, track.center().y + 3.0)],
                    Stroke::new(2.0, tk.bg_accent_dark),
                );
            }
        }

        let thumb_x = track.left() + 4.0 + frac * (track.width() - 8.0);
        let thumb = Rect::from_center_size(pos2(thumb_x, rect.center().y), vec2(8.0, 24.0));
        p.rect_filled(thumb, CornerRadius::same(4), tk.accent_dim);
    }

    let _ = id;
    resp.on_hover_cursor(CursorIcon::Grabbing);
    changed
}

/// Slider paired with explicit tick division count and Figma degree labels beneath.
#[allow(clippy::too_many_arguments)]
pub fn slider_with_ticks_and_labels(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    id: Id,
    width: f32,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    tick_divisions: usize,
    labels: &[&str],
) -> bool {
    let mut changed = false;
    let total_h = if labels.is_empty() { 24.0 } else { 47.0 };
    ui.allocate_ui_with_layout(
        vec2(width, total_h),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 8.0;
            changed = slider(ui, tk, id, width, value, range, tick_divisions);
            if !labels.is_empty() {
                let (lrect, _) = ui.allocate_exact_size(vec2(width, 15.0), Sense::hover());
                let p = ui.painter();
                let last = (labels.len() - 1).max(1) as f32;
                for (i, txt) in labels.iter().enumerate() {
                    let align = if i == 0 {
                        Align2::LEFT_TOP
                    } else if i == labels.len() - 1 {
                        Align2::RIGHT_TOP
                    } else {
                        Align2::CENTER_TOP
                    };
                    let x = lrect.left() + (i as f32 / last) * lrect.width();
                    p.text(
                        pos2(x, lrect.top()),
                        align,
                        *txt,
                        fonts::inter_regular(12.0),
                        tk.fg_a3,
                    );
                }
            }
        },
    );
    changed
}

/// Slider paired with Figma degree labels beneath (`0.25 .. 2` etc.).
#[allow(clippy::too_many_arguments)]
pub fn slider_with_labels(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    id: Id,
    width: f32,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    labels: &[&str],
) -> bool {
    let ticks = labels.len().saturating_sub(1);
    slider_with_ticks_and_labels(ui, tk, id, width, value, range, ticks, labels)
}

/// Figma `text_input` (`bg=Dark/BG/B2`, border `Dark/BG/A4 2px`, r6, pad 12/10/18/10).
pub fn text_input(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    width: f32,
    height: f32,
    text: &mut String,
    placeholder: &str,
    with_border: bool,
) -> Response {
    input_field(ui, tk, width, height, text, placeholder, with_border, false)
}

pub(crate) fn input_field(
    ui: &mut Ui, tk: &VlcThemeTokens, width: f32, height: f32,
    text: &mut String, placeholder: &str, with_border: bool, password: bool,
) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let radius = if with_border { 6 } else { 2 };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(radius), tk.bg_b2);
    if with_border {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(radius),
            Stroke::new(2.0, tk.bg_a4),
            StrokeKind::Inside,
        );
    }
    let inner = rect.shrink2(vec2(12.0, (height - 18.0).max(4.0) * 0.5));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner)
        .layout(egui::Layout::left_to_right(egui::Align::Center)));
    child.spacing_mut().interact_size.y = inner.height();
    let response = child.add(
        TextEdit::singleline(text)
            .password(password)
            .align(Align2::LEFT_CENTER)
            .margin(egui::Margin::ZERO)
            .frame(egui::Frame::NONE)
            .font(fonts::inter_regular(14.0))
            .text_color(tk.fg_a2)
            .hint_text(
                egui::RichText::new(placeholder)
                    .font(fonts::inter_regular(14.0))
                    .color(tk.fg_a3),
            )
            .desired_width(inner.width()),
    );
    if with_border && (response.has_focus() || response.hovered()) {
        ui.painter().rect_stroke(rect, radius, Stroke::new(1., if response.has_focus() {
            tk.accent_main
        } else { tk.divider_bright }), StrokeKind::Inside);
    }
    response
}

/// Read-only value pill box (`bg=Dark/BG/B2`, r6, centered text).
pub fn value_box(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    width: f32,
    height: f32,
    text: &str,
    font_size: f32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), tk.bg_b2);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            fonts::inter_regular(font_size),
            tk.fg_a2,
        );
    }
    resp
}

/// Hex color + swatch pill (`116×32` in `video-colors.txt`, `320×32` in `settings-subtitles-2.txt`).
pub fn color_hex_box_w(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    width: f32,
    hex: &str,
    swatch: Color32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(6), tk.bg_b2);
        p.text(
            pos2(rect.left() + 12.0, rect.center().y),
            Align2::LEFT_CENTER,
            hex,
            fonts::inter_regular(14.0),
            if width >= 200.0 { tk.fg_a2 } else { tk.fg_a3 },
        );
        let sw = Rect::from_min_size(pos2(rect.right() - 5.0 - 22.0, rect.top() + 5.0), vec2(22.0, 22.0));
        p.rect_filled(sw, CornerRadius::same(2), swatch);
        p.rect_stroke(
            sw,
            CornerRadius::same(2),
            Stroke::new(1.5, Color32::from_rgba_unmultiplied(255, 255, 255, 54)),
            StrokeKind::Inside,
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Hex color + swatch pill from `video-colors.txt` (116×32, r6 `bg_b2`, 22×22 swatch r2).
pub fn color_hex_box(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    hex: &str,
    swatch: Color32,
) -> Response {
    color_hex_box_w(ui, tk, 116.0, hex, swatch)
}

pub(crate) fn choice(ui: &mut Ui, selected: bool, label: impl AsRef<str>) -> Response {
    menu_entry(ui, label.as_ref(), None, OptionRight::Check, selected)
}

pub(crate) fn menu_entry(
    ui: &mut Ui, label: &str, icon: Option<&str>, right: OptionRight<'_>, selected: bool,
) -> Response {
    let tk = super::palette(ui).tokens;
    let width = ui.available_width().clamp(204., 284.);
    let state = if selected { OptionState::Selected } else { OptionState::Default };
    let response = option_row(ui, &tk, width, 36., icon, false, label, None, right, state, None, 6);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, label));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(crate) fn submenu(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    let response = menu_entry(ui, label, None, OptionRight::Icon("chevron-right"), false);
    egui::containers::menu::SubMenu::new().show(ui, &response, |ui| {
        super::bar::menu_style(ui);
        add(ui);
    });
}

pub(crate) fn popup_frame(ui: &Ui) -> egui::Frame {
    super::bar::menu_frame(&super::palette(ui))
}
