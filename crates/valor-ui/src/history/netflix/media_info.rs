use super::{
    f, format_duration_short, MediaItem, ACCENT, ACCENT_SURFACE, BORDER, CARD, CONTROL, TEXT,
};
use crate::history::{data::HistoryItem, row::MUTED_DETAIL};
use egui::{vec2, Button, Color32, Frame, Id, Label, Modal, RichText, Stroke, Ui};

fn title_for(title: &str, episode: Option<&str>, path: &str) -> String {
    let filename = path.rsplit(['/', '\\']).next().unwrap_or_default();
    let title = title.trim();
    if let Some(tag) = episode.filter(|s| !s.is_empty() && s.is_ascii()) {
        if let Some(i) = filename
            .to_ascii_lowercase()
            .find(&tag.to_ascii_lowercase())
        {
            let prefix = filename[..i].replace(['.', '_'], " ");
            let name = prefix.trim_matches([' ', '-']);
            if name.len() > title.len()
                && (title.is_empty()
                    || name
                        .to_lowercase()
                        .starts_with(&format!("{} ", title.to_lowercase())))
            {
                return name.to_owned();
            }
        }
    }
    if title.is_empty() {
        "Unknown title".into()
    } else {
        title.into()
    }
}

fn panel(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    Frame::new()
        .corner_radius(10)
        .inner_margin(14)
        .fill(CONTROL)
        .stroke(Stroke::new(1., BORDER))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui);
        });
}

pub(crate) fn media_info(
    ctx: &egui::Context,
    media: Option<&MediaItem>,
    history: Option<&HistoryItem>,
    mut fields: Vec<(&'static str, String)>,
) -> bool {
    let screen = ctx.content_rect();
    let path = media
        .map(|m| m.file_path.clone())
        .or_else(|| history.map(|h| h.file_path.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let local = !path.is_empty() && !crate::media_pages::card_is_remote(&path);
    let episode = fields
        .iter()
        .find(|(k, _)| *k == "Episode")
        .map(|(_, v)| v.as_str())
        .or_else(|| history.and_then(|h| h.episode.as_deref()))
        .map(str::to_owned);
    fields.retain(|(k, _)| *k != "Episode");
    let raw = history
        .map(|h| h.title.as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| media.map(|m| m.title.as_str()))
        .unwrap_or_default();
    let title = title_for(raw, episode.as_deref(), if local { &path } else { "" });
    if let Some(h) = history {
        if h.duration_secs > 0 && !fields.iter().any(|(k, _)| *k == "Duration") {
            fields.insert(0, ("Duration", format_duration_short(h.duration_secs)));
        }
        if media.is_none() {
            if let Some((w, h)) = h.width.zip(h.height) {
                fields.push(("Resolution", format!("{w} × {h}")));
            }
            if let Some(v) = &h.video_codec {
                fields.push(("Video", v.clone()));
            }
            if let Some(a) = &h.audio_codec {
                fields.push((crate::tr("Audio"), a.clone()));
            }
        }
    }
    if let Some(h) = history {
        fields.push(("Sessions", h.plays.to_string()));
        for (key, _) in &mut fields {
            if *key == "Skips used (all sessions)" {
                *key = "Skips";
            }
        }
        fields.sort_by_key(|(key, _)| match *key {
            "Duration" => 0,
            "File size" => 1,
            "Sessions" => 2,
            "Skips" => 3,
            _ => 4,
        });
    }
    let id = Id::unique("netflix_history_info");
    let mut close = false;
    let modal = Modal::new(id)
        .backdrop_color(Color32::from_black_alpha(185))
        .frame(
            Frame::new()
                .fill(CARD)
                .corner_radius(18)
                .inner_margin(20)
                .stroke(Stroke::new(1., Color32::from_gray(54))),
        )
        .show(ctx, |ui| {
            ui.set_width((screen.width() - 68.).clamp(170., 620.));
            ui.set_max_height((screen.height() - 76.).max(116.));
            ui.spacing_mut().item_spacing = vec2(10., 12.);
            ui.horizontal(|ui| {
                ui.add_sized(
                    vec2((ui.available_width() - 44.).max(80.), 34.),
                    Label::new(RichText::new(&title).font(f(26., true)).color(TEXT))
                        .truncate()
                        .halign(egui::Align::Min),
                )
                .on_hover_text(&title);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui
                        .add(
                            Button::new(RichText::new("×").size(21.).color(TEXT))
                                .min_size(vec2(30., 30.))
                                .corner_radius(crate::more::CONTROL_RADIUS)
                                .fill(Color32::from_gray(42)),
                        )
                        .on_hover_text("Close (Esc)")
                        .clicked();
                });
            });
            egui::ScrollArea::vertical()
                .id_salt((&path, "info"))
                .auto_shrink([false, true])
                .max_height((screen.height() - 124.).max(70.))
                .show(ui, |ui| {
                    if media.is_none() && history.is_none() {
                        ui.label(
                            RichText::new("This item is no longer in the library.").color(TEXT),
                        );
                        return;
                    }
                    if let Some(tag) = episode {
                        ui.horizontal_wrapped(|ui| {
                            Frame::new()
                                .fill(ACCENT_SURFACE)
                                .corner_radius(6)
                                .inner_margin(5)
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(tag)
                                            .color(Color32::from_rgb(255, 135, 148))
                                            .strong(),
                                    );
                                });
                            if let Some(name) = history.and_then(|h| h.episode_title.as_deref()) {
                                ui.label(RichText::new(name).color(TEXT));
                            }
                        });
                    }
                    if let Some(h) = history {
                        ui.vertical(|ui| {
                            let progress = if h.marked_done {
                                1.
                            } else {
                                h.progress.clamp(0., 1.)
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!("{:.0}% complete", progress * 100.))
                                        .color(TEXT)
                                        .font(f(17., true)),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{} watched",
                                        format_duration_short(h.watched_secs)
                                    ))
                                    .color(MUTED_DETAIL),
                                );
                                if h.duration_secs > 0 {
                                    let left = if h.marked_done {
                                        0
                                    } else {
                                        h.duration_secs.saturating_sub(h.paused_at_secs)
                                    };
                                    ui.label(
                                        RichText::new(format!(
                                            "{} left",
                                            format_duration_short(left)
                                        ))
                                        .color(MUTED_DETAIL),
                                    );
                                }
                            });
                            ui.add(
                                egui::ProgressBar::new(progress)
                                    .fill(ACCENT)
                                    .desired_height(5.),
                            );
                        });
                    }
                    if !fields.is_empty() {
                        panel(ui, |ui| {
                            let cols = if ui.available_width() >= 460. && fields.len() >= 4 {
                                4
                            } else if ui.available_width() >= 270. {
                                2
                            } else {
                                1
                            };
                            for row in fields.chunks(cols) {
                                ui.columns(cols, |columns| {
                                    for (col, (key, value)) in columns.iter_mut().zip(row) {
                                        col.spacing_mut().item_spacing.y = 3.;
                                        col.label(
                                            RichText::new(*key)
                                                .font(f(12., false))
                                                .color(MUTED_DETAIL),
                                        );
                                        col.add(
                                            Label::new(
                                                RichText::new(value).font(f(17., true)).color(TEXT),
                                            )
                                            .wrap(),
                                        );
                                    }
                                });
                            }
                        });
                    }
                    ui.horizontal_wrapped(|ui| {
                        if !local && !path.is_empty() {
                            ui.label(RichText::new("Remote stream   ·").color(TEXT));
                        }
                        if let Some(h) = history {
                            ui.label(
                                RichText::new(format!(
                                    "Last watched  {}",
                                    h.last_watched.format("%d %b %Y, %I:%M %p")
                                ))
                                .color(MUTED_DETAIL),
                            );
                        }
                    });
                    if local {
                        panel(ui, |ui| {
                            ui.label(RichText::new("File location").color(TEXT).strong());
                            ui.add(
                                Label::new(RichText::new(&path).size(13.).color(MUTED_DETAIL))
                                    .wrap()
                                    .selectable(true),
                            );
                            let key = id.with(&path);
                            let now = ui.input(|i| i.time);
                            let copied = ctx
                                .data(|d| d.get_temp::<f64>(key))
                                .is_some_and(|until| until > now);
                            if ui
                                .add(
                                    Button::new(
                                        RichText::new(if copied {
                                            "Path copied"
                                        } else {
                                            "Copy file path"
                                        })
                                        .color(TEXT),
                                    )
                                    .fill(Color32::from_gray(44))
                                    .corner_radius(8)
                                    .min_size(vec2(124., 32.)),
                                )
                                .clicked()
                            {
                                ctx.copy_text(path.clone());
                                ctx.data_mut(|d| d.insert_temp(key, now + 2.));
                                ctx.request_repaint_after(std::time::Duration::from_secs(2));
                            }
                        });
                    }
                });
        });
    close || modal.should_close()
}

#[test]
fn expands_partial_title_only_when_the_episode_matches() {
    let file = "C:/Movies/The.Substitute.S01E08.1080p.mkv";
    assert_eq!(title_for("the", Some("S01E08"), file), "The Substitute");
    assert_eq!(title_for("the", Some("S01E09"), file), "the");
    assert_eq!(title_for("대역", Some("S01E08"), file), "대역");
}
