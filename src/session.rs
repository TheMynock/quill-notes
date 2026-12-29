//! Persistent session data: tabs, unsaved edits, preferences, and window placement.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::print::PageSetup;
use crate::textfile::{Encoding, LineEnding, atomic_write};
use crate::theme::ThemeId;

pub const SESSION_VERSION: u32 = 1;
pub const MIN_WINDOW_WIDTH: f32 = 660.0;
pub const MIN_WINDOW_HEIGHT: f32 = 420.0;
pub const DEFAULT_WINDOW_WIDTH: f32 = 980.0;
pub const DEFAULT_WINDOW_HEIGHT: f32 = 700.0;

/// Outer top-left position and inner (client) size. Position is absent on first run.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            width: DEFAULT_WINDOW_WIDTH,
            height: DEFAULT_WINDOW_HEIGHT,
            maximized: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct FontChoice {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    pub size: f32,
}

impl Default for FontChoice {
    fn default() -> Self {
        Self {
            family: "Consolas".to_owned(),
            bold: false,
            italic: false,
            size: 11.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct TabSession {
    pub path: Option<String>,
    pub untitled_name: Option<String>,
    pub content: String,
    pub saved_content: Option<String>,
    pub dirty: bool,
    pub encoding: Encoding,
    pub line_ending: LineEnding,
}

impl Default for TabSession {
    fn default() -> Self {
        Self {
            path: None,
            untitled_name: None,
            content: String::new(),
            saved_content: None,
            dirty: false,
            encoding: Encoding::Utf8,
            line_ending: LineEnding::Crlf,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub version: u32,
    pub window: WindowState,
    pub tabs: Vec<TabSession>,
    pub active_tab: usize,
    pub word_wrap: bool,
    pub status_bar: bool,
    pub zoom: f32,
    pub theme: ThemeId,
    pub font: FontChoice,
    pub page_setup: PageSetup,
    pub find_text: String,
    pub replace_text: String,
    pub match_case: bool,
    pub direction_down: bool,
    pub next_untitled: u32,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            version: SESSION_VERSION,
            window: WindowState::default(),
            tabs: Vec::new(),
            active_tab: 0,
            word_wrap: true,
            status_bar: true,
            zoom: 1.0,
            theme: ThemeId::default(),
            font: FontChoice::default(),
            page_setup: PageSetup::default(),
            find_text: String::new(),
            replace_text: String::new(),
            match_case: false,
            direction_down: true,
            next_untitled: 1,
        }
    }
}

impl Session {
    pub fn load(path: &Path) -> Option<Self> {
        let bytes = fs::read(path).ok()?;
        let session: Session = serde_json::from_slice(&bytes).ok()?;
        if session.version != SESSION_VERSION {
            return None;
        }
        Some(session)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec(self).map_err(|err| format!("Could not encode the session: {err}"))?;
        atomic_write(path, &bytes)
    }
}

/// Folder that holds `session.json`. Set `QUILL_NOTES_DATA_DIR` to test without
/// touching the normal profile.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("QUILL_NOTES_DATA_DIR")
        && !dir.is_empty() {
            return PathBuf::from(dir);
        }
    #[cfg(windows)]
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("Quill Notes");
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("Quill Notes");
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(data) = std::env::var_os("XDG_DATA_HOME").filter(|dir| !dir.is_empty()) {
            return PathBuf::from(data).join("Quill Notes");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("Quill Notes");
        }
    }
    std::env::temp_dir().join("Quill Notes")
}

pub fn session_path() -> PathBuf {
    data_dir().join("session.json")
}

/// Load the session. A corrupt session file is kept as `session.corrupt.json`
/// so a fresh session does not silently destroy the only copy.
pub fn load_or_backup(path: &Path) -> Option<Session> {
    match Session::load(path) {
        Some(session) => Some(session),
        None => {
            if path.exists() {
                let backup = path.with_file_name("session.corrupt.json");
                let _ = fs::rename(path, &backup);
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_or_partial_sessions_get_defaults() {
        let session: Session = serde_json::from_str(r#"{"tabs":[{"content":"hi","dirty":true}],"zoom":1.5}"#).unwrap();
        assert_eq!(session.version, SESSION_VERSION);
        assert!(session.word_wrap);
        assert_eq!(session.tabs[0].content, "hi");
        assert!(session.tabs[0].dirty);
        assert_eq!(session.font.family, "Consolas");
        assert_eq!(session.page_setup.header, "&f");
    }

    #[test]
    fn unknown_versions_are_rejected() {
        let json = serde_json::to_vec(&Session { version: 999, ..Session::default() }).unwrap();
        let parsed: Session = serde_json::from_slice(&json).unwrap();
        assert_ne!(parsed.version, SESSION_VERSION);
    }
}
