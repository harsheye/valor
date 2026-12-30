use std::{path::PathBuf, sync::Arc};
use valor_core::settings::Settings;

#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub title: String,
    pub path: PathBuf,
    pub fingerprint: String,
    pub duration: f64,
    pub progress: f32,
    pub watched: bool,
    pub audio: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Library {
    pub revision: Option<(u64, usize, usize, usize, usize)>,
    pub files: Arc<Vec<Entry>>,
    pub folders: Vec<PathBuf>,
    pub recent: Arc<Vec<Entry>>,
    pub network: Vec<Entry>,
    pub playlists: Vec<(String, String)>,
    pub playlist_counts: std::collections::HashMap<String, usize>,
    pub playlist_items: std::collections::HashMap<String, Vec<Entry>>,
    pub favorites: std::collections::HashSet<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preferences {
    pub accent: Option<[u8; 3]>,
    pub appearance: String,
    pub custom_controls: Option<Vec<String>>,
    pub shortcuts: std::collections::BTreeMap<String,String>,
    pub start_compact: bool,
    pub show_file_in_title: bool,
    pub show_controls_in_fullscreen: bool,
    pub history: bool,
    pub progress: bool,
    pub top: bool,
    pub updates: bool,
    pub confirm: bool,
    pub metadata: bool,
    pub reduced: bool,
    pub system_keys: bool,
    pub skip: u32,
    pub autoplay: bool,
    pub intro: bool,
    pub outro: bool,
    pub preview: bool,
    pub decoder: String,
    pub cache: bool,
    pub cache_mb: i32,
    pub language: String,
    pub sub_language: String,
    pub sub_gap: u8,
    pub sub_scale: u8,
    pub sub_font: String,
    pub sub_color: String,
    pub sub_backdrop: String,
    pub rpc: bool,
    pub trakt: bool,
    pub subtitles: bool,
    pub stats_overlay: bool,
    pub tone_mapping: String,
    pub eq_preset: String,
    pub eq_bands: [f32; 10],
    pub audio_delay: f64,
    pub audio_downmix: String,
    pub waveform_seekbar: bool,
    pub precise_seek: bool,
    pub subtitle_timeline: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self::read(&Settings::default())
    }
}

impl Preferences {
    pub fn read(s: &Settings) -> Self {
        Self {
            accent: s.vlc_player_accent,
            appearance: if s.vlc_appearance.is_empty() {
                "dark".to_string()
            } else {
                s.vlc_appearance.clone()
            },
            custom_controls: s.vlc_custom_controls.clone(),
            shortcuts: s.vlc_shortcuts.clone(),
            start_compact: s.vlc_start_compact,
            show_file_in_title: s.vlc_show_file_in_title,
            show_controls_in_fullscreen: s.vlc_show_controls_in_fullscreen,
            history: s.keep_watch_history,
            progress: s.save_playback_progress,
            top: s.always_on_top,
            updates: s.auto_update_enabled,
            confirm: s.confirm_quit_while_playing,
            metadata: s.tmdb_enabled,
            reduced: s.prefers_reduced_motion,
            system_keys: s.system_media_controls,
            skip: s.skip_secs,
            autoplay: s.auto_next,
            intro: s.auto_skip_intro,
            outro: s.auto_skip_outro,
            preview: s.timeline_peek,
            decoder: s.decoding_mode.clone(),
            cache: s.network_cache.disk_enabled,
            cache_mb: s.network_cache.disk_mb,
            language: s.default_audio_lang.clone(),
            sub_language: s.default_sub_lang.clone(),
            sub_gap: s.vlc_subtitle_gap,
            sub_scale: s.subtitle_scale_pct,
            sub_font: s.subtitle_font.clone(),
            sub_color: s.subtitle_color.clone(),
            sub_backdrop: s.subtitle_backdrop.clone(),
            rpc: s.discord_rpc_enabled,
            trakt: s.trakt_scrobble,
            subtitles: s.opensubtitles_auto_download,
            stats_overlay: s.stats_overlay,
            tone_mapping: s.tone_mapping_mode.clone(),
            eq_preset: s.player_eq_preset.clone(),
            eq_bands: s.player_eq_bands,
            audio_delay: s.audio_delay_secs,
            audio_downmix: s.audio_downmix.clone(),
            waveform_seekbar: s.vlc_waveform_seekbar,
            precise_seek: s.vlc_precise_seek,
            subtitle_timeline: s.vlc_subtitle_timeline,
        }
    }

    pub fn apply(&self, s: &mut Settings) {
        s.vlc_precise_seek = self.precise_seek;
        s.vlc_player_accent = self.accent;
        s.vlc_appearance = self.appearance.clone();
        s.vlc_custom_controls = self.custom_controls.clone();
        s.vlc_shortcuts = self.shortcuts.clone();
        s.vlc_start_compact = self.start_compact;
        s.vlc_show_file_in_title = self.show_file_in_title;
        s.vlc_show_controls_in_fullscreen = self.show_controls_in_fullscreen;
        s.keep_watch_history = self.history;
        s.save_playback_progress = self.progress;
        s.always_on_top = self.top;
        s.auto_update_enabled = self.updates;
        s.confirm_quit_while_playing = self.confirm;
        s.tmdb_enabled = self.metadata;
        s.prefers_reduced_motion = self.reduced;
        s.system_media_controls = self.system_keys;
        s.skip_secs = self.skip;
        s.auto_next = self.autoplay;
        s.auto_skip_intro = self.intro;
        s.auto_skip_outro = self.outro;
        s.timeline_peek = self.preview;
        s.decoding_mode = self.decoder.clone();
        s.network_cache.disk_enabled = self.cache;
        s.network_cache.disk_mb = self.cache_mb;
        s.default_audio_lang = self.language.clone();
        s.default_sub_lang = self.sub_language.clone();
        s.vlc_subtitle_gap = self.sub_gap;
        s.subtitle_scale_pct = self.sub_scale;
        s.subtitle_font = self.sub_font.clone();
        s.subtitle_color = self.sub_color.clone();
        s.subtitle_backdrop = self.sub_backdrop.clone();
        s.discord_rpc_enabled = self.rpc;
        s.trakt_scrobble = self.trakt;
        s.opensubtitles_auto_download = self.subtitles;
        s.stats_overlay = self.stats_overlay;
        s.tone_mapping_mode = self.tone_mapping.clone();
        s.player_eq_preset = self.eq_preset.clone();
        s.player_eq_bands = self.eq_bands;
        s.audio_delay_secs = self.audio_delay;
        s.audio_downmix = self.audio_downmix.clone();
        s.vlc_waveform_seekbar = self.waveform_seekbar;
        s.vlc_subtitle_timeline = self.subtitle_timeline;
    }
}
