use super::*;

pub(super) enum Title<'a> {
    Movie(&'a MovieCardViewModel),
    Series(&'a SeriesCardViewModel),
}

fn dots(ui: &Ui, center: Pos2, t: f32) {
    let (x, y) = (t * std::f32::consts::FRAC_PI_2).sin_cos();
    for i in [-6., 0., 6.] {
        let p = center + vec2(x, y) * i;
        ui.painter()
            .circle_filled(p, 2.6, Color32::from_black_alpha(110));
        ui.painter().circle_filled(p, 2., Color32::WHITE);
    }
}

pub(super) fn show(
    ui: &mut Ui,
    card: &egui::Response,
    title: Title<'_>,
    state: &ShellState,
    action: &mut ShellAction,
) {
    let rect = Rect::from_min_size(card.rect.right_top() - vec2(32., 0.), Vec2::splat(32.));
    let trigger = ui
        .interact(rect, card.id.with("dots"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    trigger.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "More options"));
    let id = trigger.id.with("options");
    let open = egui::Popup::is_id_open(ui.ctx(), id);
    let track = id.with("track");
    if !open {
        ui.data_mut(|d| d.remove::<bool>(track));
    }
    if trigger.hovered() || open {
        crate::showcase::dismiss_preview(ui.ctx());
    }
    crate::more::action_help(&trigger, "More options");
    let rotation = ui.ctx().animate_bool_with_time(
        trigger.id.with("turn"),
        open,
        if state.settings_reduce_motion {
            0.
        } else {
            0.18
        },
    );
    if !open {
        dots(ui, rect.center(), rotation);
    }
    let width = card.rect.width().clamp(172., 210.);
    egui::Popup::menu(&trigger)
        .id(id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .align(egui::RectAlign::BOTTOM_END)
        .align_alternatives(&[])
        .gap(-rect.height())
        .width(width)
        .frame(egui::Frame::NONE)
        .show(|ui| {
            let (fp, path, watched) = match title {
                Title::Movie(m) => (&m.primary_fingerprint, &m.primary_file_path, m.is_watched),
                Title::Series(s) => (&s.primary_fingerprint, &s.primary_file_path, s.is_completed),
            };
            let list = state
                .playlists
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case("Watchlist"));
            let saved = list.and_then(|p| {
                p.item_ids
                    .iter()
                    .find(|v| *v == fp || *v == path)
                    .map(|v| (p, v))
            });
            let remote = card_is_remote(path);
            let t = crate::motion::popup(ui, id.with("reveal"), state.settings_reduce_motion);
            let (panel, _) = ui.allocate_exact_size(vec2(width, 336.), Sense::hover());
            let mut visible = panel;
            visible.max.y = panel.top() + 32. + 304. * t;
            ui.shrink_clip_rect(visible);
            ui.painter()
                .rect_filled(visible, 12, Color32::from_rgb(27, 27, 32));
            let close = Rect::from_min_size(panel.right_top() - vec2(32., 0.), Vec2::splat(32.));
            dots(ui, close.center(), rotation);
            if ui
                .interact(close, id.with("close"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                ui.close();
            }
            let tracking = ui.data(|d| d.get_temp::<bool>(track).unwrap_or(false));
            let rows = [
                (
                    "bookmark-simple",
                    if saved.is_some() {
                        "Unwatchlist"
                    } else {
                        "Watchlist"
                    },
                ),
                (
                    "check",
                    if !tracking { "Track…" } else if watched {
                        "Mark unwatched"
                    } else {
                        "Mark watched"
                    },
                ),
                ("queue", "Manage lists…"),
                if remote {
                    ("plus", crate::tr("Add to queue"))
                } else {
                    ("cloud", "Share")
                },
                ("shuffle", "Start a mixtape"),
                ("fix-match", "Change TMDB…"),
                ("trash", "Remove from library"),
            ];
            for (i, (icon, label)) in rows.into_iter().enumerate() {
                let row = Rect::from_min_size(
                    panel.min + vec2(6., 38. + 42. * i as f32),
                    vec2(width - 12., 40.),
                );
                let r = ui
                    .interact(row, id.with(i), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
                if r.hovered() {
                    ui.painter()
                        .rect_filled(row, 10, Color32::from_rgb(46, 46, 51));
                }
                crate::icons::paint_asset(
                    ui.painter(),
                    Rect::from_center_size(row.left_center() + vec2(21., 0.), Vec2::splat(20.)),
                    icon,
                    crate::more::LIST_ICON,
                );
                ui.painter().text(
                    row.left_center() + vec2(42., 0.),
                    Align2::LEFT_CENTER,
                    label,
                    crate::cnx_theme::font_outfit_semibold(13.5),
                    Color32::WHITE,
                );
                crate::more::action_help(&r, label);
                if !r.clicked() {
                    continue;
                }
                if i == 1 && !tracking {
                    ui.data_mut(|d| d.insert_temp(track, true));
                    continue;
                }
                *action = match i {
                    0 => {
                        if let Some((p, v)) = saved {
                            ShellAction::RemoveFromPlaylist {
                                playlist_id: p.id.clone(),
                                item_id: v.clone(),
                            }
                        } else if let Some(p) = list {
                            ShellAction::AddToPlaylist {
                                playlist_id: p.id.clone(),
                                item_path: path.clone(),
                            }
                        } else {
                            ShellAction::CreatePlaylistWithItems {
                                name: "Watchlist".into(),
                                item_paths: vec![path.clone()],
                            }
                        }
                    }
                    1 => match title {
                        Title::Movie(m) => ShellAction::MarkMovieWatched {
                            fingerprint: fp.clone(),
                            duration: m.duration_secs,
                            watched: !watched,
                        },
                        Title::Series(s) => ShellAction::MarkSeriesWatched {
                            series_key: s.series_key.clone(),
                            mark_watched: !watched,
                        },
                    },
                    2 => ShellAction::OpenAddToPlaylistModal(path.clone()),
                    3 if remote => ShellAction::EnqueueMedia(vec![path.into()]),
                    3 => ShellAction::QuickSharePath {
                        scope_kind: "item".into(),
                        target_path: path.into(),
                    },
                    5 => ShellAction::ChangeTmdb(fp.clone()),
                    6 => ShellAction::RemoveFromLibrary(fp.clone()),
                    _ => ShellAction::ShufflePlay(match title {
                        Title::Series(s) => s
                            .episodes
                            .iter()
                            .filter(|e| !e.is_missing)
                            .map(|e| e.file_path.clone().into())
                            .collect(),
                        Title::Movie(_) => state
                            .library_cache
                            .active_items
                            .iter()
                            .filter(|e| !e.is_missing && e.series_id.is_none())
                            .map(|e| e.file_path.clone().into())
                            .collect(),
                    }),
                };
                ui.close();
            }
        });
}
