//! Shared OpenRig dark theme palette and egui visual styling.

use eframe::egui::{self, Color32, CornerRadius, Stroke, Visuals};

pub const BG: Color32 = Color32::from_rgb(0x12, 0x14, 0x18);
pub const PANEL: Color32 = Color32::from_rgb(0x1a, 0x1d, 0x23);
pub const CARD: Color32 = Color32::from_rgb(0x22, 0x26, 0x2e);
pub const CARD_HOVER: Color32 = Color32::from_rgb(0x2a, 0x2f, 0x39);
pub const LINE: Color32 = Color32::from_rgb(0x33, 0x38, 0x43);
pub const TEXT: Color32 = Color32::from_rgb(0xe6, 0xe8, 0xec);
pub const MUTED: Color32 = Color32::from_rgb(0x8a, 0x91, 0x9e);
pub const OK: Color32 = Color32::from_rgb(0x4c, 0xd1, 0x7a);
pub const WARN: Color32 = Color32::from_rgb(0xf2, 0xb1, 0x3c);
pub const ERR: Color32 = Color32::from_rgb(0xef, 0x5b, 0x5b);
pub const CYAN: Color32 = Color32::from_rgb(75, 215, 235);
pub const HEART: Color32 = Color32::from_rgb(0xe0, 0x3a, 0x3e);

pub fn apply(ctx: &egui::Context) {
    let mut v = Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = BG;
    v.faint_bg_color = CARD;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = Color32::from_rgb(0x3a, 0x6f, 0xd8);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(6);
    }
    v.widgets.inactive.weak_bg_fill = CARD;
    v.widgets.hovered.weak_bg_fill = CARD_HOVER;
    v.window_corner_radius = CornerRadius::same(10);
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
    });
    crate::fonts::install(ctx);
}

/// Finger-sized controls and larger text for touch screens ([`crate::layout`] applies it once,
/// on top of [`apply`]). Text sized explicitly in the views keeps its size; default text, buttons,
/// sliders, check boxes, combo boxes and menus grow.
pub fn apply_touch(ctx: &egui::Context) {
    use egui::{FontFamily, FontId, TextStyle};
    ctx.style_mut(|s| {
        let sp = &mut s.spacing;
        sp.interact_size = egui::vec2(44.0, 36.0);
        sp.button_padding = egui::vec2(12.0, 8.0);
        sp.item_spacing = egui::vec2(8.0, 8.0);
        sp.slider_width = 160.0;
        sp.icon_width = 20.0;
        sp.icon_width_inner = 11.0;
        sp.icon_spacing = 8.0;
        sp.combo_height = 320.0;
        sp.menu_margin = egui::Margin::same(8);
        sp.scroll.bar_width = 8.0;
        sp.scroll.floating_allocated_width = 0.0;
        s.text_styles = [
            (
                TextStyle::Small,
                FontId::new(11.0, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(14.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Heading,
                FontId::new(20.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(13.0, FontFamily::Monospace),
            ),
        ]
        .into();
        // Tooltips need a hover: none on a touch screen.
        s.interaction.show_tooltips_only_when_still = true;
    });
    // A finger moves a little while it taps.
    ctx.options_mut(|o| o.input_options.max_click_dist = 12.0);
}
