use super::{small_pill_button, ShellTokens};
use std::sync::mpsc;
use valor_player::{
    download::lan_link::{supported, Link},
    PlaybackState, PlayerSnapshot,
};

#[derive(Default)]
pub struct FileShare {
    source: Option<String>,
    token: Option<u64>,
    pub(super) available: bool,
    pending: Option<mpsc::Receiver<Result<Link, &'static str>>>,
    link: Option<Link>,
    error: Option<&'static str>,
}

impl FileShare {
    pub fn select(&mut self, url: Option<&str>) {
        *self = Self {
            source: url.filter(|s| supported(s)).map(String::from),
            ..Default::default()
        };
    }

    pub fn update(&mut self, snapshot: &PlayerSnapshot) {
        let Some(source) = &self.source else { return };
        self.available = snapshot.path.as_deref().and_then(|p| p.to_str()) == Some(source.as_str())
            && matches!(
                snapshot.state,
                PlaybackState::Playing
                    | PlaybackState::Paused
                    | PlaybackState::Buffering
                    | PlaybackState::Seeking
            );
        if let Some(token) = self.token {
            if !self.available || token != snapshot.token {
                *self = Self::default();
                return;
            }
        } else if self.available {
            self.token = Some(snapshot.token);
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(Ok(link)) => self.link = Some(link),
                Ok(Err(message)) => self.error = Some(message),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("Couldn’t start sharing.")
                }
                Err(mpsc::TryRecvError::Empty) => return,
            }
            self.pending = None;
        }
    }

    pub(super) fn controls(&mut self, ui: &mut egui::Ui, tokens: &ShellTokens, cinema: bool) {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new("Local network")
                    .strong()
                    .color(tokens.text_primary),
            );
            if let Some(link) = &self.link {
                if small_pill_button(ui, "Copy link", true, tokens).clicked() {
                    ui.ctx().copy_text(link.watch_url(cinema));
                }
                if small_pill_button(ui, "Stop sharing", false, tokens).clicked() {
                    self.link = None;
                }
            } else if self.pending.is_some() {
                ui.label("Creating link…");
                if small_pill_button(ui, crate::tr("Cancel"), false, tokens).clicked() {
                    self.pending = None;
                }
            } else if small_pill_button(ui, "Share this file", true, tokens).clicked() {
                let Some(source) = self.source.clone() else {
                    return;
                };
                self.error = None;
                let (tx, rx) = mpsc::channel();
                self.pending = Some(rx);
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let _ = tx.send(Link::start(&source));
                    ctx.request_repaint();
                });
            }
        });
        let player_url = self
            .link
            .as_ref()
            .map(|link| link.watch_url(cinema));
        let label = self.error.or(player_url.as_deref()).unwrap_or(
            "Anyone on this network with the link can play this file until playback ends.",
        );
        let color = if self.error.is_some() {
            tokens.danger_text
        } else {
            tokens.text_secondary
        };
        ui.add(egui::Label::new(egui::RichText::new(label).size(12.).color(color)).truncate())
            .on_hover_text(label);
    }
}

#[test]
fn sharing_is_scoped_to_one_playback() {
    let source = "https://media.example/video.mp4";
    let mut state = FileShare::default();
    let mut snapshot = PlayerSnapshot {
        state: PlaybackState::Playing,
        path: Some(source.into()),
        token: 1,
        ..Default::default()
    };
    state.update(&snapshot);
    assert!(!state.available);
    state.select(Some(source));
    state.update(&snapshot);
    assert!(state.available);
    snapshot.state = PlaybackState::Paused;
    state.update(&snapshot);
    assert!(state.available);
    snapshot.token += 1;
    state.update(&snapshot);
    assert!(!state.available && state.source.is_none());
    state.select(Some(source));
    state.update(&snapshot);
    snapshot.state = PlaybackState::Idle;
    state.update(&snapshot);
    assert!(!state.available && state.source.is_none());
}
