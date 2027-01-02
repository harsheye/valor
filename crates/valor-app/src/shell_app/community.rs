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

#[derive(Clone, Copy, PartialEq, Debug)]
enum StarAction {
    Later,
    Open,
    Never,
}

fn star_dialog(
    ctx: &Context,
    tokens: &ShellTokens,
    skin: &str,
    failed: bool,
) -> Option<StarAction> {
    use egui::{vec2, Color32, Stroke};
    let screen = ctx.content_rect();
    let compact = screen.width() <= 450.;
    let pad = if compact { 16 } else { 24 };
    let width = (screen.width() - 24.).min(386.) - 2. * (pad as f32 + 1.);
    let (radius, button_radius, palette) = match skin {
        "netflix" => (8, 4, Some((0x181818, 0xe50914))),
        "oled-black" => (14, 9, Some((0x000000, 0xffffff))),
        "tissuepaper" => (18, 30, Some((0x111111, 0x80e5ce))),
        "vlc" => (10, 6, Some((0x202020, 0xd37918))),
        "cnx" => (12, 7, Some((0x151c26, 0x64bbff))),
        "default" => (12, 7, Some((0x202126, 0xff965c))),
        "cinema" => (8, 5, Some((0x19181a, 0xffbf71))),
        "youtube" => (16, 24, Some((0x212121, 0xff0033))),
        "cloudflare-docs" => (6, 4, Some((0x191a1d, 0xff973e))),
        "github-midnight" => (8, 6, Some((0x0d1117, 0x3fb950))),
        "valor-purple" => (16, 10, Some((0x1e192b, 0xbe9fff))),
        "cyber-crimson" => (5, 3, Some((0x201318, 0xff5369))),
        "emerald-studio" => (12, 8, Some((0x10231e, 0x55deb1))),
        _ => (12, 7, None),
    };
    let mut t = tokens.clone();
    if let Some((surface, accent)) = palette.filter(|_| !t.is_light_mode) {
        let rgb = |n: i32| Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8);
        t.card_fill = rgb(surface);
        t.accent = rgb(accent);
        t.text_primary = Color32::from_gray(250);
        t.text_secondary = rgb(0xc1c1c6);
        t.text_on_accent = if matches!(skin, "netflix" | "youtube") {
            Color32::WHITE
        } else {
            Color32::from_gray(16)
        };
    }
    let frame = egui::Frame::new()
        .inner_margin(pad)
        .corner_radius(radius)
        .fill(t.card_fill)
        .stroke(Stroke::new(1., t.text_primary.gamma_multiply(0.19)))
        .shadow(egui::Shadow {
            offset: [0, 14],
            blur: 32,
            spread: 0,
            color: Color32::from_black_alpha(51),
        });
    let modal = egui::Modal::new(egui::Id::unique("valor-star-reminder"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(width.max(1.));
            ui.spacing_mut().item_spacing = vec2(0., 0.);
            egui::ScrollArea::vertical()
                .max_height((screen.height() - 2. * pad as f32 - 26.).max(1.))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    star_content(ui, &t, skin, button_radius, compact, failed)
                })
                .inner
        });
    modal
        .inner
        .or_else(|| modal.should_close().then_some(StarAction::Later))
}

fn star_content(
    ui: &mut egui::Ui,
    t: &ShellTokens,
    skin: &str,
    radius: u8,
    compact: bool,
    failed: bool,
) -> Option<StarAction> {
    use egui::{vec2, Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind};
    let w = ui.available_width();
    let centered = skin == "tissuepaper";
    let vertical = centered || w < 245.;
    let p = ui.painter().clone();
    let mut action = None;
    let heading = p.layout(
        "Enjoying Valor?".into(),
        FontId::proportional(if compact { 18. } else { 21. }),
        t.text_primary,
        if vertical { w } else { w - 78. },
    );
    let height = if vertical {
        46. + heading.size().y
    } else {
        36_f32.max(heading.size().y)
    };
    let (header, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    let center = if vertical {
        header.center_top() + vec2(0., 18.)
    } else {
        header.left_center() + vec2(18., 0.)
    };
    let badge = Rect::from_center_size(center, vec2(36., 36.));
    if skin == "oled-black" {
        p.rect_stroke(
            badge,
            radius,
            Stroke::new(1., Color32::from_gray(85)),
            StrokeKind::Inside,
        );
    } else {
        p.rect_filled(badge, radius, t.accent.gamma_multiply(0.14));
    }
    let points = (0..10)
        .map(|i| {
            let angle = i as f32 * std::f32::consts::PI / 5.;
            center + vec2(angle.sin(), -angle.cos()) * if i % 2 == 0 { 10. } else { 5.1 }
        })
        .collect();
    p.add(egui::Shape::closed_line(points, Stroke::new(1.8, t.accent)));
    let pos = if vertical {
        header.center_bottom() - vec2(heading.size().x / 2., heading.size().y)
    } else {
        header.left_center() + vec2(46., -heading.size().y / 2.)
    };
    p.galley(pos, heading, t.text_primary);
    let x = header.right_top() + vec2(-16., 16.);
    let close = ui.interact(
        Rect::from_center_size(x, vec2(32., 32.)),
        ui.scope_id().with("close"),
        Sense::click(),
    );
    close.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close"));
    let ink = if close.hovered() || close.has_focus() {
        t.accent
    } else {
        t.text_secondary
    };
    for sign in [-1., 1.] {
        let d = vec2(5., sign * 5.);
        p.line_segment([x - d, x + d], Stroke::new(1.65, ink));
    }
    if close
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        action = Some(StarAction::Later);
    }
    if skin == "vlc" {
        ui.add_space(12.);
        p.hline(
            header.x_range(),
            header.bottom() + 12.,
            Stroke::new(1., t.divider),
        );
    }
    ui.add_space(14.);
    let message = |ui: &mut egui::Ui, text: &str, color| {
        let label = egui::Label::new(RichText::new(text).size(14.).color(color)).wrap();
        ui.add_sized(
            [w, 0.],
            label.halign(if centered {
                egui::Align::Center
            } else {
                egui::Align::Min
            }),
        );
    };
    message(
        ui,
        "A star on GitHub helps more people discover Valor.",
        t.text_secondary,
    );
    if failed {
        ui.add_space(8.);
        message(
            ui,
            "Could not open your browser. Please try again.",
            t.warning,
        );
    }
    ui.add_space(21.);
    let stack = compact || w < 284.;
    let (footer, _) =
        ui.allocate_exact_size(vec2(w, if stack { 82. } else { 36. }), Sense::hover());
    let primary_w = if skin == "netflix" { w - 116. } else { 166. };
    let start = if centered {
        (w - primary_w - 116.) / 2.
    } else {
        w - primary_w - 116.
    };
    let later = Rect::from_min_size(
        footer.min + vec2(if stack { 0. } else { start }, 0.),
        vec2(if stack { w } else { 106. }, 36.),
    );
    let open = Rect::from_min_size(
        if stack {
            footer.min + vec2(0., 46.)
        } else {
            later.right_top() + vec2(10., 0.)
        },
        vec2(if stack { w } else { primary_w }, 36.),
    );
    ui.add_space(12.);
    let (bottom, _) = ui.allocate_exact_size(vec2(w, 30.), Sense::hover());
    let never = Rect::from_center_size(bottom.center(), vec2(w.min(144.), 30.));
    for (kind, rect, label, fill, ink) in [
        (
            StarAction::Later,
            later,
            "Maybe later",
            t.text_primary.gamma_multiply(0.07),
            t.text_primary,
        ),
        (
            StarAction::Open,
            open,
            "Star on GitHub",
            t.accent,
            t.text_on_accent,
        ),
        (
            StarAction::Never,
            never,
            "Don’t ask again",
            Color32::TRANSPARENT,
            t.text_secondary,
        ),
    ] {
        let response = ui
            .interact(rect, ui.scope_id().with(label), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        p.rect_filled(rect, radius, fill);
        if response.hovered() || response.has_focus() {
            p.rect_stroke(rect, radius, Stroke::new(1., ink), StrokeKind::Inside);
        }
        let external = kind == StarAction::Open;
        let text = p.text(
            rect.center() - vec2(if external { 11. } else { 0. }, 0.),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(13.),
            ink,
        );
        if external {
            let a = text.right_center() + vec2(11., 5.);
            let b = a + vec2(10., -10.);
            let stroke = Stroke::new(1.6, ink);
            p.line_segment([a, b], stroke);
            p.add(egui::Shape::line(
                vec![b - vec2(8., 0.), b, b + vec2(0., 8.)],
                stroke,
            ));
        }
        if response.clicked() {
            action = Some(kind);
        }
    }
    action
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

        let mut t = tokens.clone();
        if let Some(v) = valor_ui::playback_dialog::vlc_theme(ctx) {
            t.card_fill = v.bg_a3;
            t.field_fill = v.bg_a1;
            t.text_primary = v.fg_1;
            t.text_secondary = v.fg_2;
            t.accent = v.accent_main;
            t.divider = v.divider_bright;
        }
        if self.star {
            let Some(action) = star_dialog(ctx, &t, &state.settings.skin_id, self.failed) else {
                return;
            };
            if action == StarAction::Open && super::open_url_in_browser(REPO).is_err() {
                self.failed = true;
                ctx.request_repaint();
                return;
            }
            self.reminder.disabled = action != StarAction::Later;
            self.reminder.after = now + MONTH;
            self.save();
            self.star = false;
            ctx.request_repaint();
            return;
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
        let mut open = false;
        let modal = egui::Modal::new(egui::Id::unique("valor-feature-idea"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 68.).clamp(180., 410.));
                ui.visuals_mut().override_text_color = Some(t.text_primary);
                ui.visuals_mut().extreme_bg_color = t.field_fill;
                ui.spacing_mut().item_spacing = egui::vec2(8., 9.);
                ui.spacing_mut().button_padding = egui::vec2(12., 8.);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("✦").size(23.).color(t.accent));
                    ui.label(RichText::new("Suggest a feature").size(20.).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui
                            .add(Button::new("×").frame(false))
                            .on_hover_text("Close")
                            .clicked();
                    });
                });
                ui.add_space(3.);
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
                if self.failed {
                    ui.colored_label(t.warning, "Could not open your browser. Please try again.");
                }
                ui.add_space(5.);
                let valid = !self.title.trim().is_empty() && !self.details.trim().is_empty();
                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true),
                    |ui| {
                        let label = "Continue to GitHub ↗";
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
                        close |= ui.add(Button::new("Cancel").fill(t.field_fill)).clicked();
                    },
                );
            });
        if open {
            let url = issue(&self.title, &self.details);
            if super::open_url_in_browser(&url).is_err() {
                self.failed = true;
                return;
            }
            self.title.clear();
            self.details.clear();
            state.notify(
                "Draft opened on GitHub",
                "Review your idea there before posting.",
            );
        }
        if close || open || modal.should_close() {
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
            state.settings.skin_id = skin.into();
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

#[test]
fn star_actions_fit_and_dispatch() {
    use egui::{vec2, Event, Pos2, Rect};
    for (skin, width) in [
        ("netflix", 960.),
        ("vlc", 800.),
        ("oled-black", 720.),
        ("tissuepaper", 660.),
        ("netflix", 360.),
        ("tissuepaper", 320.),
        ("cnx", 280.),
    ] {
        let ctx = Context::default();
        valor_ui::cnx_theme::install_cnx_fonts(&ctx);
        let tokens = ShellTokens::from_skin_id(skin);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(width, 540.));
        let mut time = 0.;
        let mut frame = |events| {
            let mut action = None;
            time += 0.1;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    action = star_dialog(ui.ctx(), &tokens, skin, false);
                },
            );
            out.textures_delta.clear();
            (action, out.shapes)
        };
        frame(vec![]);
        frame(vec![]);
        let (_, shapes) = frame(vec![]);
        let bounds = |label: &str| {
            shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(text) if text.galley.text() == label => {
                        let rect = text.galley.rect.translate(text.pos.to_vec2());
                        assert!(
                            screen.intersect(s.clip_rect).expand(1.).contains_rect(rect),
                            "{skin} {width}: {label} {rect:?} {:?}",
                            s.clip_rect
                        );
                        Some(rect)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{skin} {width}: missing {label}"))
        };
        let title = bounds("Enjoying Valor?");
        let body = bounds("A star on GitHub helps more people discover Valor.");
        let later = bounds("Maybe later");
        let open = bounds("Star on GitHub");
        let never = bounds("Don’t ask again");
        assert!(
            title.bottom() < body.top()
                && body.bottom() < later.top()
                && open.bottom() < never.top()
        );
        if width <= 450. {
            assert!(later.bottom() < open.top());
        } else {
            assert!(later.right() < open.left() && (open.center().y - later.center().y).abs() < 1.);
        }
        if skin == "tissuepaper" {
            assert!((title.center().x - screen.center().x).abs() < 2.);
        }
        let card = shapes
            .iter()
            .flat_map(|s| match &s.shape {
                egui::Shape::Vec(parts) => parts.as_slice(),
                shape => std::slice::from_ref(shape),
            })
            .find_map(|shape| match shape {
                egui::Shape::Rect(r)
                    if r.stroke.width > 0.
                        && (r.rect.width() - (width - 24.).min(386.)).abs() < 1.
                        && r.rect.contains_rect(body) =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing card for {skin} {width}"));
        assert!(
            (card.center() - screen.center()).length() < 2.,
            "{skin} {width} {card:?}"
        );
        let inset = if width <= 450. { 17. } else { 25. };
        let close = card.right_top() + vec2(-inset - 16., inset + 16.);
        for (pos, expected) in [
            (close, StarAction::Later),
            (later.center(), StarAction::Later),
            (open.center(), StarAction::Open),
            (never.center(), StarAction::Never),
        ] {
            let click = |pressed| {
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]
            };
            frame(click(true));
            assert_eq!(frame(click(false)).0, Some(expected), "{skin} {width}");
        }
    }
}
