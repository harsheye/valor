use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use parking_lot::{Condvar, Mutex};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const MAX_GPU_TEXTURES: usize = 512;
const WORKER_THREADS: usize = 3;
const REJECT_COOLDOWN: Duration = Duration::from_secs(4);
const UPLOAD_BUDGET: Duration = Duration::from_millis(3);

struct DecodedImage {
    fingerprint: String,
    image: Option<ColorImage>,
}

struct QueueState {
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
    rejected_at: HashMap<String, Instant>,
    max_textures: usize,
    last_pump_pass: u64,
}

impl LruTextureCache {
    pub fn new() -> Self {
        let (result_tx, result_rx) = channel::<DecodedImage>();
        let loader = Arc::new(SharedLoader {
            state: Mutex::new(QueueState {
                queue: VecDeque::new(),
                queued_keys: HashSet::new(),
                in_flight: HashSet::new(),
            }),
            ready: Condvar::new(),
        });

        for idx in 0..WORKER_THREADS {
            let shared = Arc::clone(&loader);
            let tx = result_tx.clone();
            thread::Builder::new()
                .name(format!("valor-thumb-decoder-{idx}"))
                .spawn(move || loop {
                    let item = {
                        let mut st = shared.state.lock();
                        loop {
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
                    let decoded = decode_disk_thumbnail(&path).filter(|image| {
                        !fp.starts_with("history-thumb:") || !is_blank_history_frame(image)
                    });
                    {
                        let mut st = shared.state.lock();
                        st.in_flight.remove(&fp);
                    }
                    let _ = tx.send(DecodedImage {
                        fingerprint: fp,
                        image: decoded,
                    });
                })
                .expect("Failed to spawn thumbnail decoder thread");
        }

        Self {
            gpu_textures: HashMap::new(),
            access_order: VecDeque::new(),
            loader,
            result_rx,
            rejected_at: HashMap::new(),
            max_textures: MAX_GPU_TEXTURES,
            last_pump_pass: u64::MAX,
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
            match decoded.image {
                Some(img) => {
                    self.rejected_at.remove(&decoded.fingerprint);
                    let mut sum = [0u32; 3];
                    let mut count = 0;
                    for pixel in img.pixels.iter().step_by((img.pixels.len()/256).max(1)) {
                        for (s, v) in sum.iter_mut().zip(pixel.to_array()) { *s += v as u32; }
                        count += 1;
                    }
                    let rgb = sum.map(|s| (s/count.max(1)) as u8);
                    let handle = ctx.load_texture(
                        format!("thumb_{}", decoded.fingerprint),
                        img,
                        TextureOptions::LINEAR,
                    );
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new(("ambient",handle.id())),rgb));
                    self.insert_texture(decoded.fingerprint, handle);
                    pumped = true;
                }
                None => {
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
            // 8ms here meant texture uploads could re-enter the frame loop
            // almost immediately, starving input handling. 16ms aligns with
            // vsync and still drains the queue promptly.
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn insert_texture(&mut self, fingerprint: String, handle: TextureHandle) {
        if self.gpu_textures.contains_key(&fingerprint) {
            if let Some(pos) = self.access_order.iter().position(|k| k == &fingerprint) {
                self.access_order.remove(pos);
            }
            self.access_order.push_back(fingerprint.clone());
            self.gpu_textures.insert(fingerprint, handle);
            return;
        }
        if self.gpu_textures.len() >= self.max_textures {
            if let Some(oldest_fp) = self.access_order.pop_front() {
                self.gpu_textures.remove(&oldest_fp);
            }
        }
        self.access_order.push_back(fingerprint.clone());
        self.gpu_textures.insert(fingerprint, handle);
    }

    fn enqueue_decode(&mut self, ctx: &Context, fingerprint: &str, path: &Path, high_priority: bool) {
        if let Some(ts) = self.rejected_at.get(fingerprint) {
            if ts.elapsed() < REJECT_COOLDOWN {
                return;
            }
        }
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
            st.queue.push_front((fingerprint.to_string(), path.to_path_buf()));
        } else {
            st.queue.push_back((fingerprint.to_string(), path.to_path_buf()));
        }
        drop(st);
        self.loader.ready.notify_one();
        ctx.request_repaint_after(Duration::from_millis(32));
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

    pub fn loaded_gpu_count(&self) -> usize {
        self.gpu_textures.len()
    }

    pub fn estimated_vram_mb(&self) -> f32 {
        (self.gpu_textures.len() as f32 * 320.0 * 180.0 * 4.0) / (1024.0 * 1024.0)
    }
}

fn decode_disk_thumbnail(path: &std::path::Path) -> Option<ColorImage> {
    let meta = std::fs::metadata(path).ok()?;
    let len = meta.len();
    if len == 6146 || len == 6479 || len == 14276 || len < 1200 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        &rgba.into_raw(),
    ))
}

impl Default for LruTextureCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            cache.insert_texture(format!("fp_{}", i), handle);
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

// Reject nearly uniform opening frames only for History thumbnails. Artwork and
// thumbnails used by other pages retain their existing loading behavior.
fn is_blank_history_frame(image: &egui::ColorImage) -> bool {
    let mut min = [255u8; 3];
    let mut max = [0u8; 3];
    for pixel in image.pixels.iter().step_by((image.pixels.len() / 512).max(1)) {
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
