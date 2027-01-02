use super::*;
use crate::skins::vlc::{components, icons::draw_svg_icon, palette};

fn button(ui: &mut Ui, label: &str, width: f32, selected: bool) -> bool {
    let tk = palette(ui).tokens;
    let (r, resp) = ui.allocate_exact_size(vec2(width, 36.), Sense::click());
    if selected || resp.hovered() {
        ui.painter().rect_filled(
            r,
            5,
            if selected {
                tk.bg_accent_bright
            } else {
                tk.bg_a4
            },
        );
    }
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(14.),
        if selected { tk.accent_main } else { tk.fg_a1 },
    );
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

pub(super) fn render(
    ui: &mut Ui,
    s: &mut ShellState,
    t: &ShellTokens,
    cache: &mut LruTextureCache,
    action: &mut ShellAction,
) {
    let tk = palette(ui).tokens;
    let mut tokens = t.clone();
    tokens.field_fill = tk.bg_b2;
    tokens.field_border = tk.divider_dim;
    tokens.card_fill = tk.bg_a5;
    tokens.card_border = tk.divider_dim;
    tokens.divider = tk.divider_dim;
    tokens.hover_fill = tk.bg_a1;
    tokens.accent = tk.accent_main;
    tokens.accent_hover = tk.accent_bright;
    tokens.text_on_accent = tk.bg_b2;
    tokens.text_primary = tk.fg_2;
    tokens.text_secondary = tk.fg_a2;
    ui.painter().rect_filled(ui.max_rect(), 0, tk.bg_b1);
    let pad = if ui.available_width() >= 700. { 32 } else { 12 };
    Frame::new()
        .inner_margin(egui::Margin::symmetric(pad, 9))
        .show(ui, |ui| {
            let width = ui.available_width();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(2., 4.);
                let (r, back) = ui.allocate_exact_size(vec2(105., 36.), Sense::click());
                draw_svg_icon(
                    ui.painter(),
                    r.left_center() + vec2(10., 0.),
                    20.,
                    tk.fg_a1,
                    "arrow-left",
                );
                ui.painter().text(
                    r.left_center() + vec2(30., 0.),
                    Align2::LEFT_CENTER,
                    crate::tr("Network"),
                    FontId::proportional(16.),
                    tk.fg_a1,
                );
                if back.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    *action = ShellAction::SelectNav(crate::shell_state::NavItem::Home);
                }
                ui.add_space((width - 505.).max(0.));
                for (id, label, width) in [
                    (0, "Sources", 88.),
                    (1, "Your server", 112.),
                    (3, "Sync Play", 100.),
                    (2, "Quality", 88.),
                ] {
                    if button(ui, label, width, s.network_active_section == id) {
                        s.network_active_section = id;
                    }
                }
            });
        });
    ui.painter().hline(
        ui.max_rect().x_range(),
        ui.cursor().top(),
        Stroke::new(1., tk.divider_dim),
    );
    let active = s.network_active_section;
    crate::ui_helpers::slim_vscroll(
        ui,
        ("vlc_net", active, s.network_browsing_server_id.is_some()),
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            Frame::new()
                .inner_margin(egui::Margin::symmetric(pad, 20))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section(ui, s, &tokens, cache, action, active);
                });
            ui.add_space(24.);
        },
    );
}
pub(super) fn sources(
    ui: &mut Ui,
    s: &mut ShellState,
    t: &ShellTokens,
    action: &mut ShellAction,
    discovery: impl Fn(&mut Ui, &mut ShellState, &mut ShellAction),
    status: impl Fn(&mut Ui, &mut ShellState, &mut ShellAction),
) {
    let width = ui.available_width();
    let gap = (width * 0.052).min(56.);
    let form_width = (width * 0.39).clamp(320., 420.).min(width);
    let left = |ui: &mut Ui, s: &mut ShellState, action: &mut ShellAction| {
        let line = |ui: &mut Ui, title: &str, sub: &str, label: &str| {
            let tk = palette(ui).tokens;
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.), Sense::hover());
            let icon = match title {
                "Nearby devices" => "tv",
                "Saved servers" => "streaming",
                _ => "folder",
            };
            draw_svg_icon(
                ui.painter(),
                r.left_center() + vec2(20., 0.),
                20.,
                tk.fg_a1,
                icon,
            );
            let right = if label.is_empty() {
                r.right()
            } else {
                r.right() - 96.
            };
            let text_rect = Rect::from_min_max(r.min + vec2(42., 0.), pos2(right, r.bottom()));
            let mut text =
                ui.new_child(egui::UiBuilder::new().max_rect(text_rect.shrink2(vec2(0., 12.))));
            text.spacing_mut().item_spacing.y = 2.;
            text.add(egui::Label::new(RichText::new(title).size(14.).color(tk.fg_2)).truncate());
            text.add(egui::Label::new(RichText::new(sub).size(12.).color(tk.fg_a3)).truncate());
            ui.painter()
                .hline(r.x_range(), r.bottom(), Stroke::new(1., tk.divider_dim));
            if label.is_empty() {
                return false;
            }
            let mut controls = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
                r.right_center() - vec2(92., 16.),
                vec2(92., 32.),
            )));
            let glyph = match label {
                "Browse" => "folder",
                "Mount" => "add",
                _ => "refresh",
            };
            components::button(&mut controls, &tk, 92., Some(glyph), label, true).clicked()
        };
        if s.discovered_valor_peers.is_empty() {
            let busy = s.network_scanning_lan;
            if line(
                ui,
                "Nearby devices",
                if busy {
                    "Looking for nearby servers…"
                } else {
                    "None found. Turn on sharing on the other device."
                },
                if busy { "Scanning" } else { "Scan" },
            ) && !busy
            {
                request_lan_scan(s);
                *action = ShellAction::DiscoverValorPeers;
            }
        } else {
            discovery(ui, s, action);
        }
        if s.settings.media_servers.is_empty() {
            line(
                ui,
                "Saved servers",
                &format!(
                    "No servers connected, {} cached items",
                    s.all_remote_items.len()
                ),
                "",
            );
        } else {
            cards::servers(ui, s, t, action).end(ui);
        }
        if line(ui, "Remote folders", "SMB, SFTP, FTP or WebDAV", "Browse") {
            *action = ShellAction::AddFolderPicker;
        }
        let id = ui.scope_id().with("mount_form");
        let mut open = ui
            .data(|d| d.get_temp::<bool>(id))
            .unwrap_or(!s.mount_sources.is_empty());
        let driver = if cfg!(windows) {
            "WinFsp"
        } else if cfg!(target_os = "macos") {
            "macFUSE"
        } else {
            "FUSE"
        };
        if line(
            ui,
            "Mount a remote folder",
            &format!("Read-only with {driver}, for example HomeNAS:Movies"),
            if open { "Hide" } else { "Mount" },
        ) {
            open = !open;
            ui.data_mut(|d| d.insert_temp(id, open));
        }
        if open {
            network_folders(ui, s, t, action);
        }
    };
    let right = |ui: &mut Ui, s: &mut ShellState, action: &mut ShellAction| {
        ui.label(
            RichText::new(if s.server_edit_id.is_some() {
                "Edit server"
            } else {
                "Connect a server"
            })
            .strong()
            .size(16.)
            .color(t.text_primary),
        );
        ui.add_space(16.);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(2., 8.);
            for (key, label, width) in [
                ("valor", "Valor Peer", 104.),
                ("jellyfin", "Jellyfin", 90.),
                ("plex", "Plex", 66.),
            ] {
                if button(ui, label, width, s.server_form_kind == key) && s.server_form_kind != key
                {
                    s.reset_server_form();
                    s.server_form_kind = key.into();
                }
            }
        });
        let field = |ui: &mut Ui, label: &str, value: &mut String, hint: &str, password: bool| {
            ui.add_space(16.);
            ui.label(RichText::new(label).size(13.).color(t.text_secondary));
            ui.add_space(6.);
            styled_input(
                ui,
                value,
                hint,
                ui.available_width() - 2.,
                password,
                t,
                false,
            );
        };
        let hint = match s.server_form_kind.as_str() {
            "jellyfin" => "http://192.168.1.50:8096",
            "plex" => "http://192.168.1.50:32400",
            _ => "http://192.168.1.50:9472",
        };
        field(ui, "Server URL", &mut s.server_form_url, hint, false);
        if s.server_form_kind == "plex" {
            field(
                ui,
                "X-Plex-Token",
                &mut s.server_form_token,
                "Paste Plex token",
                true,
            );
        } else {
            field(
                ui,
                "Username",
                &mut s.server_form_user,
                if s.server_form_kind == "jellyfin" {
                    "Required"
                } else {
                    "Optional"
                },
                false,
            );
            field(ui, "Password", &mut s.server_form_pass, "Optional", true);
        }
        if s.server_edit_id.is_some() {
            field(
                ui,
                "Display name",
                &mut s.server_form_name,
                "Optional",
                false,
            );
        }
        ui.add_space(16.);
        ui.horizontal_wrapped(|ui| {
            let busy = s.network_connecting_server;
            let label = if busy {
                "Connecting…"
            } else if s.server_edit_id.is_some() {
                "Save & sync"
            } else {
                "Connect"
            };
            let width = if s.server_edit_id.is_some() {
                160.
            } else {
                ui.available_width()
            };
            let (rect, response) = ui.allocate_exact_size(vec2(width, 34.), Sense::click());
            ui.painter().rect_filled(
                rect,
                5,
                if response.hovered() {
                    t.accent_hover
                } else {
                    t.accent
                },
            );
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(14.),
                t.text_on_accent,
            );
            if response.on_hover_cursor(CursorIcon::PointingHand).clicked() && !busy {
                submit_server(s, action);
            }
            if s.server_edit_id.is_some() && !busy && button(ui, "Cancel", 94., false) {
                s.reset_server_form();
            }
        });
        status(ui, s, action);
    };
    if width >= 720. {
        ui.spacing_mut().item_spacing.x = gap;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(width - gap - form_width);
                left(ui, s, action);
            });
            ui.vertical(|ui| {
                ui.set_width(form_width);
                right(ui, s, action);
            });
        });
    } else {
        left(ui, s, action);
        ui.add_space(24.);
        right(ui, s, action);
    }
}
