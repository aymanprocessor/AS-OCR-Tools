//! What the user can change, and the file that keeps it.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use eframe::egui::Color32;
use serde_json::{Value, json};

use crate::hotkey::Hotkey;
use crate::popup::Kind;
use crate::{arabic, theme, translate};

/// A font that comes with Windows or Office and has Arabic letters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Font {
    pub name: &'static str,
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

/// A font of the interface: menus, buttons and settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InterfaceFont {
    pub name: &'static str,
    /// The regular and the bold file in the Windows fonts folder. `None` for Inter, which is part
    /// of the program.
    pub files: Option<[&'static str; 2]>,
}

const fn interface(name: &'static str, regular: &'static str, bold: &'static str) -> InterfaceFont {
    InterfaceFont {
        name,
        files: Some([regular, bold]),
    }
}

/// The first one is the default.
const INTERFACE_FONTS: [InterfaceFont; 8] = [
    interface("Segoe UI", "segoeui.ttf", "seguisb.ttf"),
    InterfaceFont {
        name: "Inter",
        files: None,
    },
    interface("Calibri", "calibri.ttf", "calibrib.ttf"),
    interface("Tahoma", "tahoma.ttf", "tahomabd.ttf"),
    interface("Verdana", "verdana.ttf", "verdanab.ttf"),
    interface("Trebuchet MS", "trebuc.ttf", "trebucbd.ttf"),
    interface("Arial", "arial.ttf", "arialbd.ttf"),
    interface("Consolas", "consola.ttf", "consolab.ttf"),
];

/// The size of everything in the interface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InterfaceSize {
    pub name: &'static str,
    pub scale: f32,
}

const fn interface_size(name: &'static str, scale: f32) -> InterfaceSize {
    InterfaceSize { name, scale }
}

pub const INTERFACE_SIZES: [InterfaceSize; 4] = [
    interface_size("Small", 0.9),
    DEFAULT_INTERFACE_SIZE,
    interface_size("Large", 1.15),
    interface_size("Larger", 1.3),
];
const DEFAULT_INTERFACE_SIZE: InterfaceSize = interface_size("Default", 1.0);

/// What starts by itself once an area is selected, its name in the file, and its name in the
/// settings window. `None` only shows the toolbar. The first one is the default.
pub const AFTER_SELECTING: [(Option<Kind>, &str, &str); 3] = [
    (Some(Kind::Bubble), "bubble", "Translate bubble"),
    (Some(Kind::Text), "text", "Translate text"),
    (None, "toolbar", "Show the toolbar only"),
];

const DEFAULT_SIZE: f32 = 18.0;
pub const MIN_SIZE: f32 = 12.0;
pub const MAX_SIZE: f32 = 40.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// The font of the translation.
    pub font: Font,
    /// In points.
    pub size: f32,
    /// Opens the selection from any program.
    pub hotkey: Hotkey,
    /// One of `AFTER_SELECTING`.
    pub after_selecting: Option<Kind>,
    /// Whether the translation of a bubble is checked in the background.
    pub correct: bool,
    /// The Tesseract code of the language to translate from.
    pub language: &'static str,
    pub accent: Color32,
    pub interface_font: InterfaceFont,
    pub interface_size: InterfaceSize,
    /// Whether the program looks for a new version by itself.
    pub check_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            font: FONTS[0],
            size: DEFAULT_SIZE,
            hotkey: Hotkey::default(),
            after_selecting: AFTER_SELECTING[0].0,
            correct: true,
            language: translate::SOURCES[0].0,
            accent: theme::ACCENTS[0].1,
            interface_font: INTERFACE_FONTS[0],
            interface_size: DEFAULT_INTERFACE_SIZE,
            check_updates: true,
        }
    }
}

impl Settings {
    /// Reads the saved settings. What is missing or wrong gets its default value.
    pub fn load() -> Self {
        Self::read().unwrap_or_default()
    }

    /// Like `load()`, but `None` when there is no file or when it cannot be read.
    pub fn read() -> Option<Self> {
        let text = std::fs::read_to_string(path().ok()?).ok()?;
        Some(Self::parse(&text))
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
            hotkey: saved["hotkey"]
                .as_str()
                .and_then(Hotkey::parse)
                .unwrap_or(default.hotkey),
            after_selecting: AFTER_SELECTING
                .into_iter()
                .find(|(_, name, _)| saved["after_selecting"] == *name)
                .map_or(default.after_selecting, |(kind, ..)| kind),
            correct: saved["correct"].as_bool().unwrap_or(default.correct),
            language: translate::SOURCES
                .into_iter()
                .map(|(code, _)| code)
                .find(|code| saved["language"] == *code)
                .unwrap_or(default.language),
            accent: saved["accent"]
                .as_str()
                .and_then(|text| Color32::from_hex(text).ok())
                .map_or(default.accent, |color| color.to_opaque()),
            check_updates: saved["check_updates"]
                .as_bool()
                .unwrap_or(default.check_updates),
            interface_font: INTERFACE_FONTS
                .into_iter()
                .find(|font| saved["interface_font"] == font.name)
                .unwrap_or(default.interface_font),
            interface_size: INTERFACE_SIZES
                .into_iter()
                .find(|size| saved["interface_size"] == size.name)
                .unwrap_or(default.interface_size),
        }
    }

    fn to_json(self) -> Value {
        let after_selecting = AFTER_SELECTING
            .into_iter()
            .find(|(kind, ..)| *kind == self.after_selecting)
            .map(|(_, name, _)| name);
        json!({
            "font": self.font.name,
            "size": self.size,
            "hotkey": self.hotkey.to_string(),
            "after_selecting": after_selecting,
            "correct": self.correct,
            "language": self.language,
            "accent": self.accent.to_hex(),
            "interface_font": self.interface_font.name,
            "interface_size": self.interface_size.name,
            "check_updates": self.check_updates,
        })
    }

    pub fn save(self) -> Result<()> {
        write(&path()?, &self.to_json().to_string())
    }

    /// The size of the translation for egui, which enlarges it together with the interface.
    pub fn text_size(&self) -> f32 {
        self.size / self.interface_size.scale
    }

    /// Reads the chosen font, or the default one if it is no longer installed.
    pub fn load_font(&self) -> Result<Vec<u8>> {
        arabic::load_font(self.font.file).or_else(|_| arabic::load_font(FONTS[0].file))
    }
}

/// The fonts for the translation that this computer has.
pub fn installed_fonts() -> Vec<Font> {
    FONTS
        .into_iter()
        .filter(|font| arabic::font_path(font.file).is_ok_and(|path| path.exists()))
        .collect()
}

/// The fonts for the interface that this computer has.
pub fn installed_interface_fonts() -> Vec<InterfaceFont> {
    INTERFACE_FONTS
        .into_iter()
        .filter(|font| {
            font.files
                .into_iter()
                .flatten()
                .all(|file| arabic::font_path(file).is_ok_and(|path| path.exists()))
        })
        .collect()
}

fn path() -> Result<PathBuf> {
    let folder = std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?;
    Ok(PathBuf::from(folder).join(r"AS OCR Tools\settings.json"))
}

/// Replaces the file in one step, so that another process never reads half of it.
fn write(path: &Path, text: &str) -> Result<()> {
    let new = path.with_extension("new");
    path.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&new, text))
        .and_then(|()| std::fs::rename(&new, path))
        .with_context(|| format!("could not write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_settings_come_back() {
        let settings = Settings {
            font: FONTS[4],
            size: 25.0,
            hotkey: Hotkey::parse("Alt+Shift+F2").unwrap(),
            after_selecting: None,
            correct: false,
            language: "spa",
            accent: Color32::from_rgb(1, 2, 254),
            interface_font: INTERFACE_FONTS[1],
            interface_size: INTERFACE_SIZES[3],
            check_updates: false,
        };
        assert_eq!(Settings::parse(&settings.to_json().to_string()), settings);
    }

    #[test]
    fn every_action_after_selecting_comes_back() {
        for (after_selecting, ..) in AFTER_SELECTING {
            let settings = Settings {
                after_selecting,
                ..Settings::default()
            };
            assert_eq!(Settings::parse(&settings.to_json().to_string()), settings);
        }
    }

    #[test]
    fn saving_twice_keeps_only_the_last_file() {
        let folder = std::env::temp_dir().join(format!("ocr-settings-{}", std::process::id()));
        let path = folder.join("settings.json");
        write(&path, "old").unwrap();
        write(&path, "new").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn wrong_values_get_their_default() {
        for text in [
            "",
            "{",
            "[]",
            "{}",
            r#"{"font":"Comic Sans","size":"big"}"#,
            r#"{"hotkey":"T","correct":"no","language":"ara"}"#,
            r#"{"after_selecting":"save"}"#,
            r#"{"after_selecting":null}"#,
            r##"{"accent":"#12","interface_font":"Comic Sans","interface_size":2,"check_updates":1}"##,
        ] {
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
            ..Settings::default()
        };
        assert_eq!(
            settings.load_font().unwrap(),
            Settings::default().load_font().unwrap()
        );
    }
}
