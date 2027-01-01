use super::{clipboard, library, QueuePicker, ShellState, ShellTokens};
use egui::{
    vec2, Align, Button, Color32, Context, Frame, Layout, Rect, RichText, ScrollArea, Sense,
    Stroke, Ui,
};
use valor_ui::{
    cnx_theme::{font_outfit_regular as regular, font_outfit_semibold as bold},
    history::row as cinema,
    icons::paint_asset,
    shell_tokens::{radii, spacing::*},
    LruTextureCache,
};

#[derive(Debug, PartialEq)]
pub(super) enum Action {
    Keep,
    Close,
    Files,
    Add,
}

fn button(ui: &mut Ui, name: &str, color: Color32) -> egui::Response {
    ui.add(
        Button::new(RichText::new(name).font(regular(15.)).color(color))
            .frame_when_inactive(false)
            .min_size(vec2(0., 36.)),
    )
}

fn rule(ui: &Ui, color: Color32) {
    let start = ui.cursor().min;
    ui.painter().line_segment(
        [start, start + vec2(ui.available_width(), 0.)],
        Stroke::new(1., color),
    );
}

pub(in crate::shell_app) fn queue_style(skin: &str) -> (ShellTokens, Frame) {
    let mut t = ShellTokens::from_skin_id(skin);
    if skin == "netflix" {
        t.content_surface = cinema::ELEVATED_SURFACE;
        t.field_fill = cinema::CARD;
        t.accent = cinema::ACCENT;
        t.text_on_accent = cinema::TEXT;
        t.divider = cinema::TRACK;
        t.field_border = cinema::PILL_BORDER;
        t.text_secondary = cinema::SECONDARY;
    }
    let frame = Frame::new()
        .inner_margin(PAD_24 as i8)
        .corner_radius(radii::PANELS)
        .fill(t.content_surface)
        .stroke(Stroke::new(1., t.divider));
    (t, frame)
}

impl QueuePicker {
    pub(super) fn dialog(
        &mut self,
        ctx: &Context,
        state: &ShellState,
        textures: &mut LruTextureCache,
    ) -> Action {
        let grid = state.settings.skin_id == "netflix";
        let (t, frame) = queue_style(&state.settings.skin_id);
        let screen = ctx.content_rect();
        let width = (screen.width() - 64.).clamp(252., 460.);
        let mut action = Action::Keep;
        let modal = egui::Modal::new(egui::Id::unique("player-queue-sources")).frame(frame);
        let modal = modal.show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = vec2(PAD_8,0.);
            ui.visuals_mut().override_text_color = Some(t.text_primary);
            ui.visuals_mut().widgets.hovered.weak_bg_fill = t.hover_fill;
            ui.label(RichText::new("Add to queue").font(bold(24.)));
            ui.add_space(PAD_12);
            ui.horizontal(|ui| {
                if width < 340. { ui.spacing_mut().item_spacing.x = 0.; }
                for (index, name) in ["Library", "Playlists", "Network"].iter().enumerate() {
                    let active = self.tab == index;
                    let hit = button(ui,name,if active {t.text_primary} else {t.text_secondary});
                    if active {
                        ui.painter().rect_filled(Rect::from_min_size(hit.rect.left_bottom()+vec2(0.,1.),vec2(hit.rect.width(),3.)),0,t.accent);
                    }
                    if hit.clicked() {
                        self.tab = index;
                        self.error = None;
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let hit = button(ui,"Files…",t.text_primary);
                    if width >= 340. {
                        paint_asset(ui.painter(),Rect::from_center_size(hit.rect.left_center()-vec2(10.,0.),vec2(18.,18.)),"folder",t.text_primary);
                    }
                    if hit.clicked() { action = Action::Files; }
                });
            });
            ui.add_space(PAD_4);
            rule(ui,t.divider);
            ui.add_space(PAD_16);
            let body_limit = (screen.height() - 232.).clamp(96., 404.);
            let mut enter = false;
            let mut hint = String::new();
            let mut enabled = false;
            ui.allocate_ui(vec2(width, body_limit), |ui| {
                match self.tab {
                    0 => {
                        ui.set_min_height(body_limit);
                        self.library.refresh(&state.library_cache.active_items);
                        self.browse(ui, state, textures, &t, grid);
                        let count = self.library.selected.len();
                        enabled = count > 0;
                        hint = if enabled {format!("{count} selected")} else {"Select episodes to add".into()};
                    }
                    1 => {
                        ScrollArea::vertical().id_salt("queue-playlists")
                            .max_height(body_limit).auto_shrink([false, true]).show(ui, |ui| {
                            if state.playlists.is_empty() { ui.weak("No playlists yet"); }
                            for list in &state.playlists {
                                let empty = list.item_ids.is_empty();
                                let selected = self.playlist.as_ref()==Some(&list.id) && !empty;
                                let detail = match list.item_ids.len() {
                                    0 => "Empty playlist".into(),
                                    1 => "1 item".into(),
                                    n => format!("{n} items"),
                                };
                                ui.add_enabled_ui(!empty, |ui| {
                                    if tile(ui,&t,ui.available_width(),false,&list.name,&detail,selected,false,"queue",None) {
                                        self.playlist = if selected {None} else {Some(list.id.clone())};
                                        self.error = None;
                                    }
                                });
                            }
                            if !state.playlists.is_empty() && state.playlists.iter().all(|l| l.item_ids.is_empty()) {
                                ui.add_space(PAD_8);
                                ui.weak("Add media to this playlist first, or choose a title from Library.");
                            }
                            if let Some(error) = self.error { ui.colored_label(t.danger_text,error); }
                        });
                        enabled = state.playlists.iter().any(|l| Some(&l.id)==self.playlist.as_ref() && !l.item_ids.is_empty());
                    }
                    _ => {
                        ui.label(RichText::new("Video or ZIP link").font(bold(16.)));
                        ui.add_space(PAD_8);
                        let (edit,paste) = field(ui,&t,&mut self.link,true);
                        if edit.changed() { self.error = None; }
                        if paste {
                            match arboard::Clipboard::new().and_then(|mut c|c.get_text()) {
                                Ok(text) => { self.link = text.trim().into(); self.error = None; }
                                Err(err) => {
                                    tracing::warn!(cause=?std::mem::discriminant(&err),"Queue clipboard unavailable");
                                    self.error = Some("Could not read clipboard text");
                                }
                            }
                        }
                        enabled = self.error.is_none() && clipboard::browser_target(self.link.trim());
                        enter = edit.lost_focus() && ui.input(|i|i.key_pressed(egui::Key::Enter));
                        ui.add_space(PAD_12);
                        if let Some(message) = self.error {
                            ui.colored_label(t.danger_text,message);
                        } else if !self.link.trim().is_empty() && !enabled {
                            ui.colored_label(t.danger_text,"Enter a valid HTTP or HTTPS link");
                        } else {
                            ui.label(RichText::new("For a ZIP, you’ll choose episodes before adding them.").font(regular(14.)).color(t.text_secondary));
                        }
                    }
                }
            });
            if self.tab != 0 { ui.add_space(PAD_16); }
            rule(ui,t.divider);
            ui.add_space(PAD_16);
            let footer_height = 38.;
            ui.allocate_ui_with_layout(vec2(width, footer_height), Layout::right_to_left(Align::Center), |ui| {
                let add = Button::new(RichText::new("Add to queue").font(bold(15.)).color(if enabled {t.text_on_accent} else {t.text_secondary}))
                    .min_size(vec2(116.,footer_height)).corner_radius(radii::CONTROLS)
                    .fill(if enabled {t.accent} else {t.divider_strong});
                if ui.add_enabled(enabled,add).clicked() || enabled && enter { action = Action::Add; }
                if button(ui,"Cancel",t.text_primary).clicked() { action = Action::Close; }
                if width >= 352. || enabled {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(hint).font(regular(14.)).color(t.text_secondary)).truncate());
                    });
                }
            });
        });
        if modal.should_close() {
            Action::Close
        } else {
            action
        }
    }

    fn browse(
        &mut self,
        ui: &mut Ui,
        state: &ShellState,
        textures: &mut LruTextureCache,
        t: &ShellTokens,
        grid: bool,
    ) {
        let lib = &mut self.library;
        if let Some(index) = lib.open {
            ui.horizontal(|ui| {
                if button(ui, "Back", t.accent).clicked() {
                    lib.open = None;
                }
                ui.add(
                    egui::Label::new(RichText::new(&lib.titles[index].name).font(bold(17.)))
                        .truncate(),
                );
            });
        } else {
            field(ui, t, &mut self.query, false);
            lib.filter(&self.query);
        }
        ui.add_space(PAD_12);
        let open = lib.open;
        let grid = grid && open.is_none() && ui.available_width() >= 340.;
        let columns = if grid { 2 } else { 1 };
        let count = open.map_or(lib.results.len(), |i| lib.titles[i].indices.len());
        if count == 0 {
            ui.weak(if lib.titles.is_empty() {
                "No available titles"
            } else {
                "No matching titles"
            });
            return;
        }
        let width =
            (ui.available_width() - PAD_12 - (columns - 1) as f32 * PAD_16) / columns as f32;
        let height = if grid { width * 9. / 16. + 64. } else { 86. };
        let mut clicked = None;
        ScrollArea::vertical()
            .id_salt(("queue-library", open, &self.query))
            .auto_shrink([false, false])
            .show_rows(ui, height, count.div_ceil(columns), |ui, rows| {
                for row in rows {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = PAD_16;
                        for position in row * columns..((row + 1) * columns).min(count) {
                            let index = open.unwrap_or_else(|| lib.results[position]);
                            let title = &lib.titles[index];
                            let first = title.indices[if open.is_some() { position } else { 0 }];
                            let item = &lib.items[first];
                            let series = title.series && open.is_none();
                            let number = library::episode(item);
                            let (name, detail) = if series {
                                let n = title.indices.len();
                                let selected = title
                                    .indices
                                    .iter()
                                    .filter(|&&i| lib.selected.contains(&lib.items[i].file_path))
                                    .count();
                                let mut label = if n == 1 {
                                    "1 episode".into()
                                } else {
                                    format!("{n} episodes")
                                };
                                if selected > 0 {
                                    label.push_str(&format!(" · {selected} selected"));
                                }
                                (title.name.as_str(), label)
                            } else if open.is_some() && !number.is_empty() {
                                (number.as_str(), item.title.clone())
                            } else {
                                (
                                    item.title.as_str(),
                                    if number.is_empty() {
                                        "Video".into()
                                    } else {
                                        number.clone()
                                    },
                                )
                            };
                            let image = title
                                .indices
                                .iter()
                                .filter_map(|&i| {
                                    state.tmdb_library_details.get(&lib.items[i].fingerprint)
                                })
                                .find_map(|info| {
                                    info.backdrop_path.as_ref().or(info.poster_path.as_ref())
                                })
                                .cloned();
                            let thumb = || valor_ui::media_pages::thumbnail_path(&item.fingerprint);
                            let path = if open.is_some() {
                                thumb().or(image)
                            } else {
                                image.or_else(thumb)
                            };
                            let texture = path.as_ref().and_then(|p| {
                                textures.get_or_request(
                                    ui.ctx(),
                                    &format!("queue:{}", p.display()),
                                    Some(p),
                                )
                            });
                            if tile(
                                ui,
                                t,
                                width,
                                grid,
                                name,
                                &detail,
                                !series && lib.selected.contains(&item.file_path),
                                series,
                                "film-strip",
                                texture,
                            ) {
                                clicked = Some((index, first, series));
                            }
                        }
                    });
                }
            });
        if let Some((index, first, series)) = clicked {
            if series {
                lib.open = Some(index);
            } else {
                lib.toggle(first);
            }
        }
    }
}

fn field(
    ui: &mut Ui,
    t: &ShellTokens,
    value: &mut String,
    network: bool,
) -> (egui::Response, bool) {
    let id = ui.scope_id().with(("queue-field", network));
    let focus = ui.memory(|m| m.has_focus(id));
    Frame::new()
        .fill(t.field_fill)
        .stroke(Stroke::new(
            1.,
            if focus { t.accent } else { t.field_border },
        ))
        .corner_radius(radii::CONTROLS)
        .inner_margin(egui::Margin::symmetric(12, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_height(34.);
                let (r, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
                paint_asset(
                    ui.painter(),
                    r,
                    if network { "nav.stream" } else { "search" },
                    t.text_secondary,
                );
                let edit = ui.add(
                    egui::TextEdit::singleline(value)
                        .id(id)
                        .frame(Frame::NONE)
                        .font(regular(15.))
                        .hint_text(if network {
                            "Paste a link here"
                        } else {
                            "Search movies and series"
                        })
                        .desired_width(ui.available_width() - if network { 64. } else { 0. }),
                );
                let paste = network && button(ui, "Paste", t.text_primary).clicked();
                (edit, paste)
            })
            .inner
        })
        .inner
}

#[allow(clippy::too_many_arguments)]
fn tile(
    ui: &mut Ui,
    t: &ShellTokens,
    width: f32,
    grid: bool,
    name: &str,
    detail: &str,
    selected: bool,
    series: bool,
    icon: &'static str,
    texture: Option<&egui::TextureHandle>,
) -> bool {
    let playlist = icon == "queue";
    let height = if grid {
        width * 9. / 16. + 64.
    } else if playlist {
        72.
    } else {
        86.
    };
    let (rect, hit) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    hit.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            ui.is_enabled(),
            selected,
            format!("{name} {detail}"),
        )
    });
    let p = ui.painter();
    if selected || hit.hovered() || hit.has_focus() {
        p.rect_filled(
            rect,
            radii::CONTROLS,
            if selected {
                t.selected_fill
            } else {
                t.hover_fill
            },
        );
    }
    if !grid && !playlist {
        p.line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1., t.row_divider),
        );
    }
    let art = if grid {
        Rect::from_min_size(rect.min, vec2(width, width * 9. / 16.))
    } else {
        let size = if playlist {
            vec2(52., 48.)
        } else {
            vec2(112., 63.)
        };
        Rect::from_center_size(rect.left_center() + vec2(size.x / 2., 0.), size)
    };
    if let Some(tex) = texture {
        valor_ui::design_tokens::paint_cover_image(ui, tex, art, radii::CONTROLS.into());
    } else {
        p.rect_filled(art, radii::CONTROLS, t.divider);
        paint_asset(
            p,
            Rect::from_center_size(art.center(), vec2(24., 24.)),
            icon,
            t.text_secondary,
        );
    }
    let origin = if grid {
        art.left_bottom() + vec2(0., PAD_4)
    } else {
        art.right_center() + vec2(PAD_16, -21.)
    };
    let available = (rect.right() - origin.x - PAD_24).max(1.);
    for (offset, text, font, color) in [
        (0., name, bold(17.), t.text_primary),
        (22., detail, regular(14.), t.text_secondary),
    ] {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
        job.wrap.max_width = available;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let galley = p.layout_job(job);
        p.galley(origin + vec2(0., offset), galley, color);
    }
    if series || selected {
        let center = egui::pos2(
            rect.right() - PAD_12,
            if grid {
                origin.y + 14.
            } else {
                rect.center().y
            },
        );
        paint_asset(
            p,
            Rect::from_center_size(center, vec2(18., 18.)),
            if series { "chevron-right" } else { "check" },
            if selected { t.accent } else { t.text_secondary },
        );
    }
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(name)
        .clicked()
}
