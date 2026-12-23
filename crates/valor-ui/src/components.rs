use crate::design_tokens::{
    colors, metrics, paint_cover_image, paint_dashed_border, paint_focus_ring, paint_gradient_tile,
    radii,
};
use crate::shell::ShellAction;
use crate::texture_cache::LruTextureCache;
use crate::ui_helpers::truncate_text_exact;
use egui::{
    vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Key, Layout, Pos2, Rect,
    Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonIcon {
    Play,
    Plus,
    Shuffle,
    Check,
    Bell,
    Edit,
    More,
    FolderSearch,
    Queue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionButtonVariant {
    Primary,
    Secondary,
    Subtle,
}

pub struct ActionButton<'a> {
    pub id: Id,
    pub label: &'a str,
    pub icon: Option<ButtonIcon>,
    pub variant: ActionButtonVariant,
    pub min_width: f32,
    /// Override for the standard 44px touch height: toolbars that sit
    /// beside 30px controls pass a compact height so every control on
    /// the row shares one baseline.
    pub height: Option<f32>,
}

impl<'a> ActionButton<'a> {
    pub fn primary(id: Id, icon: Option<ButtonIcon>, label: &'a str) -> Self {
        Self {
            id,
            label,
            icon,
            variant: ActionButtonVariant::Primary,
            min_width: 0.0,
            height: None,
        }
    }

    pub fn secondary(id: Id, icon: Option<ButtonIcon>, label: &'a str) -> Self {
        Self {
            id,
            label,
            icon,
            variant: ActionButtonVariant::Secondary,
            min_width: 0.0,
            height: None,
        }
    }

    pub fn subtle(id: Id, icon: Option<ButtonIcon>, label: &'a str) -> Self {
        Self {
            id,
            label,
            icon,
            variant: ActionButtonVariant::Subtle,
            min_width: 0.0,
            height: None,
        }
    }

    pub fn min_width(mut self, w: f32) -> Self {
        self.min_width = w;
        self
    }

    pub fn height(mut self, h: f32) -> Self {
        self.height = Some(h);
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let icon_w = if self.icon.is_some() { 18.0 } else { 0.0 };
        let font = FontId::proportional(13.5);
        let text_col = match self.variant {
            ActionButtonVariant::Primary => colors::ACCENT_TEXT,
            ActionButtonVariant::Secondary | ActionButtonVariant::Subtle => colors::TEXT,
        };
        let galley = ui
            .painter()
            .layout_no_wrap(self.label.to_string(), font, text_col);
        let h_pad = if self.label.is_empty() { 12.0 } else { 16.0 };
        let gap = if self.icon.is_some() && !self.label.is_empty() {
            6.0
        } else {
            0.0
        };
        let width = (h_pad * 2.0 + icon_w + gap + galley.size().x).max(self.min_width.max(44.0));
        let size = vec2(width, self.height.unwrap_or(metrics::MIN_BUTTON_HEIGHT));

        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }

        let hovered = resp.hovered();
        let focused = resp.has_focus();
        let (fill, stroke) = match self.variant {
            ActionButtonVariant::Primary => (
                if hovered {
                    colors::ACCENT_HOVER
                } else {
                    colors::ACCENT
                },
                Stroke::NONE,
            ),
            ActionButtonVariant::Secondary => (
                if hovered { colors::BTN_HOVER } else { colors::BTN },
                Stroke::new(1.0, if hovered { Color32::from_rgb(0x4A, 0x4A, 0x4A) } else { colors::BORDER }),
            ),
            ActionButtonVariant::Subtle => (
                if hovered {
                    colors::BTN
                } else {
                    colors::CARD
                },
                Stroke::new(1.0, colors::BORDER),
            ),
        };

        ui.painter()
            .rect(rect, radii::BTN, fill, stroke, StrokeKind::Inside);

        if focused {
            paint_focus_ring(ui.painter(), rect, radii::BTN);
        }

        let content_w = icon_w + gap + galley.size().x;
        let mut cur_x = rect.center().x - content_w * 0.5;
        if let Some(ico) = self.icon {
            let icon_center = Pos2::new(cur_x + icon_w * 0.5, rect.center().y);
            paint_button_icon(ui.painter(), ico, icon_center, text_col);
            cur_x += icon_w + gap;
        }
        if !self.label.is_empty() {
            let text_pos = Pos2::new(cur_x, rect.center().y - galley.size().y * 0.5);
            ui.painter().galley(text_pos, galley, text_col);
        }

        resp
    }
}

pub fn paint_button_icon(painter: &egui::Painter, icon: ButtonIcon, c: Pos2, col: Color32) {
    let asset = match icon {
        ButtonIcon::Play => Some("play"),
        ButtonIcon::Plus => Some("plus"),
        ButtonIcon::Queue => Some("queue"),
        ButtonIcon::Shuffle => Some("shuffle"),
        ButtonIcon::Check => Some("check"),
        ButtonIcon::Edit => Some("pencil-simple"),
        ButtonIcon::More => Some("dots-three"),
        ButtonIcon::Bell | ButtonIcon::FolderSearch => None,
    };
    if let Some(name) = asset {
        let rect = Rect::from_center_size(c, egui::Vec2::splat(16.0));
        if crate::icons::paint_asset(painter, rect, name, col) {
            return;
        }
    }
    match icon {
        ButtonIcon::Play => {
            let r = 5.5;
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(c.x - r * 0.55, c.y - r * 0.85),
                    Pos2::new(c.x + r * 0.95, c.y),
                    Pos2::new(c.x - r * 0.55, c.y + r * 0.85),
                ],
                col,
                Stroke::NONE,
            ));
        }
        ButtonIcon::Plus => {
            let s = Stroke::new(1.8, col);
            painter.line_segment([Pos2::new(c.x - 5.0, c.y), Pos2::new(c.x + 5.0, c.y)], s);
            painter.line_segment([Pos2::new(c.x, c.y - 5.0), Pos2::new(c.x, c.y + 5.0)], s);
        }
        ButtonIcon::Queue => {
            let s = Stroke::new(1.6, col);
            painter.line_segment([Pos2::new(c.x - 6.0, c.y - 3.5), Pos2::new(c.x + 2.0, c.y - 3.5)], s);
            painter.line_segment([Pos2::new(c.x - 6.0, c.y), Pos2::new(c.x + 2.0, c.y)], s);
            painter.line_segment([Pos2::new(c.x - 6.0, c.y + 3.5), Pos2::new(c.x - 1.0, c.y + 3.5)], s);
            painter.line_segment([Pos2::new(c.x + 1.5, c.y + 3.5), Pos2::new(c.x + 6.5, c.y + 3.5)], s);
            painter.line_segment([Pos2::new(c.x + 4.0, c.y + 1.0), Pos2::new(c.x + 4.0, c.y + 6.0)], s);
        }
        ButtonIcon::Shuffle => {
            let s = Stroke::new(1.6, col);
            painter.line_segment([Pos2::new(c.x - 6.0, c.y - 3.5), Pos2::new(c.x + 5.0, c.y + 3.5)], s);
            painter.line_segment([Pos2::new(c.x - 6.0, c.y + 3.5), Pos2::new(c.x + 5.0, c.y - 3.5)], s);
            painter.line_segment([Pos2::new(c.x + 2.5, c.y - 5.0), Pos2::new(c.x + 5.5, c.y - 3.5)], s);
            painter.line_segment([Pos2::new(c.x + 2.5, c.y + 5.0), Pos2::new(c.x + 5.5, c.y + 3.5)], s);
        }
        ButtonIcon::Check => {
            let s = Stroke::new(1.9, col);
            painter.line_segment([Pos2::new(c.x - 5.0, c.y + 0.5), Pos2::new(c.x - 1.5, c.y + 4.0)], s);
            painter.line_segment([Pos2::new(c.x - 1.5, c.y + 4.0), Pos2::new(c.x + 5.5, c.y - 4.0)], s);
        }
        ButtonIcon::Bell => {
            let s = Stroke::new(1.6, col);
            painter.circle_stroke(Pos2::new(c.x, c.y - 1.0), 4.2, s);
            painter.line_segment([Pos2::new(c.x - 5.5, c.y + 3.2), Pos2::new(c.x + 5.5, c.y + 3.2)], s);
            painter.circle_filled(Pos2::new(c.x, c.y + 5.2), 1.3, col);
        }
        ButtonIcon::Edit => {
            let s = Stroke::new(1.6, col);
            painter.line_segment([Pos2::new(c.x - 4.5, c.y + 4.5), Pos2::new(c.x + 4.5, c.y - 4.5)], s);
            painter.line_segment([Pos2::new(c.x - 5.5, c.y + 5.5), Pos2::new(c.x - 2.0, c.y + 5.5)], s);
        }
        ButtonIcon::More => {
            for dx in [-4.5_f32, 0.0, 4.5] {
                painter.circle_filled(Pos2::new(c.x + dx, c.y), 1.5, col);
            }
        }
        ButtonIcon::FolderSearch => {
            let s = Stroke::new(1.5, col);
            painter.rect_stroke(
                Rect::from_center_size(c, vec2(12.0, 9.0)),
                CornerRadius::same(2),
                s,
                StrokeKind::Inside,
            );
        }
    }
}

pub struct Chip;

impl Chip {
    pub fn show(ui: &mut Ui, label: &str) {
        Self::show_colored(ui, label, colors::BTN, colors::TEXT, colors::BORDER);
    }

    pub fn show_muted(ui: &mut Ui, label: &str) {
        Self::show_colored(ui, label, colors::CARD, colors::MUTED, colors::BORDER);
    }

    pub fn show_colored(
        ui: &mut Ui,
        label: &str,
        bg: Color32,
        fg: Color32,
        border: Color32,
    ) {
        egui::Frame::new()
            .fill(bg)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(radii::CHIP)
            .inner_margin(egui::Margin::symmetric(10, 4))
            .show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(label).size(12.5).color(fg)).extend());
            });
    }
}

pub struct IMDbBadge;

impl IMDbBadge {
    pub fn show(ui: &mut Ui, rating: f32) {
        let text = format!("IMDb {:.1}", rating);
        let font = FontId::proportional(12.5);
        let galley = ui
            .painter()
            .layout_no_wrap(text, font, colors::IMDB_TEXT);
        let pad_x = 8.0;
        let h = 24.0;
        let w = galley.size().x + pad_x * 2.0 + 1.0;
        let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        ui.painter().rect_filled(rect, radii::IMDB, colors::IMDB_BG);
        let pos = Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(pos, galley.clone(), colors::IMDB_TEXT);
        ui.painter().galley(Pos2::new(pos.x + 0.45, pos.y), galley, colors::IMDB_TEXT);
    }
}

pub struct Poster;

impl Poster {
    pub fn show(
        ui: &mut Ui,
        title: &str,
        cache_key: &str,
        disk_path: Option<&PathBuf>,
        size: Vec2,
        corner_radius: CornerRadius,
        textures: &mut LruTextureCache,
    ) {
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        if let Some(tex) = disk_path.and_then(|p| textures.get_or_request(ui.ctx(), cache_key, Some(p))) {
            ui.painter().rect_filled(rect, corner_radius, colors::CARD);
            paint_cover_image(ui, tex, rect, corner_radius);
            ui.painter().rect_stroke(
                rect,
                corner_radius,
                Stroke::new(1.0, colors::BORDER),
                StrokeKind::Inside,
            );
        } else {
            paint_gradient_tile(ui.painter(), rect, corner_radius, title);
            let letter = title
                .trim()
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "?".to_string());
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                letter,
                FontId::proportional((size.x * 0.36).clamp(24.0, 96.0)),
                colors::ACCENT,
            );
        }
    }
}

pub struct EpisodeRowData<'a> {
    pub season: u32,
    pub episode: u32,
    pub description: Option<&'a str>,
    pub title: &'a str,
    pub air_date: Option<&'a str>,
    pub runtime_mins: Option<u32>,
    pub imdb_rating: Option<f32>,
    pub local_file_path: Option<&'a str>,
    pub local_fingerprint: Option<&'a str>,
    pub local_size_bytes: u64,
    pub is_missing_file: bool,
    pub unavailable: bool,
    pub is_unaired: bool,
    pub progress_ratio: Option<f32>,
}

pub enum EpisodeRowOutcome {
    None,
    Play(PathBuf),
    Locate { season: u32, episode: u32 },
}

pub struct EpisodeRow;

impl EpisodeRow {
    pub fn show(
        ui: &mut Ui,
        series_key: &str,
        ep: &EpisodeRowData<'_>,
        selected_media_info: &mut Option<String>,
        shell_action: &mut ShellAction,
    ) -> EpisodeRowOutcome {
        let mut outcome = EpisodeRowOutcome::None;
        let w = ui.available_width().max(320.0);
        let description = ep.description.map(|text| ui.painter().layout(
            text.to_owned(), FontId::proportional(12.5), colors::MUTED, w - 90.0,
        ));
        let row_h = 72.0 + description.as_ref().map_or(0.0, |g| g.size().y);
        let (row_rect, row_resp) =
            ui.allocate_exact_size(vec2(w, row_h), if ep.unavailable || ep.is_unaired { Sense::hover() } else { Sense::click() });
        if !ui.is_rect_visible(row_rect) {
            return outcome;
        }

        let has_playable_file = ep.local_file_path.is_some() && !ep.is_missing_file;
        let hovered = !ep.unavailable && row_resp.hovered();
        let focused = row_resp.has_focus();

        if hovered && has_playable_file {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }

        ui.painter().rect(
            row_rect,
            radii::ROW,
            if hovered { colors::CARD_HOVER } else { colors::CARD },
            Stroke::new(
                1.0,
                if hovered || focused {
                    colors::ACCENT_TINT_BORDER
                } else {
                    colors::BORDER
                },
            ),
            StrokeKind::Inside,
        );
        if focused {
            paint_focus_ring(ui.painter(), row_rect, radii::ROW);
        }

        let ep_badge_x = row_rect.left() + 18.0;
        ui.painter().text(
            Pos2::new(ep_badge_x, row_rect.top() + 36.0),
            Align2::LEFT_CENTER,
            format!("E{:02}", ep.episode),
            FontId::proportional(16.0),
            colors::ACCENT,
        );

        let btn_w = if has_playable_file { 108.0 } else if !ep.is_unaired && !ep.unavailable { 126.0 } else { 0.0 };
        let rating_w = if ep.imdb_rating.is_some_and(|r| r > 0.0) { 64.0 } else { 0.0 };
        let right_reserved = btn_w + rating_w + 36.0;

        let text_x = ep_badge_x + 48.0;
        if let Some(g) = description {
            ui.painter().galley(Pos2::new(text_x, row_rect.top() + 61.0), g, colors::MUTED);
        }
        let text_max_w = (row_rect.width() - (text_x - row_rect.left()) - right_reserved).max(100.0);

        let disp_title = truncate_text_exact(
            ui.painter(),
            ep.title,
            FontId::proportional(15.0),
            text_max_w,
        );
        ui.painter().text(
            Pos2::new(text_x, row_rect.top() + 16.0),
            Align2::LEFT_TOP,
            disp_title,
            FontId::proportional(15.0),
            colors::TEXT,
        );

        let mut meta_x = text_x;
        let meta_y = row_rect.top() + 41.0;
        let meta_font = FontId::proportional(12.5);

        let mut prefix_parts = Vec::new();
        if let Some(ad) = ep.air_date.filter(|s| !ep.is_unaired && !s.trim().is_empty()) {
            prefix_parts.push(ad.trim().to_string());
        }
        if let Some(rt) = ep.runtime_mins.filter(|&m| m > 0) {
            prefix_parts.push(format!("{rt}m"));
        }
        if !prefix_parts.is_empty() {
            let prefix = format!("{} · ", prefix_parts.join(" · "));
            let g = ui.painter().layout_no_wrap(prefix, meta_font.clone(), colors::MUTED);
            let gw = g.size().x;
            ui.painter().galley(Pos2::new(meta_x, meta_y), g, colors::MUTED);
            meta_x += gw;
        }

        let (status_txt, status_col) = if has_playable_file {
            let size_s = crate::shell::format_file_size(ep.local_size_bytes);
            let source = if ep.local_file_path.is_some_and(|p| p.contains("://")) { "Stream" } else { "On this PC" };
            (format!("{source} · {size_s}"), colors::SUCCESS)
        } else if ep.is_unaired {
            (
                ep.air_date
                    .map(|d| format!("Unaired · {d}"))
                    .unwrap_or_else(|| "Unaired".to_string()),
                colors::MUTED,
            )
        } else {
            if ep.unavailable { ("Unavailable".to_string(), colors::MUTED) }
            else { ("Missing locally".to_string(), colors::WARNING) }
        };
        ui.painter().text(
            Pos2::new(meta_x, meta_y),
            Align2::LEFT_TOP,
            status_txt,
            meta_font,
            status_col,
        );

        if let Some(prog) = ep.progress_ratio.filter(|&p| p > 0.01 && p < 0.99) {
            let bar_track = Rect::from_min_size(
                Pos2::new(row_rect.left() + 12.0, row_rect.bottom() - 4.0),
                vec2((row_rect.width() - 24.0).max(20.0), 2.5),
            );
            ui.painter().rect_filled(bar_track, CornerRadius::same(2), colors::BORDER);
            ui.painter().rect_filled(
                Rect::from_min_size(bar_track.min, vec2(bar_track.width() * prog, 2.5)),
                CornerRadius::same(2),
                colors::ACCENT,
            );
        }

        let right_edge = row_rect.right() - 14.0;
        let btn_rect = if btn_w > 0.0 {
            let r = Rect::from_min_size(
                Pos2::new(right_edge - btn_w, row_rect.top() + 14.0),
                vec2(btn_w, metrics::MIN_BUTTON_HEIGHT),
            );
            let mut btn_ui = ui.new_child(egui::UiBuilder::new().max_rect(r));
            let btn_id = ui.scope_id().with(("ep_btn", series_key, ep.season, ep.episode));
            let clicked = if has_playable_file {
                ActionButton::primary(btn_id, Some(ButtonIcon::Play), "Play")
                    .min_width(btn_w)
                    .show(&mut btn_ui)
                    .clicked()
            } else {
                ActionButton::secondary(btn_id, Some(ButtonIcon::FolderSearch), "Locate file")
                    .min_width(btn_w)
                    .show(&mut btn_ui)
                    .clicked()
            };
            if clicked {
                if let Some(p) = ep.local_file_path.filter(|_| has_playable_file) {
                    outcome = EpisodeRowOutcome::Play(PathBuf::from(p));
                } else if !ep.is_unaired && !ep.unavailable {
                    outcome = EpisodeRowOutcome::Locate {
                        season: ep.season,
                        episode: ep.episode,
                    };
                }
            }
            Some(r)
        } else {
            None
        };

        if let Some(rating) = ep.imdb_rating.filter(|&r| r > 0.0) {
            let rating_x = btn_rect.map(|r| r.left() - 16.0).unwrap_or(right_edge);
            ui.painter().text(
                Pos2::new(rating_x, row_rect.top() + 36.0),
                Align2::RIGHT_CENTER,
                format!("★ {rating:.1}"),
                FontId::proportional(13.0),
                colors::IMDB_BG,
            );
        }

        if let (Some(fp_path), Some(fp)) = (
            ep.local_file_path.filter(|_| has_playable_file),
            ep.local_fingerprint,
        ) {
            crate::media_pages::attach_media_context_menu(
                &row_resp,
                fp_path,
                fp,
                selected_media_info,
                shell_action,
            );
        }

        let enter_triggered = focused && ui.input(|i| i.key_pressed(Key::Enter));
        if matches!(outcome, EpisodeRowOutcome::None) && (row_resp.clicked() || enter_triggered) {
            if let Some(p) = ep.local_file_path.filter(|_| has_playable_file) {
                outcome = EpisodeRowOutcome::Play(PathBuf::from(p));
            } else if !ep.is_unaired && !ep.unavailable {
                outcome = EpisodeRowOutcome::Locate {
                    season: ep.season,
                    episode: ep.episode,
                };
            }
        }

        outcome
    }
}

pub struct FolderCardData<'a> {
    pub name: &'a str,
    pub path: &'a PathBuf,
    pub video_count: usize,
    pub total_bytes: u64,
    pub is_root: bool,
    pub sample_thumbs: Vec<(&'a str, Option<PathBuf>)>,
    pub child_video_paths: Vec<PathBuf>,
}

pub enum FolderCardOutcome {
    None,
    Open(PathBuf),
    PlayAll(Vec<PathBuf>),
    QueueAll(Vec<PathBuf>),
}

pub struct FolderCard;

impl FolderCard {
    pub fn show(
        ui: &mut Ui,
        rect: Rect,
        data: &FolderCardData<'_>,
        textures: &mut LruTextureCache,
        action: &mut ShellAction,
    ) -> FolderCardOutcome {
        let mut out = FolderCardOutcome::None;
        let card_id = ui.scope_id().with(("folder_card_new", data.path));
        let card_resp = ui.interact(rect, card_id, Sense::click());
        let hovered = card_resp.hovered();
        let focused = card_resp.has_focus();
        if hovered {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }

        ui.painter().rect(
            rect,
            radii::CARD,
            if hovered { colors::CARD_HOVER } else { colors::CARD },
            Stroke::new(
                1.0,
                if hovered || focused {
                    colors::ACCENT
                } else {
                    colors::BORDER
                },
            ),
            StrokeKind::Inside,
        );
        if focused {
            paint_focus_ring(ui.painter(), rect, radii::CARD);
        }

        let pad = metrics::CARD_PADDING;
        let inner_w = (rect.width() - pad * 2.0).max(120.0);

        let mosaic_rect = Rect::from_min_size(
            Pos2::new(rect.left() + pad, rect.top() + pad),
            vec2(inner_w, metrics::FOLDER_MOSAIC_HEIGHT),
        );
        paint_three_slot_mosaic(ui, mosaic_rect, data.name, &data.sample_thumbs, textures);

        let title_y = mosaic_rect.bottom() + 12.0;
        let disp_name = truncate_text_exact(
            ui.painter(),
            data.name,
            FontId::proportional(16.0),
            inner_w,
        );
        ui.painter().text(
            Pos2::new(rect.left() + pad, title_y),
            Align2::LEFT_TOP,
            disp_name,
            FontId::proportional(16.0),
            colors::TEXT,
        );
        let subtitle = format!(
            "{} video{} · {}",
            data.video_count,
            if data.video_count == 1 { "" } else { "s" },
            crate::shell::format_file_size(data.total_bytes),
        );
        ui.painter().text(
            Pos2::new(rect.left() + pad, title_y + 22.0),
            Align2::LEFT_TOP,
            subtitle,
            FontId::proportional(12.5),
            colors::MUTED,
        );

        let btn_y = rect.bottom() - pad - metrics::MIN_BUTTON_HEIGHT;
        let more_w = 44.0;
        let gap = 8.0;
        let play_w = 92.0;
        let queue_w = (inner_w - play_w - more_w - gap * 2.0).max(76.0);

        let play_r = Rect::from_min_size(
            Pos2::new(rect.left() + pad, btn_y),
            vec2(play_w, metrics::MIN_BUTTON_HEIGHT),
        );
        let queue_r = Rect::from_min_size(
            Pos2::new(play_r.right() + gap, btn_y),
            vec2(queue_w, metrics::MIN_BUTTON_HEIGHT),
        );
        let more_r = Rect::from_min_size(
            Pos2::new(queue_r.right() + gap, btn_y),
            vec2(more_w, metrics::MIN_BUTTON_HEIGHT),
        );

        let mut play_ui = ui.new_child(egui::UiBuilder::new().max_rect(play_r));
        if ActionButton::primary(card_id.with("play"), Some(ButtonIcon::Play), "Play")
            .min_width(play_w)
            .show(&mut play_ui)
            .clicked()
        {
            out = FolderCardOutcome::PlayAll(data.child_video_paths.clone());
        }

        let mut queue_ui = ui.new_child(egui::UiBuilder::new().max_rect(queue_r));
        if ActionButton::secondary(card_id.with("queue"), Some(ButtonIcon::Queue), "Queue")
            .min_width(queue_w)
            .show(&mut queue_ui)
            .clicked()
        {
            out = FolderCardOutcome::QueueAll(data.child_video_paths.clone());
        }

        let mut more_ui = ui.new_child(egui::UiBuilder::new().max_rect(more_r));
        let more_resp = ActionButton::secondary(card_id.with("more"), Some(ButtonIcon::More), "")
            .min_width(more_w)
            .show(&mut more_ui);

        let menu_key = Id::new("valor_folder_more_menu");
        let open_path: Option<PathBuf> = ui.ctx().data(|d| d.get_temp(menu_key)).flatten();
        if more_resp.clicked() {
            let next = if open_path.as_ref() == Some(data.path) {
                None
            } else {
                Some(data.path.clone())
            };
            ui.ctx().data_mut(|d| d.insert_temp(menu_key, next));
        }

        if open_path.as_ref() == Some(data.path) {
            let pop_w = 196.0;
            let screen = ui.ctx().content_rect();
            let pos = Pos2::new(
                (more_r.right() - pop_w).clamp(screen.left() + 8.0, (screen.right() - pop_w - 8.0).max(8.0)),
                (more_r.bottom() + 6.0).min((screen.bottom() - 180.0).max(8.0)),
            );
            let pop_area = egui::Area::new(card_id.with("more_pop"))
                .order(egui::Order::Foreground)
                .fixed_pos(pos)
                .show(ui.ctx(), |ui| {
                    egui::Frame::new()
                        .fill(colors::CARD)
                        .stroke(Stroke::new(1.0, colors::BORDER))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(8.0)
                        .show(ui, |ui| {
                            ui.set_width(pop_w - 16.0);
                            for (idx, (lbl, col)) in [
                                ("Open in Explorer", colors::TEXT),
                                ("Add to playlist", colors::TEXT),
                                ("Share to Network…", colors::TEXT),
                                ("Rescan", colors::TEXT),
                                ("Remove from library", colors::DANGER),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                let (rr, rr_resp) =
                                    ui.allocate_exact_size(vec2(pop_w - 16.0, 32.0), Sense::click());
                                if rr_resp.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    ui.painter().rect_filled(rr, radii::BTN, colors::BTN);
                                }
                                ui.painter().text(
                                    Pos2::new(rr.left() + 10.0, rr.center().y),
                                    Align2::LEFT_CENTER,
                                    lbl,
                                    FontId::proportional(13.0),
                                    col,
                                );
                                if rr_resp.clicked() {
                                    match idx {
                                        0 => *action = ShellAction::OpenInExplorer(data.path.clone()),
                                        1 => {
                                            *action = ShellAction::OpenAddFolderToPlaylistModal(
                                                data.path.clone(),
                                            )
                                        }
                                        2 => {
                                            *action = ShellAction::QuickSharePath {
                                                scope_kind: "folder".to_string(),
                                                target_path: data.path.to_string_lossy().to_string(),
                                            }
                                        }
                                        3 => *action = ShellAction::RescanFolder(data.path.clone()),
                                        _ => {
                                            *action = if data.is_root {
                                                ShellAction::RemoveFolder(data.path.clone())
                                            } else {
                                                ShellAction::ExcludeSubfolder(data.path.clone())
                                            }
                                        }
                                    }
                                    ui.ctx().data_mut(|d| d.insert_temp::<Option<PathBuf>>(menu_key, None));
                                }
                            }
                        });
                });
            if ui.input(|i| i.pointer.any_click())
                && !pop_area.response.contains_pointer()
                && !more_resp.clicked()
            {
                ui.ctx()
                    .data_mut(|d| d.insert_temp::<Option<PathBuf>>(menu_key, None));
            }
        }

        let enter_triggered = focused && ui.input(|i| i.key_pressed(Key::Enter));
        if matches!(out, FolderCardOutcome::None) && (card_resp.clicked() || enter_triggered) {
            out = FolderCardOutcome::Open(data.path.clone());
        }

        out
    }
}

fn paint_three_slot_mosaic(
    ui: &mut Ui,
    rect: Rect,
    seed: &str,
    thumbs: &[(&str, Option<PathBuf>)],
    textures: &mut LruTextureCache,
) {
    let gap = 4.0;
    let left_w = ((rect.width() - gap) * 0.62).round();
    let right_w = (rect.width() - gap - left_w).max(20.0);
    let half_h = ((rect.height() - gap) * 0.5).round();

    let slots = [
        Rect::from_min_size(rect.min, vec2(left_w, rect.height())),
        Rect::from_min_size(Pos2::new(rect.min.x + left_w + gap, rect.min.y), vec2(right_w, half_h)),
        Rect::from_min_size(
            Pos2::new(rect.min.x + left_w + gap, rect.min.y + half_h + gap),
            vec2(right_w, (rect.height() - half_h - gap).max(16.0)),
        ),
    ];

    for (i, slot) in slots.iter().enumerate() {
        let drawn = thumbs.get(i).is_some_and(|(fp, path)| {
            if let Some(tex) = path
                .as_ref()
                .and_then(|p| textures.get_or_request(ui.ctx(), fp, Some(p)))
            {
                paint_cover_image(ui, tex, *slot, radii::THUMB);
                true
            } else {
                false
            }
        });
        if !drawn {
            let slot_seed = format!("{seed}-slot-{i}");
            paint_gradient_tile(ui.painter(), *slot, radii::THUMB, &slot_seed);
            if i == 0 && thumbs.is_empty() {
                let letter = seed
                    .trim()
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_else(|| "F".to_string());
                ui.painter().text(
                    slot.center(),
                    Align2::CENTER_CENTER,
                    letter,
                    FontId::proportional(28.0),
                    colors::ACCENT,
                );
            }
        }
    }
}

pub struct VideoCardData<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub file_path: &'a str,
    pub fingerprint: &'a str,
    pub meta_line: &'a str,
    pub episode_tag: Option<&'a str>,
    pub ext_tag: &'a str,
    pub duration_secs: f64,
    pub progress: Option<f32>,
}

pub struct VideoCard;

impl VideoCard {
    pub fn show(
        ui: &mut Ui,
        rect: Rect,
        data: &VideoCardData<'_>,
        selected_media_info: &mut Option<String>,
        textures: &mut LruTextureCache,
        action: &mut ShellAction,
    ) {
        let card_id = ui.scope_id().with(("video_card_new", data.id));
        let card_resp = ui.interact(rect, card_id, Sense::click());
        let hovered = card_resp.hovered();
        let focused = card_resp.has_focus();
        if hovered {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }

        ui.painter().rect(
            rect,
            radii::CARD,
            if hovered { colors::CARD_HOVER } else { colors::CARD },
            Stroke::new(
                1.0,
                if hovered || focused {
                    colors::ACCENT
                } else {
                    colors::BORDER
                },
            ),
            StrokeKind::Inside,
        );
        if focused {
            paint_focus_ring(ui.painter(), rect, radii::CARD);
        }

        let pad = metrics::CARD_PADDING;
        let inner_w = (rect.width() - pad * 2.0).max(120.0);
        let thumb_rect = Rect::from_min_size(
            Pos2::new(rect.left() + pad, rect.top() + pad),
            vec2(inner_w, metrics::VIDEO_THUMB_HEIGHT),
        );

        let thumb = crate::media_pages::thumbnail_path(data.fingerprint);
        if let Some(tex) = thumb
            .as_ref()
            .and_then(|p| textures.get_or_request(ui.ctx(), data.fingerprint, Some(p)))
        {
            paint_cover_image(ui, tex, thumb_rect, radii::THUMB);
            ui.painter().rect_stroke(
                thumb_rect,
                radii::THUMB,
                Stroke::new(1.0, colors::BORDER),
                StrokeKind::Inside,
            );
        } else {
            paint_gradient_tile(ui.painter(), thumb_rect, radii::THUMB, data.title);
            let letter = data
                .title
                .trim()
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "V".to_string());
            ui.painter().text(
                thumb_rect.center(),
                Align2::CENTER_CENTER,
                letter,
                FontId::proportional(34.0),
                colors::ACCENT,
            );
        }

        if !data.ext_tag.is_empty() {
            let b = Rect::from_min_size(thumb_rect.min + vec2(8.0, 8.0), vec2(40.0, 20.0));
            ui.painter()
                .rect_filled(b, radii::IMDB, Color32::from_rgba_unmultiplied(14, 14, 14, 215));
            ui.painter().text(
                b.center(),
                Align2::CENTER_CENTER,
                data.ext_tag,
                FontId::proportional(10.5),
                colors::TEXT,
            );
        }

        if let Some(ep) = data.episode_tag {
            let ew = (ep.len() as f32 * 7.4 + 14.0).max(52.0);
            let b = Rect::from_min_size(
                Pos2::new(thumb_rect.max.x - ew - 8.0, thumb_rect.min.y + 8.0),
                vec2(ew, 20.0),
            );
            ui.painter()
                .rect_filled(b, radii::IMDB, Color32::from_rgba_unmultiplied(14, 14, 14, 225));
            ui.painter()
                .rect_stroke(b, radii::IMDB, Stroke::new(1.0, colors::ACCENT), StrokeKind::Inside);
            ui.painter().text(
                b.center(),
                Align2::CENTER_CENTER,
                ep,
                FontId::proportional(11.0),
                colors::ACCENT,
            );
        }

        if data.duration_secs > 0.0 {
            let dur = crate::shell::format_gallery_duration(data.duration_secs);
            let dw = 44.0 + (dur.len().saturating_sub(5) as f32 * 6.5);
            let b = Rect::from_min_size(
                Pos2::new(thumb_rect.max.x - dw - 8.0, thumb_rect.max.y - 26.0),
                vec2(dw, 18.0),
            );
            ui.painter()
                .rect_filled(b, CornerRadius::same(4), Color32::from_rgba_unmultiplied(14, 14, 14, 225));
            ui.painter().text(
                b.center(),
                Align2::CENTER_CENTER,
                dur,
                FontId::proportional(10.5),
                colors::TEXT,
            );
        }

        if let Some(p) = data.progress.filter(|&v| v > 0.0) {
            let track = Rect::from_min_size(
                Pos2::new(thumb_rect.left() + 8.0, thumb_rect.bottom() - 6.0),
                vec2((thumb_rect.width() - 16.0).max(8.0), 3.0),
            );
            ui.painter()
                .rect_filled(track, CornerRadius::same(2), Color32::from_white_alpha(64));
            ui.painter().rect_filled(
                Rect::from_min_size(track.min, vec2(track.width() * p.clamp(0.0, 1.0), 3.0)),
                CornerRadius::same(2),
                colors::ACCENT,
            );
        }

        let title_y = thumb_rect.bottom() + 12.0;
        let disp_title = truncate_text_exact(
            ui.painter(),
            data.title,
            FontId::proportional(15.5),
            inner_w,
        );
        ui.painter().text(
            Pos2::new(rect.left() + pad, title_y),
            Align2::LEFT_TOP,
            disp_title,
            FontId::proportional(15.5),
            colors::TEXT,
        );
        let disp_meta = truncate_text_exact(
            ui.painter(),
            data.meta_line,
            FontId::proportional(12.5),
            inner_w,
        );
        ui.painter().text(
            Pos2::new(rect.left() + pad, title_y + 22.0),
            Align2::LEFT_TOP,
            disp_meta,
            FontId::proportional(12.5),
            colors::MUTED,
        );

        let btn_y = rect.bottom() - pad - metrics::MIN_BUTTON_HEIGHT;
        let gap = 8.0;
        let play_w = ((inner_w - gap) * 0.5).floor();
        let queue_w = (inner_w - gap - play_w).max(60.0);
        let play_r = Rect::from_min_size(
            Pos2::new(rect.left() + pad, btn_y),
            vec2(play_w, metrics::MIN_BUTTON_HEIGHT),
        );
        let queue_r = Rect::from_min_size(
            Pos2::new(play_r.right() + gap, btn_y),
            vec2(queue_w, metrics::MIN_BUTTON_HEIGHT),
        );

        let mut play_ui = ui.new_child(egui::UiBuilder::new().max_rect(play_r));
        let play_clicked = ActionButton::primary(card_id.with("play"), Some(ButtonIcon::Play), "Play")
            .min_width(play_w)
            .show(&mut play_ui)
            .clicked();

        let mut queue_ui = ui.new_child(egui::UiBuilder::new().max_rect(queue_r));
        let queue_clicked = ActionButton::secondary(card_id.with("queue"), Some(ButtonIcon::Plus), "Queue")
            .min_width(queue_w)
            .show(&mut queue_ui)
            .clicked();

        crate::media_pages::attach_media_context_menu(
            &card_resp,
            data.file_path,
            data.fingerprint,
            selected_media_info,
            action,
        );

        let enter_triggered = focused && ui.input(|i| i.key_pressed(Key::Enter));
        if queue_clicked {
            *action = ShellAction::EnqueueMedia(vec![PathBuf::from(data.file_path)]);
        } else if play_clicked || card_resp.clicked() || enter_triggered {
            *action = ShellAction::PlayMedia(PathBuf::from(data.file_path));
        }
    }
}

pub struct PlaylistCardData<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub item_count: usize,
    pub total_duration_secs: f64,
    pub thumbs: Vec<(&'a str, Option<PathBuf>)>,
}

pub enum PlaylistCardOutcome {
    None,
    Open(String),
    Play(String),
    Shuffle(String),
    Edit(String),
}

pub struct PlaylistCard;

impl PlaylistCard {
    pub fn show(
        ui: &mut Ui,
        rect: Rect,
        data: &PlaylistCardData<'_>,
        textures: &mut LruTextureCache,
    ) -> PlaylistCardOutcome {
        let mut out = PlaylistCardOutcome::None;
        let card_id = ui.scope_id().with(("playlist_card_new", data.id));
        let card_resp = ui.interact(rect, card_id, Sense::click());
        let hovered = card_resp.hovered();
        let focused = card_resp.has_focus();
        if hovered {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }

        ui.painter().rect(
            rect,
            radii::CARD,
            if hovered { colors::CARD_HOVER } else { colors::CARD },
            Stroke::new(
                1.0,
                if hovered || focused {
                    colors::ACCENT
                } else {
                    colors::BORDER
                },
            ),
            StrokeKind::Inside,
        );
        if focused {
            paint_focus_ring(ui.painter(), rect, radii::CARD);
        }

        let pad = metrics::CARD_PADDING;
        let inner_w = (rect.width() - pad * 2.0).max(120.0);

        let mosaic_rect = Rect::from_min_size(
            Pos2::new(rect.left() + pad, rect.top() + pad),
            vec2(inner_w, metrics::PLAYLIST_MOSAIC_HEIGHT),
        );
        paint_2x2_mosaic(ui, mosaic_rect, data.name, &data.thumbs, textures);

        let title_y = mosaic_rect.bottom() + 12.0;
        let disp_name = truncate_text_exact(
            ui.painter(),
            data.name,
            FontId::proportional(16.0),
            inner_w,
        );
        ui.painter().text(
            Pos2::new(rect.left() + pad, title_y),
            Align2::LEFT_TOP,
            disp_name,
            FontId::proportional(16.0),
            colors::TEXT,
        );
        let subtitle = format!(
            "{} item{} · {}",
            data.item_count,
            if data.item_count == 1 { "" } else { "s" },
            crate::design_tokens::format_total_duration(data.total_duration_secs),
        );
        ui.painter().text(
            Pos2::new(rect.left() + pad, title_y + 22.0),
            Align2::LEFT_TOP,
            subtitle,
            FontId::proportional(12.5),
            colors::MUTED,
        );

        let btn_y = rect.bottom() - pad - metrics::MIN_BUTTON_HEIGHT;
        let gap = 6.0;
        let play_w = 88.0;
        let shuffle_w = 96.0;
        let edit_w = (inner_w - play_w - shuffle_w - gap * 2.0).max(74.0);

        let play_r = Rect::from_min_size(
            Pos2::new(rect.left() + pad, btn_y),
            vec2(play_w, metrics::MIN_BUTTON_HEIGHT),
        );
        let shuffle_r = Rect::from_min_size(
            Pos2::new(play_r.right() + gap, btn_y),
            vec2(shuffle_w, metrics::MIN_BUTTON_HEIGHT),
        );
        let edit_r = Rect::from_min_size(
            Pos2::new(shuffle_r.right() + gap, btn_y),
            vec2(edit_w, metrics::MIN_BUTTON_HEIGHT),
        );

        let mut play_ui = ui.new_child(egui::UiBuilder::new().max_rect(play_r));
        if ActionButton::primary(card_id.with("play"), Some(ButtonIcon::Play), "Play")
            .min_width(play_w)
            .show(&mut play_ui)
            .clicked()
        {
            out = PlaylistCardOutcome::Play(data.id.to_string());
        }

        let mut shuffle_ui = ui.new_child(egui::UiBuilder::new().max_rect(shuffle_r));
        if ActionButton::secondary(card_id.with("shuffle"), Some(ButtonIcon::Shuffle), "Shuffle")
            .min_width(shuffle_w)
            .show(&mut shuffle_ui)
            .clicked()
        {
            out = PlaylistCardOutcome::Shuffle(data.id.to_string());
        }

        let mut edit_ui = ui.new_child(egui::UiBuilder::new().max_rect(edit_r));
        if ActionButton::secondary(card_id.with("edit"), Some(ButtonIcon::Edit), "Edit")
            .min_width(edit_w)
            .show(&mut edit_ui)
            .clicked()
        {
            out = PlaylistCardOutcome::Edit(data.id.to_string());
        }

        let enter_triggered = focused && ui.input(|i| i.key_pressed(Key::Enter));
        if matches!(out, PlaylistCardOutcome::None) {
            if enter_triggered {
                out = PlaylistCardOutcome::Play(data.id.to_string());
            } else if card_resp.clicked() {
                out = PlaylistCardOutcome::Open(data.id.to_string());
            }
        }

        out
    }
}

pub(crate) fn paint_2x2_mosaic(
    ui: &mut Ui,
    rect: Rect,
    seed: &str,
    thumbs: &[(&str, Option<PathBuf>)],
    textures: &mut LruTextureCache,
) {
    let gap = 4.0;
    let cell_w = ((rect.width() - gap) * 0.5).floor();
    let cell_h = ((rect.height() - gap) * 0.5).floor();
    for idx in 0..4 {
        let col = (idx % 2) as f32;
        let row = (idx / 2) as f32;
        let slot = Rect::from_min_size(
            Pos2::new(rect.left() + col * (cell_w + gap), rect.top() + row * (cell_h + gap)),
            vec2(cell_w, cell_h),
        );
        let drawn = thumbs.get(idx).is_some_and(|(fp, path)| {
            if let Some(tex) = path
                .as_ref()
                .and_then(|p| textures.get_or_request(ui.ctx(), fp, Some(p)))
            {
                paint_cover_image(ui, tex, slot, CornerRadius::same(8));
                true
            } else {
                false
            }
        });
        if !drawn {
            let slot_seed = format!("{seed}-2x2-{idx}");
            paint_gradient_tile(ui.painter(), slot, CornerRadius::same(8), &slot_seed);
        }
    }
}

pub fn show_dashed_create_playlist_card(
    ui: &mut Ui,
    rect: Rect,
    hint: Option<&str>,
) -> bool {
    let id = ui.scope_id().with("dashed_create_pl_card");
    let resp = ui.interact(rect, id, Sense::click());
    let hovered = resp.hovered();
    let focused = resp.has_focus();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    ui.painter().rect_filled(
        rect,
        radii::CARD,
        if hovered { colors::CARD } else { colors::BG },
    );
    paint_dashed_border(
        ui.painter(),
        rect.shrink(1.0),
        8.0,
        6.0,
        Stroke::new(
            1.5,
            if hovered || focused {
                colors::ACCENT
            } else {
                colors::BORDER
            },
        ),
    );
    if focused {
        paint_focus_ring(ui.painter(), rect, radii::CARD);
    }

    let c = rect.center();
    let plus_center = Pos2::new(c.x, c.y - if hint.is_some() { 24.0 } else { 18.0 });
    ui.painter().circle_filled(plus_center, 20.0, colors::BTN);
    ui.painter()
        .circle_stroke(plus_center, 20.0, Stroke::new(1.0, colors::BORDER));
    paint_button_icon(ui.painter(), ButtonIcon::Plus, plus_center, colors::ACCENT);

    let mut label_ui = ui.new_child(
        egui::UiBuilder::new().max_rect(Rect::from_min_max(
            Pos2::new(rect.left() + 18.0, plus_center.y + 28.0),
            Pos2::new(rect.right() - 18.0, rect.bottom() - 12.0),
        )),
    );
    label_ui.with_layout(Layout::top_down(Align::Center), |ui| {
        ui.label(
            RichText::new("Create playlist from a folder or queue")
                .size(14.5)
                .strong()
                .color(if hovered { colors::ACCENT } else { colors::TEXT }),
        );
        if let Some(h) = hint {
            ui.add_space(6.0);
            ui.label(RichText::new(h).size(12.5).color(colors::MUTED));
        }
    });

    resp.clicked() || (focused && ui.input(|i| i.key_pressed(Key::Enter)))
}

#[test]
fn unavailable_episode_row_cannot_play_or_prompt_for_a_file() {
    let ctx = egui::Context::default();
    let ep = EpisodeRowData {
        season: 1, episode: 4, title: "Episode 4", description: None, air_date: None,
        runtime_mins: Some(59), imdb_rating: None, local_size_bytes: 0,
        local_file_path: Some("http://127.0.0.1:0/valor-zip/stale"),
        local_fingerprint: Some("zip-stale"), is_missing_file: true,
        unavailable: true, is_unaired: false, progress_ratio: Some(0.2),
    };
    let pos = egui::pos2(90., 32.);
    for click in [None, Some(true), Some(false)] {
        let mut events = vec![egui::Event::PointerMoved(pos)];
        if let Some(pressed) = click {
            events.push(egui::Event::PointerButton {
                pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
            });
        }
        let mut out = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640., 200.))),
            events, ..Default::default()
        }, |ui| {
            let outcome = EpisodeRow::show(ui, "series", &ep, &mut None, &mut ShellAction::None);
            assert!(matches!(outcome, EpisodeRowOutcome::None));
        });
        out.textures_delta.clear();
        let contains = |s: &str| out.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(t) if t.galley.text() == s));
        assert!(contains("Unavailable"));
        assert!(!contains("Play") && !contains("Locate file"));
    }
}
