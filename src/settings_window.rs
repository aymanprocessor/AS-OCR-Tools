//! The window that changes the settings. Every change is saved at once.

use anyhow::{Result, anyhow};
use eframe::egui::{
    self, Align, Align2, Button, CentralPanel, ComboBox, CursorIcon, FontId, Frame, Key, Label,
    Layout, Margin, Panel, Rect, RichText, ScrollArea, Sense, Slider, Stroke, StrokeKind, Ui,
    UiBuilder, ViewportBuilder, ViewportCommand, pos2, vec2,
};

use crate::settings::{self, Font, MAX_SIZE, MIN_SIZE, Settings};
use crate::{arabic, popup, theme};

const SIDEBAR_WIDTH: f32 = 210.0;
const ROW_HEIGHT: f32 = 68.0;
const ROW_PADDING: f32 = 18.0;

/// Mixes Arabic, a number and a name, like a real bubble.
const PREVIEW: &str = "أسرع! بقيت 5 دقائق فقط... هل أنت مستعد؟";

/// Shows the settings until the user closes the window.
pub fn show() -> Result<()> {
    let mut viewport = ViewportBuilder::default()
        .with_inner_size([860.0, 600.0])
        .with_min_inner_size([700.0, 420.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/tray.png")) {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        centered: true,
        ..Default::default()
    };
    let settings = Settings::load();
    // Without any font there is nothing to choose or to preview.
    let font = settings.load_font()?;
    eframe::run_native(
        "OCR Translator settings",
        options,
        Box::new(|creation| {
            theme::apply(&creation.egui_ctx, Some(font));
            Ok(Box::new(Window {
                settings,
                fonts: settings::installed_fonts(),
                error: None,
            }))
        }),
    )
    .map_err(|error| anyhow!("the settings window failed: {error}"))
}

struct Window {
    settings: Settings,
    fonts: Vec<Font>,
    /// Why the last change was not saved, if so.
    error: Option<String>,
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        // In an open list, Esc closes only the list.
        let is_list_open = egui::Popup::is_any_open(ui.ctx());
        if !is_list_open && ui.input(|input| input.key_pressed(Key::Escape)) {
            ui.send_viewport_cmd(ViewportCommand::Close);
        }

        Panel::left("pages")
            .exact_size(SIDEBAR_WIDTH)
            .resizable(false)
            .frame(Frame::new().fill(theme::SIDEBAR).inner_margin(12))
            .show(ui, draw_sidebar);
        CentralPanel::default()
            .frame(Frame::new().fill(theme::BACKGROUND))
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    Frame::new()
                        .inner_margin(Margin::symmetric(32, 26))
                        .show(ui, |ui| self.draw_appearance(ui));
                });
            });
    }
}

fn draw_sidebar(ui: &mut Ui) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let icon = RichText::new("\u{e270}").font(theme::icon(22.0));
        ui.label(icon.color(theme::ACCENT));
        ui.label(
            RichText::new("Settings")
                .font(theme::bold(18.0))
                .color(theme::TEXT),
        );
    });
    ui.add_space(14.0);
    draw_page_button(ui, "\u{e6c8}", "Appearance", true);
}

/// Draws one line of the sidebar and returns whether it was clicked.
fn draw_page_button(ui: &mut Ui, icon: &str, name: &str, chosen: bool) -> bool {
    let size = vec2(ui.available_width(), 38.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let painter = ui.painter();
    if chosen {
        painter.rect_filled(rect, 8, theme::ACCENT_DIM);
    } else if response.hovered() {
        painter.rect_filled(rect, 8, theme::SURFACE);
    }
    if response.has_focus() {
        let ring = Stroke::new(1.0, theme::ACCENT);
        painter.rect_stroke(rect, 8, ring, StrokeKind::Inside);
    }
    let color = if chosen { theme::TEXT } else { theme::MUTED };
    let middle = rect.left_center();
    painter.text(
        middle + vec2(12.0, 0.0),
        Align2::LEFT_CENTER,
        icon,
        theme::icon(19.0),
        color,
    );
    painter.text(
        middle + vec2(44.0, 0.0),
        Align2::LEFT_CENTER,
        name,
        theme::bold(14.5),
        color,
    );
    response.clicked()
}

impl Window {
    fn draw_appearance(&mut self, ui: &mut Ui) {
        let mut chosen = self.settings;
        let description = "How the translation looks on the screen.";
        if draw_header(ui, "Appearance", description, chosen != Settings::default()) {
            chosen = Settings::default();
        }
        if let Some(error) = &self.error {
            ui.colored_label(theme::ERROR, error);
        }

        draw_group(ui, "Translation text", |ui| {
            draw_row(ui, "Font", "The fonts on this computer with Arabic", |ui| {
                ComboBox::from_id_salt("font")
                    .width(220.0)
                    .height(420.0)
                    .selected_text(chosen.font.name)
                    .show_ui(ui, |ui| {
                        for &font in &self.fonts {
                            ui.selectable_value(&mut chosen.font, font, font.name);
                        }
                    });
            });
            draw_separator(ui);
            draw_row(ui, "Size", "In points", |ui| {
                let size = RichText::new(format!("{}", chosen.size)).font(theme::bold(14.5));
                ui.add_sized([28.0, 20.0], Label::new(size));
                ui.spacing_mut().slider_width = 184.0;
                ui.add(
                    Slider::new(&mut chosen.size, MIN_SIZE..=MAX_SIZE)
                        .step_by(1.0)
                        .show_value(false)
                        .trailing_fill(true),
                );
            });
        });
        draw_group(ui, "Preview", |ui| draw_preview(ui, self.settings.size));

        if chosen != self.settings {
            self.change(ui.ctx(), chosen);
        }
    }

    /// Saves and shows the new settings. A new font shows from the next frame.
    fn change(&mut self, ctx: &egui::Context, chosen: Settings) {
        let font = if chosen.font == self.settings.font {
            Ok(())
        } else {
            chosen.load_font().map(|font| theme::apply(ctx, Some(font)))
        };
        self.settings = chosen;
        self.error = font
            .and_then(|()| chosen.save())
            .err()
            .map(|error| format!("{error:#}"));
        ctx.request_repaint();
    }
}

/// Draws the title of a page and returns whether Reset was clicked.
fn draw_header(ui: &mut Ui, title: &str, description: &str, can_reset: bool) -> bool {
    let mut reset = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            let title = RichText::new(title).font(theme::bold(26.0));
            ui.label(title.color(theme::TEXT));
            ui.label(RichText::new(description).color(theme::MUTED));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            reset = ui.add_enabled(can_reset, Button::new("Reset")).clicked();
        });
    });
    reset
}

/// Draws a titled card around the rows that `add_rows` draws.
fn draw_group(ui: &mut Ui, title: &str, add_rows: impl FnOnce(&mut Ui)) {
    ui.add_space(20.0);
    let title = RichText::new(title).font(theme::bold(13.5));
    ui.label(title.color(theme::MUTED));
    ui.add_space(4.0);
    Frame::new()
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(12)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            add_rows(ui);
        });
}

/// Draws one setting: its name and description on the left, and its control on the right.
fn draw_row(ui: &mut Ui, title: &str, description: &str, add_control: impl FnOnce(&mut Ui)) {
    let size = vec2(ui.available_width(), ROW_HEIGHT);
    let (row, _) = ui.allocate_exact_size(size, Sense::hover());
    let inside = row.shrink2(vec2(ROW_PADDING, 0.0));
    let middle = inside.left_center();
    for (offset, text, font, color) in [
        (-10.0, title, theme::bold(15.0), theme::TEXT),
        (11.0, description, FontId::proportional(13.0), theme::MUTED),
    ] {
        let position = middle + vec2(0.0, offset);
        ui.painter()
            .text(position, Align2::LEFT_CENTER, text, font, color);
    }
    let layout = Layout::right_to_left(Align::Center);
    ui.scope_builder(UiBuilder::new().max_rect(inside).layout(layout), |ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        add_control(ui);
    });
}

fn draw_separator(ui: &mut Ui) {
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0, theme::BORDER);
}

/// Draws the card of a translation as it looks on the screen, with the same width.
fn draw_preview(ui: &mut Ui, text_size: f32) {
    const MARGIN: f32 = 24.0;
    let space = ui.available_width();
    let width = popup::WIDTH.min(space - 2.0 * MARGIN);
    let inside_width = width - 2.0 * popup::PADDING;
    let text = arabic::layout(ui.painter(), PREVIEW, text_size, inside_width);

    let height = text.height() + 2.0 * popup::PADDING;
    let size = vec2(space, height + 2.0 * MARGIN);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let card = Rect::from_center_size(area.center(), vec2(width, height));
    theme::floating_surface(ui.painter(), card);
    let right_top = pos2(card.right() - popup::PADDING, card.top() + popup::PADDING);
    text.draw(ui.painter(), right_top, theme::TEXT);
}
