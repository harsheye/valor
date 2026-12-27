use crate::{
    settings_components::{action_button, ButtonVariant, MIN_HIT_TARGET},
    shell::ShellAction,
    shell_state::{CachedFolderCard, FolderContextMenu, ShellState},
    shell_tokens::ShellTokens,
    ui_helpers::{arke_glide_rect, truncate_text_exact},
};
use egui::{
    pos2, vec2, Align, Align2, Color32, CursorIcon, FontId, Id, Layout, Rect, Sense, Stroke, Ui, UiBuilder,
};

pub(crate) const DEVICE_NAME: &str = if cfg!(target_os = "macos") {
    "This Mac"
} else {
    "This PC"
};

pub(super) fn header(ui: &mut Ui, state: &mut ShellState, t: &ShellTokens) -> ShellAction {
    if state.this_pc_tabs.len() == 1 && state.selected_folder.is_none() {
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
        let title = DEVICE_NAME;
        ui.painter().text(
            bar.left_top() + vec2(0., 3.),
            Align2::LEFT_TOP,
            title,
            FontId::proportional(29.),
            t.text_primary,
        );
        let add = Rect::from_min_size(bar.right_top() + vec2(-134., 3.), vec2(134., 38.));
        let response = ui
            .interact(add, ui.scope_id().with("add_root"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        ui.painter().rect_filled(
            add,
            10,
            if response.hovered() {
                Color32::from_rgb(255, 33, 44)
            } else {
                crate::media_pages::NETFLIX_RED
            },
        );
        crate::icons::paint_asset(
            ui.painter(),
            Rect::from_center_size(add.left_center() + vec2(22., 0.), vec2(18., 18.)),
            "plus",
            Color32::WHITE,
        );
        ui.painter().text(
            add.center() + vec2(10., 0.),
            Align2::CENTER_CENTER,
            "Add folder",
            FontId::proportional(14.),
            Color32::WHITE,
        );
        if bar.width() > 355. {
            let tab = Rect::from_center_size(add.left_center() - vec2(24., 0.), vec2(30., 30.));
            let new = ui
                .interact(tab, ui.scope_id().with("new_tab"), Sense::click())
                .on_hover_text("New tab");
            if new.hovered() {
                ui.painter().rect_filled(tab, 8, t.hover_fill);
            }
            crate::icons::paint_asset(ui.painter(), tab.shrink(7.), "squares-four", t.text_secondary);
            if new.clicked() {
                state.open_this_pc_tab(None);
            }
        }
        return if response.clicked() {
            ShellAction::AddFolderPicker
        } else {
            ShellAction::None
        };
    }
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), MIN_HIT_TARGET + 8.), Sense::hover());
    ui.painter()
        .hline(bar.x_range(), bar.bottom(), Stroke::new(1., t.divider));
    let mut controls = ui.new_child(
        UiBuilder::new()
            .max_rect(bar)
            .layout(Layout::right_to_left(Align::Center)),
    );
    let add = action_button(&mut controls, "Add folder", ButtonVariant::Primary, t);
    let mut action = if add.clicked() {
        ShellAction::AddFolderPicker
    } else {
        ShellAction::None
    };
    let mut switch = None;
    let mut close = None;
    let width = (add.rect.left() - bar.left() - 12.).max(1.);
    let tw = ((width - 40.) / state.this_pc_tabs.len() as f32).clamp(104., 180.);
    let tabs_w = (tw * state.this_pc_tabs.len() as f32).min((width - 40.).max(1.));
    let mut tabs = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_size(bar.min, vec2(tabs_w, bar.height())))
            .layout(Layout::top_down(Align::Min)),
    );
    egui::ScrollArea::horizontal()
        .id_salt("pc_tabs")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(&mut tabs, |ui| {
            let mut marker = None;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                for (index, tab) in state.this_pc_tabs.iter().enumerate() {
                    let selected = index == state.active_this_pc_tab;
                    let (_, r) = ui.allocate_space(vec2(tw, bar.height()));
                    let id = ui.scope_id().with(("pc_tab", tab.id));
                    let x = Rect::from_center_size(pos2(r.right() - 18., r.center().y), vec2(24., 24.));
                    let resp = ui
                        .interact(r, id, Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(&tab.title);
                    let cross = ui
                        .interact(x, id.with("close"), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text("Close tab");
                    let hover = resp.hovered() || cross.hovered();
                    if selected || hover {
                        ui.painter().rect_filled(
                            r.shrink2(vec2(2., 4.)),
                            8,
                            if selected {
                                t.text_primary.gamma_multiply(0.09)
                            } else {
                                t.hover_fill
                            },
                        );
                    }
                    let label =
                        truncate_text_exact(ui.painter(), &tab.title, FontId::proportional(14.), tw - 48.);
                    ui.painter().text(
                        pos2(r.left() + 14., r.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(14.),
                        if selected || hover {
                            t.text_primary
                        } else {
                            t.text_secondary
                        },
                    );
                    if selected || hover || cross.has_focus() {
                        if cross.hovered() {
                            ui.painter().rect_filled(x, 6, t.hover_fill);
                        }
                        for dy in [-3.5, 3.5] {
                            let d = vec2(3.5, dy);
                            ui.painter().line_segment(
                                [x.center() - d, x.center() + d],
                                Stroke::new(
                                    1.5,
                                    if cross.hovered() {
                                        t.text_primary
                                    } else {
                                        t.text_secondary
                                    },
                                ),
                            );
                        }
                    }
                    if selected {
                        marker = Some(Rect::from_center_size(
                            pos2(r.center().x, r.bottom() - 1.5),
                            vec2(tw - 6., 3.),
                        ));
                        let key = Id::unique("pc_visible_tab");
                        if ui.data_mut(|d| {
                            let old = d.get_temp::<u64>(key);
                            d.insert_temp(key, tab.id);
                            old
                        }) != Some(tab.id)
                        {
                            resp.scroll_to_me(None);
                        }
                    }
                    if cross.clicked() || resp.middle_clicked() {
                        close = Some(index);
                    } else if resp.clicked() {
                        switch = Some(index);
                    }
                }
            });
            if let Some(line) = arke_glide_rect(
                ui,
                Id::unique("pc_tab_glide"),
                Some(state.active_this_pc_tab),
                marker,
                state.settings_reduce_motion,
            ) {
                ui.painter().rect_filled(line, 2, t.accent);
            }
        });
    let plus = Rect::from_center_size(pos2(bar.left() + tabs_w + 20., bar.center().y), vec2(32., 32.));
    let new_tab = ui
        .interact(plus, ui.scope_id().with("pc_new_tab"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("New tab");
    if new_tab.hovered() {
        ui.painter().rect_filled(plus, 8, t.hover_fill);
    }
    for d in [vec2(6., 0.), vec2(0., 6.)] {
        ui.painter().line_segment(
            [plus.center() - d, plus.center() + d],
            Stroke::new(1.6, t.text_secondary),
        );
    }
    if let Some(index) = close {
        state.close_this_pc_tab(index);
    } else if let Some(index) = switch {
        state.switch_this_pc_tab(index);
    } else if new_tab.clicked() {
        state.open_this_pc_tab(None);
    } else {
        return action;
    }
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            Id::unique("valor_this_pc_main_view"),
            state.selected_folder.is_none(),
        )
    });
    if let Some(path) = &state.selected_folder {
        action = ShellAction::SelectFolder(path.clone());
    }
    action
}

pub(crate) const BLUE: (Color32, Color32) = (Color32::from_rgb(63, 132, 247), Color32::from_rgb(29, 57, 135));
pub(crate) const GOLD: (Color32, Color32) = (Color32::from_rgb(255, 164, 7), Color32::from_rgb(153, 50, 12));
pub(crate) const PURPLE: (Color32, Color32) =
    (Color32::from_rgb(172, 83, 248), Color32::from_rgb(75, 27, 143));
pub(crate) fn colors(name: &str) -> (Color32, Color32) {
    match name.to_ascii_lowercase().as_str() {
        "desktop" => BLUE,
        "downloads" => GOLD,
        "music" => PURPLE,
        _ => (Color32::from_rgb(247, 67, 99), Color32::from_rgb(129, 19, 57)),
    }
}

pub(crate) use crate::ui_kit::gradient_surface as surface;

fn folder_art(ui: &Ui, face: Rect, name: &str, hover: bool) {
    let p = ui.painter();
    let mut pair = colors(name);
    if hover {
        pair.0 = pair.0.lerp_to_gamma(Color32::WHITE, 0.18);
    }
    p.add(surface(face, 12., pair, true));
    let c = face.center() + vec2(0., face.height() * 0.06);
    let size = (face.height() * 0.33).min(58.);
    if name.eq_ignore_ascii_case("Downloads") {
        let stroke = Stroke::new(size * 0.075, Color32::WHITE);
        let pt = |x, y| c + vec2(x, y) * size;
        for line in [
            vec![pt(0., -0.39), pt(0., 0.1)],
            vec![pt(-0.2, -0.1), pt(0., 0.1), pt(0.2, -0.1)],
            vec![pt(-0.38, 0.13), pt(-0.38, 0.36), pt(0.38, 0.36), pt(0.38, 0.13)],
        ] {
            p.add(egui::Shape::line(line, stroke));
        }
    } else {
        let icon = if name.eq_ignore_ascii_case("Desktop") {
            "desktop"
        } else {
            "folder"
        };
        crate::icons::paint_asset(
            p,
            Rect::from_center_size(c, vec2(size, size)),
            icon,
            Color32::WHITE,
        );
    }
}

fn heading(ui: &Ui, size: f32) -> FontId {
    let font = crate::cnx_theme::font_outfit_semibold(size);
    if ui.fonts(|f| f.definitions().families.contains_key(&font.family)) {
        font
    } else {
        FontId::proportional(size)
    }
}

fn video_count(n: usize) -> String {
    format!("{n} video{}", if n == 1 { "" } else { "s" })
}

fn summary(folders: &[CachedFolderCard]) -> String {
    let count = folders.len();
    let videos = folders.iter().map(|f| f.kids.len()).sum();
    let bytes = folders.iter().fold(0u64, |n, f| n.saturating_add(f.bytes));
    let mut label = format!(
        "{count} folder{} · {}",
        if count == 1 { "" } else { "s" },
        video_count(videos)
    );
    if bytes > 0 {
        label.push_str(&format!(" · about {}", crate::shell::format_file_size(bytes)));
    }
    label
}

fn grid(width: f32) -> (usize, f32, f32) {
    let gap = (width * 0.023).clamp(14., 24.);
    let cols = (((width + gap) / (289. + gap)).floor() as usize).clamp(1, 5);
    let cell = ((width + gap) / cols as f32 - gap).clamp(1., 390.);
    (cols, cell, gap)
}

pub(super) fn overview(ui: &mut Ui, state: &mut ShellState, t: &ShellTokens) -> ShellAction {
    let folders = state.folder_cache.folder_cards.clone();
    let mut action = ShellAction::None;
    let margin = (ui.available_width() * 0.022).clamp(6., 24.);
    egui::ScrollArea::vertical()
        .id_salt("device_overview")
        .show(ui, |ui| {
            let width = ui.available_width();
            let (bar, _) = ui.allocate_exact_size(vec2(width, 114.), Sense::hover());
            let start = bar.left_top() + vec2(margin, 26.);
            ui.painter().text(
                start,
                Align2::LEFT_TOP,
                DEVICE_NAME,
                heading(ui, 33.),
                t.text_primary,
            );
            let label = summary(&folders);
            let font = FontId::proportional(14.);
            let label = truncate_text_exact(ui.painter(), &label, font.clone(), width - 2. * margin);
            ui.painter().text(
                start + vec2(0., 43.),
                Align2::LEFT_TOP,
                label,
                font,
                t.text_secondary,
            );
            let (cols, cell, gap) = grid((width - margin * 2.).max(1.));
            let height = (cell * 0.70).max(166.);
            ui.spacing_mut().item_spacing.y = 0.;
            for first in (0..=folders.len()).step_by(cols) {
                let (_, row) = ui.allocate_space(vec2(width, height + gap));
                if !ui.is_rect_visible(row) {
                    continue;
                }
                for col in 0..cols {
                    let r = Rect::from_min_size(
                        row.min + vec2(margin + col as f32 * (cell + gap), 0.),
                        vec2(cell, height),
                    );
                    if let Some(folder) = folders.get(first + col) {
                        root_card(ui, r, folder, state, t, &mut action);
                    } else {
                        drop_tile(ui, r, &mut action);
                        break;
                    }
                }
            }
        });
    crate::pc_selection::explorer_drop(ui, state, &mut action);
    crate::pc_selection::footer(ui, state, &mut action);
    action
}

fn root_card(
    ui: &Ui,
    r: Rect,
    f: &CachedFolderCard,
    state: &mut ShellState,
    t: &ShellTokens,
    action: &mut ShellAction,
) {
    let id = ui.scope_id().with(("device_root", &f.path));
    let pad = (r.width() * 0.062).clamp(13., 22.);
    let icon_size = (r.width() * 0.17).clamp(40., 58.);
    let badge = Rect::from_min_size(r.min + vec2(pad, pad), vec2(icon_size, icon_size));
    let dots = Rect::from_center_size(pos2(r.right() - pad - 12., badge.center().y), vec2(36., 36.));
    let play = Rect::from_center_size(r.max - vec2(pad + 22., pad + 22.), vec2(44., 44.));
    let body = ui
        .interact(r, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(f.path.display().to_string());
    let more = ui
        .interact(dots, id.with("more"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Folder options");
    let enabled = !f.kids.is_empty();
    let play_btn = ui
        .interact(
            play,
            id.with("play"),
            if enabled { Sense::click() } else { Sense::hover() },
        )
        .on_hover_text(if enabled {
            "Play all"
        } else {
            "No videos in this folder"
        });
    let (tint, icon) = match f.name.to_ascii_lowercase().as_str() {
        "desktop" => (Color32::from_rgb(64, 98, 204), "desktop"),
        "downloads" => (Color32::from_rgb(185, 113, 40), "download"),
        "music" => (Color32::from_rgb(136, 82, 195), "folder"),
        _ if !f.path.is_absolute() => (Color32::from_rgb(39, 138, 148), "remote-wifi"),
        _ => (Color32::from_rgb(47, 142, 109), "folder"),
    };
    let p = ui.painter();
    let hover = body.hovered() || body.has_focus();
    let (wash, base) = match icon {
        "desktop" => (Color32::from_rgb(46, 77, 103), Color32::from_rgb(27, 34, 30)),
        "download" => (Color32::from_rgb(93, 80, 39), Color32::from_rgb(24, 25, 25)),
        _ => (
            tint.lerp_to_gamma(Color32::from_rgb(29, 34, 32), 0.61),
            Color32::from_rgb(24, 26, 26),
        ),
    };
    let wash = if hover {
        wash.lerp_to_gamma(tint, 0.23)
    } else {
        wash
    };
    p.add(surface(r, 23., (wash, base), false));
    p.rect_stroke(
        r,
        23,
        Stroke::new(1., Color32::from_white_alpha(if hover { 80 } else { 32 })),
        egui::StrokeKind::Inside,
    );
    p.rect_filled(badge, 15, tint);
    if icon == "download" {
        let c = badge.center();
        let stroke = Stroke::new(2., Color32::WHITE);
        p.line_segment([c - vec2(0., 10.), c + vec2(0., 5.)], stroke);
        p.add(egui::Shape::line(
            vec![c - vec2(6., 1.), c + vec2(0., 5.), c + vec2(6., -1.)],
            stroke,
        ));
        p.line_segment([c + vec2(-10., 10.), c + vec2(10., 10.)], stroke);
    } else {
        crate::icons::paint_asset(
            p,
            Rect::from_center_size(badge.center(), vec2(25., 25.)),
            icon,
            Color32::WHITE,
        );
    }
    if more.hovered() || more.has_focus() {
        p.rect_filled(dots, 10, Color32::from_white_alpha(22));
    }
    crate::icons::paint_asset(p, dots.shrink(8.), "dots-three", Color32::WHITE);
    let available = play.left() - r.left() - pad - 10.;
    let name = heading(ui, if r.width() < 275. { 18. } else { 21. });
    let text = truncate_text_exact(p, &f.name, name.clone(), available);
    p.text(
        pos2(r.left() + pad, play.top() + 10.),
        Align2::LEFT_CENTER,
        text,
        name,
        Color32::WHITE,
    );
    let mut meta = video_count(f.kids.len());
    if f.bytes > 0 {
        meta.push_str(&format!(" · {}", crate::shell::format_file_size(f.bytes)));
    }
    let font = FontId::proportional(13.5);
    p.text(
        pos2(r.left() + pad, play.bottom() - 8.),
        Align2::LEFT_CENTER,
        truncate_text_exact(p, &meta, font.clone(), available),
        font,
        Color32::from_white_alpha(165),
    );
    let c = play.center();
    let hot = enabled && (play_btn.hovered() || play_btn.has_focus());
    if enabled && play_btn.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    p.circle_filled(
        c,
        if hot { 23. } else { 22. },
        if enabled {
            Color32::WHITE
        } else {
            Color32::from_white_alpha(45)
        },
    );
    p.add(egui::Shape::convex_polygon(
        vec![c + vec2(-3.5, -6.), c + vec2(6., 0.), c + vec2(-3.5, 6.)],
        Color32::from_rgb(16, 16, 17),
        Stroke::NONE,
    ));
    crate::pc_selection::target(ui, &body, &f.path, t.accent, action);
    if more.clicked() || body.secondary_clicked() || more.secondary_clicked() {
        state.context_menu = Some(FolderContextMenu {
            path: f.path.clone(),
            position: if more.clicked() {
                dots.left_bottom()
            } else {
                body.interact_pointer_pos().unwrap_or(dots.left_bottom())
            },
            is_root: f.is_root,
        });
    } else if enabled && play_btn.clicked() {
        *action = ShellAction::PlayFolder(f.kids.iter().map(|m| m.file_path.clone().into()).collect());
    } else if body.clicked() && !play_btn.contains_pointer() {
        state.navigate_this_pc(Some(f.path.clone()));
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::unique("valor_this_pc_main_view"), false));
        *action = ShellAction::SelectFolder(f.path.clone());
    }
}

pub(crate) fn drop_tile(ui: &Ui, face: Rect, action: &mut ShellAction) {
    let r = face.shrink(1.);
    let radius = 22.;
    let response = ui
        .interact(r, ui.scope_id().with("drop_folder"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let ink = Color32::from_rgb(153, 216, 192);
    if response.hovered() {
        p.rect_filled(r, 22, Color32::from_white_alpha(12));
    }
    let mut outline = Vec::new();
    for (i, c) in [
        r.left_top() + vec2(radius, radius),
        r.right_top() + vec2(-radius, radius),
        r.right_bottom() - vec2(radius, radius),
        r.left_bottom() + vec2(radius, -radius),
    ]
    .into_iter()
    .enumerate()
    {
        for j in 0..=8 {
            let a = (2. + i as f32 + j as f32 / 8.) * std::f32::consts::FRAC_PI_2;
            outline.push(c + vec2(a.cos(), a.sin()) * radius);
        }
    }
    outline.push(outline[0]);
    p.extend(egui::Shape::dashed_line(
        &outline,
        Stroke::new(1., ink.gamma_multiply(0.42)),
        3.,
        3.,
    ));
    crate::icons::paint_asset(
        p,
        Rect::from_center_size(r.center() - vec2(0., 15.), vec2(27., 27.)),
        "plus",
        ink,
    );
    p.text(
        r.center() + vec2(0., 24.),
        Align2::CENTER_CENTER,
        "Drop a folder here",
        FontId::proportional(14.),
        Color32::from_rgb(161, 165, 163),
    );
    if response.clicked() {
        *action = ShellAction::AddFolderPicker;
    }
    if response.contains_pointer() {
        let dirs = ui.input_mut(|i| {
            if i.raw.dropped_files.iter().all(|f| f.path().is_dir()) {
                i.raw
                    .dropped_files
                    .drain(..)
                    .map(|f| f.path().to_owned())
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            }
        });
        if !dirs.is_empty() {
            *action = ShellAction::AddDroppedFolders(dirs);
        }
    }
}

pub(super) fn folder(
    ui: &mut Ui,
    r: Rect,
    h: f32,
    folder: &CachedFolderCard,
    state: &mut ShellState,
    t: &ShellTokens,
    action: &mut ShellAction,
) {
    let id = ui.scope_id().with(("pc_folder", &folder.path));
    let n = folder.kids.len();
    let mut meta = format!("{n} video{}", if n == 1 { "" } else { "s" });
    let size = crate::shell::format_file_size(folder.bytes);
    if !size.is_empty() {
        meta.push_str(&format!(" · {size}"));
    }
    let resp = ui
        .interact(r, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(format!("{}\n{meta}", folder.path.display()));
    let face = crate::motion::reveal(ui, Rect::from_min_size(r.min, vec2(r.width(), h)));
    folder_art(ui, face, &folder.name, resp.hovered() || resp.has_focus());
    let y = face.bottom() + 15.;
    let dots = Rect::from_center_size(pos2(r.right() - 13., y), vec2(26., 22.));
    let more = ui
        .interact(dots, id.with("more"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Folder options");
    if more.hovered() {
        ui.painter().rect_filled(dots, 6, t.hover_fill);
    }
    crate::icons::paint_asset(
        ui.painter(),
        dots.shrink2(vec2(4., 2.)),
        "dots-three",
        t.text_secondary,
    );
    let font = FontId::proportional(16.);
    let label = truncate_text_exact(ui.painter(), &folder.name, font.clone(), r.width() - 32.);
    ui.painter().text(
        pos2(r.left(), y),
        Align2::LEFT_CENTER,
        label,
        font,
        t.text_primary,
    );
    ui.painter().text(
        pos2(r.left(), y + 14.),
        Align2::LEFT_TOP,
        meta,
        FontId::proportional(13.),
        t.text_muted,
    );
    crate::pc_selection::target(ui, &resp, &folder.path, t.accent, action);
    if more.clicked() || resp.secondary_clicked() {
        state.context_menu = Some(FolderContextMenu {
            path: folder.path.clone(),
            position: if more.clicked() {
                dots.left_bottom() + vec2(0., 6.)
            } else {
                resp.interact_pointer_pos().unwrap_or(dots.left_bottom())
            },
            is_root: folder.is_root,
        });
    } else if resp.clicked() {
        state.navigate_this_pc(Some(folder.path.clone()));
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::unique("valor_this_pc_main_view"), false));
        *action = ShellAction::SelectFolder(folder.path.clone());
    }
}

#[test]
fn this_pc_overview_wraps_without_clipping() {
    for (width, expected) in [(320., 1), (700., 2), (1040., 3), (1600., 5)] {
        let (columns, cell, gap) = grid(width);
        assert_eq!(columns, expected);
        assert!(columns as f32 * (cell + gap) - gap <= width + 0.1);
    }
    assert_eq!(summary(&[]), "0 folders · 0 videos");
}
