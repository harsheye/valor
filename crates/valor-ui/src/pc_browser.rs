use crate::{
    shell::ShellAction,
    shell_state::{CachedFolderCard, FolderContextMenu, ShellState},
    shell_tokens::ShellTokens,
    ui_helpers::truncate_text_exact,
};
use egui::{
    pos2, vec2, Align2, Color32, CursorIcon, FontId, Id, Rect, Sense, Stroke, Ui,
};

pub(crate) const DEVICE_NAME: &str = if cfg!(target_os = "macos") {
    "This Mac"
} else {
    "This PC"
};

pub(super) fn header(ui: &mut Ui, state: &mut ShellState, t: &ShellTokens) -> ShellAction {
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
    let mut action = ShellAction::None;

    let title = state
        .selected_folder
        .as_ref()
        .map(|f| state.server_folder_title(Some(f.as_path())))
        .unwrap_or_else(|| DEVICE_NAME.to_string());
    let add_w = 124.;
    let switch_w = 66.;
    let right_reserved = add_w + switch_w + 16.;
    let has_parent = state.selected_folder.is_some();
    let title_offset = if has_parent { 28. } else { 0. };
    let max_title_w = (bar.width() - title_offset - right_reserved).max(40.);
    let title_disp = truncate_text_exact(
        ui.painter(),
        &title,
        FontId::proportional(24.),
        max_title_w,
    );
    let title_galley = ui.painter().layout_no_wrap(title_disp, FontId::proportional(24.), t.text_primary);
    if has_parent {
        let hit_w = (title_offset + title_galley.size().x + 12.).min(bar.width() - right_reserved);
        let hit_r = Rect::from_min_size(pos2(bar.left(), bar.center().y - 18.), vec2(hit_w, 36.));
        let up_resp = ui
            .interact(hit_r, ui.scope_id().with("pc_parent_up"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Parent folder");
        let icon_col = if up_resp.hovered() { t.text_primary } else { t.text_secondary };
        let title_col = if up_resp.hovered() { t.accent } else { t.text_primary };
        crate::icons::paint_asset(
            ui.painter(),
            Rect::from_center_size(pos2(bar.left() + 10., bar.center().y), vec2(16., 16.)),
            "caret-left",
            icon_col,
        );
        ui.painter().galley(
            pos2(bar.left() + title_offset, bar.center().y - title_galley.size().y * 0.5),
            title_galley,
            title_col,
        );
        if up_resp.clicked() {
            if let Some(target) = state.go_up_this_pc() {
                ui.ctx().data_mut(|d| {
                    d.insert_temp(Id::unique("valor_this_pc_main_view"), target.is_none());
                });
                if let Some(p) = target {
                    action = ShellAction::SelectFolder(p);
                }
            }
        }
    } else {
        ui.painter().galley(
            pos2(bar.left(), bar.center().y - title_galley.size().y * 0.5),
            title_galley,
            t.text_primary,
        );
    }

    let add_r = Rect::from_min_size(pos2(bar.right() - add_w, bar.center().y - 17.), vec2(add_w, 34.));
    let add_resp = ui
        .interact(add_r, ui.scope_id().with("add_root"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().rect_filled(
        add_r,
        9,
        if add_resp.hovered() {
            t.accent_hover
        } else {
            t.accent
        },
    );
    crate::icons::paint_asset(
        ui.painter(),
        Rect::from_center_size(add_r.left_center() + vec2(18., 0.), vec2(15., 15.)),
        "plus",
        t.text_on_accent,
    );
    ui.painter().text(
        add_r.center() + vec2(9., 0.),
        Align2::CENTER_CENTER,
        "Add folder",
        FontId::proportional(13.5),
        t.text_on_accent,
    );
    if add_resp.clicked() {
        action = ShellAction::AddFolderPicker;
    }

    let modes = [
        (crate::shell_state::ThisPcViewMode::Details, "Details (List)"),
        (crate::shell_state::ThisPcViewMode::Icons, "Icons (Grid)"),
    ];
    let switch_r = Rect::from_min_size(pos2(add_r.left() - switch_w - 10., bar.center().y - 16.), vec2(switch_w, 32.));
    ui.painter().rect_filled(switch_r, 8, Color32::from_white_alpha(10));
    for (idx, (mode, tip)) in modes.iter().enumerate() {
        let br = Rect::from_min_size(
            pos2(switch_r.left() + 3. + idx as f32 * 30., switch_r.top() + 3.),
            vec2(28., 26.),
        );
        let resp = ui
            .interact(br, ui.scope_id().with(("pc_mode_hdr", idx)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(*tip);
        let active = state.this_pc_view == *mode;
        if active {
            ui.painter().rect_filled(br, 6, t.selected_fill);
        } else if resp.hovered() {
            ui.painter().rect_filled(br, 6, t.hover_fill);
        }
        let ic = if active { t.text_primary } else { t.text_secondary };
        let c = br.center();
        let st = Stroke::new(1.3, ic);
        match mode {
            crate::shell_state::ThisPcViewMode::Details => {
                for row in [-4.0_f32, 0.0, 4.0] {
                    ui.painter().rect_filled(
                        Rect::from_center_size(pos2(c.x - 4.5, c.y + row), vec2(2.2, 2.2)),
                        0,
                        ic,
                    );
                    ui.painter().line_segment(
                        [pos2(c.x - 1.0, c.y + row), pos2(c.x + 6.0, c.y + row)],
                        st,
                    );
                }
            }
            crate::shell_state::ThisPcViewMode::Icons => {
                for (dx, dy) in [(-3.2, -3.2), (3.2, -3.2), (-3.2, 3.2), (3.2, 3.2)] {
                    ui.painter().rect_stroke(
                        Rect::from_center_size(pos2(c.x + dx, c.y + dy), vec2(4.6, 4.6)),
                        1,
                        st,
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }
        if resp.clicked() {
            state.this_pc_view = *mode;
            match mode {
                crate::shell_state::ThisPcViewMode::Details => {
                    state.library_view = crate::view_models::ViewMode::List;
                }
                crate::shell_state::ThisPcViewMode::Icons => {
                    state.library_view = crate::view_models::ViewMode::Grid;
                }
            }
        }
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
    let vlc = ui.data(|data| data.get_temp::<bool>(egui::Id::unique("vlc_folder_appearance"))).unwrap_or(false);
    let mut pair = if vlc {
        (Color32::from_rgb(36, 89, 77), Color32::from_rgb(15, 32, 29))
    } else { colors(name) };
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
    let netflix = crate::more::netflix(ui.ctx());
    if netflix {
        folder_options(ui, &more, f, action);
    } else {
        crate::icons::paint_asset(p, dots.shrink(8.), "dots-three", Color32::WHITE);
    }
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
    if (!netflix && more.clicked()) || body.secondary_clicked() || more.secondary_clicked() {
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
    let netflix = crate::more::netflix(ui.ctx());
    if netflix {
        folder_options(ui, &more, folder, action);
    } else {
        crate::icons::paint_asset(ui.painter(), dots.shrink2(vec2(4., 2.)), "dots-three", t.text_secondary);
    }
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
    if (!netflix && more.clicked()) || resp.secondary_clicked() {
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

pub(crate) fn folder_actions(
    path: &std::path::Path,
    is_root: bool,
    has_videos: bool,
) -> Vec<(&'static str, u8)> {
    let mut items = vec![
        ("Scan this folder", 1),
        ("Share to Network…", 5),
        (
            if cfg!(target_os = "macos") {
                "Show in Finder"
            } else {
                "Open in Explorer"
            },
            2,
        ),
    ];
    if path.is_absolute() {
        items.push(("Exclude subfolder…", 8));
    }
    if is_root {
        items.push(("Remove from library", 3));
    } else {
        items.push(("Exclude from library", 4));
    }
    if has_videos {
        items.splice(0..0, [("Play all", 6), ("Add to Queue", 7)]);
    }
    items
}

pub(crate) fn dispatch_folder_action(
    id: u8,
    path: &std::path::Path,
    folder: Option<&CachedFolderCard>,
    action: &mut ShellAction,
) {
    match id {
        6 | 7 => {
            if let Some(f) = folder {
                let paths: Vec<_> = f
                    .kids
                    .iter()
                    .map(|m| std::path::PathBuf::from(&m.file_path))
                    .collect();
                *action = if id == 6 && paths.len() == 1 {
                    ShellAction::PlayMedia(paths[0].clone())
                } else {
                    ShellAction::EnqueueMedia(paths)
                };
            }
        }
        1 => *action = ShellAction::ScanFolder(path.to_owned()),
        2 => *action = ShellAction::OpenInExplorer(path.to_owned()),
        3 => *action = ShellAction::RemoveFolder(path.to_owned()),
        8 => *action = ShellAction::ExcludeSubfolderInRoot(path.to_owned()),
        4 => *action = ShellAction::ExcludeSubfolder(path.to_owned()),
        5 => {
            *action = ShellAction::QuickSharePath {
                scope_kind: "folder".to_string(),
                target_path: path.display().to_string(),
            };
        }
        _ => {}
    }
}

fn folder_options(
    ui: &Ui,
    button: &egui::Response,
    folder: &CachedFolderCard,
    action: &mut ShellAction,
) {
    let has_videos = !folder.kids.is_empty();
    let count = 4 + usize::from(folder.path.is_absolute()) + 2 * usize::from(has_videos);
    crate::more::actions(ui, button, 222., count as f32 * 38., |menu| {
        for (label, id) in folder_actions(&folder.path, folder.is_root, has_videos) {
            if crate::more::row(menu, crate::more::icon(label), label) {
                dispatch_folder_action(id, &folder.path, Some(folder), action);
                menu.close();
            }
        }
    });
}

#[test]
fn netflix_root_folder_actions_stay_attached_and_scan() {
    let ctx = egui::Context::default();
    crate::cnx_theme::install_cnx_fonts(&ctx);
    crate::icons::Icon::set_theme(&ctx, "netflix");
    let tokens = ShellTokens::from_skin_id("netflix");
    let mut state = ShellState::new();
    state.settings.skin_id = "netflix".into();
    let card = CachedFolderCard {
        name: "Downloads".into(), path: std::env::temp_dir(), is_root: true,
        kids: vec![], bytes: 0,
    };
    let r = Rect::from_min_size(pos2(80., 40.), vec2(300., 200.));
    let dots = pos2(r.right()-30.6, r.top()+44.1);
    let mut scan = None;
    for frame in 0..9 {
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO,vec2(800.,600.))),
            time: Some(frame as f64 * 0.2), ..Default::default()
        };
        let pos = scan.unwrap_or(dots);
        input.events.push(egui::Event::PointerMoved(pos));
        if matches!(frame, 1 | 2 | 7 | 8) {
            input.events.push(egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed: frame == 1 || frame == 7,
                modifiers: Default::default(),
            });
        }
        let mut action = ShellAction::None;
        let mut out = ctx.run_ui(input, |ui| {
            root_card(ui, r, &card, &mut state, &tokens, &mut action);
        });
        out.textures_delta.clear();
        assert!(state.context_menu.is_none());
        if frame == 5 {
            scan = out.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == "Scan this folder" =>
                    Some(t.pos + t.galley.size() * 0.5),
                _ => None,
            });
            let row = scan.expect("missing folder actions");
            assert!(out.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Rect(s) if s.fill == crate::more::LIST_BG && s.rect.contains(dots) && s.rect.contains(row))));
        }
        if frame == 8 { assert_eq!(action, ShellAction::ScanFolder(card.path.clone())); }
    }
}
