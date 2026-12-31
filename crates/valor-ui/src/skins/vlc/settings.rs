use egui::{
    pos2, vec2, FontId, Align2, Color32, CornerRadius, CursorIcon, Id, Rect, Sense, Stroke,
    Ui,
};

use super::components::{
    text_input, toggle, DropdownItem,
};
use super::fonts;
use super::icons::draw_svg_icon;
use super::settings_pages::{
    render_audio_content, render_controls_content, render_extensions_content,
    render_interface_content, render_library_content, render_network_content,
    render_performance_content, render_playback_content, render_privacy_content,
    render_recording_content, render_subtitles_content, render_video_content,
    AllSettingsLocalState,
};
use super::tokens::VlcThemeTokens;

/// Exact 13 Settings categories from `design/screens/settings-*.txt`.
/// Enforces exactly one selected item at all times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsPage {
    General,
    Interface,
    Privacy,
    Controls,
    Playback,
    Video,
    Audio,
    Subtitles,
    Library,
    Network,
    Performance,
    Recording,
    Extensions,
}

impl SettingsPage {
    pub const ALL: [Self; 13] = [
        Self::General,
        Self::Interface,
        Self::Privacy,
        Self::Controls,
        Self::Playback,
        Self::Video,
        Self::Audio,
        Self::Subtitles,
        Self::Library,
        Self::Network,
        Self::Performance,
        Self::Recording,
        Self::Extensions,
    ];

    pub const fn icon(self) -> &'static str {
        match self {
            Self::General => "settings",
            Self::Interface => "interface",
            Self::Privacy => "privacy",
            Self::Controls => "hotkeys",
            Self::Playback => "playback",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Subtitles => "subtitles",
            Self::Library => "folder",
            Self::Network => "streaming",
            Self::Performance => "speed",
            Self::Recording => "record",
            Self::Extensions => "plugins",
        }
    }

    pub const fn icon_active(self) -> &'static str {
        match self {
            Self::General => "settings-active",
            Self::Interface => "interface-active",
            Self::Privacy => "privacy",
            Self::Controls => "hotkeys",
            Self::Playback => "playback-settings-active",
            Self::Video => "videos-active",
            Self::Audio => "audio-active",
            Self::Subtitles => "subtitles",
            Self::Library => "folder-selected",
            Self::Network => "streaming-active",
            Self::Performance => "speed-active",
            Self::Recording => "record",
            Self::Extensions => "plugins",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::General => "Global Settings",
            Self::Interface => "Interface Settings",
            Self::Privacy => "Privacy Settings",
            Self::Controls => "Mouse, Keyboard & Remote Controls",
            Self::Playback => "Playback Preferences",
            Self::Video => "Video Defaults",
            Self::Audio => "Audio Defaults",
            Self::Subtitles => "Subtitle Defaults",
            Self::Library => "Playlists, Folders & Files",
            Self::Network => "Network Connections & Security",
            Self::Performance => "Performance Settings",
            Self::Recording => "Recording, Casting & Streaming Out",
            Self::Extensions => "Add-ons & Scripts",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Interface => "Interface",
            Self::Privacy => "Privacy",
            Self::Controls => "Controls",
            Self::Playback => "Playback",
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Subtitles => "Subtitles",
            Self::Library => "Library",
            Self::Network => "Network",
            Self::Performance => "Performance",
            Self::Recording => "Recording",
            Self::Extensions => "Extensions",
        }
    }

}

/// Local UI state for `Global Settings` (`settings-global-2.txt`).
#[derive(Debug, Clone)]
pub struct GlobalSettingsState {
    pub search: String,
    pub language: String,
    pub theme_idx: usize,
    pub accent_idx: usize,
    pub show_confirm_dialogs: bool,
    pub check_updates_auto: bool,
    pub log: valor_core::settings::DiagnosticSettings,
    pub advanced_open: bool,
    pub extra_cli_options: String,
    pub collect_stats: bool,
}

impl Default for GlobalSettingsState {
    fn default() -> Self {
        Self {
            search: String::new(),
            language: "English".into(),
            theme_idx: 0,
            accent_idx: 0,
            show_confirm_dialogs: false,
            check_updates_auto: false,
            log: Default::default(),
            advanced_open: true,
            extra_cli_options: String::new(),
            collect_stats: true,
        }
    }
}

/// Exact compact action button from `settings-*.txt` (`100×32` default, r6, Inter Semi Bold 14px).
pub(crate) fn small_action_button(
    ui: &mut Ui,
    label: &str,
    bg: Color32,
    fg: Color32,
    hover_bg: Color32,
) -> egui::Response {
    small_action_button_w(ui, 100.0, label, bg, fg, hover_bg)
}

pub(crate) fn small_action_button_w(
    ui: &mut Ui,
    width: f32,
    label: &str,
    bg: Color32,
    fg: Color32,
    hover_bg: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if resp.hovered() { hover_bg } else { bg };
        ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            fonts::inter_semibold(14.0),
            fg,
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Compact dropdown matching `settings-*.txt` (`320×36`, inner `316×32`).
pub(crate) fn compact_dropdown(
    ui: &mut Ui,
    _tk: &VlcThemeTokens,
    id: Id,
    width: f32,
    items: &[DropdownItem<'_>],
    selected: &mut usize,
) -> bool {
    super::components::dropdown(ui, _tk, id, width.min(ui.available_width()), items, selected, false, false)
}

pub(crate) fn section_header(ui: &mut Ui, tk: &VlcThemeTokens, title: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 39.0), Sense::hover());
    ui.painter().text(
        pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        title,
        fonts::inter_medium(16.0),
        tk.fg_2,
    );
}

/// Interactive `(i)` info icon with styled dark/light tooltip popup on hover.
pub(crate) fn draw_info_badge(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    center: egui::Pos2,
    id: Id,
    tooltip: &str,
) {
    let rect = Rect::from_center_size(center, vec2(22.0, 22.0));
    let resp = ui.interact(rect, id, Sense::hover());
    let hovered = resp.hovered();
    let icon_color = if hovered { tk.fg_1 } else { tk.fg_a3 };
    draw_svg_icon(ui.painter(), center, 18.0, icon_color, "icons/info.svg");
    if hovered {
        let popup_id = id.with("info_tip");
        egui::Area::new(popup_id)
            .order(egui::Order::Tooltip)
            .interactable(false)
            .fixed_pos(pos2(rect.center().x - 16.0, rect.bottom() + 6.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(tk.bg_b2)
                    .stroke(Stroke::new(1.0, tk.divider_bright))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_max_width(280.0);
                        ui.label(
                            egui::RichText::new(tooltip)
                                .font(fonts::inter_regular(12.0))
                                .color(tk.fg_a2),
                        );
                    });
            });
    }
}

pub(crate) fn setting_row_spec(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    row_h: f32,
    label: &str,
    info_tooltip: Option<&str>,
    control: impl FnOnce(&mut Ui),
) {
    let jump = Id::unique("vlc_row_jump");
    if ui.data(|d| d.get_temp::<&'static str>(jump)) == Some(label) {
        ui.data_mut(|d| d.remove::<&'static str>(jump));
        ui.scroll_to_cursor(Some(egui::Align::Center));
    }
    let stacked = ui.available_width() < 620.;
    let height = if row_h > 44. { row_h + 16. } else { 44. };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(),height + if stacked {28.} else {0.}),Sense::hover());
    let inner_y_center = if stacked { rect.top()+14. } else { rect.center().y };
    let p = ui.painter();
    let translated = super::languages::label(label);
    let galley = crate::ui_kit::layout_single_line_ellipsis(ui.ctx(),&translated,FontId::proportional(13.),tk.fg_a1,(rect.width()-if stacked {30.} else {350.}).max(1.));
    let label_w = galley.size().x;
    p.galley(
        pos2(rect.left(), inner_y_center - galley.size().y * 0.5),
        galley,
        tk.fg_a2,
    );
    if let Some(tip) = info_tooltip {
        draw_info_badge(
            ui,
            tk,
            pos2(rect.left() + label_w + 10.0 + 9.0, inner_y_center),
            ui.scope_id().with(("info_icon", label)),
            tip,
        );
    }

    let ctrl_rect = Rect::from_min_max(
        pos2((rect.right()-310.).max(rect.left()), rect.bottom()-height + 5.),
        pos2(rect.right(), rect.bottom() - 5.0),
    );
    let mut ctrl_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(ctrl_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    ctrl_ui.spacing_mut().item_spacing = vec2(10.0, 0.0);
    control(&mut ctrl_ui);
}

pub(crate) fn reset_requested(ctx: &egui::Context, consume: bool) -> bool {
    let id = Id::unique("vlc_confirm_reset_defaults");
    ctx.data_mut(|data| {
        if consume { data.remove_temp::<bool>(id) } else { data.get_temp::<bool>(id) }
    }).unwrap_or(false)
}

fn reset_button(ui: &mut Ui, tk: &VlcThemeTokens) {
    if small_action_button(ui, "Reset", tk.bg_a4, tk.fg_1, tk.bg_a2).clicked() {
        ui.data_mut(|data| data.insert_temp(Id::unique("vlc_confirm_reset_defaults"), true));
        ui.ctx().request_repaint();
    }
}

#[test]
fn vlc_reset_requests_confirmation_once() {
    let ctx = egui::Context::default();
    let frame = |events| {
        let mut output = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
            reset_button(ui, &VlcThemeTokens::for_dark(true));
        });
        output.textures_delta.clear();
    };
    frame(vec![]);
    assert!(!reset_requested(&ctx, false));
    let pos = pos2(50., 16.);
    for pressed in [true, false] {
        frame(vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
            pos, pressed, button: egui::PointerButton::Primary, modifiers: Default::default(),
        }]);
    }
    assert!(reset_requested(&ctx, false));
    assert!(reset_requested(&ctx, true));
    assert!(!reset_requested(&ctx, true));
}

pub fn render_global_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut GlobalSettingsState) -> bool {
    let mut changed = false;

    let languages = super::languages::names();
    let items: Vec<_> = languages.iter().map(|name| DropdownItem::text(name)).collect();
    const LOG_DETAILS: &[DropdownItem<'static>] = &[
        DropdownItem::text("Errors only"),
        DropdownItem::text("Warnings and errors"),
        DropdownItem::text("Info"),
        DropdownItem::text("Debug"),
    ];
    const LOG_FORMATS: &[DropdownItem<'static>] = &[
        DropdownItem::text("Plain text"),
        DropdownItem::text("HTML"),
    ];
    const SYSLOG_FACILITIES: &[DropdownItem<'static>] = &[
        DropdownItem::text("User"),
        DropdownItem::text("Daemon"),
        DropdownItem::text("Local0"),
    ];

    section_header(ui, tk, "Language");
    setting_row_spec(ui, tk, 36.0, "Interface language", Some("Changes VLC settings labels. Missing translations use English."), |ui| {
        let mut index = languages.iter().position(|s| s == &st.language).unwrap_or(0);
        if compact_dropdown(ui, tk, Id::unique("gs_lang"), 310.0, &items, &mut index) {
            st.language.clone_from(&languages[index]);
            super::languages::select(&st.language);
            changed = true;
        }
    });
    ui.add_space(20.);
    section_header(ui, tk, "Diagnostics");
    setting_row_spec(
        ui,
        tk,
        32.0,
        "Developer mode",
        Some("Enable extra diagnostic overlays and logging controls."),
        |ui| {
            toggle(ui, tk, &mut st.log.developer_mode);
        },
    );
    setting_row_spec(
        ui,
        tk,
        32.0,
        "Save a log",
        Some("Save event locations and numeric playback IDs only. Each log is limited to 5 MiB."),
        |ui| {
            toggle(ui, tk, &mut st.log.save_log);
        },
    );
    setting_row_spec(
        ui,
        tk,
        36.0,
        "Log file",
        Some("Choose a new absolute .log, .txt or .html path. Leave blank for the settings folder. Existing files are preserved."),
        |ui| {
            if small_action_button(ui, "Browse", tk.bg_a4, tk.fg_a2, tk.bg_a2).clicked() {
                ui.data_mut(|d| d.insert_temp(Id::unique("vlc_log_browse"), true));
                ui.ctx().request_repaint();
            }
            text_input(ui, tk, 210.0, 36.0, &mut st.log.log_file, "Settings folder", true);
        },
    );
    setting_row_spec(
        ui,
        tk,
        36.0,
        "Log details",
        Some("Minimum severity level recorded in the diagnostic log."),
        |ui| {
            compact_dropdown(
                ui,
                tk,
                Id::unique("gs_log_details"),
                310.0,
                LOG_DETAILS,
                &mut st.log.log_details_idx,
            );
        },
    );

    ui.add_space(20.0);

    {
        ui.add_space(20.0);
        setting_row_spec(
            ui,
            tk,
            32.0,
            "Show minor warnings",
            Some("Display non-fatal playback and codec warnings."),
            |ui| {
                toggle(ui, tk, &mut st.log.show_minor_warnings);
            },
        );
        setting_row_spec(
            ui,
            tk,
            36.0,
            "Additional command line options",
            Some("Extra arguments passed to the playback engine."),
            |ui| {
                text_input(ui, tk, 310.0, 36.0, &mut st.extra_cli_options, "", true);
            },
        );
        setting_row_spec(
            ui,
            tk,
            36.0,
            "Log format",
            Some("File format used when writing diagnostic logs."),
            |ui| {
                compact_dropdown(
                    ui,
                    tk,
                    Id::unique("gs_log_fmt"),
                    310.0,
                    LOG_FORMATS,
                    &mut st.log.log_format_idx,
                );
            },
        );
        setting_row_spec(
            ui,
            tk,
            32.0,
            "Collect playback statistics",
            Some("Track dropped frames, bitrate, and buffer metrics during playback."),
            |ui| {
                toggle(ui, tk, &mut st.collect_stats);
            },
        );
        setting_row_spec(
            ui,
            tk,
            32.0,
            "Open configurations folder",
            Some("Reveal the folder where settings and cached preferences are stored."),
            |ui| {
                if small_action_button(ui, "Open", tk.bg_a4, tk.fg_a2, tk.bg_a2).clicked() {
                    ui.data_mut(|d| d.insert_temp(Id::unique("vlc_open_config"), true));
                    ui.ctx().request_repaint();
                }
            },
        );
        setting_row_spec(
            ui,
            tk,
            32.0,
            "Reset all settings",
            Some("Review and confirm resetting app preferences, credentials and saved servers."),
            |ui| reset_button(ui, tk),
        );

        ui.add_space(20.0);
        section_header(ui, tk, "Developer Options");
        setting_row_spec(
            ui,
            tk,
            32.0,
            "Write to the system log",
            Some("Send log entries to the operating system logger (syslog/Console)."),
            |ui| {
                toggle(ui, tk, &mut st.log.write_syslog);
            },
        );
        setting_row_spec(
            ui,
            tk,
            32.0,
            "Include debug messages in the system log",
            Some("Emit verbose debug diagnostics when system logging is active."),
            |ui| {
                toggle(ui, tk, &mut st.log.syslog_debug);
            },
        );
        setting_row_spec(
            ui,
            tk,
            32.0,
            "System log identity",
            Some("Application identifier tag attached to system log entries."),
            |ui| {
                let response = text_input(ui, tk, 310.0, 32.0, &mut st.log.syslog_identity, "Valor", true);
                if !st.log.syslog_identity.trim().is_empty() && st.log.identity() != st.log.syslog_identity.trim() {
                    response.on_hover_text("Using Valor. Enter up to 32 letters, digits, dots, underscores or hyphens.");
                }
            },
        );
        setting_row_spec(
            ui,
            tk,
            36.0,
            "System log facility",
            Some("Syslog facility category used for routing log messages."),
            |ui| {
                compact_dropdown(
                    ui,
                    tk,
                    Id::unique("gs_syslog_fac"),
                    310.0,
                    SYSLOG_FACILITIES,
                    &mut st.log.syslog_facility_idx,
                );
            },
        );
    }

    changed
}

/// Render secondary options within the current settings section.
pub fn render_settings_page(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    page: SettingsPage,
    global: &mut GlobalSettingsState,
    all: &mut AllSettingsLocalState,
) -> bool {
    match page {
        SettingsPage::General => render_global_content(ui, tk, global),
        SettingsPage::Interface => render_interface_content(ui, tk, &mut all.interface),
        SettingsPage::Privacy => render_privacy_content(ui, tk, &mut all.privacy),
        SettingsPage::Controls => render_controls_content(ui, tk, &mut all.controls),
        SettingsPage::Playback => render_playback_content(ui, tk, &mut all.playback),
        SettingsPage::Video => render_video_content(ui, tk, &mut all.video),
        SettingsPage::Audio => render_audio_content(ui, tk, &mut all.audio),
        SettingsPage::Subtitles => render_subtitles_content(ui, tk, &mut all.subtitles),
        SettingsPage::Library => render_library_content(ui, tk, &mut all.library),
        SettingsPage::Network => render_network_content(ui, tk, &mut all.network),
        SettingsPage::Performance => render_performance_content(ui, tk, &mut all.performance),
        SettingsPage::Recording => render_recording_content(ui, tk, &mut all.recording),
        SettingsPage::Extensions => render_extensions_content(ui, tk, &mut all.extensions),
    }
}

