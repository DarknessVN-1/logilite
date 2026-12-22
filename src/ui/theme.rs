use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText, Stroke,
};
use std::sync::{Arc, OnceLock};

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub const BG_BASE: Color32 = rgb(21, 22, 25);
pub const BG_RAIL: Color32 = rgb(15, 16, 18);
pub const BG_PANEL: Color32 = rgb(30, 32, 36);
pub const BG_WELL: Color32 = rgb(22, 24, 27);
pub const BG_CONTROL: Color32 = rgb(45, 48, 54);
pub const BG_CONTROL_HOVER: Color32 = rgb(58, 61, 69);

pub const BORDER_SUBTLE: Color32 = rgb(43, 46, 52);
pub const BORDER_STRONG: Color32 = rgb(84, 89, 100);

pub const ACCENT_SIGNAL: Color32 = rgb(255, 106, 48);
pub const ACCENT_SIGNAL_HOVER: Color32 = rgb(255, 140, 92);
pub const ACCENT_SIGNAL_DIM: Color32 = rgb(70, 37, 25);

pub const TEXT_PRIMARY: Color32 = rgb(244, 245, 247);
pub const TEXT_SECONDARY: Color32 = rgb(196, 200, 208);
pub const TEXT_MUTED: Color32 = rgb(151, 157, 168);
pub const TEXT_ON_ACCENT: Color32 = rgb(24, 10, 4);

pub const STATUS_GREEN: Color32 = rgb(74, 222, 128);
pub const STATUS_GREEN_DIM: Color32 = rgb(21, 50, 34);
pub const STATUS_GREEN_LINE: Color32 = rgb(36, 98, 61);
pub const STATUS_AMBER: Color32 = rgb(251, 191, 60);
pub const STATUS_AMBER_DIM: Color32 = rgb(58, 43, 17);
pub const STATUS_AMBER_LINE: Color32 = rgb(128, 91, 26);
pub const STATUS_RED: Color32 = rgb(252, 120, 120);
pub const STATUS_RED_DIM: Color32 = rgb(62, 25, 28);
pub const STATUS_RED_LINE: Color32 = rgb(134, 48, 52);
pub const STATUS_VIOLET: Color32 = rgb(190, 130, 252);
pub const STATUS_VIOLET_DIM: Color32 = rgb(48, 31, 68);

pub const CARD_RADIUS: CornerRadius = CornerRadius::same(10);
pub const CONTROL_RADIUS: CornerRadius = CornerRadius::same(5);
pub const ITEM_SPACING: egui::Vec2 = egui::vec2(8.0, 6.0);
pub const CONTROL_HEIGHT: f32 = 28.0;

pub fn family_semibold() -> FontFamily {
    static NAME: OnceLock<Arc<str>> = OnceLock::new();
    FontFamily::Name(Arc::clone(NAME.get_or_init(|| Arc::from("semibold"))))
}

pub fn sb_text(text: &str, size: f32, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size, family_semibold()))
        .color(color)
}

pub fn plain_text(text: &str, size: f32, color: Color32) -> RichText {
    RichText::new(text).size(size).color(color)
}

pub fn card_title(text: &str) -> RichText {
    sb_text(text, 14.0, TEXT_PRIMARY)
}

fn add_system_font(fonts: &mut FontDefinitions, name: &str, paths: &[&str]) -> Option<String> {
    let bytes = paths.iter().find_map(|path| std::fs::read(path).ok())?;
    fonts
        .font_data
        .insert(name.into(), Arc::new(FontData::from_owned(bytes)));
    Some(name.into())
}

fn build_font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let regular = add_system_font(
        &mut fonts,
        "ui_regular",
        &[
            "C:\\Windows\\Fonts\\segoeui.ttf",
            "C:\\Windows\\Fonts\\arial.ttf",
        ],
    );
    let semibold = add_system_font(
        &mut fonts,
        "ui_semibold",
        &[
            "C:\\Windows\\Fonts\\seguisb.ttf",
            "C:\\Windows\\Fonts\\segoeuib.ttf",
            "C:\\Windows\\Fonts\\arialbd.ttf",
        ],
    );
    let regular_stack: Vec<String> = regular.iter().chain(&semibold).cloned().collect();
    let semibold_stack: Vec<String> = semibold.iter().chain(&regular).cloned().collect();
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts.families.insert(family, regular_stack.clone());
    }
    fonts.families.insert(family_semibold(), semibold_stack);
    fonts
}

pub fn configure_fonts_and_style(ctx: &egui::Context) {
    ctx.set_fonts(build_font_definitions());

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = ITEM_SPACING;
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.icon_width = 18.0;
    style.spacing.interact_size.y = CONTROL_HEIGHT;
    for (text_style, size) in [
        (egui::TextStyle::Body, 13.0),
        (egui::TextStyle::Button, 13.0),
        (egui::TextStyle::Small, 12.0),
    ] {
        style
            .text_styles
            .insert(text_style, FontId::new(size, FontFamily::Proportional));
    }

    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_PANEL;
    visuals.panel_fill = BG_BASE;
    visuals.extreme_bg_color = BG_WELL;
    visuals.faint_bg_color = BG_PANEL;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_SECONDARY);
    visuals.widgets.noninteractive.bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.corner_radius = CONTROL_RADIUS;

    visuals.widgets.inactive.bg_fill = BG_CONTROL;
    visuals.widgets.inactive.weak_bg_fill = BG_CONTROL;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CONTROL_RADIUS;

    visuals.widgets.hovered.bg_fill = BG_CONTROL_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_CONTROL_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.corner_radius = CONTROL_RADIUS;

    visuals.widgets.active.bg_fill = ACCENT_SIGNAL_DIM;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_SIGNAL);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.active.corner_radius = CONTROL_RADIUS;

    visuals.window_corner_radius = CARD_RADIUS;
    visuals.menu_corner_radius = CONTROL_RADIUS;
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.selection.bg_fill = ACCENT_SIGNAL_DIM;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_SIGNAL);

    style.visuals = visuals;
    ctx.set_style(style);
}
