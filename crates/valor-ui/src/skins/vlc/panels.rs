use super::*;
use crate::shell::ShellAction;
use egui::{pos2, vec2, RichText};
use valor_player::PlayerCommand as Cmd;

pub(super) const EQ_PRESETS: &[(&str, [f32; 10])] = &[
    ("None", [0.; 10]),
    ("Flat", [0.; 10]),
    ("Classical", [0., 0., 0., 0., 0., 0., -3., -3., -3., -4.]),
    ("Club", [0., 0., 3., 2., 2., 2., 1., 0., 0., 0.]),
    ("Dance", [4., 3., 1., 0., 0., -2., -3., -3., 0., 0.]),
    ("Full bass", [5., 5., 5., 3., 1., -2., -4., -5., -5., -5.]),
    (
        "Full bass & treble",
        [4., 3., 0., -3., -2., 1., 4., 5., 6., 6.],
    ),
    ("Full treble", [-5., -5., -5., -2., 1., 5., 7., 7., 7., 8.]),
    ("Headphones", [2., 5., 3., -1., -1., 1., 2., 4., 6., 7.]),
    ("Rock", [4., 2., -2., -3., -1., 2., 4., 5., 5., 5.]),
    ("Pop", [-1., 2., 3., 4., 2., 0., -1., -1., -1., -1.]),
];

pub(super) const ACCENT_SWATCHES: [(&str, [u8; 3]); 9] = [
    ("Orange", [211, 121, 24]),
    ("Red", [171, 62, 40]),
    ("Ochre", [146, 119, 22]),
    ("Green", [24, 126, 52]),
    ("Teal", [24, 125, 148]),
    ("Blue", [32, 76, 160]),
    ("Purple", [101, 50, 180]),
    ("Pink", [173, 62, 125]),
    ("Gray", [128, 128, 128]),
];

pub(super) fn close_icon_button(ui: &mut Ui, pal: &VlcPalette) -> bool {
    let (cr, cresp) = ui.allocate_exact_size(vec2(28., 28.), Sense::click());
    if cresp.hovered() {
        ui.painter().rect_filled(cr, 6, pal.hover);
    }
    draw_vlc_icon(
        ui.painter(),
        cr.center(),
        16.,
        1.5,
        if cresp.hovered() {
            pal.text_primary
        } else {
            pal.icon_default
        },
        VlcIcon::Close,
    );
    cresp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(crate::tr("Close"))
        .clicked()
}

fn borderless_icon_button(
    ui: &mut Ui,
    pal: &VlcPalette,
    icon: VlcIcon,
    size: f32,
    active: bool,
    tip: &str,
) -> bool {
    let (br, resp) = ui.allocate_exact_size(vec2(26., 26.), Sense::click());
    if resp.hovered() || active {
        ui.painter()
            .rect_filled(br, 5, if active { pal.accent_soft } else { pal.hover });
    }
    draw_vlc_icon(
        ui.painter(),
        br.center(),
        size,
        1.5,
        if active {
            pal.accent
        } else if resp.hovered() {
            pal.text_primary
        } else {
            pal.icon_default
        },
        icon,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip)
        .clicked()
}

fn sidebar_action_row(ui: &mut Ui, pal: &VlcPalette, icon: VlcIcon, label: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 6, pal.hover);
    }
    draw_vlc_icon(
        ui.painter(),
        r.left_center() + vec2(12., 0.),
        16.,
        1.5,
        if resp.hovered() {
            pal.text_primary
        } else {
            pal.text_secondary
        },
        icon,
    );
    ui.painter().text(
        r.left_center() + vec2(32., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.),
        if resp.hovered() {
            pal.text_primary
        } else {
            pal.text_secondary
        },
    );
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

struct SidebarTiles {
    width: f32,
    columns: usize,
    count: usize,
}

fn sidebar_items(ui: &mut Ui, tiles: bool, columns: usize, items: impl FnOnce(&mut Ui, &mut Option<SidebarTiles>)) {
    if tiles {
        let gap = 8.;
        let width = ((ui.available_width() - 12. - gap * (columns - 1) as f32) / columns as f32).floor().max(1.);
        egui::Grid::new(ui.next_auto_id()).num_columns(columns).min_col_width(width)
            .max_col_width(width).spacing(vec2(gap, gap)).show(ui, |ui| {
                items(ui, &mut Some(SidebarTiles { width, columns, count: 0 }));
            });
    } else {
        items(ui, &mut None);
    }
}

#[test]
fn sidebar_tiles_wrap_across_the_drawer() {
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        ui.set_width(360.);
        let pal = palette(ui);
        let mut rects = Vec::new();
        sidebar_items(ui, true, 2, |ui, tiles| {
            for title in ["One", "Two", "Three"] {
                sidebar_media_row(ui, tiles, &pal, title, VlcIcon::Music, title, 0., false, |_| {});
                rects.push(ui.min_rect());
            }
        });
        assert!(rects[1].right() > rects[0].right());
        assert_eq!(rects[0].bottom(), rects[1].bottom());
        assert!(rects[2].bottom() > rects[1].bottom());
        sidebar_items(ui, true, 1, |ui, tiles| {
            let width = tiles.as_ref().unwrap().width;
            let mut bottom = ui.cursor().top();
            for title in ["First playlist", "Second playlist"] {
                sidebar_media_row(ui, tiles, &pal, title, VlcIcon::Playlist, title, 0., true, |_| {});
                assert!((ui.min_rect().width() - width).abs() < 1.);
                assert!(ui.min_rect().bottom() > bottom);
                bottom = ui.min_rect().bottom();
            }
        });
    });
    out.textures_delta.clear();
}

fn sidebar_media_row(
    ui: &mut Ui,
    tiles: &mut Option<SidebarTiles>,
    pal: &VlcPalette,
    id: impl std::hash::Hash + std::fmt::Debug,
    icon: VlcIcon,
    title: &str,
    progress: f32,
    is_folder: bool,
    on_menu: impl FnOnce(&mut Ui),
) -> bool {
    let tile = tiles.is_some();
    let size = if let Some(grid) = tiles {
        if grid.count > 0 && grid.count % grid.columns == 0 { ui.end_row(); }
        grid.count += 1;
        vec2(grid.width, 76.)
    } else {
        vec2(ui.available_width(), if is_folder { 28. } else { 32. })
    };
    let (row, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = ui.rect_contains_pointer(row);
    let menu_id = ui.make_persistent_id(id).with("ctx");
    let menu_open = egui::Popup::is_id_open(ui.ctx(), menu_id);
    if hovered || menu_open || resp.has_focus() {
        ui.painter().rect_filled(row, 6, pal.hover);
    } else if tile {
        ui.painter().rect_filled(row, 6, pal.card);
    }
    if tile {
        draw_vlc_icon(ui.painter(), row.center() - vec2(0., 10.), 24., 1.5, pal.icon_default, icon);
        if progress > 0. {
            ui.painter().hline(row.left()..=row.left() + row.width() * progress.clamp(0., 1.), row.bottom()-2., Stroke::new(2., pal.accent));
        }
    } else if is_folder {
        draw_vlc_icon(
            ui.painter(),
            row.left_center() + vec2(14., 0.),
            22.,
            1.5,
            if hovered {
                pal.text_primary
            } else {
                pal.icon_default
            },
            icon,
        );
    } else {
        let thumb = Rect::from_center_size(row.left_center() + vec2(14., 0.), vec2(22., 20.));
        ui.painter().rect_filled(thumb, 4, pal.card);
        draw_vlc_icon(
            ui.painter(),
            thumb.center(),
            20.,
            1.5,
            if progress > 0.01 {
                pal.accent
            } else {
                pal.icon_default
            },
            icon,
        );
        if progress > 0.01 {
            let bar = Rect::from_min_max(
                pos2(thumb.left(), thumb.bottom() - 2.),
                pos2(
                    thumb.left() + thumb.width() * progress.clamp(0., 1.),
                    thumb.bottom(),
                ),
            );
            ui.painter().rect_filled(bar, 1, pal.accent);
        }
    }
    let text_right = row.right() - if hovered || menu_open { 28. } else { 8. };
    let galley = crate::cnx_player::elide_middle(
        ui.ctx(),
        title,
        FontId::proportional(12.5),
        if tile { (row.width() - 10.).max(1.) } else { (text_right - (row.left() + 32.)).max(20.) },
    );
    ui.painter().galley(
        if tile { pos2(row.center().x - galley.size().x * 0.5, row.bottom() - 24.) } else { pos2(row.left() + 32., row.center().y - galley.size().y * 0.5) },
        galley,
        if hovered || menu_open {
            pal.text_primary
        } else {
            pal.text_secondary
        },
    );
    if hovered || menu_open {
        let mr = Rect::from_center_size(row.right_center() - vec2(14., 0.), vec2(22., 22.));
        let mresp = ui
            .interact(mr, menu_id.with("btn"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        draw_vlc_icon(
            ui.painter(),
            mr.center(),
            14.,
            1.5,
            if mresp.hovered() || menu_open {
                pal.text_primary
            } else {
                pal.text_secondary
            },
            VlcIcon::Menu,
        );
        egui::Popup::menu(&mresp)
            .id(menu_id)
            .frame(bar::menu_frame(pal))
            .show(|ui| {
                bar::menu_style(ui);
                ui.set_width(214.);
                on_menu(ui);
            });
    }
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

pub(super) fn accent_button(ui: &mut Ui, pal: &VlcPalette, label: &str, enabled: bool) -> bool {
    let fill = if enabled { pal.accent } else { pal.card };
    let fg = if enabled {
        pal.on_accent
    } else {
        pal.text_muted
    };
    let btn = egui::Button::new(RichText::new(label).color(fg).strong())
        .fill(fill)
        .corner_radius(6)
        .min_size(vec2(74., 30.));
    ui.add_enabled(enabled, btn)
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked()
}

pub(super) fn accent_swatch_row(ui: &mut Ui, pal: &VlcPalette, accent: &mut Option<[u8; 3]>) {
    let step = 32.0_f32;
    let total_w = ACCENT_SWATCHES.len() as f32 * step - 6.0;
    let (row_rect, _) = ui.allocate_exact_size(vec2(total_w, 26.), Sense::hover());
    for (idx, &(label, rgb)) in ACCENT_SWATCHES.iter().enumerate() {
        let selected = accent.unwrap_or([211, 121, 24]) == rgb;
        let [r, g, b] = rgb;
        let rect = Rect::from_min_size(
            pos2(row_rect.left() + idx as f32 * step, row_rect.top()),
            vec2(26., 26.),
        );
        let resp = ui.interact(
            rect,
            ui.next_auto_id().with(("vlc_accent_swatch", label)),
            Sense::click(),
        );
        ui.skip_ahead_auto_ids(1);
        let inner = rect.shrink(3.);
        ui.painter()
            .rect_filled(inner, 4, Color32::from_rgb(r, g, b));
        if selected || resp.hovered() {
            ui.painter().rect_stroke(
                rect,
                6,
                Stroke::new(
                    if selected { 2. } else { 1. },
                    if selected {
                        pal.text_primary
                    } else {
                        pal.text_muted
                    },
                ),
                StrokeKind::Inside,
            );
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        if resp
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(label)
            .clicked()
        {
            *accent = Some(rgb);
        }
    }
}

fn music_album_key(entry: &data::Entry) -> String {
    entry
        .path
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Unknown Album".into())
}

fn music_artist_key(entry: &data::Entry) -> String {
    if let Some((artist, _)) = entry.title.split_once(" - ") {
        let a = artist.trim();
        if !a.is_empty() {
            return a.to_owned();
        }
    }
    entry
        .path
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Unknown Artist".into())
}

fn music_genre_key(entry: &data::Entry) -> String {
    let hay = format!("{} {}", entry.path.display(), entry.title).to_ascii_lowercase();
    for (kw, label) in [
        ("rock", "Rock"),
        ("jazz", "Jazz"),
        ("pop", "Pop"),
        ("classical", "Classical"),
        ("electronic", "Electronic"),
        ("edm", "Electronic"),
        ("ambient", "Ambient"),
        ("hip hop", "Hip-Hop"),
        ("hiphop", "Hip-Hop"),
        ("rap", "Hip-Hop"),
        ("soundtrack", "Soundtrack"),
        ("ost", "Soundtrack"),
        ("lofi", "Lo-Fi"),
        ("metal", "Metal"),
        ("folk", "Folk"),
        ("blues", "Blues"),
        ("indie", "Indie"),
    ] {
        if hay.contains(kw) {
            return label.to_owned();
        }
    }
    "Uncategorized".into()
}

pub(super) fn saved_playlists(
    ui: &mut Ui,
    c: &mut PlayerController<'_>,
    s: &mut VlcState,
    rect: Rect,
) {
    let pal = palette(ui);
    let rail_w = 46.;
    let rail_rect = Rect::from_min_max(rect.min, pos2(rect.left() + rail_w, rect.bottom()));
    let drawer_rect = Rect::from_min_max(pos2(rail_rect.right(), rect.top()), rect.max);

    ui.painter().rect_filled(rail_rect, 0, pal.sidebar_bg);
    ui.painter().vline(
        rail_rect.right(),
        rail_rect.y_range(),
        Stroke::new(1., pal.divider),
    );
    ui.painter().rect_filled(drawer_rect, 0, pal.surface);
    ui.painter().vline(
        drawer_rect.right(),
        drawer_rect.y_range(),
        Stroke::new(1., pal.divider),
    );

    let mut rail_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("vlc_sidebar_rail")
            .max_rect(rail_rect.shrink2(vec2(4., 10.)))
            .layout(egui::Layout::top_down(egui::Align::Center)),
    );
    rail_ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 8.;
        for (idx, icon, tip) in [
            (255u8, VlcIcon::Home, crate::tr("Home")),
            (1, VlcIcon::Videos, crate::tr("Videos")),
            (2, VlcIcon::Music, crate::tr("Music")),
            (3, VlcIcon::Network, crate::tr("Network")),
            (0, VlcIcon::Playlist, crate::tr("Playlists")),
            (4, VlcIcon::Recent, "Recent"),
        ] {
            let active = s.sidebar_section == idx;
            let (br, resp) = ui.allocate_exact_size(vec2(34., 32.), Sense::click());
            if active {
                ui.painter().rect_filled(
                    Rect::from_min_size(pos2(rail_rect.left() + 2., br.top() + 5.), vec2(3., 22.)),
                    2,
                    pal.accent,
                );
                ui.painter().rect_filled(br, 6, pal.accent_soft);
            } else if resp.hovered() {
                ui.painter().rect_filled(br, 6, pal.hover);
            }
            draw_vlc_icon(
                ui.painter(),
                br.center(),
                24.,
                1.5,
                if active {
                    pal.accent
                } else if resp.hovered() {
                    pal.text_primary
                } else {
                    pal.icon_default
                },
                icon,
            );
            if resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(tip)
                .clicked()
                && s.sidebar_section != idx
            {
                s.sidebar_nav_back.push((
                    s.sidebar_section,
                    s.sidebar_folder.clone(),
                    s.sidebar_music_view,
                ));
                s.sidebar_nav_fwd.clear();
                s.sidebar_section = idx;
                s.sidebar_folder = None;
                s.sidebar_music_view = None;
                s.sidebar_music_group = None;
            }
        }
        ui.add_space(6.);
        let (ar, aresp) = ui.allocate_exact_size(vec2(34., 32.), Sense::click());
        if aresp.hovered() {
            ui.painter().rect_filled(ar, 6, pal.hover);
        }
        draw_vlc_icon(
            ui.painter(),
            ar.center(),
            24.,
            1.5,
            pal.icon_default,
            VlcIcon::Add,
        );
        if aresp
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Add folder or file")
            .clicked()
        {
            c.action_mut().vlc_action = Some(ShellAction::AddFolderPicker);
        }
    });

    let mut pane = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("vlc_saved_playlists")
            .max_rect(drawer_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    pane.set_clip_rect(drawer_rect);
    bar::theme(&mut pane);
    pane.spacing_mut().scroll.foreground_color = false;
    pane.spacing_mut().scroll.bar_outer_margin = 0.;
    pane.visuals_mut().widgets.inactive.bg_fill = pal.tokens.divider_bright;
    pane.visuals_mut().widgets.hovered.bg_fill = pal.tokens.fg_a3;
    egui::Frame::new()
        .fill(Color32::TRANSPARENT)
        .inner_margin(egui::Margin { left: 12, right: 1, top: 10, bottom: 10 })
        .show(&mut pane, |ui| {
            ui.set_min_size((drawer_rect.size() - vec2(13., 20.)).max(Vec2::ZERO));
            let section_name = match s.sidebar_section {
                255 => crate::tr("Home"),
                1 => crate::tr("Videos"),
                2 => crate::tr("Music"),
                3 => crate::tr("Network"),
                4 => "Recent",
                _ => crate::tr("Playlists"),
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                let can_back = !s.sidebar_nav_back.is_empty()
                    || s.sidebar_folder.is_some()
                    || s.sidebar_playlist.is_some()
                    || s.sidebar_music_view.is_some();
                if can_back && borderless_icon_button(ui, &pal, VlcIcon::Back, 15., false, "Back") {
                    if let Some(ref cur) = s.sidebar_folder.clone() {
                        if let Some(parent) = cur.parent() {
                            if c.ui_state()
                                .vlc_library
                                .folders
                                .iter()
                                .any(|f| cur.starts_with(f) && cur != f)
                            {
                                s.sidebar_nav_fwd.push((
                                    s.sidebar_section,
                                    s.sidebar_folder.clone(),
                                    s.sidebar_music_view,
                                ));
                                s.sidebar_folder = Some(parent.to_path_buf());
                            } else {
                                s.sidebar_nav_fwd.push((
                                    s.sidebar_section,
                                    s.sidebar_folder.clone(),
                                    s.sidebar_music_view,
                                ));
                                s.sidebar_folder = None;
                            }
                        } else {
                            s.sidebar_folder = None;
                        }
                    } else if s.sidebar_playlist.is_some() {
                        s.sidebar_playlist = None;
                    } else if s.sidebar_music_group.is_some() {
                        s.sidebar_music_group = None;
                    } else if s.sidebar_music_view.is_some() {
                        s.sidebar_music_view = None;
                    } else if let Some((prev_sec, prev_dir, prev_mus)) = s.sidebar_nav_back.pop() {
                        s.sidebar_nav_fwd.push((
                            s.sidebar_section,
                            s.sidebar_folder.clone(),
                            s.sidebar_music_view,
                        ));
                        s.sidebar_section = prev_sec;
                        s.sidebar_folder = prev_dir;
                        s.sidebar_music_view = prev_mus;
                    }
                } else if !can_back {
                    let (br, _) = ui.allocate_exact_size(vec2(26., 26.), Sense::hover());
                    draw_vlc_icon(
                        ui.painter(),
                        br.center(),
                        15.,
                        1.5,
                        pal.text_muted.gamma_multiply(0.45),
                        VlcIcon::Back,
                    );
                }
                let can_fwd = !s.sidebar_nav_fwd.is_empty();
                if can_fwd
                    && borderless_icon_button(ui, &pal, VlcIcon::Forward, 15., false, "Forward")
                {
                    if let Some((sec, dir, mus)) = s.sidebar_nav_fwd.pop() {
                        s.sidebar_nav_back.push((
                            s.sidebar_section,
                            s.sidebar_folder.clone(),
                            s.sidebar_music_view,
                        ));
                        s.sidebar_section = sec;
                        s.sidebar_folder = dir;
                        s.sidebar_music_view = mus;
                    }
                }
                ui.add_space(2.);
                let crumb = if let Some((_, ref pl_name)) = s.sidebar_playlist {
                    format!("Playlists  ›  {pl_name}")
                } else if let Some(ref dir) = s.sidebar_folder {
                    let name = dir
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    format!("{section_name}  ›  {name}")
                } else if let Some(mv) = s.sidebar_music_view {
                    let sub = match mv {
                        0 => "Songs",
                        1 => "Albums",
                        2 => "Artists",
                        _ => "Genres",
                    };
                    if let Some(ref grp) = s.sidebar_music_group {
                        format!("Music  ›  {sub}  ›  {grp}")
                    } else {
                        format!("Music  ›  {sub}")
                    }
                } else {
                    section_name.to_owned()
                };
                let avail_crumb = (ui.available_width() - 56.).max(40.);
                let cg = crate::cnx_player::elide_middle(
                    ui.ctx(),
                    &crumb,
                    FontId::proportional(13.5),
                    avail_crumb,
                );
                ui.label(RichText::new(cg.text()).size(13.5).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if borderless_icon_button(ui, &pal, VlcIcon::Open, 15., false, "Open library") {
                        c.exit();
                    }
                    let (mr, mresp) = ui.allocate_exact_size(vec2(26., 26.), Sense::click());
                    let mresp = mresp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text("Section options");
                    if mresp.hovered() {
                        ui.painter().rect_filled(mr, 5, pal.hover);
                    }
                    draw_vlc_icon(
                        ui.painter(),
                        mr.center(),
                        15.,
                        1.5,
                        pal.icon_default,
                        VlcIcon::Menu,
                    );
                    egui::Popup::menu(&mresp)
                        .frame(bar::menu_frame(&pal))
                        .show(|ui| {
                            bar::menu_style(ui);
                            ui.set_width(196.);
                            if bar::icon_menu_item(
                                ui,
                                "Add File",
                                VlcIcon::Add,
                                pal.icon_default,
                                "",
                            ) {
                                c.action_mut().vlc_action = Some(ShellAction::OpenFilePicker);
                            }
                            if bar::icon_menu_item(
                                ui,
                                "Add Folder",
                                VlcIcon::Folder,
                                pal.icon_default,
                                "",
                            ) {
                                c.action_mut().vlc_action = Some(ShellAction::AddFolderPicker);
                            }
                            if bar::icon_menu_item(
                                ui,
                                "Rescan Library",
                                VlcIcon::Refresh,
                                pal.accent,
                                "",
                            ) {
                                c.action_mut().vlc_action = Some(ShellAction::ScanAllFolders);
                            }
                            ui.separator();
                            if bar::icon_menu_item(
                                ui,
                                "Close Sidebar",
                                VlcIcon::Close,
                                pal.text_secondary,
                                "",
                            ) {
                                s.sidebar_open = false;
                            }
                        });
                });
            });

            let fmt_items = |n: usize| {
                if n == 1 {
                    "1 item".to_owned()
                } else {
                    format!("{n} items")
                }
            };
            let count_text = match s.sidebar_section {
                255 => fmt_items(
                    c.ui_state().vlc_library.files.len()
                        + c.ui_state().vlc_library.playlists.len()
                        + c.ui_state().vlc_library.folders.len(),
                ),
                1 => fmt_items(
                    c.ui_state()
                        .vlc_library
                        .files
                        .iter()
                        .filter(|e| !e.audio)
                        .count(),
                ),
                2 => {
                    if s.sidebar_music_view.is_none() {
                        "4 items".into()
                    } else {
                        fmt_items(
                            c.ui_state()
                                .vlc_library
                                .files
                                .iter()
                                .filter(|e| e.audio)
                                .count(),
                        )
                    }
                }
                3 => fmt_items(c.ui_state().vlc_library.network.len() + 2),
                4 => fmt_items(c.ui_state().vlc_library.recent.len()),
                _ => {
                    if let Some((ref open_id, _)) = s.sidebar_playlist {
                        let n = c
                            .ui_state()
                            .vlc_library
                            .playlist_items
                            .get(open_id)
                            .map_or(0, Vec::len);
                        fmt_items(n)
                    } else {
                        fmt_items(c.ui_state().vlc_library.playlists.len())
                    }
                }
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(count_text).size(11.5).color(pal.text_muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.;
                    if borderless_icon_button(
                        ui,
                        &pal,
                        VlcIcon::Search,
                        15.,
                        s.sidebar_search_open || !s.playlist_filter.is_empty(),
                        crate::tr("Search"),
                    ) {
                        s.sidebar_search_open = !s.sidebar_search_open;
                        if !s.sidebar_search_open {
                            s.playlist_filter.clear();
                        }
                    }
                    let (vr, vresp) = ui.allocate_exact_size(vec2(26., 26.), Sense::click());
                    let vresp = vresp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(if s.sidebar_grid {
                            "Switch to list view"
                        } else {
                            "Switch to grid view"
                        });
                    if vresp.hovered() {
                        ui.painter().rect_filled(vr, 5, pal.hover);
                    }
                    draw_vlc_icon(
                        ui.painter(),
                        vr.center(),
                        15.,
                        1.5,
                        if s.sidebar_grid {
                            pal.accent
                        } else {
                            pal.icon_default
                        },
                        if s.sidebar_grid {
                            VlcIcon::Grid
                        } else {
                            VlcIcon::List
                        },
                    );
                    if vresp.clicked() {
                        s.sidebar_grid = !s.sidebar_grid;
                    }
                    let (sr, sresp) = ui.allocate_exact_size(vec2(26., 26.), Sense::click());
                    let sresp = sresp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text("Sort options");
                    if sresp.hovered() {
                        ui.painter().rect_filled(sr, 5, pal.hover);
                    }
                    draw_vlc_icon(
                        ui.painter(),
                        sr.center(),
                        15.,
                        1.5,
                        if s.sidebar_sort != 0 {
                            pal.accent
                        } else {
                            pal.icon_default
                        },
                        VlcIcon::Sort,
                    );
                    egui::Popup::menu(&sresp)
                        .frame(bar::menu_frame(&pal))
                        .show(|ui| {
                            bar::menu_style(ui);
                            ui.set_width(210.);
                            for (idx, lbl) in [
                                (0u8, "Unwatched First"),
                                (1, "Watched First"),
                                (2, "Newest First"),
                                (3, "Oldest First"),
                                (4, "Title A-Z"),
                                (5, "Title Z-A"),
                                (6, "Artist A-Z"),
                                (7, "Artist Z-A"),
                                (8, "Album A-Z"),
                                (9, "Album Z-A"),
                            ] {
                                if bar::icon_menu_item(
                                    ui,
                                    lbl,
                                    VlcIcon::Sort,
                                    if s.sidebar_sort == idx {
                                        pal.accent
                                    } else {
                                        pal.text_muted
                                    },
                                    if s.sidebar_sort == idx { "✓" } else { "" },
                                ) {
                                    s.sidebar_sort = idx;
                                }
                            }
                        });
                });
            });
            ui.separator();
            if s.sidebar_search_open || !s.playlist_filter.is_empty() {
                ui.add(
                    egui::TextEdit::singleline(&mut s.playlist_filter)
                        .hint_text(crate::tr("Search"))
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(4.);
            }
            let query = s.playlist_filter.trim().to_lowercase();

            match s.sidebar_section {
                255 => {
                    let mut play_path = None;
                    let mut open_folder = None;
                    let mut play_playlist = None;
                    let lib_files = c.ui_state().vlc_library.files.clone();
                    let lib_recent = c.ui_state().vlc_library.recent.clone();
                    let lib_folders = c.ui_state().vlc_library.folders.clone();
                    let lib_playlists = c.ui_state().vlc_library.playlists.clone();
                    let mut go_section = None;
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 3.;
                        let cw: Vec<_> = lib_recent
                            .iter()
                            .filter(|e| !e.audio && e.progress > 0.0 && !e.watched)
                            .take(4)
                            .cloned()
                            .collect();
                        if !cw.is_empty() {
                            if ui
                                .horizontal(|ui| {
                                    ui.label(
                                        RichText::new(crate::tr("Continue Watching"))
                                            .size(12.5)
                                            .strong()
                                            .color(pal.text_primary),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            borderless_icon_button(
                                                ui,
                                                &pal,
                                                VlcIcon::ChevronRight,
                                                13.,
                                                false,
                                                "View recent",
                                            )
                                        },
                                    )
                                    .inner
                                })
                                .inner
                            {
                                go_section = Some(4u8);
                            }
                            sidebar_items(ui, s.sidebar_grid, 2, |ui, tiles| {
                                for entry in &cw {
                                    if sidebar_media_row(
                                        ui, tiles,
                                        &pal,
                                        ("home_cw", &entry.fingerprint),
                                        if valor_player::is_network_source(&entry.path) { VlcIcon::Network } else { VlcIcon::Play },
                                        &entry.title,
                                        entry.progress,
                                        false,
                                        |ui| {
                                            if bar::icon_menu_item(
                                                ui,
                                                crate::tr("Play"),
                                                VlcIcon::Play,
                                                pal.accent,
                                                "",
                                            ) {
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::PlayMedia(entry.path.clone()));
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Add to Queue",
                                                VlcIcon::Queue,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::EnqueueMedia(vec![entry
                                                        .path
                                                        .clone()]));
                                            }
                                        },
                                    ) {
                                        play_path = Some(entry.path.clone());
                                    }
                                }
                            });
                            ui.add_space(6.);
                        }
                        let listen: Vec<_> = lib_files
                            .iter()
                            .filter(|e| e.audio)
                            .take(3)
                            .cloned()
                            .collect();
                        if !listen.is_empty() {
                            ui.label(
                                RichText::new("Listen Again")
                                    .size(12.5)
                                    .strong()
                                    .color(pal.text_secondary),
                            );
                            sidebar_items(ui, s.sidebar_grid, 2, |ui, tiles| {
                                for entry in &listen {
                                    if sidebar_media_row(
                                        ui, tiles,
                                        &pal,
                                        ("home_la", &entry.fingerprint),
                                        if valor_player::is_network_source(&entry.path) { VlcIcon::Network } else { VlcIcon::Music },
                                        &entry.title,
                                        entry.progress,
                                        false,
                                        |ui| {
                                            if bar::icon_menu_item(
                                                ui,
                                                crate::tr("Play"),
                                                VlcIcon::Play,
                                                pal.accent,
                                                "",
                                            ) {
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::PlayMedia(entry.path.clone()));
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Add to Queue",
                                                VlcIcon::Queue,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::EnqueueMedia(vec![entry
                                                        .path
                                                        .clone()]));
                                            }
                                        },
                                    ) {
                                        play_path = Some(entry.path.clone());
                                    }
                                }
                            });
                            ui.add_space(6.);
                        }
                        if !lib_folders.is_empty() {
                            ui.label(
                                RichText::new("Frequently Visited Folders")
                                    .size(12.5)
                                    .strong()
                                    .color(pal.text_secondary),
                            );
                            let mut shown_dirs = lib_folders.clone();
                            if s.sidebar_sort == 5 {
                                shown_dirs.sort_by(|a, b| b.cmp(a));
                            } else if s.sidebar_sort == 4 {
                                shown_dirs.sort();
                            }
                            sidebar_items(ui, s.sidebar_grid, 2, |ui, tiles| {
                                for dir in shown_dirs
                                    .iter()
                                    .filter(|d| {
                                        query.is_empty()
                                            || d.to_string_lossy().to_lowercase().contains(&query)
                                    })
                                    .take(4)
                                {
                                    let name = dir.file_name().unwrap_or_default().to_string_lossy();
                                    if sidebar_media_row(
                                        ui, tiles,
                                        &pal,
                                        ("home_dir", dir),
                                        VlcIcon::Folder,
                                        name.as_ref(),
                                        0.,
                                        true,
                                        |ui| {
                                            if bar::icon_menu_item(
                                                ui,
                                                "Add Folder",
                                                VlcIcon::Folder,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::AddFolderPicker);
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Resync",
                                                VlcIcon::Refresh,
                                                pal.accent,
                                                "",
                                            ) {
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::ScanAllFolders);
                                            }
                                        },
                                    ) {
                                        open_folder = Some(dir.clone());
                                    }
                                }
                            });
                            ui.add_space(6.);
                        }
                        if !lib_playlists.is_empty() {
                            ui.label(
                                RichText::new("Frequently Visited Playlists")
                                    .size(12.5)
                                    .strong()
                                    .color(pal.text_secondary),
                            );
                            let mut shown_pls = lib_playlists.clone();
                            if s.sidebar_sort == 5 {
                                shown_pls
                                    .sort_by(|a, b| b.1.to_lowercase().cmp(&a.1.to_lowercase()));
                            } else if s.sidebar_sort == 4 {
                                shown_pls
                                    .sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
                            }
                            sidebar_items(ui, s.sidebar_grid, 2, |ui, tiles| {
                                for (id, name) in shown_pls
                                    .iter()
                                    .filter(|(_, n)| {
                                        query.is_empty() || n.to_lowercase().contains(&query)
                                    })
                                    .take(4)
                                {
                                    if sidebar_media_row(
                                        ui, tiles,
                                        &pal,
                                        ("home_pl", id),
                                        VlcIcon::Playlist,
                                        name,
                                        0.,
                                        true,
                                        |ui| {
                                            if bar::icon_menu_item(
                                                ui,
                                                crate::tr("Play"),
                                                VlcIcon::Play,
                                                pal.accent,
                                                "",
                                            ) {
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::PlayPlaylist(id.clone()));
                                            }
                                        },
                                    ) {
                                        play_playlist = Some(id.clone());
                                    }
                                }
                            });
                        }
                    });
                    if let Some(sec) = go_section {
                        s.sidebar_nav_back.push((
                            s.sidebar_section,
                            s.sidebar_folder.clone(),
                            s.sidebar_music_view,
                        ));
                        s.sidebar_section = sec;
                    } else if let Some(path) = play_path {
                        c.action_mut().vlc_action = Some(ShellAction::PlayMedia(path));
                    } else if let Some(dir) = open_folder {
                        s.sidebar_nav_back.push((
                            s.sidebar_section,
                            s.sidebar_folder.clone(),
                            s.sidebar_music_view,
                        ));
                        s.sidebar_section = 1;
                        s.sidebar_folder = Some(dir);
                    } else if let Some(id) = play_playlist {
                        c.action_mut().vlc_action = Some(ShellAction::PlayPlaylist(id));
                    }
                }
                1 => {
                    let lib = c.ui_state().vlc_library.clone();
                    let mut play_path = None;
                    let mut next_folder = None;
                    let mut pending_action = None;
                    let cur_dir = s.sidebar_folder.clone();
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        let (add_r, add_resp) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 32.),
                            Sense::click(),
                        );
                        let add_resp = add_resp.on_hover_cursor(CursorIcon::PointingHand);
                        if add_resp.hovered() {
                            ui.painter().rect_filled(add_r, 5, pal.hover);
                        }
                        draw_vlc_icon(
                            ui.painter(),
                            add_r.left_center() + vec2(14., 0.),
                            14.,
                            1.5,
                            pal.text_secondary,
                            VlcIcon::Add,
                        );
                        ui.painter().text(
                            add_r.left_center() + vec2(32., 0.),
                            Align2::LEFT_CENTER,
                            crate::tr("Add"),
                            FontId::proportional(13.),
                            pal.text_primary,
                        );
                        egui::Popup::menu(&add_resp)
                            .frame(bar::menu_frame(&pal))
                            .show(|ui| {
                                bar::menu_style(ui);
                                ui.set_width(220.);
                                if bar::icon_menu_item(
                                    ui,
                                    "Add folder to library…",
                                    VlcIcon::Folder,
                                    pal.icon_default,
                                    "",
                                ) {
                                    pending_action = Some(ShellAction::AddFolderPicker);
                                }
                                if bar::icon_menu_item(
                                    ui,
                                    "File…",
                                    VlcIcon::Video,
                                    pal.icon_default,
                                    "",
                                ) {
                                    pending_action = Some(ShellAction::OpenFilePicker);
                                }
                                if bar::icon_menu_item(
                                    ui,
                                    "Folder…",
                                    VlcIcon::Folder,
                                    pal.icon_default,
                                    "",
                                ) {
                                    pending_action = Some(ShellAction::AddFolderPicker);
                                }
                                if bar::icon_menu_item(
                                    ui,
                                    "Network stream…",
                                    VlcIcon::Network,
                                    pal.icon_default,
                                    "",
                                ) {
                                    s.dialog = Some(menus::Dialog::Network);
                                }
                            });
                        if cur_dir.is_none() && query.is_empty() {
                            let mut shown_dirs = Vec::new();
                            for f in &lib.folders {
                                let name = f
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned();
                                if !name.is_empty() {
                                    shown_dirs.push((f.clone(), name));
                                }
                            }
                            sidebar_items(ui, s.sidebar_grid, 2, |ui, tiles| {
                                for (f, name) in shown_dirs {
                                    if sidebar_media_row(
                                        ui, tiles,
                                        &pal,
                                        ("v_dir", &f),
                                        VlcIcon::Folder,
                                        &name,
                                        0.,
                                        true,
                                        |ui| {
                                            if bar::icon_menu_item(
                                                ui,
                                                "Add File",
                                                VlcIcon::Add,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                pending_action = Some(ShellAction::OpenFilePicker);
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Add Folder",
                                                VlcIcon::Folder,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                pending_action = Some(ShellAction::AddFolderPicker);
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Resync",
                                                VlcIcon::Refresh,
                                                pal.accent,
                                                "",
                                            ) {
                                                pending_action = Some(ShellAction::ScanAllFolders);
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Show in File Explorer",
                                                VlcIcon::Folder,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                pending_action =
                                                    Some(ShellAction::OpenInExplorer(f.clone()));
                                            }
                                        },
                                    ) {
                                        next_folder = Some(f);
                                    }
                                }
                            });
                        } else {
                            let mut subdirs: Vec<std::path::PathBuf> = Vec::new();
                            let mut items: Vec<_> = lib
                                .files
                                .iter()
                                .filter(|e| !e.audio)
                                .filter(|e| {
                                    if !query.is_empty() {
                                        return e.title.to_lowercase().contains(&query);
                                    }
                                    if let Some(ref d) = cur_dir {
                                        if e.path.parent() == Some(d.as_path()) {
                                            return true;
                                        }
                                        if let Ok(rel) = e.path.strip_prefix(d) {
                                            if let Some(std::path::Component::Normal(first)) =
                                                rel.components().next()
                                            {
                                                let sub = d.join(first);
                                                if rel.components().count() > 1
                                                    && !subdirs.contains(&sub)
                                                {
                                                    subdirs.push(sub);
                                                }
                                            }
                                        }
                                        false
                                    } else {
                                        true
                                    }
                                })
                                .cloned()
                                .collect();
                            subdirs.sort();
                            match s.sidebar_sort {
                                1 => items.sort_by_key(|e| !e.watched),
                                4 => items.sort_by(|a, b| {
                                    a.title.to_lowercase().cmp(&b.title.to_lowercase())
                                }),
                                5 => items.sort_by(|a, b| {
                                    b.title.to_lowercase().cmp(&a.title.to_lowercase())
                                }),
                                _ => items.sort_by_key(|e| e.watched),
                            }
                            sidebar_items(ui, s.sidebar_grid, 2, |ui, tiles| {
                                for sub in subdirs {
                                    let name = sub.file_name().unwrap_or_default().to_string_lossy();
                                    if sidebar_media_row(
                                        ui, tiles,
                                        &pal,
                                        ("v_sub", &sub),
                                        VlcIcon::Folder,
                                        name.as_ref(),
                                        0.,
                                        true,
                                        |ui| {
                                            if bar::icon_menu_item(
                                                ui,
                                                "Add File",
                                                VlcIcon::Add,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                pending_action = Some(ShellAction::OpenFilePicker);
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Resync",
                                                VlcIcon::Refresh,
                                                pal.accent,
                                                "",
                                            ) {
                                                pending_action = Some(ShellAction::ScanAllFolders);
                                            }
                                        },
                                    ) {
                                        next_folder = Some(sub);
                                    }
                                }
                            });
                            sidebar_items(ui, s.sidebar_grid, 2, |ui, tiles| {
                                for entry in items.iter().take(120) {
                                    let path_str = entry.path.display().to_string();
                                    if sidebar_media_row(
                                        ui, tiles,
                                        &pal,
                                        ("v_file", &entry.fingerprint),
                                        if valor_player::is_network_source(&entry.path) { VlcIcon::Network } else { VlcIcon::Play },
                                        &entry.title,
                                        entry.progress,
                                        false,
                                        |ui| {
                                            ui.set_width(220.);
                                            if bar::icon_menu_item(
                                                ui,
                                                crate::tr("Play"),
                                                VlcIcon::Play,
                                                pal.accent,
                                                "",
                                            ) {
                                                pending_action =
                                                    Some(ShellAction::PlayMedia(entry.path.clone()));
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                if entry.watched {
                                                    "Mark as Unwatched"
                                                } else {
                                                    "Mark as Watched"
                                                },
                                                VlcIcon::Info,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                pending_action = Some(ShellAction::MarkMovieWatched {
                                                    fingerprint: entry.fingerprint.clone(),
                                                    duration: entry.duration,
                                                    watched: !entry.watched,
                                                });
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Favorite",
                                                VlcIcon::Favorite,
                                                pal.accent,
                                                "",
                                            ) {
                                                pending_action = Some(ShellAction::ToggleFavourite(
                                                    entry.fingerprint.clone(),
                                                ));
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Stream",
                                                VlcIcon::Network,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                pending_action = Some(ShellAction::StreamDialog);
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Convert",
                                                VlcIcon::Swap,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                pending_action = Some(ShellAction::ConvertSaveDialog);
                                            }
                                            ui.separator();
                                            if bar::icon_menu_item(
                                                ui,
                                                "Add to Queue",
                                                VlcIcon::Queue,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                pending_action =
                                                    Some(ShellAction::EnqueueMedia(vec![entry
                                                        .path
                                                        .clone()]));
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Add to Playlist",
                                                VlcIcon::Playlist,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                pending_action =
                                                    Some(ShellAction::OpenAddToPlaylistModal(
                                                        path_str.clone(),
                                                    ));
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Show in File Explorer",
                                                VlcIcon::Folder,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                pending_action = Some(ShellAction::OpenInExplorer(
                                                    entry.path.clone(),
                                                ));
                                            }
                                            ui.separator();
                                            if bar::icon_menu_item(
                                                ui,
                                                "Add Subtitle Tracks",
                                                VlcIcon::Subtitles,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                c.action_mut().choose_subtitle = true;
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Properties & Metadata",
                                                VlcIcon::Info,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                s.dialog = Some(menus::Dialog::Info);
                                            }
                                        },
                                    ) {
                                        play_path = Some(entry.path.clone());
                                    }
                                }
                            });
                            if items.is_empty() {
                                ui.weak("No videos in this folder");
                            }
                        }
                    });
                    if let Some(dir) = next_folder {
                        s.sidebar_nav_back.push((
                            s.sidebar_section,
                            s.sidebar_folder.clone(),
                            s.sidebar_music_view,
                        ));
                        s.sidebar_nav_fwd.clear();
                        s.sidebar_folder = Some(dir);
                    } else if let Some(path) = play_path {
                        c.action_mut().vlc_action = Some(ShellAction::PlayMedia(path));
                    } else if let Some(act) = pending_action {
                        c.action_mut().vlc_action = Some(act);
                    }
                }
                2 => {
                    let mut audio: Vec<_> = c
                        .ui_state()
                        .vlc_library
                        .files
                        .iter()
                        .filter(|e| {
                            e.audio && (query.is_empty() || e.title.to_lowercase().contains(&query))
                        })
                        .cloned()
                        .collect();
                    match s.sidebar_sort {
                        1 => audio.sort_by_key(|e| !e.watched),
                        4 => audio
                            .sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
                        5 => audio
                            .sort_by(|a, b| b.title.to_lowercase().cmp(&a.title.to_lowercase())),
                        _ => audio.sort_by_key(|e| e.watched),
                    }
                    let mut play_path = None;
                    let mut next_view = None;
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        if sidebar_action_row(ui, &pal, VlcIcon::Add, crate::tr("Add")) {
                            c.action_mut().vlc_action = Some(ShellAction::AddFolderPicker);
                        }
                        if s.sidebar_music_view.is_none() && query.is_empty() {
                            sidebar_items(ui, s.sidebar_grid, 2, |ui, tiles| {
                                for (idx, icon, lbl) in [
                                    (0u8, VlcIcon::Music, "Songs"),
                                    (1, VlcIcon::Disc, "Albums"),
                                    (2, VlcIcon::Profile, "Artists"),
                                    (3, VlcIcon::Audio, "Genres"),
                                ] {
                                    if sidebar_media_row(
                                        ui, tiles,
                                        &pal,
                                        ("mus_cat", idx),
                                        icon,
                                        lbl,
                                        0.,
                                        true,
                                        |ui| {
                                            if bar::icon_menu_item(
                                                ui,
                                                "Add Folder",
                                                VlcIcon::Folder,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::AddFolderPicker);
                                            }
                                        },
                                    ) {
                                        next_view = Some(idx);
                                        s.sidebar_music_group = None;
                                    }
                                }
                            });
                        } else if matches!(s.sidebar_music_view, Some(1 | 2 | 3))
                            && s.sidebar_music_group.is_none()
                            && query.is_empty()
                        {
                            let mv = s.sidebar_music_view.unwrap_or(1);
                            let mut groups: std::collections::BTreeMap<String, Vec<data::Entry>> =
                                std::collections::BTreeMap::new();
                            for entry in &audio {
                                let key = match mv {
                                    1 => music_album_key(entry),
                                    2 => music_artist_key(entry),
                                    _ => music_genre_key(entry),
                                };
                                groups.entry(key).or_default().push(entry.clone());
                            }
                            let icon = match mv {
                                1 => VlcIcon::Disc,
                                2 => VlcIcon::Profile,
                                _ => VlcIcon::Audio,
                            };
                            let mut open_grp = None;
                            sidebar_items(ui, s.sidebar_grid, 2, |ui, tiles| {
                                for (gname, items) in &groups {
                                    let lbl = format!("{gname}  ({})", items.len());
                                    if sidebar_media_row(
                                        ui, tiles,
                                        &pal,
                                        ("mus_grp", mv, gname),
                                        icon,
                                        &lbl,
                                        0.,
                                        true,
                                        |ui| {
                                            if bar::icon_menu_item(
                                                ui,
                                                "Add All to Queue",
                                                VlcIcon::Queue,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                let paths: Vec<_> =
                                                    items.iter().map(|e| e.path.clone()).collect();
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::EnqueueMedia(paths));
                                            }
                                        },
                                    ) {
                                        open_grp = Some(gname.clone());
                                    }
                                }
                            });
                            if groups.is_empty() {
                                ui.weak("No audio tracks in library yet");
                            }
                            if let Some(g) = open_grp {
                                s.sidebar_music_group = Some(g);
                            }
                        } else {
                            let mv = s.sidebar_music_view.unwrap_or(0);
                            let active_group = s.sidebar_music_group.as_deref();
                            let filtered: Vec<_> = audio
                                .iter()
                                .filter(|entry| match active_group {
                                    Some(g) if mv == 1 => music_album_key(entry) == g,
                                    Some(g) if mv == 2 => music_artist_key(entry) == g,
                                    Some(g) if mv == 3 => music_genre_key(entry) == g,
                                    _ => true,
                                })
                                .collect();
                            sidebar_items(ui, s.sidebar_grid, 2, |ui, tiles| {
                                for entry in filtered.iter().take(100) {
                                    let path_str = entry.path.display().to_string();
                                    if sidebar_media_row(
                                        ui, tiles,
                                        &pal,
                                        ("mus_t", &entry.fingerprint),
                                        if valor_player::is_network_source(&entry.path) { VlcIcon::Network } else { VlcIcon::Music },
                                        &entry.title,
                                        entry.progress,
                                        false,
                                        |ui| {
                                            if bar::icon_menu_item(
                                                ui,
                                                crate::tr("Play"),
                                                VlcIcon::Play,
                                                pal.accent,
                                                "",
                                            ) {
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::PlayMedia(entry.path.clone()));
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Add to Queue",
                                                VlcIcon::Queue,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::EnqueueMedia(vec![entry
                                                        .path
                                                        .clone()]));
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Add to Playlist",
                                                VlcIcon::Playlist,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::OpenAddToPlaylistModal(
                                                        path_str.clone(),
                                                    ));
                                            }
                                        },
                                    ) {
                                        play_path = Some(entry.path.clone());
                                    }
                                }
                            });
                            if filtered.is_empty() {
                                ui.weak("No audio tracks in library yet");
                            }
                        }
                    });
                    if let Some(v) = next_view {
                        s.sidebar_music_view = Some(v);
                    } else if let Some(path) = play_path {
                        c.action_mut().vlc_action = Some(ShellAction::PlayMedia(path));
                    }
                }
                3 => {
                    let mut nets = c.ui_state().vlc_library.network.clone();
                    match s.sidebar_sort {
                        1 => nets.sort_by_key(|e| !e.watched),
                        4 => {
                            nets.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
                        }
                        5 => {
                            nets.sort_by(|a, b| b.title.to_lowercase().cmp(&a.title.to_lowercase()))
                        }
                        _ => nets.sort_by_key(|e| e.watched),
                    }
                    let mut play_path = None;
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        if sidebar_action_row(ui, &pal, VlcIcon::Add, "Add Network Stream") {
                            s.url.clear();
                            s.network_playlist_name.clear();
                            s.dialog = Some(menus::Dialog::Network);
                        }
                        sidebar_items(ui, s.sidebar_grid, 2, |ui, tiles| {
                            for lbl in ["Podcasts", "Radio"] {
                                if sidebar_media_row(
                                    ui, tiles,
                                    &pal,
                                    ("net_cat", lbl),
                                    VlcIcon::Network,
                                    lbl,
                                    0.,
                                    true,
                                    |ui| {
                                        if bar::icon_menu_item(
                                            ui,
                                            "Add Stream",
                                            VlcIcon::Add,
                                            pal.accent,
                                            "",
                                        ) {
                                            s.url.clear();
                                            s.network_playlist_name.clear();
                                            s.dialog = Some(menus::Dialog::Network);
                                        }
                                    },
                                ) {
                                    s.url.clear();
                                    s.network_playlist_name.clear();
                                    s.dialog = Some(menus::Dialog::Network);
                                }
                            }
                        });
                        if !nets.is_empty() {
                            ui.add_space(6.);
                            ui.label(
                                RichText::new("Saved Streams")
                                    .size(11.5)
                                    .color(pal.text_muted),
                            );
                            sidebar_items(ui, s.sidebar_grid, 2, |ui, tiles| {
                                for entry in &nets {
                                    if !query.is_empty() && !entry.title.to_lowercase().contains(&query)
                                    {
                                        continue;
                                    }
                                    if sidebar_media_row(
                                        ui, tiles,
                                        &pal,
                                        ("net_s", &entry.fingerprint),
                                        if valor_player::is_network_source(&entry.path) { VlcIcon::Network } else { VlcIcon::Play },
                                        &entry.title,
                                        entry.progress,
                                        false,
                                        |ui| {
                                            if bar::icon_menu_item(
                                                ui,
                                                crate::tr("Play"),
                                                VlcIcon::Play,
                                                pal.accent,
                                                "",
                                            ) {
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::PlayMedia(entry.path.clone()));
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Add to Playlist",
                                                VlcIcon::Playlist,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::OpenAddToPlaylistModal(
                                                        entry.path.display().to_string(),
                                                    ));
                                            }
                                        },
                                    ) {
                                        play_path = Some(entry.path.clone());
                                    }
                                }
                            });
                        }
                    });
                    if let Some(path) = play_path {
                        c.action_mut().vlc_action = Some(ShellAction::PlayMedia(path));
                    }
                }
                4 => {
                    let mut recents: Vec<_> = c
                        .ui_state()
                        .vlc_library
                        .recent
                        .iter()
                        .filter(|e| query.is_empty() || e.title.to_lowercase().contains(&query))
                        .cloned()
                        .collect();
                    match s.sidebar_sort {
                        1 => recents.sort_by_key(|e| !e.watched),
                        3 => recents.reverse(),
                        4 => recents
                            .sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
                        5 => recents
                            .sort_by(|a, b| b.title.to_lowercase().cmp(&a.title.to_lowercase())),
                        _ => {}
                    }
                    let mut play_path = None;
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        sidebar_items(ui, s.sidebar_grid, 2, |ui, tiles| {
                            for entry in &recents {
                                let path_str = entry.path.display().to_string();
                                if sidebar_media_row(
                                    ui, tiles,
                                    &pal,
                                    ("rec", &entry.fingerprint),
                                    if valor_player::is_network_source(&entry.path) { VlcIcon::Network } else { VlcIcon::Recent },
                                    &entry.title,
                                    entry.progress,
                                    false,
                                    |ui| {
                                        if bar::icon_menu_item(
                                            ui,
                                            crate::tr("Play"),
                                            VlcIcon::Play,
                                            pal.accent,
                                            "",
                                        ) {
                                            c.action_mut().vlc_action =
                                                Some(ShellAction::PlayMedia(entry.path.clone()));
                                        }
                                        if bar::icon_menu_item(
                                            ui,
                                            "Add to Queue",
                                            VlcIcon::Queue,
                                            pal.icon_default,
                                            "",
                                        ) {
                                            c.action_mut().vlc_action =
                                                Some(ShellAction::EnqueueMedia(vec![entry
                                                    .path
                                                    .clone()]));
                                        }
                                        if bar::icon_menu_item(
                                            ui,
                                            "Add to Playlist",
                                            VlcIcon::Playlist,
                                            pal.icon_default,
                                            "",
                                        ) {
                                            c.action_mut().vlc_action = Some(
                                                ShellAction::OpenAddToPlaylistModal(path_str.clone()),
                                            );
                                        }
                                    },
                                ) {
                                    play_path = Some(entry.path.clone());
                                }
                            }
                        });
                        if recents.is_empty() {
                            ui.weak("No recent media");
                        }
                    });
                    if let Some(path) = play_path {
                        c.action_mut().vlc_action = Some(ShellAction::PlayMedia(path));
                    }
                }
                _ => {
                    if let Some((open_id, _)) = s.sidebar_playlist.clone() {
                        let mut pl_items = c
                            .ui_state()
                            .vlc_library
                            .playlist_items
                            .get(&open_id)
                            .cloned()
                            .unwrap_or_default();
                        match s.sidebar_sort {
                            1 => pl_items.sort_by_key(|e| (!e.watched, e.title.to_lowercase())),
                            3 => pl_items.reverse(),
                            4 | 6 | 8 => pl_items.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
                            5 | 7 | 9 => pl_items.sort_by(|a, b| b.title.to_lowercase().cmp(&a.title.to_lowercase())),
                            0 => pl_items.sort_by_key(|e| (e.watched, e.title.to_lowercase())),
                            _ => {}
                        }
                        let mut play_item = None;
                        if !pl_items.is_empty() && sidebar_action_row(ui, &pal, VlcIcon::Play, "Play all") {
                            c.action_mut().vlc_action = Some(ShellAction::PlayPlaylist(open_id.clone()));
                        }
                        let mut shown = 0usize;
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 2.;
                            sidebar_items(ui, s.sidebar_grid, 1, |ui, tiles| {
                                for entry in &pl_items {
                                    if !entry.title.to_lowercase().contains(&query) {
                                        continue;
                                    }
                                    shown += 1;
                                    let icon = if valor_player::is_network_source(&entry.path) {
                                        VlcIcon::Network
                                    } else if entry.audio {
                                        VlcIcon::Music
                                    } else {
                                        VlcIcon::Video
                                    };
                                    if sidebar_media_row(
                                        ui, tiles,
                                        &pal,
                                        ("pl_item", &entry.path),
                                        icon,
                                        &entry.title,
                                        entry.progress,
                                        false,
                                        |_| {},
                                    ) {
                                        play_item = Some(entry.path.clone());
                                    }
                                }
                            });
                            if shown == 0 {
                                ui.add_space((ui.available_height() * 0.35).max(40.));
                                ui.centered_and_justified(|ui| {
                                    ui.label(
                                        RichText::new(if query.is_empty() {
                                            "Nothing here yet."
                                        } else {
                                            "No matching items."
                                        })
                                        .size(13.)
                                        .color(pal.text_muted),
                                    );
                                });
                            }
                        });
                        if let Some(path) = play_item {
                            c.action_mut().vlc_action = Some(ShellAction::PlayMedia(path));
                        }
                        return;
                    }
                    let playlists = c.ui_state().vlc_library.playlists.clone();
                    let active_media = c.snapshot().path.clone();
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        if sidebar_action_row(ui, &pal, VlcIcon::Add, "Create playlist") {
                            s.new_playlist = Some(String::new());
                        }
                        if let Some(name) = &mut s.new_playlist {
                            ui.add(
                                egui::TextEdit::singleline(name)
                                    .hint_text("Playlist name")
                                    .desired_width(f32::INFINITY),
                            );
                            let mut dismiss = false;
                            ui.horizontal(|ui| {
                                if accent_button(ui, &pal, "Create", !name.trim().is_empty()) {
                                    c.action_mut().vlc_playlist =
                                        Some((name.trim().to_owned(), Vec::new()));
                                    dismiss = true;
                                }
                                dismiss |= ui.button(crate::tr("Cancel")).clicked();
                            });
                            if dismiss {
                                s.new_playlist = None;
                            }
                        }
                        let mut sorted_playlists = playlists.clone();
                        match s.sidebar_sort {
                            4 | 6 | 8 => sorted_playlists.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase())),
                            5 | 7 | 9 => sorted_playlists.sort_by(|a, b| b.1.to_lowercase().cmp(&a.1.to_lowercase())),
                            3 => sorted_playlists.reverse(),
                            _ => {}
                        }
                        let mut play = None;
                        let mut count = 0;
                        sidebar_items(ui, s.sidebar_grid, 1, |ui, tiles| {
                            for (id, name) in &sorted_playlists {
                                if !name.to_lowercase().contains(&query) {
                                    continue;
                                }
                                count += 1;
                                let tile = tiles.is_some();
                                let mut playlist_item = |ui: &mut Ui| {
                                    ui.spacing_mut().item_spacing.x = 4.;
                                    if tiles.is_none() {
                                    let (play_r, play_resp) = ui.allocate_exact_size(vec2(26., 28.), Sense::click());
                                    if play_resp.hovered() {
                                        ui.painter().rect_filled(play_r, 4, pal.accent_soft);
                                    }
                                    draw_vlc_icon(
                                        ui.painter(),
                                        play_r.center(),
                                        13.,
                                        1.5,
                                        if play_resp.hovered() { pal.accent } else { pal.icon_default },
                                        VlcIcon::Play,
                                    );
                                    if play_resp
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .on_hover_text("Play playlist")
                                        .clicked()
                                    {
                                        play = Some(id.clone());
                                    }
                                    }
                                    if sidebar_media_row(
                                        ui, tiles,
                                        &pal,
                                        ("pl", id),
                                        VlcIcon::Playlist,
                                        name,
                                        0.,
                                        true,
                                        |ui| {
                                            ui.set_width(210.);
                                            if bar::icon_menu_item(
                                                ui,
                                                crate::tr("Play"),
                                                VlcIcon::Play,
                                                pal.accent,
                                                "",
                                            ) {
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::PlayPlaylist(id.clone()));
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Favorite",
                                                VlcIcon::Favorite,
                                                pal.accent,
                                                "",
                                            ) {
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::ToggleFavourite(id.clone()));
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Shuffle",
                                                VlcIcon::Shuffle,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::ShufflePlaylist(id.clone()));
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Export Playlist",
                                                VlcIcon::Save,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::SavePlaylistToFile);
                                            }
                                            if let Some(ref cur) = active_media {
                                                if bar::icon_menu_item(
                                                    ui,
                                                    "Add Current Item",
                                                    VlcIcon::Add,
                                                    pal.accent,
                                                    "",
                                                ) {
                                                    c.action_mut().vlc_action =
                                                        Some(ShellAction::AddToPlaylist {
                                                            playlist_id: id.clone(),
                                                            item_path: cur.display().to_string(),
                                                        });
                                                    s.osd_push("Added current item to playlist");
                                                }
                                            }
                                            ui.separator();
                                            if bar::icon_menu_item(
                                                ui,
                                                "Properties & Metadata",
                                                VlcIcon::Info,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                s.properties_playlist_id = Some(id.clone());
                                                s.dialog = Some(menus::Dialog::PlaylistProperties);
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Delete Playlist",
                                                VlcIcon::Remove,
                                                pal.text_secondary,
                                                "",
                                            ) {
                                                c.action_mut().vlc_action =
                                                    Some(ShellAction::DeletePlaylist(id.clone()));
                                            }
                                        },
                                    ) {
                                        s.sidebar_playlist = Some((id.clone(), name.clone()));
                                    }
                                };
                                if tile { playlist_item(ui); } else { ui.horizontal(playlist_item); }
                            }
                        });
                        if count == 0 {
                            ui.weak(if query.is_empty() {
                                "No saved playlists"
                            } else {
                                "No matching playlists"
                            });
                        }
                        if let Some(id) = play {
                            c.action_mut().vlc_action = Some(ShellAction::PlayPlaylist(id));
                        }
                    });
                }
            }
        });
}

pub(super) fn list_time(seconds: f64, millis: bool) -> String {
    let ms = (seconds * 1000.).round() as u64;
    let t = ms / 1000;
    let mut label = format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60);
    if millis {
        label.push_str(&format!(":{:03}", ms % 1000));
    }
    label
}

fn panel_tabs(ui: &mut Ui, tk: &tokens::VlcThemeTokens, tab: &mut u8, labels: &[&str]) {
    let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.), Sense::hover());
    ui.painter().rect_filled(header, 2, tk.bg_b2);
    let mut x = 6.;
    for (i, label) in labels.iter().enumerate() {
        let w = if labels.len() == 4 {
            (header.width() - 15.)
                * if i == 0 || i == 3 {
                    107.5 / 385.
                } else {
                    85. / 385.
                }
        } else {
            (header.width() - 14.) / 3.
        };
        let r = Rect::from_min_size(header.min + vec2(x, 0.), vec2(w, 50.));
        x += w + 1.;
        if ui
            .interact(r, ui.scope_id().with(("panel_tab", label)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        {
            *tab = i as u8;
        }
        let active = *tab == i as u8;
        let color = if active { tk.fg_a2 } else { tk.fg_a3 };
        let g = ui
            .painter()
            .layout_no_wrap(label.to_string(), fonts::inter_regular(12.), color);
        let start = r.center() - vec2((28. + g.size().x) / 2., 1.);
        let mut icon = label.to_lowercase();
        if active {
            if icon == "playback" {
                icon.push_str("-selected");
            }
            icon.push_str("-two-tone");
            ui.painter().rect_filled(
                Rect::from_min_size(r.left_bottom() + vec2(8., -2.), vec2(w - 16., 2.)),
                0,
                tk.accent_main,
            );
        }
        icons::draw_svg_icon(ui.painter(), start + vec2(10., 0.), 20., color, &icon);
        ui.painter()
            .galley(start + vec2(28., -g.size().y / 2.), g, color);
    }
}

fn list_row(
    ui: &mut Ui,
    tk: &tokens::VlcThemeTokens,
    title: &str,
    time: &str,
    number: Option<usize>,
    selected: bool,
) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
    let p = ui.painter();
    if selected || response.hovered() {
        p.rect_filled(r, 4, tk.bg_a3);
    }
    let font = fonts::inter_regular(14.);
    let end = p.text(
        r.right_center() - vec2(4., 0.),
        Align2::RIGHT_CENTER,
        time,
        font.clone(),
        tk.fg_a3,
    );
    let mut start = r.left_center();
    if let Some(n) = number {
        p.text(
            start + vec2(4., 0.),
            Align2::LEFT_CENTER,
            n,
            fonts::inter_medium(14.),
            tk.accent_main,
        );
        start.x += 48.;
    }
    let g = crate::cnx_player::elide_middle(
        ui.ctx(),
        title,
        font,
        (end.left() - start.x - 10.).max(1.),
    );
    p.galley_with_override_text_color(start - vec2(0., g.size().y / 2.), g, tk.fg_a1);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

#[derive(Clone, Copy)]
enum QueueRow {
    Folder { id: Id, first: usize, depth: usize, up: usize },
    Track { index: usize, depth: usize },
}

fn tree_rows(queue: &[valor_player::PlayerQueueEntry], collapsed: &std::collections::HashSet<Id>) -> Vec<QueueRow> {
    let mut rows = Vec::with_capacity(queue.len());
    let mut previous = Vec::new();
    let mut parents = Vec::new();
    for (index, entry) in queue.iter().enumerate() {
        parents.clear();
        if !entry.path.to_string_lossy().contains("://") {
            parents.extend(entry.path.ancestors().skip(1).take_while(|p| p.file_name().is_some()).take(4));
            parents.reverse();
        }
        let mut hidden = false;
        for (depth, parent) in parents.iter().enumerate() {
            let id = Id::unique(("queue_folder", parent));
            if previous.get(depth) != Some(parent) {
                rows.push(QueueRow::Folder { id, first: index, depth, up: parents.len() - depth });
            }
            if collapsed.contains(&id) { hidden = true; break; }
        }
        if !hidden { rows.push(QueueRow::Track { index, depth: parents.len() }); }
        std::mem::swap(&mut previous, &mut parents);
    }
    rows
}

#[test]
fn vlc_playlist_tree_preserves_queue_indices() {
    let queue: Vec<_> = ["Series/A/1.mkv", "Series/A/2.mkv", "Series/B/3.mkv", "https://example.invalid/private/movie"]
        .into_iter().map(|p| valor_player::PlayerQueueEntry { path: p.into(), ..Default::default() }).collect();
    let rows = tree_rows(&queue, &Default::default());
    assert_eq!(rows.len(), 7);
    let QueueRow::Folder { id, depth: 1, .. } = rows[1] else { panic!() };
    let folded = tree_rows(&queue, &[id].into_iter().collect());
    assert_eq!(folded.len(), 5);
    assert!(matches!(folded[3], QueueRow::Track { index: 2, depth: 2 }));
    assert!(matches!(folded[4], QueueRow::Track { index: 3, depth: 0 }));
}

pub(super) fn playlist(
    ui: &mut Ui,
    c: &mut PlayerController<'_>,
    s: &mut VlcState,
    canvas: Rect,
    bottom: f32,
) {
    let pal = palette(ui);
    let tk = tokens::VlcThemeTokens::for_dark(pal.is_dark);
    let width = (canvas.width() - 40.).clamp(280., 400.);
    let height = (bottom - canvas.top() - 40.).clamp(160., 946.);
    let token = c.snapshot().token;
    let count = c.snapshot().queue.len();
    let mut command = None;

    egui::Area::new(Id::unique("vlc_playlist"))
        .fade_in(false)
        .order(Order::Foreground)
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(pos2(canvas.right() - 20., bottom - 20.))
        .show(ui.ctx(), |ui| {
            bar::theme(ui);
            egui::Frame::new()
                .fill(tk.bg_a3)
                .stroke(Stroke::new(1., tk.divider_bright))
                .corner_radius(10)
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.set_min_height(height);
                    ui.spacing_mut().item_spacing.y = 0.;
                    panel_tabs(
                        ui,
                        &tk,
                        &mut s.right_panel_tab,
                        &[crate::tr("Queue"), "Bookmarks", "Chapters"],
                    );
                    ui.add_space(1.);
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(20, 0))
                        .show(ui, |ui| {
                            ui.set_width(width - 40.);
                            let tab = s.right_panel_tab;
                            let (toolbar, _) = ui.allocate_exact_size(
                                vec2(
                                    width - 40.,
                                    match tab {
                                        0 => 68.,
                                        1 => 64.,
                                        _ => 20.,
                                    },
                                ),
                                Sense::hover(),
                            );
                            let button = |ui: &mut Ui, name: &str, offset: f32, on: bool| {
                                let center = toolbar.right_center() - vec2(offset + 12., 0.);
                                let r = Rect::from_center_size(center, vec2(24., 24.));
                                let response = ui
                                    .interact(r, ui.scope_id().with(name), Sense::click())
                                    .on_hover_cursor(CursorIcon::PointingHand);
                                icons::draw_svg_icon(
                                    ui.painter(),
                                    center,
                                    24.,
                                    if on || response.hovered() {
                                        tk.accent_main
                                    } else {
                                        tk.fg_a3
                                    },
                                    name,
                                );
                                response
                            };
                            if tab != 2 {
                                ui.add_space(1.);
                            }
                            ui.spacing_mut().item_spacing.y = 12.;
                            match tab {
                                1 => {
                                    let bookmarks = c.ui_state().bookmarks.clone();
                                    ui.painter().text(
                                        toolbar.left_center() + vec2(8., 0.),
                                        Align2::LEFT_CENTER,
                                        format!("{} Bookmarks", bookmarks.len()),
                                        fonts::inter_regular(14.),
                                        tk.fg_a3,
                                    );
                                    if button(ui, "remove", 36., false).clicked() {
                                        if let Some(id) = s
                                            .selected_bookmark
                                            .take()
                                            .filter(|id| bookmarks.iter().any(|b| &b.id == id))
                                        {
                                            c.ui_state_mut().bookmarks.retain(|b| b.id != id);
                                            c.action_mut().bookmarks_deleted.push(id);
                                        }
                                    }
                                    if button(ui, "add", 0., false).clicked() {
                                        if let Some(fp) = c.ui_state().bookmark_fingerprint.clone()
                                        {
                                            let now = chrono::Utc::now();
                                            let bm = valor_core::models::Bookmark {
                                                id: format!("vlc-{}", now.timestamp_micros()),
                                                fingerprint: fp,
                                                title: fmt_time(c.current_time),
                                                start_secs: c.current_time,
                                                end_secs: None,
                                                category: "bookmark".into(),
                                                created_at: now,
                                            };
                                            c.ui_state_mut().bookmarks.push(bm.clone());
                                            c.action_mut().bookmarks_added.push(bm);
                                        }
                                    }
                                    egui::ScrollArea::vertical()
                                        .id_salt("bookmarks")
                                        .max_height(height - 116.)
                                        .show(ui, |ui| {
                                            for bm in bookmarks {
                                                if list_row(
                                                    ui,
                                                    &tk,
                                                    &bm.title,
                                                    &list_time(bm.start_secs, true),
                                                    None,
                                                    s.selected_bookmark.as_ref() == Some(&bm.id),
                                                )
                                                .clicked()
                                                {
                                                    s.selected_bookmark = Some(bm.id);
                                                    c.seek(bm.start_secs);
                                                }
                                            }
                                        });
                                }
                                2 => {
                                    egui::ScrollArea::vertical()
                                        .id_salt("chapters")
                                        .max_height(height - 71.)
                                        .show(ui, |ui| {
                                            for (i, ch) in
                                                c.snapshot().chapters.clone().iter().enumerate()
                                            {
                                                if list_row(
                                                    ui,
                                                    &tk,
                                                    &ch.title,
                                                    &list_time(ch.start_secs, false),
                                                    Some(i + 1),
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    c.seek(ch.start_secs);
                                                }
                                            }
                                        });
                                }
                                _ => {
                                    let seconds = c
                                        .snapshot()
                                        .queue
                                        .iter()
                                        .filter_map(|e| e.duration_secs)
                                        .sum::<u64>();
                                    let summary = if seconds > 0 {
                                        format!(
                                            "{count} items - {}h {}m",
                                            seconds / 3600,
                                            seconds / 60 % 60
                                        )
                                    } else {
                                        format!("{count} items")
                                    };
                                    ui.painter().text(
                                        toolbar.left_center() + vec2(8., 0.),
                                        Align2::LEFT_CENTER,
                                        summary,
                                        fonts::inter_regular(14.),
                                        tk.fg_a3,
                                    );
                                    let aresp = button(ui, "add", 0., false);
                                    egui::Popup::menu(&aresp).frame(bar::menu_frame(&pal)).show(
                                        |ui| {
                                            bar::menu_style(ui);
                                            ui.set_width(200.);
                                            if bar::icon_menu_item(
                                                ui,
                                                "Add File…",
                                                VlcIcon::File,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                c.action_mut().add_to_queue = true;
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                if s.queue_picker_open {
                                                    "Hide Library Picker"
                                                } else {
                                                    "Add from Library"
                                                },
                                                VlcIcon::Folder,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                s.queue_picker_open = !s.queue_picker_open;
                                            }
                                            if bar::icon_menu_item(
                                                ui,
                                                "Add from Remote Media…",
                                                VlcIcon::Network,
                                                pal.icon_default,
                                                "",
                                            ) {
                                                s.url.clear();
                                                s.network_playlist_name.clear();
                                                s.network_enqueue = true;
                                                s.dialog = Some(menus::Dialog::Network);
                                            }
                                            if count > 0
                                                && bar::icon_menu_item(
                                                    ui,
                                                    "Save as Playlist…",
                                                    VlcIcon::Playlist,
                                                    pal.accent,
                                                    "",
                                                )
                                            {
                                                s.new_playlist = Some(String::new());
                                                s.new_playlist_files = c
                                                    .snapshot()
                                                    .queue
                                                    .iter()
                                                    .map(|e| e.path.display().to_string())
                                                    .collect();
                                                s.dialog = Some(menus::Dialog::NewPlaylist);
                                            }
                                        },
                                    );

                                    if button(ui, "remove", 36., false).clicked() && count > 0 {
                                        command = Some(Cmd::ClearQueue { token });
                                    }
                                    if button(ui, "shuffle-right", 75., c.snapshot().shuffle)
                                        .clicked()
                                    {
                                        menus::shuffle(c);
                                    }
                                    if button(
                                        ui,
                                        "repeat-right",
                                        117.,
                                        c.snapshot().repeat != valor_player::queue::RepeatMode::Off,
                                    )
                                    .clicked()
                                    {
                                        menus::repeat(c);
                                    }
                                    let sort = button(ui, "sort", 156., false);
                                    egui::Popup::menu(&sort)
                                        .frame(egui::Frame::NONE)
                                        .show(|ui| {
                                            if let Some(choice) =
                                                components::menus::sorting_options_menu(
                                                    ui,
                                                    &tk,
                                                    s.queue_sort.unwrap_or(usize::MAX),
                                                )
                                            {
                                                s.queue_sort = Some(choice);
                                                if matches!(choice, 4 | 5 | 12 | 13) {
                                                    let mut order: Vec<_> = (0..count).collect();
                                                    let queue = &c.snapshot().queue;
                                                    order.sort_by_cached_key(|&i| {
                                                        if choice < 6 {
                                                            queue[i].title.to_lowercase()
                                                        } else {
                                                            queue[i]
                                                                .path
                                                                .to_string_lossy()
                                                                .to_lowercase()
                                                        }
                                                    });
                                                    if choice % 2 == 1 {
                                                        order.reverse();
                                                    }
                                                    let mut current: Vec<_> = (0..count).collect();
                                                    for (to, index) in order.into_iter().enumerate()
                                                    {
                                                        if let Some(from) = current
                                                            .iter()
                                                            .position(|&i| i == index)
                                                            .filter(|&i| i != to)
                                                        {
                                                            current.remove(from);
                                                            current.insert(to, index);
                                                            c.raw_command(Cmd::MoveQueueItem {
                                                                token,
                                                                from,
                                                                to,
                                                            });
                                                        }
                                                    }
                                                }
                                            }
                                        });
                                    if s.queue_picker_open {
                                        egui::Frame::new()
                                            .fill(pal.input_bg)
                                            .stroke(Stroke::new(1., pal.border))
                                            .corner_radius(8)
                                            .inner_margin(8)
                                            .show(ui, |ui| {
                                                let files = c.ui_state().vlc_library.files.clone();
                                                egui::ScrollArea::vertical()
                                                    .id_salt("vlc_queue_lib_picker")
                                                    .max_height(130.)
                                                    .show(ui, |ui| {
                                                        if files.is_empty() {
                                                            ui.weak("No library items indexed yet");
                                                        }
                                                        for entry in files.iter().take(40) {
                                                            if sidebar_action_row(
                                                                ui,
                                                                &pal,
                                                                VlcIcon::Add,
                                                                &entry.title,
                                                            ) {
                                                                command = Some(Cmd::Enqueue {
                                                                    token,
                                                                    paths: vec![entry.path.clone()],
                                                                });
                                                                s.osd_push(format!(
                                                                    "Queued {}",
                                                                    entry.title
                                                                ));
                                                            }
                                                        }
                                                    });
                                            });
                                    }
                                    ui.spacing_mut().item_spacing.y = 12.;
                                    let tree = c.ui_state().vlc_preferences.window.playlist_tree
                                        .then(|| tree_rows(&c.snapshot().queue, &s.collapsed_folders));
                                    let visible = tree.as_ref().map_or(count, Vec::len);
                                    egui::ScrollArea::vertical()
                                        .id_salt(("queue", tree.is_some()))
                                        .max_height(
                                            height - if s.queue_picker_open { 268. } else { 120. },
                                        )
                                        .auto_shrink([false, true])
                                        .show_rows(ui, 32., visible, |ui, rows| {
                                            for slot in rows {
                                                let item = tree.as_ref().map_or(QueueRow::Track { index: slot, depth: 0 }, |rows| rows[slot]);
                                                let (index, depth) = match item {
                                                    QueueRow::Track { index, depth } => (index, depth),
                                                    QueueRow::Folder { id, first, depth, up } => {
                                                        let folder = c.snapshot().queue[first].path.ancestors().nth(up)
                                                            .and_then(|p| p.file_name()).unwrap_or_default().to_string_lossy();
                                                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
                                                        let origin = r.left_center() + vec2(16. * depth as f32, 0.);
                                                        let folded = s.collapsed_folders.contains(&id);
                                                        let color = if resp.hovered() || resp.has_focus() { pal.accent } else { pal.text_secondary };
                                                        draw_vlc_icon(ui.painter(), origin + vec2(12., 0.), 16., 1.5, color,
                                                            if folded { VlcIcon::ChevronRight } else { VlcIcon::ChevronDown });
                                                        let title = crate::cnx_player::elide_middle(ui.ctx(), &folder, fonts::inter_medium(14.),
                                                            (r.right() - origin.x - 32.).max(1.));
                                                        ui.painter().galley_with_override_text_color(origin + vec2(32., -title.size().y / 2.), title, color);
                                                        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !s.collapsed_folders.remove(&id) {
                                                            s.collapsed_folders.insert(id);
                                                        }
                                                        continue;
                                                    }
                                                };
                                                let entry = c.snapshot().queue[index].clone();
                                                let active = index == c.snapshot().queue_index;
                                                let (row, _) = ui.allocate_exact_size(
                                                    vec2(ui.available_width(), 32.),
                                                    Sense::hover(),
                                                );
                                                let hit = Rect::from_min_max(
                                                    row.min + vec2(42. + depth as f32 * 16., 0.),
                                                    row.max - vec2(44., 0.),
                                                );
                                                let resp = ui.interact(
                                                    hit,
                                                    ui.scope_id().with(("play", index)),
                                                    Sense::click(),
                                                );
                                                let hover = ui.rect_contains_pointer(row);
                                                let p = ui.painter();
                                                if hover {
                                                    p.rect_filled(row, 4, pal.hover);
                                                }
                                                icons::draw_svg_icon(
                                                    p,
                                                    row.left_center() + vec2(16., 0.),
                                                    32.,
                                                    tk.fg_a3,
                                                    "move",
                                                );
                                                let drag = ui.interact(
                                                    Rect::from_min_size(row.min, vec2(32., 32.)),
                                                    ui.scope_id().with(("move", index)),
                                                    Sense::drag(),
                                                );
                                                if drag.drag_stopped() {
                                                    if let Some(pos) = drag.interact_pointer_pos() {
                                                        let target = (slot as isize + ((pos.y - row.center().y) / 44.).round() as isize)
                                                            .clamp(0, visible as isize - 1) as usize;
                                                        let to = tree.as_ref().map_or(target, |rows| match rows[target] {
                                                            QueueRow::Track { index, .. } => index,
                                                            QueueRow::Folder { first, .. } => first,
                                                        });
                                                        if to != index {
                                                            command = Some(Cmd::MoveQueueItem {
                                                                token,
                                                                from: index,
                                                                to,
                                                            });
                                                        }
                                                    }
                                                }
                                                let name = if entry.title.trim().is_empty() {
                                                    entry
                                                        .path
                                                        .file_name()
                                                        .unwrap_or_default()
                                                        .to_string_lossy()
                                                        .into_owned()
                                                } else {
                                                    entry.title.clone()
                                                };
                                                let mut hit = hit;
                                                if valor_player::is_network_source(&entry.path) {
                                                    icons::draw_svg_icon(p,hit.left_center()+vec2(9.,0.),18.,tk.accent_main,"streaming");
                                                    hit.min.x += 24.;
                                                }
                                                let title = crate::cnx_player::elide_middle(
                                                    ui.ctx(),
                                                    &name,
                                                    fonts::inter_regular(14.),
                                                    (hit.width() - 12.).max(1.),
                                                );
                                                p.galley_with_override_text_color(
                                                    hit.left_center()
                                                        - vec2(0., title.size().y / 2.),
                                                    title,
                                                    tk.fg_a1,
                                                );
                                                if let Some(secs) =
                                                    entry.duration_secs.filter(|_| !hover)
                                                {
                                                    p.text(
                                                        row.right_center() - vec2(4., 0.),
                                                        Align2::RIGHT_CENTER,
                                                        fmt_time(secs as f64),
                                                        fonts::inter_regular(14.),
                                                        tk.fg_a3,
                                                    );
                                                }
                                                if resp.clicked() {
                                                    command =
                                                        Some(Cmd::JumpToQueue { token, index });
                                                }
                                                if hover {
                                                    let mr = Rect::from_center_size(
                                                        row.right_center() - vec2(18., 0.),
                                                        vec2(26., 26.),
                                                    );
                                                    let mresp = ui
                                                        .interact(
                                                            mr,
                                                            Id::unique(("queue_actions", index)),
                                                            Sense::click(),
                                                        )
                                                        .on_hover_cursor(CursorIcon::PointingHand);
                                                    draw_vlc_icon(
                                                        ui.painter(),
                                                        mr.center(),
                                                        14.,
                                                        1.5,
                                                        pal.text_primary,
                                                        VlcIcon::Menu,
                                                    );
                                                    egui::Popup::menu(&mresp)
                                                        .frame(bar::menu_frame(&pal))
                                                        .show(|ui| {
                                                            bar::menu_style(ui);
                                                            ui.set_width(164.);
                                                            if bar::icon_menu_item(
                                                                ui,
                                                                crate::tr("Play"),
                                                                VlcIcon::Play,
                                                                pal.accent,
                                                                "",
                                                            ) {
                                                                command = Some(Cmd::JumpToQueue {
                                                                    token,
                                                                    index,
                                                                });
                                                            }
                                                            if index > 0
                                                                && bar::icon_menu_item(
                                                                    ui,
                                                                    "Move up",
                                                                    VlcIcon::ChevronUp,
                                                                    pal.icon_default,
                                                                    "",
                                                                )
                                                            {
                                                                command =
                                                                    Some(Cmd::MoveQueueItem {
                                                                        token,
                                                                        from: index,
                                                                        to: index - 1,
                                                                    });
                                                            }
                                                            if index + 1 < count
                                                                && bar::icon_menu_item(
                                                                    ui,
                                                                    "Move down",
                                                                    VlcIcon::ChevronDown,
                                                                    pal.icon_default,
                                                                    "",
                                                                )
                                                            {
                                                                command =
                                                                    Some(Cmd::MoveQueueItem {
                                                                        token,
                                                                        from: index,
                                                                        to: index + 1,
                                                                    });
                                                            }
                                                            if !active
                                                                && bar::icon_menu_item(
                                                                    ui,
                                                                    "Remove",
                                                                    VlcIcon::Remove,
                                                                    pal.text_secondary,
                                                                    "",
                                                                )
                                                            {
                                                                command =
                                                                    Some(Cmd::RemoveQueueItem {
                                                                        token,
                                                                        index,
                                                                    });
                                                            }
                                                        });
                                                }
                                            }
                                        });
                                }
                            }
                        });
                });
        });
    if let Some(cmd) = command {
        c.raw_command(cmd);
    }
}

fn playback_options(
    ui: &mut Ui,
    c: &mut PlayerController<'_>,
    s: &mut VlcState,
    tk: &tokens::VlcThemeTokens,
) {
    use components::DropdownItem;
    let width = ui.available_width();
    let label = |ui: &mut Ui, text: &str, h: f32| {
        let (r, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
        ui.painter().text(
            r.left_center() + vec2(4., 0.),
            Align2::LEFT_CENTER,
            text,
            fonts::inter_regular(14.),
            tk.fg_a3,
        );
        r
    };
    ui.spacing_mut().item_spacing.y = 0.;
    ui.add_space(10.);
    for (i, text) in [
        "Show Subtitle Timeline on Seekbar",
        "Show Statistics",
        "Reverse",
    ]
    .iter()
    .enumerate()
    {
        let mut on = match i {
            0 => c.ui_state().sub_timeline_enabled,
            1 => s.status,
            _ => c.ui_state().reverse_playback,
        };
        let r = label(ui, text, 52.);
        let control = Rect::from_min_size(r.right_center() - vec2(68., 16.), vec2(68., 32.));
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(text).max_rect(control));
        if components::toggle(&mut child, tk, &mut on).clicked() {
            match i {
                0 => {
                    c.ui_state_mut().sub_timeline_enabled = on;
                    c.ui_state_mut().vlc_preferences.subtitle_timeline = on;
                    c.action_mut().vlc_settings = Some(c.ui_state().vlc_preferences.clone());
                }
                1 => s.status = on,
                _ => {
                    c.ui_state_mut().reverse_playback = on;
                    c.raw_command(Cmd::SetPlayDirection {
                        token: c.snapshot().token,
                        backward: on,
                    });
                }
            }
        }
    }
    ui.add_space(10.);
    let timers = [
        "Off",
        "15 minutes",
        "30 minutes",
        "45 minutes",
        "60 minutes",
    ]
    .map(DropdownItem::text);
    for (text, items) in [
        ("Sleep Timer", timers.as_slice()),
        ("Audio Visualizer", components::AUDIO_VISUALIZERS),
    ] {
        let r = label(ui, text, 48.);
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(text).max_rect(
            Rect::from_min_size(r.right_top() - vec2(220., 0.), vec2(220., 48.)),
        ));
        let sleep = text == "Sleep Timer";
        let mut choice = if sleep {
            s.sleep_timer.map_or(0, |t| t.0)
        } else {
            s.visualizer
        };
        if components::dropdown(
            &mut child,
            tk,
            ui.scope_id().with(text),
            220.,
            items,
            &mut choice,
            false,
            !sleep,
        ) {
            if sleep {
                let duration = std::time::Duration::from_secs(choice as u64 * 900);
                s.sleep_timer =
                    (choice != 0).then(|| (choice, std::time::Instant::now() + duration));
                ui.ctx().request_repaint_after(duration);
            } else {
                s.visualizer = choice;
            }
        }
        ui.add_space(20.);
    }
    let r = label(ui, "Speed", 44.);
    let value = Rect::from_min_size(r.right_center() - vec2(140., 16.), vec2(140., 32.));
    ui.painter().rect_filled(value, 6, tk.bg_b2);
    ui.painter().text(
        value.left_center() + vec2(12., 0.),
        Align2::LEFT_CENTER,
        format!("{}x", c.speed),
        fonts::inter_regular(14.),
        tk.fg_a3,
    );
    ui.add_space(14.);
    let mut speed = c.speed;
    if components::slider_with_ticks_and_labels(
        ui,
        tk,
        ui.scope_id().with("speed"),
        width,
        &mut speed,
        0.25..=2.,
        7,
        &["0.25", "0.5", "0.75", "1", "1.25", "1.5", "1.75", "2"],
    ) {
        c.set_speed((speed * 4.).round() / 4.);
    }
    ui.add_space(20.);
    label(ui,"Advanced",44.);
    let mut autoplay=c.ui_state().vlc_preferences.autoplay;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Autoplay").font(fonts::inter_regular(14.)).color(tk.fg_a2));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if components::toggle(ui,tk,&mut autoplay).changed() {
                c.ui_state_mut().vlc_preferences.autoplay=autoplay;
                c.action_mut().vlc_settings=Some(c.ui_state().vlc_preferences.clone());
            }
        });
    });
}

fn track_row(ui: &mut Ui, tk: &tokens::VlcThemeTokens, text: &str, selected: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 4, tk.bg_a3);
    }
    icons::draw_svg_icon(
        ui.painter(),
        r.left_center() + vec2(16., 0.),
        32.,
        tk.accent_main,
        if selected { "check-active" } else { "check" },
    );
    let g =
        crate::cnx_player::elide_middle(ui.ctx(), text, fonts::inter_regular(14.), r.width() - 42.);
    ui.painter().galley_with_override_text_color(
        r.left_center() + vec2(42., -g.size().y / 2.),
        g,
        tk.fg_a1,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn track_options(
    ui: &mut Ui,
    c: &mut PlayerController<'_>,
    s: &mut VlcState,
    tk: &tokens::VlcThemeTokens,
) {
    let kind = match s.quick_panel_tab {
        4 => "video",
        5 => "audio",
        _ => "sub",
    };
    let tracks: Vec<_> = if kind == "video" && !c.ui_state().vlc_video_tracks.is_empty() {
        c.ui_state().vlc_video_tracks.clone()
    } else {
        c.snapshot()
            .tracks
            .iter()
            .filter(|t| t.kind == kind)
            .cloned()
            .collect()
    };
    let mut selected = tracks.iter().find(|t| t.selected).map(|t| t.id);
    if kind == "video" {
        selected = s.local_video_track.unwrap_or(selected);
    }
    for external in [false, true] {
        if external && kind == "video" {
            break;
        }
        ui.spacing_mut().item_spacing.y = 0.;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 61.), Sense::hover());
        let text = if !external {
            "Embedded Tracks"
        } else if kind == "audio" {
            "Output Device"
        } else {
            "External Tracks"
        };
        ui.painter().text(
            r.left_center() + vec2(8., 0.),
            Align2::LEFT_CENTER,
            text,
            fonts::inter_regular(14.),
            tk.fg_a3,
        );
        let icon = |ui: &mut Ui, name: &str, offset: f32| {
            let center = r.right_center() - vec2(20. + offset, 0.);
            icons::draw_svg_icon(ui.painter(), center, 24., tk.fg_a3, name);
            ui.interact(
                Rect::from_center_size(center, vec2(24., 24.)),
                ui.scope_id().with(name),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        };
        if external && kind == "sub" {
            if icon(ui, "add", 0.) {
                c.action_mut().choose_subtitle = true;
            }
            if icon(ui, "edit", 44.) {
                s.editing_external = !s.editing_external;
            }
        }
        if external && kind == "audio" && icon(ui, "refresh", 0.) {
            ui.ctx().request_repaint();
        }
        egui::ScrollArea::vertical()
            .id_salt((kind, external))
            .auto_shrink([false, false])
            .min_scrolled_height(0.)
            .max_height(if kind == "video" { 339. } else { 139. })
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 12.;
                if external && kind == "audio" {
                    for device in c.snapshot().audio_devices.clone() {
                        if track_row(
                            ui,
                            tk,
                            &device.description,
                            c.snapshot().audio_device == device.name,
                        ) {
                            c.raw_command(Cmd::SetAudioDevice {
                                token: c.snapshot().token,
                                device: device.name,
                            });
                        }
                    }
                    return;
                }
                if !external && kind != "audio" && track_row(ui, tk, "None", selected.is_none()) {
                    match kind {
                        "sub" => c.set_subtitle(None),
                        _ => s.local_video_track = Some(None),
                    }
                }
                for (i, t) in tracks
                    .iter()
                    .filter(|t| kind != "sub" || t.external == external)
                    .enumerate()
                {
                    let title = t
                        .title
                        .clone()
                        .or_else(|| t.language.clone())
                        .unwrap_or_else(|| format!("Track {}", i + 1));
                    if external && s.editing_external {
                        let id = ui.scope_id().with(("track_name", c.snapshot().token, t.id));
                        let mut name = ui.data(|d| d.get_temp::<String>(id)).unwrap_or(title);
                        ui.text_edit_singleline(&mut name);
                        ui.data_mut(|d| d.insert_temp(id, name));
                        continue;
                    }
                    let id = ui.scope_id().with(("track_name", c.snapshot().token, t.id));
                    let title = ui.data(|d| d.get_temp::<String>(id)).unwrap_or(title);
                    if track_row(ui, tk, &title, selected == Some(t.id)) {
                        match kind {
                            "audio" => {
                                c.set_audio(t.id);
                            }
                            "sub" => c.set_subtitle(Some(t.id)),
                            _ => {
                                s.local_video_track = None;
                                c.action_mut().vlc_video = Some(t.id);
                            }
                        }
                    }
                }
            });
        ui.add_space(1.);
    }
}

pub(super) fn quick_panel(
    ui: &mut Ui,
    c: &mut PlayerController<'_>,
    s: &mut VlcState,
    canvas: Rect,
    bottom: f32,
) {
    let pal = palette(ui);
    let tk = pal.tokens;

    let tracks = s.quick_panel_tab >= 4;
    let width = (canvas.width() - 40.).clamp(320., 400.);
    let height = (bottom - canvas.top() - 40.).clamp(220., if tracks { 524. } else { 946. });
    egui::Area::new(Id::unique("vlc_quick_panel"))
        .fade_in(false)
        .order(Order::Foreground)
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(pos2(canvas.right() - 20., bottom - 20.))
        .show(ui.ctx(), |ui| {
            bar::theme(ui);
            egui::Frame::new()
                .fill(tk.bg_a3)
                .stroke(Stroke::new(1., tk.divider_bright))
                .corner_radius(10)
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.set_min_height(height);
                    ui.spacing_mut().item_spacing.y = 0.;
                    if s.quick_advanced != Some(s.quick_panel_tab) || tracks {
                        s.quick_advanced = None;
                    }
                    if s.quick_advanced.is_some() {
                        let pal = palette(ui);
                        ui.allocate_ui_with_layout(vec2(width, 50.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add_space(20.);
                            if borderless_icon_button(ui, &pal, VlcIcon::Back, 18., false, crate::tr("Back")) {
                                s.quick_advanced = None;
                            }
                            let tab = [crate::tr("Playback"), "Video", crate::tr("Audio"), crate::tr("Subtitles")][s.quick_panel_tab as usize];
                            ui.label(RichText::new(format!("Advanced {tab}")).font(fonts::inter_medium(16.)).color(tk.fg_a1));
                        });
                    } else if tracks {
                        let mut tab = s.quick_panel_tab - 4;
                        panel_tabs(ui, &tk, &mut tab, &["Video", crate::tr("Audio"), crate::tr("Subtitles")]);
                        s.quick_panel_tab = tab + 4;
                    } else {
                        panel_tabs(
                            ui,
                            &tk,
                            &mut s.quick_panel_tab,
                            &[crate::tr("Playback"), "Video", crate::tr("Audio"), crate::tr("Subtitles")],
                        );
                    }
                    ui.add_space(1.);
                    let footer = if s.quick_advanced.is_some() { 0. } else if tracks {
                        72.
                    } else {
                        125.
                    };
                    let body = height - 51. - footer;
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(20, 0))
                        .show(ui, |ui| {
                            ui.set_width(width - 40.);
                            let mut scroll = egui::ScrollArea::vertical()
                                .id_salt((c.snapshot().token, s.quick_panel_tab, s.quick_advanced))
                                .min_scrolled_height(0.)
                                .max_height(body)
                                .auto_shrink([false, false]);
                            if let Some(y) =
                                ui.data(|d| d.get_temp::<f32>(Id::unique("vlc_shot_scroll_y")))
                            {
                                scroll = scroll.vertical_scroll_offset(y);
                            }
                            scroll.show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 8.;
                                if let Some(tab) = s.quick_advanced {
                                    quick::advanced(ui, &tk, c, tab, &mut s.quick_options);
                                    return;
                                }
                                match s.quick_panel_tab {
                                    4..=6 => track_options(ui, c, s, &tk),
                                    0 => playback_options(ui, c, s, &tk),
                                    _ => quick::show(
                                        ui,
                                        &tk,
                                        c,
                                        s.quick_panel_tab,
                                        &mut s.quick_options,
                                    ),
                                }
                            });
                            ui.spacing_mut().item_spacing.y = 0.;
                            if footer > 0. {
                                if !tracks {
                                    let pos = ui.next_widget_position();
                                    ui.painter().hline(
                                        pos.x - 20. ..=pos.x + width - 20.,
                                        pos.y,
                                        Stroke::new(1., tk.divider_dim),
                                    );
                                }
                                ui.add_space(20.);
                                if !tracks {
                                    let mut preset = s.quick_preset.unwrap_or(5);
                                    if components::dropdown(
                                        ui,
                                        &tk,
                                        ui.scope_id().with("quick_preset"),
                                        width - 40.,
                                        components::SETTING_PRESETS,
                                        &mut preset,
                                        true,
                                        true,
                                    ) {
                                        s.quick_preset = Some(preset);
                                    }
                                    ui.add_space(10.);
                                }
                                if components::button(
                                    ui,
                                    &tk,
                                    width - 40.,
                                    if tracks { None } else { Some("settings") },
                                    if tracks {
                                        "Show Preferences"
                                    } else {
                                        "Open Advanced Settings"
                                    },
                                    false,
                                )
                                .clicked()
                                {
                                    s.preferences_tab = Some(match s.quick_panel_tab {
                                        0 => 0,
                                        1 | 4 => 2,
                                        2 | 5 => 1,
                                        _ => 3,
                                    });
                                    s.quick_advanced = None;
                                    s.quick_panel_open = false;
                                    s.dialog = Some(menus::Dialog::Preferences);
                                }
                            }
                        });
                });
        });
}
