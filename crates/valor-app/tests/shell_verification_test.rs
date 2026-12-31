use egui::{vec2, Pos2, Rect};
use std::path::PathBuf;
use valor_ui::icons::IconRegistry;
use valor_ui::shell::{ShellAction, ShellRenderer};
use valor_ui::shell_state::ShellState;
use valor_ui::shell_tokens::{dimensions, radii, spacing, typography, ShellTokens};

#[test]
fn shell_controls_fit_the_title_bar_and_navigation() {
    use dimensions::*;
    const { assert!(WINDOW_BUTTON_WIDTH * 3.0 + SEARCH_MIN_WIDTH < MIN_WINDOW_WIDTH); }
    const { assert!(SEARCH_HEIGHT <= TITLEBAR_HEIGHT); }
    assert_eq!(WINDOW_BUTTON_HEIGHT, TITLEBAR_HEIGHT);
    const { assert!(NAV_WIDTH_COLLAPSED < NAV_WIDTH_MIN); }
    assert!((NAV_WIDTH_MIN..=NAV_WIDTH_MAX).contains(&NAV_WIDTH_DEFAULT));
    const { assert!(HAMBURGER_SIZE <= NAV_WIDTH_COLLAPSED); }
    const { assert!(ACCENT_PILL_HEIGHT <= NAV_ROW_HEIGHT); }
    const { assert!(TREE_INDENT_PER_LEVEL + ICON_SIZE_TREE < NAV_WIDTH_MIN); }
    const { assert!(radii::CONTROLS * 2 <= TOOLBAR_BUTTON_SIZE as u8); }
    const { assert!(radii::PANELS >= radii::CONTROLS); }
    assert_eq!(radii::PILL * 2, ACCENT_PILL_HEIGHT as u8);
}

#[test]
fn test_shell_spacing_scale_adherence() {
    let scale = spacing::SCALE;
    assert_eq!(scale, [4.0, 8.0, 12.0, 16.0, 24.0, 32.0]);
    assert!(scale.contains(&spacing::CONTENT_PADDING_X));
    assert!(scale.contains(&spacing::CONTENT_PADDING_Y));
    assert!(scale.contains(&spacing::SECTION_GAP));
    assert!(scale.contains(&spacing::TOOLBAR_GAP));
    assert!(scale.contains(&dimensions::TREE_INDENT_PER_LEVEL));
}

#[test]
fn test_shell_typography_minimum_size() {
    let text_sizes = [
        typography::PAGE_TITLE,
        typography::DATE_HEADING,
        typography::BODY,
        typography::NAV_ITEM,
        typography::TITLEBAR_APP_NAME,
        typography::SUMMARY_TEXT,
        typography::SECONDARY,
        typography::SECTION_LABEL,
    ];

    for size in text_sizes {
        assert!(size >= 12.0, "Typography size {} must be >= 12.0px", size);
    }
}

#[test]
fn test_shell_surface_lightness_steps() {
    let tokens = ShellTokens::default();
    let l_bg = ShellTokens::lightness_hsl(tokens.window_bg);
    let l_nav = ShellTokens::lightness_hsl(tokens.nav_surface);
    let l_content = ShellTokens::lightness_hsl(tokens.content_surface);

    assert!(
        (l_bg - 6.27).abs() < 1.0,
        "Window bg lightness ~6.3%: got {:.2}%",
        l_bg
    );
    assert!(
        (l_nav - 6.27).abs() < 1.0,
        "Nav surface lightness ~6.3%: got {:.2}%",
        l_nav
    );
    assert!(
        (l_content - 11.76).abs() < 1.0,
        "Content surface lightness ~11.8%: got {:.2}%",
        l_content
    );

    assert!(
        l_content > l_bg,
        "Content surface must be lighter than background: l_content={:.2}, l_bg={:.2}",
        l_content,
        l_bg
    );
}

#[test]
fn test_shell_wcag_contrast_ratios() {
    let tokens = ShellTokens::default();

    let cr_primary = ShellTokens::contrast_ratio(tokens.text_primary, tokens.content_surface);
    assert!(
        cr_primary >= 7.0,
        "Primary text contrast on content must be >= 7.0 (AAA): got {:.2}",
        cr_primary
    );

    let cr_primary_nav = ShellTokens::contrast_ratio(tokens.text_primary, tokens.nav_surface);
    assert!(
        cr_primary_nav >= 7.0,
        "Primary text contrast on nav must be >= 7.0 (AAA): got {:.2}",
        cr_primary_nav
    );

    let cr_sec = ShellTokens::contrast_ratio(tokens.text_secondary, tokens.content_surface);
    assert!(
        cr_sec >= 4.5,
        "Secondary text contrast on content must be >= 4.5 (AA): got {:.2}",
        cr_sec
    );

    let cr_accent = ShellTokens::contrast_ratio(tokens.accent, tokens.content_surface);
    assert!(
        cr_accent >= 3.0,
        "Accent contrast must be >= 3.0: got {:.2}",
        cr_accent
    );

    assert_eq!(
        tokens.close_hover,
        egui::Color32::from_rgb(0xC4, 0x2B, 0x1C)
    );
}

#[test]
fn test_shell_state_nav_clamp() {
    let mut state = ShellState::new();
    assert_eq!(state.nav_width, dimensions::NAV_WIDTH_DEFAULT);

    state.clamp_nav_width(100.0);
    assert_eq!(state.nav_width, dimensions::NAV_WIDTH_MIN);

    state.clamp_nav_width(500.0);
    assert_eq!(state.nav_width, dimensions::NAV_WIDTH_MAX);

    state.clamp_nav_width(300.0);
    assert_eq!(state.nav_width, 300.0);
}

#[test]
fn test_shell_state_collapse_toggle() {
    let mut state = ShellState::new();
    let initial = state.is_nav_collapsed;

    state.toggle_nav_collapsed();
    assert_eq!(state.is_nav_collapsed, !initial);

    state.toggle_nav_collapsed();
    assert_eq!(state.is_nav_collapsed, initial);
}

#[test]
fn test_shell_state_this_pc_folders() {
    let mut state = ShellState::new();
    assert!(state.this_pc_expanded);
    assert!(state.root_folders.is_empty());

    let p1 = PathBuf::from("C:/Media/Movies");
    let p2 = PathBuf::from("C:/Media/TV Shows");

    state.add_folder(p1.clone());
    assert_eq!(state.root_folders.len(), 1);
    assert_eq!(state.root_folders[0].name, "Movies");

    state.add_folder(p2);
    assert_eq!(state.root_folders.len(), 2);

    state.add_folder(p1.clone());
    assert_eq!(state.root_folders.len(), 2);

    state.selected_folder = Some(p1.clone());
    state.remove_folder(&p1);
    assert_eq!(state.root_folders.len(), 1);
    assert!(
        state.selected_folder.is_none(),
        "Removing selected folder clears selection"
    );
}

#[test]
fn test_shell_state_popups_mutual_exclusion() {
    let mut state = ShellState::new();
    assert!(state.active_popup.is_none());

    state.toggle_popup(valor_ui::shell_state::ActivePopupMenu::Sort);
    assert_eq!(
        state.active_popup,
        Some(valor_ui::shell_state::ActivePopupMenu::Sort)
    );

    state.toggle_popup(valor_ui::shell_state::ActivePopupMenu::Filter);
    assert_eq!(
        state.active_popup,
        Some(valor_ui::shell_state::ActivePopupMenu::Filter)
    );

    state.close_popup();
    assert!(state.active_popup.is_none());
}

#[test]
fn titlebar_and_history_labels_are_visible_and_separate_at_each_scale() {
    let tokens = ShellTokens::default();
    let icons = IconRegistry::new();
    let renderer = ShellRenderer::new(&tokens, &icons);

    for (w, h, scale) in [
        (1280.0, 720.0, 1.0),
        (1920.0, 1080.0, 1.25),
        (2560.0, 1440.0, 1.5),
    ] {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        state.selected_nav = valor_ui::shell_state::NavItem::History;
        state.is_nav_collapsed = false;
        state.settings.skin_id = "amber-dark".into();

        let mut raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w / scale, h / scale))),
            ..Default::default()
        };
        raw_input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(scale);

        let mut output = ctx.run_ui(raw_input, |ui| {
            let action = renderer.show(ui, &mut state, 1547, 12205);
            assert_eq!(action, ShellAction::None);
        });

        output.textures_delta.clear();
        let titlebar =
            Rect::from_min_size(Pos2::ZERO, vec2(w / scale, dimensions::TITLEBAR_HEIGHT));
        let label = |name: &str, region: Rect| {
            output
                .shapes
                .iter()
                .find_map(|shape| {
                    let egui::Shape::Text(text) = &shape.shape else {
                        return None;
                    };
                    let bounds = Rect::from_min_size(text.pos, text.galley.size());
                    (text.galley.text() == name
                        && region.intersect(shape.clip_rect).contains_rect(bounds))
                    .then_some(bounds)
                })
                .unwrap_or_else(|| panic!("missing or clipped {name} at scale {scale}"))
        };
        let file = label("File", titlebar);
        assert!(file.right() < titlebar.right() - dimensions::WINDOW_BUTTON_WIDTH * 3.);
        // History appears in the navigation/content area below the title bar.
        let body = Rect::from_min_max(titlebar.left_bottom(), Pos2::new(w / scale, h / scale));
        let history = label("History", body);
        assert!(file.bottom() < history.top());
    }
}
