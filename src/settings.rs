//! The font of the translation: a small file, and the window that changes it.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use eframe::egui::{
    self, Button, Color32, ComboBox, FontDefinitions, Frame, Key, Sense, Slider, Stroke,
    ViewportBuilder, ViewportCommand, vec2,
};
use serde_json::{Value, json};

use crate::arabic;

/// A font that comes with Windows or Office and has Arabic letters.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Font {
    name: &'static str,
    /// Its name in the Windows fonts folder.
    file: &'static str,
}

const fn font(name: &'static str, file: &'static str) -> Font {
    Font { name, file }
}

/// The first one is the default, and stands in for a font that has been removed.
const FONTS: [Font; 14] = [
    font("Segoe UI", "segoeui.ttf"),
    font("Segoe UI Bold", "segoeuib.ttf"),
    font("Dubai", "DUBAI-REGULAR.TTF"),
    font("Dubai Bold", "DUBAI-BOLD.TTF"),
    font("Sakkal Majalla", "majalla.ttf"),
    font("Sakkal Majalla Bold", "majallab.ttf"),
    font("Tahoma", "tahoma.ttf"),
    font("Tahoma Bold", "tahomabd.ttf"),
    font("Arial", "arial.ttf"),
    font("Calibri", "calibri.ttf"),
    font("Calibri Bold", "calibrib.ttf"),
    font("Times New Roman", "times.ttf"),
    font("Simplified Arabic", "simpo.ttf"),
    font("Traditional Arabic", "trado.ttf"),
];

const DEFAULT_SIZE: f32 = 18.0;
const MIN_SIZE: f32 = 12.0;
const MAX_SIZE: f32 = 40.0;

/// Mixes Arabic, a number and a name, like a real bubble.
const PREVIEW: &str = "أسرع! بقيت 5 دقائق فقط... هل أنت مستعد؟";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    font: Font,
    /// In points.
    pub size: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            font: FONTS[0],
            size: DEFAULT_SIZE,
        }
    }
}

impl Settings {
    /// Reads the saved settings. What is missing or wrong gets its default value.
    pub fn load() -> Self {
        path()
            .and_then(|path| Ok(std::fs::read_to_string(path)?))
            .map_or_else(|_| Self::default(), |text| Self::parse(&text))
    }

    fn parse(text: &str) -> Self {
        let saved: Value = serde_json::from_str(text).unwrap_or_default();
        let default = Self::default();
        Self {
            font: FONTS
                .into_iter()
                .find(|font| saved["font"] == font.name)
                .unwrap_or(default.font),
            size: saved["size"]
                .as_f64()
                .map_or(default.size, |size| (size as f32).clamp(MIN_SIZE, MAX_SIZE)),
        }
    }

    fn to_json(self) -> Value {
        json!({ "font": self.font.name, "size": self.size })
    }

    fn save(self) -> Result<()> {
        write(&path()?, &self.to_json().to_string())
    }

    /// Reads the chosen font, or the default one if it is no longer installed.
    pub fn load_font(&self) -> Result<Vec<u8>> {
        arabic::load_font(self.font.file).or_else(|_| arabic::load_font(FONTS[0].file))
    }
}

fn path() -> Result<PathBuf> {
    let folder = std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?;
    Ok(PathBuf::from(folder).join(r"OCR Translator\settings.json"))
}

fn write(path: &Path, text: &str) -> Result<()> {
    path.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(path, text))
        .with_context(|| format!("could not write {}", path.display()))
}

/// Shows the settings window until the user saves or cancels.
pub fn show_window() -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([460.0, 325.0])
            .with_resizable(false)
            .with_maximize_button(false),
        renderer: eframe::Renderer::Glow,
        centered: true,
        ..Default::default()
    };
    let draft = Settings::load();
    let fonts = FONTS
        .into_iter()
        .filter(|font| arabic::font_path(font.file).is_ok_and(|path| path.exists()))
        .collect();
    // Without any font there is nothing to choose or to preview.
    let font = draft.load_font()?;
    eframe::run_native(
        "OCR Translator settings",
        options,
        Box::new(|creation| {
            creation.egui_ctx.set_theme(egui::Theme::Light);
            set_font(&creation.egui_ctx, font);
            Ok(Box::new(Window {
                draft,
                fonts,
                error: None,
            }))
        }),
    )
    .map_err(|error| anyhow!("the settings window failed: {error}"))
}

fn set_font(ctx: &egui::Context, font: Vec<u8>) {
    let mut fonts = FontDefinitions::default();
    arabic::add_font(&mut fonts, font);
    ctx.set_fonts(fonts);
}

struct Window {
    draft: Settings,
    /// The installed ones.
    fonts: Vec<Font>,
    error: Option<String>,
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let (enter, escape) = ui.input(|input| {
            (
                input.key_pressed(Key::Enter),
                input.key_pressed(Key::Escape),
            )
        });
        // An open list uses these keys itself.
        let is_list_open = egui::Popup::is_any_open(ui.ctx());
        let mut save = enter && !is_list_open;
        let mut close = escape && !is_list_open;

        ui.painter()
            .rect_filled(ui.max_rect(), 0, Color32::from_gray(248));
        Frame::new().inner_margin(20).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            self.draw_choices(ui);
            self.draw_preview(ui);
            ui.horizontal(|ui| {
                let size = vec2(84.0, 30.0);
                save |= ui.add(Button::new("Save").min_size(size)).clicked();
                close |= ui.add(Button::new("Cancel").min_size(size)).clicked();
                if ui.add(Button::new("Reset").min_size(size)).clicked() {
                    self.change(ui.ctx(), Settings::default());
                }
            });
            if let Some(error) = &self.error {
                ui.colored_label(Color32::from_rgb(185, 28, 28), error);
            }
        });

        if save {
            match self.draft.save() {
                Ok(()) => close = true,
                Err(error) => self.error = Some(format!("{error:#}")),
            }
        }
        if close {
            ui.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

impl Window {
    fn draw_choices(&mut self, ui: &mut egui::Ui) {
        let mut chosen = self.draft;
        ui.horizontal(|ui| {
            ui.add_sized([40.0, 20.0], egui::Label::new("Font"));
            ComboBox::from_id_salt("font")
                .width(220.0)
                .height(320.0)
                .selected_text(chosen.font.name)
                .show_ui(ui, |ui| {
                    for &font in &self.fonts {
                        ui.selectable_value(&mut chosen.font, font, font.name);
                    }
                });
        });
        ui.horizontal(|ui| {
            ui.add_sized([40.0, 20.0], egui::Label::new("Size"));
            ui.spacing_mut().slider_width = 260.0;
            ui.add(
                Slider::new(&mut chosen.size, MIN_SIZE..=MAX_SIZE)
                    .step_by(1.0)
                    .fixed_decimals(0),
            );
        });
        if chosen != self.draft {
            self.change(ui.ctx(), chosen);
        }
    }

    /// Changes the draft. A new font shows from the next frame.
    fn change(&mut self, ctx: &egui::Context, chosen: Settings) {
        if chosen.font != self.draft.font {
            match chosen.load_font() {
                Ok(font) => set_font(ctx, font),
                Err(error) => self.error = Some(format!("{error:#}")),
            }
        }
        self.draft = chosen;
        ctx.request_repaint();
    }

    fn draw_preview(&self, ui: &mut egui::Ui) {
        let (card, _) = ui.allocate_exact_size(vec2(ui.available_width(), 160.0), Sense::hover());
        // Text that is too tall for the preview is cut.
        let painter = ui.painter().with_clip_rect(card);
        painter.rect(
            card,
            8,
            Color32::WHITE,
            Stroke::new(1.0, Color32::from_gray(215)),
            egui::StrokeKind::Inside,
        );
        let inside = card.shrink(14.0);
        arabic::layout(&painter, PREVIEW, self.draft.size, inside.width()).draw(
            &painter,
            inside.right_top(),
            Color32::from_gray(30),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_settings_come_back() {
        let settings = Settings {
            font: FONTS[4],
            size: 25.0,
        };
        assert_eq!(Settings::parse(&settings.to_json().to_string()), settings);
    }

    #[test]
    fn wrong_values_get_their_default() {
        for text in ["", "{", "[]", "{}", r#"{"font":"Comic Sans","size":"big"}"#] {
            assert_eq!(Settings::parse(text), Settings::default(), "{text}");
        }
        let half = Settings::parse(r#"{"font":"Tahoma","size":null}"#);
        assert_eq!((half.font.name, half.size), ("Tahoma", DEFAULT_SIZE));
    }

    #[test]
    fn size_stays_in_its_limits() {
        assert_eq!(Settings::parse(r#"{"size":1}"#).size, MIN_SIZE);
        assert_eq!(Settings::parse(r#"{"size":900}"#).size, MAX_SIZE);
    }

    #[test]
    fn removed_font_falls_back_to_the_default() {
        let settings = Settings {
            font: font("Removed", "no such font.ttf"),
            size: DEFAULT_SIZE,
        };
        assert_eq!(
            settings.load_font().unwrap(),
            Settings::default().load_font().unwrap()
        );
    }
}
