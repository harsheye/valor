use super::{identify, item, remote_zip, stream_ui, HashMap, PlaybackPosition};
use egui::{vec2, Align2, Color32, FontId, Rect, Sense, Stroke, Ui};
use valor_ui::ui_helpers::truncate_text_exact;

const HEIGHT: f32 = 64.;
const ROSE: Color32 = Color32::from_rgb(255, 100, 108);

#[derive(Default)]
pub(super) struct Action {
    pub close: bool,
    pub add_part: bool,
    pub pick: Option<usize>,
}

pub(super) fn show(
    ui: &mut Ui,
    entries: &[remote_zip::Entry],
    positions: &HashMap<String, PlaybackPosition>,
    remember: &mut bool,
) -> Action {
    let title = entries
        .first()
        .map(|e| identify(&e.name).title)
        .unwrap_or_default();
    let parts = entries.iter().map(|e| e.part + 1).max().unwrap_or_default();
    let mut action = heading(ui, &title, entries.len(), parts);
    let screen = ui.ctx().content_rect();
    let reserved = if *remember { 272. } else { 224. };
    ui.spacing_mut().item_spacing.y = 6.;
    egui::ScrollArea::vertical()
        .id_salt(("zip_videos", &title))
        .min_scrolled_height(HEIGHT)
        .max_height((screen.height() - reserved).clamp(HEIGHT, 484.))
        .show_rows(ui, HEIGHT, entries.len(), |ui, range| {
            for i in range {
                let e = &entries[i];
                let info = identify(&e.name);
                let label = match info.episode {
                    Some(n) => format!("Season {}  ·  Episode {n:02}", info.season.unwrap_or(1)),
                    None if info.title.is_empty() => e.name.clone(),
                    None => info.title,
                };
                let mut detail = format!("Part {}   ·   {:.2} GB", e.part + 1, e.size as f64 / 1e9);
                if let Some(res) = info.resolution.filter(|s| !s.is_empty()) {
                    detail.push_str(&format!("   ·   {res}"));
                }
                let progress = positions.get(&item(&e.name, e.size, String::new()).fingerprint);
                let response = row(ui, &label, &detail, e.supported, progress);
                if response.on_hover_text(&e.name).clicked() && e.supported {
                    action.pick = Some(i);
                }
            }
        });
    ui.add_space(4.);
    ui.separator();
    ui.visuals_mut().selection.bg_fill = stream_ui::RED;
    ui.checkbox(remember, "Remember links on this device");
    if *remember {
        ui.weak("Links and access tokens are saved in the local database.");
    }
    action
}

fn heading(ui: &mut Ui, title: &str, count: usize, parts: usize) -> Action {
    ui.set_width(stream_ui::width(ui.ctx(), 580.));
    let close = stream_ui::header(
        ui,
        if title.is_empty() {
            "Choose a video"
        } else {
            title
        },
        false,
    );
    let summary = format!(
        "{count} video{}  ·  {parts} ZIP part{}",
        if count == 1 { "" } else { "s" },
        if parts == 1 { "" } else { "s" }
    );
    let add_part = ui
        .horizontal(|ui| {
            ui.label(
                egui::RichText::new(summary)
                    .size(13.)
                    .color(stream_ui::SECONDARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(stream_ui::button("+ Add part", false, 96.))
                    .clicked()
            })
            .inner
        })
        .inner;
    Action {
        close,
        add_part,
        pick: None,
    }
}

fn row(
    ui: &mut Ui,
    label: &str,
    detail: &str,
    supported: bool,
    progress: Option<&PlaybackPosition>,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width() - 8., HEIGHT),
        if supported {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let active = supported && (response.hovered() || response.has_focus());
    let watched = supported && progress.is_some_and(|p| p.completed);
    let resume = progress.filter(|p| supported && !watched && p.position_secs > 0.);
    let compact = rect.width() < 390.;
    let status = if let Some(p) = resume {
        let secs = p.position_secs as u64;
        format!("Resume at {}:{:02}", secs / 60, secs % 60)
    } else if watched {
        "Watched".to_owned()
    } else {
        String::new()
    };
    let paint = ui.painter_at(rect);
    let gray = Color32::from_gray;
    let white = Color32::WHITE;
    let bg = if active {
        gray(55)
    } else if resume.is_some() {
        Color32::from_rgb(48, 32, 35)
    } else if supported {
        gray(34)
    } else {
        gray(29)
    };
    paint.rect_filled(rect, 10, bg);
    if active {
        paint.rect_stroke(
            rect,
            10,
            Stroke::new(1., if response.has_focus() { ROSE } else { gray(86) }),
            egui::StrokeKind::Inside,
        );
    }
    let center = rect.left_center() + vec2(29., 0.);
    let highlight = active || resume.is_some();
    paint.circle_filled(
        center,
        17.,
        if highlight { stream_ui::RED } else { gray(51) },
    );
    if supported {
        paint.add(egui::Shape::convex_polygon(
            vec![
                center + vec2(-3.5, -6.),
                center + vec2(-3.5, 6.),
                center + vec2(6., 0.),
            ],
            white,
            Stroke::NONE,
        ));
    } else {
        paint.line_segment(
            [center - vec2(5., 0.), center + vec2(5., 0.)],
            Stroke::new(2., gray(165)),
        );
    }
    let mut width = rect.width() - 72.;
    let ink = if watched {
        Color32::from_rgb(145, 215, 182)
    } else {
        ROSE
    };
    if !compact && !status.is_empty() {
        let bounds = paint.text(
            rect.right_center() - vec2(16., 0.),
            Align2::RIGHT_CENTER,
            &status,
            FontId::proportional(13.),
            ink,
        );
        width -= bounds.width() + 12.;
    }
    let line = |offset, text: &str, size, color| {
        let font = FontId::proportional(size);
        let text = truncate_text_exact(&paint, text, font.clone(), width);
        paint.text(
            rect.left_center() + vec2(56., offset),
            Align2::LEFT_CENTER,
            text,
            font,
            color,
        );
    };
    line(
        if compact && !status.is_empty() {
            -18.
        } else {
            -10.
        },
        label,
        if compact { 14. } else { 16. },
        if supported { white } else { gray(165) },
    );
    let detail = if supported {
        detail
    } else {
        "Unsupported compression or encryption"
    };
    if compact && !status.is_empty() {
        line(0., detail, 12., stream_ui::SECONDARY);
        line(16., &status, 12., ink);
    } else {
        line(10., detail, 12., stream_ui::SECONDARY);
    }
    if let Some(p) = resume.filter(|p| p.duration_secs > 0.) {
        let start = rect.left_bottom() + vec2(56., -5.);
        let track = Rect::from_min_size(start, vec2(rect.width() - 72., 2.));
        paint.rect_filled(track, 1, gray(78));
        let fraction = (p.position_secs / p.duration_secs).clamp(0., 1.) as f32;
        paint.rect_filled(
            Rect::from_min_size(start, vec2(track.width() * fraction, 2.)),
            1,
            ROSE,
        );
    }
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            supported,
            format!("{label} {detail} {status}"),
        )
    });
    if supported {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

#[test]
fn zip_status_and_controls_fit_compact_and_desktop_windows() {
    for width in [360., 960.] {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 400.));
        for frame in 0..4 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(frame as f64 * 0.25),
                    ..Default::default()
                },
                |ui| {
                    stream_ui::dialog(egui::Id::unique("zip_test")).show(ui.ctx(), |ui| {
                        heading(ui, "Our Sticky Love", 12, 2);
                        for completed in [false, true] {
                            let position = PlaybackPosition {
                                fingerprint: String::new(),
                                position_secs: 2146.,
                                duration_secs: 3600.,
                                completed,
                                updated_at: chrono::Utc::now(),
                            };
                            row(
                                ui,
                                "Season 1  ·  Episode 02",
                                "Part 1   ·   7.61 GB   ·   2160P",
                                true,
                                Some(&position),
                            );
                        }
                    });
                },
            );
            output.textures_delta.clear();
            if frame == 3 {
                for expected in [
                    "Our Sticky Love",
                    "+ Add part",
                    "Resume at 35:46",
                    "Watched",
                    "Part 1   ·   7.61 GB   ·   2160P",
                ] {
                    assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()==expected && screen.intersect(s.clip_rect).contains_rect(Rect::from_min_size(t.pos,t.galley.size())))), "{expected} at {width}");
                }
            }
        }
    }
}
