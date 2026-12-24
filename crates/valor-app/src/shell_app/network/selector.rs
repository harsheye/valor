use super::{identify, item, remote_zip, stream_ui, HashMap, PlaybackPosition};
use egui::{vec2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, Ui};
use std::sync::mpsc::Receiver;
use valor_ui::ui_helpers::truncate_text_exact;

const HEIGHT: f32 = 50.;
const ROSE: Color32 = Color32::from_rgb(255, 100, 108);

#[derive(Clone, Debug)]
pub(super) struct TmdbMatchItem {
    pub id: u64,
    pub media_type: String,
    pub title: String,
    pub year: String,
    pub rating: f32,
    pub poster_path: Option<std::path::PathBuf>,
}

#[derive(Default)]
pub(super) struct SelectorUiState {
    pub query: String,
    pub auto_searched: bool,
    pub show_search: bool,
    pub last_searched_query: String,
    pub last_typed_at: Option<f64>,
    pub pending: Option<Receiver<Option<Vec<TmdbMatchItem>>>>,
    pub results: Vec<TmdbMatchItem>,
    pub active_match: Option<TmdbMatchItem>,
    pub status: String,
}

#[derive(Default)]
pub(super) struct Action {
    pub close: bool,
    pub add_part: bool,
    pub pick: Option<usize>,
    pub search_tmdb: Option<String>,
    pub apply_tmdb: Option<TmdbMatchItem>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn show_with_tmdb(
    ui: &mut Ui,
    entries: &[remote_zip::Entry],
    positions: &HashMap<String, PlaybackPosition>,
    remember: &mut bool,
    sel: &mut SelectorUiState,
    textures: &mut valor_ui::LruTextureCache,
    has_tmdb_key: bool,
) -> Action {
    let mut action = Action::default();
    if let Some(rx) = &sel.pending {
        if let Ok(res) = rx.try_recv() {
            sel.pending = None;
            match res {
                Some(list) if list.is_empty() => {
                    sel.results.clear();
                    sel.status = "No matches found. Try a title or numeric TMDB ID.".into();
                }
                Some(list) => {
                    // Auto-select the top match on the initial automatic lookup so the whole archive
                    // receives its TMDB ID immediately without requiring manual clicks.
                    if sel.active_match.is_none() {
                        if let Some(first) = list.first().cloned() {
                            sel.active_match = Some(first.clone());
                            action.apply_tmdb = Some(first);
                        }
                    }
                    sel.results = list;
                    sel.status.clear();
                }
                None => {
                    sel.results.clear();
                    sel.status = "Search failed. Check your TMDB key.".into();
                }
            }
        }
    }

    let base_title = entries
        .first()
        .map(|e| identify(&e.name).title)
        .unwrap_or_default();
    if sel.query.is_empty() && !base_title.is_empty() {
        sel.query = base_title.clone();
    }
    if !sel.auto_searched && has_tmdb_key && !sel.query.trim().is_empty() {
        sel.auto_searched = true;
        let q = sel.query.trim().to_owned();
        sel.last_searched_query = q.clone();
        action.search_tmdb = Some(q);
    }
    let display_title = sel
        .active_match
        .as_ref()
        .map(|m| m.title.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(&base_title);
    let parts = entries.iter().map(|e| e.part + 1).max().unwrap_or_default();
    let screen = ui.ctx().content_rect();
    let wide = screen.width() >= 580.;
    let modal_w = (screen.width() - 56.).clamp(300., if wide { 540. } else { 420. });
    ui.set_width(modal_w);
    ui.set_max_width(modal_w);

    let header_title = if display_title.is_empty() {
        "Choose a video"
    } else {
        display_title
    };
    let summary = format!(
        "{} video{} · {parts} part{}",
        entries.len(),
        if entries.len() == 1 { "" } else { "s" },
        if parts == 1 { "" } else { "s" }
    );
    let (hrow, _) = ui.allocate_exact_size(vec2(modal_w, 34.), Sense::hover());
    let badge_c = hrow.left_center() + vec2(15., 0.);
    ui.painter()
        .circle_filled(badge_c, 15., Color32::from_rgba_unmultiplied(229, 9, 20, 42));
    let gs = Stroke::new(1.3, stream_ui::RED);
    ui.painter().circle_stroke(badge_c, 8.0, gs);
    ui.painter().line_segment([badge_c - vec2(8.0, 0.), badge_c + vec2(8.0, 0.)], gs);
    ui.painter().add(egui::Shape::ellipse_stroke(badge_c, vec2(4.0, 8.0), gs));
    let close_rect = Rect::from_center_size(hrow.right_center() - vec2(15., 0.), vec2(30., 30.));
    let add_rect = Rect::from_min_max(
        egui::pos2(close_rect.left() - 8. - 88., hrow.center().y - 15.),
        egui::pos2(close_rect.left() - 8., hrow.center().y + 15.),
    );
    let title_x = badge_c.x + 26.;
    let right_limit = add_rect.left() - 10.;
    let title_max_w = (right_limit - title_x - if wide { 170. } else { 0. }).max(70.);
    let title_font = FontId::proportional(19.);
    let title_trunc = truncate_text_exact(ui.painter(), header_title, title_font.clone(), title_max_w);
    let title_bounds = ui.painter().text(
        egui::pos2(title_x, hrow.center().y),
        Align2::LEFT_CENTER,
        title_trunc,
        title_font,
        Color32::WHITE,
    );
    if wide {
        let sum_bounds = ui.painter().text(
            egui::pos2(title_bounds.right() + 10., hrow.center().y + 1.),
            Align2::LEFT_CENTER,
            &summary,
            FontId::proportional(11.5),
            stream_ui::SECONDARY,
        );
        if sel.active_match.is_some() && sum_bounds.right() + 92. <= right_limit {
            let pill_col = Color32::from_rgb(48, 209, 88);
            let pill_font = FontId::proportional(10.5);
            let pw = ui.painter().layout_no_wrap("TMDB matched".into(), pill_font.clone(), pill_col).size().x + 14.;
            let pr = Rect::from_center_size(
                egui::pos2(sum_bounds.right() + 8. + pw * 0.5, hrow.center().y + 1.),
                vec2(pw, 20.),
            );
            ui.painter().rect_filled(pr, CornerRadius::same(10), pill_col.gamma_multiply(0.16));
            ui.painter().rect_stroke(pr, CornerRadius::same(10), Stroke::new(1., pill_col.gamma_multiply(0.45)), egui::StrokeKind::Inside);
            ui.painter().text(pr.center(), Align2::CENTER_CENTER, "TMDB matched", pill_font, pill_col);
        }
    }
    let add_resp = ui
        .interact(add_rect, ui.id().with("zip_hdr_add_part"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Add another ZIP part");
    ui.painter().rect_filled(
        add_rect,
        CornerRadius::same(7),
        Color32::from_gray(if add_resp.hovered() { 62 } else { 44 }),
    );
    ui.painter().text(
        add_rect.center(),
        Align2::CENTER_CENTER,
        "+ Add part",
        FontId::proportional(12.),
        Color32::WHITE,
    );
    if add_resp.clicked() {
        action.add_part = true;
    }
    let close_resp = ui
        .interact(close_rect, ui.id().with("zip_hdr_close"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Close (Esc)");
    ui.painter().circle_filled(
        close_rect.center(),
        14.,
        Color32::from_gray(if close_resp.hovered() { 68 } else { 42 }),
    );
    let xs = Stroke::new(1.6, Color32::WHITE);
    ui.painter().line_segment(
        [close_rect.center() + vec2(-4.2, -4.2), close_rect.center() + vec2(4.2, 4.2)],
        xs,
    );
    ui.painter().line_segment(
        [close_rect.center() + vec2(4.2, -4.2), close_rect.center() + vec2(-4.2, 4.2)],
        xs,
    );
    if close_resp.clicked() {
        action.close = true;
    }

    if !wide {
        ui.add_space(2.);
        ui.label(egui::RichText::new(&summary).size(11.5).color(stream_ui::SECONDARY));
    }

    ui.add_space(8.);
    let reserved = 178.;
    let body_h = (screen.height() - reserved).clamp(180., 380.);

    let mut render_tmdb_panel = |ui: &mut Ui, panel_w: f32, sel: &mut SelectorUiState, action: &mut Action| {
        let expand_search = sel.active_match.is_none() || sel.show_search;
        ui.set_width(panel_w);
        egui::Frame::NONE
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .inner_margin(egui::Margin::ZERO)
            .show(ui, |ui| {
                let inner_w = panel_w.max(140.);
                ui.set_width(inner_w);
                ui.spacing_mut().item_spacing.y = 6.;
                if !expand_search {
                    if let Some(m) = sel.active_match.clone() {
                        let poster_w = inner_w;
                        let poster_h = (poster_w * 1.42).min((body_h - 104.).max(200.));
                        let (pr, _) = ui.allocate_exact_size(vec2(poster_w, poster_h), Sense::hover());
                        if let Some(tex) = m.poster_path.as_ref().and_then(|p| {
                            textures.get_or_request(ui.ctx(), &p.to_string_lossy(), Some(p))
                        }) {
                            valor_ui::design_tokens::paint_cover_image(
                                ui,
                                tex,
                                pr,
                                CornerRadius::same(10),
                            );
                        } else {
                            ui.painter().rect_filled(pr, 10, Color32::from_gray(36));
                            let ch = m.title.chars().next().unwrap_or('?');
                            ui.painter().text(
                                pr.center(),
                                Align2::CENTER_CENTER,
                                ch.to_string(),
                                FontId::proportional(36.),
                                Color32::from_gray(180),
                            );
                        }
                        ui.add_space(2.);
                        ui.label(
                            egui::RichText::new(&m.title)
                                .size(15.5)
                                .strong()
                                .color(Color32::WHITE),
                        );
                        let mut parts = Vec::new();
                        if !m.year.is_empty() {
                            parts.push(m.year.clone());
                        }
                        if m.rating > 0.0 {
                            parts.push(format!("★ {:.1}", m.rating));
                        }
                        parts.push(if m.media_type == "tv" { "TV".into() } else { "Movie".into() });
                        ui.label(
                            egui::RichText::new(parts.join(" · "))
                                .size(12.)
                                .color(stream_ui::SECONDARY),
                        );
                        ui.label(
                            egui::RichText::new(format!("TMDB ID {}", m.id))
                                .size(11.)
                                .color(Color32::from_rgb(145, 220, 172)),
                        );
                        ui.add_space(2.);
                        let change_btn = egui::Button::new(
                            egui::RichText::new("Change match")
                                .size(13.)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(Color32::from_gray(44))
                        .stroke(Stroke::new(1., Color32::from_white_alpha(28)))
                        .corner_radius(8)
                        .min_size(vec2(inner_w, 36.));
                        if ui
                            .add(change_btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            sel.show_search = true;
                        }
                    }
                } else {
                let back_w = if sel.active_match.is_some() { 30. } else { 0. };
                let find_w = 48.;
                let input_w = (inner_w - find_w - back_w - if back_w > 0. { 12. } else { 6. }).max(80.);
                let mut trigger = false;
                let suggestion = {
                    let q = sel.query.trim();
                    let ql = q.to_lowercase();
                    sel.results
                        .iter()
                        .map(|m| m.title.as_str())
                        .chain(std::iter::once(base_title.as_str()))
                        .find(|t| !t.is_empty() && !ql.is_empty() && t.to_lowercase() != ql)
                        .map(str::to_owned)
                };
                let prefix_suffix = {
                    let q = sel.query.as_str();
                    if q.is_empty() {
                        None
                    } else {
                        suggestion.as_ref().and_then(|s| {
                            let ql = q.to_lowercase();
                            if s.to_lowercase().starts_with(&ql) && s.chars().count() > q.chars().count() {
                                let tail: String = s.chars().skip(q.chars().count()).collect();
                                Some((s.clone(), tail))
                            } else {
                                None
                            }
                        })
                    }
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.;
                    let font = FontId::proportional(12.5);
                    let resp = ui.add_sized(
                        [input_w, 34.],
                        egui::TextEdit::singleline(&mut sel.query)
                            .font(font.clone())
                            .vertical_align(egui::Align::Center)
                            .margin(egui::Margin::symmetric(8, 5))
                            .hint_text("Title or TMDB ID"),
                    );
                    if resp.changed() {
                        sel.last_typed_at = Some(ui.input(|i| i.time));
                    }
                    if let Some((full, suffix)) = &prefix_suffix {
                        let text_w = ui.painter().layout_no_wrap(sel.query.clone(), font.clone(), Color32::WHITE).size().x;
                        let gx = resp.rect.left() + 8. + text_w;
                        if gx < resp.rect.right() - 10. {
                            let avail = (resp.rect.right() - 8. - gx).max(0.);
                            let ghost = truncate_text_exact(ui.painter(), suffix, font.clone(), avail);
                            ui.painter().text(
                                egui::pos2(gx, resp.rect.center().y),
                                Align2::LEFT_CENTER,
                                ghost,
                                font,
                                Color32::from_white_alpha(88),
                            );
                        }
                        if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Tab)) {
                            sel.query = full.clone();
                            trigger = true;
                        }
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        trigger = true;
                    }
                    let find_btn = egui::Button::new(
                        egui::RichText::new("Find")
                            .size(12.5)
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(stream_ui::RED)
                    .stroke(Stroke::NONE)
                    .corner_radius(7)
                    .min_size(vec2(find_w, 34.));
                    if ui
                        .add(find_btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        trigger = true;
                    }
                    if back_w > 0. {
                        let (cr, cresp) = ui.allocate_exact_size(vec2(24., 34.), Sense::click());
                        if cresp.hovered() {
                            ui.painter().circle_filled(cr.center(), 11., Color32::from_gray(52));
                        }
                        let s = Stroke::new(1.5, stream_ui::SECONDARY);
                        ui.painter().line_segment(
                            [cr.center() + vec2(-3.5, -3.5), cr.center() + vec2(3.5, 3.5)],
                            s,
                        );
                        ui.painter().line_segment(
                            [cr.center() + vec2(3.5, -3.5), cr.center() + vec2(-3.5, 3.5)],
                            s,
                        );
                        if cresp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Back to match")
                            .clicked()
                        {
                            sel.show_search = false;
                        }
                    }
                });
                if has_tmdb_key {
                    let q = sel.query.trim().to_owned();
                    if let Some(typed_at) = sel.last_typed_at {
                        let elapsed = ui.input(|i| i.time) - typed_at;
                        if elapsed >= 0.35 && q.len() >= 2 && q != sel.last_searched_query {
                            sel.last_typed_at = None;
                            trigger = true;
                        } else if elapsed < 0.35 && q.len() >= 2 && q != sel.last_searched_query {
                            ui.ctx().request_repaint_after(std::time::Duration::from_millis(
                                ((0.35 - elapsed).max(0.05) * 1000.0) as u64,
                            ));
                        }
                    }
                }
                if trigger && !sel.query.trim().is_empty() {
                    if !has_tmdb_key {
                        sel.status = "Add a TMDB key in Settings first.".into();
                    } else {
                        let q = sel.query.trim().to_owned();
                        sel.last_searched_query = q.clone();
                        sel.last_typed_at = None;
                        action.search_tmdb = Some(q);
                    }
                }
                if let Some(suggested) = suggestion.filter(|s| {
                    let q = sel.query.trim();
                    q.len() >= 2 && s.to_lowercase() != q.to_lowercase()
                }) {
                    let resp = ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!("Did you mean: {suggested}"))
                                .size(11.)
                                .color(Color32::from_rgb(155, 196, 255)),
                        )
                        .sense(Sense::click()),
                    );
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        sel.query = suggested.clone();
                        sel.last_searched_query = suggested.clone();
                        sel.last_typed_at = None;
                        if has_tmdb_key {
                            action.search_tmdb = Some(suggested);
                        }
                    }
                }
                if sel.pending.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            egui::RichText::new("Searching TMDB…")
                                .size(11.5)
                                .color(stream_ui::SECONDARY),
                        );
                    });
                } else if !sel.status.is_empty() {
                    ui.label(egui::RichText::new(&sel.status).size(11.5).color(ROSE));
                }
                if !sel.results.is_empty() {
                    ui.label(
                        egui::RichText::new("TMDB MATCHES")
                            .size(10.5)
                            .strong()
                            .color(stream_ui::SECONDARY),
                    );
                    egui::ScrollArea::vertical()
                        .id_salt("zip_tmdb_results")
                        .max_height((body_h - 132.).max(140.))
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_width((inner_w - 6.).max(100.));
                                ui.spacing_mut().item_spacing.y = 6.;
                                for m in sel.results.clone() {
                                    let is_active = sel
                                        .active_match
                                        .as_ref()
                                        .is_some_and(|a| a.id == m.id && a.media_type == m.media_type);
                                    let resp = egui::Frame::NONE
                                        .fill(if is_active {
                                            Color32::from_rgb(46, 22, 27)
                                        } else {
                                            Color32::from_gray(30)
                                        })
                                        .stroke(Stroke::new(
                                            1.,
                                            if is_active {
                                                Color32::from_rgba_unmultiplied(229, 9, 20, 180)
                                            } else {
                                                Color32::from_white_alpha(18)
                                            },
                                        ))
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(egui::Margin::symmetric(8, 6))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 10.;
                                                let (tr, _) = ui.allocate_exact_size(vec2(32., 46.), Sense::hover());
                                                if let Some(tex) = m.poster_path.as_ref().and_then(|p| {
                                                    textures.get_or_request(ui.ctx(), &p.to_string_lossy(), Some(p))
                                                }) {
                                                    valor_ui::design_tokens::paint_cover_image(
                                                        ui,
                                                        tex,
                                                        tr,
                                                        CornerRadius::same(5),
                                                    );
                                                } else {
                                                    ui.painter().rect_filled(tr, 5, Color32::from_gray(44));
                                                }
                                                ui.vertical(|ui| {
                                                    let kind = if m.media_type == "tv" { "TV" } else { "Movie" };
                                                    ui.label(
                                                        egui::RichText::new(&m.title)
                                                            .size(12.5)
                                                            .strong()
                                                            .color(Color32::WHITE),
                                                    );
                                                    let sub = if m.year.is_empty() {
                                                        kind.to_owned()
                                                    } else {
                                                        format!("{} · {kind}", m.year)
                                                    };
                                                    ui.label(
                                                        egui::RichText::new(sub)
                                                            .size(11.)
                                                            .color(stream_ui::SECONDARY),
                                                    );
                                                });
                                                if is_active {
                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                        ui.label(
                                                            egui::RichText::new("✓")
                                                                .size(15.)
                                                                .strong()
                                                                .color(stream_ui::RED),
                                                        );
                                                    });
                                                }
                                            });
                                        })
                                        .response
                                        .interact(Sense::click())
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if resp.clicked() {
                                        sel.active_match = Some(m.clone());
                                        sel.show_search = false;
                                        action.apply_tmdb = Some(m);
                                    }
                                }
                            });
                        });
                }
                }
            });
    };

    let render_episodes = |ui: &mut Ui, list_w: f32, action: &mut Action| {
        ui.allocate_ui_with_layout(
            vec2(list_w, body_h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(list_w);
                let inner_w = (list_w - 8.).max(180.);
                egui::ScrollArea::vertical()
                    .id_salt(("zip_videos", &base_title))
                    .min_scrolled_height(HEIGHT)
                    .max_height(body_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(inner_w);
                            ui.spacing_mut().item_spacing.y = 6.;
                            for (i, e) in entries.iter().enumerate() {
                                let info = identify(&e.name);
                                let label = match info.episode {
                                    Some(n) => format!("S{} · E{n:02}", info.season.unwrap_or(1)),
                                    None if info.title.is_empty() => e.name.clone(),
                                    None => info.title,
                                };
                                let mut detail = format!("P{} · {:.2} GB", e.part + 1, e.size as f64 / 1e9);
                                if let Some(res) = info.resolution.filter(|s| !s.is_empty()) {
                                    detail.push_str(&format!(" · {res}"));
                                }
                                let progress = positions.get(&item(&e.name, e.size, String::new()).fingerprint);
                                let (rect, response) = ui.allocate_exact_size(
                                    vec2(inner_w, HEIGHT),
                                    if e.supported { Sense::click() } else { Sense::hover() },
                                );
                                paint_row(ui, rect, &response, &label, &detail, e.supported, progress);
                                if response.on_hover_text(&e.name).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && e.supported {
                                    action.pick = Some(i);
                                }
                            }
                        });
                    });
            },
        );
    };

    if wide {
        let left_w = 240.0;
        let gap = 12.0;
        let right_w = (modal_w - left_w - gap).max(220.);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(
                vec2(left_w, body_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    render_tmdb_panel(ui, left_w, sel, &mut action);
                },
            );
            render_episodes(ui, right_w, &mut action);
        });
    } else {
        ui.vertical(|ui| {
            render_tmdb_panel(ui, modal_w, sel, &mut action);
            ui.add_space(10.);
            render_episodes(ui, modal_w, &mut action);
        });
    }

    ui.add_space(6.);
    ui.separator();
    ui.visuals_mut().selection.bg_fill = stream_ui::RED;
    ui.checkbox(remember, "Remember links on this device");
    action
}

pub(super) fn show_loading(ui: &mut Ui, title_hint: &str, reduced: bool) -> bool {
    let mut close = false;
    let t = ui.ctx().input(|i| i.time) as f32;
    let screen = ui.ctx().content_rect();
    let wide = screen.width() >= 580.;
    let modal_w = (screen.width() - 56.).clamp(300., if wide { 540. } else { 420. });
    ui.set_width(modal_w);
    ui.set_max_width(modal_w);

    let shimmer_fill = |phase_offset: f32| -> Color32 {
        if reduced {
            return Color32::from_rgb(38, 38, 45);
        }
        let wave = ((t * 2.2 - phase_offset).sin() * 0.5 + 0.5).clamp(0., 1.);
        let v = (32.0 + wave * 24.0) as u8;
        Color32::from_rgb(v, v, v.saturating_add(6))
    };

    let (hrow, _) = ui.allocate_exact_size(vec2(modal_w, 34.), Sense::hover());
    let badge_c = hrow.left_center() + vec2(15., 0.);
    ui.painter()
        .circle_filled(badge_c, 15., Color32::from_rgba_unmultiplied(229, 9, 20, 42));
    let gs = Stroke::new(1.3, stream_ui::RED);
    ui.painter().circle_stroke(badge_c, 8.0, gs);
    ui.painter().line_segment([badge_c - vec2(8.0, 0.), badge_c + vec2(8.0, 0.)], gs);
    ui.painter().add(egui::Shape::ellipse_stroke(badge_c, vec2(4.0, 8.0), gs));

    let title_x = badge_c.x + 26.;
    let close_rect = Rect::from_center_size(hrow.right_center() - vec2(15., 0.), vec2(30., 30.));
    let right_limit = close_rect.left() - 12.;
    if !title_hint.trim().is_empty() && title_hint.len() > 2 && title_hint.contains(' ') {
        let font = FontId::proportional(17.5);
        let max_tw = (right_limit - title_x - 120.).max(80.);
        let trunc = truncate_text_exact(ui.painter(), title_hint, font.clone(), max_tw);
        let tb = ui.painter().text(
            egui::pos2(title_x, hrow.center().y),
            Align2::LEFT_CENTER,
            trunc,
            font,
            Color32::from_white_alpha(220),
        );
        if tb.right() + 100. <= right_limit {
            ui.painter().text(
                egui::pos2(tb.right() + 10., hrow.center().y + 1.),
                Align2::LEFT_CENTER,
                "Reading archive…",
                FontId::proportional(11.5),
                stream_ui::SECONDARY,
            );
        }
    } else {
        let bar_w = (right_limit - title_x - 118.).clamp(90., 180.);
        let bar = Rect::from_min_size(egui::pos2(title_x, hrow.center().y - 8.), vec2(bar_w, 16.));
        ui.painter().rect_filled(bar, CornerRadius::same(6), shimmer_fill(0.0));
        if bar.right() + 106. <= right_limit {
            ui.painter().text(
                egui::pos2(bar.right() + 10., hrow.center().y + 1.),
                Align2::LEFT_CENTER,
                "Reading archive…",
                FontId::proportional(11.5),
                stream_ui::SECONDARY,
            );
        }
    }

    let close_resp = ui
        .interact(close_rect, ui.id().with("zip_skel_close"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Cancel (Esc)");
    ui.painter().circle_filled(
        close_rect.center(),
        14.,
        Color32::from_gray(if close_resp.hovered() { 68 } else { 42 }),
    );
    let xs = Stroke::new(1.6, Color32::WHITE);
    ui.painter().line_segment(
        [close_rect.center() + vec2(-4.2, -4.2), close_rect.center() + vec2(4.2, 4.2)],
        xs,
    );
    ui.painter().line_segment(
        [close_rect.center() + vec2(4.2, -4.2), close_rect.center() + vec2(-4.2, 4.2)],
        xs,
    );
    if close_resp.clicked() {
        close = true;
    }

    ui.add_space(4.);
    let (track, _) = ui.allocate_exact_size(vec2(modal_w, 2.), Sense::hover());
    ui.painter().rect_filled(track, 1., Color32::from_white_alpha(18));
    if !reduced && track.width() > 24. {
        let phase = (t * 0.72) % 1.0;
        let seg_w = track.width() * 0.34;
        let x0 = track.left() + (track.width() + seg_w) * phase - seg_w;
        let seg = Rect::from_min_max(
            egui::pos2(x0.max(track.left()), track.top()),
            egui::pos2((x0 + seg_w).min(track.right()), track.bottom()),
        );
        if seg.width() > 1. {
            ui.painter().rect_filled(seg, 1., stream_ui::RED);
        }
    } else {
        ui.painter().rect_filled(track, 1., stream_ui::RED.gamma_multiply(0.55));
    }

    ui.add_space(8.);
    let reserved = 178.;
    let body_h = (screen.height() - reserved).clamp(180., 380.);

    let paint_left = |ui: &mut Ui, w: f32| {
        ui.set_width(w);
        ui.spacing_mut().item_spacing.y = 6.;
        let poster_h = (w * 1.42).min((body_h - 104.).max(200.));
        let (pr, _) = ui.allocate_exact_size(vec2(w, poster_h), Sense::hover());
        ui.painter().rect_filled(pr, CornerRadius::same(10), shimmer_fill(0.15));
        if !reduced {
            let sweep = (t * 0.68) % 1.0;
            let gx = pr.left() + (pr.width() + 90.) * sweep - 45.;
            let band = Rect::from_min_max(
                egui::pos2(gx.max(pr.left()), pr.top()),
                egui::pos2((gx + 46.).min(pr.right()), pr.bottom()),
            );
            if band.width() > 1. {
                ui.painter().rect_filled(
                    band,
                    CornerRadius::same(10),
                    Color32::from_white_alpha(12),
                );
            }
        }
        ui.add_space(2.);
        let (t1, _) = ui.allocate_exact_size(vec2(w, 15.), Sense::hover());
        ui.painter().rect_filled(
            Rect::from_min_size(t1.min, vec2(w * 0.78, 15.)),
            CornerRadius::same(5),
            shimmer_fill(0.3),
        );
        let (t2, _) = ui.allocate_exact_size(vec2(w, 11.), Sense::hover());
        ui.painter().rect_filled(
            Rect::from_min_size(t2.min, vec2(w * 0.50, 11.)),
            CornerRadius::same(4),
            shimmer_fill(0.45),
        );
        let (t3, _) = ui.allocate_exact_size(vec2(w, 10.), Sense::hover());
        ui.painter().rect_filled(
            Rect::from_min_size(t3.min, vec2(w * 0.36, 10.)),
            CornerRadius::same(4),
            shimmer_fill(0.55),
        );
        ui.add_space(2.);
        let (btn_r, _) = ui.allocate_exact_size(vec2(w, 36.), Sense::hover());
        ui.painter().rect_filled(btn_r, CornerRadius::same(8), Color32::from_gray(36));
    };

    let paint_right = |ui: &mut Ui, list_w: f32| {
        ui.allocate_ui_with_layout(
            vec2(list_w, body_h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(list_w);
                let inner_w = (list_w - 8.).max(180.);
                let rows = ((body_h + 6.) / (HEIGHT + 6.)).floor().clamp(3., 7.) as usize;
                ui.spacing_mut().item_spacing.y = 6.;
                for idx in 0..rows {
                    let phase = 0.25 + idx as f32 * 0.22;
                    let (rect, _) = ui.allocate_exact_size(vec2(inner_w, HEIGHT), Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(rect, 10, Color32::from_rgb(29, 29, 34));
                    p.rect_stroke(rect, 10, Stroke::new(1., Color32::from_rgb(42, 42, 50)), egui::StrokeKind::Inside);
                    let dot_c = rect.left_center() + vec2(29., 0.);
                    p.circle_filled(dot_c, 16., shimmer_fill(phase));
                    let lw = (rect.width() - 78.).max(60.);
                    p.rect_filled(
                        Rect::from_min_size(rect.left_center() + vec2(56., -13.), vec2(lw * 0.42, 11.)),
                        CornerRadius::same(4),
                        shimmer_fill(phase + 0.08),
                    );
                    p.rect_filled(
                        Rect::from_min_size(rect.left_center() + vec2(56., 4.), vec2(lw * 0.68, 9.)),
                        CornerRadius::same(4),
                        shimmer_fill(phase + 0.16),
                    );
                }
            },
        );
    };

    if wide {
        let left_w = 240.0;
        let gap = 12.0;
        let right_w = (modal_w - left_w - gap).max(220.);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(
                vec2(left_w, body_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| paint_left(ui, left_w),
            );
            paint_right(ui, right_w);
        });
    } else {
        ui.vertical(|ui| {
            paint_left(ui, modal_w);
            ui.add_space(10.);
            paint_right(ui, modal_w);
        });
    }

    ui.add_space(6.);
    ui.separator();
    let (frow, _) = ui.allocate_exact_size(vec2(modal_w, 22.), Sense::hover());
    ui.painter().text(
        frow.left_center(),
        Align2::LEFT_CENTER,
        "Fetching metadata and episodes · Esc to cancel",
        FontId::proportional(11.5),
        stream_ui::SECONDARY,
    );

    if !reduced {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(32));
    }
    close || ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

#[cfg(test)]
#[allow(dead_code)]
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
    paint_row(ui, rect, &response, label, detail, supported, progress);
    if supported {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

fn paint_row(
    ui: &Ui,
    rect: Rect,
    response: &egui::Response,
    label: &str,
    detail: &str,
    supported: bool,
    progress: Option<&PlaybackPosition>,
) {
    let active = supported && (response.hovered() || response.has_focus());
    let watched = supported && progress.is_some_and(|p| p.completed);
    let resume = progress.filter(|p| supported && !watched && p.position_secs > 0.);
    let compact = rect.width() < 390.;
    let green = Color32::from_rgb(48, 209, 88);
    let status = if let Some(p) = resume {
        let secs = p.position_secs as u64;
        if compact {
            format!("{}:{:02}", secs / 60, secs % 60)
        } else {
            format!("Resume at {}:{:02}", secs / 60, secs % 60)
        }
    } else if watched {
        "Watched".to_owned()
    } else {
        String::new()
    };
    let paint = ui.painter_at(rect);
    let gray = Color32::from_gray;
    let white = Color32::WHITE;
    let bg = if watched {
        if active {
            Color32::from_rgb(28, 64, 42)
        } else {
            Color32::from_rgb(20, 46, 30)
        }
    } else if active {
        gray(55)
    } else if resume.is_some() {
        Color32::from_rgb(48, 32, 35)
    } else if supported {
        gray(34)
    } else {
        gray(29)
    };
    paint.rect_filled(rect, 10, bg);
    paint.rect_stroke(
        rect,
        10,
        Stroke::new(
            1.,
            if watched {
                green.gamma_multiply(if active { 0.78 } else { 0.48 })
            } else if active {
                if response.has_focus() { ROSE } else { gray(92) }
            } else if resume.is_some() {
                Color32::from_rgba_unmultiplied(229, 9, 20, 110)
            } else {
                gray(44)
            },
        ),
        egui::StrokeKind::Inside,
    );
    let center = rect.left_center() + vec2(29., 0.);
    let highlight = active || resume.is_some();
    paint.circle_filled(
        center,
        17.,
        if watched {
            if active { Color32::from_rgb(64, 224, 102) } else { green }
        } else if highlight {
            stream_ui::RED
        } else {
            gray(51)
        },
    );
    if supported {
        paint.add(egui::Shape::convex_polygon(
            vec![
                center + vec2(-3.5, -6.),
                center + vec2(-3.5, 6.),
                center + vec2(6., 0.),
            ],
            if watched { Color32::from_rgb(10, 26, 15) } else { white },
            Stroke::NONE,
        ));
    } else {
        paint.line_segment(
            [center - vec2(5., 0.), center + vec2(5., 0.)],
            Stroke::new(2., gray(165)),
        );
    }
    let mut width = rect.width() - 72.;
    if watched {
        let dot = rect.right_center() - vec2(20., 0.);
        paint.circle_filled(dot, 9., green.gamma_multiply(0.24));
        let s = Stroke::new(1.7, Color32::from_rgb(138, 240, 166));
        paint.line_segment([dot + vec2(-3.8, 0.2), dot + vec2(-1.0, 2.9)], s);
        paint.line_segment([dot + vec2(-1.0, 2.9), dot + vec2(4.0, -2.9)], s);
        width -= 30.;
    } else if resume.is_some() {
        let font = FontId::proportional(if compact { 11. } else { 11.5 });
        let galley = paint.layout_no_wrap(status.clone(), font, Color32::from_rgb(255, 130, 136));
        let pad_x = if compact { 8. } else { 10. };
        let pill_w = galley.size().x + pad_x * 2.;
        let pill = Rect::from_min_size(
            egui::pos2(rect.right() - 10. - pill_w, rect.center().y - 11.),
            vec2(pill_w, 22.),
        );
        paint.rect_filled(pill, 11, Color32::from_rgba_unmultiplied(229, 9, 20, 48));
        paint.rect_stroke(
            pill,
            11,
            Stroke::new(1., Color32::from_rgba_unmultiplied(229, 9, 20, 110)),
            egui::StrokeKind::Inside,
        );
        paint.galley(
            egui::pos2(pill.left() + pad_x, pill.center().y - galley.size().y * 0.5),
            galley,
            Color32::from_rgb(255, 130, 136),
        );
        width -= pill_w + 14.;
    }
    let line = |offset, text: &str, size, color| {
        let font = FontId::proportional(size);
        let text = truncate_text_exact(&paint, text, font.clone(), width.max(24.));
        paint.text(
            rect.left_center() + vec2(56., offset),
            Align2::LEFT_CENTER,
            text,
            font,
            color,
        );
    };
    line(
        -9.,
        label,
        if compact { 14. } else { 16. },
        if supported { white } else { gray(165) },
    );
    let detail = if supported {
        detail
    } else {
        "Unsupported compression or encryption"
    };
    line(
        9.,
        detail,
        11.5,
        if watched { Color32::from_rgb(164, 220, 180) } else { stream_ui::SECONDARY },
    );
    if let Some(p) = resume.filter(|p| p.duration_secs > 0.) {
        let start = rect.left_bottom() + vec2(56., -5.);
        let track = Rect::from_min_size(start, vec2(rect.width() - 68., 2.));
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
}

#[cfg(test)]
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
        ..Default::default()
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
