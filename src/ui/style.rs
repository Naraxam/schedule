//! Colours, fonts and small widgets, matched to the web app's look.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Response, RichText, Ui, vec2,
};

pub const SIDEBAR: Color32 = Color32::from_rgb(0x23, 0x28, 0x3a);
pub const HEAD: Color32 = Color32::from_rgb(0x2d, 0x37, 0x50);
pub const PAGE_BG: Color32 = Color32::from_rgb(0xf0, 0xf2, 0xf7);
pub const LINE: Color32 = Color32::from_rgb(0xc8, 0xce, 0xdf);
pub const TEXT: Color32 = Color32::from_rgb(0x1a, 0x1a, 0x2e);
pub const MUTED: Color32 = Color32::from_rgb(0x66, 0x6c, 0x7c);
pub const GREEN: Color32 = Color32::from_rgb(0x1e, 0x82, 0x50);
pub const BLUE: Color32 = Color32::from_rgb(0x22, 0x55, 0xb0);
pub const RED: Color32 = Color32::from_rgb(0xb0, 0x30, 0x20);
pub const AMBER: Color32 = Color32::from_rgb(0x8a, 0x60, 0x00);
pub const GRAY: Color32 = Color32::from_rgb(0x5a, 0x60, 0x70);
pub const PURPLE: Color32 = Color32::from_rgb(0x60, 0x40, 0xa0);

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut regular = fonts.families[&FontFamily::Proportional].clone();
    let mut bold = regular.clone();
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()) + r"\Fonts\";
    // A missing font is skipped; egui's built-in one stays as a fallback.
    let mut load = |file: &str| {
        let bytes = std::fs::read(dir.clone() + file).ok()?;
        fonts.font_data.insert(file.into(), Arc::new(FontData::from_owned(bytes)));
        Some(file.to_string())
    };
    if let Some(name) = load("segoeui.ttf") {
        regular.insert(0, name);
    }
    if let Some(name) = load("segoeuib.ttf") {
        bold.insert(0, name);
    }
    // Icons, and names in other scripts.
    for file in ["seguisym.ttf", "seguiemj.ttf", "msyh.ttc", "malgun.ttf", "Nirmala.ttc", "Nirmala.ttf"] {
        if let Some(name) = load(file) {
            regular.push(name.clone());
            bold.push(name);
        }
    }
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(FontFamily::Name("bold".into()), bold);
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Light);
    ctx.global_style_mut(|s| {
        s.visuals.override_text_color = Some(TEXT);
        s.visuals.selection.bg_fill = Color32::from_rgb(0xdd, 0xe8, 0xff);
        s.visuals.selection.stroke = egui::Stroke::new(1.0, BLUE);
        s.visuals.extreme_bg_color = Color32::WHITE;
        s.visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, LINE);
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(8.0, 4.0);
        s.spacing.interact_size.y = 24.0;
        for font in s.text_styles.values_mut() {
            font.size = font.size.max(13.5);
        }
    });
}

pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(bold_font(size))
}

pub fn muted(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.label(RichText::new(text).color(MUTED).size(12.0))
}

/// Parses `#rrggbb`; anything unreadable becomes light grey.
pub fn hex(s: &str) -> Color32 {
    let [r, g, b] = crate::publish::parse_hex(s).unwrap_or([232, 232, 232]);
    Color32::from_rgb(r, g, b)
}

/// Black or white, whichever reads better on `bg`.
pub fn ink(bg: Color32) -> Color32 {
    let lum = 0.299 * bg.r() as f32 + 0.587 * bg.g() as f32 + 0.114 * bg.b() as f32;
    if lum > 150.0 { TEXT } else { Color32::WHITE }
}

pub fn colored(text: &str, fill: Color32, size: f32) -> egui::Button<'static> {
    egui::Button::new(bold(text, size).color(Color32::WHITE)).fill(fill).corner_radius(4)
}

pub fn button(ui: &mut Ui, text: &str, fill: Color32) -> Response {
    ui.add(colored(text, fill, 13.0).min_size(vec2(0.0, 28.0)))
}

pub fn small_button(ui: &mut Ui, text: &str, fill: Color32) -> Response {
    ui.add(colored(text, fill, 12.0))
}

pub fn badge(ui: &mut Ui, text: &str, fill: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.into(), bold_font(11.5), ink(fill));
    let (rect, res) = ui.allocate_exact_size(galley.size() + vec2(16.0, 4.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, rect.height() / 2.0, fill);
    ui.painter().galley(rect.min + vec2(8.0, 2.0), galley, TEXT);
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    res
}
