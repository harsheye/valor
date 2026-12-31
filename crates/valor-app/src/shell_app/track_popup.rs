use super::{egui, music::Music};
use std::time::{Duration, Instant};
use valor_core::settings::Settings;
use valor_player::{PlaybackState, PlayerSnapshot};
use valor_ui::skins::vlc::tokens::{raw, VlcPalette, VlcTokens};

#[derive(Default)]
pub(super) struct TrackPopup {
    #[cfg(target_os = "macos")]
    badge: u8,
    last: Option<egui::Id>,
    active: Option<(Instant, String)>,
}

#[cfg(target_os = "macos")]
fn playback_badge(settings: &Settings, state: PlaybackState, music_playing: bool, music_paused: bool) -> u8 {
    if settings.skin_id != "vlc" || !settings.vlc_window.allow_app_icon_change {
        return 0;
    }
    match state {
        PlaybackState::Playing => 1,
        PlaybackState::Paused => 2,
        _ if music_playing => 1,
        _ if music_paused => 2,
        _ => 0,
    }
}

#[cfg(target_os = "macos")]
#[test]
fn vlc_dock_badge_tracks_playback_and_clears() {
    use PlaybackState::*;
    let mut settings = Settings::default();
    settings.skin_id = "vlc".into();
    assert_eq!(playback_badge(&settings, Playing, false, false), 0);
    settings.vlc_window.allow_app_icon_change = true;
    assert_eq!(playback_badge(&settings, Playing, false, false), 1);
    assert_eq!(playback_badge(&settings, Paused, false, false), 2);
    assert_eq!(playback_badge(&settings, Idle, true, false), 1);
    assert_eq!(playback_badge(&settings, Idle, false, true), 2);
    assert_eq!(playback_badge(&settings, Idle, false, false), 0);
    assert_eq!(playback_badge(&settings, Error, false, false), 0);
    settings.skin_id = "default".into();
    assert_eq!(playback_badge(&settings, Playing, false, false), 0);
}

impl TrackPopup {
    fn observe(&mut self, now: Instant, settings: &Settings, hidden: bool,
               track: Option<(egui::Id, &str)>) {
        let w = settings.vlc_window;
        let enabled = settings.skin_id == "vlc" && w.popup_half_seconds > 0
            && (w.track_popup == 1 || (w.track_popup == 0 && hidden));
        if !enabled || self.active.as_ref().is_some_and(|(end, _)| now >= *end) {
            self.active = None;
        }
        let Some((key, label)) = track else { return };
        if self.last.replace(key) == Some(key) || !enabled { return; }
        let title = label.trim();
        // Never expose a stream address, filesystem path or query in a desktop popup.
        let title = if title.is_empty() || title.contains(['/', '\\', '?', '@', '='])
            || title.chars().any(char::is_control) {
            "Media playback".to_owned()
        } else {
            title.chars().take(160).collect()
        };
        let duration = Duration::from_millis(500 * u64::from(w.popup_half_seconds.min(20)));
        self.active = Some((now + duration, title));
    }

    pub(super) fn update(&mut self, ctx: &egui::Context, settings: &Settings,
                         player: &PlayerSnapshot, music: &Music) {
        #[cfg(target_os = "macos")]
        {
            let badge = playback_badge(settings, player.state, music.playing(), music.paused_for_badge());
            if self.badge != badge {
                extern "C" { fn valor_playback_badge(state: u8); }
                // SAFETY: eframe calls this update on AppKit's main thread.
                unsafe { valor_playback_badge(badge) };
                self.badge = badge;
                tracing::debug!(badge, "Updated Dock playback badge");
            }
        }
        let hidden = ctx.input(|i| i.viewport().minimized == Some(true)
            || i.viewport().visible() == Some(false));
        let track = if player.state == PlaybackState::Playing {
            Some((egui::Id::unique(("video", player.token)), player.title.as_deref().unwrap_or("")))
        } else {
            music.notification_track().map(|(index, key, label)| {
                use std::hash::{Hash, Hasher};
                let mut hash = std::collections::hash_map::DefaultHasher::new();
                key.hash(&mut hash);
                (egui::Id::unique(("music", index, hash.finish())), label)
            })
        };
        let was_open = self.active.is_some();
        if track.is_none() && !music.has_queue() && matches!(player.state,
            PlaybackState::Idle | PlaybackState::Finished | PlaybackState::Error) {
            *self = Self::default();
        }
        self.observe(Instant::now(), settings, hidden, track);
        if hidden && (was_open || self.active.is_some()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        }
    }

    pub(super) fn show(&self, ctx: &egui::Context, settings: &Settings) {
        let Some((end, title)) = &self.active else { return };
        ctx.request_repaint_after(end.saturating_duration_since(Instant::now()));
        let accent = settings.vlc_player_accent.map(|[r,g,b]| egui::Color32::from_rgb(r,g,b))
            .unwrap_or(raw::DARK_ACCENT_MAIN);
        let palette = VlcPalette::custom(ctx, &settings.vlc_appearance, accent, &settings.vlc_skin);
        let metrics = VlcTokens::for_viewport(ctx.viewport_rect(), accent);
        let gap = metrics.group_gap;
        let size = egui::vec2(metrics.btn_size * 9., metrics.bar_h.max(metrics.title_font * 3. + gap * 2.));
        let mut window = egui::ViewportBuilder::default().with_title("Valor")
            .with_inner_size(size).with_active(false).with_decorations(false)
            .with_resizable(false).with_taskbar(false).with_mouse_passthrough(true)
            .with_always_on_top();
        if let Some(screen) = ctx.input(|i| i.viewport().monitor_size) {
            window = window.with_position(egui::pos2((screen.x - size.x - gap).max(0.), size.y));
        }
        let title = title.clone();
        ctx.show_viewport_deferred(egui::ViewportId::from_hash_of("valor_track_popup"), window, move |ui, _| {
            ui.painter().rect_filled(ui.max_rect(), 0., palette.panel);
            ui.add_space(gap);
            ui.horizontal(|ui| {
                ui.add_space(gap);
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("Now playing").color(palette.accent).size(metrics.time_font));
                    ui.add(egui::Label::new(egui::RichText::new(&title).color(palette.text_primary)
                        .size(metrics.title_font)).truncate());
                });
            });
        });
    }
}

#[test]
fn vlc_popup_policy_and_expiry() {
    let mut s = Settings::default();
    s.skin_id = "vlc".into();
    let mut popup = TrackPopup::default();
    let now = Instant::now();
    let first = Some((egui::Id::unique(1), "First"));
    popup.observe(now, &s, false, first);
    popup.observe(now, &s, true, first);
    assert!(popup.active.is_none());
    let second = Some((egui::Id::unique(2), "https://example.invalid/?key=private"));
    popup.observe(now, &s, true, second);
    assert_eq!(popup.active, Some((now + Duration::from_secs(4), "Media playback".into())));
    popup.observe(now + Duration::from_secs(4), &s, true, second);
    assert!(popup.active.is_none());
    s.vlc_window.track_popup = 1;
    s.vlc_window.popup_half_seconds = 7;
    popup.observe(now, &s, false, first);
    assert_eq!(popup.active, Some((now + Duration::from_millis(3500), "First".into())));
    s.vlc_window.track_popup = 2;
    popup.observe(now, &s, true, second);
    assert!(popup.active.is_none());
}
