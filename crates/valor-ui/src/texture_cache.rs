use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use parking_lot::{Condvar, Mutex};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const MAX_GPU_TEXTURES: usize = 512;
// Leave room for three concurrent full-size surfaces plus the visible browse rows.
const MAX_GPU_BYTES: usize = 192 * 1024 * 1024;
const HERO_PREFIX: &str = "hero-original:";
const WORKER_THREADS: usize = 3;
const REJECT_COOLDOWN: Duration = Duration::from_secs(4);
const UPLOAD_BUDGET: Duration = Duration::from_millis(3);

#[derive(Clone, Copy)]
pub(crate) struct AmbientPalette {
    pub mean: [u8; 3],
    pub title: crate::title_art::Analysis,
    pub corners: [[f32; 3]; 4],
}

impl AmbientPalette {
    fn sample(img: &ColorImage) -> Self {
        let mut mean = [0u32; 3];
        let mut sums = [[0.; 3]; 4];
        let mut weights = [0.; 4];
        for y in 0..16 {
            for x in 0..16 {
                let pixel = img[((2*x+1)*img.width()/32, (2*y+1)*img.height()/32)];
                let [r, g, b, _] = pixel.to_array();
                let chroma = (r.max(g).max(b) - r.min(g).min(b)) as f32;
                let weight = 1. + chroma / 24.;
                let region = (y / 8) * 2 + x / 8;
                weights[region] += weight;
                for (i, value) in [r,g,b].into_iter().enumerate() {
                    mean[i] += value as u32;
                    sums[region][i] += value as f32 * weight;
                }
            }
        }
        let corners = std::array::from_fn(|i| {
            let rgb = sums[i].map(|sum| sum / weights[i]);
            let peak = rgb.into_iter().fold(0_f32, f32::max);
            let gray = (rgb[0] + rgb[1] + rgb[2]) / 3.;
            let gain = (150. / peak.max(1.)).clamp(0.5, 4.);
            rgb.map(|c| ((c + (c - gray) * 0.65) * gain).clamp(0., 185.))
        });
        Self { title: crate::title_art::Analysis::sample(img), mean: mean.map(|v| (v / 256) as u8), corners }
    }
}

struct DecodedImage {
    fingerprint: String,
    image: Option<ColorImage>,
}

struct QueueState {
    stopping: bool,
    queue: VecDeque<(String, PathBuf)>,
    queued_keys: HashSet<String>,
    in_flight: HashSet<String>,
}

struct SharedLoader {
    state: Mutex<QueueState>,
    ready: Condvar,
}

pub struct LruTextureCache {
    gpu_textures: HashMap<String, TextureHandle>,
    access_order: VecDeque<String>,
    loader: Arc<SharedLoader>,
    result_rx: Receiver<DecodedImage>,
    worker_sender: Option<SyncSender<DecodedImage>>,
    rejected_at: HashMap<String, Instant>,
    max_textures: usize,
    gpu_bytes: usize,
    byte_budget: usize,
    last_pump_pass: u64,
}

impl LruTextureCache {
    pub fn new() -> Self {
        let (result_tx, result_rx) = sync_channel::<DecodedImage>(WORKER_THREADS);
        let loader = Arc::new(SharedLoader {
            state: Mutex::new(QueueState {
                stopping: false,
                queue: VecDeque::new(),
                queued_keys: HashSet::new(),
                in_flight: HashSet::new(),
            }),
            ready: Condvar::new(),
        });

        Self {
            gpu_textures: HashMap::new(),
            access_order: VecDeque::new(),
            loader,
            result_rx,
            worker_sender: Some(result_tx),
            rejected_at: HashMap::new(),
            max_textures: MAX_GPU_TEXTURES,
            gpu_bytes: 0,
            byte_budget: MAX_GPU_BYTES,
            last_pump_pass: u64::MAX,
        }
    }

    fn start_workers(&mut self, ctx: &Context) {
        let Some(result_tx) = self.worker_sender.take() else {
            return;
        };
        for idx in 0..WORKER_THREADS {
            let shared = Arc::clone(&self.loader);
            let tx = result_tx.clone();
            let repaint = ctx.clone();
            thread::Builder::new()
                .name(format!("valor-thumb-decoder-{idx}"))
                .spawn(move || loop {
                    let item = {
                        let mut st = shared.state.lock();
                        loop {
                            if st.stopping {
                                return;
                            }
                            if let Some((fp, path)) = st.queue.pop_front() {
                                st.queued_keys.remove(&fp);
                                if st.in_flight.insert(fp.clone()) {
                                    break (fp, path);
                                }
                                continue;
                            }
                            shared.ready.wait(&mut st);
                        }
                    };
                    let (fp, path) = item;
                    let decoded = decode_disk_thumbnail(&path, fp.starts_with(HERO_PREFIX)).filter(|image| {
                        !fp.starts_with("history-thumb:") || !is_blank_history_frame(image)
                    });
                    if tx
                        .send(DecodedImage {
                            fingerprint: fp,
                            image: decoded,
                        })
                        .is_err()
                    {
                        return;
                    }
                    repaint.request_repaint();
                })
                .expect("Failed to spawn thumbnail decoder thread");
        }
    }

    pub fn pump_uploads(&mut self, ctx: &Context) {
        let pass = ctx.cumulative_pass_nr();
        if self.last_pump_pass == pass {
            return;
        }
        self.last_pump_pass = pass;
        let started = Instant::now();
        let mut pumped = false;
        let mut more_waiting = false;
        while let Ok(decoded) = self.result_rx.try_recv() {
            self.loader
                .state
                .lock()
                .in_flight
                .remove(&decoded.fingerprint);
            match decoded.image {
                Some(img) => {
                    self.rejected_at.remove(&decoded.fingerprint);
                    let rgb = AmbientPalette::sample(&img);
                    let handle = ctx.load_texture(
                        format!("thumb_{}", decoded.fingerprint),
                        img,
                        TextureOptions::LINEAR,
                    );
                    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(("ambient", handle.id())), rgb));
                    self.insert_texture(ctx, decoded.fingerprint, handle);
                    pumped = true;
                }
                None => {
                    if self.rejected_at.len() >= MAX_GPU_TEXTURES {
                        self.rejected_at
                            .retain(|_, ts| ts.elapsed() < REJECT_COOLDOWN);
                        if self.rejected_at.len() >= MAX_GPU_TEXTURES {
                            if let Some(oldest) = self
                                .rejected_at
                                .iter()
                                .min_by_key(|(_, t)| **t)
                                .map(|(k, _)| k.clone())
                            {
                                self.rejected_at.remove(&oldest);
                            }
                        }
                    }
                    self.rejected_at.insert(decoded.fingerprint, Instant::now());
                }
            }
            if started.elapsed() >= UPLOAD_BUDGET {
                more_waiting = true;
                break;
            }
        }
        if pumped {
            ctx.request_repaint();
        } else if more_waiting {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn insert_texture(&mut self, ctx: &Context, fingerprint: String, handle: TextureHandle) {
        if let Some(old) = self.gpu_textures.remove(&fingerprint) {
            self.gpu_bytes -= old.byte_size();
            self.access_order.retain(|key| key != &fingerprint);
            ctx.data_mut(|d| d.remove::<AmbientPalette>(egui::Id::unique(("ambient", old.id()))));
        }
        let bytes = handle.byte_size();
        while self.gpu_textures.len() >= self.max_textures
            || self.gpu_bytes + bytes > self.byte_budget
        {
            let Some(key) = self.access_order.pop_front() else {
                break;
            };
            if let Some(old) = self.gpu_textures.remove(&key) {
                self.gpu_bytes -= old.byte_size();
                ctx.data_mut(|d| d.remove::<AmbientPalette>(egui::Id::unique(("ambient", old.id()))));
            }
        }
        self.gpu_bytes += bytes;
        self.access_order.push_back(fingerprint.clone());
        self.gpu_textures.insert(fingerprint, handle);
    }

    fn enqueue_decode(
        &mut self,
        ctx: &Context,
        fingerprint: &str,
        path: &Path,
        high_priority: bool,
    ) {
        if let Some(ts) = self.rejected_at.get(fingerprint) {
            if ts.elapsed() < REJECT_COOLDOWN {
                return;
            }
        }
        self.start_workers(ctx);
        let mut st = self.loader.state.lock();
        if st.in_flight.contains(fingerprint) {
            return;
        }
        if st.queued_keys.contains(fingerprint) {
            if high_priority {
                if let Some(pos) = st.queue.iter().position(|(k, _)| k == fingerprint) {
                    if let Some(pair) = st.queue.remove(pos) {
                        st.queue.push_front(pair);
                    }
                }
            }
            return;
        }
        while st.queue.len() >= 512 {
            if let Some((old_fp, _)) = st.queue.pop_back() {
                st.queued_keys.remove(&old_fp);
            }
        }
        st.queued_keys.insert(fingerprint.to_string());
        if high_priority {
            st.queue
                .push_front((fingerprint.to_string(), path.to_path_buf()));
        } else {
            st.queue
                .push_back((fingerprint.to_string(), path.to_path_buf()));
        }
        drop(st);
        self.loader.ready.notify_one();
    }

    pub(crate) fn hero_key(path: &Path) -> String {
        format!("{HERO_PREFIX}{}", path.display())
    }

    pub fn hero(&mut self, ctx: &Context, path: &PathBuf) -> Option<&TextureHandle> {
        let key = Self::hero_key(path);
        self.get_or_request(ctx, &key, Some(path))
    }

    pub fn get_or_request(
        &mut self,
        ctx: &Context,
        fingerprint: &str,
        disk_path: Option<&PathBuf>,
    ) -> Option<&TextureHandle> {
        self.pump_uploads(ctx);

        if self.gpu_textures.contains_key(fingerprint) {
            if let Some(pos) = self.access_order.iter().position(|k| k == fingerprint) {
                self.access_order.remove(pos);
            }
            self.access_order.push_back(fingerprint.to_string());
            return self.gpu_textures.get(fingerprint);
        }

        if let Some(p) = disk_path {
            self.enqueue_decode(ctx, fingerprint, p, true);
        }

        None
    }

    pub fn prefetch(&mut self, ctx: &Context, items: &[(&str, PathBuf)]) {
        for (fp, path) in items {
            if !self.gpu_textures.contains_key(*fp) {
                self.enqueue_decode(ctx, fp, path, false);
            }
        }
    }

    pub fn get(
        &mut self,
        fingerprint: &str,
        path: &std::path::Path,
        ctx: &Context,
    ) -> Option<&TextureHandle> {
        let pb = path.to_path_buf();
        self.get_or_request(ctx, fingerprint, Some(&pb))
    }

    pub fn pending_for(&self, key: &str) -> bool {
        let state = self.loader.state.lock();
        state.queued_keys.contains(key) || state.in_flight.contains(key)
    }

    pub(crate) fn pending(&self) -> bool {
        let state = self.loader.state.lock();
        !state.queue.is_empty() || !state.in_flight.is_empty()
    }

    pub fn loaded_gpu_count(&self) -> usize {
        self.gpu_textures.len()
    }

    pub fn estimated_vram_mb(&self) -> f32 {
        self.gpu_bytes as f32 / (1024.0 * 1024.0)
    }
}

fn decode_disk_thumbnail(path: &Path, hero: bool) -> Option<ColorImage> {
    let meta = std::fs::metadata(path).ok()?;
    let len = meta.len();
    if len == 6146 || len == 6479 || len == 14276 || len < 1200 {
        return None;
    }
    let img = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    // Keep the original on disk. Uploading one 4K texture per card can evict
    // the other visible cards before the next frame even starts.
    let original = path.file_name().is_some_and(|name| name.to_string_lossy().contains("-original-"));
    let img = if original && !hero && img.width().max(img.height()) > 640 {
        img.thumbnail(640, 640)
    } else {
        img
    };
    let rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    Some(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        &rgba.into_raw(),
    ))
}

impl Drop for LruTextureCache {
    fn drop(&mut self) {
        self.loader.state.lock().stopping = true;
        self.loader.ready.notify_all();
    }
}

impl Default for LruTextureCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn poster_ambience_preserves_dark_regional_colors() {
        let mut poster = egui::ColorImage::filled([2, 2], egui::Color32::BLACK);
        poster[(0, 0)] = egui::Color32::from_rgb(45, 12, 12);
        poster[(1, 0)] = egui::Color32::from_rgb(10, 20, 52);
        poster[(0, 1)] = egui::Color32::WHITE;
        let [left, right, pale, black] = super::AmbientPalette::sample(&poster).corners;
        assert!(left[0] > 120. && left[2] < 30.);
        assert!(right[2] > 120. && right[0] < 30.);
        assert_eq!(pale, [150.; 3]);
        assert_eq!(black, [0.; 3]);
    }

    use super::*;

    #[test]
    fn dropping_cache_releases_decoder_pool() {
        let mut cache = LruTextureCache::new();
        cache.start_workers(&Context::default());
        let loader = Arc::downgrade(&cache.loader);
        drop(cache);
        let deadline = Instant::now() + Duration::from_secs(2);
        while loader.strong_count() > 0 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            loader.strong_count(),
            0,
            "decoder workers retained the loader"
        );
    }
    #[test]
    fn original_art_has_distinct_card_and_hero_sizes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tv-123-original-scene.jpg");
        image::RgbImage::new(1280, 720).save(&path).unwrap();
        assert_eq!(decode_disk_thumbnail(&path, false).unwrap().size, [640, 360]);
        assert_eq!(decode_disk_thumbnail(&path, true).unwrap().size, [1280, 720]);
    }

    #[test]
    fn texture_budget_uses_actual_dimensions() {
        let mut cache = LruTextureCache::new();
        cache.byte_budget = 64;
        let ctx = Context::default();
        for key in ["first", "second"] {
            let image = ColorImage::filled([4, 4], egui::Color32::WHITE);
            let handle = ctx.load_texture(key, image, TextureOptions::LINEAR);
            cache.insert_texture(&ctx, key.to_owned(), handle);
        }
        assert_eq!(cache.gpu_bytes, 64);
        assert_eq!(cache.loaded_gpu_count(), 1);
        assert!(cache.gpu_textures.contains_key("second"));
    }

    #[test]
    fn test_lru_texture_cache_cap() {
        let mut cache = LruTextureCache::new();
        cache.max_textures = 3;

        let dummy_img = ColorImage::example();
        let ctx = Context::default();

        for i in 0..5 {
            let handle = ctx.load_texture(
                format!("t{}", i),
                dummy_img.clone(),
                TextureOptions::NEAREST,
            );
            cache.insert_texture(&ctx, format!("fp_{}", i), handle);
        }

        assert_eq!(
            cache.loaded_gpu_count(),
            3,
            "Must not exceed max_textures cap"
        );
        assert!(!cache.gpu_textures.contains_key("fp_0"));
        assert!(!cache.gpu_textures.contains_key("fp_1"));
        assert!(cache.gpu_textures.contains_key("fp_2"));
        assert!(cache.gpu_textures.contains_key("fp_3"));
        assert!(cache.gpu_textures.contains_key("fp_4"));
    }
}

fn is_blank_history_frame(image: &egui::ColorImage) -> bool {
    let mut min = [255u8; 3];
    let mut max = [0u8; 3];
    for pixel in image
        .pixels
        .iter()
        .step_by((image.pixels.len() / 512).max(1))
    {
        for (i, value) in [pixel.r(), pixel.g(), pixel.b()].into_iter().enumerate() {
            min[i] = min[i].min(value);
            max[i] = max[i].max(value);
        }
    }
    (0..3).all(|i| max[i].saturating_sub(min[i]) < 12)
}

#[cfg(test)]
mod history_thumbnail_tests {
    use super::*;
    #[test]
    fn blank_history_frames_are_rejected_but_real_images_are_kept() {
        let mut image = egui::ColorImage::filled([16, 16], egui::Color32::WHITE);
        assert!(is_blank_history_frame(&image));
        image.pixels[128] = egui::Color32::BLACK;
        assert!(!is_blank_history_frame(&image));
    }
}
