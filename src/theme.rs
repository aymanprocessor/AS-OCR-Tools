//! The look of every window: colors, fonts and what egui's own widgets use.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Painter, Rect,
    Shadow, Stroke, StrokeKind, TextStyle, ViewportCommand, style::WidgetVisuals, vec2,
};

use crate::arabic;

pub const BACKGROUND: Color32 = Color32::from_rgb(13, 14, 18);
pub const SIDEBAR: Color32 = Color32::from_rgb(20, 21, 28);
/// The toolbar, the card with the translation and the groups of settings.
pub const SURFACE: Color32 = Color32::from_rgb(24, 25, 33);
pub const BORDER: Color32 = Color32::from_rgb(46, 47, 60);

pub const TEXT: Color32 = Color32::from_rgb(242, 242, 246);
pub const MUTED: Color32 = Color32::from_rgb(154, 154, 170);
pub const DISABLED: Color32 = Color32::from_rgb(92, 92, 107);
pub const ERROR: Color32 = Color32::from_rgb(248, 113, 113);
pub const SUCCESS: Color32 = Color32::from_rgb(74, 222, 128);

pub const ACCENT: Color32 = Color32::from_rgb(100, 89, 245);
const ACCENT_HOVERED: Color32 = Color32::from_rgb(120, 110, 250);
const ACCENT_PRESSED: Color32 = Color32::from_rgb(82, 71, 214);
/// Behind the chosen page or item.
pub const ACCENT_DIM: Color32 = Color32::from_rgb(43, 41, 78);

const CONTROL: Color32 = Color32::from_rgb(38, 39, 50);
const CONTROL_HOVERED: Color32 = Color32::from_rgb(50, 51, 65);
const CONTROL_PRESSED: Color32 = Color32::from_rgb(31, 32, 41);

/// The "regular" Phosphor icons, <https://phosphoricons.com>, MIT license.
const ICONS: &[u8] = include_bytes!("../assets/Phosphor.ttf");
const ICON_FAMILY: &str = "icons";
const BOLD_FAMILY: &str = "bold";

/// Gives a window the look of the program. Without `arabic_font`, `arabic::layout()` cannot be used.
pub fn apply(ctx: &egui::Context, arabic_font: Option<Vec<u8>>) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.send_viewport_cmd(ViewportCommand::SetTheme(egui::SystemTheme::Dark));
    ctx.set_fonts(fonts(arabic_font));
    ctx.all_styles_mut(set_style);
}

pub fn icon(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICON_FAMILY.into()))
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD_FAMILY.into()))
}

/// Draws the background of something that lies on the captured screen.
pub fn floating_surface(painter: &Painter, rect: Rect) {
    let shadow = Shadow {
        offset: [0, 4],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha(130),
    };
    painter.add(shadow.as_shape(rect, 12));
    let border = Stroke::new(1.0, BORDER);
    painter.rect(rect, 12, SURFACE, border, StrokeKind::Inside);
}

/// Background of a button that is drawn by hand. The main one has the accent color.
pub fn button_color(main: bool, hovered: bool, pressed: bool) -> Color32 {
    match (main, hovered, pressed) {
        (true, _, true) => ACCENT_PRESSED,
        (true, true, _) => ACCENT_HOVERED,
        (true, ..) => ACCENT,
        (false, _, true) => CONTROL_PRESSED,
        (false, true, _) => CONTROL_HOVERED,
        (false, ..) => CONTROL,
    }
}

/// The fonts of the interface come from Windows. Without them egui's own font is used.
fn fonts(arabic_font: Option<Vec<u8>>) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let default = fonts.families[&FontFamily::Proportional].clone();
    for (family, file) in [
        (FontFamily::Proportional, "segoeui.ttf"),
        (FontFamily::Name(BOLD_FAMILY.into()), "seguisb.ttf"),
    ] {
        let mut names = default.clone();
        if let Ok(font) = arabic::load_font(file) {
            let font = Arc::new(FontData::from_owned(font));
            fonts.font_data.insert(file.to_owned(), font);
            names.insert(0, file.to_owned());
        }
        fonts.families.insert(family, names);
    }
    fonts.font_data.insert(
        ICON_FAMILY.to_owned(),
        Arc::new(FontData::from_static(ICONS)),
    );
    fonts.families.insert(
        FontFamily::Name(ICON_FAMILY.into()),
        vec![ICON_FAMILY.to_owned()],
    );
    if let Some(font) = arabic_font {
        arabic::add_font(&mut fonts, font);
    }
    fonts
}

fn set_style(style: &mut egui::Style) {
    for text in [TextStyle::Body, TextStyle::Button] {
        style.text_styles.insert(text, FontId::proportional(14.0));
    }
    style.spacing.button_padding = vec2(12.0, 7.0);

    let visuals = &mut style.visuals;
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = SURFACE;
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.hyperlink_color = ACCENT_HOVERED;

    let widget = |fill, border| WidgetVisuals {
        bg_fill: fill,
        weak_bg_fill: fill,
        bg_stroke: Stroke::new(1.0, border),
        corner_radius: CornerRadius::same(8),
        fg_stroke: Stroke::new(1.0, TEXT),
        expansion: 0.0,
    };
    let widgets = &mut visuals.widgets;
    widgets.noninteractive = widget(SURFACE, BORDER);
    widgets.inactive = widget(CONTROL, BORDER);
    widgets.hovered = widget(CONTROL_HOVERED, DISABLED);
    // Also the look of the widget that the keyboard has reached.
    widgets.active = widget(CONTROL_PRESSED, ACCENT_HOVERED);
    widgets.open = widget(CONTROL_HOVERED, ACCENT);
}
