//! The window that changes the settings. Every change is saved at once.

use std::sync::{Arc, OnceLock};
use std::thread;

use anyhow::{Context, Result, anyhow};
use eframe::egui::{
    self, Align, Align2, Button, CentralPanel, ComboBox, CursorIcon, Event, FontId, Frame, Key,
    Label, Layout, Margin, Panel, Rect, RichText, Role, ScrollArea, Sense, Slider, Stroke,
    StrokeKind, Ui, UiBuilder, ViewportBuilder, ViewportCommand, WidgetInfo, pos2, vec2,
};

use crate::hotkey::Hotkey;
use crate::settings::{self, Font, MAX_SIZE, MIN_SIZE, Settings};
use crate::{arabic, ocr, popup, startup, theme, translate};

const SIDEBAR_WIDTH: f32 = 210.0;
const ROW_HEIGHT: f32 = 68.0;
const ROW_PADDING: f32 = 18.0;
/// Height of a row without a description.
const SHORT_ROW_HEIGHT: f32 = 44.0;

const HOTKEY_HELP: &str = "Use Ctrl or Alt with a letter, a digit or F1 to F12, but not Ctrl+C, \
                           Ctrl+X or Ctrl+V.";

/// The keys that work while an area is selected.
const SELECTION_KEYS: [(&str, &str); 5] = [
    ("Translate bubble", "Enter"),
    ("Translate text", "T"),
    ("Copy text", "Ctrl+C"),
    ("Save as PNG", "Ctrl+S"),
    ("Cancel", "Esc"),
];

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
            let languages = Arc::new(OnceLock::new());
            // In a thread, because Tesseract takes a moment to start.
            thread::spawn({
                let (languages, ctx) = (languages.clone(), creation.egui_ctx.clone());
                move || {
                    let _ = languages.set(ocr::installed_languages());
                    ctx.request_repaint();
                }
            });
            Ok(Box::new(Window {
                settings,
                page: Page::General,
                starts_with_windows: startup::is_enabled(),
                is_recording: false,
                fonts: settings::installed_fonts(),
                languages,
                error: None,
            }))
        }),
    )
    .map_err(|error| anyhow!("the settings window failed: {error}"))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Page {
    General,
    Appearance,
    Translation,
    Shortcuts,
}

/// The pages in the sidebar: icon and name.
const PAGES: [(Page, &str, &str); 4] = [
    (Page::General, "\u{e434}", "General"),
    (Page::Appearance, "\u{e6c8}", "Appearance"),
    (Page::Translation, "\u{e4a2}", "Translation"),
    (Page::Shortcuts, "\u{e2d8}", "Shortcuts"),
];

struct Window {
    settings: Settings,
    page: Page,
    starts_with_windows: bool,
    /// Whether the next keys become the new hotkey.
    is_recording: bool,
    fonts: Vec<Font>,
    /// The languages of Tesseract, once it has answered.
    languages: Arc<OnceLock<Vec<String>>>,
    /// Why the last change did not work, if so.
    error: Option<String>,
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        // In an open list, Esc closes only the list.
        let is_list_open = egui::Popup::is_any_open(ui.ctx());
        if self.is_recording {
            self.record_hotkey(ui.ctx());
        } else if !is_list_open && ui.input(|input| input.key_pressed(Key::Escape)) {
            ui.send_viewport_cmd(ViewportCommand::Close);
        }

        Panel::left("pages")
            .exact_size(SIDEBAR_WIDTH)
            .resizable(false)
            .frame(Frame::new().fill(theme::SIDEBAR).inner_margin(12))
            .show(ui, |ui| self.draw_sidebar(ui));
        CentralPanel::default()
            .frame(Frame::new().fill(theme::BACKGROUND))
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    Frame::new()
                        .inner_margin(Margin::symmetric(32, 26))
                        .show(ui, |ui| self.draw_page(ui));
                });
            });
    }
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
    fn draw_sidebar(&mut self, ui: &mut Ui) {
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
        for (page, icon, name) in PAGES {
            if draw_page_button(ui, icon, name, page == self.page) {
                self.page = page;
                self.is_recording = false;
                self.error = None;
            }
        }
    }

    fn draw_page(&mut self, ui: &mut Ui) {
        let mut chosen = self.settings;
        match self.page {
            Page::General => self.draw_general(ui),
            Page::Appearance => self.draw_appearance(ui, &mut chosen),
            Page::Translation => self.draw_translation(ui, &mut chosen),
            Page::Shortcuts => self.draw_shortcuts(ui, &mut chosen),
        }
        if chosen != self.settings {
            self.change(ui.ctx(), chosen);
        }
    }

    fn draw_general(&mut self, ui: &mut Ui) {
        let mut starts = self.starts_with_windows;
        if draw_header(ui, "General", "How the program runs.", starts) {
            starts = false;
        }
        self.draw_error(ui);
        draw_group(ui, "Startup", |ui| {
            let description = "Wait for the shortcut as soon as you sign in";
            draw_row(ui, "Launch at startup", description, |ui| {
                draw_toggle(ui, &mut starts, "Launch at startup");
            });
        });
        if starts != self.starts_with_windows {
            self.error = startup::set_enabled(starts).err().map(to_text);
            self.starts_with_windows = startup::is_enabled();
        }
    }

    fn draw_appearance(&self, ui: &mut Ui, chosen: &mut Settings) {
        let default = Settings::default();
        let is_changed = (chosen.font, chosen.size) != (default.font, default.size);
        let description = "How the translation looks on the screen.";
        if draw_header(ui, "Appearance", description, is_changed) {
            (chosen.font, chosen.size) = (default.font, default.size);
        }
        self.draw_error(ui);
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
    }

    fn draw_translation(&self, ui: &mut Ui, chosen: &mut Settings) {
        let default = Settings::default();
        let is_changed = (chosen.language, chosen.correct) != (default.language, default.correct);
        let description = "The translation is always into Arabic.";
        if draw_header(ui, "Translation", description, is_changed) {
            (chosen.language, chosen.correct) = (default.language, default.correct);
        }
        self.draw_error(ui);
        let name_of = |wanted: &str| {
            let source = translate::SOURCES.iter().find(|(code, _)| *code == wanted);
            source.map_or("", |(_, language)| language.name)
        };
        draw_group(ui, "Language", |ui| {
            let description = "Bubbles were only tested in English";
            draw_row(ui, "Source language", description, |ui| {
                ComboBox::from_id_salt("language")
                    .width(180.0)
                    .selected_text(name_of(chosen.language))
                    .show_ui(ui, |ui| {
                        for (code, language) in translate::SOURCES {
                            ui.selectable_value(&mut chosen.language, code, language.name);
                        }
                    });
            });
        });
        let code = self.settings.language;
        let is_missing = |languages: &Vec<String>| !languages.iter().any(|found| found == code);
        if self.languages.get().is_some_and(is_missing) {
            ui.add_space(6.0);
            let note = format!(
                "Translate text and Copy text do not work in {}: Tesseract has no \
                 {code}.traineddata file. Translate bubble does not need it.",
                name_of(code)
            );
            ui.label(RichText::new(note).size(13.0).color(theme::ERROR));
        }
        draw_group(ui, "Bubbles", |ui| {
            let description = "Replace a translation when a better one is found";
            draw_row(ui, "Automatic correction", description, |ui| {
                draw_toggle(ui, &mut chosen.correct, "Automatic correction");
            });
        });
    }

    fn draw_shortcuts(&mut self, ui: &mut Ui, chosen: &mut Settings) {
        let default = Settings::default().hotkey;
        let description = "The keys that open the selection, and the keys inside it.";
        if draw_header(ui, "Shortcuts", description, chosen.hotkey != default) {
            self.is_recording = false;
            self.choose_hotkey(chosen, default);
        }
        self.draw_error(ui);
        draw_group(ui, "Everywhere", |ui| {
            let description = "Choose keys that no other program needs";
            draw_row(ui, "Select an area", description, |ui| {
                let label = if self.is_recording {
                    "Press the new keys…".to_owned()
                } else {
                    chosen.hotkey.to_string()
                };
                let button = Button::new(RichText::new(label).font(theme::bold(14.0)))
                    .min_size(vec2(170.0, 34.0))
                    .selected(self.is_recording);
                if ui.add(button).clicked() {
                    self.is_recording = true;
                    self.error = None;
                }
            });
        });
        draw_group(ui, "While selecting", |ui| {
            for (index, (action, keys)) in SELECTION_KEYS.into_iter().enumerate() {
                if index > 0 {
                    draw_separator(ui);
                }
                draw_key_row(ui, action, keys);
            }
        });
    }

    fn draw_error(&self, ui: &mut Ui) {
        if let Some(error) = &self.error {
            ui.add_space(8.0);
            ui.colored_label(theme::ERROR, error);
        }
    }

    /// Takes the pressed keys as the new hotkey. Esc keeps the old one.
    fn record_hotkey(&mut self, ctx: &egui::Context) {
        let Some(pressed) = ctx.input(|input| input.events.iter().find_map(pressed_hotkey)) else {
            return;
        };
        match pressed {
            Pressed::Cancel => self.is_recording = false,
            Pressed::Unusable => self.error = Some(HOTKEY_HELP.to_owned()),
            Pressed::Hotkey(hotkey) => {
                self.is_recording = false;
                self.error = None;
                let mut chosen = self.settings;
                self.choose_hotkey(&mut chosen, hotkey);
                if chosen != self.settings {
                    self.change(ctx, chosen);
                }
            }
        }
    }

    /// Changes the hotkey, unless another program uses the new one.
    fn choose_hotkey(&mut self, chosen: &mut Settings, hotkey: Hotkey) {
        // The current one is used by this program, in the background.
        if hotkey == chosen.hotkey {
            return;
        }
        match hotkey.check_is_free() {
            Ok(()) => chosen.hotkey = hotkey,
            Err(error) => self.error = Some(to_text(error)),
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
            .and_then(|()| chosen.save().context("the change was not saved"))
            .err()
            .map(to_text);
        ctx.request_repaint();
    }
}

fn to_text(error: anyhow::Error) -> String {
    format!("{error:#}")
}

#[derive(Debug, PartialEq)]
enum Pressed {
    Hotkey(Hotkey),
    /// Keys that cannot be a hotkey.
    Unusable,
    Cancel,
}

/// What an event means while a hotkey is recorded. Ctrl, Alt and Shift alone are no event.
fn pressed_hotkey(event: &Event) -> Option<Pressed> {
    match event {
        // egui reports Ctrl+C, Ctrl+X and Ctrl+V as these events instead of as keys.
        Event::Copy | Event::Cut | Event::Paste(_) => Some(Pressed::Unusable),
        Event::Key {
            key: Key::Escape,
            pressed: true,
            ..
        } => Some(Pressed::Cancel),
        Event::Key {
            key,
            physical_key,
            pressed: true,
            // Such as the Space that pressed the button.
            repeat: false,
            modifiers,
        } => {
            let new =
                |key: Key| Hotkey::new(modifiers.ctrl, modifiers.alt, modifiers.shift, key.name());
            // Shift+1 arrives as "!", with 1 as the physical key.
            let hotkey = new(*key).or_else(|| physical_key.and_then(new));
            Some(hotkey.map_or(Pressed::Unusable, Pressed::Hotkey))
        }
        _ => None,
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

/// Draws a switch that slides when it is clicked.
fn draw_toggle(ui: &mut Ui, is_on: &mut bool, name: &str) {
    let (rect, response) = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if response.clicked() {
        *is_on = !*is_on;
    }
    response.widget_info(|| WidgetInfo::selected(Role::Switch, true, *is_on, name));

    let painter = ui.painter();
    let (hovered, pressed) = (response.hovered(), response.is_pointer_button_down_on());
    painter.rect_filled(rect, 12, theme::button_color(*is_on, hovered, pressed));
    if response.has_focus() {
        let ring = Stroke::new(1.5, theme::TEXT);
        painter.rect_stroke(rect.expand(2.0), 14, ring, StrokeKind::Outside);
    }
    let position = ui.ctx().animate_bool_responsive(response.id, *is_on);
    let x = egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, position);
    let color = if *is_on { theme::TEXT } else { theme::MUTED };
    painter.circle_filled(pos2(x, rect.center().y), 8.5, color);
}

/// Draws an action and its keys, which cannot be changed.
fn draw_key_row(ui: &mut Ui, action: &str, keys: &str) {
    let size = vec2(ui.available_width(), SHORT_ROW_HEIGHT);
    let (row, _) = ui.allocate_exact_size(size, Sense::hover());
    let inside = row.shrink2(vec2(ROW_PADDING, 0.0));
    let painter = ui.painter();
    painter.text(
        inside.left_center(),
        Align2::LEFT_CENTER,
        action,
        FontId::proportional(14.0),
        theme::TEXT,
    );
    let text = painter.layout_no_wrap(keys.to_owned(), theme::bold(13.0), theme::MUTED);
    let cap =
        Align2::RIGHT_CENTER.anchor_size(inside.right_center(), text.size() + vec2(20.0, 8.0));
    let border = Stroke::new(1.0, theme::BORDER);
    painter.rect(cap, 6, theme::BACKGROUND, border, StrokeKind::Inside);
    painter.galley(cap.center() - text.size() / 2.0, text, theme::MUTED);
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

#[cfg(test)]
mod tests {
    use eframe::egui::Modifiers;

    use super::*;

    fn press(key: Key, physical_key: Option<Key>, modifiers: Modifiers) -> Option<Pressed> {
        pressed_hotkey(&Event::Key {
            key,
            physical_key,
            pressed: true,
            repeat: false,
            modifiers,
        })
    }

    #[test]
    fn pressed_keys_become_a_hotkey() {
        let hotkey = |text| Some(Pressed::Hotkey(Hotkey::parse(text).unwrap()));
        let ctrl_alt = Modifiers::CTRL | Modifiers::ALT;
        assert_eq!(press(Key::T, Some(Key::T), ctrl_alt), hotkey("Ctrl+Alt+T"));
        assert_eq!(press(Key::F5, None, Modifiers::ALT), hotkey("Alt+F5"));
        let ctrl_shift = Modifiers::CTRL | Modifiers::SHIFT;
        assert_eq!(
            press(Key::Exclamationmark, Some(Key::Num1), ctrl_shift),
            hotkey("Ctrl+Shift+1")
        );
    }

    #[test]
    fn other_keys_do_not() {
        assert_eq!(
            press(Key::Escape, None, Modifiers::NONE),
            Some(Pressed::Cancel)
        );
        assert_eq!(
            press(Key::T, None, Modifiers::NONE),
            Some(Pressed::Unusable)
        );
        assert_eq!(
            press(Key::Enter, None, Modifiers::CTRL),
            Some(Pressed::Unusable)
        );
        assert_eq!(pressed_hotkey(&Event::Copy), Some(Pressed::Unusable));
        assert_eq!(pressed_hotkey(&Event::Text("t".into())), None);
    }
}
