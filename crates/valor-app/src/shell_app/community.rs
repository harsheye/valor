use egui::{Button, Context, RichText, TextEdit};
use std::path::PathBuf;
use valor_ui::{shell_state::ShellState, shell_tokens::ShellTokens};

const REPO: &str = "https://github.com/harsheye/valor";
const MONTH: i64 = 30 * 86400;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Reminder {
    sessions: u8,
    after: i64,
    disabled: bool,
}

#[derive(Default)]
pub(super) struct Popups {
    confirmation: Option<Confirmation>,
    file: PathBuf,
    reminder: Reminder,
    last_session: Option<u64>,
    idea: bool,
    star: bool,
    title: String,
    details: String,
    failed: bool,
}

fn issue(title: &str, details: &str) -> String {
    let mut url = url::Url::parse(&format!("{REPO}/issues/new")).unwrap();
    url.query_pairs_mut()
        .append_pair("title", title.trim())
        .append_pair("body", details.trim());
    url.into()
}

impl Popups {
    pub(super) fn load(file: PathBuf) -> Self {
        let reminder = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            file,
            reminder,
            ..Default::default()
        }
    }

    fn save(&self) {
        if let Err(err) = std::fs::write(&self.file, serde_json::to_vec(&self.reminder).unwrap()) {
            tracing::warn!("Could not save GitHub reminder: {err}");
        }
    }

    pub(super) fn played(&mut self, token: u64) {
        self.star = false;
        if !self.reminder.disabled && self.reminder.sessions < 5 && self.last_session != Some(token)
        {
            self.last_session = Some(token);
            self.reminder.sessions += 1;
            self.save();
        }
    }

    fn due(&self, now: i64) -> bool {
        !self.reminder.disabled && self.reminder.sessions >= 5 && now >= self.reminder.after
    }

    pub(super) fn show(
        &mut self,
        ctx: &Context,
        tokens: &ShellTokens,
        state: &mut ShellState,
        quiet: bool,
    ) {
        let now = chrono::Utc::now().timestamp();
        if std::mem::take(&mut state.request_idea) {
            self.idea = true;
            self.failed = false;
        }
        if self.idea || !quiet {
            self.star = false;
        } else if !self.star && self.due(now) && ctx.memory(|m| m.top_modal_layer().is_none()) {
            self.star = true;
            self.failed = false;
        }
        if !self.idea && !self.star {
            return;
        }
        let idea = self.idea;
        let mut t = tokens.clone();
        if let Some(v) = valor_ui::playback_dialog::vlc_theme(ctx) {
            t.card_fill = v.bg_a3;
            t.field_fill = v.bg_a1;
            t.text_primary = v.fg_1;
            t.text_secondary = v.fg_2;
            t.accent = v.accent_main;
            t.divider = v.divider_bright;
        }
        let radius = match t.skin.id.as_str() {
            "netflix" => 8,
            "vlc" => 10,
            "tissuepaper" => 18,
            _ => 14,
        };
        let frame = egui::Frame::new()
            .inner_margin(22)
            .corner_radius(radius)
            .fill(t.card_fill)
            .stroke(egui::Stroke::new(1., t.divider));
        let mut close = false;
        let mut never = false;
        let mut open = false;
        let modal = egui::Modal::new(egui::Id::unique(("valor-community", idea)))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(
                    (ctx.content_rect().width() - 68.).clamp(180., if idea { 410. } else { 342. }),
                );
                ui.visuals_mut().override_text_color = Some(t.text_primary);
                ui.visuals_mut().extreme_bg_color = t.field_fill;
                ui.spacing_mut().item_spacing = egui::vec2(8., 9.);
                ui.spacing_mut().button_padding = egui::vec2(12., 8.);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if idea { "✦" } else { "★" })
                            .size(23.)
                            .color(t.accent),
                    );
                    ui.label(
                        RichText::new(if idea {
                            "Suggest a feature"
                        } else {
                            "Enjoying Valor?"
                        })
                        .size(20.)
                        .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui
                            .add(Button::new("×").frame(false))
                            .on_hover_text("Close")
                            .clicked();
                    });
                });
                ui.add_space(3.);
                if idea {
                    ui.label("Title");
                    ui.add(
                        TextEdit::singleline(&mut self.title)
                            .hint_text("Skip intros automatically")
                            .char_limit(90)
                            .desired_width(f32::INFINITY),
                    );
                    ui.label("Details");
                    egui::ScrollArea::vertical()
                        .max_height((ctx.content_rect().height() - 282.).clamp(54., 130.))
                        .show(ui, |ui| {
                            ui.add(
                                TextEdit::multiline(&mut self.details)
                                    .hint_text(
                                        "What would you like Valor to do, and when would it help?",
                                    )
                                    .desired_rows(4)
                                    .char_limit(1000)
                                    .desired_width(f32::INFINITY),
                            );
                        });
                    ui.label(
                        RichText::new("Review your public GitHub issue before posting.")
                            .color(t.text_secondary),
                    );
                } else {
                    ui.label(
                        RichText::new("A star on GitHub helps more people discover Valor.")
                            .size(15.)
                            .color(t.text_secondary),
                    );
                }
                if self.failed {
                    ui.colored_label(t.warning, "Could not open your browser. Please try again.");
                }
                ui.add_space(5.);
                let valid =
                    !idea || (!self.title.trim().is_empty() && !self.details.trim().is_empty());
                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true),
                    |ui| {
                        let label = if idea {
                            "Continue to GitHub ↗"
                        } else {
                            "Star on GitHub ↗"
                        };
                        let ink = if t.accent.intensity() > 0.55 {
                            egui::Color32::BLACK
                        } else {
                            egui::Color32::WHITE
                        };
                        open = ui
                            .add_enabled(
                                valid,
                                Button::new(RichText::new(label).color(ink).strong())
                                    .fill(t.accent)
                                    .corner_radius(radius.min(9)),
                            )
                            .clicked();
                        close |= ui
                            .add(
                                Button::new(if idea { "Cancel" } else { "Maybe later" })
                                    .fill(t.field_fill),
                            )
                            .clicked();
                    },
                );
                if !idea {
                    ui.vertical_centered(|ui| {
                        never = ui
                            .add(
                                Button::new(
                                    RichText::new("Don’t ask again").color(t.text_secondary),
                                )
                                .frame(false),
                            )
                            .clicked();
                    });
                }
            });
        if open {
            let url = if idea {
                issue(&self.title, &self.details)
            } else {
                REPO.to_owned()
            };
            if super::open_url_in_browser(&url).is_err() {
                self.failed = true;
                return;
            }
            if idea {
                self.title.clear();
                self.details.clear();
                state.notify(
                    "Draft opened on GitHub",
                    "Review your idea there before posting.",
                );
            }
            never = true;
        }
        if close || never || modal.should_close() {
            if self.star {
                self.reminder.disabled = never;
                self.reminder.after = now + MONTH;
                self.save();
            }
            self.star = false;
            self.idea = false;
            ctx.request_repaint();
        }
    }
}

#[test]
fn community_session_and_draft() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("community.json");
    let mut p = Popups::load(file.clone());
    for i in 1..5 {
        p.played(i);
        p.played(i);
    }
    assert!(!p.due(0));
    p.played(5);
    assert!(Popups::load(file.clone()).due(0));
    p.reminder.after = MONTH;
    assert!(!p.due(MONTH - 1));
    assert!(p.due(MONTH));
    p.reminder.disabled = true;
    p.save();
    assert!(!Popups::load(file).due(i64::MAX));
    let url = url::Url::parse(&issue("A & B", "日本語 #1?")).unwrap();
    assert_eq!(url.query_pairs().count(), 2);
    assert_eq!(url.query_pairs().last().unwrap().1, "日本語 #1?");
}

struct Confirmation {
    created: std::time::Instant,
    token: Option<u64>,
    start: usize,
    paths: Vec<PathBuf>,
}

impl Popups {
    pub(super) fn queued(&mut self, token: Option<u64>, start: usize, paths: Vec<PathBuf>) {
        self.confirmation = Some(Confirmation {
            created: std::time::Instant::now(),
            token,
            start,
            paths,
        });
    }
}

impl super::ValorShellApp {
    pub(super) fn queue_confirmation(&mut self, ctx: &Context) -> bool {
        let Some(c) = self.community.confirmation.take() else {
            return false;
        };
        let Some(wait) = std::time::Duration::from_secs(4).checked_sub(c.created.elapsed()) else {
            return false;
        };
        if c.token
            .is_some_and(|token| self.player.snapshot().read().token != token)
            || self.state.status_toast.is_some()
        {
            return false;
        }
        ctx.request_repaint_after(wait);
        let t = &self.tokens;
        let mut undo = false;
        let mut dismiss = false;
        egui::Area::new(egui::Id::unique("queue-confirmation"))
            .order(egui::Order::Foreground)
            .movable(false)
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-16., 74.))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(t.card_fill)
                    .stroke(egui::Stroke::new(1., t.divider))
                    .inner_margin(12)
                    .corner_radius(10)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.colored_label(t.accent, "✓");
                            ui.label(
                                RichText::new("Added to queue")
                                    .strong()
                                    .color(t.text_primary),
                            );
                            ui.add_space(16.);
                            undo = ui
                                .add(
                                    Button::new(RichText::new("Undo").color(t.accent)).frame(false),
                                )
                                .clicked();
                            dismiss = ui
                                .add(
                                    Button::new(RichText::new("×").color(t.text_secondary))
                                        .frame(false),
                                )
                                .on_hover_text("Dismiss")
                                .clicked();
                        });
                    });
            });
        if undo {
            if let Some(token) = c.token {
                if let Err(err) = self.player.send(valor_player::PlayerCommand::UndoEnqueue {
                    token,
                    start: c.start,
                    paths: c.paths,
                }) {
                    self.state.notify("Could not undo", err);
                }
            } else {
                self.library_queue.undo_append(c.start, &c.paths);
                self.network
                    .keep_queue_archives(&self.library_queue.paths, &mut self.state);
            }
        } else if !dismiss {
            self.community.confirmation = Some(c);
        }
        true
    }
}

#[test]
fn community_dialogs_render_across_skins() {
    for skin in [
        "netflix",
        "vlc",
        "cnx",
        "tissuepaper",
        "oled-black",
        "default",
        "cinema",
        "youtube",
        "cloudflare-docs",
        "github-midnight",
        "valor-purple",
        "cyber-crimson",
        "emerald-studio",
    ] {
        for idea in [true, false] {
            let ctx = Context::default();
            valor_ui::cnx_theme::install_cnx_fonts(&ctx);
            let mut state = ShellState::default();
            state.request_idea = idea;
            let mut p = Popups::default();
            p.reminder.sessions = 5;
            let t = ShellTokens::from_skin_id(skin);
            let mut found = false;
            for i in 0..3 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(360., 590.),
                        )),
                        time: Some(i as f64),
                        ..Default::default()
                    },
                    |ui| p.show(ui.ctx(), &t, &mut state, true),
                );
                out.textures_delta.clear();
                found |= out.shapes.iter().any(|s| {
                    matches!(&s.shape,egui::Shape::Text(text)
                    if text.galley.text()==if idea {"Suggest a feature"} else {"Enjoying Valor?"})
                });
            }
            assert!(found, "{skin} idea={idea}");
        }
    }
}
