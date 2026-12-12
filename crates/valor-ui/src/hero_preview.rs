//! Home hero bridge: lets `valor-ui` hand a paint callback to the
//! `valor-app` layer, which owns the actual libmpv preview instance.
//!
//! The shell (in `valor-ui`) only knows *what* the hero should show
//! (rect + file + resume position). The app layer supplies a
//! [`HeroPreviewSource`] that knows *how* to render live mpv frames
//! into that rect via the main egui_glow context. When no source is
//! supplied (tests, previews), the hero falls back to a static
//! backdrop/poster texture.

use egui::{Rect, Shape};
use std::path::PathBuf;

/// One frame's worth of hero-preview intent, produced by the shell
/// and consumed by the app layer each frame.
#[derive(Debug, Clone)]
pub struct HeroPreviewRequest {
    pub path: PathBuf,
    pub start_secs: f64,
    pub rect: Rect,
    pub playing: bool,
}

/// Implemented by `valor-app` (which owns `HeroPreviewService`).
/// The shell calls `take_shape` with the hero rect; the app returns
/// a glow paint callback shape rendering the muted preview into it,
/// or `None` if the preview has not produced a frame yet (the shell
/// then paints the poster underneath).
pub trait HeroPreviewSource {
    fn take_shape(&mut self, rect: Rect) -> Option<Shape>;
    fn request(&self) -> &HeroPreviewRequestHolder;
}

/// Interior holder so the shell can read the last request without
/// owning the service. Kept deliberately tiny.
#[derive(Debug, Clone, Default)]
pub struct HeroPreviewRequestHolder {
    pub request: Option<HeroPreviewRequest>,
}
