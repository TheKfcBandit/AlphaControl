//! Colours, type sizes and the few custom-looking pieces of the window.

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, TextStyle, Visuals,
};

pub const BG: Color32 = Color32::from_rgb(0x0f, 0x11, 0x15);
pub const CARD: Color32 = Color32::from_rgb(0x18, 0x1b, 0x21);
pub const TILE: Color32 = Color32::from_rgb(0x21, 0x25, 0x2d);
pub const TILE_HOVER: Color32 = Color32::from_rgb(0x2b, 0x30, 0x3a);
pub const LINE: Color32 = Color32::from_rgb(0x2c, 0x31, 0x3b);
pub const TEXT: Color32 = Color32::from_rgb(0xe9, 0xeb, 0xef);
pub const WEAK: Color32 = Color32::from_rgb(0x8c, 0x93, 0x9e);
pub const ACCENT: Color32 = Color32::from_rgb(0xff, 0x8a, 0x1f);
pub const GOOD: Color32 = Color32::from_rgb(0x3d, 0xd6, 0x8c);
pub const BLUE: Color32 = Color32::from_rgb(0x5a, 0xa9, 0xff);
pub const RED: Color32 = Color32::from_rgb(0xff, 0x4d, 0x4d);
pub const WARN_BG: Color32 = Color32::from_rgb(0x3a, 0x2a, 0x14);
pub const TIP_BG: Color32 = Color32::from_rgb(0x17, 0x25, 0x38);

pub const RADIUS: u8 = 10;

pub fn apply(ctx: &egui::Context) {
    // The monospace font carries the arrows and dots the text font lacks;
    // that is cheaper than shipping an emoji font.
    let mut fonts = egui::FontDefinitions::default();
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .push("Hack".to_owned());
    ctx.set_fonts(fonts);

    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = CARD;
    visuals.extreme_bg_color = Color32::from_rgb(0x0b, 0x0d, 0x10);
    visuals.faint_bg_color = TILE;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = ACCENT.gamma_multiply(0.45);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.hyperlink_color = ACCENT;
    visuals.window_corner_radius = CornerRadius::same(RADIUS);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.window_stroke = Stroke::new(1.0, LINE);

    let radius = CornerRadius::same(7);
    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    widgets.noninteractive.corner_radius = radius;
    widgets.inactive.bg_fill = TILE;
    widgets.inactive.weak_bg_fill = TILE;
    widgets.inactive.bg_stroke = Stroke::NONE;
    widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    widgets.inactive.corner_radius = radius;
    widgets.hovered.bg_fill = TILE_HOVER;
    widgets.hovered.weak_bg_fill = TILE_HOVER;
    widgets.hovered.bg_stroke = Stroke::new(1.0, WEAK);
    widgets.hovered.fg_stroke = Stroke::new(1.5, Color32::WHITE);
    widgets.hovered.corner_radius = radius;
    widgets.active.bg_fill = ACCENT.gamma_multiply(0.6);
    widgets.active.weak_bg_fill = ACCENT.gamma_multiply(0.6);
    widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    widgets.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);
    widgets.active.corner_radius = radius;
    widgets.open.bg_fill = TILE_HOVER;
    widgets.open.weak_bg_fill = TILE_HOVER;
    widgets.open.corner_radius = radius;
    ctx.set_visuals(visuals);

    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(10.0, 6.0);
        style.spacing.interact_size.y = 28.0;
        style.spacing.combo_height = 320.0;
        style.spacing.slider_width = 150.0;
        style.spacing.scroll.bar_width = 6.0;
        style.spacing.window_margin = Margin::same(16);
        style.text_styles = [
            (
                TextStyle::Small,
                FontId::new(12.0, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(14.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Heading,
                FontId::new(18.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(13.0, FontFamily::Monospace),
            ),
        ]
        .into();
    });
}

pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(Margin::same(14))
}

pub fn tile() -> egui::Frame {
    egui::Frame::new()
        .fill(TILE)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
}

pub fn banner(fill: Color32) -> egui::Frame {
    egui::Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 10))
}
