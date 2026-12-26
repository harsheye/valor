//! Netflix title treatments shared by wide cards and their expanded previews.
use crate::{
    shell_state::{ShellState, TmdbSeriesInfo},
    texture_cache::{AmbientPalette, LruTextureCache},
};
use egui::*;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

fn movie_key(id: u64) -> Id {
    Id::unique(("movie-title-art", id))
}

pub fn movie_logo_ready(ctx: &Context, id: u64, path: Option<PathBuf>) {
    ctx.data_mut(|d| d.insert_temp(movie_key(id), (Instant::now(), path)));
    ctx.request_repaint();
}

pub(crate) fn info<'a>(
    state: &'a ShellState,
    fp: &str,
    key: Option<&str>,
) -> Option<&'a TmdbSeriesInfo> {
    let details = state.tmdb_library_details.get(fp);
    key.or_else(|| state.tmdb_overrides.get(fp)?.series_title.as_deref())
        .or_else(|| {
            details
                .filter(|i| i.media_type == "tv")
                .map(|i| i.name.as_str())
        })
        .and_then(|k| state.tmdb_info_for(k))
        .or(details)
}

pub(crate) fn logo(
    ctx: &Context,
    state: &ShellState,
    cache: &mut LruTextureCache,
    info: Option<&TmdbSeriesInfo>,
) -> Option<TextureHandle> {
    load_logo(ctx, state.movie_logos.as_ref(), cache, info)
}

pub(crate) fn load_logo(
    ctx: &Context,
    requests: Option<&std::sync::mpsc::SyncSender<(u64, Context)>>,
    cache: &mut LruTextureCache,
    info: Option<&TmdbSeriesInfo>,
) -> Option<TextureHandle> {
    let info = info?;
    let path = info.logo_path.clone().or_else(|| {
        if info.media_type != "movie" || info.tmdb_id == 0 {
            return None;
        }
        let id = info.tmdb_id;
        let key = movie_key(id);
        if let Some((when, path)) = ctx.data(|d| d.get_temp::<(Instant, Option<PathBuf>)>(key)) {
            if path.is_some() || when.elapsed() < Duration::from_secs(600) {
                return path;
            }
        }
        // Mark pending before submitting so a fast cache hit can't be overwritten.
        let tx = requests?;
        ctx.data_mut(|d| d.insert_temp(key, (Instant::now(), None::<PathBuf>)));
        if tx.try_send((id, ctx.clone())).is_err() {
            ctx.data_mut(|d| d.remove::<(Instant, Option<PathBuf>)>(key));
        }
        None
    })?;
    cache
        .get_or_request(ctx, &path.to_string_lossy(), Some(&path))
        .cloned()
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Analysis {
    ink: f32,
    // Bottom left, bottom right, bottom centre.
    zones: [(f32, f32); 3],
}

impl Analysis {
    pub(crate) fn sample(img: &ColorImage) -> Self {
        let mut ink = 0.;
        let mut alpha = 0.;
        let mut sums = [[0.; 3]; 3];
        for y in 0..16 {
            for x in 0..24 {
                let [r, g, b, a] = img[(
                    (2 * x + 1) * img.width() / 48,
                    (2 * y + 1) * img.height() / 32,
                )]
                    .to_array();
                let lum = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) / 255.;
                ink += lum;
                alpha += a as f32 / 255.;
                if !(7..15).contains(&y) {
                    continue;
                }
                for (zone, start) in sums.iter_mut().zip([1, 11, 6]) {
                    if (start..start + 12).contains(&x) {
                        zone[0] += lum;
                        zone[1] += lum * lum;
                        // Penalize warm foreground detail where portraits are common.
                        if r > 80 && r > g && g > b && r - b > 18 {
                            zone[2] += 1.;
                        }
                    }
                }
            }
        }
        Self {
            ink: if alpha > 0. { ink / alpha } else { 1. },
            zones: sums.map(|[sum, sq, warm]| {
                let mean = sum / 96.;
                (
                    mean,
                    (sq / 96. - mean * mean).max(0.).sqrt() + 0.16 * warm / 96.,
                )
            }),
        }
    }

    fn placement(&self, ink: f32) -> usize {
        let score = |i: usize| {
            let (lum, detail) = self.zones[i];
            (ink - lum).abs() - 1.6 * detail + if i == 2 { 0.035 } else { 0. }
        };
        (0..3)
            .max_by(|&a, &b| score(a).total_cmp(&score(b)))
            .unwrap()
    }
}

fn analysis(p: &Painter, tex: &TextureHandle) -> Option<Analysis> {
    p.ctx()
        .data(|d| d.get_temp::<AmbientPalette>(Id::unique(("ambient", tex.id()))))
        .map(|v| v.title)
}

pub(crate) fn paint(
    p: &Painter,
    r: Rect,
    background: Option<&TextureHandle>,
    logo: Option<&TextureHandle>,
    fallback: &str,
    bottom: f32,
) {
    if r.width() < 40. || r.height() < 24. || !p.clip_rect().intersects(r) {
        return;
    }
    let ink = logo.and_then(|t| analysis(p, t)).map_or(1., |a| a.ink);
    let bg = background.and_then(|t| analysis(p, t)).unwrap_or_default();
    let zone = bg.placement(ink);
    let pad = r.width() * 0.045;
    let y = r.bottom() - bottom.max(pad);
    let limit = vec2(
        r.width() * if zone == 2 { 0.73 } else { 0.54 },
        r.height() * 0.36,
    );
    if let Some(t) = logo {
        let size = t.size_vec2();
        let size = size * (limit.x / size.x).min(limit.y / size.y);
        let x = match zone {
            0 => r.left() + pad,
            1 => r.right() - pad - size.x,
            _ => r.center().x - size.x * 0.5,
        };
        let rect = Rect::from_min_size(pos2(x, y - size.y), size);
        // Feather a local contrast wash behind low-contrast logos.
        let contrast = (ink - bg.zones[zone].0).abs();
        let opacity = ((0.65 - contrast) * 300.).clamp(0., 170.) as u8;
        if opacity > 0 {
            let p = p.with_clip_rect(r.shrink(2.));
            let color = if ink > 0.5 {
                Color32::from_black_alpha(opacity / 10)
            } else {
                Color32::from_white_alpha(opacity / 10)
            };
            for i in 0..10 {
                let spread = pad * (0.25 + i as f32 * 0.17);
                p.rect_filled(rect.expand(spread), spread, color);
            }
        }
        p.image(
            t.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else if !fallback.is_empty() {
        let font = FontId::proportional((r.width() * 0.085).clamp(12., 32.));
        let name =
            crate::ui_helpers::truncate_text_exact(p, fallback, font.clone(), r.width() - 2. * pad);
        let pos = pos2(r.left() + pad, y);
        for offset in [vec2(-1., 0.), vec2(1., 0.), vec2(0., 1.), vec2(0., -1.)] {
            p.text(
                pos + offset,
                Align2::LEFT_BOTTOM,
                &name,
                font.clone(),
                Color32::from_black_alpha(175),
            );
        }
        p.text(pos, Align2::LEFT_BOTTOM, name, font, Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn movie_requests_are_deduplicated_and_cached_per_title() {
        let ctx = Context::default();
        let mut state = ShellState::new();
        let mut cache = LruTextureCache::new();
        let (tx, rx) = std::sync::mpsc::sync_channel(2);
        state.movie_logos = Some(tx);
        let mut movie = TmdbSeriesInfo {
            tmdb_id: 42,
            media_type: "movie".into(),
            ..Default::default()
        };
        for _ in 0..2 {
            assert!(logo(&ctx, &state, &mut cache, Some(&movie)).is_none());
        }
        assert_eq!(rx.try_recv().unwrap().0, 42);
        movie_logo_ready(&ctx, 42, None);
        assert!(logo(&ctx, &state, &mut cache, Some(&movie)).is_none());
        assert!(rx.try_recv().is_err());
        movie.tmdb_id = 43;
        logo(&ctx, &state, &mut cache, Some(&movie));
        assert_eq!(rx.try_recv().unwrap().0, 43);
    }

    #[test]
    fn title_chooses_contrasting_side_and_centres_on_even_background() {
        let mut img = ColorImage::filled([240, 160], Color32::WHITE);
        assert_eq!(Analysis::sample(&img).placement(0.), 2);
        for y in 0..160 {
            for x in 0..120 {
                img[(x, y)] = Color32::BLACK;
            }
        }
        let a = Analysis::sample(&img);
        assert_eq!(a.placement(1.), 0);
        assert_eq!(a.placement(0.), 1);
    }
    #[test]
    fn transparent_padding_does_not_darken_logo() {
        let mut img = ColorImage::filled([24, 16], Color32::TRANSPARENT);
        img[(12, 8)] = Color32::WHITE;
        assert_eq!(Analysis::sample(&img).ink, 1.);
    }
}
