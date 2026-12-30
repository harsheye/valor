use egui::{vec2, Color32, Id, Ui};

use super::components::eq::EqState;
use super::components::{
    color_hex_box_w, slider, slider_with_ticks_and_labels, text_input, toggle, values_segmented,
    values_stacked, DropdownItem, AUDIO_VISUALIZERS, SUB_FILENAME_OPTIONS,
};
use super::settings::{
    compact_dropdown, section_header, setting_row_spec, small_action_button,
    small_action_button_w,
};
use super::tokens::VlcThemeTokens;

/// Combined local state for all 12 non-Global Settings pages (`settings-*.txt`).
#[derive(Debug, Clone, Default)]
pub struct AllSettingsLocalState {
    pub interface: InterfaceState,
    pub privacy: PrivacyState,
    pub controls: ControlsState,
    pub playback: PlaybackState,
    pub video: VideoState,
    pub audio: AudioState,
    pub subtitles: SubtitlesState,
    pub library: LibraryState,
    pub network: NetworkState,
    pub performance: PerformanceState,
    pub recording: RecordingState,
    pub extensions: ExtensionsState,
}

// ---------- Interface (`settings-interface-2.txt`) ----------
#[derive(Debug, Clone)]
pub struct InterfaceState {
    pub use_custom_skin: bool,
    pub skin_file: String,
    pub play_inside_main: bool,
    pub resize_to_fit_idx: usize,
    pub remember_window_geo: bool,
    pub always_on_top: bool,
    pub show_decorations: bool,
    pub show_file_in_title: bool,
    pub fullscreen_screen_idx: usize,
    pub start_compact: bool,
    pub auto_hide_controls_idx: usize,
    pub hide_after_secs: f64,
    pub show_controls_fullscreen: bool,
    pub show_tray_icon: bool,
    pub start_minimized_tray: bool,
    pub track_popup_idx: usize,
    pub popup_duration_secs: f64,
    pub playlist_tree: bool,
    pub advanced_open: bool,
    pub window_opacity: f64,
    pub pause_when_minimized: bool,
    pub bring_to_front_idx: usize,
    pub show_cover_art: bool,
    pub file_browser_in_open: bool,
    pub allow_app_icon_change: bool,
    pub fs_controls_opacity: f64,
    pub fs_controls_sensitivity: f64,
}

impl Default for InterfaceState {
    fn default() -> Self {
        Self {
            use_custom_skin: true,
            skin_file: String::new(),
            play_inside_main: true,
            resize_to_fit_idx: 0,
            remember_window_geo: true,
            always_on_top: false,
            show_decorations: true,
            show_file_in_title: true,
            fullscreen_screen_idx: 0,
            start_compact: false,
            auto_hide_controls_idx: 0,
            hide_after_secs: 0.5, // matches settings-interface-2.txt fill 16/316
            show_controls_fullscreen: true,
            show_tray_icon: true,
            start_minimized_tray: false,
            track_popup_idx: 0,
            popup_duration_secs: 4.0, // matches settings-interface-2.txt fill 130/316
            playlist_tree: true,
            advanced_open: true,
            window_opacity: 100.0,
            pause_when_minimized: false,
            bring_to_front_idx: 0,
            show_cover_art: true,
            file_browser_in_open: true,
            allow_app_icon_change: true,
            fs_controls_opacity: 100.0, // matches settings-interface-2.txt fill 315/316
            fs_controls_sensitivity: 1.0, // matches settings-interface-2.txt fill 158/316 (Medium)
        }
    }
}

pub fn render_interface_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut InterfaceState) -> bool {
    let mut changed = false;
    const AUTOHIDE: &[DropdownItem<'static>] = &[DropdownItem::text("In fullscreen only"), DropdownItem::text("Always"), DropdownItem::text("Never")];
    const POPUP: &[DropdownItem<'static>] = &[DropdownItem::text("When minimized"), DropdownItem::text("Always"), DropdownItem::text("Never")];
    const FRONT: &[DropdownItem<'static>] = &[DropdownItem::text("Video"), DropdownItem::text("Always"), DropdownItem::text("Never")];

    section_header(ui, tk, "Skin");
    setting_row_spec(ui, tk, 32.0, "Use a custom skin", Some("Apply a custom skin file to the player interface."), |ui| {
        changed |= toggle(ui, tk, &mut st.use_custom_skin).clicked();
    });
    setting_row_spec(ui, tk, 36.0, "Skin file", Some("Path to the custom skin archive."), |ui| {
        small_action_button(ui, "Browse", tk.bg_a4, tk.fg_a2, tk.bg_a2);
        text_input(ui, tk, 210.0, 36.0, &mut st.skin_file, "", true);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Playback Controls");
    setting_row_spec(ui, tk, 36.0, "Auto-hide the controls", Some("When to automatically hide playback controls."), |ui| {
        changed |= compact_dropdown(ui, tk, Id::unique("if_autohide"), 310.0, AUTOHIDE, &mut st.auto_hide_controls_idx);
    });
    setting_row_spec(ui, tk, 47.0, "Hide after", None, |ui| {
        changed |= slider_with_ticks_and_labels(ui, tk, Id::unique("if_hide_after"), 310.0, &mut st.hide_after_secs, 0.0..=10.0, 20, &["0 s", "5 s", "10s"]);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Notifications and System Tray");
    setting_row_spec(ui, tk, 32.0, "Show a system tray icon", Some("Display an icon in the system notification area."), |ui| {
        changed |= toggle(ui, tk, &mut st.show_tray_icon).clicked();
    });
    setting_row_spec(ui, tk, 32.0, "Start minimized to the tray", Some("Launch directly into the system tray without opening a window."), |ui| {
        changed |= toggle(ui, tk, &mut st.start_minimized_tray).clicked();
    });
    // Preserves literal Figma typo "changew" verbatim from settings-interface-2.txt
    setting_row_spec(ui, tk, 36.0, "Show a popup when the track changes", Some("Display a notification popup when a new track begins."), |ui| {
        changed |= compact_dropdown(ui, tk, Id::unique("if_popup"), 310.0, POPUP, &mut st.track_popup_idx);
    });
    setting_row_spec(ui, tk, 47.0, "Popup duration", None, |ui| {
        changed |= slider_with_ticks_and_labels(ui, tk, Id::unique("if_pop_dur"), 310.0, &mut st.popup_duration_secs, 0.0..=10.0, 20, &["0 s", "5 s", "10s"]);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Playlist");
    setting_row_spec(ui, tk, 32.0, "Show the playlist as a tree", Some("Display nested folder hierarchies inside the playlist."), |ui| {
        changed |= toggle(ui, tk, &mut st.playlist_tree).clicked();
    });

    ui.add_space(20.0);
    {
        ui.add_space(20.0);
        setting_row_spec(ui, tk, 47.0, "Window opacity", None, |ui| {
            changed |= slider_with_ticks_and_labels(ui, tk, Id::unique("if_win_op"), 310.0, &mut st.window_opacity, 10.0..=100.0, 10, &["10%", "100%"]);
        });
        setting_row_spec(ui, tk, 32.0, "Pause video when window is minimized", None, |ui| {
            changed |= toggle(ui, tk, &mut st.pause_when_minimized).clicked();
        });
        setting_row_spec(ui, tk, 36.0, "Bring VLC to the front when playback starts", Some("Raise the player window automatically when playback begins."), |ui| {
            changed |= compact_dropdown(ui, tk, Id::unique("if_front"), 310.0, FRONT, &mut st.bring_to_front_idx);
        });
        setting_row_spec(ui, tk, 32.0, "Show cover art in the window when playing audio", None, |ui| {
            changed |= toggle(ui, tk, &mut st.show_cover_art).clicked();
        });
        setting_row_spec(ui, tk, 32.0, "Show the file browser inside the open dialog", None, |ui| {
            changed |= toggle(ui, tk, &mut st.file_browser_in_open).clicked();
        });
        setting_row_spec(ui, tk, 32.0, "Allow the app icon to change", None, |ui| {
            changed |= toggle(ui, tk, &mut st.allow_app_icon_change).clicked();
        });
        setting_row_spec(ui, tk, 47.0, "Fullscreen controls opacity", None, |ui| {
            changed |= slider_with_ticks_and_labels(ui, tk, Id::unique("if_fs_op"), 310.0, &mut st.fs_controls_opacity, 10.0..=100.0, 10, &["10%", "100%"]);
        });
        setting_row_spec(ui, tk, 47.0, "Fullscreen controls sensitivity", None, |ui| {
            changed |= slider_with_ticks_and_labels(ui, tk, Id::unique("if_fs_sens"), 310.0, &mut st.fs_controls_sensitivity, 0.0..=2.0, 2, &["Low", "Medium", "High"]);
        });
    }
    changed
}

// ---------- Privacy (`settings-privacy.txt`) ----------
#[derive(Debug, Clone)]
pub struct PrivacyState {
    pub save_recent: bool,
    pub remember_pos: bool,
    pub exclude_pattern: String,
    pub fetch_metadata: bool,
    pub submit_lastfm: bool,
    pub lastfm_user: String,
    pub lastfm_password: String,
    pub lastfm_url: String,
    pub clear_requested: bool,
}

impl Default for PrivacyState {
    fn default() -> Self {
        Self {
            save_recent: true,
            remember_pos: true,
            exclude_pattern: String::new(),
            fetch_metadata: false,
            submit_lastfm: false,
            lastfm_user: String::new(),
            lastfm_password: String::new(),
            lastfm_url: String::new(),
            clear_requested: false,
        }
    }
}

pub fn render_privacy_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut PrivacyState) -> bool {
    let mut changed = false;
    section_header(ui, tk, "History");
    setting_row_spec(ui, tk, 36.0, "Never remember items matching", Some("Patterns or folder names excluded from history."), |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.exclude_pattern, "", true);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Network");
    setting_row_spec(ui, tk, 32.0, "Submit played tracks to last.fm", Some("Scrobble audio tracks to your Last.fm profile."), |ui| {
        changed |= toggle(ui, tk, &mut st.submit_lastfm).clicked();
    });
    setting_row_spec(ui, tk, 36.0, "Last.fm username", Some("Your Last.fm account username."), |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.lastfm_user, "", true);
    });
    setting_row_spec(ui, tk, 36.0, "Last.fm password", None, |ui| {
        ui.add(egui::TextEdit::singleline(&mut st.lastfm_password).password(true));
    });
    setting_row_spec(ui, tk, 36.0, "Last.fm submission URL", Some("Endpoint URL used for scrobbling submissions."), |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.lastfm_url, "", true);
    });
    changed
}

// ---------- Controls (`settings-controls.txt`) ----------
#[derive(Debug, Clone)]
pub struct ControlsState {
    pub skip_very_short: String,
    pub skip_short: String,
    pub skip_medium: String,
    pub skip_long: String,
    pub single_click_idx: usize,
    pub double_click_idx: usize,
    pub scroll_wheel_idx: usize,
    pub horiz_scroll_idx: usize,
    pub reverse_scroll: bool,
    pub web_remote: bool,
    pub remote_port: String,
    pub dup_scroll_wheel_idx: usize,
    pub dup_horiz_scroll_idx: usize,
    pub dup_reverse_scroll: bool,
    pub advanced_open: bool,
}

impl Default for ControlsState {
    fn default() -> Self {
        Self {
            skip_very_short: "3 s".into(),
            skip_short: "10 s".into(),
            skip_medium: "60 s".into(),
            skip_long: "300 s".into(),
            single_click_idx: 0,
            double_click_idx: 0,
            scroll_wheel_idx: 0,
            horiz_scroll_idx: 0,
            reverse_scroll: false,
            web_remote: false,
            remote_port: "8080".into(),
            dup_scroll_wheel_idx: 0,
            dup_horiz_scroll_idx: 0,
            dup_reverse_scroll: false,
            advanced_open: false,
        }
    }
}

pub fn render_controls_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut ControlsState) -> bool {
    const SINGLE: &[DropdownItem<'static>] = &[DropdownItem::text("Play / Pause"), DropdownItem::text("Nothing")];
    const DOUBLE: &[DropdownItem<'static>] = &[DropdownItem::text("Toggle fullscreen"), DropdownItem::text("Play / Pause")];
    const SCROLL: &[DropdownItem<'static>] = &[DropdownItem::text("Volume"), DropdownItem::text("Seek")];
    const HSCROLL: &[DropdownItem<'static>] = &[DropdownItem::text("Seek"), DropdownItem::text("Volume")];

    setting_row_spec(ui, tk, 32.0, "Reset all shortcuts", None, |ui| {
        small_action_button_w(ui, 310.0, "Reset", tk.bg_a4, tk.fg_a2, tk.bg_a2);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Skip Amounts");
    setting_row_spec(ui, tk, 36.0, "Very short skip", None, |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.skip_very_short, "3 s", true);
    });
    setting_row_spec(ui, tk, 36.0, "Short skip", None, |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.skip_short, "10 s", true);
    });
    setting_row_spec(ui, tk, 36.0, "Medium skip", None, |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.skip_medium, "60 s", true);
    });
    setting_row_spec(ui, tk, 36.0, "Long skip", None, |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.skip_long, "300 s", true);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Mouse");
    setting_row_spec(ui, tk, 36.0, "Single click on the video", None, |ui| {
        compact_dropdown(ui, tk, Id::unique("ct_sc"), 310.0, SINGLE, &mut st.single_click_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Double click on the video", None, |ui| {
        compact_dropdown(ui, tk, Id::unique("ct_dc"), 310.0, DOUBLE, &mut st.double_click_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Scroll wheel", None, |ui| {
        compact_dropdown(ui, tk, Id::unique("ct_sw"), 310.0, SCROLL, &mut st.scroll_wheel_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Horizontal scroll", None, |ui| {
        compact_dropdown(ui, tk, Id::unique("ct_hs"), 310.0, HSCROLL, &mut st.horiz_scroll_idx);
    });
    setting_row_spec(ui, tk, 32.0, "Reverse scroll direction", None, |ui| {
        toggle(ui, tk, &mut st.reverse_scroll);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Remotes");
    setting_row_spec(ui, tk, 32.0, "Web remote control", None, |ui| {
        toggle(ui, tk, &mut st.web_remote);
    });
    setting_row_spec(ui, tk, 36.0, "Port", None, |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.remote_port, "8080", true);
    });
    ui.add_space(20.0);
    false
}

// ---------- Playback (`settings-playback-2.txt`) ----------
#[derive(Debug, Clone)]
pub struct PlaybackState {
    pub continue_idx: usize,
    pub autoplay_on_open: bool,
    pub default_speed: f64,
    pub pause_other_audio: bool,
    pub video_quality_idx: usize,
    pub menu_lang_idx: usize,
    pub default_audio_track: String,
    pub default_sub_track: String,
    pub repeat_idx: usize,
    pub shuffle: bool,
    pub stop_after_each: bool,
    pub when_finished_idx: usize,
    pub seek_precisely: bool,
    pub show_thumb_scrub: bool,
    pub optical_drive_idx: usize,
    pub repair_avi_idx: usize,
    pub load_matching_mkv: bool,
    pub advanced_open: bool,
    pub timeshift_folder: String,
    pub timeshift_size_idx: usize,
}

impl Default for PlaybackState {
    fn default() -> Self {
        Self {
            continue_idx: 0,
            autoplay_on_open: true,
            default_speed: 1.0,
            pause_other_audio: true,
            video_quality_idx: 0,
            menu_lang_idx: 0,
            default_audio_track: "1".into(),
            default_sub_track: "1".into(),
            repeat_idx: 0,
            shuffle: true,
            stop_after_each: true,
            when_finished_idx: 0,
            seek_precisely: true,
            show_thumb_scrub: true,
            optical_drive_idx: 0,
            repair_avi_idx: 0,
            load_matching_mkv: true,
            advanced_open: true,
            timeshift_folder: String::new(),
            timeshift_size_idx: 1,
        }
    }
}

pub fn render_playback_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut PlaybackState) -> bool {
    let mut changed = false;
    const DRV: &[DropdownItem<'static>] = &[DropdownItem::text("-")];
    const AVI: &[DropdownItem<'static>] = &[DropdownItem::text("Ask"), DropdownItem::text("Always fix"), DropdownItem::text("Never")];
    const BUF: &[DropdownItem<'static>] = &[DropdownItem::text("Small"), DropdownItem::text("Medium"), DropdownItem::text("Large")];

    section_header(ui, tk, "Seeking");
    setting_row_spec(ui, tk, 32.0, "Seek precisely", Some("Seek to the exact frame instead of the nearest keyframe."), |ui| {
        changed |= toggle(ui, tk, &mut st.seek_precisely).clicked();
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Files & Discs");
    setting_row_spec(ui, tk, 36.0, "Default optical drive", Some("Device path used when opening discs."), |ui| {
        compact_dropdown(ui, tk, Id::unique("pb_drv"), 310.0, DRV, &mut st.optical_drive_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Repair damaged AVI files", Some("Action when opening broken or incomplete AVI indexes."), |ui| {
        compact_dropdown(ui, tk, Id::unique("pb_avi"), 310.0, AVI, &mut st.repair_avi_idx);
    });
    setting_row_spec(ui, tk, 32.0, "Load matching .mkv files from the same folder", Some("Automatically load sibling .mkv files with matching names."), |ui| {
        toggle(ui, tk, &mut st.load_matching_mkv);
    });

    ui.add_space(20.0);
    {
        ui.add_space(20.0);
        setting_row_spec(ui, tk, 36.0, "Time-shift buffer folder", Some("Directory used to store temporary live-stream buffer data."), |ui| {
            small_action_button(ui, "Browse", tk.bg_a4, tk.fg_a2, tk.bg_a2);
            text_input(ui, tk, 210.0, 36.0, &mut st.timeshift_folder, "", true);
        });
        setting_row_spec(ui, tk, 36.0, "Time-shift buffer size", Some("Maximum disk space allocated for the time-shift buffer."), |ui| {
            compact_dropdown(ui, tk, Id::unique("pb_tsbuf"), 310.0, BUF, &mut st.timeshift_size_idx);
        });
    }
    changed
}

// ---------- Video (`settings-video-2.txt`) ----------
#[derive(Debug, Clone)]
pub struct VideoState {
    pub enable_video: bool,
    pub start_fullscreen: bool,
    pub stop_screensaver: bool,
    pub desktop_wallpaper: bool,
    pub hue: f64,
    pub brightness: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub gamma: f64,
    pub deinterlace_idx: usize,
    pub deinterlace_method_idx: usize,
    pub aspect_idx: usize,
    pub crop_idx: usize,
    pub scale_to_window: bool,
    pub zoom_idx: usize,
    pub position_idx: usize,
    pub snap_folder: String,
    pub snap_prefix: String,
    pub snap_format_idx: usize,
    pub snap_size_idx: usize,
    pub snap_sequential: bool,
    pub snap_preview: bool,
    pub advanced_open: bool,
    pub custom_aspect: String,
    pub custom_crop: String,
    pub monitor_par: String,
    pub timeshift_size_idx: usize,
}

impl Default for VideoState {
    fn default() -> Self {
        Self {
            enable_video: true,
            start_fullscreen: false,
            stop_screensaver: true,
            desktop_wallpaper: false,
            hue: 0.0,
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            gamma: 0.0,
            deinterlace_idx: 0,
            deinterlace_method_idx: 0,
            aspect_idx: 0,
            crop_idx: 0,
            scale_to_window: true,
            zoom_idx: 0,
            position_idx: 0,
            snap_folder: String::new(),
            snap_prefix: "1".into(),
            snap_format_idx: 0,
            snap_size_idx: 0,
            snap_sequential: true,
            snap_preview: true,
            advanced_open: true,
            custom_aspect: String::new(),
            custom_crop: String::new(),
            monitor_par: "1:1".into(),
            timeshift_size_idx: 1,
        }
    }
}

pub fn render_video_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut VideoState) -> bool {
    let mut changed = false;
    const AUTO: &[DropdownItem<'static>] = &[DropdownItem::text("Automatic"), DropdownItem::text("On"), DropdownItem::text("Off")];
    const ASPECT: &[DropdownItem<'static>] = &[DropdownItem::text("Automatic"), DropdownItem::text("16:9"), DropdownItem::text("4:3"), DropdownItem::text("21:9"), DropdownItem::text("1:1")];
    const CROP: &[DropdownItem<'static>] = &[DropdownItem::text("None"), DropdownItem::text("16:9"), DropdownItem::text("4:3"), DropdownItem::text("21:9"), DropdownItem::text("1:1")];
    const ZOOM: &[DropdownItem<'static>] = &[DropdownItem::text("Fit"), DropdownItem::text("Fill"), DropdownItem::text("100%")];
    const POS: &[DropdownItem<'static>] = &[DropdownItem::text("Center"), DropdownItem::text("Top"), DropdownItem::text("Bottom")];
    const FMT: &[DropdownItem<'static>] = &[DropdownItem::text("PNG"), DropdownItem::text("JPG"), DropdownItem::text("WEBP")];
    const SIZE: &[DropdownItem<'static>] = &[DropdownItem::text("Same as video"), DropdownItem::text("Original")];

    section_header(ui, tk, "Image adjustments");
    setting_row_spec(ui, tk, 32.0, "Hue", None, |ui| {
        changed |= slider(ui, tk, Id::unique("vd_hue"), 310.0, &mut st.hue, -180.0..=180.0, 2);
    });
    setting_row_spec(ui, tk, 32.0, "Brightness", None, |ui| {
        changed |= slider(ui, tk, Id::unique("vd_bri"), 310.0, &mut st.brightness, -100.0..=100.0, 2);
    });
    setting_row_spec(ui, tk, 32.0, "Contrast", None, |ui| {
        changed |= slider(ui, tk, Id::unique("vd_con"), 310.0, &mut st.contrast, -100.0..=100.0, 2);
    });
    setting_row_spec(ui, tk, 32.0, "Saturation", None, |ui| {
        changed |= slider(ui, tk, Id::unique("vd_sat"), 310.0, &mut st.saturation, -100.0..=100.0, 3);
    });
    setting_row_spec(ui, tk, 32.0, "Gamma", None, |ui| {
        changed |= slider(ui, tk, Id::unique("vd_gam"), 310.0, &mut st.gamma, -100.0..=100.0, 10);
    });
    ui.add_space(20.0);
    section_header(ui, tk, "Deinterlacing");
    setting_row_spec(ui, tk, 36.0, "Deinterlacing", Some("Enable or disable deinterlacing for interlaced video."), |ui| {
        changed |= compact_dropdown(ui, tk, Id::unique("vd_deint"), 310.0, AUTO, &mut st.deinterlace_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Method", Some("Algorithm used when deinterlacing is active."), |ui| {
        changed |= compact_dropdown(ui, tk, Id::unique("vd_dmeth"), 310.0, AUTO, &mut st.deinterlace_method_idx);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Framing");
    setting_row_spec(ui, tk, 36.0, "Aspect ratio", Some("Override the display aspect ratio."), |ui| {
        changed |= compact_dropdown(ui, tk, Id::unique("vd_aspect"), 310.0, ASPECT, &mut st.aspect_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Crop", Some("Crop the video frame to a target ratio."), |ui| {
        changed |= compact_dropdown(ui, tk, Id::unique("vd_crop"), 310.0, CROP, &mut st.crop_idx);
    });
    setting_row_spec(ui, tk, 32.0, "Scale video to the window", Some("Automatically scale video to fit the window size."), |ui| {
        toggle(ui, tk, &mut st.scale_to_window);
    });
    setting_row_spec(ui, tk, 36.0, "Zoom", Some("Default video zoom mode."), |ui| {
        compact_dropdown(ui, tk, Id::unique("vd_zoom"), 310.0, ZOOM, &mut st.zoom_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Position in the window", Some("Alignment of video within the viewport."), |ui| {
        compact_dropdown(ui, tk, Id::unique("vd_pos"), 310.0, POS, &mut st.position_idx);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Snapshots");
    setting_row_spec(ui, tk, 36.0, "Save to", Some("Folder where video snapshots are saved."), |ui| {
        small_action_button(ui, "Browse", tk.bg_a4, tk.fg_a2, tk.bg_a2);
        text_input(ui, tk, 210.0, 36.0, &mut st.snap_folder, "", true);
    });
    setting_row_spec(ui, tk, 36.0, "File name prefix", Some("Prefix added to saved snapshot filenames."), |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.snap_prefix, "1", true);
    });
    setting_row_spec(ui, tk, 36.0, "Format", Some("Image format for saved snapshots."), |ui| {
        compact_dropdown(ui, tk, Id::unique("vd_sfmt"), 310.0, FMT, &mut st.snap_format_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Size", Some("Output resolution for captured snapshots."), |ui| {
        compact_dropdown(ui, tk, Id::unique("vd_ssz"), 310.0, SIZE, &mut st.snap_size_idx);
    });
    setting_row_spec(ui, tk, 32.0, "Number files sequentially", Some("Append incrementing numbers instead of timestamps."), |ui| {
        toggle(ui, tk, &mut st.snap_sequential);
    });
    setting_row_spec(ui, tk, 32.0, "Show a preview after capture", Some("Briefly display a thumbnail when taking a snapshot."), |ui| {
        toggle(ui, tk, &mut st.snap_preview);
    });

    ui.add_space(20.0);
    {
        ui.add_space(20.0);
        setting_row_spec(ui, tk, 36.0, "Custom aspect ratios", Some("Comma-separated list of custom aspect ratios."), |ui| {
            text_input(ui, tk, 310.0, 36.0, &mut st.custom_aspect, "", true);
        });
        setting_row_spec(ui, tk, 36.0, "Custom crop ratios", Some("Comma-separated list of custom crop ratios."), |ui| {
            text_input(ui, tk, 310.0, 36.0, &mut st.custom_crop, "", true);
        });
        setting_row_spec(ui, tk, 36.0, "Monitor pixel aspect ratio", Some("Pixel aspect ratio of your display (default 1:1)."), |ui| {
            text_input(ui, tk, 310.0, 36.0, &mut st.monitor_par, "1:1", true);
        });
        // Literal label preserved verbatim from settings-video-2.txt

    }
    changed
}

// ---------- Audio (`settings-audio-2.txt`) ----------
#[derive(Debug, Clone)]
pub struct AudioState {
    pub enable_audio: bool,
    pub output_device_idx: usize,
    pub speaker_setup_idx: usize,
    pub max_volume: f64,
    pub startup_use_fixed: bool,
    pub startup_volume: String,
    pub volume_step: String,
    pub normalize_loudness: bool,
    pub target_level: String,
    pub night_mode: bool,
    pub replay_gain_idx: usize,
    pub replay_gain_preamp: String,
    pub eq_enabled: bool,
    pub eq_preset_idx: usize,
    pub eq: EqState,
    pub two_pass: bool,
    pub spatial_audio: bool,
    pub spatial_mode_idx: usize,
    pub stereo_widening: bool,
    pub compressor: bool,
    pub pitch_shift: String,
    pub chorus_flanger: bool,
    pub karaoke: bool,
    pub preferred_lang_idx: usize,
    pub audio_delay: String,
    pub visualizer_idx: usize,
    pub advanced_open: bool,
    pub passthrough: bool,
    pub dolby_idx: usize,
    pub resampling_idx: usize,
    pub media_role_idx: usize,
    pub vis_size_idx: usize,
}

impl Default for AudioState {
    fn default() -> Self {
        let mut eq = EqState::default();
        eq.expanded = true; // matches settings-audio-2.txt
        Self {
            enable_audio: true,
            output_device_idx: 0,
            speaker_setup_idx: 0,
            max_volume: 200.0,
            startup_use_fixed: false,
            startup_volume: "200%".into(),
            volume_step: "1".into(),
            normalize_loudness: false,
            target_level: "1".into(),
            night_mode: false,
            replay_gain_idx: 0,
            replay_gain_preamp: "0.0".into(),
            eq_enabled: false,
            eq_preset_idx: 0,
            eq,
            two_pass: false,
            spatial_audio: false,
            spatial_mode_idx: 0,
            stereo_widening: false,
            compressor: false,
            pitch_shift: "0.00".into(),
            chorus_flanger: false,
            karaoke: false,
            preferred_lang_idx: 0,
            audio_delay: "0.00".into(),
            visualizer_idx: 0,
            advanced_open: true,
            passthrough: false,
            dolby_idx: 0,
            resampling_idx: 0,
            media_role_idx: 0,
            vis_size_idx: 0,
        }
    }
}

pub fn render_audio_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut AudioState) -> bool {
    let mut changed = false;
    const RG: &[DropdownItem<'static>] = &[DropdownItem::text("Off"), DropdownItem::text("Track"), DropdownItem::text("Album")];
    const SPAT: &[DropdownItem<'static>] = &[DropdownItem::text("Headphone virtualization"), DropdownItem::text("Surround")];
    const DOLBY: &[DropdownItem<'static>] = &[DropdownItem::text("Automatic"), DropdownItem::text("On"), DropdownItem::text("Off")];
    const RESAMP: &[DropdownItem<'static>] = &[DropdownItem::text("Balanced"), DropdownItem::text("High"), DropdownItem::text("Fast")];
    const ROLE: &[DropdownItem<'static>] = &[DropdownItem::text("Video"), DropdownItem::text("Music"), DropdownItem::text("Communication")];
    const VSZ: &[DropdownItem<'static>] = &[DropdownItem::text("Match window"), DropdownItem::text("720p"), DropdownItem::text("1080p")];

    section_header(ui, tk, "Loudness");
    setting_row_spec(ui, tk, 32.0, "Normalize loudness", Some("Automatically balance loud and quiet passages."), |ui| {
        changed |= toggle(ui, tk, &mut st.normalize_loudness).clicked();
    });
    setting_row_spec(ui, tk, 36.0, "Target level", Some("Target loudness normalization level."), |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.target_level, "1", true);
    });
    setting_row_spec(ui, tk, 32.0, "Night mode", Some("Compress dynamic range for quieter listening."), |ui| {
        changed |= toggle(ui, tk, &mut st.night_mode).clicked();
    });
    setting_row_spec(ui, tk, 36.0, "Replay gain", Some("Apply ReplayGain metadata tags when available."), |ui| {
        compact_dropdown(ui, tk, Id::unique("au_rg"), 310.0, RG, &mut st.replay_gain_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Replay gain preamp", Some("Pre-amplification offset for ReplayGain playback."), |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.replay_gain_preamp, "0.0", true);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Audio processing");
    setting_row_spec(ui, tk, 32.0, "Equalizer", Some("Enable the 10-band graphic equalizer."), |ui| {
        changed |= toggle(ui, tk, &mut st.eq_enabled).clicked();
    });
    ui.add_space(8.0);

    ui.add_space(8.0);
    setting_row_spec(ui, tk, 32.0, "Two-pass", Some("Apply two-pass equalizer filtering for cleaner output."), |ui| {
        toggle(ui, tk, &mut st.two_pass);
    });
    setting_row_spec(ui, tk, 32.0, "Spatial audio", Some("Enable spatial soundstage processing."), |ui| {
        toggle(ui, tk, &mut st.spatial_audio);
    });
    setting_row_spec(ui, tk, 36.0, "Spatial audio mode", Some("Algorithm used for spatial audio rendering."), |ui| {
        compact_dropdown(ui, tk, Id::unique("au_spatm"), 310.0, SPAT, &mut st.spatial_mode_idx);
    });
    setting_row_spec(ui, tk, 32.0, "Stereo widening", Some("Widen perceived stereo image width."), |ui| {
        toggle(ui, tk, &mut st.stereo_widening);
    });
    setting_row_spec(ui, tk, 32.0, "Compressor", Some("Enable dynamic range compressor."), |ui| {
        toggle(ui, tk, &mut st.compressor);
    });
    setting_row_spec(ui, tk, 36.0, "Pitch shift", Some("Shift audio pitch in semitones."), |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.pitch_shift, "0.00", true);
    });
    setting_row_spec(ui, tk, 32.0, "Chorus/flanger", Some("Apply chorus/flanger modulation effect."), |ui| {
        toggle(ui, tk, &mut st.chorus_flanger);
    });
    setting_row_spec(ui, tk, 32.0, "Karaoke", Some("Attenuate center-panned vocal frequencies."), |ui| {
        toggle(ui, tk, &mut st.karaoke);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Tracks");
    setting_row_spec(ui, tk, 36.0, "Audio delay", Some("Offset audio timing in seconds to sync with video."), |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.audio_delay, "0.00", true);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Visualization");
    setting_row_spec(ui, tk, 36.0, "Visualizer", Some("Audio visualizer displayed during music playback."), |ui| {
        compact_dropdown(ui, tk, Id::unique("au_vis"), 310.0, AUDIO_VISUALIZERS, &mut st.visualizer_idx);
    });

    ui.add_space(20.0);
    {
        ui.add_space(20.0);
        setting_row_spec(ui, tk, 32.0, "Pass compressed audio to the receiver", Some("Enable S/PDIF or HDMI bitstream passthrough."), |ui| {
            toggle(ui, tk, &mut st.passthrough);
        });
        setting_row_spec(ui, tk, 36.0, "Detect Dolby Surround", Some("Automatically detect Dolby Surround encoding."), |ui| {
            compact_dropdown(ui, tk, Id::unique("au_dolby"), 310.0, DOLBY, &mut st.dolby_idx);
        });
        setting_row_spec(ui, tk, 36.0, "Resampling quality", Some("Trade CPU usage for sample-rate conversion accuracy."), |ui| {
            compact_dropdown(ui, tk, Id::unique("au_resamp"), 310.0, RESAMP, &mut st.resampling_idx);
        });
        setting_row_spec(ui, tk, 36.0, "Media role", Some("Audio session role advertised to the OS mixer."), |ui| {
            compact_dropdown(ui, tk, Id::unique("au_role"), 310.0, ROLE, &mut st.media_role_idx);
        });
        setting_row_spec(ui, tk, 36.0, "Visualization size", Some("Render resolution for audio visualizers."), |ui| {
            compact_dropdown(ui, tk, Id::unique("au_vsz"), 310.0, VSZ, &mut st.vis_size_idx);
        });
    }
    changed
}

// ---------- Subtitles (`settings-subtitles-2.txt`) ----------
#[derive(Debug, Clone)]
pub struct SubtitlesState {
    pub enable_subs: bool,
    pub preferred_lang_idx: usize,
    pub encoding_idx: usize,
    pub auto_load: bool,
    pub matching_idx: usize,
    pub font: String,
    pub size_mode_idx: usize,
    pub font_size_idx: usize,
    pub bold: bool,
    pub text_opacity: f64,
    pub outline_idx: usize,
    pub shadow: bool,
    pub shadow_dist_idx: usize,
    pub bg_mode_idx: usize,
    pub bg_opacity: f64,
    pub vert_pos_idx: usize,
    pub delay_secs: f64,
    pub osd_shortcuts: bool,
    pub osd_feedback_secs: f64,
    pub osd_filename: bool,
    pub osd_filename_secs: f64,
    pub advanced_open: bool,
    pub extra_folders: String,
    pub ignore_ass_styles: bool,
    pub shadow_angle: String,
    pub text_dir_idx: usize,
    pub mono_font: String,
    pub vis_size_idx: usize,
}

impl Default for SubtitlesState {
    fn default() -> Self {
        Self {
            enable_subs: true,
            preferred_lang_idx: 0,
            encoding_idx: 0,
            auto_load: true,
            matching_idx: 3,
            font: "System, sans-serif".into(),
            size_mode_idx: 0,
            font_size_idx: 0,
            bold: false,
            text_opacity: 100.0,
            outline_idx: 1,
            shadow: true,
            shadow_dist_idx: 0,
            bg_mode_idx: 0,
            bg_opacity: 50.0,
            vert_pos_idx: 0,
            delay_secs: 0.0,
            osd_shortcuts: true,
            osd_feedback_secs: 2.0,
            osd_filename: true,
            osd_filename_secs: 5.0,
            advanced_open: true,
            extra_folders: String::new(),
            ignore_ass_styles: false,
            shadow_angle: "0".into(),
            text_dir_idx: 0,
            mono_font: "System monospace".into(),
            vis_size_idx: 0,
        }
    }
}

pub fn render_subtitles_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut SubtitlesState) -> bool {
    const OUT: &[DropdownItem<'static>] = &[DropdownItem::text("None"), DropdownItem::text("Normal"), DropdownItem::text("Thick")];
    const SDIST: &[DropdownItem<'static>] = &[DropdownItem::text("Small"), DropdownItem::text("Medium"), DropdownItem::text("Large")];
    const BG: &[DropdownItem<'static>] = &[DropdownItem::text("None"), DropdownItem::text("Box")];
    const VPOS: &[DropdownItem<'static>] = &[DropdownItem::text("Bottom"), DropdownItem::text("Center"), DropdownItem::text("Top")];
    const DIR: &[DropdownItem<'static>] = &[DropdownItem::text("Automatic"), DropdownItem::text("LTR"), DropdownItem::text("RTL")];

    section_header(ui, tk, "Loading Subtitles");
    setting_row_spec(ui, tk, 32.0, "Load subtitle files automatically", Some("Automatically detect external subtitle files next to video."), |ui| {
        toggle(ui, tk, &mut st.auto_load);
    });
    setting_row_spec(ui, tk, 36.0, "File name matching", Some("How strictly external subtitle names must match the video."), |ui| {
        compact_dropdown(ui, tk, Id::unique("sb_match"), 310.0, SUB_FILENAME_OPTIONS, &mut st.matching_idx);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Subtitle styling");
    setting_row_spec(ui, tk, 44.0, "Size values", Some("Scale subtitle font size relatively or in fixed pixels."), |ui| {
        values_segmented(ui, tk, 310.0, &["Relative", "Pixels"], &mut st.size_mode_idx);
    });
    setting_row_spec(ui, tk, 32.0, "Bold", None, |ui| {
        toggle(ui, tk, &mut st.bold);
    });
    setting_row_spec(ui, tk, 47.0, "Text opacity", None, |ui| {
        slider_with_ticks_and_labels(ui, tk, Id::unique("sb_top"), 310.0, &mut st.text_opacity, 0.0..=100.0, 10, &["0%", "50%", "100%"]);
    });
    setting_row_spec(ui, tk, 36.0, "Outline thickness", None, |ui| {
        compact_dropdown(ui, tk, Id::unique("sb_out"), 310.0, OUT, &mut st.outline_idx);
    });
    setting_row_spec(ui, tk, 32.0, "Outline color", None, |ui| {
        color_hex_box_w(ui, tk, 310.0, "#000000", Color32::BLACK);
    });
    setting_row_spec(ui, tk, 32.0, "Shadow", None, |ui| {
        toggle(ui, tk, &mut st.shadow);
    });
    setting_row_spec(ui, tk, 32.0, "Shadow color", None, |ui| {
        color_hex_box_w(ui, tk, 310.0, "#000000", Color32::BLACK);
    });
    setting_row_spec(ui, tk, 36.0, "Shadow distance", None, |ui| {
        compact_dropdown(ui, tk, Id::unique("sb_sd"), 310.0, SDIST, &mut st.shadow_dist_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Background", None, |ui| {
        compact_dropdown(ui, tk, Id::unique("sb_bg"), 310.0, BG, &mut st.bg_mode_idx);
    });
    setting_row_spec(ui, tk, 32.0, "Background color", None, |ui| {
        color_hex_box_w(ui, tk, 310.0, "#000000", Color32::BLACK);
    });
    setting_row_spec(ui, tk, 47.0, "Background opacity", None, |ui| {
        slider_with_ticks_and_labels(ui, tk, Id::unique("sb_bgop"), 310.0, &mut st.bg_opacity, 0.0..=100.0, 10, &["0%", "50%", "100%"]);
    });
    setting_row_spec(ui, tk, 36.0, "Vertical position", None, |ui| {
        compact_dropdown(ui, tk, Id::unique("sb_vp"), 310.0, VPOS, &mut st.vert_pos_idx);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Timing");
    setting_row_spec(ui, tk, 47.0, "Subtitle delay", None, |ui| {
        slider_with_ticks_and_labels(ui, tk, Id::unique("sb_dly"), 310.0, &mut st.delay_secs, -5.0..=5.0, 10, &["-5 s", "0 s", "+5 s"]);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "On-Screen Messages");
    setting_row_spec(ui, tk, 32.0, "Show feedback for shortcuts", Some("Show transient OSD messages when pressing hotkeys."), |ui| {
        toggle(ui, tk, &mut st.osd_shortcuts);
    });
    setting_row_spec(ui, tk, 47.0, "Show feedback for", None, |ui| {
        slider_with_ticks_and_labels(ui, tk, Id::unique("sb_osd_s"), 310.0, &mut st.osd_feedback_secs, 0.5..=5.0, 9, &["0.5 s", "5 s"]);
    });
    setting_row_spec(ui, tk, 32.0, "Show filename when a video starts", Some("Briefly display the filename when playback starts."), |ui| {
        toggle(ui, tk, &mut st.osd_filename);
    });
    setting_row_spec(ui, tk, 47.0, "Show filename for", None, |ui| {
        slider_with_ticks_and_labels(ui, tk, Id::unique("sb_osd_f"), 310.0, &mut st.osd_filename_secs, 1.0..=10.0, 9, &["1 s", "10 s"]);
    });

    ui.add_space(20.0);
    {
        ui.add_space(20.0);
        setting_row_spec(ui, tk, 36.0, "Load subtitles from these folders", Some("Additional directories searched for matching subtitle files."), |ui| {
            text_input(ui, tk, 310.0, 36.0, &mut st.extra_folders, "", true);
        });
        setting_row_spec(ui, tk, 32.0, "Ignore styling in ASS and SSA subtitles", Some("Override embedded ASS/SSA fonts and colors with defaults."), |ui| {
            toggle(ui, tk, &mut st.ignore_ass_styles);
        });
        setting_row_spec(ui, tk, 36.0, "Shadow angle", Some("Drop-shadow direction in degrees."), |ui| {
            text_input(ui, tk, 310.0, 36.0, &mut st.shadow_angle, "0", true);
        });
        setting_row_spec(ui, tk, 36.0, "Text direction", Some("Override left-to-right or right-to-left script direction."), |ui| {
            compact_dropdown(ui, tk, Id::unique("sb_dir"), 310.0, DIR, &mut st.text_dir_idx);
        });
        setting_row_spec(ui, tk, 36.0, "Monospace font", Some("Fallback font for fixed-width subtitle lines."), |ui| {
            text_input(ui, tk, 310.0, 36.0, &mut st.mono_font, "System monospace", true);
        });

    }
    false
}

// ---------- Library (`settings-library.txt`) ----------
#[derive(Debug, Clone)]
pub struct LibraryState {
    pub single_window: bool,
    pub apply_from_fm: bool,
    pub enqueue_instead: bool,
    pub open_folder_idx: usize,
    pub show_hidden: bool,
    pub fetch_art_idx: usize,
    pub use_library: bool,
    pub advanced_open: bool,
}

impl Default for LibraryState {
    fn default() -> Self {
        Self {
            single_window: false,
            apply_from_fm: false,
            enqueue_instead: false,
            open_folder_idx: 0,
            show_hidden: false,
            fetch_art_idx: 0,
            use_library: true,
            advanced_open: false,
        }
    }
}

pub fn render_library_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut LibraryState) -> bool {
    const FLD: &[DropdownItem<'static>] = &[DropdownItem::text("Include subfolders"), DropdownItem::text("Current folder only")];
    section_header(ui, tk, "Opening Files");
    setting_row_spec(ui, tk, 32.0, "Only allow one VLC window", Some("Reuse the existing player window when opening files."), |ui| {
        toggle(ui, tk, &mut st.single_window);
    });
    setting_row_spec(ui, tk, 32.0, "Apply to files opened from the file manager", Some("Apply single-window rule to OS file associations."), |ui| {
        toggle(ui, tk, &mut st.apply_from_fm);
    });
    setting_row_spec(ui, tk, 32.0, "Add to the playlist instead of replacing it", Some("Append newly opened media to the active queue."), |ui| {
        toggle(ui, tk, &mut st.enqueue_instead);
    });
    setting_row_spec(ui, tk, 36.0, "When opening a folder", Some("Control recursive folder scanning."), |ui| {
        compact_dropdown(ui, tk, Id::unique("lb_fld"), 310.0, FLD, &mut st.open_folder_idx);
    });
    setting_row_spec(ui, tk, 32.0, "Show hidden files", Some("Include dotfiles when browsing folders."), |ui| {
        toggle(ui, tk, &mut st.show_hidden);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Metadata & Artwork");
    setting_row_spec(ui, tk, 32.0, "Use the media library", Some("Persist indexed folders and collections in the library database."), |ui| {
        toggle(ui, tk, &mut st.use_library);
    });

    ui.add_space(20.0);
    false
}

// ---------- Network (`settings-network.txt`) ----------
#[derive(Debug, Clone)]
pub struct NetworkState {
    pub buffering_idx: usize,
    pub local_files: f64,
    pub discs: f64,
    pub streams: f64,
    pub live_capture: f64,
    pub http_proxy: String,
    pub proxy_password: String,
    pub verify_certs: bool,
    pub cipher_idx: usize,
    pub advanced_open: bool,
}

impl Default for NetworkState {
    fn default() -> Self {
        Self {
            buffering_idx: 0,
            local_files: 0.3,
            discs: 0.3,
            streams: 0.5,
            live_capture: 0.3,
            http_proxy: "System proxy".into(),
            proxy_password: String::new(),
            verify_certs: true,
            cipher_idx: 0,
            advanced_open: false,
        }
    }
}

pub fn render_network_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut NetworkState) -> bool {
    const BUF: &[DropdownItem<'static>] = &[DropdownItem::text("Normal"), DropdownItem::text("Low latency"), DropdownItem::text("High")];
    const CIPH: &[DropdownItem<'static>] = &[DropdownItem::text("Balanced"), DropdownItem::text("Strict")];
    section_header(ui, tk, "Buffering");
    setting_row_spec(ui, tk, 36.0, "Buffering", Some("Preset cache sizing for playback sources."), |ui| {
        compact_dropdown(ui, tk, Id::unique("nw_buf"), 310.0, BUF, &mut st.buffering_idx);
    });
    setting_row_spec(ui, tk, 32.0, "Local files", None, |ui| {
        slider(ui, tk, Id::unique("nw_loc"), 310.0, &mut st.local_files, 0.0..=1.0, 0);
    });
    setting_row_spec(ui, tk, 32.0, "Discs", None, |ui| {
        slider(ui, tk, Id::unique("nw_dsc"), 310.0, &mut st.discs, 0.0..=1.0, 0);
    });
    setting_row_spec(ui, tk, 32.0, "Network streams", None, |ui| {
        slider(ui, tk, Id::unique("nw_str"), 310.0, &mut st.streams, 0.0..=1.0, 0);
    });
    setting_row_spec(ui, tk, 32.0, "Live capture", None, |ui| {
        slider(ui, tk, Id::unique("nw_liv"), 310.0, &mut st.live_capture, 0.0..=1.0, 0);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Proxy");
    setting_row_spec(ui, tk, 36.0, "HTTP proxy", Some("Proxy server address used for HTTP/HTTPS streams."), |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.http_proxy, "System proxy", true);
    });
    setting_row_spec(ui, tk, 36.0, "HTTP proxy password", Some("Password required by the configured HTTP proxy."), |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.proxy_password, "", true);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Security");
    setting_row_spec(ui, tk, 32.0, "Verify certificates against the system trust store", Some("Reject untrusted TLS certificates on secure streams."), |ui| {
        toggle(ui, tk, &mut st.verify_certs);
    });
    setting_row_spec(ui, tk, 36.0, "Cipher preference", Some("TLS cipher suite selection preference."), |ui| {
        compact_dropdown(ui, tk, Id::unique("nw_ciph"), 310.0, CIPH, &mut st.cipher_idx);
    });

    ui.add_space(20.0);
    false
}

// ---------- Performance (`settings-performance.txt`) ----------
#[derive(Debug, Clone)]
pub struct PerformanceState {
    pub hwdec_idx: usize,
    pub postproc_idx: usize,
    pub h264_loop_idx: usize,
    pub threads: String,
    pub drop_frames: bool,
    pub realtime_prio: bool,
    pub process_prio: String,
    pub advanced_open: bool,
    pub encoder_idx: usize,
    pub decoder_idx: usize,
    pub clock_sync_idx: usize,
    pub clock_jitter: String,
    pub clock_ref_avg: String,
}

impl Default for PerformanceState {
    fn default() -> Self {
        Self {
            hwdec_idx: 0,
            postproc_idx: 0,
            h264_loop_idx: 0,
            threads: "0".into(),
            drop_frames: true,
            realtime_prio: false,
            process_prio: "0".into(),
            advanced_open: true,
            encoder_idx: 0,
            decoder_idx: 0,
            clock_sync_idx: 0,
            clock_jitter: "5000 ms".into(),
            clock_ref_avg: "40".into(),
        }
    }
}

pub fn render_performance_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut PerformanceState) -> bool {
    const AUTO: &[DropdownItem<'static>] = &[DropdownItem::text("Automatic"), DropdownItem::text("Off")];
    const OFF: &[DropdownItem<'static>] = &[DropdownItem::text("Off"), DropdownItem::text("On")];
    const NEV: &[DropdownItem<'static>] = &[DropdownItem::text("Never"), DropdownItem::text("Non-ref"), DropdownItem::text("All")];
    const DEF: &[DropdownItem<'static>] = &[DropdownItem::text("Default"), DropdownItem::text("Enabled"), DropdownItem::text("Disabled")];

    section_header(ui, tk, "Decoding");
    setting_row_spec(ui, tk, 36.0, "Video post-processing", Some("Quality level of post-processing filters."), |ui| {
        compact_dropdown(ui, tk, Id::unique("pf_pp"), 310.0, OFF, &mut st.postproc_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Skip the H.264 loop filter", Some("Skip deblocking to reduce CPU load on slower hardware."), |ui| {
        compact_dropdown(ui, tk, Id::unique("pf_lp"), 310.0, NEV, &mut st.h264_loop_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Decoding threads", Some("Number of threads used for software decoding (0 = auto)."), |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.threads, "0", true);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Smooth Playback");
    setting_row_spec(ui, tk, 32.0, "Drop frames when the system can't keep up", None, |ui| {
        toggle(ui, tk, &mut st.drop_frames);
    });
    setting_row_spec(ui, tk, 32.0, "Give VLC real-time priority", None, |ui| {
        toggle(ui, tk, &mut st.realtime_prio);
    });
    setting_row_spec(ui, tk, 36.0, "Process priority", Some("Scheduling priority offset for the player process."), |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.process_prio, "0", true);
    });
    setting_row_spec(ui, tk, 32.0, "Rescan plugins", None, |ui| {
        small_action_button(ui, "Rescan", tk.bg_a4, tk.fg_a2, tk.bg_a2);
    });

    ui.add_space(20.0);
    {
        ui.add_space(20.0);
        section_header(ui, tk, "Developer");
        setting_row_spec(ui, tk, 36.0, "Encoder", Some("Preferred video/audio encoder module."), |ui| {
            compact_dropdown(ui, tk, Id::unique("pf_enc"), 310.0, AUTO, &mut st.encoder_idx);
        });
        setting_row_spec(ui, tk, 36.0, "Decoder", Some("Preferred video/audio decoder module."), |ui| {
            compact_dropdown(ui, tk, Id::unique("pf_dec"), 310.0, AUTO, &mut st.decoder_idx);
        });
        setting_row_spec(ui, tk, 36.0, "Clock synchronisation", Some("Synchronize audio/video playback clock to the source."), |ui| {
            compact_dropdown(ui, tk, Id::unique("pf_cs"), 310.0, DEF, &mut st.clock_sync_idx);
        });
        setting_row_spec(ui, tk, 36.0, "Clock jitter", Some("Maximum expected input clock jitter in milliseconds."), |ui| {
            text_input(ui, tk, 310.0, 36.0, &mut st.clock_jitter, "5000 ms", true);
        });
        setting_row_spec(ui, tk, 36.0, "Clock reference averaging", Some("Window length for smoothing clock reference samples."), |ui| {
            text_input(ui, tk, 310.0, 36.0, &mut st.clock_ref_avg, "40", true);
        });
    }
    false
}

// ---------- Recording (`settings-recording.txt`) ----------
#[derive(Debug, Clone)]
pub struct RecordingState {
    pub save_folder: String,
    pub remux_only: bool,
    pub discover_cast: bool,
    pub cast_quality_idx: usize,
    pub play_locally: bool,
    pub include_audio: bool,
    pub include_video: bool,
    pub include_subtitles: bool,
    pub preset_idx: usize,
    pub tuning_idx: usize,
    pub advanced_open: bool,
}

impl Default for RecordingState {
    fn default() -> Self {
        Self {
            save_folder: "~/Videos".into(),
            remux_only: true,
            discover_cast: true,
            cast_quality_idx: 0,
            play_locally: true,
            include_audio: true,
            include_video: true,
            include_subtitles: true,
            preset_idx: 0,
            tuning_idx: 0,
            advanced_open: false,
        }
    }
}

pub fn render_recording_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut RecordingState) -> bool {
    const PRES: &[DropdownItem<'static>] = &[DropdownItem::text("Medium"), DropdownItem::text("Fast"), DropdownItem::text("Slow")];
    const TUN: &[DropdownItem<'static>] = &[DropdownItem::text("None"), DropdownItem::text("Film"), DropdownItem::text("Animation")];

    section_header(ui, tk, "Recording");
    setting_row_spec(ui, tk, 36.0, "Save recordings to", Some("Output folder for recorded streams and clips."), |ui| {
        small_action_button(ui, "Browse", tk.bg_a4, tk.fg_a2, tk.bg_a2);
        text_input(ui, tk, 210.0, 36.0, &mut st.save_folder, "~/Videos", true);
    });
    setting_row_spec(ui, tk, 32.0, "Record without re-encoding when possible", None, |ui| {
        toggle(ui, tk, &mut st.remux_only);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Stream encoding");
    setting_row_spec(ui, tk, 32.0, "Play locally while streaming", None, |ui| {
        toggle(ui, tk, &mut st.play_locally);
    });
    setting_row_spec(ui, tk, 32.0, "Include audio", None, |ui| {
        toggle(ui, tk, &mut st.include_audio);
    });
    setting_row_spec(ui, tk, 32.0, "Include video", None, |ui| {
        toggle(ui, tk, &mut st.include_video);
    });
    // Preserves literal lowercase "include subtitles" from settings-recording.txt
    setting_row_spec(ui, tk, 36.0, "Encoding preset", Some("Speed vs compression tradeoff for outbound streaming."), |ui| {
        compact_dropdown(ui, tk, Id::unique("rc_pre"), 310.0, PRES, &mut st.preset_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Tuning", Some("Encoder tuning profile optimized for content type."), |ui| {
        compact_dropdown(ui, tk, Id::unique("rc_tun"), 310.0, TUN, &mut st.tuning_idx);
    });

    ui.add_space(20.0);
    false
}

// ---------- Extensions (`settings-extensions.txt`) ----------
#[derive(Debug, Clone)]
pub struct ExtensionsState {
    pub search: String,
    pub load_on_startup: bool,
    pub advanced_open: bool,
}

impl Default for ExtensionsState {
    fn default() -> Self {
        Self {
            search: String::new(),
            load_on_startup: true,
            advanced_open: false,
        }
    }
}

pub fn render_extensions_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut ExtensionsState) -> bool {
    section_header(ui, tk, "Add-ons");
    text_input(ui, tk, ui.available_width(), 36.0, &mut st.search, "Search", true);
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(10.0, 0.0);
        small_action_button_w(ui, 185.0, "Find more extensions", tk.bg_a4, tk.fg_a2, tk.bg_a2);
        small_action_button(ui, "Add", tk.bg_a4, tk.fg_a2, tk.bg_a2);
        small_action_button(ui, "Remove", tk.bg_a4, tk.fg_a2, tk.bg_a2);
    });
    ui.add_space(20.0);
    setting_row_spec(ui, tk, 32.0, "Load add-ons on startup", None, |ui| {
        toggle(ui, tk, &mut st.load_on_startup);
    });
    ui.add_space(20.0);
    false
}

pub(crate) fn startup(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut PlaybackState) {
    const CONT: &[DropdownItem<'static>] = &[DropdownItem::text("Always"), DropdownItem::text("Ask"), DropdownItem::text("Never")];
    setting_row_spec(ui, tk, 36.0, "Continue where you left off", Some("Resume playback from the last saved timestamp."), |ui| {
        compact_dropdown(ui, tk, Id::unique("pb_cont"), 310.0, CONT, &mut st.continue_idx);
    });
    setting_row_spec(ui, tk, 47.0, "Default playback speed", None, |ui| {
        slider_with_ticks_and_labels(ui, tk, Id::unique("pb_spd"), 310.0, &mut st.default_speed, 0.25..=2.0, 7, &["0.25", "0.5", "0.75", "1", "1.25", "1.5", "1.75", "2"]);
    });
    setting_row_spec(ui, tk, 32.0, "Pause when another app uses audio", Some("Automatically pause when system audio focus shifts."), |ui| {
        toggle(ui, tk, &mut st.pause_other_audio).clicked();
    });

}

pub(crate) fn tracks(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut PlaybackState) {
    const LANG: &[DropdownItem<'static>] = &[DropdownItem::text("English"), DropdownItem::text("System language")];
    const QUAL: &[DropdownItem<'static>] = &[DropdownItem::text("Best available"), DropdownItem::text("1080p"), DropdownItem::text("720p")];
    setting_row_spec(ui, tk, 36.0, "Preferred video quality", Some("Target resolution when multiple video streams exist."), |ui| {
        compact_dropdown(ui, tk, Id::unique("pb_qual"), 310.0, QUAL, &mut st.video_quality_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Preferred menu language", Some("Default language for disc and stream menus."), |ui| {
        compact_dropdown(ui, tk, Id::unique("pb_mlang"), 310.0, LANG, &mut st.menu_lang_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Default audio track", Some("Preferred audio track index (-1 for default)."), |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.default_audio_track, "1", true);
    });
    setting_row_spec(ui, tk, 36.0, "Default subtitle track", Some("Preferred subtitle track index (-1 to disable)."), |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.default_sub_track, "1", true);
    });

}

pub(crate) fn order(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut PlaybackState) {
    setting_row_spec(ui, tk, 32.0, "Shuffle", Some("Randomize playlist playback order."), |ui| {
        toggle(ui, tk, &mut st.shuffle).clicked();
    });
    setting_row_spec(ui, tk, 32.0, "Stop after each item", Some("Stop playback when the current item finishes."), |ui| {
        toggle(ui, tk, &mut st.stop_after_each).clicked();
    });

}

pub(crate) fn video_output(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut VideoState) {
    setting_row_spec(ui, tk, 32.0, "Enable video", Some("Toggle video output decoding and rendering."), |ui| {
        toggle(ui, tk, &mut st.enable_video).clicked();
    });
    setting_row_spec(ui, tk, 32.0, "Start videos in fullscreen", Some("Open video files directly in fullscreen mode."), |ui| {
        toggle(ui, tk, &mut st.start_fullscreen).clicked();
    });
    setting_row_spec(ui, tk, 32.0, "Stop the screensaver during playback", Some("Prevent display sleep while video is playing."), |ui| {
        toggle(ui, tk, &mut st.stop_screensaver).clicked();
    });
    setting_row_spec(ui, tk, 32.0, "Play video as desktop wallpaper", Some("Render video output behind desktop icons when supported."), |ui| {
        toggle(ui, tk, &mut st.desktop_wallpaper).clicked();
    });

}

pub(crate) fn audio_output(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut AudioState) {
    const SPK: &[DropdownItem<'static>] = &[DropdownItem::text("Automatic"), DropdownItem::text("Stereo"), DropdownItem::text("5.1"), DropdownItem::text("7.1")];
    setting_row_spec(ui, tk, 32.0, "Enable audio", Some("Enable or mute all audio output."), |ui| {
        toggle(ui, tk, &mut st.enable_audio).clicked();
    });
    setting_row_spec(ui, tk, 36.0, "Speaker setup", Some("Target speaker channel layout."), |ui| {
        compact_dropdown(ui, tk, Id::unique("au_spk"), 310.0, SPK, &mut st.speaker_setup_idx);
    });

}

pub(crate) fn volume(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut AudioState) {
    setting_row_spec(ui, tk, 47.0, "Maximum volume", None, |ui| {
        slider_with_ticks_and_labels(ui, tk, Id::unique("au_maxv"), 310.0, &mut st.max_volume, 100.0..=300.0, 8, &["100%", "200%", "300%"]);
    });
    setting_row_spec(ui, tk, 78.0, "Startup volume", Some("Remember previous volume or reset to a fixed level."), |ui| {
        values_stacked(ui, tk, Id::unique("au_stvol"), 310.0, "Remember last volume", "Always starts at:", &mut st.startup_volume, &mut st.startup_use_fixed);
    });
    setting_row_spec(ui, tk, 36.0, "Volume step", Some("Increment size for keyboard volume adjustments."), |ui| {
        text_input(ui, tk, 310.0, 36.0, &mut st.volume_step, "1", true);
    });

}

pub(crate) fn encoding(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut SubtitlesState) {
    const ENC: &[DropdownItem<'static>] = &[DropdownItem::text("Automatic"), DropdownItem::text("UTF-8")];
    setting_row_spec(ui, tk, 36.0, "Text encoding", Some("Character encoding fallback for text subtitles."), |ui| {
        compact_dropdown(ui, tk, Id::unique("sb_enc"), 310.0, ENC, &mut st.encoding_idx);
    });

}

pub(crate) fn casting(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut RecordingState) {
    const AUTO: &[DropdownItem<'static>] = &[DropdownItem::text("Automatic"), DropdownItem::text("High"), DropdownItem::text("Medium")];
    setting_row_spec(ui, tk, 32.0, "Discover cast devices", None, |ui| {
        toggle(ui, tk, &mut st.discover_cast);
    });
    setting_row_spec(ui, tk, 36.0, "Cast quality", Some("Transcoding quality when casting to remote displays."), |ui| {
        compact_dropdown(ui, tk, Id::unique("rc_cq"), 310.0, AUTO, &mut st.cast_quality_idx);
    });

}

pub(crate) fn window(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut InterfaceState) {
    const SCREEN: &[DropdownItem<'static>] = &[DropdownItem::text("Current screen"), DropdownItem::text("Primary screen")];
    const RESIZE: &[DropdownItem<'static>] = &[DropdownItem::text("Never"), DropdownItem::text("Always")];
    setting_row_spec(ui, tk, 32.0, "Play video inside main window", Some("Embed video playback within the main application window."), |ui| {
        toggle(ui, tk, &mut st.play_inside_main).clicked();
    });
    setting_row_spec(ui, tk, 36.0, "Resize window to fit video", Some("Automatically adjust window dimensions to match video resolution."), |ui| {
        compact_dropdown(ui, tk, Id::unique("if_resize"), 310.0, RESIZE, &mut st.resize_to_fit_idx);
    });
    setting_row_spec(ui, tk, 32.0, "Remember window size and position", None, |ui| {
        toggle(ui, tk, &mut st.remember_window_geo).clicked();
    });
    setting_row_spec(ui, tk, 32.0, "Show window decorations", Some("Display native window title bar and borders."), |ui| {
        toggle(ui, tk, &mut st.show_decorations).clicked();
    });
    setting_row_spec(ui, tk, 36.0, "Open fullscreen on", Some("Select which display is used for fullscreen playback."), |ui| {
        compact_dropdown(ui, tk, Id::unique("if_screen"), 310.0, SCREEN, &mut st.fullscreen_screen_idx);
    });

}
