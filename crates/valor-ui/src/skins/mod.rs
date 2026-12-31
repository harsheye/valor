pub mod cinema;
pub mod tissuepaper;
pub mod vlc;

use crate::player_controller::PlayerController;
use egui::Ui;
use parking_lot::RwLock;
use std::collections::BTreeMap;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, OnceLock};

fn fmt_time(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "0:00".to_string();
    }
    let total = secs as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub trait PlayerSkin: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;

    fn mount(&self, _ctx: &egui::Context) {}

    fn render(&self, container: &mut Ui, controller: &mut PlayerController<'_>);

    fn unmount(&self, _ctx: &egui::Context) {}
}

#[derive(Clone)]
pub struct SkinEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub skin: Arc<dyn PlayerSkin>,
}

static REGISTRY: OnceLock<RwLock<BTreeMap<&'static str, SkinEntry>>> = OnceLock::new();

fn registry() -> &'static RwLock<BTreeMap<&'static str, SkinEntry>> {
    REGISTRY.get_or_init(|| {
        let mut map = BTreeMap::new();
        let default_skin: Arc<dyn PlayerSkin> = Arc::new(DefaultSkin);
        map.insert(
            default_skin.id(),
            SkinEntry {
                id: default_skin.id(),
                name: default_skin.name(),
                skin: default_skin,
            },
        );
        let cinema_skin: Arc<dyn PlayerSkin> = Arc::new(cinema::CinemaSkin);
        map.insert(
            cinema_skin.id(),
            SkinEntry {
                id: cinema_skin.id(),
                name: cinema_skin.name(),
                skin: cinema_skin,
            },
        );
        let vlc_skin: Arc<dyn PlayerSkin> = Arc::new(vlc::VlcSkin);
        map.insert(
            vlc_skin.id(),
            SkinEntry {
                id: vlc_skin.id(),
                name: vlc_skin.name(),
                skin: vlc_skin,
            },
        );
        let tissuepaper_skin: Arc<dyn PlayerSkin> = Arc::new(tissuepaper::TissuepaperSkin);
        map.insert(
            tissuepaper_skin.id(),
            SkinEntry {
                id: tissuepaper_skin.id(),
                name: tissuepaper_skin.name(),
                skin: tissuepaper_skin,
            },
        );
        RwLock::new(map)
    })
}

pub fn register_skin(skin: Arc<dyn PlayerSkin>) {
    let id = skin.id();
    let name = skin.name();
    registry().write().insert(id, SkinEntry { id, name, skin });
}

pub fn get_skin(id: &str) -> Option<Arc<dyn PlayerSkin>> {
    registry().read().get(id).map(|e| Arc::clone(&e.skin))
}

pub fn list_skins() -> Vec<(&'static str, &'static str)> {
    registry()
        .read()
        .values()
        .map(|e| (e.id, e.name))
        .collect()
}

pub struct SkinHost;

impl SkinHost {
    pub fn render(
        ui: &mut Ui,
        requested_skin_id: &str,
        controller: &mut PlayerController<'_>,
    ) {
        let target_id = if get_skin(requested_skin_id).is_some() {
            requested_skin_id
        } else {
            "default"
        };

        let prev_id = controller.ui_state().mounted_skin_id.clone();
        if prev_id != target_id {
            if !prev_id.is_empty() {
                if let Some(old_skin) = get_skin(&prev_id) {
                    old_skin.unmount(ui.ctx());
                }
            }
            if let Some(new_skin) = get_skin(target_id) {
                new_skin.mount(ui.ctx());
            }
            controller.ui_state_mut().mounted_skin_id = target_id.to_string();
        }

        let skin = get_skin(target_id).unwrap_or_else(|| Arc::new(DefaultSkin));
        let res = std::panic::catch_unwind(AssertUnwindSafe(|| {
            skin.render(ui, controller);
        }));

        if res.is_err() && target_id != "default" {
            tracing::error!("Player skin '{target_id}' panicked; falling back to default skin");
            skin.unmount(ui.ctx());
            let fallback = get_skin("default").unwrap_or_else(|| Arc::new(DefaultSkin));
            fallback.mount(ui.ctx());
            controller.ui_state_mut().mounted_skin_id = "default".to_string();
            fallback.render(ui, controller);
        }
    }
}

pub struct DefaultSkin;

impl PlayerSkin for DefaultSkin {
    fn id(&self) -> &'static str {
        "default"
    }

    fn name(&self) -> &'static str {
        "Default"
    }

    fn render(&self, container: &mut Ui, controller: &mut PlayerController<'_>) {
        let video_shape = controller.take_video_shape();
        let error = controller.error().map(str::to_string);

        let mut pending_cmds = Vec::new();
        let action = {
            let (snapshot, tokens, ui_state) = controller.split_for_legacy();
            let mut sender = |cmd| pending_cmds.push(cmd);
            crate::cnx_player::show_cnx_player(
                container,
                snapshot,
                tokens,
                video_shape,
                ui_state,
                error.as_deref(),
                &mut sender,
            )
        };
        for cmd in pending_cmds {
            controller.raw_command(cmd);
        }
        *controller.action_mut() = action;
    }
}
