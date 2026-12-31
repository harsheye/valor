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

use valor_core::settings::{AudioEffectsSettings, PictureSettings};

impl AllSettingsLocalState {
    pub(crate) fn seed_capture(&mut self, capture: &valor_core::settings::CaptureSettings) {
        self.video.snap_folder.clone_from(&capture.folder);
        self.video.snap_prefix.clone_from(&capture.prefix);
        self.video.snap_format_idx = capture.format.min(2).into();
        self.video.snap_size_idx = usize::from(capture.original);
        self.video.snap_sequential = capture.sequential;
        self.video.snap_preview = capture.preview;
        self.recording.save_folder.clone_from(&capture.recording_folder);
        self.recording.remux_only = capture.remux_only;
    }

    pub(crate) fn save_capture(&self, capture: &mut valor_core::settings::CaptureSettings) {
        capture.folder.clone_from(&self.video.snap_folder);
        capture.recording_folder.clone_from(&self.recording.save_folder);
        capture.remux_only = self.recording.remux_only;
        capture.prefix.clone_from(&self.video.snap_prefix);
        capture.format = self.video.snap_format_idx.min(2) as u8;
        capture.original = self.video.snap_size_idx == 1;
        capture.sequential = self.video.snap_sequential;
        capture.preview = self.video.snap_preview;
    }

    pub(crate) fn seed_source(&mut self, source: valor_core::settings::PlaybackSource) {
        let source = source.validated();
        let perf = &mut self.performance;
        if perf.thread_source != Some(source.threads) {
            perf.threads = source.threads.to_string();
            perf.thread_source = Some(source.threads);
        }
        perf.h264_loop_idx = source.skip_loop.into();
        self.playback.load_matching_mkv = source.linked_mkv;
        self.playback.repair_avi_idx = source.avi_repair.into();
        self.playback.timeshift_size_idx = source.timeshift_size.into();
        perf.postproc_idx = usize::from(source.postprocess);
        perf.clock_sync_idx = source.clock_sync.into();
        if perf.jitter_source != Some(source.jitter_ms) {
            perf.clock_jitter = source.jitter_ms.map(|ms| ms.to_string()).unwrap_or_default();
            perf.jitter_source = Some(source.jitter_ms);
        }
        if perf.average_source != Some(source.clock_average) {
            perf.clock_ref_avg = source.clock_average.to_string();
            perf.average_source = Some(source.clock_average);
        }
        perf.drop_frames = source.drop_frames;
        self.subtitles.auto_load = source.load_subtitles;
        self.subtitles.matching_idx = source.subtitle_match.into();
        let net = &mut self.network;
        net.buffering_idx = source.buffering.into();
        [net.local_files, net.discs, net.streams, net.live_capture] =
            source.read_ahead.map(|v| f64::from(v) / 100.);
    }

    pub(crate) fn save_source(&mut self, source: &mut valor_core::settings::PlaybackSource) {
        let perf = &mut self.performance;
        if let Ok(n @ 0..=64) = perf.threads.trim().parse::<u8>() {
            source.threads = n;
            perf.thread_source = Some(n);
        }
        source.skip_loop = perf.h264_loop_idx.min(2) as u8;
        source.linked_mkv = self.playback.load_matching_mkv;
        source.avi_repair = self.playback.repair_avi_idx.min(2) as u8;
        source.timeshift_size = self.playback.timeshift_size_idx.min(2) as u8;
        source.postprocess = perf.postproc_idx == 1;
        source.clock_sync = perf.clock_sync_idx.min(2) as u8;
        if let Some(value) = jitter_value(&perf.clock_jitter) {
            source.jitter_ms = value;
            perf.jitter_source = Some(value);
        }
        if let Ok(n @ 0..=1000) = perf.clock_ref_avg.trim().parse::<u16>() {
            source.clock_average = n;
            perf.average_source = Some(n);
        }
        source.drop_frames = perf.drop_frames;
        source.load_subtitles = self.subtitles.auto_load;
        source.subtitle_match = self.subtitles.matching_idx.min(4) as u8;
        let net = &self.network;
        source.buffering = net.buffering_idx.min(2) as u8;
        source.read_ahead = [net.local_files, net.discs, net.streams, net.live_capture]
            .map(|v| (v.clamp(0., 1.) * 100.).round() as u8);
    }

    pub(crate) fn seed_input(&mut self, input: valor_core::settings::VlcInput) {
        let input = input.validated();
        self.interface.auto_hide_controls_idx = input.hide_mode.into();
        self.interface.hide_after_secs = f64::from(input.hide_ms) / 1000.;
        let c = &mut self.controls;
        c.single_click_idx = input.ignore_click as usize;
        c.double_click_idx = input.double_pause as usize;
        c.scroll_wheel_idx = input.wheel_seek as usize;
        c.horiz_scroll_idx = input.horizontal_volume as usize;
        c.reverse_scroll = input.reverse;
        c.reset_shortcuts = false;
        for (field, secs) in [&mut c.skip_very_short, &mut c.skip_medium, &mut c.skip_long]
            .into_iter().zip(input.jumps)
        {
            if Self::seconds(field) != Some(secs) && !field.is_empty() {
                *field = secs.to_string();
            }
        }
    }

    fn seconds(text: &str) -> Option<u32> {
        text.trim().trim_end_matches('s').trim().parse().ok().filter(|n| (1..=3600).contains(n))
    }

    pub(crate) fn save_input(&self, input: &mut valor_core::settings::VlcInput) {
        input.hide_mode = self.interface.auto_hide_controls_idx.min(2) as u8;
        input.hide_ms = (self.interface.hide_after_secs * 1000.).round().clamp(0., 10000.) as u16;
        let c = &self.controls;
        input.ignore_click = c.single_click_idx == 1;
        input.double_pause = c.double_click_idx == 1;
        input.wheel_seek = c.scroll_wheel_idx == 1;
        input.horizontal_volume = c.horiz_scroll_idx == 1;
        input.reverse = c.reverse_scroll;
        for (field, secs) in [&c.skip_very_short, &c.skip_medium, &c.skip_long]
            .into_iter().zip(&mut input.jumps)
        {
            if let Some(value) = Self::seconds(field) { *secs = value; }
        }
    }

    pub(crate) fn seed_visualizer(&mut self, w: valor_core::settings::VlcWindow) {
        self.audio.media_role_idx = w.media_role.min(2).into();
        self.audio.visualizer_idx = w.visualizer.min(4).into();
        self.audio.vis_size_idx = w.visualization_size.min(2).into();
    }

    pub(crate) fn save_visualizer(&self, w: &mut valor_core::settings::VlcWindow) {
        w.media_role = self.audio.media_role_idx.min(2) as u8;
        w.visualizer = self.audio.visualizer_idx.min(4) as u8;
        w.visualization_size = self.audio.vis_size_idx.min(2) as u8;
    }

    pub(crate) fn seed_effects(&mut self, a: &AudioEffectsSettings, p: &PictureSettings) {
        let fx = a.playback.validated();
        let audio = &mut self.audio;
        audio.normalize_loudness = fx.normalize;
        audio.night_mode = fx.night;
        audio.replay_gain_idx = fx.replay_gain.into();
        audio.eq_enabled = fx.equalizer;
        audio.two_pass = fx.two_pass;
        audio.spatial_mode_idx = usize::from(fx.surround);
        audio.chorus_flanger = fx.chorus;
        audio.karaoke = fx.karaoke;
        audio.resampling_idx = fx.resampling.into();
        audio.passthrough = fx.passthrough;
        audio.dolby_idx = fx.dolby_mode.into();
        let values = [fx.target_db, fx.replay_preamp, fx.pitch];
        for (idx, field) in [&mut audio.target_level, &mut audio.replay_gain_preamp, &mut audio.pitch_shift].into_iter().enumerate() {
            if audio.numeric_source.is_none() || (audio.numeric_source.map(|v| v[idx]) != Some(values[idx])
                && field.trim().parse::<f32>().ok() != Some(values[idx])) {
                *field = values[idx].to_string();
            }
        }
        audio.numeric_source = Some(values);
        self.audio.compressor = a.compressor_enabled;
        self.audio.stereo_widening = a.widener_enabled;
        self.audio.spatial_audio = a.spatializer_enabled;
        self.video.brightness = p.lighting as f64;
        self.video.gamma = p.shadows as f64;
        self.video.contrast = p.contrast as f64;
        self.video.saturation = p.vibrance as f64;
        self.video.hue = p.hue as f64 * 1.8;
    }

    pub(crate) fn save_effects(&mut self, a: &mut AudioEffectsSettings, p: &mut PictureSettings) {
        let audio = &self.audio;
        let fx = &mut a.playback;
        fx.normalize = audio.normalize_loudness;
        fx.night = audio.night_mode;
        fx.replay_gain = audio.replay_gain_idx.min(2) as u8;
        fx.equalizer = audio.eq_enabled;
        fx.two_pass = audio.two_pass;
        fx.surround = audio.spatial_mode_idx == 1;
        fx.chorus = audio.chorus_flanger;
        fx.karaoke = audio.karaoke;
        fx.resampling = audio.resampling_idx.min(2) as u8;
        fx.passthrough = audio.passthrough;
        fx.dolby_mode = audio.dolby_idx.min(2) as u8;
        for (field, value, range) in [
            (&audio.target_level, &mut fx.target_db, -40. ..=-6.),
            (&audio.replay_gain_preamp, &mut fx.replay_preamp, -15. ..=15.),
            (&audio.pitch_shift, &mut fx.pitch, -12. ..=12.),
        ] {
            if let Some(number) = field.trim().parse::<f32>().ok().filter(|v| range.contains(v)) {
                *value = number;
            }
        }
        // The next frame can already belong to another file. Compare its
        // values with the accepted edit, even if no intervening frame ran.
        self.audio.numeric_source = Some([fx.target_db, fx.replay_preamp, fx.pitch]);
        a.compressor_enabled = self.audio.compressor;
        a.widener_enabled = self.audio.stereo_widening;
        a.spatializer_enabled = self.audio.spatial_audio;
        let level = |n: f64| n.round().clamp(-100., 100.) as i32;
        if p.shadows != level(self.video.gamma) {
            p.shadows = level(self.video.gamma);
            p.enabled = true;
        }
        let next = (level(self.video.brightness), level(self.video.contrast),
            level(self.video.saturation), level(self.video.hue / 1.8));
        if next != (p.lighting, p.contrast, p.vibrance, p.hue) {
            (p.lighting, p.contrast, p.vibrance, p.hue) = next;
            p.enabled = true;
        }
    }
}

#[test]
fn framing_defaults_custom_ratios() {
    use valor_core::settings::FramingDefaults;
    let mut defaults = FramingDefaults::default();
    let mut editor = VideoState::default();
    editor.custom_aspect = "3:2, 1.85:1, 3:2".into();
    editor.custom_crop = "5:4".into();
    editor.save_ratios(&mut defaults, false);
    assert_eq!(defaults.list(false).len(), FramingDefaults::STANDARD.len() + 2);
    editor.seed_ratios(&defaults, "1.85:1", "5:4");
    editor.save_ratios(&mut defaults, true);
    assert_eq!(defaults.aspect, "1.85:1");
    assert_eq!(defaults.crop, "5:4");
    editor.custom_crop = "1:0".into();
    editor.save_ratios(&mut defaults, false);
    assert_eq!(defaults.custom_crop, "5:4");
    for invalid in ["0:0", "1000:1", "2:3:4", "2:NaN", "-2:1", "1:2;3:4"] {
        assert!(FramingDefaults::ratio(invalid).is_none());
    }
}

#[test]
fn capture_layout_rejects_invalid_ratios() {
    let mut editor = VideoState::default();
    let mut layout = valor_core::settings::VideoLayout::default();
    editor.seed_layout(layout);
    editor.monitor_par = "5:4".into();
    editor.deinterlace_method_idx = 2;
    editor.zoom_idx = 2;
    editor.save_layout(&mut layout);
    for invalid in ["0:0", "4:0", "0:4", "333:1", "1:2:3", "NaN:1"] {
        editor.monitor_par = invalid.into();
        editor.save_layout(&mut layout);
        assert_eq!(layout.pixel_ratio, [5, 4]);
    }
    let mut restored = VideoState::default();
    restored.seed_layout(layout);
    assert_eq!(restored.monitor_par, "5:4");
    assert_eq!(restored.deinterlace_method_idx, 2);
    assert!(!restored.scale_to_window);
}

#[test]
fn capture_preferences_roundtrip() {
    let mut editor = AllSettingsLocalState::default();
    let mut settings = valor_core::settings::CaptureSettings::default();
    editor.seed_capture(&settings);
    editor.video.snap_format_idx = 2;
    editor.video.snap_sequential = false;
    editor.video.snap_prefix = "Frame".into();
    editor.recording.save_folder = "/tmp/clips".into();
    assert!(editor.recording.remux_only);
    editor.recording.remux_only = false;
    editor.save_capture(&mut settings);
    let mut next = AllSettingsLocalState::default();
    next.seed_capture(&settings);
    assert_eq!(next.video.snap_format_idx, 2);
    assert!(!next.video.snap_sequential);
    assert_eq!(next.video.snap_prefix, "Frame");
    assert_eq!(next.recording.save_folder, "/tmp/clips");
    assert!(!next.recording.remux_only);
}

#[test]
fn rust_source_editor_roundtrip() {
    use valor_core::settings::PlaybackSource;
    let mut editor = AllSettingsLocalState::default();
    let mut source = PlaybackSource::default();
    editor.seed_source(source);
    editor.network.local_files = 0.8;
    editor.playback.load_matching_mkv = false;
    editor.playback.repair_avi_idx = 1;
    editor.playback.timeshift_size_idx = 2;
    editor.performance.postproc_idx = 1;
    editor.performance.clock_sync_idx = 1;
    editor.performance.clock_ref_avg = "65".into();
    editor.performance.clock_jitter = "250 ms".into();
    editor.performance.threads = "8".into();
    editor.performance.drop_frames = false;
    editor.subtitles.matching_idx = 4;
    editor.save_source(&mut source);
    assert_eq!(source.threads, 8);
    assert_eq!(source.read_ahead, [80, 30, 50, 30]);
    editor.performance.threads = "256".into();
    editor.performance.clock_ref_avg = "1001".into();
    editor.performance.clock_jitter = "30001".into();
    editor.save_source(&mut source);
    assert_eq!(source.threads, 8);
    let mut restored = AllSettingsLocalState::default();
    restored.seed_source(source);
    assert_eq!(restored.performance.threads, "8");
    assert!(!restored.playback.load_matching_mkv);
    assert_eq!(restored.playback.repair_avi_idx, 1);
    assert_eq!(restored.playback.timeshift_size_idx, 2);
    assert_eq!(restored.performance.postproc_idx, 1);
    assert_eq!(restored.performance.clock_sync_idx, 1);
    assert_eq!(restored.performance.clock_ref_avg, "65");
    assert_eq!(restored.performance.clock_jitter, "250");
    restored.performance.clock_jitter.clear();
    restored.save_source(&mut source);
    assert_eq!(source.jitter_ms, None);
    assert!(!restored.performance.drop_frames);
    assert_eq!(restored.subtitles.matching_idx, 4);
    let mut folders = "Subs; French".to_string();
    restored.subtitles.seed_folders(&folders);
    for invalid in ["../private", "Subs; /tmp", "https://example.invalid", "Subs:..", "A;B;C;D;E;F;G;H;I"] {
        restored.subtitles.extra_folders = invalid.into();
        restored.subtitles.save_folders(&mut folders);
        assert_eq!(folders, "Subs; French");
    }
}

#[test]
fn vlc_visualizer_settings_restore() {
    let mut editor = AllSettingsLocalState::default();
    let mut w = valor_core::settings::VlcWindow::default();
    editor.audio.visualizer_idx = 4;
    editor.audio.media_role_idx = 2;
    editor.audio.vis_size_idx = 2;
    editor.save_visualizer(&mut w);
    let mut restored = AllSettingsLocalState::default();
    restored.seed_visualizer(w);
    assert_eq!(restored.audio.media_role_idx, 2);
    assert_eq!((restored.audio.visualizer_idx, restored.audio.vis_size_idx), (4, 2));
}

#[test]
fn rust_audio_editor_rejects_invalid_input() {
    let mut local = AllSettingsLocalState::default();
    let mut settings = AudioEffectsSettings::default();
    let mut picture = PictureSettings::default();
    local.seed_effects(&settings, &picture);
    local.audio.target_level = "NaN".into();
    local.audio.replay_gain_preamp = "16".into();
    local.audio.pitch_shift = "-4.5".into();
    local.audio.night_mode = true;
    local.audio.dolby_idx = 1;
    local.save_effects(&mut settings, &mut picture);
    assert_eq!(settings.playback.target_db, -18.);
    assert_eq!(settings.playback.replay_preamp, 0.);
    assert_eq!(settings.playback.pitch, -4.5);
    assert!(settings.playback.night);
    assert_eq!(settings.playback.dolby_mode, 1);
    local.seed_effects(&AudioEffectsSettings::default(), &picture);
    assert_eq!(local.audio.pitch_shift, "0");
    assert!(!local.audio.night_mode);
    assert_eq!(local.audio.dolby_idx, 0);
    let mut next = AudioEffectsSettings::default();
    local.save_effects(&mut next, &mut picture);
    assert_eq!(next.playback.pitch, 0.);
    local.seed_effects(&settings, &picture);
    assert_eq!(local.audio.pitch_shift, "-4.5");
}

#[test]
fn vlc_input_roundtrip() {
    let mut local = AllSettingsLocalState::default();
    let mut input = valor_core::settings::VlcInput::default();
    local.seed_input(input);
    local.controls.skip_medium = "77 s".into();
    local.controls.skip_long = "999999".into();
    local.controls.reverse_scroll = true;
    local.controls.double_click_idx = 1;
    local.interface.hide_after_secs = 2.5;
    local.save_input(&mut input);
    assert_eq!(input.jumps, [3, 77, 300]);
    assert_eq!(input.hide_ms, 2500);
    let mut restored = AllSettingsLocalState::default();
    restored.seed_input(input);
    assert!(restored.controls.reverse_scroll);
    assert_eq!(restored.controls.double_click_idx, 1);
    assert_eq!(restored.controls.skip_medium, "77");
}

#[test]
fn vlc_catalog_effects() {
    let mut local = AllSettingsLocalState::default();
    let mut audio = AudioEffectsSettings::default();
    let mut picture = PictureSettings { hue: -25, sharpness: 17, ..Default::default() };
    local.seed_effects(&audio, &picture);
    assert_eq!(local.video.hue, -45.);
    local.save_effects(&mut audio, &mut picture);
    assert!(!picture.enabled);
    local.video.hue = 180.;
    local.audio.compressor = true;
    local.save_effects(&mut audio, &mut picture);
    assert!(picture.enabled && audio.compressor_enabled);
    assert_eq!((picture.hue, picture.sharpness), (100, 17));
}

#[derive(Debug, Clone)]
pub struct InterfaceState {
    pub skin: valor_core::settings::VlcSkin,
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
            skin: Default::default(),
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
            allow_app_icon_change: false,
            fs_controls_opacity: 100.0, // matches settings-interface-2.txt fill 315/316
            fs_controls_sensitivity: 1.0, // matches settings-interface-2.txt fill 158/316 (Medium)
        }
    }
}

impl InterfaceState {
    pub(crate) fn seed_window(&mut self, w: valor_core::settings::VlcWindow) {
        self.show_tray_icon = w.tray;
        self.allow_app_icon_change = w.allow_app_icon_change;
        self.file_browser_in_open = w.file_browser_in_open;
        self.track_popup_idx = w.track_popup.min(2).into();
        self.popup_duration_secs = f64::from(w.popup_half_seconds.min(20)) / 2.;
        self.window_opacity = w.opacity.clamp(10, 100).into();
        self.playlist_tree = w.playlist_tree;
        self.show_cover_art = w.show_cover;
        self.start_minimized_tray = w.start_in_tray && w.tray;
        self.pause_when_minimized = w.pause_minimized;
        self.bring_to_front_idx = w.focus_mode.min(2).into();
        self.fs_controls_opacity = w.controls_opacity.clamp(10, 100).into();
        self.fs_controls_sensitivity = w.sensitivity.min(2).into();
    }

    pub(crate) fn save_window(&self, w: &mut valor_core::settings::VlcWindow) {
        let enable_start = self.start_minimized_tray && !w.start_in_tray;
        w.tray = self.show_tray_icon || enable_start;
        w.allow_app_icon_change = self.allow_app_icon_change;
        w.file_browser_in_open = self.file_browser_in_open;
        w.track_popup = self.track_popup_idx.min(2) as u8;
        w.popup_half_seconds = (self.popup_duration_secs * 2.).round().clamp(0., 20.) as u8;
        w.start_in_tray = self.start_minimized_tray && w.tray;
        w.pause_minimized = self.pause_when_minimized;
        w.opacity = self.window_opacity.round().clamp(10., 100.) as u8;
        w.playlist_tree = self.playlist_tree;
        w.show_cover = self.show_cover_art;
        w.focus_mode = self.bring_to_front_idx.min(2) as u8;
        w.controls_opacity = self.fs_controls_opacity.round().clamp(10., 100.) as u8;
        w.sensitivity = self.fs_controls_sensitivity.round().clamp(0., 2.) as u8;
    }
}

#[test]
fn vlc_detached_window_roundtrip() {
    let mut prefs: valor_core::settings::VlcWindow = serde_json::from_str("{}").unwrap();
    assert!(!prefs.detached_video);
    for expected in [true, false] {
        let ctx = egui::Context::default();
        let mut editor = InterfaceState::default();
        let pos = egui::pos2(926., 22.);
        for pressed in [None, Some(true), Some(false)] {
            let mut input = egui::RawInput::default();
            input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960., 600.)));
            input.events.push(egui::Event::PointerMoved(pos));
            if let Some(pressed) = pressed {
                input.events.push(egui::Event::PointerButton {
                    pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
                });
            }
            let mut output = ctx.run_ui(input, |ui| {
                window(ui, &crate::skins::vlc::palette(ui).tokens, &mut editor, &mut prefs);
            });
            output.textures_delta.clear();
        }
        prefs = serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(prefs.detached_video, expected);
    }
}

#[test]
fn vlc_window_controls_restore_and_keep_tray_reachable() {
    let mut w = valor_core::settings::VlcWindow::default();
    let mut editor = InterfaceState::default();
    editor.seed_window(w);
    editor.start_minimized_tray = true;
    editor.allow_app_icon_change = true;
    editor.track_popup_idx = 1;
    editor.popup_duration_secs = 3.5;
    editor.fs_controls_opacity = 55.;
    editor.window_opacity = 67.;
    editor.playlist_tree = true;
    editor.show_cover_art = false;
    editor.pause_when_minimized = true;
    editor.save_window(&mut w);
    assert!(w.start_in_tray && w.tray);
    assert_eq!((w.track_popup, w.popup_half_seconds), (1, 7));
    editor = InterfaceState::default();
    editor.seed_window(w);
    assert_eq!((editor.track_popup_idx, editor.popup_duration_secs), (1, 3.5));
    assert!(editor.show_tray_icon && editor.pause_when_minimized);
    assert!(editor.allow_app_icon_change);
    assert_eq!(editor.window_opacity, 67.);
    assert!(w.playlist_tree && !w.show_cover);
    assert_eq!(editor.fs_controls_opacity, 55.);
    editor.show_tray_icon = false;
    editor.save_window(&mut w);
    assert!(!w.start_in_tray && !w.tray);
}

pub fn render_interface_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut InterfaceState) -> bool {
    let mut changed = false;
    const AUTOHIDE: &[DropdownItem<'static>] = &[DropdownItem::text("In fullscreen only"), DropdownItem::text("Always"), DropdownItem::text("Never")];
    const POPUP: &[DropdownItem<'static>] = &[DropdownItem::text("When minimized"), DropdownItem::text("Always"), DropdownItem::text("Never")];
    const FRONT: &[DropdownItem<'static>] = &[DropdownItem::text("Video"), DropdownItem::text("Always"), DropdownItem::text("Never")];

    section_header(ui, tk, "Skin");
    setting_row_spec(ui, tk, 32.0, "Use a custom skin", Some("Apply a custom skin file to the player interface."), |ui| {
        if toggle(ui, tk, &mut st.skin.enabled).clicked() {
            if st.skin.enabled && st.skin.file.is_empty() {
                st.skin.enabled = false;
                ui.data_mut(|d| d.insert_temp(Id::unique("vlc_pick_skin"), true));
                ui.ctx().request_repaint();
            }
            changed = true;
        }
    });
    setting_row_spec(ui, tk, 36.0, "Skin file", Some("Import colors from a Valor JSON skin. VLC controls and layout stay in place."), |ui| {
        if small_action_button(ui, "Browse", tk.bg_a4, tk.fg_a2, tk.bg_a2).clicked() {
            ui.data_mut(|d| d.insert_temp(Id::unique("vlc_pick_skin"), true));
            ui.ctx().request_repaint();
        }
        let error = ui.data(|d| d.get_temp::<String>(Id::unique("vlc_skin_error")));
        let label = error.as_deref().unwrap_or_else(|| if st.skin.file.is_empty() { "Choose JSON" } else { &st.skin.file });
        ui.add(egui::Label::new(egui::RichText::new(label).color(if error.is_some() { tk.accent_main } else { tk.fg_a2 })).truncate()).on_hover_text(label);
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
        setting_row_spec(ui, tk, 32.0, "Allow the app icon to change", Some("Show play and pause badges on the macOS Dock icon."), |ui| {
            ui.add_enabled_ui(cfg!(target_os = "macos"), |ui| {
                changed |= toggle(ui, tk, &mut st.allow_app_icon_change).clicked();
            });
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
    pub clear_requested: bool,
}

impl Default for PrivacyState {
    fn default() -> Self {
        Self {
            save_recent: true,
            remember_pos: true,
            exclude_pattern: String::new(),
            fetch_metadata: false,
            clear_requested: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LastFmAction { Connect, Disconnect, Cancel, Enable(bool) }

#[derive(Clone, Default)]
pub struct LastFmStatus {
    pub name: Option<String>,
    pub enabled: bool,
    pub busy: bool,
    pub connecting: bool,
    pub message: &'static str,
}

impl LastFmAction {
    pub(crate) fn request(self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(Id::unique("valor_lastfm_action"), self));
        ctx.request_repaint();
    }

    pub fn take(ctx: &egui::Context) -> Option<Self> {
        ctx.data_mut(|data| {
            let id = Id::unique("valor_lastfm_action");
            let action = data.get_temp::<Self>(id)?;
            data.remove::<Self>(id);
            Some(action)
        })
    }
}

impl LastFmStatus {
    pub fn publish(&self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(Id::unique("valor_lastfm_status"), self.clone()));
    }
}

#[test]
fn lastfm_controls_share_account_state_without_saving_credentials() {
    let ctx = egui::Context::default();
    LastFmStatus { name: Some("fixture_user".into()), ..Default::default() }.publish(&ctx);
    let current = ctx.data(|d| d.get_temp::<LastFmStatus>(Id::unique("valor_lastfm_status"))).unwrap();
    assert_eq!(current.name.as_deref(), Some("fixture_user"));
    assert!(!current.enabled);
    LastFmAction::Disconnect.request(&ctx);
    assert!(matches!(LastFmAction::take(&ctx), Some(LastFmAction::Disconnect)));
    assert!(LastFmAction::take(&ctx).is_none());
    let mut settings: valor_core::settings::Settings = serde_json::from_str("{}").unwrap();
    assert!(!settings.lastfm_linked && !settings.lastfm_scrobble);
    settings.lastfm_linked = true;
    settings.lastfm_scrobble = true;
    let saved = serde_json::to_value(&settings).unwrap();
    let fields: Vec<_> = saved.as_object().unwrap().iter().filter(|(k, _)| k.contains("lastfm")).collect();
    assert_eq!(fields.len(), 2);
    assert!(fields.iter().all(|(_, v)| v.as_bool() == Some(true)));
}

pub fn render_privacy_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut PrivacyState) -> bool {
    let mut changed = false;
    section_header(ui, tk, "History");
    setting_row_spec(ui, tk, 36.0, "Never remember items matching", Some("Exclude paths from local watch history and play counts. Separate fragments with ; and use * for wildcards. Resume and Trakt are separate."), |ui| {
        let response = text_input(ui, tk, 310.0, 36.0, &mut st.exclude_pattern, "Private; *.sample.mkv", true);
        changed |= response.changed();
        if st.exclude_pattern.len() > 2048 {
            ui.painter().rect_stroke(response.rect, 2., egui::Stroke::new(1., tk.accent_main), egui::StrokeKind::Inside);
            response.on_hover_text("History paused until exclusions fit within 2048 bytes.");
        }
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Last.fm");
    let status = ui.data(|d| d.get_temp::<LastFmStatus>(Id::unique("valor_lastfm_status"))).unwrap_or_default();
    let connected = status.name.is_some();
    setting_row_spec(ui, tk, 32.0, "Submit played tracks to Last.fm", Some("Share artist, title and start time for eligible music. History exclusions apply."), |ui| {
        ui.add_enabled_ui(connected, |ui| {
            let mut enabled = status.enabled;
            if toggle(ui, tk, &mut enabled).clicked() {
                LastFmAction::Enable(enabled).request(ui.ctx());
            }
        });
    });
    setting_row_spec(ui, tk, 36.0, "Last.fm username", None, |ui| {
        ui.label(status.name.as_deref().unwrap_or("Not connected"));
    });
    setting_row_spec(ui, tk, 36.0, "Last.fm browser authorization", Some("Sign in on Last.fm. Valor saves the session in macOS Keychain."), |ui| {
        use LastFmAction::*;
        let (label, action) = if status.connecting { ("Cancel", Cancel) }
            else if connected { ("Disconnect", Disconnect) } else { ("Connect", Connect) };
        ui.add_enabled_ui(cfg!(target_os = "macos") && (!status.busy || status.connecting || connected), |ui| {
            if small_action_button_w(ui, 116., label, tk.bg_a4, tk.fg_1, tk.bg_a2).clicked() {
                action.request(ui.ctx());
            }
        });
    });
    setting_row_spec(ui, tk, 36.0, "Last.fm submission URL", Some("Only the official HTTPS endpoint is allowed."), |ui| {
        ui.label("https://ws.audioscrobbler.com/2.0/");
    });
    if !cfg!(target_os = "macos") { ui.weak("Last.fm requires macOS Keychain."); }
    else if !status.message.is_empty() { ui.add(egui::Label::new(status.message).wrap()); }
    changed
}

// ---------- Controls (`settings-controls.txt`) ----------
#[derive(Debug, Clone)]
pub struct ControlsState {
    pub reset_shortcuts: bool,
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
    remote_source: Option<u16>,
    pub dup_scroll_wheel_idx: usize,
    pub dup_horiz_scroll_idx: usize,
    pub dup_reverse_scroll: bool,
    pub advanced_open: bool,
}

impl Default for ControlsState {
    fn default() -> Self {
        Self {
            skip_very_short: "3 s".into(),
            reset_shortcuts: false,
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
            remote_source: None,
            dup_scroll_wheel_idx: 0,
            dup_horiz_scroll_idx: 0,
            dup_reverse_scroll: false,
            advanced_open: false,
        }
    }
}

#[derive(Clone)]
pub enum RemoteStatus {
    Ready { host: String, token: String, fingerprint: String },
    Error(&'static str),
}

impl RemoteStatus {
    pub fn publish(self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(Id::unique("valor_remote_status"), self));
    }
    pub fn clear(ctx: &egui::Context) {
        ctx.data_mut(|d| d.remove::<Self>(Id::unique("valor_remote_status")));
    }
}

impl ControlsState {
    pub(crate) fn seed_remote(&mut self, saved: valor_core::settings::WebRemote) {
        self.web_remote = saved.enabled;
        if self.remote_source != Some(saved.port) || saved.enabled {
            self.remote_port = saved.port.to_string();
            self.remote_source = Some(saved.port);
        }
    }

    fn port(&self) -> Option<u16> {
        let value = self.remote_port.trim();
        if value.len() > 5 || !value.bytes().all(|c| c.is_ascii_digit()) { return None; }
        value.parse().ok().filter(|v| *v >= 1024)
    }

    pub(crate) fn save_remote(&mut self, saved: &mut valor_core::settings::WebRemote) {
        if let Some(port) = self.port() {
            saved.port = port;
            self.remote_source = Some(port);
        }
        saved.enabled = self.web_remote && self.port().is_some();
    }
}

#[test]
fn vlc_remote_settings_roundtrip() {
    use valor_core::settings::Settings;
    let mut saved: Settings = serde_json::from_str("{}").unwrap();
    let mut editor = ControlsState::default();
    editor.seed_remote(saved.vlc_remote);
    assert!(!editor.web_remote);
    for bad in ["", "80", "+8080", "65536", "abcd"] {
        editor.remote_port = bad.into();
        editor.web_remote = true;
        editor.save_remote(&mut saved.vlc_remote);
        assert!(!saved.vlc_remote.enabled);
        assert_eq!(saved.vlc_remote.port, 8080);
    }
    editor.remote_port = "8443".into();
    let mut prefs = super::data::Preferences::read(&saved);
    editor.save_remote(&mut prefs.remote);
    prefs.apply(&mut saved);
    let restored: Settings = serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
    assert!(restored.vlc_remote.enabled);
    assert_eq!(restored.vlc_remote.port, 8443);
}

pub fn render_controls_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut ControlsState) -> bool {
    const SINGLE: &[DropdownItem<'static>] = &[DropdownItem::text("Play / Pause"), DropdownItem::text("Nothing")];
    const DOUBLE: &[DropdownItem<'static>] = &[DropdownItem::text("Toggle fullscreen"), DropdownItem::text("Play / Pause")];
    const SCROLL: &[DropdownItem<'static>] = &[DropdownItem::text("Volume"), DropdownItem::text("Seek")];
    const HSCROLL: &[DropdownItem<'static>] = &[DropdownItem::text("Seek"), DropdownItem::text("Volume")];

    setting_row_spec(ui, tk, 32.0, "Reset all shortcuts", None, |ui| {
        st.reset_shortcuts = small_action_button_w(ui, 310.0, "Reset", tk.bg_a4, tk.fg_a2, tk.bg_a2).clicked();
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
    setting_row_spec(ui, tk, 32.0, "Web remote control", Some("Allow paired devices on this network. Turn off to revoke access."), |ui| {
        ui.add_enabled_ui(st.web_remote || st.port().is_some(), |ui| {
            toggle(ui, tk, &mut st.web_remote);
        });
    });
    let hint = if st.web_remote { "Turn off the remote to change ports." } else { "Enter a port from 1024 to 65535." };
    setting_row_spec(ui, tk, 36.0, "Port", Some(hint), |ui| {
        ui.add_enabled_ui(!st.web_remote, |ui| {
            let r = text_input(ui, tk, 310.0, 36.0, &mut st.remote_port, "8080", true);
            if st.port().is_none() {
                ui.painter().rect_stroke(r.rect, 2., egui::Stroke::new(1., tk.accent_main), egui::StrokeKind::Inside);
            }
        });
    });
    if st.web_remote {
        match ui.data(|d| d.get_temp::<RemoteStatus>(Id::unique("valor_remote_status"))) {
            None => { ui.label("Starting HTTPS remote…"); }
            Some(RemoteStatus::Error(message)) => { ui.colored_label(tk.accent_main, message); }
            Some(RemoteStatus::Ready { host, token, fingerprint }) => {
                ui.label(format!("Open https://{host} on your device."));
                ui.label("Verify the self-signed certificate’s SHA-256 fingerprint before pairing.");
                ui.add(egui::Label::new(egui::RichText::new(fingerprint).monospace()).wrap());
                let reveal = small_action_button_w(ui, 180., "Hold to show token", tk.bg_a4, tk.fg_1, tk.bg_a2);
                if reveal.is_pointer_button_down_on() {
                    ui.add(egui::Label::new(egui::RichText::new(token).monospace()).wrap());
                }
            }
        }
    }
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
    disc_path: String,
    disc_source: Option<String>,
    pub repair_avi_idx: usize,
    pub load_matching_mkv: bool,
    pub advanced_open: bool,
    pub timeshift_folder: String,
    pub timeshift_size_idx: usize,
}

impl PlaybackState {
    pub(crate) fn seed_disc(&mut self, saved: &str) {
        if self.disc_source.as_deref() != Some(saved) {
            self.disc_path = saved.to_owned();
            self.disc_source = Some(saved.to_owned());
        }
    }

    pub(crate) fn save_disc(&self, saved: &mut String) {
        if self.disc_path.is_empty() || valor_core::settings::Settings::valid_disc_path(&self.disc_path) {
            saved.clone_from(&self.disc_path);
        }
    }
}

#[test]
fn vlc_disc_dialog_preferences() {
    let mut defaults: valor_core::settings::PlaybackDefaults = serde_json::from_str("{}").unwrap();
    assert!(!defaults.system_disc_menu);
    defaults.system_disc_menu = true;
    let restored: valor_core::settings::PlaybackDefaults =
        serde_json::from_str(&serde_json::to_string(&defaults).unwrap()).unwrap();
    assert!(restored.system_disc_menu);
    let mut s = valor_core::settings::Settings::default();
    s.skin_id = "vlc".into();
    let fallback = s.disc_dialog_path();
    let path = if cfg!(windows) { r"E:\Movies\Film.iso" } else { "/Volumes/Movies/Film.iso" };
    let mut editor = PlaybackState::default();
    editor.seed_disc(&s.vlc_disc_path);
    editor.disc_path = path.into();
    editor.save_disc(&mut s.vlc_disc_path);
    assert_eq!(s.disc_dialog_path(), path);
    for bad in ["https://example.invalid/a.iso", "../relative", "//server/share", "/dev/\n"] {
        editor.disc_path = bad.into();
        editor.save_disc(&mut s.vlc_disc_path);
        assert_eq!(s.disc_dialog_path(), path);
    }
    editor.disc_path.clear();
    editor.save_disc(&mut s.vlc_disc_path);
    assert_eq!(s.disc_dialog_path(), fallback);
    let mut ui = InterfaceState::default();
    ui.seed_window(s.vlc_window);
    assert!(ui.file_browser_in_open);
    ui.file_browser_in_open = false;
    ui.save_window(&mut s.vlc_window);
    let mut restored = InterfaceState::default();
    restored.seed_window(s.vlc_window);
    assert!(!restored.file_browser_in_open);
}

impl Default for PlaybackState {
    fn default() -> Self {
        Self {
            continue_idx: 0,
            autoplay_on_open: true,
            default_speed: 1.0,
            pause_other_audio: false,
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
            disc_path: String::new(),
            disc_source: None,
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
    const AVI: &[DropdownItem<'static>] = &[DropdownItem::text("Ask"), DropdownItem::text("Always fix"), DropdownItem::text("Never")];
    const BUF: &[DropdownItem<'static>] = &[DropdownItem::text("256 MiB"), DropdownItem::text("512 MiB"), DropdownItem::text("1 GiB")];

    section_header(ui, tk, "Seeking");
    setting_row_spec(ui, tk, 32.0, "Seek precisely", Some("Seek to the exact frame instead of the nearest keyframe."), |ui| {
        changed |= toggle(ui, tk, &mut st.seek_precisely).clicked();
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Files & Discs");
    setting_row_spec(ui, tk, 36.0, "Default optical drive", Some("Device path used when opening discs."), |ui| {
        let response = text_input(ui, tk, 310., 36., &mut st.disc_path, "Drive or ISO path", true);
        if !st.disc_path.is_empty() && !valor_core::settings::Settings::valid_disc_path(&st.disc_path) {
            ui.painter().rect_stroke(response.rect, 2., egui::Stroke::new(1., tk.accent_main), egui::StrokeKind::Inside);
            response.on_hover_text("Enter an absolute local path or clear to use the system default.");
        }
    });
    setting_row_spec(ui, tk, 36.0, "Repair damaged AVI files", Some("Ignore a damaged AVI index during playback. Ask offers recovery on retry. The original file stays unchanged."), |ui| {
        compact_dropdown(ui, tk, Id::unique("pb_avi"), 310.0, AVI, &mut st.repair_avi_idx);
    });
    setting_row_spec(ui, tk, 32.0, "Load matching .mkv files from the same folder", Some("Follow linked Matroska chapter segments in the local file’s folder."), |ui| {
        toggle(ui, tk, &mut st.load_matching_mkv);
    });

    ui.add_space(20.0);
    {
        ui.add_space(20.0);
        setting_row_spec(ui, tk, 36.0, "Time-shift buffer folder", Some("Optional temporary disk storage for RTSP and RTP. Clear for memory only."), |ui| {
            if small_action_button(ui, "Browse", tk.bg_a4, tk.fg_a2, tk.bg_a2).clicked() {
                ui.data_mut(|d| d.insert_temp(Id::unique("vlc_timeshift_browse"), true));
                ui.ctx().request_repaint();
            }
            text_input(ui, tk, 210.0, 36.0, &mut st.timeshift_folder, "Memory only", true);
        });
        setting_row_spec(ui, tk, 36.0, "Time-shift buffer size", Some("Soft disk limit. Playback switches to memory when the live buffer reaches this size."), |ui| {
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
    ratio_lists: valor_core::settings::FramingDefaults,
    pub monitor_par: String,
    ratio_source: Option<[u16; 2]>,
    pub timeshift_size_idx: usize,
}

impl Default for VideoState {
    fn default() -> Self {
        Self {
            enable_video: true,
            start_fullscreen: false,
            stop_screensaver: true,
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
            ratio_lists: Default::default(),
            monitor_par: "1:1".into(),
            ratio_source: None,
            timeshift_size_idx: 1,
        }
    }
}

impl VideoState {
    pub(crate) fn seed_ratios(&mut self, framing: &valor_core::settings::FramingDefaults, aspect: &str, crop: &str) {
        if self.ratio_lists.custom_aspect != framing.custom_aspect {
            self.custom_aspect.clone_from(&framing.custom_aspect);
        }
        if self.ratio_lists.custom_crop != framing.custom_crop {
            self.custom_crop.clone_from(&framing.custom_crop);
        }
        self.ratio_lists.clone_from(framing);
        self.aspect_idx = framing.list(false).iter().position(|&r| r == aspect).unwrap_or(0);
        self.crop_idx = framing.list(true).iter().position(|&r| r == crop).unwrap_or(0);
    }

    pub(crate) fn ratio(&self, crop: bool) -> String {
        let i = if crop { self.crop_idx } else { self.aspect_idx };
        self.ratio_lists.list(crop).get(i).copied().unwrap_or("auto").to_owned()
    }

    pub(crate) fn save_ratios(&mut self, framing: &mut valor_core::settings::FramingDefaults, defaults: bool) {
        use valor_core::settings::FramingDefaults;
        if defaults {
            framing.aspect = self.ratio(false);
            framing.crop = self.ratio(true);
        }
        for (draft, list, selected) in [
            (&self.custom_aspect, &mut framing.custom_aspect, &mut framing.aspect),
            (&self.custom_crop, &mut framing.custom_crop, &mut framing.crop),
        ] {
            if let Some(choices) = FramingDefaults::choices(draft) {
                list.clone_from(draft);
                if !selected.is_empty() && !choices.contains(&selected.as_str()) { *selected = "auto".into(); }
            }
        }
        self.ratio_lists.clone_from(framing);
    }

    pub(crate) fn seed_layout(&mut self, layout: valor_core::settings::VideoLayout) {
        self.deinterlace_idx = layout.deinterlace.min(2).into();
        self.deinterlace_method_idx = layout.deinterlace_method.min(2).into();
        self.position_idx = layout.position.min(2).into();
        self.zoom_idx = layout.zoom_mode.min(2).into();
        self.scale_to_window = self.zoom_idx != 2;
        if self.ratio_source != Some(layout.pixel_ratio) {
            self.monitor_par = format!("{}:{}", layout.pixel_ratio[0], layout.pixel_ratio[1]);
            self.ratio_source = Some(layout.pixel_ratio);
        }
    }

    pub(crate) fn save_layout(&mut self, layout: &mut valor_core::settings::VideoLayout) {
        layout.deinterlace = self.deinterlace_idx.min(2) as u8;
        layout.deinterlace_method = self.deinterlace_method_idx.min(2) as u8;
        layout.position = self.position_idx.min(2) as u8;
        layout.zoom_mode = self.zoom_idx.min(2) as u8;
        if let Some(pair) = valor_core::settings::VideoLayout::parse_ratio(&self.monitor_par) {
            layout.pixel_ratio = pair;
            self.ratio_source = Some(pair);
        }
    }
}

pub fn render_video_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut VideoState) -> bool {
    let mut changed = false;
    const AUTO: &[DropdownItem<'static>] = &[DropdownItem::text("Automatic"), DropdownItem::text("On"), DropdownItem::text("Off")];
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
        const METHODS: &[DropdownItem<'static>] = &[DropdownItem::text("Automatic"), DropdownItem::text("YADIF"), DropdownItem::text("BWDIF")];
        changed |= compact_dropdown(ui, tk, Id::unique("vd_dmeth"), 310.0, METHODS, &mut st.deinterlace_method_idx);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Framing");
    setting_row_spec(ui, tk, 36.0, "Aspect ratio", Some("Override the display aspect ratio."), |ui| {
        let mut items: Vec<_> = st.ratio_lists.list(false).into_iter().map(DropdownItem::text).collect();
        items[0] = DropdownItem::text("Automatic");
        changed |= compact_dropdown(ui, tk, Id::unique("vd_aspect"), 310.0, &items, &mut st.aspect_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Crop", Some("Crop the video frame to a target ratio."), |ui| {
        let mut items: Vec<_> = st.ratio_lists.list(true).into_iter().map(DropdownItem::text).collect();
        items[0] = DropdownItem::text("None");
        changed |= compact_dropdown(ui, tk, Id::unique("vd_crop"), 310.0, &items, &mut st.crop_idx);
    });
    setting_row_spec(ui, tk, 32.0, "Scale video to the window", Some("Automatically scale video to fit the window size."), |ui| {
        if toggle(ui, tk, &mut st.scale_to_window).clicked() {
            st.zoom_idx = if st.scale_to_window { 0 } else { 2 };
        }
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
        capture_folder(ui, tk, &mut st.snap_folder, false);
    });
    setting_row_spec(ui, tk, 36.0, "File name prefix", Some("Prefix added to saved snapshot filenames."), |ui| {
        let response = text_input(ui, tk, 310.0, 36.0, &mut st.snap_prefix, "Snapshot", true);
        let capture = valor_core::settings::CaptureSettings { prefix: st.snap_prefix.clone(), ..Default::default() };
        if !capture.valid_prefix() {
            ui.painter().rect_stroke(response.rect, 2., egui::Stroke::new(1., tk.accent_main), egui::StrokeKind::Inside);
            response.on_hover_text("Enter a filename prefix without path separators.");
        }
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
            ratio_field(ui, tk, &mut st.custom_aspect);
        });
        setting_row_spec(ui, tk, 36.0, "Custom crop ratios", Some("Comma-separated list of custom crop ratios."), |ui| {
            ratio_field(ui, tk, &mut st.custom_crop);
        });
        setting_row_spec(ui, tk, 36.0, "Monitor pixel aspect ratio", Some("Pixel aspect ratio of your display (default 1:1)."), |ui| {
            let field = text_input(ui, tk, 310.0, 36.0, &mut st.monitor_par, "1:1", true);
            if valor_core::settings::VideoLayout::parse_ratio(&st.monitor_par).is_none() {
                ui.painter().rect_stroke(field.rect, 2., egui::Stroke::new(1., tk.accent_main), egui::StrokeKind::Inside);
                field.on_hover_text("Enter a pixel ratio between 1:32 and 32:1.");
            }
        });
        // Literal label preserved verbatim from settings-video-2.txt

    }
    changed
}

// ---------- Audio (`settings-audio-2.txt`) ----------
#[derive(Debug, Clone)]
pub struct AudioState {
    numeric_source: Option<[f32; 3]>,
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
            numeric_source: None,
            target_level: "-18".into(),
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

fn audio_number(ui: &mut Ui, tk: &VlcThemeTokens, value: &mut String, fallback: &str, min: f32, max: f32) {
    let response = text_input(ui, tk, 310., 36., value, fallback, true);
    if !value.trim().parse::<f32>().is_ok_and(|v| (min..=max).contains(&v)) {
        ui.painter().rect_stroke(response.rect, 2., egui::Stroke::new(1., tk.accent_main), egui::StrokeKind::Inside);
        response.on_hover_text(format!("Enter a number from {min} to {max}. The previous value is still active."));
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
    setting_row_spec(ui, tk, 36.0, "Target level", Some("Target RMS level in dBFS, from −40 to −6."), |ui| {
        audio_number(ui, tk, &mut st.target_level, "-18", -40., -6.);
    });
    setting_row_spec(ui, tk, 32.0, "Night mode", Some("Compress dynamic range for quieter listening."), |ui| {
        changed |= toggle(ui, tk, &mut st.night_mode).clicked();
    });
    setting_row_spec(ui, tk, 36.0, "Replay gain", Some("Apply ReplayGain metadata tags when available."), |ui| {
        compact_dropdown(ui, tk, Id::unique("au_rg"), 310.0, RG, &mut st.replay_gain_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Replay gain preamp", Some("ReplayGain offset in dB, from −15 to +15."), |ui| {
        audio_number(ui, tk, &mut st.replay_gain_preamp, "0.0", -15., 15.);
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
    setting_row_spec(ui, tk, 36.0, "Pitch shift", Some("Shift pitch by −12 to +12 semitones."), |ui| {
        audio_number(ui, tk, &mut st.pitch_shift, "0.00", -12., 12.);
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
    setting_row_spec(ui, tk, 36.0, "Visualizer", Some("Show local audio analysis in the Music library during playback."), |ui| {
        compact_dropdown(ui, tk, Id::unique("au_vis"), 310.0, AUDIO_VISUALIZERS, &mut st.visualizer_idx);
    });

    ui.add_space(20.0);
    {
        ui.add_space(20.0);
        setting_row_spec(ui, tk, 32.0, "Pass compressed audio to the receiver", Some("Enable S/PDIF or HDMI bitstream passthrough."), |ui| {
            toggle(ui, tk, &mut st.passthrough);
        });
        setting_row_spec(ui, tk, 36.0, "Detect Dolby Surround", Some("Automatic uses stereo track titles marked Dolby Surround, Pro Logic or Lt/Rt. On applies matrix decoding to all stereo tracks."), |ui| {
            compact_dropdown(ui, tk, Id::unique("au_dolby"), 310.0, DOLBY, &mut st.dolby_idx);
        });
        setting_row_spec(ui, tk, 36.0, "Resampling quality", Some("Trade CPU usage for sample-rate conversion accuracy."), |ui| {
            compact_dropdown(ui, tk, Id::unique("au_resamp"), 310.0, RESAMP, &mut st.resampling_idx);
        });
        setting_row_spec(ui, tk, 36.0, "Media role", Some("Names the mixer client for the next audio session. Supported mixers can also detect video and music automatically. Communication changes the client name only."), |ui| {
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
    pub colors: [[u8; 3]; 3],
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
    folder_source: Option<String>,
    pub ignore_ass_styles: bool,
    pub shadow_angle: f64,
    pub text_dir_idx: usize,
    pub mono_font: String,
    mono_source: Option<String>,
    pub vis_size_idx: usize,
}

impl Default for SubtitlesState {
    fn default() -> Self {
        Self {
            colors: [[0; 3]; 3],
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
            folder_source: None,
            ignore_ass_styles: false,
            shadow_angle: 45.,
            text_dir_idx: 0,
            mono_font: String::new(),
            mono_source: None,
            vis_size_idx: 0,
        }
    }
}

#[test]
fn vlc_subtitle_editor_roundtrip() {
    let mut editor = SubtitlesState::default();
    let mut s = valor_core::settings::Settings::default();
    s.skin_id = "vlc".into();
    s.subtitle_font = "Mono".into();
    editor.seed_mono(&s.vlc_mono_font);
    assert_eq!(s.playback_font(), "monospace");
    editor.mono_font = "Courier New".into();
    editor.save_mono(&mut s.vlc_mono_font);
    for invalid in ["../font", "bad\nname", &"a".repeat(129)] {
        editor.mono_font = invalid.into();
        editor.save_mono(&mut s.vlc_mono_font);
        assert_eq!(s.playback_font(), "Courier New");
    }
    s.skin_id = "netflix".into();
    assert_eq!(s.playback_font(), "monospace");
    s.subtitle_font = "Inter".into();
    assert_eq!(s.playback_font(), "Inter");
    let mut style = valor_core::settings::VlcSubtitleStyle {
        bold: true, direction: 2, opacity: 65, position: 2, distance: 1, shadow_angle: 270, shadow_rgb: [42, 0, 7],
        utf8: true, ..Default::default()
    };
    let original = style;
    let mut backdrop = String::from("transparent");
    editor.seed_style(style, &backdrop);
    editor.save_style(&mut style, &mut backdrop);
    assert_eq!(style, original);
    assert_eq!(backdrop, "transparent");
    editor.bg_mode_idx = 1;
    editor.bg_opacity = 33.;
    editor.colors[2] = [1, 20, 75];
    editor.save_style(&mut style, &mut backdrop);
    assert_eq!(style.background_opacity, 33);
    assert_eq!(style.background_rgb, [1, 20, 75]);
    assert_eq!(backdrop, "semi");
    editor.osd_shortcuts = false;
    editor.osd_filename = false;
    editor.osd_feedback_secs = 3.5;
    editor.osd_filename_secs = 9.;
    editor.save_style(&mut style, &mut backdrop);
    let saved = serde_json::to_string(&style).unwrap();
    let mut restored = SubtitlesState::default();
    restored.seed_style(serde_json::from_str(&saved).unwrap(), &backdrop);
    assert!(!restored.osd_shortcuts && !restored.osd_filename);
    assert_eq!((restored.osd_feedback_secs, restored.osd_filename_secs), (3.5, 9.));
}

impl SubtitlesState {
    pub(crate) fn seed_mono(&mut self, family: &str) {
        if self.mono_source.as_deref() != Some(family) {
            self.mono_font = family.to_owned();
            self.mono_source = Some(family.to_owned());
        }
    }

    pub(crate) fn save_mono(&mut self, family: &mut String) {
        if valor_core::settings::Settings::valid_font_family(&self.mono_font) && *family != self.mono_font {
            family.clone_from(&self.mono_font);
            self.mono_source = Some(family.clone());
        }
    }

    pub(crate) fn seed_folders(&mut self, folders: &str) {
        if self.folder_source.as_deref() != Some(folders) {
            self.extra_folders = folders.to_owned();
            self.folder_source = Some(folders.to_owned());
        }
    }

    pub(crate) fn save_folders(&mut self, folders: &mut String) {
        if valor_core::settings::PlaybackSource::subtitle_folders(&self.extra_folders).is_some()
            && *folders != self.extra_folders {
            folders.clone_from(&self.extra_folders);
            self.folder_source = Some(folders.clone());
        }
    }

    pub(crate) fn seed_style(&mut self, s: valor_core::settings::VlcSubtitleStyle, backdrop: &str) {
        self.osd_shortcuts = s.osd_shortcuts;
        self.osd_filename = s.osd_filename;
        self.osd_feedback_secs = f64::from(s.feedback_half_seconds.clamp(1, 10)) / 2.;
        self.osd_filename_secs = s.filename_seconds.clamp(1, 10).into();
        self.bold = s.bold;
        self.text_dir_idx = s.direction.min(2).into();
        self.text_opacity = s.opacity.min(100).into();
        self.outline_idx = s.outline.min(2).into();
        self.shadow = s.shadow;
        self.shadow_dist_idx = s.distance.min(2).into();
        self.shadow_angle = f64::from(s.shadow_angle.min(359));
        self.bg_mode_idx = usize::from(backdrop != "transparent");
        self.bg_opacity = if backdrop == "opaque" { 100. } else { s.background_opacity.min(100).into() };
        self.vert_pos_idx = s.position.min(2).into();
        self.size_mode_idx = usize::from(s.pixels);
        self.ignore_ass_styles = s.strip_ass;
        self.colors = [s.outline_rgb, s.shadow_rgb, s.background_rgb];
    }

    pub(crate) fn save_style(&self, s: &mut valor_core::settings::VlcSubtitleStyle, backdrop: &mut String) {
        s.osd_shortcuts = self.osd_shortcuts;
        s.osd_filename = self.osd_filename;
        s.feedback_half_seconds = (self.osd_feedback_secs * 2.).round().clamp(1., 10.) as u8;
        s.filename_seconds = self.osd_filename_secs.round().clamp(1., 10.) as u8;
        s.bold = self.bold;
        s.direction = self.text_dir_idx.min(2) as u8;
        s.opacity = self.text_opacity.round().clamp(0., 100.) as u8;
        s.outline = self.outline_idx.min(2) as u8;
        s.shadow = self.shadow;
        s.distance = self.shadow_dist_idx.min(2) as u8;
        s.shadow_angle = self.shadow_angle.round().clamp(0., 359.) as u16;
        if backdrop != "opaque" || self.bg_opacity != 100. {
            s.background_opacity = self.bg_opacity.round().clamp(0., 100.) as u8;
        }
        let mode = if self.bg_mode_idx == 0 { "transparent" }
            else if self.bg_opacity == 100. { "opaque" } else { "semi" };
        if backdrop != mode { *backdrop = mode.into(); }
        s.position = self.vert_pos_idx.min(2) as u8;
        s.pixels = self.size_mode_idx == 1;
        s.strip_ass = self.ignore_ass_styles;
        [s.outline_rgb, s.shadow_rgb, s.background_rgb] = self.colors;
    }
}

fn subtitle_color(ui: &mut Ui, tk: &VlcThemeTokens, rgb: &mut [u8; 3]) {
    let [r, g, b] = *rgb;
    let mut color = Color32::from_rgb(r, g, b);
    let response = color_hex_box_w(ui, tk, 310.0, &format!("#{r:02X}{g:02X}{b:02X}"), color);
    egui::Popup::menu(&response).show(|ui| {
        if egui::color_picker::color_picker_color32(ui, &mut color, egui::color_picker::Alpha::Opaque) {
            *rgb = [color.r(), color.g(), color.b()];
        }
    });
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
        subtitle_color(ui, tk, &mut st.colors[0]);
    });
    setting_row_spec(ui, tk, 32.0, "Shadow", None, |ui| {
        toggle(ui, tk, &mut st.shadow);
    });
    setting_row_spec(ui, tk, 32.0, "Shadow color", None, |ui| {
        subtitle_color(ui, tk, &mut st.colors[1]);
    });
    setting_row_spec(ui, tk, 36.0, "Shadow distance", None, |ui| {
        compact_dropdown(ui, tk, Id::unique("sb_sd"), 310.0, SDIST, &mut st.shadow_dist_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Background", None, |ui| {
        compact_dropdown(ui, tk, Id::unique("sb_bg"), 310.0, BG, &mut st.bg_mode_idx);
    });
    setting_row_spec(ui, tk, 32.0, "Background color", None, |ui| {
        subtitle_color(ui, tk, &mut st.colors[2]);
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
        setting_row_spec(ui, tk, 36.0, "Load subtitles from these folders", Some("Search up to eight subfolders beside local media. Separate folder names with semicolons."), |ui| {
            let field = text_input(ui, tk, 310.0, 36.0, &mut st.extra_folders, "Subs; Subtitles", true);
            if valor_core::settings::PlaybackSource::subtitle_folders(&st.extra_folders).is_none() {
                ui.painter().rect_stroke(field.rect, 2., egui::Stroke::new(1., tk.accent_main), egui::StrokeKind::Inside);
                field.on_hover_text("Enter local subfolder names only. The last valid list is still active.");
            }
        });
        setting_row_spec(ui, tk, 32.0, "Ignore styling in ASS and SSA subtitles", Some("Override embedded ASS/SSA fonts and colors with defaults."), |ui| {
            toggle(ui, tk, &mut st.ignore_ass_styles);
        });
        setting_row_spec(ui, tk, 36.0, "Shadow angle", Some("Clockwise from right, in degrees. For text subtitles with Shadow enabled, transparent background and ASS styling ignored. Bitmap subtitles retain their original appearance."), |ui| {
            slider(ui, tk, Id::unique("sb_shadow_angle"), 310., &mut st.shadow_angle, 0.0..=359.0, 1);
        });
        setting_row_spec(ui, tk, 36.0, "Text direction", Some("Set the reading direction for newly added local UTF-8 SRT files up to 2 MiB."), |ui| {
            compact_dropdown(ui, tk, Id::unique("sb_dir"), 310.0, DIR, &mut st.text_dir_idx);
        });
        setting_row_spec(ui, tk, 36.0, "Monospace font", Some("Installed font family used when the subtitle font is Mono."), |ui| {
            let response = text_input(ui, tk, 310.0, 36.0, &mut st.mono_font, "System monospace", true);
            if !valor_core::settings::Settings::valid_font_family(&st.mono_font) {
                ui.painter().rect_stroke(response.rect, 2., egui::Stroke::new(1., tk.accent_main), egui::StrokeKind::Inside);
                response.on_hover_text("Enter a short font family name such as Menlo, or clear for the system default.");
            }
        });

    }
    false
}

// ---------- Library (`settings-library.txt`) ----------
#[derive(Debug, Clone)]
pub struct LibraryState {
    pub open: valor_core::settings::MediaOpenSettings,
    pub fetch_art_idx: usize,
    pub advanced_open: bool,
}

impl Default for LibraryState {
    fn default() -> Self {
        Self {
            open: Default::default(),
            fetch_art_idx: 0,
            advanced_open: false,
        }
    }
}

pub fn render_library_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut LibraryState) -> bool {
    const FLD: &[DropdownItem<'static>] = &[DropdownItem::text("Include subfolders"), DropdownItem::text("Current folder only")];
    section_header(ui, tk, "Opening Files");
    setting_row_spec(ui, tk, 32.0, "Only allow one VLC window", Some("Reuse the existing player window when opening files."), |ui| {
        toggle(ui, tk, &mut st.open.single_window);
    });
    setting_row_spec(ui, tk, 32.0, "Apply to files opened from the file manager", Some("Apply single-window rule to OS file associations."), |ui| {
        toggle(ui, tk, &mut st.open.apply_from_fm);
    });
    setting_row_spec(ui, tk, 32.0, "Add to the playlist instead of replacing it", Some("Append newly opened media to the active queue."), |ui| {
        toggle(ui, tk, &mut st.open.enqueue);
    });
    setting_row_spec(ui, tk, 36.0, "When opening a folder", Some("Control recursive folder scanning."), |ui| {
        let mut index = usize::from(st.open.current_only);
        compact_dropdown(ui, tk, Id::unique("lb_fld"), 310.0, FLD, &mut index);
        st.open.current_only = index == 1;
    });
    setting_row_spec(ui, tk, 32.0, "Show hidden files", Some("Include dotfiles when browsing folders."), |ui| {
        toggle(ui, tk, &mut st.open.show_hidden);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Metadata & Artwork");
    setting_row_spec(ui, tk, 32.0, "Use the media library", Some("Index local folders and watch for changes. Turning this off keeps existing entries and playback history."), |ui| {
        toggle(ui, tk, &mut st.open.use_library);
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
    proxy_source: Option<String>,
    proxy_commit: bool,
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
            http_proxy: String::new(),
            proxy_source: None,
            proxy_commit: false,
            cipher_idx: 0,
            advanced_open: false,
        }
    }
}

impl NetworkState {
    pub(crate) fn seed_proxy(&mut self, saved: &str) {
        if self.proxy_source.as_deref() != Some(saved) {
            self.http_proxy = saved.to_owned();
            self.proxy_source = Some(saved.to_owned());
            self.proxy_commit = false;
        }
    }

    pub(crate) fn save_proxy(&mut self, saved: &mut String) {
        if std::mem::take(&mut self.proxy_commit)
            && valor_core::settings::PlaybackSource::valid_proxy(&self.http_proxy) {
            saved.clone_from(&self.http_proxy);
            self.proxy_source = Some(saved.clone());
        }
    }
}

#[test]
fn vlc_proxy_editor_preserves_saved_endpoint() {
    let mut s: valor_core::settings::Settings = serde_json::from_str("{}").unwrap();
    assert!(s.vlc_http_proxy.is_empty());
    let mut editor = NetworkState::default();
    editor.seed_proxy("");
    editor.http_proxy = "http://[::1]:8080".into();
    editor.proxy_commit = true;
    editor.save_proxy(&mut s.vlc_http_proxy);
    for invalid in ["http://u:p@host:80", "http://host:0", "http://host:65536",
        "http://host:80/path", "http://host:80?key", "https://user:pass@host:443", "http://host:80\n"] {
        editor.http_proxy = invalid.into();
        editor.proxy_commit = true;
        editor.save_proxy(&mut s.vlc_http_proxy);
        assert_eq!(s.vlc_http_proxy, "http://[::1]:8080");
    }
    let restored: valor_core::settings::Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    let mut reopened = NetworkState::default();
    reopened.seed_proxy(&restored.vlc_http_proxy);
    assert_eq!(reopened.http_proxy, "http://[::1]:8080");
    reopened.http_proxy = "https://proxy.example:443".into();
    reopened.proxy_commit = true;
    reopened.save_proxy(&mut s.vlc_http_proxy);
    assert_eq!(s.vlc_http_proxy, reopened.http_proxy);
    reopened.http_proxy.clear();
    reopened.proxy_commit = true;
    reopened.save_proxy(&mut s.vlc_http_proxy);
    assert!(s.vlc_http_proxy.is_empty());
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
    setting_row_spec(ui, tk, 36.0, "HTTP proxy", Some("Use http://host:port without authentication or https://host:port with macOS Keychain for direct HTTPS media files. Clear for defaults."), |ui| {
        let response = text_input(ui, tk, 310.0, 36.0, &mut st.http_proxy, "http://host:port", true);
        st.proxy_commit = response.lost_focus();
        if !valor_core::settings::PlaybackSource::valid_proxy(&st.http_proxy) {
            ui.painter().rect_stroke(response.rect, 2., egui::Stroke::new(1., tk.accent_main), egui::StrokeKind::Inside);
            response.on_hover_text("Not saved. Enter an HTTP or HTTPS host and port without credentials.");
        }
    });
    setting_row_spec(ui, tk, 36.0, "HTTP proxy password", Some("Create a password in Keychain Access named Valor HTTPS Proxy. Use the exact HTTPS proxy URL as account and username:password as password. Edit or remove it there."), |ui| {
        let label = if !cfg!(target_os = "macos") { "macOS only" }
            else if st.http_proxy.starts_with("https://") { "Managed in Keychain Access" } else { "Requires an HTTPS proxy" };
        ui.label(egui::RichText::new(label).color(tk.fg_a2));
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Security");
    setting_row_spec(ui, tk, 32.0, "Verify certificates against the system trust store", Some("Certificate verification stays enabled. No exceptions are allowed."), |ui| {
        ui.label(egui::RichText::new("Always on").color(tk.fg_a2));
    });
    setting_row_spec(ui, tk, 36.0, "Cipher preference", Some("Strict limits new Valor media clients to TLS 1.3 cipher suites. Existing connections keep their settings."), |ui| {
        compact_dropdown(ui, tk, Id::unique("nw_ciph"), 310.0, CIPH, &mut st.cipher_idx);
    });
    if st.cipher_idx == 1 {
        ui.label(egui::RichText::new("Strict applies to Valor’s media cache and archive requests. Direct libmpv streams and external tools use their own TLS settings.").color(tk.fg_a2));
    }

    ui.add_space(20.0);
    false
}

// ---------- Performance (`settings-performance.txt`) ----------
#[derive(Debug, Clone)]
pub struct PerformanceState {
    average_source: Option<u16>,
    jitter_source: Option<Option<u16>>,
    thread_source: Option<u8>,
    pub hwdec_idx: usize,
    pub postproc_idx: usize,
    pub h264_loop_idx: usize,
    pub threads: String,
    pub drop_frames: bool,
    pub realtime_prio: bool,
    process_prio: usize,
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
            thread_source: None,
            average_source: None,
            jitter_source: None,
            drop_frames: true,
            realtime_prio: false,
            process_prio: 0,
            advanced_open: true,
            encoder_idx: 0,
            decoder_idx: 0,
            clock_sync_idx: 0,
            clock_jitter: String::new(),
            clock_ref_avg: "40".into(),
        }
    }
}

impl PerformanceState {
    pub(crate) fn seed_priority(&mut self, window: valor_core::settings::VlcWindow) {
        self.realtime_prio = window.playback_latency_critical;
        self.process_prio = match window.process_nice {
            n @ 1..=19 => usize::from(n),
            _ => 0,
        };
    }

    pub(crate) fn save_priority(&self, window: &mut valor_core::settings::VlcWindow) {
        window.playback_latency_critical = self.realtime_prio;
        if cfg!(unix) && self.process_prio <= 19 {
            window.process_nice = self.process_prio as u8;
        }
    }
}

#[cfg(unix)]
#[test]
fn vlc_process_priority_roundtrip() {
    let mut window: valor_core::settings::VlcWindow = serde_json::from_str("{}").unwrap();
    assert_eq!(window.process_nice, 0);
    assert!(!window.playback_latency_critical);
    let mut editor = PerformanceState::default();
    editor.realtime_prio = true;
    editor.process_prio = 12;
    editor.save_priority(&mut window);
    let saved = serde_json::to_string(&window).unwrap();
    let mut reopened = PerformanceState::default();
    reopened.seed_priority(serde_json::from_str(&saved).unwrap());
    assert_eq!(reopened.process_prio, 12);
    assert!(reopened.realtime_prio);
    window.process_nice = 20;
    reopened.seed_priority(window);
    assert_eq!(reopened.process_prio, 0);
}

pub(crate) const CAST_ENCODERS: &[(&str, &str)] = &[
    ("auto", "Auto"), ("software", "CPU (x264)"),
    #[cfg(target_os = "macos")]
    ("videotoolbox", "VideoToolbox"),
    #[cfg(not(target_os = "macos"))]
    ("nvenc", "NVENC"),
    #[cfg(not(target_os = "macos"))]
    ("qsv", "QSV"),
    #[cfg(not(target_os = "macos"))]
    ("amf", "AMF"),
    #[cfg(windows)]
    ("mf", "Windows MF"),
];
pub(crate) const DECODERS: &[(&str, &str)] = &[
    ("auto-safe", "Auto (recommended)"), ("software", "Software"),
    ("nvdec", "NVDEC"), ("d3d11va", "D3D11VA"),
];

pub(crate) fn encoder_index(c: &valor_core::settings::CastPreferences) -> usize {
    if c.force_software_encode { return 1; }
    CAST_ENCODERS.iter().position(|(id, _)| *id == c.preferred_encoder).unwrap_or(0)
}

pub(crate) fn apply_encoder(c: &mut valor_core::settings::CastPreferences, index: usize) {
    if index == encoder_index(c) { return; }
    if let Some(&(id, _)) = CAST_ENCODERS.get(index) {
        c.preferred_encoder = id.into();
        c.force_software_encode = id == "software";
    }
}

impl PerformanceState {
    pub(crate) fn seed_codecs(&mut self, decoder: &str, encoder: usize) {
        self.decoder_idx = DECODERS.iter().position(|(id, _)| *id == decoder).unwrap_or(0);
        self.encoder_idx = encoder;
    }

    pub(crate) fn save_decoder(&self, decoder: &mut String) {
        if let Some(&(id, _)) = DECODERS.get(self.decoder_idx) {
            if DECODERS.iter().position(|(key, _)| *key == decoder.as_str()).unwrap_or(0) != self.decoder_idx {
                *decoder = id.into();
            }
        }
    }
}

#[test]
fn vlc_codec_preferences_restore_and_switch_back_to_auto() {
    use super::data::Preferences;
    use valor_core::settings::Settings;
    let mut settings = Settings::default();
    settings.cast.max_height = 720;
    let mut editor = PerformanceState::default();
    for (index, decoder, encoder) in [(1, "software", "software"), (0, "auto-safe", "auto")] {
        let mut prefs = Preferences::read(&settings);
        editor.seed_codecs(&prefs.decoder, prefs.cast_encoder);
        editor.encoder_idx = index;
        editor.decoder_idx = index;
        editor.save_decoder(&mut prefs.decoder);
        prefs.cast_encoder = editor.encoder_idx;
        prefs.apply(&mut settings);
        settings = serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(settings.decoding_mode, decoder);
        assert_eq!(settings.cast.preferred_encoder, encoder);
        assert_eq!(settings.cast.force_software_encode, index == 1);
        assert_eq!(settings.cast.max_height, 720);
        let restored = Preferences::read(&settings);
        editor.seed_codecs(&restored.decoder, restored.cast_encoder);
        assert_eq!((editor.decoder_idx, editor.encoder_idx), (index, index));
    }
    settings.cast.preferred_encoder = "other-platform".into();
    apply_encoder(&mut settings.cast, 0);
    apply_encoder(&mut settings.cast, usize::MAX);
    assert_eq!(settings.cast.preferred_encoder, "other-platform");
}

pub fn render_performance_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut PerformanceState) -> bool {
    const OFF: &[DropdownItem<'static>] = &[DropdownItem::text("Off"), DropdownItem::text("On")];
    const NEV: &[DropdownItem<'static>] = &[DropdownItem::text("Never"), DropdownItem::text("Non-ref"), DropdownItem::text("All")];
    const DEF: &[DropdownItem<'static>] = &[DropdownItem::text("Default"), DropdownItem::text("Enabled"), DropdownItem::text("Disabled")];

    section_header(ui, tk, "Decoding");
    setting_row_spec(ui, tk, 36.0, "Video post-processing", Some("Reduce visible color bands. Picture controls can also enable debanding."), |ui| {
        compact_dropdown(ui, tk, Id::unique("pf_pp"), 310.0, OFF, &mut st.postproc_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Skip the H.264 loop filter", Some("Skip deblocking to reduce CPU load on slower hardware."), |ui| {
        compact_dropdown(ui, tk, Id::unique("pf_lp"), 310.0, NEV, &mut st.h264_loop_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Decoding threads", Some("Number of threads used for software decoding (0 = auto)."), |ui| {
        let response = text_input(ui, tk, 310.0, 36.0, &mut st.threads, "0", true);
        if !matches!(st.threads.trim().parse::<u8>(), Ok(0..=64)) {
            ui.painter().rect_stroke(response.rect, 2., egui::Stroke::new(1., tk.accent_main), egui::StrokeKind::Inside);
            response.on_hover_text("Enter 0 for automatic selection or 1–64 threads.");
        }
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Smooth Playback");
    setting_row_spec(ui, tk, 32.0, "Drop frames when the system can't keep up", None, |ui| {
        toggle(ui, tk, &mut st.drop_frames);
    });
    setting_row_spec(ui, tk, 32.0, "Give VLC real-time priority", Some("On macOS, request high-precision timers and I/O during playback. This can increase power use and does not guarantee real-time CPU scheduling."), |ui| {
        if cfg!(target_os = "macos") {
            toggle(ui, tk, &mut st.realtime_prio);
        } else {
            ui.label(egui::RichText::new("macOS only").color(tk.fg_a2));
        }
    });
    setting_row_spec(ui, tk, 36.0, "Process priority", Some(if cfg!(unix) {
        "Applies on the next VLC skin launch. Higher nice values give Valor less CPU time under load. Default inherits the launch priority."
    } else { "Available on Unix only." }), |ui| {
        ui.add_enabled_ui(cfg!(unix), |ui| {
            let values = ["Default", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10",
                "11", "12", "13", "14", "15", "16", "17", "18", "19 (lowest priority)"];
            let items = values.map(DropdownItem::text);
            compact_dropdown(ui, tk, Id::unique("pf_priority"), 310., &items, &mut st.process_prio);
        });
    });
    setting_row_spec(ui, tk, 32.0, "Rescan plugins", Some("Reload local JSON language packs from the languages folder in Valor’s configuration directory."), |ui| {
        if small_action_button(ui, "Rescan", tk.bg_a4, tk.fg_a2, tk.bg_a2).clicked() {
            super::languages::rescan();
        }
    });
    let status = super::languages::status();
    if !status.is_empty() { ui.label(status); }

    ui.add_space(20.0);
    {
        ui.add_space(20.0);
        section_header(ui, tk, "Developer");
        for (label, hint, key, choices, selected) in [
            ("Encoder", "Video encoder for future casts that require transcoding.", "pf_enc", CAST_ENCODERS, &mut st.encoder_idx),
            ("Decoder", "Hardware acceleration for video playback.", "pf_dec", DECODERS, &mut st.decoder_idx),
        ] {
            let items: Vec<_> = choices.iter().map(|&(_, name)| DropdownItem::text(name)).collect();
            setting_row_spec(ui, tk, 36.0, label, Some(hint), |ui| {
                compact_dropdown(ui, tk, Id::unique(key), 310.0, &items, selected);
            });
        }
        setting_row_spec(ui, tk, 36.0, "Clock synchronisation", Some("Default follows audio. Enabled smooths audio timing. Disabled lets video follow the system clock independently."), |ui| {
            compact_dropdown(ui, tk, Id::unique("pf_cs"), 310.0, DEF, &mut st.clock_sync_idx);
        });
        setting_row_spec(ui, tk, 36.0, "Clock jitter", Some("Maximum packet reordering delay for RTSP and RTP streams in milliseconds."), |ui| {
            let response = text_input(ui, tk, 310.0, 36.0, &mut st.clock_jitter, "Automatic", true);
            if jitter_value(&st.clock_jitter).is_none() {
                ui.painter().rect_stroke(response.rect, 2., egui::Stroke::new(1., tk.accent_main), egui::StrokeKind::Inside);
                response.on_hover_text("Enter 0 to 30000 ms or leave blank for automatic timing.");
            }
        });
        setting_row_spec(ui, tk, 36.0, "Clock reference averaging", Some("Audio timing smoothing factor when synchronisation is enabled (0–1000)."), |ui| {
            let response = text_input(ui, tk, 310.0, 36.0, &mut st.clock_ref_avg, "40", true);
            if !matches!(st.clock_ref_avg.trim().parse::<u16>(), Ok(0..=1000)) {
                ui.painter().rect_stroke(response.rect, 2., egui::Stroke::new(1., tk.accent_main), egui::StrokeKind::Inside);
                response.on_hover_text("Enter a whole number from 0 to 1000.");
            }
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

#[test]
fn vlc_cast_editor_keeps_global_limits() {
    let mut options = valor_core::settings::CastOutput { discover: false, quality: 2, ..Default::default() };
    let mut editor = RecordingState::default();
    editor.seed_cast(options);
    editor.include_video = false;
    editor.play_locally = false;
    editor.tuning_idx = 1;
    editor.preset_idx = 2;
    editor.save_cast(&mut options);
    assert!(!options.discover && options.quality == 2);
    let mut restored = RecordingState::default();
    restored.seed_cast(options);
    assert!(!restored.include_video && restored.include_audio && !restored.play_locally);
    assert_eq!((restored.preset_idx, restored.tuning_idx), (2, 1));
}

impl RecordingState {
    pub(crate) fn seed_cast(&mut self, output: valor_core::settings::CastOutput) {
        self.play_locally = output.play_locally;
        self.include_audio = output.audio;
        self.include_video = output.video;
        self.preset_idx = output.preset.min(2).into();
        self.tuning_idx = output.tuning.min(2).into();
    }

    pub(crate) fn save_cast(&self, output: &mut valor_core::settings::CastOutput) {
        output.play_locally = self.play_locally;
        output.audio = self.include_audio;
        output.video = self.include_video;
        output.preset = self.preset_idx.min(2) as u8;
        output.tuning = self.tuning_idx.min(2) as u8;
    }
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
        capture_folder(ui, tk, &mut st.save_folder, true);
    });
    setting_row_spec(ui, tk, 32.0, "Record without re-encoding when possible", Some("Turn off to encode MKV clips as H.264 and AAC after recording stops. Keep Valor open until encoding finishes."), |ui| {
        toggle(ui, tk, &mut st.remux_only);
    });

    ui.add_space(20.0);
    section_header(ui, tk, "Stream encoding");
    setting_row_spec(ui, tk, 32.0, "Play locally while streaming", None, |ui| {
        toggle(ui, tk, &mut st.play_locally);
    });
    setting_row_spec(ui, tk, 32.0, "Include audio", None, |ui| {
        if toggle(ui, tk, &mut st.include_audio).clicked() && !st.include_audio { st.include_video = true; }
    });
    setting_row_spec(ui, tk, 32.0, "Include video", None, |ui| {
        if toggle(ui, tk, &mut st.include_video).clicked() && !st.include_video { st.include_audio = true; }
    });
    // Preserves literal lowercase "include subtitles" from settings-recording.txt
    setting_row_spec(ui, tk, 36.0, "Encoding preset", Some("Speed and compression for software x264 casting."), |ui| {
        compact_dropdown(ui, tk, Id::unique("rc_pre"), 310.0, PRES, &mut st.preset_idx);
    });
    setting_row_spec(ui, tk, 36.0, "Tuning", Some("Content profile for software x264 casting."), |ui| {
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
            load_on_startup: false,
            advanced_open: false,
        }
    }
}

pub fn render_extensions_content(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut ExtensionsState) -> bool {
    section_header(ui, tk, "Add-ons");
    text_input(ui, tk, ui.available_width(), 36.0, &mut st.search, "Search", true);
    ui.add_space(12.0);
    let query = st.search.trim().to_lowercase();
    let packs = super::languages::names().into_iter().skip(2)
        .filter(|name| name.to_lowercase().contains(&query)).collect::<Vec<_>>();
    if packs.is_empty() {
        ui.label(if query.is_empty() { "No external language packs loaded." } else { "No matching packs." });
    }
    for pack in packs { ui.label(pack); }
    ui.label("Add or remove trusted JSON files in the languages configuration folder, then rescan in Performance.");
    ui.add_space(20.0);
    setting_row_spec(ui, tk, 32.0, "Load add-ons on startup", Some("Load local language packs on the next launch. Scripts and native plugins are never executed."), |ui| {
        toggle(ui, tk, &mut st.load_on_startup);
    });
    ui.add_space(20.0);
    false
}

fn jitter_value(input: &str) -> Option<Option<u16>> {
    let text = input.trim();
    if text.is_empty() { return Some(None); }
    text.strip_suffix("ms").unwrap_or(text).trim().parse::<u16>().ok().filter(|v| *v <= 30000).map(Some)
}

fn ratio_field(ui: &mut Ui, tk: &VlcThemeTokens, text: &mut String) {
    let response = text_input(ui, tk, 310., 36., text, "3:2, 1.85:1", true);
    if valor_core::settings::FramingDefaults::choices(text).is_none() {
        ui.painter().rect_stroke(response.rect, 2., egui::Stroke::new(1., tk.accent_main), egui::StrokeKind::Inside);
        response.on_hover_text("Enter up to 16 ratios from 1:32 to 32:1, separated by commas.");
    }
}

fn capture_folder(ui: &mut Ui, tk: &VlcThemeTokens, folder: &mut String, recording: bool) {
    if small_action_button(ui, "Browse", tk.bg_a4, tk.fg_a2, tk.bg_a2).clicked() {
        ui.data_mut(|d| d.insert_temp(Id::unique("vlc_capture_folder_request"), recording));
        ui.ctx().request_repaint();
    }
    text_input(ui, tk, 210., 36., folder, "Ask each time", true);
}

pub(crate) fn startup(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut PlaybackState) {
    const CONT: &[DropdownItem<'static>] = &[DropdownItem::text("Always"), DropdownItem::text("Ask"), DropdownItem::text("Never")];
    setting_row_spec(ui, tk, 36.0, "Continue where you left off", Some("Resume playback from the last saved timestamp."), |ui| {
        compact_dropdown(ui, tk, Id::unique("pb_cont"), 310.0, CONT, &mut st.continue_idx);
    });
    setting_row_spec(ui, tk, 47.0, "Default playback speed", None, |ui| {
        slider_with_ticks_and_labels(ui, tk, Id::unique("pb_spd"), 310.0, &mut st.default_speed, 0.25..=2.0, 7, &["0.25", "0.5", "0.75", "1", "1.25", "1.5", "1.75", "2"]);
    });
    let hint = if cfg!(target_os = "macos") {
        "Pause when another app starts audio output. Resume manually. Requires Core Audio process support."
    } else { "Available on macOS with Core Audio process support." };
    setting_row_spec(ui, tk, 32.0, "Pause when another app uses audio", Some(hint), |ui| {
        ui.add_enabled_ui(cfg!(target_os = "macos"), |ui| {
            toggle(ui, tk, &mut st.pause_other_audio);
        });
    });

}

fn track_number(ui: &mut Ui, tk: &VlcThemeTokens, kind: &str, draft: &mut String, saved: &mut Option<i16>) {
    let id = ui.scope_id().with(("track_number_source", kind));
    if ui.data(|d| d.get_temp::<Option<i16>>(id)) != Some(*saved) {
        *draft = saved.map(|v| v.to_string()).unwrap_or_default();
    }
    let response = text_input(ui, tk, 310., 36., draft, "Automatic", true);
    if draft.trim().is_empty() {
        *saved = None;
    } else if let Ok(n @ (-1 | 1..=4096)) = draft.trim().parse::<i16>() {
        *saved = Some(n);
    } else {
        ui.painter().rect_stroke(response.rect, 2., egui::Stroke::new(1., tk.accent_main), egui::StrokeKind::Inside);
        response.on_hover_text("Enter a track number from 1 to 4096, −1, or leave blank for automatic selection.");
    }
    ui.data_mut(|d| d.insert_temp(id, *saved));
}

pub(crate) fn tracks(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut PlaybackState, defaults: &mut valor_core::settings::PlaybackDefaults) {
    const LANG: &[DropdownItem<'static>] = &[DropdownItem::text("English"), DropdownItem::text("System language")];
    const QUAL: &[DropdownItem<'static>] = &[DropdownItem::text("Best available"), DropdownItem::text("1080p"), DropdownItem::text("720p")];
    setting_row_spec(ui, tk, 36.0, "Preferred video quality", Some("Target resolution when multiple video streams exist."), |ui| {
        st.video_quality_idx = defaults.quality.min(2).into();
        compact_dropdown(ui, tk, Id::unique("pb_qual"), 310.0, QUAL, &mut st.video_quality_idx);
        defaults.quality = st.video_quality_idx.min(2) as u8;
    });
    setting_row_spec(ui, tk, 36.0, "Preferred menu language", Some("Open Disc on macOS uses the installed VLC 3 engine inside Valor. Discs may fall back to their own language."), |ui| {
        st.menu_lang_idx = usize::from(defaults.system_disc_menu);
        compact_dropdown(ui, tk, Id::unique("pb_mlang"), 310.0, LANG, &mut st.menu_lang_idx);
        defaults.system_disc_menu = st.menu_lang_idx == 1;
    });
    setting_row_spec(ui, tk, 36.0, "Default audio track", Some("Preferred audio track index (-1 for default)."), |ui| {
        track_number(ui, tk, "audio", &mut st.default_audio_track, &mut defaults.audio);
    });
    setting_row_spec(ui, tk, 36.0, "Default subtitle track", Some("Preferred subtitle track index (-1 to disable)."), |ui| {
        track_number(ui, tk, "subtitle", &mut st.default_sub_track, &mut defaults.subtitle);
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

pub(crate) fn video_output(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut VideoState, window: &mut valor_core::settings::VlcWindow) {
    setting_row_spec(ui, tk, 32.0, "Enable video", Some("Toggle video output decoding and rendering."), |ui| {
        toggle(ui, tk, &mut st.enable_video).clicked();
    });
    setting_row_spec(ui, tk, 32.0, "Start videos in fullscreen", Some("Open video files directly in fullscreen mode."), |ui| {
        toggle(ui, tk, &mut st.start_fullscreen).clicked();
    });
    setting_row_spec(ui, tk, 32.0, "Stop the screensaver during playback", Some("Prevent display sleep while video is playing."), |ui| {
        toggle(ui, tk, &mut st.stop_screensaver).clicked();
    });
    setting_row_spec(ui, tk, 32.0, "Play video as desktop wallpaper", Some("On macOS, mirror the current video behind desktop icons on the primary display. Paused frames remain visible until playback stops."), |ui| {
        if cfg!(target_os = "macos") {
            toggle(ui, tk, &mut window.desktop_wallpaper);
        } else {
            ui.label(egui::RichText::new("macOS only").color(tk.fg_a2));
        }
    });

}

#[cfg(target_os = "macos")]
#[test]
fn vlc_wallpaper_click_and_reopen() {
    let mut window: valor_core::settings::VlcWindow = serde_json::from_str("{}").unwrap();
    assert!(!window.desktop_wallpaper);
    for expected in [true, false] {
        let ctx = egui::Context::default();
        let mut editor = VideoState::default();
        let pos = egui::pos2(926., 159.);
        for pressed in [None, Some(true), Some(false)] {
            let mut input = egui::RawInput::default();
            input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960., 600.)));
            input.events.push(egui::Event::PointerMoved(pos));
            if let Some(pressed) = pressed {
                input.events.push(egui::Event::PointerButton {
                    pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
                });
            }
            let mut output = ctx.run_ui(input, |ui| {
                video_output(ui, &crate::skins::vlc::palette(ui).tokens, &mut editor, &mut window);
            });
            output.textures_delta.clear();
        }
        window = serde_json::from_str(&serde_json::to_string(&window).unwrap()).unwrap();
        assert_eq!(window.desktop_wallpaper, expected);
    }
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
        slider_with_ticks_and_labels(ui, tk, Id::unique("au_maxv"), 310.0, &mut st.max_volume, 100.0..=valor_player::MAX_VOLUME, 8, &["100%", "150%", "200%"]);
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
    setting_row_spec(ui, tk, 36.0, "Cast quality", Some("High caps output at 1080p / 8 Mbps, Medium at 720p / 4 Mbps. Lower manual limits still apply."), |ui| {
        compact_dropdown(ui, tk, Id::unique("rc_cq"), 310.0, AUTO, &mut st.cast_quality_idx);
    });

}

pub(crate) fn window(ui: &mut Ui, tk: &VlcThemeTokens, st: &mut InterfaceState, prefs: &mut valor_core::settings::VlcWindow) {
    const SCREEN: &[DropdownItem<'static>] = &[DropdownItem::text("Current screen"), DropdownItem::text("Primary screen")];
    const RESIZE: &[DropdownItem<'static>] = &[DropdownItem::text("Never"), DropdownItem::text("Always")];
    setting_row_spec(ui, tk, 32.0, "Play video inside main window", Some("Turn off to keep the library open beside a separate player window. Closing the player stops playback."), |ui| {
        let mut embedded = !prefs.detached_video;
        if toggle(ui, tk, &mut embedded).changed() {
            prefs.detached_video = !embedded;
        }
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
