use crate::components::{
    paint_2x2_mosaic, show_dashed_create_playlist_card, ActionButton, ButtonIcon, PlaylistCard,
    PlaylistCardData, PlaylistCardOutcome,
};
use crate::design_tokens::{
    colors, format_total_duration, metrics, paint_cover_image, paint_dashed_border,
    paint_gradient_tile, radii,
};
use crate::icons::IconRegistry;
use crate::shell::ShellAction;
use crate::shell_state::ShellState;
use crate::shell_tokens::ShellTokens;
use crate::texture_cache::LruTextureCache;
use crate::theme::ValorTheme;
use crate::ui_kit::contrast_on_accent;
use crate::view_models::{SortOption, ViewMode};
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Key, Layout, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use std::collections::HashSet;
use std::path::PathBuf;
use valor_core::models::MediaItem;

pub struct LibraryCtx<'a> {
    pub theme: &'a ValorTheme,
    pub icons: &'a IconRegistry,
    pub texture_cache: &'a mut LruTextureCache,
    pub search_query: &'a str,
    pub sort_option: SortOption,
    pub view_mode: ViewMode,
    pub playlists_count: usize,
    pub content_rect: Rect,
}

pub fn render(_ui: &mut Ui, _ctx: &mut LibraryCtx) {}

fn resolve_playlist_items<'a>(
    item_ids: &[String],
    items: &'a [MediaItem],
) -> Vec<(String, Option<&'a MediaItem>)> {
    item_ids
        .iter()
        .map(|key| {
            let found = items.iter().find(|m| {
                &m.id == key || &m.fingerprint == key || m.file_path.eq_ignore_ascii_case(key)
            });
            (key.clone(), found)
        })
        .collect()
}

pub fn render_playlists_view(
    ui: &mut Ui,
    state: &mut ShellState,
    items: &[MediaItem],
    tokens: &ShellTokens,
    textures: &mut LruTextureCache,
    action: &mut ShellAction,
) {
    let playlists: Vec<_> = state
        .playlists
        .iter()
        .filter(|c| c.collection_type == "playlist")
        .cloned()
        .collect();

    let new_modal_id = ui.scope_id().with("pl_new_modal_open");
    let source_modal_id = ui.scope_id().with("pl_source_modal_idx");
    let rename_id_key = ui.scope_id().with("pl_rename_id");
    let rename_buf_key = ui.scope_id().with("pl_rename_buf");

    let mut new_modal_open: bool = ui.data(|d| d.get_temp(new_modal_id)).unwrap_or(false);
    let mut selected_source_idx: Option<usize> = ui.data(|d| d.get_temp(source_modal_id)).flatten();
    let mut rename_id: Option<String> = ui.data(|d| d.get_temp(rename_id_key)).flatten();
    let mut rename_buf: String = ui.data(|d| d.get_temp(rename_buf_key)).unwrap_or_default();

    ui.painter().rect_filled(ui.max_rect(), CornerRadius::ZERO, tokens.window_bg);

    if let Some(sel_id) = state.selected_playlist_id.clone() {
        if let Some(pl) = playlists.iter().find(|p| p.id == sel_id).cloned() {
            render_playlist_detail_page(ui, state, &pl, items, tokens, textures, action);
        } else {
            state.selected_playlist_id = None;
        }
    }

    if state.selected_playlist_id.is_none() {
        crate::ui_helpers::slim_vscroll(ui, "playlists_overview_scroll", |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin {
                    left: 0,
                    right: 24,
                    top: 0,
                    bottom: 16,
                })
                .show(ui, |ui| {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Playlists")
                        .size(32.0)
                        .strong()
                        .color(tokens.text_primary),
                );
                let sub = if playlists.is_empty() {
                    "No playlists yet".to_string()
                } else if playlists.len() == 1 {
                    "1 playlist".to_string()
                } else {
                    format!("{} playlists", playlists.len())
                };
                ui.label(RichText::new(sub).size(14.0).color(tokens.text_secondary));
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ActionButton::primary(
                    ui.scope_id().with("pl_header_new_btn"),
                    Some(ButtonIcon::Plus),
                    "New playlist",
                )
                .show(ui)
                .clicked()
                {
                    new_modal_open = true;
                    selected_source_idx = None;
                    state.new_playlist_name.clear();
                }
            });
        });

        ui.add_space(20.0);
        let avail_w = ui.available_width().max(300.0);
        let card_w = metrics::PLAYLIST_CARD_WIDTH.min(avail_w);
        let card_h = metrics::PLAYLIST_MOSAIC_HEIGHT + 132.0;

        if playlists.is_empty() {
            let center_w = card_w.max(320.0).min(avail_w);
            let center_h = 220.0;
            let avail_h = ui.available_height().max(center_h + 24.0);
            let top_pad = ((avail_h - center_h) * 0.35).max(16.0);
            ui.add_space(top_pad);
            let (_, area_r) = ui.allocate_space(Vec2::new(avail_w, center_h));
            let card_r = Rect::from_center_size(area_r.center(), Vec2::new(center_w, center_h));
            if show_dashed_create_playlist_card(
                ui,
                card_r,
                Some("Pick a folder or active playback queue to bundle videos together."),
            ) {
                new_modal_open = true;
                selected_source_idx = None;
                state.new_playlist_name.clear();
            }
        } else {
            let gap = 16.0;
            let cols = (((avail_w + gap) / (card_w + gap)).floor() as usize).max(1);
            let total_cards = playlists.len() + 1;
            let rows = total_cards.div_ceil(cols);

            for row in 0..rows {
                let (_, row_r) = ui.allocate_space(Vec2::new(avail_w, card_h + gap));
                for c_idx in 0..cols {
                    let idx = row * cols + c_idx;
                    if idx >= total_cards {
                        break;
                    }
                    let x = row_r.min.x + c_idx as f32 * (card_w + gap);
                    let card_r = Rect::from_min_size(Pos2::new(x, row_r.min.y), Vec2::new(card_w, card_h));

                    if idx < playlists.len() {
                        let pl = &playlists[idx];
                        let resolved = resolve_playlist_items(&pl.item_ids, items);
                        let total_secs: f64 = resolved
                            .iter()
                            .filter_map(|(_, m)| m.map(|item| item.duration))
                            .sum();
                        let thumbs: Vec<(&str, Option<PathBuf>)> = resolved
                            .iter()
                            .filter_map(|(_, m)| {
                                m.map(|item| {
                                    (
                                        item.fingerprint.as_str(),
                                        crate::media_pages::thumbnail_path(&item.fingerprint),
                                    )
                                })
                            })
                            .take(4)
                            .collect();

                        let data = PlaylistCardData {
                            id: &pl.id,
                            name: &pl.name,
                            item_count: pl.item_ids.len(),
                            total_duration_secs: total_secs,
                            thumbs,
                        };
                        match PlaylistCard::show(ui, card_r, &data, textures) {
                            PlaylistCardOutcome::None => {}
                            PlaylistCardOutcome::Open(id) | PlaylistCardOutcome::Edit(id) => {
                                state.selected_playlist_id = Some(id);
                            }
                            PlaylistCardOutcome::Play(id) => {
                                *action = ShellAction::PlayPlaylist(id);
                            }
                            PlaylistCardOutcome::Shuffle(id) => {
                                *action = ShellAction::ShufflePlaylist(id);
                            }
                        }
                    } else if show_dashed_create_playlist_card(ui, card_r, None) {
                        new_modal_open = true;
                        selected_source_idx = None;
                        state.new_playlist_name.clear();
                    }
                }
            }
        }
                });
        });
    }

    if new_modal_open {
        let mut open = true;
        let mut sources: Vec<(String, Vec<String>)> = vec![("Empty playlist".to_string(), Vec::new())];
        if !state.active_queue_paths.is_empty() {
            let q_paths: Vec<String> = state
                .active_queue_paths
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect();
            sources.push((format!("Current queue ({} items)", q_paths.len()), q_paths));
        }
        for r in &state.root_folders {
            let folder_paths: Vec<String> = items
                .iter()
                .filter(|m| {
                    !m.is_missing
                        && valor_core::path_utils::path_is_within(
                            std::path::Path::new(&m.file_path),
                            &r.path,
                        )
                })
                .map(|m| m.file_path.clone())
                .collect();
            if !folder_paths.is_empty() {
                sources.push((
                    format!("Folder: {} ({} videos)", r.name, folder_paths.len()),
                    folder_paths,
                ));
            }
        }

        egui::Window::new("Create playlist")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::NONE
                    .fill(colors::CARD)
                    .stroke(Stroke::new(1.0, colors::BORDER))
                    .corner_radius(radii::CARD)
                    .inner_margin(egui::Margin::same(18)),
            )
            .show(ui.ctx(), |ui| {
                ui.set_width(360.0);
                ui.label(RichText::new("Playlist name").size(13.0).color(colors::MUTED));
                ui.add_space(6.0);
                ui.add(
                    egui::TextEdit::singleline(&mut state.new_playlist_name)
                        .hint_text("Playlist name...")
                        .desired_width(350.0),
                );
                ui.add_space(12.0);
                ui.label(
                    RichText::new("Populate from folder or queue")
                        .size(13.0)
                        .color(colors::MUTED),
                );
                ui.add_space(6.0);
                let active_idx = selected_source_idx.unwrap_or(0).min(sources.len().saturating_sub(1));
                egui::ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                    for (s_idx, (s_lbl, _)) in sources.iter().enumerate() {
                        let picked = s_idx == active_idx;
                        let resp = ui.selectable_label(picked, RichText::new(s_lbl).size(13.0).color(colors::TEXT));
                        if resp.clicked() {
                            selected_source_idx = Some(s_idx);
                            if state.new_playlist_name.trim().is_empty() && s_idx > 0 {
                                if let Some(clean) = s_lbl
                                    .strip_prefix("Folder: ")
                                    .and_then(|s| s.split(" (").next())
                                {
                                    state.new_playlist_name = clean.to_string();
                                }
                            }
                        }
                    }
                });
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if ActionButton::secondary(
                        ui.scope_id().with("pl_create_cancel"),
                        None,
                        "Cancel",
                    )
                    .show(ui)
                    .clicked()
                    {
                        new_modal_open = false;
                    }
                    if ActionButton::primary(
                        ui.scope_id().with("pl_create_submit"),
                        Some(ButtonIcon::Plus),
                        "Create",
                    )
                    .show(ui)
                    .clicked()
                        && !state.new_playlist_name.trim().is_empty()
                    {
                        let name = state.new_playlist_name.trim().to_string();
                        let picked_paths = sources
                            .get(active_idx)
                            .map(|(_, p)| p.clone())
                            .unwrap_or_default();
                        *action = if picked_paths.is_empty() {
                            ShellAction::CreatePlaylist(name)
                        } else {
                            ShellAction::CreatePlaylistWithItems {
                                name,
                                item_paths: picked_paths,
                            }
                        };
                        state.new_playlist_name.clear();
                        selected_source_idx = None;
                        new_modal_open = false;
                    }
                });
            });
        if !open {
            new_modal_open = false;
        }
    }

    if let Some(rid) = rename_id.clone() {
        let mut open = true;
        egui::Window::new("Rename playlist")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::NONE
                    .fill(colors::CARD)
                    .stroke(Stroke::new(1.0, colors::BORDER))
                    .corner_radius(radii::CARD)
                    .inner_margin(egui::Margin::same(18)),
            )
            .show(ui.ctx(), |ui| {
                ui.set_width(320.0);
                ui.add(
                    egui::TextEdit::singleline(&mut rename_buf)
                        .hint_text("Playlist name...")
                        .desired_width(310.0),
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ActionButton::secondary(
                        ui.scope_id().with("pl_ren_cancel"),
                        None,
                        "Cancel",
                    )
                    .show(ui)
                    .clicked()
                    {
                        rename_id = None;
                    }
                    if ActionButton::primary(
                        ui.scope_id().with("pl_ren_save"),
                        Some(ButtonIcon::Check),
                        "Save",
                    )
                    .show(ui)
                    .clicked()
                        && !rename_buf.trim().is_empty()
                    {
                        *action = ShellAction::RenamePlaylist {
                            playlist_id: rid.clone(),
                            name: rename_buf.trim().to_string(),
                        };
                        rename_id = None;
                    }
                });
            });
        if !open {
            rename_id = None;
        }
    }

    ui.data_mut(|d| {
        d.insert_temp(new_modal_id, new_modal_open);
        d.insert_temp(source_modal_id, selected_source_idx);
        d.insert_temp(rename_id_key, rename_id);
        d.insert_temp(rename_buf_key, rename_buf);
    });
}

pub fn render_add_to_playlist_modal(
    ctx: &egui::Context,
    state: &mut ShellState,
    items: &[MediaItem],
    tokens: &ShellTokens,
    action: &mut ShellAction,
) {
    let single_target = state.add_to_playlist_target.clone();
    let folder_target = state.add_folder_to_playlist_target.clone();
    if single_target.is_none() && folder_target.is_none() {
        return;
    }

    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        state.add_to_playlist_target = None;
        state.add_folder_to_playlist_target = None;
        return;
    }

    let folder_paths: Vec<String> = if let Some(ref fpath) = folder_target {
        items
            .iter()
            .filter(|m| {
                !m.is_missing
                    && valor_core::path_utils::path_is_within(
                        std::path::Path::new(&m.file_path),
                        fpath,
                    )
            })
            .map(|m| m.file_path.clone())
            .collect()
    } else {
        Vec::new()
    };

    let matched_item: Option<&MediaItem> = single_target.as_ref().and_then(|tp| {
        items
            .iter()
            .find(|m| m.file_path.eq_ignore_ascii_case(tp))
    });

    let playlists: Vec<_> = state
        .playlists
        .iter()
        .filter(|c| c.collection_type == "playlist")
        .cloned()
        .collect();

    let screen_rect = ctx.content_rect();
    let modal_w = (screen_rect.width() - 40.0).clamp(340.0, 440.0);
    let list_max_h = 220.0_f32;
    let rows_h = if playlists.is_empty() {
        76.0
    } else {
        (playlists.len() as f32 * 54.0 - 6.0).clamp(52.0, list_max_h)
    };
    let modal_h = (296.0 + rows_h).min((screen_rect.height() - 40.0).max(320.0));
    let modal_rect = Rect::from_center_size(screen_rect.center(), vec2(modal_w, modal_h));

    let mut close_modal = false;

    egui::Area::new(egui::Id::new("valor_add_to_playlist_modal"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen_rect.min)
        .show(ctx, |ui| {
            let backdrop = ui.allocate_rect(screen_rect, Sense::click());
            let scrim_alpha = if tokens.is_light_mode { 110 } else { 175 };
            ui.painter().rect_filled(
                screen_rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, scrim_alpha),
            );
            if backdrop.clicked() {
                if let Some(p) = backdrop.interact_pointer_pos() {
                    if !modal_rect.contains(p) {
                        close_modal = true;
                        return;
                    }
                }
            }

            ui.allocate_rect(modal_rect, Sense::click());
            crate::ui_helpers::paint_modal_card(ui, modal_rect, 18, tokens);

            let inner = modal_rect.shrink(22.0);
            let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            cui.set_clip_rect(inner);

            cui.horizontal(|ui| {
                let (badge_r, _) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::hover());
                ui.painter().rect(
                    badge_r,
                    CornerRadius::same(11),
                    tokens.soft_accent,
                    Stroke::new(1.0, tokens.accent.gamma_multiply(0.35)),
                    StrokeKind::Inside,
                );
                let ico_r = Rect::from_center_size(badge_r.center(), vec2(18.0, 18.0));
                crate::cnx_kit::draw_cnx_icon(
                    ui.painter(),
                    ico_r,
                    crate::cnx_kit::CnxIcon::Queue,
                    tokens.accent,
                    1.8,
                );
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(
                        RichText::new("Add to Playlist")
                            .font(crate::cnx_theme::font_outfit_semibold(17.5))
                            .color(tokens.text_primary),
                    );
                    let subtitle = if folder_target.is_some() {
                        format!(
                            "Add {} video{} from folder",
                            folder_paths.len(),
                            if folder_paths.len() == 1 { "" } else { "s" }
                        )
                    } else {
                        "Pick a collection or create a new one".to_string()
                    };
                    ui.label(
                        RichText::new(subtitle)
                            .font(crate::cnx_theme::font_outfit_regular(12.0))
                            .color(tokens.text_secondary),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if crate::ui_helpers::modal_close_button(
                        ui,
                        ui.make_persistent_id("add_pl_close_btn"),
                        tokens,
                    )
                    .clicked()
                    {
                        close_modal = true;
                    }
                });
            });

            cui.add_space(14.0);

            let preview_h = 54.0;
            let preview_w = cui.available_width();
            let (prev_rect, prev_resp) =
                cui.allocate_exact_size(vec2(preview_w, preview_h), Sense::hover());
            ui.painter().rect(
                prev_rect,
                CornerRadius::same(12),
                tokens.field_fill,
                Stroke::new(1.0, tokens.divider),
                StrokeKind::Inside,
            );

            let thumb_r = Rect::from_min_size(
                pos2(prev_rect.left() + 10.0, prev_rect.center().y - 17.0),
                vec2(34.0, 34.0),
            );
            ui.painter().rect(
                thumb_r,
                CornerRadius::same(9),
                tokens.card_fill,
                Stroke::new(1.0, tokens.card_border),
                StrokeKind::Inside,
            );
            let thumb_ico = if folder_target.is_some() {
                crate::cnx_kit::CnxIcon::Folder
            } else {
                crate::cnx_kit::CnxIcon::VideoTab
            };
            crate::cnx_kit::draw_cnx_icon(
                ui.painter(),
                Rect::from_center_size(thumb_r.center(), vec2(16.0, 16.0)),
                thumb_ico,
                tokens.accent,
                1.6,
            );

            let text_left = thumb_r.right() + 10.0;
            let text_max_w = (prev_rect.right() - 12.0 - text_left).max(40.0);
            let (title_line, meta_line, hover_tip, is_hdr) = if let Some(ref fpath) = folder_target
            {
                let fname = fpath
                    .file_name()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| fpath.display().to_string());
                (
                    fname,
                    format!(
                        "{} video{} in folder",
                        folder_paths.len(),
                        if folder_paths.len() == 1 { "" } else { "s" }
                    ),
                    fpath.display().to_string(),
                    false,
                )
            } else if let Some(item) = matched_item {
                let title = crate::shell::format_home_title(item);
                let res = crate::shell::format_resolution(item.width, item.height);
                let ext = std::path::Path::new(&item.file_path)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_uppercase())
                    .unwrap_or_default();
                let size = crate::shell::format_file_size(item.size_bytes);
                let mut parts = vec![res.to_string()];
                if !ext.is_empty() {
                    parts.push(ext);
                }
                if !size.is_empty() {
                    parts.push(size);
                }
                if item.duration > 0.0 {
                    parts.push(crate::view_models::format_duration_compact(item.duration));
                }
                let fname = std::path::Path::new(&item.file_path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&item.file_path)
                    .to_string();
                (title, parts.join(" · "), fname, item.is_hdr)
            } else if let Some(ref tp) = single_target {
                let fname = PathBuf::from(tp)
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| tp.clone());
                let stem = PathBuf::from(tp)
                    .file_stem()
                    .map(|s| s.to_string_lossy().replace('.', " "))
                    .unwrap_or_else(|| fname.clone());
                (stem, "Local video".to_string(), fname, false)
            } else {
                (String::new(), String::new(), String::new(), false)
            };

            let hdr_reserve = if is_hdr { 38.0 } else { 0.0 };
            let title_g = crate::ui_kit::layout_single_line_ellipsis(
                ctx,
                &title_line,
                crate::cnx_theme::font_outfit_semibold(13.5),
                tokens.text_primary,
                (text_max_w - hdr_reserve).max(40.0),
            );
            ui.painter().galley(
                pos2(text_left, prev_rect.top() + 10.0),
                title_g,
                tokens.text_primary,
            );
            let meta_g = crate::ui_kit::layout_single_line_ellipsis(
                ctx,
                &meta_line,
                crate::cnx_theme::font_mono(11.0),
                tokens.text_secondary,
                (text_max_w - hdr_reserve).max(40.0),
            );
            ui.painter().galley(
                pos2(text_left, prev_rect.top() + 30.0),
                meta_g,
                tokens.text_secondary,
            );
            if is_hdr {
                let hdr_r = Rect::from_min_size(
                    pos2(prev_rect.right() - 44.0, prev_rect.center().y - 9.5),
                    vec2(34.0, 19.0),
                );
                ui.painter()
                    .rect_filled(hdr_r, CornerRadius::same(6), tokens.soft_accent);
                ui.painter().text(
                    hdr_r.center(),
                    Align2::CENTER_CENTER,
                    "HDR",
                    crate::cnx_theme::font_outfit_semibold(10.0),
                    tokens.accent,
                );
            }
            if !hover_tip.is_empty() {
                prev_resp.on_hover_text(hover_tip);
            }

            cui.add_space(14.0);

            cui.horizontal(|ui| {
                ui.label(
                    RichText::new("YOUR PLAYLISTS")
                        .font(crate::cnx_theme::font_outfit_semibold(10.5))
                        .color(tokens.text_tertiary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{}", playlists.len()))
                            .font(crate::cnx_theme::font_mono(10.5))
                            .color(tokens.text_tertiary),
                    );
                });
            });
            cui.add_space(6.0);

            if playlists.is_empty() {
                let (empty_r, _) =
                    cui.allocate_exact_size(vec2(cui.available_width(), 72.0), Sense::hover());
                ui.painter().rect(
                    empty_r,
                    CornerRadius::same(12),
                    tokens.field_fill,
                    Stroke::new(1.0, tokens.divider),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    pos2(empty_r.center().x, empty_r.center().y - 9.0),
                    Align2::CENTER_CENTER,
                    "No playlists yet",
                    crate::cnx_theme::font_outfit_semibold(13.0),
                    tokens.text_primary,
                );
                ui.painter().text(
                    pos2(empty_r.center().x, empty_r.center().y + 10.0),
                    Align2::CENTER_CENTER,
                    "Name your first playlist below to create & add.",
                    crate::cnx_theme::font_outfit_regular(11.5),
                    tokens.text_secondary,
                );
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("add_to_playlist_scroll")
                    .max_height(list_max_h)
                    .auto_shrink([false, true])
                    .show(&mut cui, |ui| {
                        let row_w = ui.available_width();
                        for (idx, pl) in playlists.iter().enumerate() {
                            let already_added = if let Some(item) = matched_item {
                                pl.item_ids.iter().any(|k| {
                                    k == &item.id
                                        || k == &item.fingerprint
                                        || k.eq_ignore_ascii_case(&item.file_path)
                                })
                            } else if let Some(ref tp) = single_target {
                                pl.item_ids.iter().any(|k| k.eq_ignore_ascii_case(tp))
                            } else {
                                false
                            };

                            let (row_r, row_resp) =
                                ui.allocate_exact_size(vec2(row_w, 48.0), Sense::click());
                            if row_resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }

                            let fill = if row_resp.hovered() {
                                tokens.hover_fill
                            } else if already_added {
                                tokens.selected_fill
                            } else {
                                tokens.field_fill
                            };
                            let border = if row_resp.hovered() {
                                tokens.accent.gamma_multiply(0.65)
                            } else if already_added {
                                tokens.accent.gamma_multiply(0.45)
                            } else {
                                tokens.card_border
                            };
                            ui.painter().rect(
                                row_r,
                                CornerRadius::same(11),
                                fill,
                                Stroke::new(1.0, border),
                                StrokeKind::Inside,
                            );

                            let av_r = Rect::from_min_size(
                                pos2(row_r.left() + 9.0, row_r.center().y - 15.0),
                                vec2(30.0, 30.0),
                            );
                            let hash = pl
                                .name
                                .bytes()
                                .fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize));
                            let av_bg = if already_added {
                                tokens.soft_accent
                            } else {
                                tokens.avatar_palette[hash % tokens.avatar_palette.len()]
                            };
                            let av_fg = if already_added {
                                tokens.accent
                            } else {
                                Color32::WHITE
                            };
                            ui.painter().rect_filled(av_r, CornerRadius::same(8), av_bg);
                            let initial = pl
                                .name
                                .chars()
                                .next()
                                .map(|c| c.to_uppercase().to_string())
                                .unwrap_or_else(|| "P".to_string());
                            ui.painter().text(
                                av_r.center(),
                                Align2::CENTER_CENTER,
                                initial,
                                crate::cnx_theme::font_outfit_semibold(13.0),
                                av_fg,
                            );

                            let pill_w = if already_added { 68.0 } else { 62.0 };
                            let pill_r = Rect::from_min_size(
                                pos2(row_r.right() - pill_w - 10.0, row_r.center().y - 13.0),
                                vec2(pill_w, 26.0),
                            );
                            let (pill_bg, pill_fg, pill_border) = if already_added {
                                (
                                    tokens.soft_accent,
                                    tokens.accent,
                                    tokens.accent.gamma_multiply(0.35),
                                )
                            } else if row_resp.hovered() {
                                (
                                    tokens.accent,
                                    contrast_on_accent(tokens.accent),
                                    tokens.accent,
                                )
                            } else {
                                (tokens.control_track, tokens.text_secondary, tokens.card_border)
                            };
                            ui.painter().rect(
                                pill_r,
                                CornerRadius::same(8),
                                pill_bg,
                                Stroke::new(1.0, pill_border),
                                StrokeKind::Inside,
                            );
                            let pill_ico_r = Rect::from_center_size(
                                pos2(pill_r.left() + 13.0, pill_r.center().y),
                                vec2(10.0, 10.0),
                            );
                            crate::cnx_kit::draw_cnx_icon(
                                ui.painter(),
                                pill_ico_r,
                                if already_added {
                                    crate::cnx_kit::CnxIcon::Check
                                } else {
                                    crate::cnx_kit::CnxIcon::Plus
                                },
                                pill_fg,
                                1.7,
                            );
                            ui.painter().text(
                                pos2(pill_r.left() + 23.0, pill_r.center().y),
                                Align2::LEFT_CENTER,
                                if already_added { "Added" } else { "Add" },
                                crate::cnx_theme::font_outfit_semibold(11.5),
                                pill_fg,
                            );

                            let name_left = av_r.right() + 10.0;
                            let name_max_w = (pill_r.left() - 10.0 - name_left).max(40.0);
                            let name_g = crate::ui_kit::layout_single_line_ellipsis(
                                ctx,
                                &pl.name,
                                crate::cnx_theme::font_outfit_semibold(13.5),
                                tokens.text_primary,
                                name_max_w,
                            );
                            ui.painter().galley(
                                pos2(name_left, row_r.top() + 8.0),
                                name_g,
                                tokens.text_primary,
                            );
                            let count_lbl = format!(
                                "{} {}",
                                pl.item_ids.len(),
                                if pl.item_ids.len() == 1 { "item" } else { "items" }
                            );
                            ui.painter().text(
                                pos2(name_left, row_r.top() + 28.0),
                                Align2::LEFT_TOP,
                                count_lbl,
                                crate::cnx_theme::font_outfit_regular(11.5),
                                tokens.text_secondary,
                            );

                            if row_resp.clicked() {
                                if folder_target.is_some() {
                                    *action = ShellAction::AddItemsToPlaylist {
                                        playlist_id: pl.id.clone(),
                                        item_paths: folder_paths.clone(),
                                    };
                                    state.add_folder_to_playlist_target = None;
                                } else if let Some(ref tp) = single_target {
                                    *action = ShellAction::AddToPlaylist {
                                        playlist_id: pl.id.clone(),
                                        item_path: tp.clone(),
                                    };
                                    state.add_to_playlist_target = None;
                                }
                            }
                            if idx + 1 < playlists.len() {
                                ui.add_space(6.0);
                            }
                        }
                    });
            }

            cui.add_space(12.0);
            let sep_w = cui.available_width();
            let (sep_r, _) = cui.allocate_exact_size(vec2(sep_w, 1.0), Sense::hover());
            ui.painter()
                .hline(sep_r.x_range(), sep_r.center().y, Stroke::new(1.0, tokens.row_divider));
            cui.add_space(10.0);

            cui.label(
                RichText::new("CREATE NEW PLAYLIST")
                    .font(crate::cnx_theme::font_outfit_semibold(10.5))
                    .color(tokens.text_tertiary),
            );
            cui.add_space(6.0);

            cui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let btn_w = 126.0;
                let input_w = (ui.available_width() - btn_w - 8.0).max(140.0);
                let input_id = ui.make_persistent_id("add_pl_new_name_input");
                let input_resp = crate::ui_helpers::modal_text_input(
                    ui,
                    input_id,
                    &mut state.new_playlist_name,
                    "New playlist name...",
                    input_w,
                    38.0,
                    tokens,
                );

                let can_create = !state.new_playlist_name.trim().is_empty();
                let (btn_r, btn_resp) = ui.allocate_exact_size(
                    vec2(btn_w, 38.0),
                    if can_create { Sense::click() } else { Sense::hover() },
                );
                if can_create && btn_resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                let btn_bg = if !can_create {
                    tokens.control_track
                } else if btn_resp.hovered() {
                    tokens.accent_hover
                } else {
                    tokens.accent
                };
                let btn_fg = if can_create {
                    contrast_on_accent(tokens.accent)
                } else {
                    tokens.text_tertiary
                };
                let btn_stroke = if can_create {
                    Stroke::NONE
                } else {
                    Stroke::new(1.0, tokens.card_border)
                };
                ui.painter().rect(
                    btn_r,
                    CornerRadius::same(10),
                    btn_bg,
                    btn_stroke,
                    StrokeKind::Inside,
                );
                let plus_r = Rect::from_center_size(
                    pos2(btn_r.left() + 18.0, btn_r.center().y),
                    vec2(12.0, 12.0),
                );
                crate::cnx_kit::draw_cnx_icon(
                    ui.painter(),
                    plus_r,
                    crate::cnx_kit::CnxIcon::Plus,
                    btn_fg,
                    1.8,
                );
                ui.painter().text(
                    pos2(btn_r.left() + 30.0, btn_r.center().y),
                    Align2::LEFT_CENTER,
                    "Create & Add",
                    crate::cnx_theme::font_outfit_semibold(12.5),
                    btn_fg,
                );

                let enter_submit =
                    input_resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if can_create && (btn_resp.clicked() || enter_submit) {
                    let name = state.new_playlist_name.trim().to_string();
                    state.new_playlist_name.clear();
                    if folder_target.is_some() {
                        *action = ShellAction::CreatePlaylistWithItems {
                            name,
                            item_paths: folder_paths.clone(),
                        };
                        state.add_folder_to_playlist_target = None;
                    } else {
                        *action = ShellAction::CreatePlaylist(name);
                    }
                }
            });
        });

    if close_modal {
        state.add_to_playlist_target = None;
        state.add_folder_to_playlist_target = None;
    }
}

fn is_video_path(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "mp4" | "mkv" | "avi" | "mov" | "webm" | "m4v" | "ts" | "flv" | "wmv" | "mpg"
                    | "mpeg" | "3gp" | "m2ts"
            )
        })
}

fn paint_detail_empty_cover(ui: &mut Ui, rect: Rect, tokens: &ShellTokens) {
    let radius = CornerRadius::same(14);
    ui.painter().rect_filled(rect, radius, tokens.chrome_bg);
    let top_tint = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.center().y + 12.0));
    ui.painter().rect_filled(
        top_tint,
        CornerRadius {
            nw: 14,
            ne: 14,
            sw: 0,
            se: 0,
        },
        tokens.soft_accent,
    );
    let c = rect.center();
    let stroke = Stroke::new(2.4, tokens.accent);
    for (i, dy) in [-10.0_f32, 0.0, 10.0].into_iter().enumerate() {
        ui.painter().circle_filled(pos2(c.x - 13.0, c.y + dy), 2.1, tokens.accent);
        let right_x = if i == 2 { c.x + 9.0 } else { c.x + 14.0 };
        ui.painter().line_segment([pos2(c.x - 6.0, c.y + dy), pos2(right_x, c.y + dy)], stroke);
    }
    ui.painter()
        .rect_stroke(rect, radius, Stroke::new(1.0, tokens.divider), StrokeKind::Inside);
}

fn paint_playlist_button(
    ui: &mut Ui,
    _id: egui::Id,
    label: &str,
    icon: Option<ButtonIcon>,
    primary: bool,
    enabled: bool,
    tokens: &ShellTokens,
) -> egui::Response {
    let height = 38.0;
    let font = FontId::proportional(13.0);
    let ink_on_accent = contrast_on_accent(tokens.accent);
    let text_col = if primary {
        if enabled {
            ink_on_accent
        } else {
            ink_on_accent.gamma_multiply(0.7)
        }
    } else if enabled {
        tokens.text_primary
    } else {
        tokens.text_tertiary
    };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, text_col);
    let icon_w = if icon.is_some() { 16.0 } else { 0.0 };
    let gap = if icon.is_some() && !label.is_empty() { 7.0 } else { 0.0 };
    let h_pad = if label.is_empty() { 11.0 } else { 15.0 };
    let w = (h_pad * 2.0 + icon_w + gap + galley.size().x).max(height);
    let (rect, resp) = ui.allocate_exact_size(
        vec2(w, height),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    let hovered = enabled && resp.hovered();
    let focused = enabled && resp.has_focus();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let fill = if primary {
        if !enabled {
            tokens.accent.gamma_multiply(0.35)
        } else if hovered {
            tokens.accent_hover
        } else {
            tokens.accent
        }
    } else if hovered {
        tokens.hover_fill
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if primary {
        Stroke::NONE
    } else {
        Stroke::new(
            1.0,
            if hovered {
                tokens.accent.gamma_multiply(0.65)
            } else if enabled {
                tokens.divider
            } else {
                tokens.divider.gamma_multiply(0.45)
            },
        )
    };
    ui.painter()
        .rect(rect, CornerRadius::same(8), fill, stroke, StrokeKind::Inside);
    if focused {
        ui.painter().rect_stroke(
            rect.expand(1.5),
            CornerRadius::same(9),
            Stroke::new(2.0, tokens.accent),
            StrokeKind::Outside,
        );
    }
    let content_w = icon_w + gap + galley.size().x;
    let mut cx = rect.center().x - content_w * 0.5;
    if let Some(ico) = icon {
        crate::components::paint_button_icon(
            ui.painter(),
            ico,
            pos2(cx + icon_w * 0.5, rect.center().y),
            text_col,
        );
        cx += icon_w + gap;
    }
    if !label.is_empty() {
        ui.painter().galley(
            pos2(cx, rect.center().y - galley.size().y * 0.5),
            galley,
            text_col,
        );
    }
    resp
}

#[allow(clippy::too_many_arguments)]
fn render_playlist_detail_page(
    ui: &mut Ui,
    state: &mut ShellState,
    pl: &valor_core::models::Collection,
    items: &[MediaItem],
    tokens: &ShellTokens,
    textures: &mut LruTextureCache,
    action: &mut ShellAction,
) {
    let pl_id = &pl.id;
    let resolved = resolve_playlist_items(&pl.item_ids, items);
    let total_secs: f64 = resolved
        .iter()
        .filter_map(|(_, m)| m.map(|item| item.duration))
        .sum();

    let edit_active_key = egui::Id::new("pl_detail_title_editing");
    let edit_buf_key = egui::Id::new("pl_detail_title_buf");
    let focus_req_key = egui::Id::new("pl_detail_title_focus_req");
    let picker_open_key = egui::Id::new("pl_detail_add_popover_open");
    let picker_sel_key = egui::Id::new("pl_detail_add_selected_paths");
    let picker_anchor_key = egui::Id::new("pl_detail_add_anchor");
    let more_open_key = egui::Id::new("pl_detail_more_menu_open");
    let delete_confirm_key = egui::Id::new("pl_detail_delete_confirm_id");

    let mut editing_title_id: Option<String> = ui.ctx().data(|d| d.get_temp(edit_active_key)).flatten();
    let mut edit_buf: String = ui.ctx().data(|d| d.get_temp(edit_buf_key)).unwrap_or_default();
    let mut request_title_focus: bool = ui.ctx().data(|d| d.get_temp(focus_req_key)).unwrap_or(false);
    let mut add_popover_open: bool = ui.ctx().data(|d| d.get_temp(picker_open_key)).unwrap_or(false);
    let mut selected_paths: HashSet<String> =
        ui.ctx().data(|d| d.get_temp(picker_sel_key)).unwrap_or_default();
    let mut add_anchor: Rect = ui
        .ctx()
        .data(|d| d.get_temp(picker_anchor_key))
        .unwrap_or(Rect::NOTHING);
    let mut more_open: bool = ui.ctx().data(|d| d.get_temp(more_open_key)).unwrap_or(false);
    let mut delete_confirm_id: Option<String> =
        ui.ctx().data(|d| d.get_temp(delete_confirm_key)).flatten();

    if ui.ctx().input(|i| i.key_pressed(Key::Escape)) {
        add_popover_open = false;
        more_open = false;
        delete_confirm_id = None;
    }

    let is_dragging_files = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
    let dropped_video_paths: Vec<String> = ui.ctx().input(|i| {
        i.raw
            .dropped_files
            .iter()
            .map(|f| f.path())
            .filter(|p| p.is_file() && is_video_path(p))
            .map(|p| p.to_string_lossy().to_string())
            .collect()
    });
    if !dropped_video_paths.is_empty() {
        *action = ShellAction::AddItemsToPlaylist {
            playlist_id: pl_id.clone(),
            item_paths: dropped_video_paths,
        };
    }

    let already_in = |item: &MediaItem| -> bool {
        pl.item_ids.iter().any(|k| {
            k == &item.id
                || (!item.fingerprint.is_empty() && k == &item.fingerprint)
                || k.eq_ignore_ascii_case(&item.file_path)
        })
    };
    let available_items: Vec<&MediaItem> = items
        .iter()
        .filter(|m| !m.is_missing && !already_in(m))
        .collect();

    let mut header_add_rect = Rect::NOTHING;
    let mut empty_add_rect = Rect::NOTHING;
    let mut more_btn_rect = Rect::NOTHING;

    crate::ui_helpers::slim_vscroll(ui, "playlist_detail_scroll", |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(24, 18))
                .show(ui, |ui| {
                    let back_font = FontId::proportional(13.0);
                    let back_galley = ui
                        .painter()
                        .layout_no_wrap("Playlists".to_string(), back_font.clone(), tokens.text_secondary);
                    let back_w = 18.0 + back_galley.size().x + 8.0;
                    let (back_r, back_resp) =
                        ui.allocate_exact_size(vec2(back_w, 28.0), Sense::click());
                    let back_col = if back_resp.hovered() {
                        tokens.text_primary
                    } else {
                        tokens.text_secondary
                    };
                    if back_resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if back_resp.has_focus() {
                        ui.painter().rect_stroke(
                            back_r,
                            CornerRadius::same(6),
                            Stroke::new(2.0, tokens.accent),
                            StrokeKind::Outside,
                        );
                    }
                    let chev_c = pos2(back_r.min.x + 7.0, back_r.center().y);
                    let chev_st = Stroke::new(1.6, back_col);
                    ui.painter().line_segment(
                        [pos2(chev_c.x + 2.5, chev_c.y - 4.0), pos2(chev_c.x - 2.0, chev_c.y)],
                        chev_st,
                    );
                    ui.painter().line_segment(
                        [pos2(chev_c.x - 2.0, chev_c.y), pos2(chev_c.x + 2.5, chev_c.y + 4.0)],
                        chev_st,
                    );
                    let back_galley =
                        ui.painter().layout_no_wrap("Playlists".to_string(), back_font, back_col);
                    ui.painter().galley(
                        pos2(back_r.min.x + 18.0, back_r.center().y - back_galley.size().y * 0.5),
                        back_galley,
                        back_col,
                    );
                    if back_resp.clicked()
                        || (back_resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                    {
                        state.selected_playlist_id = None;
                        editing_title_id = None;
                        add_popover_open = false;
                        more_open = false;
                        delete_confirm_id = None;
                    }

                    ui.add_space(14.0);

                    let cover_sz = 132.0;
                    let avail_hdr_w = ui.available_width();
                    let wide_hdr = avail_hdr_w >= cover_sz + 22.0 + 340.0;

                    let mut render_cover = |ui: &mut Ui| {
                        let (cover_rect, _) =
                            ui.allocate_exact_size(vec2(cover_sz, cover_sz), Sense::hover());
                        if resolved.is_empty() {
                            paint_detail_empty_cover(ui, cover_rect, tokens);
                        } else {
                            let thumbs: Vec<(&str, Option<PathBuf>)> = resolved
                                .iter()
                                .filter_map(|(_, m)| {
                                    m.map(|item| {
                                        (
                                            item.fingerprint.as_str(),
                                            crate::media_pages::thumbnail_path(&item.fingerprint),
                                        )
                                    })
                                })
                                .take(4)
                                .collect();
                            paint_2x2_mosaic(ui, cover_rect, &pl.name, &thumbs, textures);
                            ui.painter().rect_stroke(
                                cover_rect,
                                CornerRadius::same(14),
                                Stroke::new(1.0, tokens.divider),
                                StrokeKind::Inside,
                            );
                        }
                    };

                    let mut render_info_col = |ui: &mut Ui| {
                        let mut job = egui::text::LayoutJob::single_section(
                            "PLAYLIST".to_string(),
                            egui::text::TextFormat {
                                font_id: FontId::proportional(11.0),
                                color: tokens.text_secondary,
                                extra_letter_spacing: 0.88,
                                ..Default::default()
                            },
                        );
                        job.wrap.max_rows = 1;
                        let tag_galley = ui.painter().layout_job(job);
                        let (tag_r, _) = ui.allocate_exact_size(tag_galley.size(), Sense::hover());
                        ui.painter().galley(tag_r.min, tag_galley, tokens.text_secondary);

                        ui.add_space(4.0);

                        let is_editing = editing_title_id.as_deref() == Some(pl_id.as_str());
                        let title_w = ui.available_width().max(200.0);
                        if is_editing {
                            let edit_id = egui::Id::new(("pl_inline_title_edit", pl_id.as_str()));
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut edit_buf)
                                    .id(edit_id)
                                    .frame(egui::Frame::NONE)
                                    .font(FontId::proportional(34.0))
                                    .text_color(tokens.text_primary)
                                    .desired_width(title_w),
                            );
                            if request_title_focus {
                                ui.memory_mut(|m| m.request_focus(edit_id));
                                if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), edit_id) {
                                    let len = edit_buf.chars().count();
                                    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                                        egui::text::CCursor::new(0),
                                        egui::text::CCursor::new(len),
                                    )));
                                    st.store(ui.ctx(), edit_id);
                                }
                                request_title_focus = false;
                            }
                            let u_y = resp.rect.bottom() + 2.0;
                            ui.painter().hline(
                                resp.rect.min.x..=resp.rect.max.x.min(resp.rect.min.x + title_w),
                                u_y,
                                Stroke::new(2.0, tokens.accent),
                            );
                            let enter = ui.input(|i| i.key_pressed(Key::Enter));
                            let esc = ui.input(|i| i.key_pressed(Key::Escape));
                            if esc {
                                editing_title_id = None;
                            } else if enter || resp.lost_focus() {
                                let trimmed = edit_buf.trim().to_string();
                                if !trimmed.is_empty() && trimmed != pl.name {
                                    *action = ShellAction::RenamePlaylist {
                                        playlist_id: pl_id.clone(),
                                        name: trimmed,
                                    };
                                }
                                editing_title_id = None;
                            }
                        } else {
                            let title_font = FontId::proportional(34.0);
                            let disp = crate::ui_helpers::truncate_text_exact(
                                ui.painter(),
                                &pl.name,
                                title_font.clone(),
                                title_w,
                            );
                            let g = ui.painter().layout_no_wrap(disp, title_font, tokens.text_primary);
                            let (t_r, t_resp) = ui.allocate_exact_size(
                                vec2(g.size().x.min(title_w).max(60.0), g.size().y + 4.0),
                                Sense::click(),
                            );
                            let t_resp = t_resp.on_hover_text("Click to rename");
                            if t_resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                ui.painter().hline(
                                    t_r.min.x..=t_r.max.x,
                                    t_r.bottom() - 1.0,
                                    Stroke::new(1.0, tokens.divider),
                                );
                            }
                            if t_resp.has_focus() {
                                ui.painter().rect_stroke(
                                    t_r.expand(2.0),
                                    CornerRadius::same(4),
                                    Stroke::new(2.0, tokens.accent),
                                    StrokeKind::Outside,
                                );
                            }
                            ui.painter().galley(t_r.min, g, tokens.text_primary);
                            if t_resp.clicked()
                                || (t_resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                            {
                                editing_title_id = Some(pl_id.clone());
                                edit_buf = pl.name.clone();
                                request_title_focus = true;
                            }
                        }

                        ui.add_space(4.0);

                        let cnt = pl.item_ids.len();
                        let unit = if cnt == 1 { "video" } else { "videos" };
                        ui.label(
                            RichText::new(format!(
                                "{} {} · {}",
                                cnt,
                                unit,
                                format_total_duration(total_secs)
                            ))
                            .size(13.5)
                            .color(tokens.text_secondary),
                        );

                        ui.add_space(12.0);

                        let has_items = !pl.item_ids.is_empty();
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                            if paint_playlist_button(
                                ui,
                                ui.scope_id().with("pl_hdr_play_all"),
                                "Play all",
                                Some(ButtonIcon::Play),
                                true,
                                has_items,
                                tokens,
                            )
                            .clicked()
                                && has_items
                            {
                                *action = ShellAction::PlayPlaylist(pl_id.clone());
                            }

                            if paint_playlist_button(
                                ui,
                                ui.scope_id().with("pl_hdr_shuffle"),
                                "Shuffle",
                                Some(ButtonIcon::Shuffle),
                                false,
                                has_items,
                                tokens,
                            )
                            .clicked()
                                && has_items
                            {
                                *action = ShellAction::ShufflePlaylist(pl_id.clone());
                            }

                            let add_resp = paint_playlist_button(
                                ui,
                                ui.scope_id().with("pl_hdr_add_videos"),
                                "Add videos",
                                Some(ButtonIcon::Plus),
                                false,
                                true,
                                tokens,
                            );
                            header_add_rect = add_resp.rect;
                            if add_resp.clicked() {
                                add_popover_open = !add_popover_open;
                                if add_popover_open {
                                    add_anchor = add_resp.rect;
                                    selected_paths.clear();
                                    more_open = false;
                                }
                            }

                            let more_resp = paint_playlist_button(
                                ui,
                                ui.scope_id().with("pl_hdr_more"),
                                "",
                                Some(ButtonIcon::More),
                                false,
                                true,
                                tokens,
                            )
                            .on_hover_text("More options");
                            more_btn_rect = more_resp.rect;
                            if more_resp.clicked() {
                                more_open = !more_open;
                                if more_open {
                                    add_popover_open = false;
                                }
                            }
                        });
                    };

                    if wide_hdr {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(22.0, 14.0);
                            render_cover(ui);
                            ui.allocate_ui_with_layout(
                                vec2((avail_hdr_w - cover_sz - 26.0).max(260.0), cover_sz),
                                Layout::bottom_up(Align::Min),
                                |ui| {
                                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                        render_info_col(ui);
                                    });
                                },
                            );
                        });
                    } else {
                        render_cover(ui);
                        ui.add_space(16.0);
                        render_info_col(ui);
                    }

                    ui.add_space(24.0);

                    if pl.item_ids.is_empty() {
                        let drop_w = ui.available_width().max(260.0);
                        let box_h = 220.0;
                        let (box_rect, _) =
                            ui.allocate_exact_size(vec2(drop_w, box_h), Sense::hover());
                        ui.painter().rect_filled(
                            box_rect,
                            CornerRadius::same(14),
                            if is_dragging_files {
                                tokens.soft_accent
                            } else {
                                tokens.chrome_bg
                            },
                        );
                        paint_dashed_border(
                            ui.painter(),
                            box_rect.shrink(1.0),
                            8.0,
                            6.0,
                            Stroke::new(
                                1.5,
                                if is_dragging_files {
                                    tokens.accent
                                } else {
                                    tokens.divider
                                },
                            ),
                        );

                        let mut inner_ui = ui.new_child(
                            egui::UiBuilder::new().max_rect(Rect::from_min_max(
                                pos2(box_rect.left() + 24.0, box_rect.top() + 40.0),
                                pos2(box_rect.right() - 24.0, box_rect.bottom() - 40.0),
                            )),
                        );
                        inner_ui.vertical_centered(|ui| {
                            let (circ_r, _) =
                                ui.allocate_exact_size(vec2(48.0, 48.0), Sense::hover());
                            ui.painter()
                                .circle_filled(circ_r.center(), 24.0, tokens.soft_accent);
                            crate::components::paint_button_icon(
                                ui.painter(),
                                ButtonIcon::Plus,
                                circ_r.center(),
                                tokens.accent,
                            );
                            ui.add_space(14.0);
                            ui.label(
                                RichText::new("Nothing here yet")
                                    .size(16.0)
                                    .strong()
                                    .color(tokens.text_primary),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(
                                    "Add videos from your library, or drag files onto this page.",
                                )
                                .size(13.0)
                                .color(tokens.text_secondary),
                            );
                            ui.add_space(16.0);
                            let empty_btn = paint_playlist_button(
                                ui,
                                ui.scope_id().with("pl_empty_add_btn"),
                                "Add videos",
                                Some(ButtonIcon::Plus),
                                true,
                                true,
                                tokens,
                            );
                            empty_add_rect = empty_btn.rect;
                            if empty_btn.clicked() {
                                add_popover_open = !add_popover_open;
                                if add_popover_open {
                                    add_anchor = empty_btn.rect;
                                    selected_paths.clear();
                                    more_open = false;
                                }
                            }
                        });

                        if !available_items.is_empty() {
                            ui.add_space(18.0);
                            ui.label(
                                RichText::new("Quick add")
                                    .size(12.0)
                                    .color(tokens.text_secondary),
                            );
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                                for sug in available_items.iter().take(4) {
                                    let chip_lbl = crate::ui_helpers::truncate_text_exact(
                                        ui.painter(),
                                        &format!("+ {}", sug.title),
                                        FontId::proportional(12.5),
                                        210.0,
                                    );
                                    let g = ui.painter().layout_no_wrap(
                                        chip_lbl,
                                        FontId::proportional(12.5),
                                        tokens.text_primary,
                                    );
                                    let cw = (g.size().x + 24.0).max(60.0);
                                    let (cr, c_resp) =
                                        ui.allocate_exact_size(vec2(cw, 30.0), Sense::click());
                                    if c_resp.hovered() {
                                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    }
                                    ui.painter().rect(
                                        cr,
                                        CornerRadius::same(15),
                                        if c_resp.hovered() {
                                            tokens.hover_fill
                                        } else {
                                            tokens.chrome_bg
                                        },
                                        Stroke::new(
                                            1.0,
                                            if c_resp.hovered() {
                                                tokens.accent
                                            } else {
                                                tokens.divider
                                            },
                                        ),
                                        StrokeKind::Inside,
                                    );
                                    if c_resp.has_focus() {
                                        ui.painter().rect_stroke(
                                            cr.expand(1.5),
                                            CornerRadius::same(16),
                                            Stroke::new(2.0, tokens.accent),
                                            StrokeKind::Outside,
                                        );
                                    }
                                    ui.painter().galley(
                                        pos2(
                                            cr.center().x - g.size().x * 0.5,
                                            cr.center().y - g.size().y * 0.5,
                                        ),
                                        g,
                                        tokens.text_primary,
                                    );
                                    if c_resp.clicked()
                                        || (c_resp.has_focus()
                                            && ui.input(|i| i.key_pressed(Key::Enter)))
                                    {
                                        *action = ShellAction::AddToPlaylist {
                                            playlist_id: pl_id.clone(),
                                            item_path: sug.file_path.clone(),
                                        };
                                    }
                                }
                            });
                        }
                    } else {
                        let list_w = ui.available_width().max(320.0);
                        let col_idx_w = 28.0;
                        let col_thumb_w = 96.0;
                        let col_len_w = 68.0;
                        let col_rem_w = 34.0;
                        let col_gap = 14.0;
                        let pad_h = 10.0;
                        let pad_v = 8.0;
                        let thumb_h = 54.0;
                        let row_h = thumb_h + pad_v * 2.0;

                        let (hdr_rect, _) =
                            ui.allocate_exact_size(vec2(list_w, 28.0), Sense::hover());
                        let mut hx = hdr_rect.left() + pad_h;
                        ui.painter().text(
                            pos2(hx + col_idx_w * 0.5, hdr_rect.center().y),
                            Align2::CENTER_CENTER,
                            "#",
                            FontId::proportional(11.5),
                            tokens.text_tertiary,
                        );
                        hx += col_idx_w + col_gap + col_thumb_w + col_gap;
                        ui.painter().text(
                            pos2(hx, hdr_rect.center().y),
                            Align2::LEFT_CENTER,
                            "Title",
                            FontId::proportional(11.5),
                            tokens.text_tertiary,
                        );
                        let len_right = hdr_rect.right() - pad_h - col_rem_w - col_gap;
                        ui.painter().text(
                            pos2(len_right, hdr_rect.center().y),
                            Align2::RIGHT_CENTER,
                            "Length",
                            FontId::proportional(11.5),
                            tokens.text_tertiary,
                        );
                        ui.painter().hline(
                            hdr_rect.x_range(),
                            hdr_rect.bottom(),
                            Stroke::new(1.0, tokens.divider),
                        );
                        ui.add_space(6.0);

                        let is_touch = ui
                            .ctx()
                            .input(|i| i.any_touches());

                        for (row_idx, (item_id, media)) in resolved.iter().enumerate() {
                            let title = media.map(|m| m.title.clone()).unwrap_or_else(|| {
                                std::path::Path::new(item_id)
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or(item_id)
                                    .to_string()
                            });
                            let play_path = media
                                .map(|m| m.file_path.clone())
                                .unwrap_or_else(|| item_id.clone());
                            let (row_r, row_resp) = ui.allocate_exact_size(
                                vec2(list_w, row_h),
                                Sense::click(),
                            );
                            let row_hovered = row_resp.hovered()
                                || ui.rect_contains_pointer(row_r);
                            let row_focused = row_resp.has_focus();
                            if row_hovered {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                ui.painter().rect_filled(
                                    row_r,
                                    CornerRadius::same(10),
                                    tokens.hover_fill,
                                );
                            }
                            if row_focused {
                                ui.painter().rect_stroke(
                                    row_r,
                                    CornerRadius::same(10),
                                    Stroke::new(2.0, tokens.accent),
                                    StrokeKind::Inside,
                                );
                            }

                            let mut rx = row_r.left() + pad_h;
                            ui.painter().text(
                                pos2(rx + col_idx_w * 0.5, row_r.center().y),
                                Align2::CENTER_CENTER,
                                format!("{}", row_idx + 1),
                                FontId::monospace(12.5),
                                tokens.text_tertiary,
                            );
                            rx += col_idx_w + col_gap;

                            let thumb_r = Rect::from_min_size(
                                pos2(rx, row_r.top() + pad_v),
                                vec2(col_thumb_w, thumb_h),
                            );
                            let thumb_rad = CornerRadius::same(6);
                            if let Some(m) = media {
                                let hover = ui.interact(thumb_r, row_resp.id.with("preview"), Sense::hover());
                                crate::showcase::tile(ui,state,m,None,&title,thumb_r,&hover,0.);
                            }
                            let drawn = media.and_then(|m| {
                                crate::media_pages::thumbnail_path(&m.fingerprint).and_then(|p| {
                                    textures.get_or_request(ui.ctx(), &m.fingerprint, Some(&p))
                                })
                            });
                            if let Some(tex) = drawn {
                                paint_cover_image(ui, tex, thumb_r, thumb_rad);
                            } else {
                                paint_gradient_tile(ui.painter(), thumb_r, thumb_rad, &title);
                            }
                            ui.painter().rect_stroke(
                                thumb_r,
                                thumb_rad,
                                Stroke::new(1.0, tokens.divider),
                                StrokeKind::Inside,
                            );
                            if row_hovered {
                                ui.painter().rect_filled(
                                    thumb_r,
                                    thumb_rad,
                                    Color32::from_black_alpha(110),
                                );
                                crate::components::paint_button_icon(
                                    ui.painter(),
                                    ButtonIcon::Play,
                                    thumb_r.center(),
                                    Color32::WHITE,
                                );
                            }
                            rx += col_thumb_w + col_gap;

                            let title_end = row_r.right() - pad_h - col_rem_w - col_gap - col_len_w - col_gap;
                            let title_w = (title_end - rx).max(60.0);
                            let disp_title = crate::ui_helpers::truncate_text_exact(
                                ui.painter(),
                                &title,
                                FontId::proportional(14.0),
                                title_w,
                            );
                            let t_galley = ui.painter().layout_no_wrap(
                                disp_title,
                                FontId::proportional(14.0),
                                if row_hovered {
                                    tokens.accent
                                } else {
                                    tokens.text_primary
                                },
                            );
                            let t_pos = pos2(rx, row_r.center().y - 16.0);
                            ui.painter().galley(t_pos, t_galley.clone(), if row_hovered { tokens.accent } else { tokens.text_primary });
                            ui.painter().galley(pos2(t_pos.x + 0.35, t_pos.y), t_galley, if row_hovered { tokens.accent } else { tokens.text_primary });

                            let info_line = if let Some(m) = media {
                                let ext = std::path::Path::new(&m.file_path)
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .map(|e| e.to_uppercase())
                                    .unwrap_or_default();
                                let res = match m.height {
                                    Some(h) if h >= 2100 => "4K".to_string(),
                                    Some(h) if h > 0 => format!("{h}p"),
                                    _ => String::new(),
                                };
                                [ext, res]
                                    .into_iter()
                                    .filter(|s| !s.is_empty())
                                    .collect::<Vec<_>>()
                                    .join(" · ")
                            } else {
                                "Missing file".to_string()
                            };
                            if !info_line.is_empty() {
                                ui.painter().text(
                                    pos2(rx, row_r.center().y + 5.0),
                                    Align2::LEFT_TOP,
                                    info_line,
                                    FontId::proportional(12.0),
                                    tokens.text_tertiary,
                                );
                            }

                            let dur_str = media
                                .filter(|m| m.duration > 0.0)
                                .map(|m| crate::shell::format_gallery_duration(m.duration))
                                .unwrap_or_else(|| "--".to_string());
                            ui.painter().text(
                                pos2(row_r.right() - pad_h - col_rem_w - col_gap, row_r.center().y),
                                Align2::RIGHT_CENTER,
                                dur_str,
                                FontId::monospace(12.5),
                                tokens.text_secondary,
                            );

                            let rem_slot = Rect::from_center_size(
                                pos2(row_r.right() - pad_h - col_rem_w * 0.5, row_r.center().y),
                                vec2(28.0, 28.0),
                            );
                            let rem_resp = ui
                                .interact(
                                    rem_slot,
                                    ui.scope_id().with(("pl_row_x", item_id)),
                                    Sense::click(),
                                )
                                .on_hover_text("Remove from playlist");
                            let show_rem = row_hovered || row_focused || rem_resp.has_focus() || is_touch;
                            if show_rem {
                                if rem_resp.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    ui.painter().circle_filled(
                                        rem_slot.center(),
                                        13.0,
                                        tokens.danger_bg,
                                    );
                                }
                                let x_col = if rem_resp.hovered() {
                                    tokens.danger
                                } else {
                                    tokens.text_secondary
                                };
                                let xc = rem_slot.center();
                                let xs = Stroke::new(1.6, x_col);
                                ui.painter().line_segment(
                                    [pos2(xc.x - 4.0, xc.y - 4.0), pos2(xc.x + 4.0, xc.y + 4.0)],
                                    xs,
                                );
                                ui.painter().line_segment(
                                    [pos2(xc.x + 4.0, xc.y - 4.0), pos2(xc.x - 4.0, xc.y + 4.0)],
                                    xs,
                                );
                            }
                            if rem_resp.clicked()
                                || (rem_resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                            {
                                *action = ShellAction::RemoveFromPlaylist {
                                    playlist_id: pl_id.clone(),
                                    item_id: item_id.clone(),
                                };
                            } else {
                                let thumb_clicked = ui.ctx().input(|i| {
                                    i.pointer.primary_released()
                                        && i.pointer
                                            .interact_pos()
                                            .is_some_and(|p| thumb_r.contains(p))
                                });
                                if row_resp.double_clicked()
                                    || (row_resp.clicked() && thumb_clicked)
                                    || (row_focused && ui.input(|i| i.key_pressed(Key::Enter)))
                                {
                                    *action = ShellAction::PlayMedia(PathBuf::from(&play_path));
                                } else if row_resp.clicked() {
                                    row_resp.request_focus();
                                }
                            }

                            if let Some(m) = media {
                                crate::media_pages::attach_media_context_menu(
                                    &row_resp,
                                    &m.file_path,
                                    &m.fingerprint,
                                    &mut state.selected_media_info,
                                    action,
                                );
                            }
                        }

                        if is_dragging_files {
                            ui.add_space(10.0);
                            let drop_strip = Rect::from_min_size(
                                ui.cursor().min,
                                vec2(list_w, 44.0),
                            );
                            let (_, _) = ui.allocate_exact_size(drop_strip.size(), Sense::hover());
                            ui.painter().rect_filled(
                                drop_strip,
                                CornerRadius::same(10),
                                tokens.soft_accent,
                            );
                            paint_dashed_border(
                                ui.painter(),
                                drop_strip.shrink(1.0),
                                6.0,
                                5.0,
                                Stroke::new(1.5, tokens.accent),
                            );
                            ui.painter().text(
                                drop_strip.center(),
                                Align2::CENTER_CENTER,
                                "Drop video files to add to playlist",
                                FontId::proportional(13.0),
                                tokens.accent,
                            );
                        }
                    }
                });
        });

    if more_open && more_btn_rect != Rect::NOTHING {
        let menu_w = 180.0;
        let menu_h = 76.0;
        let screen = ui.ctx().content_rect();
        let pos = pos2(
            (more_btn_rect.min.x).min(screen.max.x - menu_w - 12.0),
            (more_btn_rect.max.y + 6.0).min(screen.max.y - menu_h - 12.0),
        );
        let menu_resp = egui::Area::new(ui.scope_id().with("pl_more_menu_pop"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(tokens.chrome_bg)
                    .stroke(Stroke::new(1.0, tokens.divider))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_width(menu_w - 12.0);
                        let (ren_r, ren_resp) =
                            ui.allocate_exact_size(vec2(menu_w - 12.0, 32.0), Sense::click());
                        if ren_resp.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            ui.painter().rect_filled(
                                ren_r,
                                CornerRadius::same(7),
                                tokens.hover_fill,
                            );
                        }
                        ui.painter().text(
                            pos2(ren_r.left() + 10.0, ren_r.center().y),
                            Align2::LEFT_CENTER,
                            "Rename",
                            FontId::proportional(13.0),
                            tokens.text_primary,
                        );
                        if ren_resp.clicked() {
                            editing_title_id = Some(pl_id.clone());
                            edit_buf = pl.name.clone();
                            request_title_focus = true;
                            more_open = false;
                        }

                        let (del_r, del_resp) =
                            ui.allocate_exact_size(vec2(menu_w - 12.0, 32.0), Sense::click());
                        if del_resp.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            ui.painter().rect_filled(
                                del_r,
                                CornerRadius::same(7),
                                tokens.danger_bg,
                            );
                        }
                        ui.painter().text(
                            pos2(del_r.left() + 10.0, del_r.center().y),
                            Align2::LEFT_CENTER,
                            "Delete playlist",
                            FontId::proportional(13.0),
                            tokens.danger,
                        );
                        if del_resp.clicked() {
                            delete_confirm_id = Some(pl_id.clone());
                            more_open = false;
                        }
                    });
            });
        if ui.input(|i| i.pointer.any_click())
            && !menu_resp.response.contains_pointer()
            && !more_btn_rect.contains(ui.input(|i| i.pointer.latest_pos()).unwrap_or_default())
        {
            more_open = false;
        }
    }

    if add_popover_open {
        let anchor = if add_anchor != Rect::NOTHING {
            add_anchor
        } else if header_add_rect != Rect::NOTHING {
            header_add_rect
        } else {
            empty_add_rect
        };
        let pop_w = 340.0;
        let screen = ui.ctx().content_rect();
        let pos = pos2(
            anchor.min.x.clamp(screen.min.x + 12.0, (screen.max.x - pop_w - 12.0).max(screen.min.x + 12.0)),
            (anchor.max.y + 6.0).min((screen.max.y - 340.0).max(screen.min.y + 60.0)),
        );
        let pop_resp = egui::Area::new(ui.scope_id().with("pl_add_library_pop"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(tokens.chrome_bg)
                    .stroke(Stroke::new(1.0, tokens.divider))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(pop_w - 28.0);
                        ui.label(
                            RichText::new("From your library")
                                .size(14.0)
                                .strong()
                                .color(tokens.text_primary),
                        );
                        ui.add_space(10.0);

                        if available_items.is_empty() {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new("Everything is already added")
                                    .size(13.0)
                                    .color(tokens.text_secondary),
                            );
                            ui.add_space(8.0);
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("pl_add_popover_scroll")
                                .max_height(220.0)
                                .show(ui, |ui| {
                                    for item in &available_items {
                                        let is_checked = selected_paths.contains(&item.file_path);
                                        let row_w = ui.available_width();
                                        let (rr, r_resp) = ui.allocate_exact_size(
                                            vec2(row_w, 32.0),
                                            Sense::click(),
                                        );
                                        if r_resp.hovered() {
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                            ui.painter().rect_filled(
                                                rr,
                                                CornerRadius::same(6),
                                                tokens.hover_fill,
                                            );
                                        }
                                        let cb = Rect::from_center_size(
                                            pos2(rr.left() + 14.0, rr.center().y),
                                            vec2(16.0, 16.0),
                                        );
                                        if is_checked {
                                            ui.painter().rect_filled(
                                                cb,
                                                CornerRadius::same(4),
                                                tokens.accent,
                                            );
                                            let chk_col = contrast_on_accent(tokens.accent);
                                            let cs = Stroke::new(1.8, chk_col);
                                            let cc = cb.center();
                                            ui.painter().line_segment(
                                                [pos2(cc.x - 4.0, cc.y + 0.5), pos2(cc.x - 1.0, cc.y + 3.5)],
                                                cs,
                                            );
                                            ui.painter().line_segment(
                                                [pos2(cc.x - 1.0, cc.y + 3.5), pos2(cc.x + 4.5, cc.y - 3.5)],
                                                cs,
                                            );
                                        } else {
                                            ui.painter().rect_stroke(
                                                cb,
                                                CornerRadius::same(4),
                                                Stroke::new(1.2, tokens.divider),
                                                StrokeKind::Inside,
                                            );
                                        }
                                        let disp = crate::ui_helpers::truncate_text_exact(
                                            ui.painter(),
                                            &item.title,
                                            FontId::proportional(13.0),
                                            (row_w - 40.0).max(60.0),
                                        );
                                        ui.painter().text(
                                            pos2(cb.right() + 10.0, rr.center().y),
                                            Align2::LEFT_CENTER,
                                            disp,
                                            FontId::proportional(13.0),
                                            tokens.text_primary,
                                        );
                                        if r_resp.clicked() {
                                            if is_checked {
                                                selected_paths.remove(&item.file_path);
                                            } else {
                                                selected_paths.insert(item.file_path.clone());
                                            }
                                        }
                                    }
                                });

                            ui.add_space(12.0);
                            let sel_cnt = selected_paths.len();
                            let btn_lbl = if sel_cnt > 0 {
                                format!("Add selected ({sel_cnt})")
                            } else {
                                "Add selected".to_string()
                            };
                            if paint_playlist_button(
                                ui,
                                ui.scope_id().with("pl_pop_add_selected"),
                                &btn_lbl,
                                None,
                                true,
                                sel_cnt > 0,
                                tokens,
                            )
                            .clicked()
                                && sel_cnt > 0
                            {
                                *action = ShellAction::AddItemsToPlaylist {
                                    playlist_id: pl_id.clone(),
                                    item_paths: selected_paths.iter().cloned().collect(),
                                };
                                selected_paths.clear();
                                add_popover_open = false;
                            }
                        }
                    });
            });
        let latest_pos = ui.input(|i| i.pointer.latest_pos()).unwrap_or_default();
        if ui.input(|i| i.pointer.any_click())
            && !pop_resp.response.contains_pointer()
            && !header_add_rect.contains(latest_pos)
            && !empty_add_rect.contains(latest_pos)
        {
            add_popover_open = false;
        }
    }

    if delete_confirm_id.as_deref() == Some(pl_id.as_str()) {
        let screen = ui.ctx().content_rect();
        egui::Area::new(ui.scope_id().with("pl_delete_confirm_scrim"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ui.ctx(), |ui| {
                let (_, s_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(130));
                if s_resp.clicked() {
                    delete_confirm_id = None;
                }
            });

        egui::Area::new(ui.scope_id().with("pl_delete_confirm_modal"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(tokens.chrome_bg)
                    .stroke(Stroke::new(1.0, tokens.divider))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(egui::Margin::same(20))
                    .show(ui, |ui| {
                        ui.set_width(340.0);
                        ui.label(
                            RichText::new("Delete this playlist?")
                                .size(16.0)
                                .strong()
                                .color(tokens.text_primary),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Your videos stay in the library. Only the playlist is removed.",
                            )
                            .size(13.0)
                            .color(tokens.text_secondary),
                        );
                        ui.add_space(18.0);
                        ui.allocate_ui_with_layout(
                            vec2(340.0, 36.0),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
                                let del_btn = egui::Button::new(
                                    RichText::new("Delete")
                                        .size(13.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(tokens.danger)
                                .corner_radius(CornerRadius::same(8))
                                .min_size(vec2(88.0, 36.0));
                                if ui
                                    .add(del_btn)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    *action = ShellAction::DeletePlaylist(pl_id.clone());
                                    state.selected_playlist_id = None;
                                    delete_confirm_id = None;
                                }

                                let cancel_btn = egui::Button::new(
                                    RichText::new("Cancel")
                                        .size(13.0)
                                        .color(tokens.text_primary),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::new(1.0, tokens.divider))
                                .corner_radius(CornerRadius::same(8))
                                .min_size(vec2(84.0, 36.0));
                                if ui
                                    .add(cancel_btn)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    delete_confirm_id = None;
                                }
                            },
                        );
                    });
            });
    }

    ui.ctx().data_mut(|d| {
        d.insert_temp(edit_active_key, editing_title_id);
        d.insert_temp(edit_buf_key, edit_buf);
        d.insert_temp(focus_req_key, request_title_focus);
        d.insert_temp(picker_open_key, add_popover_open);
        d.insert_temp(picker_sel_key, selected_paths);
        d.insert_temp(picker_anchor_key, add_anchor);
        d.insert_temp(more_open_key, more_open);
        d.insert_temp(delete_confirm_key, delete_confirm_id);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use valor_core::models::Collection;

    #[test]
    fn detects_video_file_extensions_for_drag_and_drop() {
        assert!(is_video_path(std::path::Path::new("F:/Movies/Dune.mkv")));
        assert!(is_video_path(std::path::Path::new("clip.MP4")));
        assert!(!is_video_path(std::path::Path::new("notes.txt")));
        assert!(!is_video_path(std::path::Path::new("poster.jpg")));
    }

    #[test]
    fn headless_playlist_detail_renders_empty_and_populated_states() {
        let now = Utc::now();
        let items = vec![MediaItem {
            id: "vid1".into(),
            file_path: "F:/Movies/Test.mkv".into(),
            title: "Test Movie".into(),
            size_bytes: 1_500_000_000,
            duration: 5400.0,
            width: Some(3840),
            height: Some(2160),
            video_codec: None,
            audio_codec: None,
            is_hdr: false,
            fingerprint: "fp_vid1".into(),
            series_id: None,
            season_number: None,
            episode_number: None,
            is_missing: false,
            created_at: now,
            updated_at: now,
        }];
        let empty_pl = Collection {
            id: "pl1".into(),
            name: "Devs".into(),
            collection_type: "playlist".into(),
            item_ids: vec![],
            current_index: 0,
            last_played_at: None,
            is_pinned: false,
        };
        let populated_pl = Collection {
            id: "pl2".into(),
            name: "Sci-Fi".into(),
            collection_type: "playlist".into(),
            item_ids: vec!["vid1".into()],
            current_index: 0,
            last_played_at: None,
            is_pinned: false,
        };

        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        let tokens = ShellTokens::from_accent_and_mode("ember", "dark", false);
        let mut textures = LruTextureCache::new();

        for pl in [empty_pl, populated_pl] {
            state.playlists = vec![pl.clone()];
            state.selected_playlist_id = Some(pl.id.clone());
            let mut action = ShellAction::None;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show_inside(ui, |ui| {
                    render_playlists_view(
                        ui,
                        &mut state,
                        &items,
                        &tokens,
                        &mut textures,
                        &mut action,
                    );
                });
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn headless_add_to_playlist_modal_renders_across_themes() {
        let now = Utc::now();
        let items = vec![MediaItem {
            id: "vid1".into(),
            file_path: "F:/Shows/Trinity.S01E07.2160p.mkv".into(),
            title: "Trinity".into(),
            size_bytes: 8_260_000_000,
            duration: 3012.0,
            width: Some(3840),
            height: Some(2160),
            video_codec: Some("hevc".into()),
            audio_codec: Some("eac3".into()),
            is_hdr: true,
            fingerprint: "fp_vid1".into(),
            series_id: Some("trinity".into()),
            season_number: Some(1),
            episode_number: Some(7),
            is_missing: false,
            created_at: now,
            updated_at: now,
        }];

        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let mut state = ShellState::new();
        state.add_to_playlist_target = Some(items[0].file_path.clone());
        state.playlists = vec![
            Collection {
                id: "pl1".into(),
                name: "Devs".into(),
                collection_type: "playlist".into(),
                item_ids: vec![],
                current_index: 0,
                last_played_at: None,
                is_pinned: false,
            },
            Collection {
                id: "pl2".into(),
                name: "Favorites".into(),
                collection_type: "playlist".into(),
                item_ids: vec!["vid1".into()],
                current_index: 0,
                last_played_at: None,
                is_pinned: false,
            },
        ];

        for (accent, mode, light) in [("ember", "dark", false), ("orchid", "light", true)] {
            let tokens = ShellTokens::from_accent_and_mode(accent, mode, light);
            let mut action = ShellAction::None;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                render_add_to_playlist_modal(ui.ctx(), &mut state, &items, &tokens, &mut action);
            });
            out.textures_delta.clear();
        }
    }
}
