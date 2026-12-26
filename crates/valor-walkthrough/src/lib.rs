//! A keyboard-accessible, replayable guided tour for egui.
use egui::*;

#[derive(Default, Clone, Debug)]
pub struct Tour(Option<usize>);

pub struct Step<'a> {
    pub title: &'a str,
    pub body: &'a str,
    pub icon: &'static str,
}
pub enum Outcome {
    Skip,
    Finish,
}

impl Tour {
    pub fn start(&mut self) {
        self.0 = Some(0);
    }
    pub fn active(&self) -> bool {
        self.0.is_some()
    }

    #[expect(clippy::too_many_arguments, reason = "Preserve the public renderer signature for existing callers.")]
    pub fn show(
        &mut self,
        ctx: &Context,
        steps: &[Step],
        accent: Color32,
        on_accent: Color32,
        finish: &str,
        controls: impl FnOnce(&mut Ui, usize),
        icon: impl FnOnce(&Painter, Rect, &'static str),
    ) -> Option<Outcome> {
        let index = self.0?;
        let step = steps.get(index)?;
        let mut result = None;
        let last = index + 1 == steps.len();
        let modal = Modal::new(Id::unique("guided_tour"))
            .frame(
                Frame::new()
                    .fill(Color32::from_rgb(26, 24, 29))
                    .stroke(Stroke::new(1., Color32::from_white_alpha(30)))
                    .corner_radius(20)
                    .inner_margin(24),
            )
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 80.).clamp(200., 408.));
                ui.visuals_mut().override_text_color = Some(Color32::WHITE);
                ui.spacing_mut().item_spacing = vec2(10., 12.);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(46.), Sense::hover());
                    ui.painter().circle_filled(r.center(), 23., accent);
                    icon(ui.painter(), r.shrink(11.), step.icon);
                    ui.label(
                        RichText::new(format!("Quick tour   ·   {} of {}", index + 1, steps.len()))
                            .size(13.)
                            .color(Color32::LIGHT_GRAY),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(Button::new("Skip").frame(false)).clicked() {
                            result = Some(Outcome::Skip);
                        }
                    });
                });
                ui.label(RichText::new(step.title).size(24.).strong());
                ui.label(
                    RichText::new(step.body)
                        .size(15.)
                        .color(Color32::from_gray(215)),
                );
                controls(ui,index);
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    if index > 0
                        && ui
                            .add(
                                Button::new("Back")
                                    .fill(Color32::from_gray(48))
                                    .corner_radius(18)
                                    .min_size(vec2(76., 36.)),
                            )
                            .clicked()
                    {
                        self.0 = Some(index - 1);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let next = Button::new(
                            RichText::new(if last { finish } else { "Next" })
                                .color(on_accent)
                                .strong(),
                        )
                        .min_size(vec2(120., 36.))
                        .corner_radius(18)
                        .fill(accent)
                        .stroke(Stroke::NONE);
                        if ui.add(next).clicked() {
                            if last {
                                result = Some(Outcome::Finish);
                            } else {
                                self.0 = Some(index + 1);
                            }
                        }
                    });
                });
            });
        if modal.should_close() && result.is_none() {
            result = Some(Outcome::Skip);
        }
        if result.is_some() {
            self.0 = None;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigate_skip_and_restart() {
        let ctx = Context::default();
        let mut tour = Tour::default();
        let steps = ["Welcome", "Library"].map(|title| Step {
            title,
            body: "Guide",
            icon: "folder",
        });
        tour.start();
        for (label, expected) in [
            ("Next", Some(1)),
            ("Back", Some(0)),
            ("Skip", None),
            ("Next", Some(1)),
            ("Add folder", None),
        ] {
            if !tour.active() {
                tour.start();
            }
            let mut pos = Pos2::ZERO;
            let mut outcome = None;
            for frame in 0..5 {
                let mut events = vec![];
                if frame >= 3 {
                    events.push(Event::PointerMoved(pos));
                    events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: frame == 3,
                        modifiers: Modifiers::NONE,
                    });
                }
                let mut out = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 600.))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        if let Some(value) = tour.show(
                            ui.ctx(),
                            &steps,
                            Color32::RED,
                            Color32::WHITE,
                            "Add folder",
                            |_, _| {},
                            |_, _, _| {},
                        ) {
                            outcome = Some(value);
                        }
                    },
                );
                out.textures_delta.clear();
                if frame == 2 {
                    pos = out
                        .shapes
                        .iter()
                        .find_map(|shape| match &shape.shape {
                            Shape::Text(t) if t.galley.text() == label => {
                                Some(t.pos + t.galley.size() * 0.5)
                            }
                            _ => None,
                        })
                        .expect("tour button");
                }
            }
            assert_eq!(tour.0, expected, "{label}");
            if label == "Skip" {
                assert!(matches!(outcome, Some(Outcome::Skip)));
            }
            if label == "Add folder" {
                assert!(matches!(outcome, Some(Outcome::Finish)));
            }
        }
    }
}
