use super::{identify, queue_sources, BrowserHandoff};
use egui::{vec2, Align, Button, Context, Label, Layout, RichText, Stroke, TextureId};
use valor_ui::{
    cnx_theme::{font_outfit_regular as regular, font_outfit_semibold as bold},
    shell_tokens::{radii, spacing::*},
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Choice {
    Wait,
    Queue,
    Play,
    Cancel,
}

fn display_text(value: &str) -> Option<&str> {
    let text = value.trim();
    (!text.is_empty() && !text.contains("://") && !text.chars().any(char::is_control))
        .then_some(text)
}

pub(super) fn show(
    ctx: &Context,
    skin: &str,
    link: &str,
    incoming: &BrowserHandoff,
    poster: Option<TextureId>,
) -> Choice {
    let (t, frame) = queue_sources::queue_style(skin);
    let url = url::Url::parse(link).ok();
    let source = match url.as_ref().and_then(url::Url::host_str) {
        Some("drive.usercontent.google.com" | "drive.google.com") => "Google Drive",
        Some(host) => host,
        None => "Browser",
    };
    let filename = incoming.filename.as_deref().and_then(display_text);
    let parsed = filename.map(identify);
    let title = incoming
        .title
        .as_deref()
        .and_then(display_text)
        .filter(|name| Some(*name) != filename)
        .or_else(|| parsed.as_ref().and_then(|p| display_text(&p.title)))
        .or(filename)
        .unwrap_or("New media");
    let mut details = Vec::new();
    if let Some(p) = &parsed {
        if let Some(season) = p.season {
            details.push(format!("Season {season}"));
        } else if let Some(year) = p.year {
            details.push(year.to_string());
        }
        if let Some(episode) = p.episode {
            details.push(format!("Episode {episode}"));
        }
        if let Some(resolution) = &p.resolution {
            details.push(resolution.clone());
        }
    }
    if filename.is_some_and(|name| name.to_ascii_lowercase().ends_with(".zip")) {
        details.push("ZIP archive".into());
    }
    let width = (ctx.content_rect().width() - 64.).clamp(192., 460.);
    let mut choice = Choice::Wait;
    let modal = egui::Modal::new(egui::Id::unique("browser-handoff-choice"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = vec2(PAD_16, PAD_4);
            ui.horizontal(|ui| {
                if width >= 352. {
                    if let Some(id) = poster {
                        ui.add(
                            egui::Image::new((id, vec2(64., 96.))).corner_radius(radii::CONTROLS),
                        );
                    } else {
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(64., 64.), egui::Sense::hover());
                        ui.painter()
                            .rect_filled(rect, radii::CONTROLS, t.field_fill);
                        valor_ui::icons::paint_asset(
                            ui.painter(),
                            rect.shrink(PAD_16),
                            "film-strip",
                            t.accent,
                        );
                    }
                }
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        Label::new(
                            RichText::new(format!("From your browser · {source}"))
                                .font(regular(14.))
                                .color(t.text_secondary),
                        )
                        .truncate(),
                    )
                    .on_hover_text(source);
                    let heading = ui.add(
                        Label::new(RichText::new(title).font(bold(24.)).color(t.text_primary))
                            .truncate(),
                    );
                    heading.on_hover_text(filename.unwrap_or(title));
                    if !details.is_empty() {
                        ui.add(
                            Label::new(
                                RichText::new(details.join(" · "))
                                    .font(regular(15.))
                                    .color(t.text_secondary),
                            )
                            .wrap(),
                        );
                    }
                });
            });
            ui.add_space(PAD_16);
            ui.visuals_mut().widgets.noninteractive.bg_stroke = Stroke::new(1., t.divider);
            ui.separator();
            ui.add_space(PAD_12);
            let stacked = width < 352.;
            let layout = if stacked {
                Layout::top_down(Align::Center)
            } else {
                Layout::right_to_left(Align::Center)
            };
            ui.allocate_ui_with_layout(vec2(width, 40.), layout, |ui| {
                ui.spacing_mut().item_spacing = vec2(PAD_12, PAD_8);
                for (action, label, size) in [
                    (Choice::Queue, "Add to queue", 132.),
                    (Choice::Play, "Play now", 104.),
                    (Choice::Cancel, "Cancel", 76.),
                ] {
                    let color = if action == Choice::Queue {
                        t.text_on_accent
                    } else {
                        t.text_primary
                    };
                    let button = Button::new(RichText::new(label).font(bold(15.)).color(color))
                        .corner_radius(radii::CONTROLS)
                        .min_size(vec2(if stacked { width } else { size }, 40.));
                    let button = match action {
                        Choice::Queue => button.fill(t.accent),
                        Choice::Play => button
                            .fill(t.field_fill)
                            .stroke(Stroke::new(1., t.divider_strong)),
                        _ => button.frame_when_inactive(false),
                    };
                    if ui.add(button).clicked() {
                        choice = action;
                    }
                }
            });
        });
    if modal.should_close() {
        Choice::Cancel
    } else {
        choice
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, RawInput, Rect, Shape};

    #[test]
    fn browser_handoff_choice_themes_and_actions() {
        for (skin, width) in [
            ("netflix", 1024.),
            ("oled-black", 1024.),
            ("oled-black", 360.),
        ] {
            let ctx = Context::default();
            valor_ui::cnx_theme::install_cnx_fonts(&ctx);
            let incoming = BrowserHandoff {
                filename: Some(
                    "The.Twin.S01.2160p.NF.WEB-DL.MULTi.DDP5.1.Atmos.H.265-4kHdHub.Com.zip".into(),
                ),
                tmdb_id: None,
                title: None,
                media_type: None,
            };
            let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 600.));
            let mut time = 0.;
            let mut render = |events| {
                time += 0.5;
                let mut result = Choice::Wait;
                let mut out = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(screen),
                        time: Some(time),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        result = show(
                            ui.ctx(),
                            skin,
                            "https://drive.usercontent.google.com/download?token=private",
                            &incoming,
                            None,
                        );
                    },
                );
                out.textures_delta.clear();
                (result, out.shapes)
            };
            render(vec![]);
            let (initial, shapes) = render(vec![]);
            assert_eq!(initial, Choice::Wait);
            let mut labels = std::collections::HashMap::new();
            for shape in &shapes {
                if let Shape::Text(text) = &shape.shape {
                    let value = text.galley.text();
                    assert!(!value.contains("private"));
                    labels.insert(value, text.pos + text.galley.size() / 2.);
                }
            }
            assert!(labels.contains_key("The Twin"));
            assert!(labels.contains_key("From your browser · Google Drive"));
            assert!(labels
                .keys()
                .any(|s| s.contains("Season 1") && s.contains("ZIP archive")));
            let primary = labels["Add to queue"];
            let accent = if skin == "netflix" {
                valor_ui::history::row::ACCENT
            } else {
                crate::shell_app::ShellTokens::from_skin_id(skin).accent
            };
            assert!(shapes.iter().any(
                |s| matches!(&s.shape,Shape::Rect(r) if r.rect.contains(primary) && r.fill==accent)
            ));
            let panel = ctx
                .memory(|m| m.area_rect(egui::Id::unique("browser-handoff-choice")))
                .unwrap();
            assert!(screen.contains_rect(panel));
            assert!(panel.height() < if width < 420. { 380. } else { 280. });
            for (name, expected) in [
                ("Play now", Choice::Play),
                ("Add to queue", Choice::Queue),
                ("Cancel", Choice::Cancel),
            ] {
                let pos = labels[name];
                assert!(panel.contains(pos));
                for pressed in [true, false] {
                    let actual = render(vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ])
                    .0;
                    if !pressed {
                        assert_eq!(actual, expected);
                    }
                }
            }
        }
    }
}
