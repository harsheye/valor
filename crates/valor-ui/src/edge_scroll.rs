use super::{NavItem, ShellAction, ShellState};
use crate::shell_state::LibrarySubView;
use egui::{vec2, Align2, Color32, Context, FontId, Id, Rect, Ui};

const PAGES: [(&str, &str); 4] = [
    ("home", "Home"),
    ("computer", "This PC"),
    ("nav.library", "Library"),
    ("globe", "Network"),
];

pub(super) fn select(ctx: &Context, state: &mut ShellState, icon: &str) -> ShellAction {
    let devices = icon == "computer";
    ctx.data_mut(|d| d.insert_temp(Id::new("valor_this_pc_main_view"), devices));
    state.selected_folder = None;
    state.selected_series = None;
    state.selected_series_season = None;
    state.library_subview = if devices {
        LibrarySubView::Folders
    } else {
        LibrarySubView::Category
    };
    state.selected_nav = match icon {
        "home" => NavItem::Home,
        "globe" => NavItem::Servers,
        _ => NavItem::Library,
    };
    if devices {
        ShellAction::None
    } else {
        ShellAction::SelectNav(state.selected_nav)
    }
}

#[derive(Default, Clone)]
struct Pull {
    distance: f32,
    last: f64,
    locked: bool,
    page: usize,
}

// Six deliberate wheel steps. Limit the rate as well as the distance so a
// high-resolution trackpad burst cannot cross the boundary in one frame.
const STEP: f32 = 75.;
const LIMIT: f32 = 6. * STEP;
const TIMEOUT: f64 = 0.75;

fn edge_delta(i: &egui::InputState) -> f32 {
    let remaining = i.smooth_scroll_delta().y;
    let mut raw = 0.;
    for event in &i.events {
        if let egui::Event::MouseWheel { unit, delta, .. } = event {
            if delta.y.abs() > delta.x.abs() {
                raw += match unit {
                    egui::MouseWheelUnit::Line => delta.y * STEP,
                    egui::MouseWheelUnit::Point => delta.y,
                    egui::MouseWheelUnit::Page => delta.y.signum() * STEP,
                };
            }
        }
    }
    // Use smoothed input only to tell whether the page consumed the wheel.
    if raw * remaining > 0. {
        raw
    } else {
        0.
    }
}

impl Pull {
    fn advance(&mut self, page: usize, now: f64, delta: f32) -> Option<usize> {
        let idle = now - self.last;
        if idle > 0.5 {
            self.locked = false;
        }
        if idle > TIMEOUT || self.page != page || delta * self.distance < 0. {
            self.distance = 0.;
        }
        self.page = page;
        if delta != 0. {
            self.last = now;
            if !self.locked {
                let budget = if self.distance == 0. {
                    STEP
                } else {
                    STEP * (idle as f32 / 0.09).clamp(0., 1.)
                };
                self.distance += delta.clamp(-budget, budget);
            }
        }
        let target = if self.distance > 0. {
            page.checked_sub(1)
        } else {
            Some(page + 1)
        };
        if target.is_none_or(|n| n >= PAGES.len()) {
            self.distance = 0.;
        }
        if self.distance.abs() >= LIMIT {
            self.locked = true;
            self.distance = 0.;
            return target;
        }
        None
    }
}

pub(super) fn update(ui: &Ui, rect: Rect, state: &mut ShellState, pc: bool) -> ShellAction {
    let ctx = ui.ctx();
    let id = Id::new("netflix_edge_pull");
    let page = match state.selected_nav {
        NavItem::Home => 0,
        NavItem::Library if pc => 1,
        NavItem::Library => 2,
        NavItem::Servers => 3,
        _ => return ShellAction::None,
    };
    // ScrollArea consumes vertical movement until it reaches its boundary.
    let (now, delta, inside) = ctx.input(|i| {
        (
            i.time,
            edge_delta(i),
            i.pointer.hover_pos().is_some_and(|p| rect.contains(p)) && i.modifiers.is_none(),
        )
    });
    let media_detail = state.selected_nav == NavItem::Library
        && (state.selected_series.is_some()
            || ctx.data(|d| d.get_temp::<String>(Id::new("library_movie")).is_some()));
    if media_detail
        || !inside
        || state.settings_modal_open
        || state.cast_modal_open
        || state.scan_modal_open
        || state.theme_modal_open
        || state.search_focused
        || state.active_popup.is_some()
        || egui::Popup::is_any_open(ctx)
    {
        ctx.data_mut(|d| d.remove::<Pull>(id));
        return ShellAction::None;
    }
    let mut pull = ctx.data(|d| d.get_temp::<Pull>(id)).unwrap_or_default();
    let destination = pull.advance(page, now, delta);
    let distance = pull.distance;
    ctx.data_mut(|d| d.insert_temp(id, pull));
    if let Some(next) = destination {
        ctx.request_repaint();
        return select(ctx, state, PAGES[next].0);
    }
    if distance != 0. {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(TIMEOUT + 0.01));
        let up = distance > 0.;
        let next = if up { page - 1 } else { page + 1 };
        let center = egui::pos2(
            rect.center().x,
            if up {
                rect.top() + 38.
            } else {
                rect.bottom() - 38.
            },
        );
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, id));
        painter.rect_filled(
            Rect::from_center_size(center, vec2(192., 48.)),
            24,
            Color32::from_black_alpha(234),
        );
        let arrow = if up { "?" } else { "?" };
        painter.text(
            center - vec2(0., 5.),
            Align2::CENTER_CENTER,
            format!("{arrow}  Scroll to {}", PAGES[next].1),
            FontId::proportional(14.),
            Color32::WHITE,
        );
        let track = Rect::from_center_size(center + vec2(0., 11.), vec2(144., 4.));
        painter.rect_filled(track, 2, Color32::from_gray(70));
        painter.rect_filled(
            Rect::from_min_size(track.min, vec2(track.width() * distance.abs() / LIMIT, 4.)),
            2,
            Color32::from_rgb(232, 20, 32),
        );
    }
    ShellAction::None
}

#[test]
fn edge_navigation() {
    let mut pull = Pull::default();
    assert_eq!(pull.advance(0, 1., LIMIT), None);
    assert_eq!(pull.distance, 0.);
    for i in 0..5 {
        assert_eq!(pull.advance(0, 2. + i as f64 * 0.1, -LIMIT), None);
    }
    assert_eq!(pull.advance(0, 2.5, -STEP), Some(1));
    assert_eq!(pull.advance(1, 2.6, -LIMIT), None);
    assert_eq!(pull.distance, 0.);
    for i in 0..6 {
        let result = pull.advance(1, 4. + i as f64 * 0.1, STEP);
        assert_eq!(result, (i == 5).then_some(0));
    }
    assert_eq!(pull.advance(3, 6., -LIMIT), None);
    assert_eq!(pull.distance, 0.);
}

#[test]
fn edge_flick_reversal_and_pause_do_not_switch_pages() {
    let mut pull = Pull::default();
    for i in 0..30 {
        assert_eq!(pull.advance(2, 1. + i as f64 * 0.01, -LIMIT), None);
    }
    assert_eq!(pull.advance(2, 1.31, STEP), None);
    assert_eq!(pull.distance, STEP);
    assert_eq!(pull.advance(2, 2.2, 0.), None);
    assert_eq!(pull.distance, 0.);
}
