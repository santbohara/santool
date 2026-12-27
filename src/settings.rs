//! Preferences. Only what is listed here is ever written to disk.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub close_to_tray: bool,
    pub clear_on_hide: bool,
    /// Minutes without use before everything is cleared; 0 is never.
    pub clear_after: u32,
    pub detect_clipboard: bool,
    pub private_copy: bool,
    pub global_shortcut: bool,
    /// How a picked color is written: a name from `color::FORMATS`.
    pub color_format: String,
    /// Whether to show the color under the pointer, where the desktop allows it.
    pub color_preview: bool,
    /// Whether to show a picked color in every format, and not only copy it.
    pub color_details: bool,
    pub color_shortcut: bool,
    /// The languages to look for in text on the screen, by the names that
    /// Tesseract gives them. Empty means English and Nepali.
    pub text_languages: Vec<String>,
    pub text_shortcut: bool,
    pub favourites: Vec<String>,
    pub wrap: bool,
    /// Whether the list of tools is shown, when the window is wide enough for it.
    pub sidebar: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "system".into(),
            close_to_tray: true,
            clear_on_hide: false,
            clear_after: 0,
            detect_clipboard: true,
            private_copy: false,
            global_shortcut: false,
            color_format: "hex".into(),
            color_preview: true,
            color_details: false,
            color_shortcut: false,
            text_languages: vec![],
            text_shortcut: false,
            favourites: vec![],
            wrap: true,
            sidebar: true,
        }
    }
}

fn config_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

impl Settings {
    pub fn load() -> Self {
        config_dir()
            .and_then(|d| std::fs::read(d.join("santool/settings.json")).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) -> std::io::Result<()> {
        let d = config_dir()
            .ok_or(std::io::ErrorKind::NotFound)?
            .join("santool");
        std::fs::create_dir_all(&d)?;
        let tmp = d.join("settings.json.new");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, d.join("settings.json"))
    }
}

fn autostart_file() -> Option<PathBuf> {
    config_dir().map(|d| d.join(format!("autostart/{}.desktop", crate::APP_ID)))
}
pub fn autostart() -> bool {
    autostart_file().is_some_and(|f| f.exists())
}
pub fn set_autostart(on: bool) -> std::io::Result<()> {
    let f = autostart_file().ok_or(std::io::ErrorKind::NotFound)?;
    if on {
        if let Some(d) = f.parent() {
            std::fs::create_dir_all(d)?;
        }
        // An AppImage isn't on the PATH, so start the file itself.
        let program = std::env::var("APPIMAGE").map_or("santool".into(), |p| {
            format!("\"{}\"", p.replace(['"', '\\', '`', '$'], ""))
        });
        std::fs::write(
            f,
            format!(
                "[Desktop Entry]\nType=Application\nName=Santool\nExec={program} gui --hidden\nIcon=local.Santool\n"
            ),
        )
    } else if f.exists() {
        std::fs::remove_file(f)
    } else {
        Ok(())
    }
}
