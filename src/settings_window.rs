//! The window that changes the settings. Every change is saved at once.

use std::f32::consts::TAU;
use std::sync::{Arc, OnceLock};
use std::thread;

use anyhow::{Context, Result, anyhow};
use eframe::egui::{
    self, Align, Align2, Button, CentralPanel, Color32, ComboBox, CursorIcon, Event, FontId, Frame,
    Id, Key, Label, Layout, Margin, Mesh, Panel, PointerButton, PopupCloseBehavior, Pos2, Rangef,
    Rect, ResizeDirection, Response, RichText, Role, ScrollArea, Sense, Shape, Slider, Stroke,
    StrokeKind, Ui, UiBuilder, Vec2, ViewportBuilder, ViewportCommand, WidgetInfo, epaint::Hsva,
    pos2, vec2,
};

use crate::about::About;
use crate::hotkey::Hotkey;
use crate::settings::{
    self, AFTER_SELECTING, Font, INTERFACE_SIZES, InterfaceFont, InterfaceSize, MAX_SIZE, MIN_SIZE,
    Settings,
};
use crate::theme::{self, ButtonKind};
use crate::{arabic, ocr, popup, startup, translate};

const WINDOW_SIZE: [f32; 2] = [900.0, 640.0];
const MIN_WINDOW_SIZE: [f32; 2] = [760.0, 440.0];
/// The strip at the top that moves the window.
const TITLE_HEIGHT: f32 = 48.0;
/// How near to its edge the mouse can resize the window.
const EDGE: f32 = 5.0;
const SIDEBAR_WIDTH: f32 = 210.0;
const PAGE_BUTTON_HEIGHT: f32 = 38.0;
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

/// Mixes Arabic, a number and punctuation, like a real bubble.
const PREVIEW: &str = "أسرع! بقيت 5 دقائق فقط... هل أنت مستعد؟";

/// Shows the settings, first at `page`, until the user closes the window.
pub fn show(page: Page) -> Result<()> {
    let settings = Settings::load();
    let scale = settings.interface_size.scale;
    let mut viewport = ViewportBuilder::default()
        .with_inner_size(WINDOW_SIZE.map(|side| side * scale))
        .with_min_inner_size(MIN_WINDOW_SIZE.map(|side| side * scale))
        // The window draws its own title bar.
        .with_decorations(false)
        .with_transparent(true);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/tray.png")) {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        centered: true,
        ..Default::default()
    };
    // Without any font there is nothing to choose or to preview.
    let font = settings.load_font()?;
    eframe::run_native(
        "AS OCR Tools settings",
        options,
        Box::new(move |creation| {
            theme::apply(&creation.egui_ctx, &settings, Some(font));
            let languages = Arc::new(OnceLock::new());
            // In a thread, because Tesseract takes a moment to start.
            thread::spawn({
                let (languages, ctx) = (languages.clone(), creation.egui_ctx.clone());
                move || {
                    let _ = languages.set(ocr::installed_languages());
                    ctx.request_repaint();
                }
            });
            let mut about = About::default();
            if settings.check_updates {
                about.check(&creation.egui_ctx, false);
            }
            Ok(Box::new(Window {
                settings,
                about,
                page,
                page_since: 0.0,
                is_glass: theme::use_glass_windows(),
                starts_with_windows: startup::is_enabled(),
                is_recording: false,
                fonts: settings::installed_fonts(),
                interface_fonts: settings::installed_interface_fonts(),
                languages,
                error: None,
            }))
        }),
    )
    .map_err(|error| anyhow!("the settings window failed: {error}"))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Page {
    General,
    Appearance,
    Text,
    Translation,
    Shortcuts,
    About,
}

/// The pages in the sidebar: icon and name.
const PAGES: [(Page, &str, &str); 6] = [
    (Page::General, "\u{e434}", "General"),
    (Page::Appearance, "\u{e6c8}", "Appearance"),
    (Page::Text, "\u{e6ee}", "Translation text"),
    (Page::Translation, "\u{e4a2}", "Translation"),
    (Page::Shortcuts, "\u{e2d8}", "Shortcuts"),
    (Page::About, "\u{e2ce}", "About"),
];

struct Window {
    settings: Settings,
    about: About,
    page: Page,
    /// When the page was opened.
    page_since: f64,
    /// Whether Windows draws the blurred desktop behind the window.
    is_glass: bool,
    starts_with_windows: bool,
    /// Whether the next keys become the new hotkey.
    is_recording: bool,
    fonts: Vec<Font>,
    interface_fonts: Vec<InterfaceFont>,
    /// The languages of Tesseract, once it has answered.
    languages: Arc<OnceLock<Vec<String>>>,
    /// Why the last change did not work, if so.
    error: Option<String>,
}

impl eframe::App for Window {
    /// Nothing, so that the glass shows.
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        // In an open list, Esc closes only the list.
        let is_list_open = egui::Popup::is_any_open(ui.ctx());
        if self.is_recording {
            self.record_hotkey(ui.ctx());
        } else if !is_list_open && ui.input(|input| input.key_pressed(Key::Escape)) {
            ui.send_viewport_cmd(ViewportCommand::Close);
        }

        // The sidebar is the clearest glass. The page is darker, because it has more text.
        let (window, accent) = (ui.max_rect(), theme::accent(ui));
        let sidebar = window.with_max_x(window.left() + SIDEBAR_WIDTH);
        let page = window.with_min_x(sidebar.right());
        for (part, opacity) in [(sidebar, 0.45), (page, 0.78)] {
            let opacity = if self.is_glass { opacity } else { 1.0 };
            let color = theme::BACKGROUND.gamma_multiply(opacity);
            ui.painter().rect_filled(part, 0, color);
        }
        theme::ambient_light(ui.painter(), window, accent);
        // Before everything else, so that what lies on the strip still gets its clicks.
        move_window(ui, window.with_max_y(window.top() + TITLE_HEIGHT));

        Panel::left("pages")
            .exact_size(SIDEBAR_WIDTH)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().inner_margin(12))
            .show(ui, |ui| self.draw_sidebar(ui));
        let title = Margin {
            top: TITLE_HEIGHT as i8,
            ..Margin::ZERO
        };
        let frame = Frame::new().inner_margin(title);
        self.about.update(ui.ctx());
        CentralPanel::default().frame(frame).show(ui, |ui| {
            // The page has the same buttons.
            self.about.draw_banner(ui, self.page != Page::About);
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                Frame::new()
                    .inner_margin(Margin {
                        top: 4,
                        ..Margin::symmetric(32, 26)
                    })
                    .show(ui, |ui| {
                        let appeared = theme::progress(ui.ctx(), self.page_since);
                        ui.multiply_opacity(appeared);
                        ui.add_space((1.0 - appeared) * 14.0);
                        self.draw_page(ui);
                    });
            });
        });
        draw_window_buttons(ui, window);
        // Last, so that the edge wins over what touches it.
        resize_window(ui, window);
    }
}

fn is_maximized(ui: &Ui) -> bool {
    ui.input(|input| input.viewport().maximized == Some(true))
}

/// Moves the window with the strip `title`. Windows does the moving, so it also snaps.
fn move_window(ui: &Ui, title: Rect) {
    let strip = ui.interact(title, Id::unique("title"), Sense::CLICK | Sense::DRAG);
    if strip.double_clicked() {
        ui.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized(ui)));
    } else if strip.drag_started_by(PointerButton::Primary) {
        ui.send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

/// Draws the buttons at the top right. As in other programs, Tab does not reach them.
fn draw_window_buttons(ui: &Ui, window: Rect) {
    const SIZE: Vec2 = vec2(40.0, 32.0);
    let is_maximized = is_maximized(ui);
    let (resize_icon, resize_name) = if is_maximized {
        ("\u{e1ca}", "Restore")
    } else {
        ("\u{e45e}", "Maximize")
    };
    let mut right_top = window.right_top() + vec2(-8.0, 8.0);
    for (icon, name, kind, command) in [
        (
            "\u{e4f6}",
            "Close",
            ButtonKind::Close,
            ViewportCommand::Close,
        ),
        (
            resize_icon,
            resize_name,
            ButtonKind::Flat,
            ViewportCommand::Maximized(!is_maximized),
        ),
        (
            "\u{e32a}",
            "Minimize",
            ButtonKind::Flat,
            ViewportCommand::Minimized(true),
        ),
    ] {
        let rect = Rect::from_min_size(right_top - vec2(SIZE.x, 0.0), SIZE);
        right_top.x -= SIZE.x + 2.0;
        let button = ui.interact(rect, Id::unique("window button").with(icon), Sense::CLICK);
        button.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
        let color = theme::button(ui, rect, &button, kind);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            icon,
            theme::icon(15.0),
            color,
        );
        if button.on_hover_text(name).clicked() {
            ui.send_viewport_cmd(command);
        }
    }
}

/// Lets the mouse resize the window at its edges and corners.
fn resize_window(ui: &Ui, window: Rect) {
    if is_maximized(ui) {
        return;
    }
    let inside = window.shrink(EDGE);
    let edge = |x: Rangef, y: Rangef| Rect::from_x_y_ranges(x, y);
    let left = Rangef::new(window.left(), inside.left());
    let right = Rangef::new(inside.right(), window.right());
    let top = Rangef::new(window.top(), inside.top());
    let bottom = Rangef::new(inside.bottom(), window.bottom());
    let (width, height) = (inside.x_range(), inside.y_range());
    for (rect, direction, cursor) in [
        (
            edge(width, top),
            ResizeDirection::North,
            CursorIcon::ResizeNorth,
        ),
        (
            edge(width, bottom),
            ResizeDirection::South,
            CursorIcon::ResizeSouth,
        ),
        (
            edge(left, height),
            ResizeDirection::West,
            CursorIcon::ResizeWest,
        ),
        (
            edge(right, height),
            ResizeDirection::East,
            CursorIcon::ResizeEast,
        ),
        (
            edge(left, top),
            ResizeDirection::NorthWest,
            CursorIcon::ResizeNorthWest,
        ),
        (
            edge(right, top),
            ResizeDirection::NorthEast,
            CursorIcon::ResizeNorthEast,
        ),
        (
            edge(left, bottom),
            ResizeDirection::SouthWest,
            CursorIcon::ResizeSouthWest,
        ),
        (
            edge(right, bottom),
            ResizeDirection::SouthEast,
            CursorIcon::ResizeSouthEast,
        ),
    ] {
        let id = Id::unique("edge").with(direction as u8);
        let edge = ui.interact(rect, id, Sense::DRAG).on_hover_cursor(cursor);
        if edge.drag_started_by(PointerButton::Primary) {
            ui.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}

/// Draws one line of the sidebar and returns whether it was clicked.
fn draw_page_button(ui: &mut Ui, icon: &str, name: &str, chosen: bool) -> bool {
    let size = vec2(ui.available_width(), PAGE_BUTTON_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let painter = ui.painter();
    let hover = response.hovered() && !chosen;
    let hover = ui.ctx().animate_bool(response.id.with("hover"), hover);
    painter.rect_filled(rect, 9, theme::PANEL.gamma_multiply(hover));
    if response.has_focus() {
        let ring = Stroke::new(1.5, theme::accent(ui));
        painter.rect_stroke(rect, 9, ring, StrokeKind::Inside);
    }
    let color = theme::MUTED.lerp_to_gamma(theme::TEXT, if chosen { 1.0 } else { hover });
    let icon_color = if chosen { theme::TEXT } else { color };
    let middle = rect.left_center();
    painter.text(
        middle + vec2(12.0, 0.0),
        Align2::LEFT_CENTER,
        icon,
        theme::icon(19.0),
        icon_color,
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
        // Selectable text would not let the mouse move the window.
        ui.style_mut().interaction.selectable_labels = false;
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let icon = RichText::new("\u{e270}").font(theme::icon(22.0));
            ui.label(icon.color(theme::accent(ui)));
            ui.label(
                RichText::new("Settings")
                    .font(theme::bold(18.0))
                    .color(theme::TEXT),
            );
        });
        ui.add_space(14.0);
        // The mark of the open page slides from one page to the next.
        let index = PAGES.iter().position(|(page, ..)| *page == self.page);
        let index = theme::glide(
            ui.ctx(),
            ui.scope_id().with("mark"),
            index.unwrap_or(0) as f32,
        );
        let step = PAGE_BUTTON_HEIGHT + ui.spacing().item_spacing.y;
        let top = ui.cursor().min + vec2(0.0, index * step);
        let mark = Rect::from_min_size(top, vec2(ui.available_width(), PAGE_BUTTON_HEIGHT));
        draw_mark(ui, mark);
        for (page, icon, name) in PAGES {
            if draw_page_button(ui, icon, name, page == self.page) {
                self.page = page;
                self.page_since = ui.input(|input| input.time);
                self.is_recording = false;
                self.error = None;
            }
        }
    }

    fn draw_page(&mut self, ui: &mut Ui) {
        let mut chosen = self.settings;
        match self.page {
            Page::General => self.draw_general(ui, &mut chosen),
            Page::Appearance => self.draw_appearance(ui, &mut chosen),
            Page::Text => self.draw_text_page(ui, &mut chosen),
            Page::Translation => self.draw_translation(ui, &mut chosen),
            Page::Shortcuts => self.draw_shortcuts(ui, &mut chosen),
            Page::About => self.about.draw_page(ui),
        }
        if chosen != self.settings {
            self.change(ui.ctx(), chosen);
        }
    }

    fn draw_general(&mut self, ui: &mut Ui, chosen: &mut Settings) {
        let mut starts = self.starts_with_windows;
        let default = Settings::default().check_updates;
        let is_changed = starts || chosen.check_updates != default;
        if draw_header(ui, "General", "How the program runs.", is_changed) {
            starts = false;
            chosen.check_updates = default;
        }
        self.draw_error(ui);
        draw_group(ui, "Startup", |ui| {
            let description = "Wait for the shortcut as soon as you sign in";
            draw_row(ui, "Launch at startup", description, |ui| {
                draw_toggle(ui, &mut starts, "Launch at startup");
            });
        });
        draw_group(ui, "Updates", |ui| {
            let description = "Ask GitHub every hour. Nothing is installed by itself";
            draw_row(ui, "Check for updates", description, |ui| {
                draw_toggle(ui, &mut chosen.check_updates, "Check for updates");
            });
        });
        if starts != self.starts_with_windows {
            self.error = startup::set_enabled(starts).err().map(to_text);
            self.starts_with_windows = startup::is_enabled();
        }
    }

    fn draw_appearance(&self, ui: &mut Ui, chosen: &mut Settings) {
        let default = Settings::default();
        let look = |settings: &Settings| {
            (
                settings.accent,
                settings.interface_font,
                settings.interface_size,
            )
        };
        let description = "The colors and the size of the program.";
        if draw_header(
            ui,
            "Appearance",
            description,
            look(chosen) != look(&default),
        ) {
            (chosen.accent, chosen.interface_font, chosen.interface_size) = look(&default);
        }
        self.draw_error(ui);
        draw_group(ui, "Accent color", |ui| {
            draw_accents(ui, &mut chosen.accent)
        });
        draw_group(ui, "Interface", |ui| {
            draw_row(ui, "Font", "Buttons, menus and settings", |ui| {
                ComboBox::from_id_salt("interface font")
                    .width(190.0)
                    .height(420.0)
                    .selected_text(chosen.interface_font.name)
                    .show_ui(ui, |ui| {
                        for &font in &self.interface_fonts {
                            ui.selectable_value(&mut chosen.interface_font, font, font.name);
                        }
                    });
            });
            draw_separator(ui);
            draw_row(ui, "Size", "Text, buttons and icons", |ui| {
                draw_sizes(ui, &mut chosen.interface_size);
            });
        });
    }

    fn draw_text_page(&self, ui: &mut Ui, chosen: &mut Settings) {
        let default = Settings::default();
        let is_changed = (chosen.font, chosen.size) != (default.font, default.size);
        let description = "How the translation looks on the card.";
        if draw_header(ui, "Translation text", description, is_changed) {
            (chosen.font, chosen.size) = (default.font, default.size);
        }
        self.draw_error(ui);
        draw_group(ui, "Text", |ui| {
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
        draw_group(ui, "Preview", |ui| {
            draw_preview(ui, self.settings.text_size())
        });
    }

    fn draw_translation(&self, ui: &mut Ui, chosen: &mut Settings) {
        let default = Settings::default();
        let values = |settings: &Settings| {
            (
                settings.language,
                settings.after_selecting,
                settings.correct,
            )
        };
        let is_changed = values(chosen) != values(&default);
        let description = "The translation is always into Arabic.";
        if draw_header(ui, "Translation", description, is_changed) {
            (chosen.language, chosen.after_selecting, chosen.correct) = values(&default);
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
        draw_group(ui, "Selection", |ui| {
            let description = "Starts when you release the mouse";
            draw_row(ui, "After selecting an area", description, |ui| {
                let name = AFTER_SELECTING
                    .iter()
                    .find(|(kind, ..)| *kind == chosen.after_selecting)
                    .map_or("", |(.., name)| name);
                ComboBox::from_id_salt("after selecting")
                    .width(180.0)
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        for (kind, _, name) in AFTER_SELECTING {
                            ui.selectable_value(&mut chosen.after_selecting, kind, name);
                        }
                    });
            });
        });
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
        let old = self.settings;
        let fonts = (chosen.font, chosen.interface_font);
        let font = if fonts == (old.font, old.interface_font) {
            theme::set_look(ctx, &chosen);
            Ok(())
        } else {
            chosen
                .load_font()
                .map(|font| theme::apply(ctx, &chosen, Some(font)))
        };
        if chosen.interface_size != old.interface_size {
            // These commands still use the old scale. The new one starts in the next frame.
            let change = chosen.interface_size.scale / old.interface_size.scale;
            let size = MIN_WINDOW_SIZE.map(|side| side * change).into();
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(size));
            // The window grows with its content, but not past the screen.
            let (is_maximized, monitor) = ctx.input(|input| {
                let window = input.viewport();
                (window.maximized == Some(true), window.monitor_size)
            });
            if !is_maximized {
                let size = ctx.viewport_rect().size() * change;
                let size = monitor.map_or(size, |monitor| size.min(monitor * 0.9));
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
            }
        }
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
        .fill(theme::PANEL)
        .stroke(Stroke::new(1.0, theme::PANEL_BORDER))
        .corner_radius(14)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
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

/// Marks what is chosen in a list, with the accent color.
fn draw_mark(ui: &Ui, rect: Rect) {
    let accent = theme::accent(ui);
    let border = Stroke::new(1.0, accent.gamma_multiply(0.55));
    let fill = accent.gamma_multiply(0.26);
    ui.painter().rect(rect, 9, fill, border, StrokeKind::Inside);
}

/// Draws a circle for each accent color, and one that opens a color picker.
fn draw_accents(ui: &mut Ui, accent: &mut Color32) {
    let is_custom = theme::ACCENTS.iter().all(|(_, color)| color != accent);
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        ui.add_space(ROW_PADDING - 8.0);
        ui.spacing_mut().item_spacing.x = 0.0;
        for (name, color) in theme::ACCENTS {
            if draw_swatch(ui, name, Some(color), *accent == color).clicked() {
                *accent = color;
            }
        }
        let custom = draw_swatch(ui, "Custom", None, is_custom);
        egui::Popup::from_toggle_button_response(&custom)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| draw_picker(ui, accent));
    });
    ui.add_space(10.0);
}

/// Draws a square of colors, and the hues below it. egui has a picker too, but its copy button
/// does nothing here.
fn draw_picker(ui: &mut Ui, color: &mut Color32) {
    let id = Id::unique("picker");
    // Kept, because black and gray have no hue of their own.
    let last: Option<Hsva> = ui.data(|data| data.get_temp(id));
    let shown = last
        .filter(|last| Color32::from(*last) == *color)
        .unwrap_or_else(|| Hsva::from(*color));
    let mut hsva = shown;

    ui.spacing_mut().item_spacing.y = 10.0;
    let hue = hsva.h;
    let shade = |x: f32, y: f32| Hsva::new(hue, x, 1.0 - y, 1.0).into();
    let position = vec2(hsva.s, 1.0 - hsva.v);
    if let Some(chosen) = draw_gradient(ui, vec2(220.0, 150.0), [16, 16], shade, position) {
        (hsva.s, hsva.v) = (chosen.x, 1.0 - chosen.y);
    }
    let rainbow = |x: f32, _: f32| Hsva::new(x, 1.0, 1.0, 1.0).into();
    let position = vec2(hue, 0.5);
    if let Some(chosen) = draw_gradient(ui, vec2(220.0, 16.0), [36, 1], rainbow, position) {
        hsva.h = chosen.x;
    }
    // Not each time: a color that is only shown must stay exactly as it is.
    if hsva != shown {
        *color = hsva.into();
    }
    ui.data_mut(|data| data.insert_temp(id, hsva));
}

/// Draws the colors that `color` gives for each place from (0, 0) to (1, 1), with a circle at
/// `position`. Returns the place under the mouse while the button is down.
fn draw_gradient(
    ui: &mut Ui,
    size: Vec2,
    cells: [u32; 2],
    color: impl Fn(f32, f32) -> Color32,
    position: Vec2,
) -> Option<Vec2> {
    let (rect, response) = ui.allocate_exact_size(size, Sense::CLICK | Sense::DRAG);
    let response = response.on_hover_cursor(CursorIcon::Crosshair);
    let [columns, rows] = cells;
    let mut mesh = Mesh::default();
    for row in 0..=rows {
        for column in 0..=columns {
            let place = vec2(column as f32 / columns as f32, row as f32 / rows as f32);
            mesh.colored_vertex(rect.min + place * size, color(place.x, place.y));
            if row < rows && column < columns {
                let corner = row * (columns + 1) + column;
                let below = corner + columns + 1;
                mesh.add_triangle(corner, corner + 1, below);
                mesh.add_triangle(corner + 1, below, below + 1);
            }
        }
    }
    let painter = ui.painter();
    painter.add(Shape::mesh(mesh));
    let center = rect.min + position * size;
    painter.circle(
        center,
        7.0,
        color(position.x, position.y),
        Stroke::new(2.0, theme::TEXT),
    );
    let mouse = response
        .is_pointer_button_down_on()
        .then(|| response.interact_pointer_pos())??;
    Some(((mouse - rect.min) / size).clamp(Vec2::ZERO, Vec2::splat(1.0)))
}

/// Draws a circle with a name. Without a color it has all of them.
fn draw_swatch(ui: &mut Ui, name: &str, color: Option<Color32>, chosen: bool) -> Response {
    const RADIUS: f32 = 17.0;
    let (rect, response) = ui.allocate_exact_size(vec2(62.0, 66.0), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, chosen, name));
    let ctx = ui.ctx();
    let hover = ctx.animate_bool(response.id.with("hover"), response.hovered());
    let choice = ctx.animate_bool_responsive(response.id.with("chosen"), chosen);

    let painter = ui.painter();
    let center = rect.center_top() + vec2(0.0, 24.0);
    let radius = RADIUS + hover * (1.0 - choice) * 1.5;
    match color {
        Some(color) => {
            painter.circle_filled(center, radius, color);
        }
        None => {
            painter.add(color_wheel(center, radius));
        }
    }
    painter.circle_stroke(center, radius, Stroke::new(1.0, theme::PANEL_BORDER));
    // The mouse and the keyboard have their own signs, so that both can be seen on a chosen one.
    let ring = theme::accent(ui).gamma_multiply(choice);
    painter.circle_stroke(center, RADIUS + 4.0, Stroke::new(2.0, ring));
    if response.has_focus() {
        painter.circle_stroke(center, RADIUS + 6.5, Stroke::new(1.5, theme::TEXT));
    }
    let check = color.map_or(theme::text_on(Color32::WHITE), theme::text_on);
    painter.text(
        center,
        Align2::CENTER_CENTER,
        "\u{e182}",
        theme::icon(17.0),
        check.gamma_multiply(choice),
    );
    painter.text(
        rect.center_top() + vec2(0.0, 57.0),
        Align2::CENTER_CENTER,
        name,
        FontId::proportional(12.5),
        theme::MUTED.lerp_to_gamma(theme::TEXT, choice.max(hover)),
    );
    response
}

/// A circle with every hue around a white middle.
fn color_wheel(center: Pos2, radius: f32) -> Shape {
    const PARTS: u32 = 48;
    let mut wheel = Mesh::default();
    wheel.colored_vertex(center, Color32::WHITE);
    for part in 0..=PARTS {
        let turn = part as f32 / PARTS as f32;
        let edge = center + Vec2::angled(turn * TAU) * radius;
        wheel.colored_vertex(edge, Hsva::new(turn, 0.75, 1.0, 1.0).into());
    }
    for part in 1..=PARTS {
        wheel.add_triangle(0, part, part + 1);
    }
    Shape::mesh(wheel)
}

/// Draws the sizes of the interface next to each other. The mark slides to the chosen one.
fn draw_sizes(ui: &mut Ui, size: &mut InterfaceSize) {
    const WIDTH: f32 = 62.0;
    let count = INTERFACE_SIZES.len() as f32;
    let (area, _) = ui.allocate_exact_size(vec2(WIDTH * count + 6.0, 34.0), Sense::hover());
    let border = Stroke::new(1.0, theme::PANEL_BORDER);
    ui.painter()
        .rect(area, 10, theme::PANEL, border, StrokeKind::Inside);
    let part = |index: f32| {
        let left_top = area.min + vec2(3.0 + index * WIDTH, 3.0);
        Rect::from_min_size(left_top, vec2(WIDTH, 28.0))
    };
    let index = INTERFACE_SIZES.iter().position(|other| other == size);
    let index = theme::glide(
        ui.ctx(),
        ui.scope_id().with("size"),
        index.unwrap_or(0) as f32,
    );
    draw_mark(ui, part(index));
    for (index, option) in INTERFACE_SIZES.into_iter().enumerate() {
        let rect = part(index as f32);
        let response = ui
            .interact(rect, ui.scope_id().with(option.name), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let chosen = option == *size;
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, chosen, option.name));
        if response.has_focus() {
            let ring = Stroke::new(1.5, theme::TEXT);
            ui.painter().rect_stroke(rect, 9, ring, StrokeKind::Inside);
        }
        let color = if chosen || response.hovered() {
            theme::TEXT
        } else {
            theme::MUTED
        };
        let font = FontId::proportional(13.0);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            option.name,
            font,
            color,
        );
        if response.clicked() {
            *size = option;
        }
    }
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
    let position = ui.ctx().animate_bool_responsive(response.id, *is_on);
    let hover = ui
        .ctx()
        .animate_bool(response.id.with("hover"), response.hovered());
    let off = theme::CONTROL.lerp_to_gamma(theme::DISABLED, 0.3 + 0.3 * hover);
    let fill = off.lerp_to_gamma(theme::accent(ui), position);
    painter.rect_filled(rect, 12, fill);
    if response.has_focus() {
        let ring = Stroke::new(1.5, theme::TEXT);
        painter.rect_stroke(rect.expand(2.0), 14, ring, StrokeKind::Outside);
    }
    let x = egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, position);
    let color = theme::MUTED.lerp_to_gamma(theme::on_accent(ui), position);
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
    ui.painter()
        .rect_filled(line, 0, theme::PANEL_BORDER.gamma_multiply(0.7));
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
    theme::floating_surface(ui.painter(), card, None, theme::accent(ui));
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
