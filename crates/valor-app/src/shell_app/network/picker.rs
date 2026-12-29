use super::*;
use egui::{pos2, vec2, Align2, FontId, RichText, Sense, Stroke};
use valor_ui::{
    media_stats::{MediaSourceOption, SourceProbeState},
    settings_components::{action_button, toggle, ButtonVariant},
};

#[derive(Default)]
pub(super) struct View {
    pub selected: usize,
    pub initialized: bool,
    pub remember: bool,
    pub added: Vec<usize>,
    sort: Option<bool>,
    input: Option<String>,
    error: bool,
}

#[derive(PartialEq, Debug)]
pub(super) enum Action {
    Wait,
    Confirm,
    Close,
    Test,
}

fn hash(raw: &str) -> String {
    hex::encode(ring::digest::digest(&ring::digest::SHA256, raw.as_bytes()))
}

pub(super) fn identity(o: &MediaSourceOption) -> String {
    hash(if o.url_or_path.contains("/valor-zip/") {
        &o.fingerprint
    } else {
        &o.url_or_path
    })
}

fn host(o: &MediaSourceOption, net: &Network) -> String {
    if o.is_local {
        return "Local file".into();
    }
    if o.url_or_path.contains("/valor-zip/") {
        if let Some(link) = net.saved.get(&o.fingerprint).and_then(|s| s.lines().next()) {
            return valor_ui::media_stats::inspect_url(link).host;
        }
        return "Archive".into();
    }
    if o.url_or_path.contains("/valor-torrent/") {
        return "Torrent".into();
    }
    o.host.clone()
}

impl SourcePicker {
    pub(super) fn preference_key(&self) -> String {
        let key = if self.canonical_key.is_empty() {
            let mut ids: Vec<_> = self.options.iter().map(identity).collect();
            ids.sort();
            ids.join("/")
        } else {
            self.canonical_key.clone()
        };
        format!("preferred_source_{}", hash(&key))
    }

    pub(super) fn probe(&mut self, net: &Network) {
        let (tx, rx) = mpsc::channel();
        for (idx, opt) in self.options.iter_mut().enumerate() {
            if opt.is_local {
                continue;
            }
            let probe_url = if opt.url_or_path.contains("/valor-zip/") {
                net.saved
                    .get(&opt.fingerprint)
                    .map(|s| {
                        s.as_ref()
                            .split_whitespace()
                            .next()
                            .unwrap_or_default()
                            .to_owned()
                    })
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| opt.url_or_path.clone())
            } else {
                opt.url_or_path.clone()
            };
            if !probe_url.starts_with("http://") && !probe_url.starts_with("https://") {
                continue;
            }
            opt.probe_state = valor_ui::media_stats::SourceProbeState::Checking;
            let tx = tx.clone();
            std::thread::spawn(move || {
                let res = probe_source_speed(&probe_url);
                let _ = tx.send((idx, res));
            });
        }
        drop(tx);
        self.probe_rx = Some(rx);
    }

    fn add_link(&mut self, raw: &str) {
        let Ok(url) = clipboard::pasted_link(raw) else {
            self.view.error = true;
            return;
        };
        if !clipboard::browser_target(&url) || url.contains('\n') {
            self.view.error = true;
            return;
        }
        self.view.selected = if let Some(i) = self.options.iter().position(|o| o.url_or_path == url)
        {
            i
        } else {
            let index = self.options.len();
            self.options.extend(direct::picker(vec![url]).options);
            self.view.added.push(index);
            index
        };
        self.view.error = false;
        self.view.input = None;
    }

    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        t: &ShellTokens,
        net: &Network,
        last: Option<usize>,
    ) -> Action {
        let mut action = Action::Wait;
        let screen = ctx.content_rect();
        let modal = egui::Modal::new(egui::Id::unique("source_picker_modal"))
            .backdrop_color(egui::Color32::from_black_alpha(156))
            .frame(
                egui::Frame::new()
                    .fill(t.content_surface)
                    .stroke(Stroke::new(1., t.card_border))
                    .inner_margin(22)
                    .corner_radius(14),
            )
            .show(ctx, |ui| {
                let w = (screen.width() - 82.).clamp(270., 850.);
                ui.set_width(w);
                ui.spacing_mut().item_spacing = vec2(10., 10.);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Choose source")
                            .size(25.)
                            .strong()
                            .color(t.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("×").size(24.).color(t.text_primary),
                                )
                                .frame(false),
                            )
                            .on_hover_text("Close")
                            .clicked()
                        {
                            action = Action::Close;
                        }
                    });
                });
                let secs = self.resume_secs as u64;
                let subtitle = if secs > 0 {
                    format!(
                        "{}   ·   Resume at {}:{:02}",
                        self.title,
                        secs / 60,
                        secs % 60
                    )
                } else {
                    self.title.clone()
                };
                ui.add(
                    egui::Label::new(RichText::new(subtitle).size(15.).color(t.text_secondary))
                        .truncate(),
                );
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_enabled_ui(self.probe_rx.is_none(), |ui| {
                            if action_button(
                            ui,
                            if self.probe_rx.is_some() {
                                "Testing…"
                            } else {
                                "Test all"
                            },
                            ButtonVariant::Default,
                            t,
                        )
                        .on_hover_text(
                            "Estimate speed and latency with a 128 KiB request per remote source",
                        )
                        .clicked()
                        {
                            action = Action::Test;
                        }
                        });
                        if action_button(ui, "+ Add link", ButtonVariant::Default, t).clicked() {
                            self.view.input = Some(String::new());
                            self.view.error = false;
                        }
                    });
                });
                if let Some(mut input) = self.view.input.take() {
                    let mut add = false;
                    let mut close = false;
                    ui.horizontal(|ui| {
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut input)
                                .password(true)
                                .hint_text("Paste a media link")
                                .desired_width((w - 145.).max(80.))
                                .margin(egui::Margin::symmetric(8, 9)),
                        );
                        add = action_button(ui, "Add", ButtonVariant::Default, t).clicked()
                            || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                        close = ui.button("×").clicked();
                    });
                    if !close {
                        self.view.input = Some(input.clone());
                        if add {
                            self.add_link(&input);
                        }
                    }
                    if self.view.error {
                        ui.colored_label(t.warning, "Enter one complete HTTP or HTTPS link.");
                    }
                }
                let compact = w < 575.;
                let xs = if compact {
                    [40., 0., w * 0.69, 0., 0.]
                } else {
                    [44., w * 0.40, w * 0.55, w * 0.725, w * 0.865]
                };
                let (head, _) = ui.allocate_exact_size(vec2(w, 22.), Sense::hover());
                let font = FontId::proportional(13.);
                for (j, label) in [
                    "Source",
                    "Quality",
                    match self.view.sort {
                        Some(true) => "Speed ↓",
                        Some(false) => "Speed ↑",
                        None => "Speed ↕",
                    },
                    "Latency",
                    "Size",
                ]
                .iter()
                .enumerate()
                {
                    if xs[j] == 0. {
                        continue;
                    }
                    let rect = ui.painter().text(
                        pos2(head.left() + xs[j], head.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        font.clone(),
                        t.text_secondary,
                    );
                    if j == 2
                        && ui
                            .interact(
                                rect.expand(4.),
                                ui.scope_id().with("sort_speed"),
                                Sense::click(),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                    {
                        self.view.sort = Some(!self.view.sort.unwrap_or(false));
                    }
                }
                let mut order: Vec<_> = (0..self.options.len()).collect();
                if let Some(desc) = self.view.sort {
                    order.sort_by_key(|&i| {
                        let speed = self.options[i].speed_kbps;
                        (
                            speed.is_none(),
                            speed.map(|v| if desc { u32::MAX - v } else { v }),
                        )
                    });
                }
                let best = self
                    .options
                    .iter()
                    .filter_map(|o| o.speed_kbps)
                    .max()
                    .unwrap_or(1)
                    .max(1);
                egui::ScrollArea::vertical()
                    .max_height(
                        (screen.height()
                            - if self.view.input.is_some() {
                                365.
                            } else {
                                310.
                            })
                        .clamp(70., 370.),
                    )
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        for i in order {
                            let opt = &self.options[i];
                            let (r, resp) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 66.),
                                Sense::click(),
                            );
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            if resp.clicked() {
                                self.view.selected = i;
                            }
                            let selected = self.view.selected == i;
                            let p = ui.painter_at(r);
                            if selected || resp.hovered() {
                                p.rect_filled(
                                    r.shrink(1.),
                                    7,
                                    if selected {
                                        t.pressed_fill
                                    } else {
                                        t.hover_fill
                                    },
                                );
                            }
                            let c = pos2(r.left() + 21., r.center().y);
                            p.circle_stroke(
                                c,
                                8.,
                                Stroke::new(
                                    1.6,
                                    if selected { t.accent } else { t.text_secondary },
                                ),
                            );
                            if selected {
                                p.circle_filled(c, 4., t.accent);
                            }
                            let text = |j: usize, dy: f32, label: &str, font: FontId, color| {
                                let right = xs
                                    .iter()
                                    .skip(j + 1)
                                    .find(|&&v| v > 0.)
                                    .copied()
                                    .unwrap_or(r.width());
                                let short = valor_ui::ui_helpers::truncate_text_exact(
                                    &p,
                                    label,
                                    font.clone(),
                                    (right - xs[j] - 10.).max(12.),
                                );
                                p.text(
                                    pos2(r.left() + xs[j], r.center().y + dy),
                                    Align2::LEFT_CENTER,
                                    short,
                                    font,
                                    color,
                                );
                            };
                            let label = host(opt, net);
                            text(0, -10., &label, FontId::proportional(15.), t.text_primary);
                            let mut note = if self.view.added.contains(&i)
                                || matches!(self.intent, PickerIntent::Inspect)
                                || i == 0 && matches!(self.intent, PickerIntent::PlayDirect(_))
                            {
                                "Just pasted"
                            } else if opt.is_local {
                                "On this device"
                            } else {
                                "Saved"
                            }
                            .to_owned();
                            if last == Some(i) {
                                note.push_str(" · Last used");
                            }
                            if self.options.iter().filter(|o| o.host == opt.host).count() > 1 {
                                note.push_str(&format!(" · Link {}", i + 1));
                            }
                            let latency =
                                opt.latency_ms.map_or("—".into(), |ms| format!("{ms} ms"));
                            let size = valor_ui::media_stats::fmt_bytes(opt.size_bytes);
                            if compact {
                                note.push_str(&format!(" · {} · {latency} · {size}", opt.quality));
                            }
                            text(0, 12., &note, FontId::proportional(12.), t.text_secondary);
                            if !compact {
                                for (j, label) in [(1, &opt.quality), (3, &latency), (4, &size)] {
                                    text(j, 0., label, font.clone(), t.text_primary);
                                }
                            }
                            match &opt.probe_state {
                                SourceProbeState::Checking => {
                                    text(2, 0., "Testing…", font.clone(), t.text_secondary)
                                }
                                SourceProbeState::Failed(reason) => {
                                    text(2, 0., reason, font.clone(), t.warning)
                                }
                                _ => {
                                    if let Some(speed) = opt.speed_kbps {
                                        text(
                                            2,
                                            -6.,
                                            &format!("{:.2} MB/s", speed as f64 / 8000.),
                                            font.clone(),
                                            t.text_primary,
                                        );
                                        let bar = egui::Rect::from_min_size(
                                            pos2(r.left() + xs[2], r.center().y + 9.),
                                            vec2((w * 0.13).min(96.), 4.),
                                        );
                                        p.rect_filled(bar, 2, t.divider_strong);
                                        let fraction = speed as f32 / best as f32;
                                        p.rect_filled(
                                            egui::Rect::from_min_size(
                                                bar.min,
                                                vec2(bar.width() * fraction, 4.),
                                            ),
                                            2,
                                            if fraction >= 0.6 {
                                                t.success
                                            } else {
                                                t.warning
                                            },
                                        );
                                    } else {
                                        text(2, 0., "—", font.clone(), t.text_secondary)
                                    }
                                }
                            }
                            p.hline(r.x_range(), r.bottom(), Stroke::new(1., t.divider));
                        }
                    });
                let selected = host(&self.options[self.view.selected], net);
                let verb = if matches!(self.intent, PickerIntent::Inspect)
                    || self.view.added.contains(&self.view.selected)
                {
                    "Continue"
                } else if secs > 0 {
                    "Resume"
                } else {
                    "Play"
                };
                let destination = selected.split('.').next().unwrap_or("");
                let name = if let Some(n) = destination
                    .strip_prefix("cdn")
                    .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
                {
                    format!("CDN {n}")
                } else {
                    destination.to_owned()
                };
                let button = if !name.is_empty() && name.len() < 17 && verb != "Continue" {
                    format!("▶  {verb} on {name}")
                } else {
                    format!("▶  {verb}")
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Remember this source").color(t.text_primary));
                    toggle(
                        ui,
                        ui.scope_id().with("remember_source"),
                        &mut self.view.remember,
                        "Remember this source",
                        t,
                    );
                    if w > 510. {
                        ui.add_space((ui.available_width() - 225.).max(0.));
                    }
                    if action_button(ui, &button, ButtonVariant::Primary, t)
                        .on_hover_text(selected)
                        .clicked()
                    {
                        action = Action::Confirm;
                    }
                });
            });
        if modal.should_close() {
            Action::Close
        } else {
            action
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selecting_a_row_waits_for_confirmation_and_preserves_host() {
        let mut picker = direct::picker(vec![
            "https://cdn35.example/movie".into(),
            "https://second.example/movie".into(),
        ]);
        picker.intent = PickerIntent::Library;
        picker.resume_secs = 125.;
        let ctx = egui::Context::default();
        valor_ui::cnx_theme::install_cnx_fonts(&ctx);
        let t = ShellTokens::from_skin_id("netflix");
        let net = Network::default();
        let mut frame = |events| {
            let mut action = Action::Wait;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(1100., 780.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let event = picker.show(ui.ctx(), &t, &net, None);
                    if event != Action::Wait {
                        action = event;
                    }
                },
            );
            out.textures_delta.clear();
            let labels = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => {
                        Some((t.galley.text().to_string(), t.pos + t.galley.size() * 0.5))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            (action, labels)
        };
        let _ = frame(vec![]);
        let _ = frame(vec![]);
        for (label, expected) in [
            ("second.example", Action::Wait),
            ("Resume on second", Action::Confirm),
        ] {
            let (_, labels) = frame(vec![]);
            let pos = labels
                .iter()
                .find(|(s, _)| s.contains(label))
                .unwrap_or_else(|| panic!("{labels:?}"))
                .1;
            for pressed in [true, false] {
                let (action, _) = frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]);
                if !pressed {
                    assert_eq!(action, expected);
                }
            }
        }
        assert_eq!(picker.view.selected, 1);
        let id = identity(&picker.options[1]);
        let key = picker.preference_key();
        picker.options.reverse();
        assert_eq!(key, picker.preference_key());
        assert_eq!(id, identity(&picker.options[0]));
    }
}
