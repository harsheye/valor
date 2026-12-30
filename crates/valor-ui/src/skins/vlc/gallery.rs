use egui::{vec2, CornerRadius, Id, RichText, ScrollArea, Ui};

use super::components::effects::{
    audio_compressor_section, audio_equalizer_section, audio_spatializer_section,
    audio_stereo_widener_section, video_colors_section, video_crop_section,
    video_essential_section, AudioCompressorState, AudioEqualizerState, AudioSpatializerState,
    AudioStereoWidenerState, VideoColorsState, VideoCropState, VideoEssentialState,
};
use super::components::eq::{equalizer, EqState};
use super::components::menus::{
    file_context_menu, folder_context_menu, main_menu, playlist_context_menu, profiles_submenu,
    right_click_menu, sorting_options_menu, view_options_menu,
};
use super::components::{
    button, dropdown, dropdown_options_panel, icon_wrapper, option_row, setting_category,
    slider_with_labels, text_input, toggle, toggle_static, values_segmented, values_stacked,
    DropdownItem, OptionRight, OptionState, AUDIO_VISUALIZERS, EQ_PRESETS, HDR_OPTIONS,
    SETTING_PRESETS, SUB_FILENAME_OPTIONS,
};
use super::fonts;
use super::icons::{svg_icon, ALL_SVG_ICONS};
use super::tokens::VlcThemeTokens;

/// Interactive local state for the Step 3 Component Gallery.
#[derive(Debug, Clone)]
pub struct GalleryState {
    pub toggle_a: bool,
    pub toggle_b: bool,
    pub dropdown_sel: usize,
    pub preset_sel: usize,
    pub eq_preset_sel: usize,
    pub vis_sel: usize,
    pub hdr_sel: usize,
    pub sub_fn_sel: usize,
    pub seg2_sel: usize,
    pub seg3_sel: usize,
    pub stacked_use_second: bool,
    pub stacked_value: String,
    pub speed: f64,
    pub text_val: String,
    pub eq_collapsed: EqState,
    pub eq_expanded: EqState,
    pub audio_eq: AudioEqualizerState,
    pub compressor: AudioCompressorState,
    pub spatializer: AudioSpatializerState,
    pub widener: AudioStereoWidenerState,
    pub vid_essential: VideoEssentialState,
    pub vid_crop: VideoCropState,
    pub vid_colors: VideoColorsState,
    pub list_view: bool,
    pub sort_sel: usize,
    pub profile_sel: usize,
}

impl Default for GalleryState {
    fn default() -> Self {
        let mut eq_expanded = EqState::default();
        eq_expanded.expanded = true;
        Self {
            toggle_a: true,
            toggle_b: false,
            dropdown_sel: 0,
            preset_sel: 5,
            eq_preset_sel: 0,
            vis_sel: 0,
            hdr_sel: 0,
            sub_fn_sel: 3,
            seg2_sel: 0,
            seg3_sel: 1,
            stacked_use_second: false,
            stacked_value: "200%".into(),
            speed: 1.0,
            text_val: "e.g., Favorite Videos".into(),
            eq_collapsed: EqState::default(),
            eq_expanded,
            audio_eq: AudioEqualizerState {
                expanded: true,
                ..Default::default()
            },
            compressor: AudioCompressorState {
                expanded: true,
                ..Default::default()
            },
            spatializer: AudioSpatializerState {
                expanded: true,
                ..Default::default()
            },
            widener: AudioStereoWidenerState {
                expanded: true,
                ..Default::default()
            },
            vid_essential: VideoEssentialState {
                expanded: true,
                ..Default::default()
            },
            vid_crop: VideoCropState {
                expanded: true,
                ..Default::default()
            },
            vid_colors: VideoColorsState {
                expanded: true,
                ..Default::default()
            },
            list_view: true,
            sort_sel: 0,
            profile_sel: 0,
        }
    }
}

fn gallery_heading(ui: &mut Ui, tk: &VlcThemeTokens, title: &str) {
    ui.add_space(18.0);
    ui.label(
        RichText::new(title)
            .font(fonts::inter_medium(16.0))
            .color(tk.fg_1),
    );
    ui.add_space(8.0);
}

fn gallery_card(ui: &mut Ui, tk: &VlcThemeTokens, body: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(tk.bg_b1)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(16))
        .show(ui, body);
}

/// Render the complete Component Gallery page showing every Step 3 component & variant.
pub fn render_gallery(ui: &mut Ui, state: &mut GalleryState) {
    fonts::install_vlc_fonts(ui.ctx());
    let tk = VlcThemeTokens::DARK;

    egui::Frame::new()
        .fill(tk.bg_b2)
        .inner_margin(egui::Margin::same(24))
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("vlc_component_gallery")
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("VLC Design Theme — Component Gallery")
                            .font(fonts::inter_semibold(16.0))
                            .color(tk.fg_1),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} exported SVGs · 52 exact tokens · Inter + DM Mono",
                            ALL_SVG_ICONS.len()
                        ))
                        .font(fonts::inter_regular(12.0))
                        .color(tk.fg_a3),
                    );

                    // Core controls
                    gallery_heading(ui, &tk, "Toggle · Button · Icon Wrapper · Setting Category");
                    gallery_card(ui, &tk, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 16.0;
                            toggle_static(ui, &tk, true);
                            toggle_static(ui, &tk, false);
                            toggle(ui, &tk, &mut state.toggle_a);
                            toggle(ui, &tk, &mut state.toggle_b);
                        });
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            button(
                                ui,
                                &tk,
                                360.0,
                                Some("icons/settings.svg"),
                                "Show Advanced Settings",
                                false,
                            );
                            button(
                                ui,
                                &tk,
                                360.0,
                                Some("icons/settings.svg"),
                                "Show Advanced Settings",
                                true,
                            );
                        });
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            icon_wrapper(ui, &tk, "icons/settings.svg", false);
                            icon_wrapper(ui, &tk, "icons/settings.svg", true);
                            icon_wrapper(ui, &tk, "icons/hdr.svg", false);
                            setting_category(
                                ui,
                                &tk,
                                188.0,
                                "icons/interface.svg",
                                "icons/interface-active.svg",
                                "Interface",
                                false,
                            );
                            setting_category(
                                ui,
                                &tk,
                                188.0,
                                "icons/interface.svg",
                                "icons/interface-active.svg",
                                "Interface",
                                true,
                            );
                        });
                    });

                    // Option rows
                    gallery_heading(ui, &tk, "Option (Default / hover / selected)");
                    gallery_card(ui, &tk, |ui| {
                        option_row(
                            ui,
                            &tk,
                            261.0,
                            48.0,
                            None,
                            true,
                            "Option",
                            None,
                            OptionRight::Check,
                            OptionState::Default,
                            None,
                            6,
                        );
                        option_row(
                            ui,
                            &tk,
                            261.0,
                            48.0,
                            None,
                            true,
                            "Option",
                            None,
                            OptionRight::Check,
                            OptionState::Hover,
                            None,
                            6,
                        );
                        option_row(
                            ui,
                            &tk,
                            261.0,
                            48.0,
                            None,
                            true,
                            "Option",
                            None,
                            OptionRight::Check,
                            OptionState::Selected,
                            None,
                            6,
                        );
                    });

                    // Values & Sliders & Text Input
                    gallery_heading(
                        ui,
                        &tk,
                        "Values (Segmented & Stacked) · Slider · Text Input",
                    );
                    gallery_card(ui, &tk, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 16.0;
                            values_segmented(
                                ui,
                                &tk,
                                213.0,
                                &["Relative", "Pixels"],
                                &mut state.seg2_sel,
                            );
                            values_segmented(ui, &tk, 213.0, &["1", "2", "3"], &mut state.seg3_sel);
                            values_stacked(
                                ui,
                                &tk,
                                Id::unique("gal_vals2"),
                                320.0,
                                "Remember last volume",
                                "Always starts at:",
                                &mut state.stacked_value,
                                &mut state.stacked_use_second,
                            );
                        });
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 16.0;
                            slider_with_labels(
                                ui,
                                &tk,
                                Id::unique("gal_speed"),
                                320.0,
                                &mut state.speed,
                                0.25..=2.0,
                                &["0.25", "0.5", "0.75", "1", "1.25", "1.5", "1.75", "2"],
                            );
                            text_input(
                                ui,
                                &tk,
                                320.0,
                                36.0,
                                &mut state.text_val,
                                "Placeholder...",
                                true,
                            );
                        });
                    });

                    // Dropdowns
                    gallery_heading(ui, &tk, "Dropdowns & Specialized Presets");
                    gallery_card(ui, &tk, |ui| {
                        let sample = [
                            DropdownItem::text("Dropdown"),
                            DropdownItem::text("Option 2"),
                            DropdownItem::text("Option 3"),
                        ];
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                            dropdown(
                                ui,
                                &tk,
                                Id::unique("gal_dd"),
                                320.0,
                                &sample,
                                &mut state.dropdown_sel,
                                false,
                                false,
                            );
                            dropdown(
                                ui,
                                &tk,
                                Id::unique("gal_preset"),
                                320.0,
                                SETTING_PRESETS,
                                &mut state.preset_sel,
                                true,
                                true,
                            );
                            dropdown(
                                ui,
                                &tk,
                                Id::unique("gal_eqp"),
                                320.0,
                                EQ_PRESETS,
                                &mut state.eq_preset_sel,
                                false,
                                true,
                            );
                            dropdown(
                                ui,
                                &tk,
                                Id::unique("gal_vis"),
                                320.0,
                                AUDIO_VISUALIZERS,
                                &mut state.vis_sel,
                                false,
                                true,
                            );
                            dropdown(
                                ui,
                                &tk,
                                Id::unique("gal_hdr"),
                                320.0,
                                HDR_OPTIONS,
                                &mut state.hdr_sel,
                                false,
                                false,
                            );
                            dropdown(
                                ui,
                                &tk,
                                Id::unique("gal_subfn"),
                                320.0,
                                SUB_FILENAME_OPTIONS,
                                &mut state.sub_fn_sel,
                                false,
                                false,
                            );
                        });
                        ui.add_space(12.0);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            dropdown_options_panel(
                                ui,
                                &tk,
                                320.0,
                                44.0,
                                AUDIO_VISUALIZERS,
                                state.vis_sel,
                                true,
                            );
                            dropdown_options_panel(
                                ui,
                                &tk,
                                320.0,
                                44.0,
                                HDR_OPTIONS,
                                state.hdr_sel,
                                false,
                            );
                        });
                    });

                    // EQ
                    gallery_heading(ui, &tk, "EQ (Collapsed & Expanded — 60 Hz to 16 KHz)");
                    gallery_card(ui, &tk, |ui| {
                        equalizer(ui, &tk, 784.0, &mut state.eq_collapsed);
                        ui.add_space(12.0);
                        equalizer(ui, &tk, 784.0, &mut state.eq_expanded);
                    });

                    // Expandable Effect Sections
                    gallery_heading(ui, &tk, "Expandable Audio & Video Effect Sections");
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        ui.vertical(|ui| {
                            audio_compressor_section(
                                ui,
                                &tk,
                                Id::unique("gal_comp"),
                                360.0,
                                &mut state.compressor,
                            );
                            ui.add_space(12.0);
                            audio_spatializer_section(
                                ui,
                                &tk,
                                Id::unique("gal_spat"),
                                360.0,
                                &mut state.spatializer,
                            );
                            ui.add_space(12.0);
                            audio_stereo_widener_section(
                                ui,
                                &tk,
                                Id::unique("gal_wide"),
                                360.0,
                                &mut state.widener,
                            );
                        });
                        ui.vertical(|ui| {
                            video_essential_section(
                                ui,
                                &tk,
                                Id::unique("gal_vess"),
                                360.0,
                                &mut state.vid_essential,
                            );
                            ui.add_space(12.0);
                            video_crop_section(
                                ui,
                                &tk,
                                Id::unique("gal_vcrop"),
                                360.0,
                                &mut state.vid_crop,
                            );
                        });
                        ui.vertical(|ui| {
                            video_colors_section(
                                ui,
                                &tk,
                                Id::unique("gal_vcol"),
                                360.0,
                                &mut state.vid_colors,
                            );
                        });
                        ui.vertical(|ui| {
                            audio_equalizer_section(
                                ui,
                                &tk,
                                Id::unique("gal_aeq"),
                                360.0,
                                &mut state.audio_eq,
                            );
                        });
                    });

                    // Menus
                    gallery_heading(ui, &tk, "Menus & Context Menus");
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        ui.vertical(|ui| {
                            view_options_menu(ui, &tk, state.list_view);
                            ui.add_space(12.0);
                            folder_context_menu(ui, &tk);
                            ui.add_space(12.0);
                            playlist_context_menu(ui, &tk);
                        });
                        ui.vertical(|ui| {
                            sorting_options_menu(ui, &tk, state.sort_sel);
                        });
                        ui.vertical(|ui| {
                            file_context_menu(ui, &tk);
                            ui.add_space(12.0);
                            profiles_submenu(ui, &tk, state.profile_sel);
                        });
                        ui.vertical(|ui| {
                            main_menu(ui, &tk, "Movies");
                            ui.add_space(12.0);
                            right_click_menu(ui, &tk);
                        });
                    });

                    // Icon strip sample (all 206 raw SVGs)
                    gallery_heading(ui, &tk, "All Exported SVG Icons (206)");
                    gallery_card(ui, &tk, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                            for name in ALL_SVG_ICONS {
                                svg_icon(ui, name, 24.0, tk.fg_a2).on_hover_text(*name);
                            }
                        });
                    });
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skins::vlc::components::eq::EQ_BANDS;

    #[test]
    fn eq_bands_match_figma_spec_starting_at_60hz() {
        assert_eq!(
            EQ_BANDS,
            [
                "60 Hz", "170 Hz", "310 Hz", "600 Hz", "1 KHz", "3 KHz", "6 KHz", "12 KHz",
                "14 KHz", "16 KHz"
            ]
        );
        assert!(!EQ_BANDS.contains(&"32 Hz"));
    }

    #[test]
    fn gallery_renders_all_components_without_panic() {
        let ctx = egui::Context::default();
        let mut state = GalleryState::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(1600.0, 1200.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw_input, |ui| {
            render_gallery(ui, &mut state);
        });
        out.textures_delta.clear();
    }
}

/// controls.txt sample data for the native screenshot runner.
pub fn render_panel_sample(ui: &mut Ui, mode: &str) {
    fonts::install_vlc_fonts(ui.ctx());
    if mode == "customize" {
        super::customize::show(
            ui,
            &super::tokens::VlcThemeTokens::DARK,
            &mut Vec::new(),
            false,
        );
        return;
    }
    let tokens = crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let mut state = super::VlcState {
        right_panel_tab: match mode {
            "bookmarks" => 1,
            "chapters" => 2,
            _ => 0,
        },
        ..Default::default()
    };
    let mut snap = valor_player::PlayerSnapshot::default();
    if matches!(mode,"shortcuts"|"context") {
        let mut st=crate::player_ui::PlayerUiState::default();
        let mut send=|_|{};
        let mut c=super::PlayerController::new(&snap,&tokens,None,&mut st,None,&mut send);
        if mode=="shortcuts" {
            state.dialog=Some(super::menus::Dialog::Help);
            super::menus::modal(ui.ctx(),&mut c,&mut state);
        } else {
            let response=ui.interact(ui.max_rect(),ui.scope_id().with("menu_sample"),egui::Sense::click());
            egui::Popup::context_menu(&response).open(true).at_position(egui::pos2(16.,16.))
                .frame(super::bar::menu_frame(&super::palette(ui)))
                .show(|ui| super::bar::context(ui,&mut c,&mut state,&mut false));
        }
        return;
    }
    for (i, duration) in [1386, 1458, 1500, 1355].into_iter().enumerate() {
        snap.queue.push(valor_player::PlayerQueueEntry {
            path: Default::default(),
            title: format!("The Wand_S01E{}.mp4", 11 + i),
            duration_secs: Some(duration),
        });
    }
    for (title, start_secs) in [
        ("Winter", 135.),
        ("Spring", 1785.),
        ("Summer", 3090.),
        ("Fall", 4430.),
        ("Winter (5 Years Later)", 6250.),
    ] {
        snap.chapters.push(valor_player::PlayerChapter {
            title: title.into(),
            start_secs,
        });
    }
    let mut st = crate::player_ui::PlayerUiState::default();
    for (i, start_secs) in [42.023, 44.125].into_iter().enumerate() {
        st.bookmarks.push(valor_core::models::Bookmark {
            id: i.to_string(),
            fingerprint: "sample".into(),
            title: format!("DON’T BLINK {}", i + 1),
            start_secs,
            end_secs: None,
            category: "bookmark".into(),
            created_at: chrono::Utc::now(),
        });
    }
    let canvas = ui.max_rect().expand(20.);
    snap.speed = 1.;
    st.sub_timeline_enabled = false;
    st.audio_downmix = "mono".into();
    st.sub_delay_secs = -4.;
    st.hdr_tm_enabled = true;

    state.quick_options.crop.expanded=mode=="quick-crop";
    state.quick_panel_tab = match mode {
        "tracks-video" => 4,
        "tracks-audio" => 5,
        "tracks-subtitles" => 6,
        "quick-video"|"quick-crop" => 1,
        "quick-audio" => 2,
        "quick-subtitles" => 3,
        _ => 0,
    };
    for (kind, id, title, selected, external) in [
        ("video", 1, "Track 1", true, false),
        ("audio", 1, "English", mode == "quick-audio", false),
        ("audio", 2, "Japanese", mode != "quick-audio", false),
        ("sub", 1, "English", true, false),
        ("sub", 2, "Japanese", false, false),
        ("sub", 3, "The_Wand_S01_EN.srt", false, true),
    ] {
        snap.tracks.push(valor_player::PlayerTrack {
            kind: kind.into(),
            id,
            title: Some(title.into()),
            selected,
            external,
            ..Default::default()
        });
    }
    snap.audio_device = "Headphones".into();
    for name in ["Speakers", "Headphones"] {
        snap.audio_devices.push(valor_player::PlayerAudioDevice {
            name: name.into(),
            description: name.into(),
        });
    }
    let render = if mode.starts_with("tracks-") || mode.starts_with("quick-") {
        super::panels::quick_panel
    } else {
        super::panels::playlist
    };
    render(
        ui,
        &mut super::PlayerController::new(&snap, &tokens, None, &mut st, None, &mut |_| {}),
        &mut state,
        canvas,
        canvas.bottom(),
    );
}

pub fn render_player_sample(ui: &mut Ui, customize: bool, texture: egui::TextureId) {
    let snap = valor_player::PlayerSnapshot {
        token: 1,
        path: Some("The Wand/S01/The Wand S01E11.mp4".into()),
        title: Some("The Wand S01E11".into()),
        state: valor_player::PlaybackState::Paused,
        volume: 75.,
        speed: 1.,
        duration_secs: 1540.,
        position_secs: 130.,
        ..Default::default()
    };
    let mut st = crate::player_ui::PlayerUiState::default();
    st.vlc_preferences.show_file_in_title = true;
    let tokens = crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let state = super::VlcState {
        advanced: customize,
        dialog: customize.then_some(super::menus::Dialog::Customize),
        ..Default::default()
    };
    ui.data_mut(|d| d.insert_temp(Id::unique("vlc_skin_state"), state));
    let shape = egui::Shape::image(
        texture,
        ui.max_rect(),
        egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1., 1.)),
        egui::Color32::WHITE,
    );
    super::render_vlc(
        ui,
        &mut super::PlayerController::new(&snap, &tokens, Some(shape), &mut st, None, &mut |_| {}),
    );
}

pub fn render_player_variant_sample(ui: &mut Ui, mode: &str, texture: egui::TextureId) {
    let remote = mode == "player-remote";
    let about = mode == "about";
    let fs = mode == "player-fs";
    let snap = valor_player::PlayerSnapshot {
        token: 1,
        path: Some(if remote {
            "https://example.invalid/streams/The.Wand.S01E11.mp4".into()
        } else {
            "The Wand/S01/The Wand S01E11.mp4".into()
        }),
        title: Some("The Wand S01E11".into()),
        state: valor_player::PlaybackState::Paused,
        volume: 135.,
        speed: 1.,
        duration_secs: 1540.,
        position_secs: 130.,
        ..Default::default()
    };
    let mut st = crate::player_ui::PlayerUiState::default();
    st.vlc_preferences.show_file_in_title = true;
    let tokens = crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let state = super::VlcState {
        dialog: about.then_some(super::menus::Dialog::About),
        fs_top_bar_last_hover: fs.then(std::time::Instant::now),
        ..Default::default()
    };
    ui.data_mut(|d| d.insert_temp(Id::unique("vlc_skin_state"), state));
    let shape = egui::Shape::image(
        texture,
        ui.max_rect(),
        egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1., 1.)),
        egui::Color32::WHITE,
    );
    let mut noop = |_| {};
    let mut ctrl = super::PlayerController::new(&snap, &tokens, Some(shape), &mut st, None, &mut noop);
    ctrl.fullscreen = fs;
    super::render_vlc(ui, &mut ctrl);
}

pub fn render_page_back_sample(ui: &mut Ui, label: &str, texture: egui::TextureId) {
    ui.painter().image(
        texture,
        ui.max_rect(),
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
        egui::Color32::WHITE,
    );
    let _ = crate::shell::vlc::page_back(ui, label);
}
