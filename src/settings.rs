//! What the user can change, and the file that keeps it.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::arabic;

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

const DEFAULT_SIZE: f32 = 18.0;
pub const MIN_SIZE: f32 = 12.0;
pub const MAX_SIZE: f32 = 40.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub font: Font,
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

    pub fn save(self) -> Result<()> {
        write(&path()?, &self.to_json().to_string())
    }

    /// Reads the chosen font, or the default one if it is no longer installed.
    pub fn load_font(&self) -> Result<Vec<u8>> {
        arabic::load_font(self.font.file).or_else(|_| arabic::load_font(FONTS[0].file))
    }
}

/// The fonts that this computer has.
pub fn installed_fonts() -> Vec<Font> {
    FONTS
        .into_iter()
        .filter(|font| arabic::font_path(font.file).is_ok_and(|path| path.exists()))
        .collect()
}

fn path() -> Result<PathBuf> {
    let folder = std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?;
    Ok(PathBuf::from(folder).join(r"OCR Translator\settings.json"))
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
        };
        assert_eq!(Settings::parse(&settings.to_json().to_string()), settings);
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
