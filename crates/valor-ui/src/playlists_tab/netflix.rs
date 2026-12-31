mod picker;
use super::*;
use crate::cnx_kit::{draw_cnx_icon, CnxIcon};
use crate::history::row::{
    paint_rounded_h_gradient, ACCENT, ACCENT_SURFACE, BG, BORDER, CARD, ELEVATED_SURFACE, HOVER,
    SECONDARY_TEXT, TEXT, TRACK,
};
pub(super) use picker::{clear_picker, episode_title, picker};
use valor_core::models::Collection;

fn icon(ui: &Ui, at: Pos2, kind: CnxIcon, size: f32, color: Color32) {
    draw_cnx_icon(
        ui.painter(),
        Rect::from_center_size(at, Vec2::splat(size)),
        kind,
        color,
        1.7,
    );
}

fn line(ui: &Ui, at: Pos2, width: f32, text: &str, size: f32, ink: Color32) {
    let galley = crate::ui_kit::layout_single_line_ellipsis(
        ui.ctx(),
        text,
        FontId::proportional(size),
        ink,
        width.max(1.),
    );
    ui.painter().galley(at, galley, ink);
}

fn count(n: usize) -> String {
    match n {
        0 => "Empty playlist".into(),
        1 => "1 video".into(),
        _ => format!("{n} videos"),
    }
}

fn button(ui: &mut Ui, label: &str, w: f32, primary: bool, enabled: bool) -> bool {
    let (fill, ink) = if !enabled {
        (TRACK, SECONDARY_TEXT)
    } else if primary {
        (TEXT, BG)
    } else {
        (TRACK, TEXT)
    };
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(label).strong().size(14.).color(ink))
            .fill(fill)
            .stroke(Stroke::NONE)
            .corner_radius(6)
            .min_size(vec2(w, 38.)),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
    .clicked()
}

pub(super) fn card_size(width: f32) -> (f32, f32) {
    let cols = ((width + 16.) / 296.).floor().max(1.);
    let w = ((width + 16.) / cols - 16.).min(400.);
    (w, w * 0.5 + 98.)
}

pub(super) fn new_card(ui: &mut Ui, r: Rect) -> bool {
    let resp = ui
        .interact(
            r,
            ui.scope_id().with("netflix_new_playlist"),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    let hover = resp.hovered() || resp.has_focus();
    ui.painter().rect(
        r,
        10,
        if hover { ELEVATED_SURFACE } else { CARD },
        Stroke::new(1., if hover { ACCENT } else { TRACK }),
        StrokeKind::Inside,
    );
    let c = r.center();
    ui.painter()
        .circle_filled(c - vec2(0., 26.), 24., ACCENT_SURFACE);
    icon(ui, c - vec2(0., 26.), CnxIcon::Plus, 24., ACCENT);
    for (t, y, s, col) in [
        ("Create playlist", 16., 18., TEXT),
        (
            "Start empty, from a folder or queue",
            42.,
            13.,
            SECONDARY_TEXT,
        ),
    ] {
        ui.painter().text(
            c + vec2(0., y),
            Align2::CENTER_CENTER,
            t,
            FontId::proportional(s),
            col,
        );
    }
    resp.clicked()
}

pub(super) fn paint_art(
    ui: &Ui,
    cover: Rect,
    thumbs: &[(&str, Option<PathBuf>)],
    textures: &mut LruTextureCache,
) {
    let p = ui.painter();
    let art = thumbs.iter().find_map(|(fp, path)| {
        textures
            .get_or_request(ui.ctx(), fp, Some(path.as_ref()?))
            .cloned()
    });
    if let Some(tex) = art {
        paint_cover_image(ui, &tex, cover, CornerRadius::same(9));
    } else {
        paint_rounded_h_gradient(
            p,
            cover,
            CornerRadius::same(9),
            Color32::from_rgb(79, 18, 29),
            ELEVATED_SURFACE,
        );
        icon(ui, cover.center(), CnxIcon::Queue, 48., TEXT);
    }
}

pub(super) fn card(
    ui: &mut Ui,
    r: Rect,
    data: &PlaylistCardData<'_>,
    textures: &mut LruTextureCache,
) -> PlaylistCardOutcome {
    if !ui.is_rect_visible(r) {
        return PlaylistCardOutcome::None;
    }
    let id = ui.scope_id().with(("netflix_playlist", data.id));
    let mut cover = r;
    cover.max.y -= 98.;
    let mut open = r;
    open.max.y -= 48.;
    let resp = ui
        .interact(open, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    p.rect_filled(r, 10, CARD);
    paint_art(ui, cover, &data.thumbs, textures);
    if resp.hovered() || resp.has_focus() {
        p.rect_stroke(r, 10, Stroke::new(1., SECONDARY_TEXT), StrokeKind::Inside);
    }
    line(
        ui,
        cover.left_bottom() + vec2(14., 10.),
        r.width() - 28.,
        data.name,
        18.,
        TEXT,
    );
    let mut meta = count(data.item_count);
    if data.total_duration_secs > 0. {
        meta.push_str(&format!(
            "  ·  {}",
            format_total_duration(data.total_duration_secs)
        ));
    }
    line(
        ui,
        cover.left_bottom() + vec2(14., 34.),
        r.width() - 28.,
        &meta,
        13.,
        SECONDARY_TEXT,
    );
    let mut controls = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .max_rect(Rect::from_min_max(
                r.left_bottom() + vec2(12., -48.),
                r.max - vec2(12., 10.),
            ))
            .layout(Layout::left_to_right(Align::Center)),
    );
    controls.spacing_mut().item_spacing.x = 6.;
    let w = (controls.available_width() - 12.) / 3.;
    let playable = data.item_count > 0;
    if button(&mut controls, "Play", w, true, playable) {
        PlaylistCardOutcome::Play(data.id.into())
    } else if button(&mut controls, "Shuffle", w, false, playable) {
        PlaylistCardOutcome::Shuffle(data.id.into())
    } else if button(&mut controls, "Edit", w, false, true) {
        PlaylistCardOutcome::Edit(data.id.into())
    } else if resp.on_hover_text(data.name).clicked() {
        PlaylistCardOutcome::Open(data.id.into())
    } else {
        PlaylistCardOutcome::None
    }
}

pub(super) fn back(ui: &mut Ui) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(106., 24.), Sense::click());
    let ink = if resp.hovered() || resp.has_focus() {
        TEXT
    } else {
        SECONDARY_TEXT
    };
    icon(ui, r.left_center() + vec2(8., 0.), CnxIcon::Back, 16., ink);
    ui.painter().text(
        r.left_center() + vec2(23., 0.),
        Align2::LEFT_CENTER,
        "Playlists",
        FontId::proportional(15.),
        ink,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

pub(super) fn frame() -> egui::Frame {
    egui::Frame::new()
        .inner_margin(22)
        .corner_radius(12)
        .fill(CARD)
        .stroke(Stroke::new(1., TRACK))
}

fn heading(ui: &mut Ui, title: &str) -> bool {
    modal_heading(ui, title, 448.)
}

fn modal_heading(ui: &mut Ui, title: &str, width: f32) -> bool {
    ui.set_width((ui.ctx().content_rect().width() - 66.).clamp(210., width));
    ui.spacing_mut().item_spacing = vec2(8., 6.);
    ui.visuals_mut().override_text_color = Some(TEXT);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
    ui.painter().rect_filled(
        Rect::from_min_size(r.min + vec2(0., 5.), vec2(4., 24.)),
        2,
        ACCENT,
    );
    line(ui, r.min + vec2(14., 2.), r.width() - 50., title, 23., TEXT);
    let c = r.right_center() - vec2(16., 0.);
    let close = ui
        .interact(
            Rect::from_center_size(c, Vec2::splat(32.)),
            ui.scope_id().with("close"),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    ui.painter()
        .circle_filled(c, 16., if close.hovered() { TRACK } else { BG });
    icon(ui, c, CnxIcon::CloseX, 16., TEXT);
    ui.add_space(8.);
    close.on_hover_text("Close").clicked()
}

fn field(ui: &mut Ui, name: &mut String) -> bool {
    let id = ui.scope_id().with("playlist_name");
    let focused = ui.memory(|m| m.has_focus(id));
    let edit = egui::Frame::new()
        .fill(BG)
        .inner_margin(10)
        .corner_radius(6)
        .stroke(Stroke::new(1., if focused { TEXT } else { TRACK }))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(name)
                    .id(id)
                    .font(FontId::proportional(15.))
                    .hint_text("Enter a name")
                    .frame(egui::Frame::NONE)
                    .desired_width(f32::INFINITY),
            )
        })
        .inner;
    edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

pub(super) struct ResultButtons {
    pub submit: bool,
    pub cancel: bool,
}

fn footer(ui: &mut Ui, label: &str, ok: bool, enter: bool, close: bool) -> ResultButtons {
    ui.add_space(8.);
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let submit = button(ui, label, 114., true, ok) || (ok && enter);
            let cancel = button(ui, "Cancel", 80., false, true) || close;
            ResultButtons { submit, cancel }
        })
        .inner
    })
    .inner
}

fn row(
    ui: &mut Ui,
    title: &str,
    detail: &str,
    symbol: CnxIcon,
    selected: bool,
    selectable: bool,
) -> bool {
    let (r, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), 56.),
        if selectable {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hover = selectable && (response.hovered() || response.has_focus());
    let fill = if hover {
        HOVER
    } else if selected {
        ACCENT_SURFACE
    } else {
        ELEVATED_SURFACE
    };
    ui.painter().rect(
        r,
        7,
        fill,
        Stroke::new(1., if selected { ACCENT } else { BORDER }),
        StrokeKind::Inside,
    );
    icon(
        ui,
        r.left_center() + vec2(23., 0.),
        symbol,
        21.,
        if selected { ACCENT } else { TEXT },
    );
    let width = r.width() - if selectable || selected { 86. } else { 56. };
    line(ui, r.min + vec2(44., 8.), width, title, 15., TEXT);
    line(
        ui,
        r.min + vec2(44., 30.),
        width,
        detail,
        12.5,
        SECONDARY_TEXT,
    );
    let end = r.right_center() - vec2(22., 0.);
    if selected {
        icon(ui, end, CnxIcon::Check, 20., TEXT);
    } else if selectable {
        icon(ui, end, CnxIcon::Plus, 18., SECONDARY_TEXT);
    }
    if hover {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
        .on_hover_text(format!("{title}\n{detail}"))
        .clicked()
}

pub(super) fn create(
    ui: &mut Ui,
    name: &mut String,
    sources: &[(String, String, String, Vec<String>)],
    selected: &mut Option<usize>,
) -> ResultButtons {
    let close = heading(ui, "Create playlist");
    ui.label(RichText::new("Playlist name").size(14.));
    let enter = field(ui, name);
    ui.add_space(8.);
    ui.label(RichText::new("Start with").size(14.));
    let active = selected.unwrap_or(0).min(sources.len() - 1);
    *selected = Some(active);
    egui::ScrollArea::vertical()
        .max_height((ui.ctx().content_rect().height() - 288.).clamp(56., 242.))
        .show(ui, |ui| {
            for (i, (title, detail, suggestion, _)) in sources.iter().enumerate() {
                let symbol = if i == 0 {
                    CnxIcon::Plus
                } else if title == "Current queue" {
                    CnxIcon::Queue
                } else {
                    CnxIcon::Folder
                };
                if row(ui, title, detail, symbol, i == active, true) {
                    *selected = Some(i);
                    if name.trim().is_empty() || name == &sources[active].2 {
                        *name = suggestion.clone();
                    }
                }
            }
        });
    footer(ui, "Create", !name.trim().is_empty(), enter, close)
}

pub(super) fn add(
    ctx: &egui::Context,
    state: &mut ShellState,
    matched: Option<&MediaItem>,
    paths: Vec<String>,
    playlists: &[Collection],
    action: &mut ShellAction,
) {
    let target = state.add_to_playlist_target.as_deref().unwrap_or_default();
    let folder = state.add_folder_to_playlist_target.as_deref();
    let remote = valor_core::network_history::is_network(target);
    let server = if remote && matched.is_none() {
        state
            .all_remote_items
            .iter()
            .chain(&state.server_items)
            .find(|m| m.matches_stream(target))
            .map(|m| m.media_item())
    } else {
        None
    };
    let item = matched.or(server.as_ref());
    let (title, detail, symbol) = if let Some(path) = folder {
        (
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            format!("Folder  ·  {}", count(paths.len())),
            CnxIcon::Folder,
        )
    } else if let Some(m) = item {
        let mut info = vec![if remote {
            "Network video".to_owned()
        } else {
            "Local video".to_owned()
        }];
        if m.height.is_some() {
            info.push(crate::shell::format_resolution(m.width, m.height).to_string());
        }
        if m.is_hdr {
            info.push("HDR".into());
        }
        if m.duration > 0. {
            info.push(crate::view_models::format_duration_compact(m.duration));
        }
        if m.size_bytes > 0 {
            info.push(crate::shell::format_file_size(m.size_bytes));
        }
        (
            crate::shell::format_home_title(m),
            info.join("  ·  "),
            CnxIcon::VideoTab,
        )
    } else if remote {
        (
            "Network video".into(),
            "Streaming source".into(),
            CnxIcon::VideoTab,
        )
    } else {
        (
            std::path::Path::new(target)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .replace('.', " "),
            "Local video".into(),
            CnxIcon::VideoTab,
        )
    };
    let mut chosen = None;
    let dialog = egui::Modal::new(egui::Id::unique("netflix_add_playlist"))
        .frame(frame())
        .backdrop_color(Color32::from_black_alpha(185))
        .show(ctx, |ui| {
            let close = heading(ui, "Add to playlist");
            row(ui, &title, &detail, symbol, false, false);
            ui.add_space(6.);
            if !playlists.is_empty() {
                ui.label(RichText::new("Your playlists").size(14.));
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 304.).clamp(56., 242.))
                    .show(ui, |ui| {
                        for pl in playlists {
                            let added = folder.is_none()
                                && pl.item_ids.iter().any(|k| {
                                    k.eq_ignore_ascii_case(target)
                                        || item.is_some_and(|m| k == &m.id || k == &m.fingerprint)
                                });
                            let detail = if added {
                                format!("Added  ·  {}", count(pl.item_ids.len()))
                            } else {
                                count(pl.item_ids.len())
                            };
                            if row(ui, &pl.name, &detail, CnxIcon::Queue, added, !added) {
                                chosen = Some(pl.id.clone());
                            }
                        }
                    });
                ui.add_space(6.);
            }
            ui.label(RichText::new("New playlist").size(14.));
            let enter = field(ui, &mut state.new_playlist_name);
            footer(
                ui,
                "Create & Add",
                !state.new_playlist_name.trim().is_empty(),
                enter,
                close,
            )
        });
    if dialog.inner.cancel || dialog.should_close() {
        state.add_to_playlist_target = None;
        state.add_folder_to_playlist_target = None;
    } else if let Some(playlist_id) = chosen {
        *action = if folder.is_some() {
            ShellAction::AddItemsToPlaylist {
                playlist_id,
                item_paths: paths,
            }
        } else {
            ShellAction::AddToPlaylist {
                playlist_id,
                item_path: target.to_owned(),
            }
        };
        state.add_to_playlist_target = None;
        state.add_folder_to_playlist_target = None;
    } else if dialog.inner.submit {
        let name = state.new_playlist_name.trim().to_owned();
        state.new_playlist_name.clear();
        // The app consumes the pending single target when handling CreatePlaylist.
        *action = if folder.is_some() {
            state.add_folder_to_playlist_target = None;
            ShellAction::CreatePlaylistWithItems {
                name,
                item_paths: paths,
            }
        } else {
            ShellAction::CreatePlaylist(name)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overview_renders_cover_actions_and_create_tile() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::from_skin_id("netflix");
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        state.playlists.push(Collection {
            id: "test".into(),
            name: "Weekend".into(),
            collection_type: "playlist".into(),
            item_ids: vec!["one".into()],
            current_index: 0,
            last_played_at: None,
            is_pinned: false,
        });
        let mut textures = LruTextureCache::new();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(910., 440.));
        for _ in 0..2 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    render_playlists_view(
                        ui,
                        &mut state,
                        &[],
                        &tokens,
                        &mut textures,
                        &mut ShellAction::None,
                    );
                },
            );
            out.textures_delta.clear();
            assert!(!out
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if matches!(t.galley.text(), "Playlists" | "1 playlist")
                    || t.galley.text().contains("New playlist"))));
            for label in [
                "Weekend",
                "1 video",
                "Play",
                "Shuffle",
                "Edit",
                "Create playlist",
            ] {
                assert!(out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t)
                    if t.galley.text()==label && screen.contains_rect(Rect::from_min_size(t.pos,t.galley.size())))), "{label}");
            }
        }
    }

    #[test]
    fn compact_add_keeps_actions_visible_and_hides_stream_url() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        let tokens = ShellTokens::from_skin_id("netflix");
        state.add_to_playlist_target = Some("https://example.org/secret-stream-id".into());
        for i in 0..10 {
            state.playlists.push(Collection {
                id: i.to_string(),
                name: format!("Watch later {i}"),
                collection_type: "playlist".into(),
                item_ids: vec![],
                current_index: 0,
                last_played_at: None,
                is_pinned: false,
            });
        }
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(380., 430.));
        let mut action = ShellAction::None;
        let mut run = |events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    render_add_to_playlist_modal(ui.ctx(), &mut state, &[], &tokens, &mut action);
                },
            );
            out.textures_delta.clear();
            out
        };
        for _ in 0..3 {
            let _ = run(vec![]);
        }
        let out = run(vec![]);
        let labels = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.text(), Rect::from_min_size(t.pos, t.galley.size())))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(!labels.iter().any(|(t, _)| t.contains("secret-stream-id")));
        for label in ["Network video", "New playlist", "Create & Add", "Cancel"] {
            assert!(
                labels
                    .iter()
                    .any(|(t, r)| *t == label && screen.contains_rect(*r)),
                "{label} {labels:?}"
            );
        }
        let pos = labels
            .iter()
            .find(|(t, _)| *t == "Watch later 0")
            .unwrap()
            .1
            .center();
        for pressed in [true, false] {
            let _ = run(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]);
        }
        assert!(
            matches!(action,ShellAction::AddToPlaylist{playlist_id,item_path} if playlist_id=="0" && item_path.ends_with("secret-stream-id"))
        );
    }
}
