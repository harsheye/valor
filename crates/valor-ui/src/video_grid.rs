use crate::{
    media_pages::{card_is_remote, render_unified_media_card, UnifiedMediaCard},
    shell::{format_file_size, ShellAction},
    shell_state::ShellState,
    shell_tokens::ShellTokens,
    texture_cache::LruTextureCache,
    view_models::{classify_media_item_with_overrides, MediaCategory},
};
use egui::{vec2, Rect, Ui};
use std::{collections::HashMap, path::Path, sync::Arc};
use valor_core::models::{MediaItem, PlaybackPosition};

#[derive(Clone, Debug, Default)]
pub struct VideoMetadata {
    pub aspect: Option<f32>,
    pub size: Option<(u32, u32)>,
    pub rotate: i8,
    pub date: String,
    pub recorded: Option<chrono::NaiveDateTime>,
    pub modified: Option<chrono::DateTime<chrono::Local>>,
    pub location: Option<String>,
}

pub type MetadataCache = Arc<parking_lot::RwLock<HashMap<String, VideoMetadata>>>;

pub fn local_clip(item: &MediaItem, state: &ShellState) -> bool {
    !card_is_remote(&item.file_path)
        && classify_media_item_with_overrides(item, &state.tmdb_overrides)
            == MediaCategory::OtherMedia
}

const GAP: f32 = 8.0;

pub(crate) fn pc_grid(width:f32,target:f32)->(usize,f32,f32) {
    let cols=((width+GAP)/(target*16./9.+GAP)).round().max(1.) as usize;
    let cell=((width+GAP)/cols as f32-GAP).max(1.);
    (cols,cell,cell*9./16.)
}

// Choose the row break closest to the preferred height. The final row
// stays left-aligned instead of stretching a lone clip across the page.
fn row(aspects: &[f32], width: f32, target: f32) -> (usize, f32) {
    let mut sum = 0.;
    let mut height = target;
    for (i, &a) in aspects.iter().enumerate() {
        sum += a;
        let next = (width - GAP * i as f32) / sum;
        if next <= target {
            if i > 0 && height - target < target - next {
                return (i, height);
            }
            return (i + 1, next);
        }
        height = next;
    }
    (aspects.len(), target)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn show(
    ui: &mut Ui,
    items: &[&MediaItem],
    width: f32,
    target: f32,
    state: &mut ShellState,
    tokens: &ShellTokens,
    textures: &mut LruTextureCache,
    action: &mut ShellAction,
    positions: Option<&HashMap<String, PlaybackPosition>>,
    scope: &str,
) {
    let width = width.max(1.);
    let cache = state.video_metadata.clone();
    let aspects: Vec<f32> = {
        let data = cache.read();
        items
            .iter()
            .map(|item| {
                if scope=="this_pc" {return 16./9.;}
                data.get(&item.file_path)
                    .and_then(|m| m.aspect)
                    .or_else(|| {
                        item.width
                            .zip(item.height)
                            .filter(|&(w, h)| w > 0 && h > 0)
                            .map(|(w, h)| w as f32 / h as f32)
                    })
                    .unwrap_or(16. / 9.)
                    .clamp(0.45, 4.)
            })
            .collect()
    };
    let mut start = 0;
    while start < items.len() {
        let (count,h) = if scope=="this_pc" {
            let (cols,_,height)=pc_grid(width,target);
            (cols.min(items.len()-start),height)
        } else { row(&aspects[start..],width,target) };
        let end = start + count;
        let cards = &items[start..end];
        let resume_line = positions.is_some_and(|p| {
            cards
                .iter()
                .any(|m| p.contains_key(&m.fingerprint) && !local_clip(m, state))
        });
        let card_h = h + if resume_line { 62. } else { 46. };
        let (_, r) = ui.allocate_space(vec2(width, card_h + GAP));
        if ui.is_rect_visible(r) {
            let mut x = r.left();
            for (item, &a) in cards.iter().zip(&aspects[start..end]) {
                let rect = Rect::from_min_size(egui::pos2(x, r.top()), vec2(a * h, card_h));
                x = rect.right() + GAP;
                let info = cache
                    .read()
                    .get(&item.file_path)
                    .cloned()
                    .unwrap_or_default();
                let clip = local_clip(item, state);
                let pos = positions
                    .and_then(|p| p.get(&item.fingerprint))
                    .filter(|_| !clip);
                let resume = pos.filter(|p| !p.completed && p.position_secs > 5.);
                let path = Path::new(&item.file_path);
                let ext = path
                    .extension()
                    .and_then(|v| v.to_str())
                    .unwrap_or("")
                    .to_uppercase();
                let size = format_file_size(item.size_bytes);
                let dims = info
                    .size
                    .map(|(w, h)| format!("{w} × {h}"))
                    .unwrap_or_default();
                let location = info.location.as_deref().unwrap_or("");
                let join = |parts: &[&str]| {
                    parts
                        .iter()
                        .copied()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ")
                };
                let meta = join(&[&info.date, location, &ext, &size]);
                let full = join(&[
                    &info.date,
                    location,
                    &dims,
                    &ext,
                    &size,
                    &crate::shell::format_gallery_duration(item.duration),
                ]);
                let card = UnifiedMediaCard {
                    id: if scope == "videos" {
                        &item.fingerprint
                    } else {
                        &item.id
                    },
                    title: &item.title,
                    file_path: &item.file_path,
                    fingerprint: &item.fingerprint,
                    meta_line: &meta,
                    duration_secs: item.duration,
                    is_hdr: item.is_hdr,
                    episode_tag: item
                        .season_number
                        .zip(item.episode_number)
                        .map(|(s, e)| format!("S{s:02}E{e:02}")),
                    progress: resume.map(|p| {
                        (p.position_secs / item.duration.max(p.duration_secs).max(1.)) as f32
                    }),
                    resume_pos_secs: resume.map(|p| p.position_secs),
                    is_watched: pos.is_some_and(|p| p.completed),
                    tooltip: Some(format!("{}\n{}\n{}", item.title, full, item.file_path)),
                    is_remote: card_is_remote(&item.file_path),
                };
                render_unified_media_card(
                    ui, rect, h, &card, state, tokens, textures, action, scope,
                );
            }
        }
        start = end;
    }
}

#[test]
fn mixed_rows_fit_and_last_row_stays_compact() {
    let ratios = [0.5625, 1.7778, 1., 0.5625, 2.35, 1.7778, 0.5625];
    for width in [120., 320., 640., 1180.] {
        let mut rest = &ratios[..];
        while !rest.is_empty() {
            let (n, h) = row(rest, width, 160.);
            assert!(n > 0 && h > 0.);
            let used = rest[..n].iter().sum::<f32>() * h + GAP * (n - 1) as f32;
            assert!(used <= width + 0.01);
            if n < rest.len() {
                assert!((width - used).abs() < 0.01);
            }
            rest = &rest[n..];
        }
    }
    assert_eq!(row(&[0.5625], 1180., 160.), (1, 160.));
}

pub(crate) fn paint_thumbnail(ui: &Ui, tex: &egui::TextureHandle, rect: Rect, turn: i8) {
    let bounds = if turn == 0 {
        rect.size()
    } else {
        vec2(rect.height(), rect.width())
    };
    let source = tex.size_vec2();
    let scale = (bounds.x / source.x).min(bounds.y / source.y);
    let dest = Rect::from_center_size(rect.center(), source * scale);
    let image = egui::Image::new(egui::load::SizedTexture::from_handle(tex));
    if turn == 0 {
        image.corner_radius(5.).paint_at(ui, dest);
    } else {
        image
            .rotate(turn as f32 * std::f32::consts::FRAC_PI_2, vec2(0.5, 0.5))
            .paint_at(ui, dest);
    }
}

pub(crate) fn folder_icon(ui: &Ui, rect: Rect) {
    use egui::{Color32, CornerRadius};
    let r = |x, y, w, h| {
        Rect::from_min_size(
            rect.min + vec2(x, y) * rect.width(),
            vec2(w, h) * rect.width(),
        )
    };
    let gold = Color32::from_rgb(222, 148, 34);
    let radius = CornerRadius::same((rect.width() * 0.1) as u8);
    let p = ui.painter();
    p.rect_filled(r(0., 0.06, 0.43, 0.32), radius, gold);
    p.rect_filled(r(0., 0.18, 1., 0.72), radius, gold);
    p.rect_filled(
        r(0.10, 0.26, 0.88, 0.46),
        radius,
        Color32::from_rgb(255, 251, 233),
    );
    p.rect_filled(
        r(0., 0.36, 1., 0.58),
        radius,
        Color32::from_rgb(253, 215, 109),
    );
    p.rect_filled(
        r(0., 0.46, 1., 0.48),
        radius,
        Color32::from_rgb(246, 199, 82),
    );
}

pub(crate) fn add_folder_icon(ui: &Ui, rect: Rect) {
    folder_icon(ui, rect);
    let center = rect.center() + vec2(0., 0.16 * rect.height());
    let radius = rect.width() * 0.15;
    let stroke = egui::Stroke::new((rect.width() * 0.05).max(1.4), egui::Color32::from_rgb(91, 55, 4));
    for delta in [vec2(radius, 0.), vec2(0., radius)] {
        ui.painter().line_segment([center - delta, center + delta], stroke);
    }
}

pub(crate) fn add_folder_row(ui: &mut Ui, width: f32, tokens: &ShellTokens) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 32.), egui::Sense::click());
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, 6, tokens.hover_fill);
    }
    add_folder_icon(ui, Rect::from_center_size(egui::pos2(r.left()+15., r.center().y), vec2(16., 16.)));
    ui.painter().text(egui::pos2(r.left()+30., r.center().y), egui::Align2::LEFT_CENTER,
        "Add folder", egui::FontId::proportional(13.), tokens.text_primary);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
