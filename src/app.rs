//! The Quill Notes window: menus, tabs, editor, dialogs, and session autosave.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::Local;
use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{
    self, Align, Align2, Button, Color32, ComboBox, Context, CornerRadius, FontFamily, FontId,
    Frame, Grid, Id, Key, KeyboardShortcut, Label, Layout, Margin, Modifiers, RichText, ScrollArea,
    Sense, Stroke, TextEdit, TextStyle, Ui, Vec2,
};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle,
    RawWindowHandle, WindowHandle,
};

use crate::fonts::{EDITOR_FAMILY, FontCatalog};
use crate::print::{self, PageSetup};
use crate::search;
use crate::session::{
    FontChoice, MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, SESSION_VERSION, Session, TabSession,
    WindowState,
};
use crate::textfile::{self, Encoding, LineEnding};
use crate::theme::{self, ThemeId};
const AUTOSAVE_DELAY: Duration = Duration::from_millis(450);
const UNDO_COALESCE: Duration = Duration::from_millis(700);
const MAX_UNDO_STATES: usize = 100;
const MAX_UNDO_CHARS: usize = 24_000_000;
const ZOOM_MIN: f32 = 0.5;
const ZOOM_MAX: f32 = 3.0;
/// Font sizes are stored in points (like Notepad); egui draws in logical pixels.
const POINTS_TO_PX: f32 = 96.0 / 72.0;

fn save_path_id() -> Id {
    Id::unique("quill_save_path")
}
fn goto_input_id() -> Id {
    Id::unique("quill_goto_input")
}
fn font_filter_id() -> Id {
    Id::unique("quill_font_filter")
}
fn find_input_id() -> Id {
    Id::unique("quill_find_input")
}
fn replace_input_id() -> Id {
    Id::unique("quill_replace_input")
}
fn header_input_id() -> Id {
    Id::unique("quill_page_header")
}
fn footer_input_id() -> Id {
    Id::unique("quill_page_footer")
}

// ---------------------------------------------------------------------------
// Actions and dialogs
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    NewTab,
    Open,
    Save,
    SaveAs,
    PageSetup,
    Print,
    Exit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    Find,
    FindNext,
    FindPrevious,
    Replace,
    GoTo,
    SelectAll,
    TimeDate,
    ToggleWordWrap,
    Font,
    ToggleStatusBar,
    SetTheme(ThemeId),
    ZoomIn,
    ZoomOut,
    ZoomReset,
    NextTab,
    PreviousTab,
    CloseTab,
    About,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SearchAction {
    FindNext,
    FindPrevious,
    ReplaceOne,
    ReplaceAll,
}

#[derive(Clone, Debug, Default)]
struct FindPrefs {
    find_text: String,
    replace_text: String,
    match_case: bool,
    direction_down: bool,
}

struct FindUi {
    prefs: FindPrefs,
    replace_mode: bool,
    message: Option<(String, bool)>,
    just_opened: bool,
}

struct SaveAsState {
    tab_id: u64,
    path_input: String,
    encoding: Encoding,
    line_ending: LineEnding,
    close_after_save: bool,
    error: Option<String>,
    confirm_overwrite: bool,
    focus: bool,
}

struct FontDialogState {
    family: String,
    bold: bool,
    italic: bool,
    size: f32,
    filter: String,
    error: Option<String>,
    changed: bool,
}

impl FontDialogState {
    fn choice(&self) -> FontChoice {
        FontChoice {
            family: self.family.clone(),
            bold: self.bold,
            italic: self.italic,
            size: self.size,
        }
    }
}

struct GoToState {
    input: String,
    error: Option<String>,
    focus: bool,
}

struct PageSetupState {
    setup: PageSetup,
    error: Option<String>,
}

enum Modal {
    SaveAs(SaveAsState),
    Font(FontDialogState),
    GoTo(GoToState),
    PageSetup(PageSetupState),
    ConfirmClose { tab_id: u64, name: String },
    About,
    Notice { title: String, message: String },
}

// ---------------------------------------------------------------------------
// Tabs and undo snapshots
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct CursorSel {
    primary: usize,
    secondary: usize,
}

impl CursorSel {
    fn caret(index: usize) -> Self {
        Self { primary: index, secondary: index }
    }

    fn sorted(self) -> (usize, usize) {
        if self.primary <= self.secondary {
            (self.primary, self.secondary)
        } else {
            (self.secondary, self.primary)
        }
    }

    fn clamped(self, text: &str) -> Self {
        self.clamped_to(text.chars().count())
    }

    fn clamped_to(self, len: usize) -> Self {
        Self {
            primary: self.primary.min(len),
            secondary: self.secondary.min(len),
        }
    }
}

struct UndoState {
    content: String,
    cursor: CursorSel,
}

struct Tab {
    id: u64,
    path: Option<PathBuf>,
    untitled_name: Option<String>,
    content: String,
    saved_content: String,
    dirty: bool,
    encoding: Encoding,
    line_ending: LineEnding,
    undo: Vec<UndoState>,
    undo_chars: usize,
    redo: Vec<UndoState>,
    last_undo_time: Option<Instant>,
    /// Cursor left by the last joined edit. Typing at another spot starts a
    /// new undo group even when it happens right away.
    last_edit_cursor: Option<CursorSel>,
    live_cursor: CursorSel,
    pending_cursor: Option<CursorSel>,
    jump_scroll: bool,
    /// Cached character count of `content`, kept for selection and caret math.
    char_len: usize,
    /// Changed with every text edit, to invalidate the line/column cache.
    content_version: u64,
    line_col_cache: Option<(u64, usize, usize, usize)>,
}

impl Tab {
    fn blank(id: u64, name: String) -> Self {
        Self {
            id,
            path: None,
            untitled_name: Some(name),
            content: String::new(),
            saved_content: String::new(),
            dirty: false,
            encoding: Encoding::Utf8,
            line_ending: LineEnding::Crlf,
            undo: Vec::new(),
            undo_chars: 0,
            redo: Vec::new(),
            last_undo_time: None,
            last_edit_cursor: None,
            live_cursor: CursorSel::default(),
            pending_cursor: Some(CursorSel::caret(0)),
            jump_scroll: false,
            char_len: 0,
            content_version: 0,
            line_col_cache: None,
        }
    }

    fn from_session(id: u64, saved: TabSession) -> Self {
        let (saved_content, dirty) = if saved.dirty {
            let baseline = saved.saved_content.unwrap_or_else(|| saved.content.clone());
            let dirty = baseline != saved.content;
            (baseline, dirty)
        } else {
            (saved.content.clone(), false)
        };
        let char_len = saved.content.chars().count();
        Self {
            id,
            path: saved.path.map(PathBuf::from),
            untitled_name: saved.untitled_name,
            content: saved.content,
            saved_content,
            dirty,
            encoding: saved.encoding,
            line_ending: saved.line_ending,
            undo: Vec::new(),
            undo_chars: 0,
            redo: Vec::new(),
            last_undo_time: None,
            last_edit_cursor: None,
            live_cursor: CursorSel::default(),
            pending_cursor: Some(CursorSel::caret(0)),
            jump_scroll: false,
            char_len,
            content_version: 0,
            line_col_cache: None,
        }
    }

    fn display_name(&self) -> Cow<'_, str> {
        if let Some(path) = &self.path {
            if let Some(name) = path.file_name() {
                let name = name.to_string_lossy();
                if !name.is_empty() {
                    return name;
                }
            }
            let full = path.to_string_lossy();
            if !full.is_empty() {
                return full;
            }
        }
        Cow::Borrowed(self.untitled_name.as_deref().unwrap_or("Untitled"))
    }

    fn tooltip(&self) -> String {
        match &self.path {
            Some(path) => path.display().to_string(),
            None => "Not saved yet".to_owned(),
        }
    }

    fn editor_id(&self) -> Id {
        Id::unique(("quill_editor", self.id))
    }

    fn selection(&self) -> (usize, usize) {
        let len = self.char_len;
        let (start, end) = self.live_cursor.sorted();
        (start.min(len), end.min(len))
    }

    /// Update cached size data after the text changes.
    fn refresh_len(&mut self) {
        self.char_len = self.content.chars().count();
        self.content_version = self.content_version.wrapping_add(1);
        self.line_col_cache = None;
    }

    /// Caret line and column, computed only when the text or caret moved.
    fn line_col(&mut self) -> (usize, usize) {
        let primary = self.live_cursor.primary;
        if let Some((version, cursor, line, col)) = self.line_col_cache
            && version == self.content_version && cursor == primary {
                return (line, col);
            }
        let (line, col) = textfile::line_col(&self.content, primary);
        self.line_col_cache = Some((self.content_version, primary, line, col));
        (line, col)
    }

    /// Make the next edit start a new undo group.
    fn end_undo_group(&mut self) {
        self.last_undo_time = None;
        self.last_edit_cursor = None;
    }

    fn push_undo(&mut self, snapshot: UndoState) {
        self.undo_chars = self.undo_chars.saturating_add(snapshot.content.len());
        self.undo.push(snapshot);
        while self.undo.len() > 1
            && (self.undo.len() > MAX_UNDO_STATES || self.undo_chars > MAX_UNDO_CHARS)
        {
            let removed = self.undo.remove(0);
            self.undo_chars = self.undo_chars.saturating_sub(removed.content.len());
        }
    }

    /// Snapshot the current text, replace a character range, and place the caret.
    fn edit_range(&mut self, start: usize, end: usize, replacement: &str, caret: usize) {
        let len = self.char_len;
        let start = start.min(len);
        let end = end.max(start).min(len);
        let before = UndoState {
            content: self.content.clone(),
            cursor: self.live_cursor.clamped_to(len),
        };
        self.push_undo(before);
        let byte_start = char_to_byte(&self.content, start);
        let byte_end = char_to_byte(&self.content, end);
        self.content.replace_range(byte_start..byte_end, replacement);
        self.refresh_len();
        let new_cursor = CursorSel::caret(caret.min(self.char_len));
        self.live_cursor = new_cursor;
        self.pending_cursor = Some(new_cursor);
        self.redo.clear();
        self.end_undo_group();
        self.jump_scroll = true;
        self.dirty = self.content != self.saved_content;
    }

    fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.undo_chars = self.undo_chars.saturating_sub(previous.content.len());
        let current = UndoState {
            content: std::mem::replace(&mut self.content, previous.content),
            cursor: self.live_cursor.clamped_to(self.char_len),
        };
        self.redo.push(current);
        self.refresh_len();
        let cursor = previous.cursor.clamped_to(self.char_len);
        self.live_cursor = cursor;
        self.pending_cursor = Some(cursor);
        self.end_undo_group();
        self.jump_scroll = true;
        self.dirty = self.content != self.saved_content;
        true
    }

    fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        let current = UndoState {
            content: std::mem::replace(&mut self.content, next.content),
            cursor: self.live_cursor.clamped_to(self.char_len),
        };
        self.push_undo(current);
        self.refresh_len();
        let cursor = next.cursor.clamped_to(self.char_len);
        self.live_cursor = cursor;
        self.pending_cursor = Some(cursor);
        self.end_undo_group();
        self.jump_scroll = true;
        self.dirty = self.content != self.saved_content;
        true
    }
}

fn char_to_byte(text: &str, char_index: usize) -> usize {
    if char_index == 0 {
        return 0;
    }
    text.char_indices()
        .nth(char_index)
        .map(|(byte, _)| byte)
        .unwrap_or(text.len())
}

// ---------------------------------------------------------------------------
// Native parent window wrapper (for owned file and print dialogs)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct ParentWindow {
    window: RawWindowHandle,
    display: RawDisplayHandle,
}

impl HasWindowHandle for ParentWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        unsafe { Ok(WindowHandle::borrow_raw(self.window)) }
    }
}

impl HasDisplayHandle for ParentWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        unsafe { Ok(DisplayHandle::borrow_raw(self.display)) }
    }
}

impl ParentWindow {
    #[cfg(windows)]
    fn hwnd(&self) -> usize {
        match self.window {
            RawWindowHandle::Win32(handle) => handle.hwnd.get() as usize,
            _ => 0,
        }
    }

    #[cfg(not(windows))]
    fn hwnd(&self) -> usize {
        0
    }
}

// ---------------------------------------------------------------------------
// The application
// ---------------------------------------------------------------------------

pub struct QuillApp {
    session_path: PathBuf,
    session_dirty: bool,
    last_change: Instant,
    session_error_shown: bool,
    autosave_blocked: bool,
    window: WindowState,

    tabs: Vec<Tab>,
    active: usize,
    next_tab_id: u64,
    next_untitled: u32,

    word_wrap: bool,
    show_status_bar: bool,
    zoom: f32,
    theme: ThemeId,
    font: FontChoice,
    catalog: FontCatalog,
    page_setup: PageSetup,
    find_prefs: FindPrefs,
    finder: Option<FindUi>,
    modal: Option<Modal>,

    focus_editor: bool,
    last_title: String,
    last_dir: PathBuf,
    parent: Option<ParentWindow>,
}

impl QuillApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        session_path: PathBuf,
        mut session: Session,
        cli_files: Vec<PathBuf>,
    ) -> Self {
        let ctx = &cc.egui_ctx;
        let catalog = FontCatalog::new();
        install_style(ctx, session.theme);
        catalog.apply(ctx, &session.font);

        let font = session.font.clone();
        let mut last_dir = default_dir();
        for saved in &session.tabs {
            if let Some(path) = saved.path.as_deref().map(Path::new)
                && let Some(parent) = path.parent() {
                    last_dir = parent.to_path_buf();
                }
        }

        let mut app = Self {
            session_path,
            session_dirty: false,
            last_change: Instant::now(),
            session_error_shown: false,
            autosave_blocked: false,
            window: session.window.clone(),
            tabs: Vec::new(),
            active: 0,
            next_tab_id: 1,
            next_untitled: session.next_untitled.max(1),
            word_wrap: session.word_wrap,
            show_status_bar: session.status_bar,
            zoom: session.zoom.clamp(ZOOM_MIN, ZOOM_MAX),
            theme: session.theme,
            font,
            catalog,
            page_setup: session.page_setup.clone(),
            find_prefs: FindPrefs {
                find_text: session.find_text.clone(),
                replace_text: session.replace_text.clone(),
                match_case: session.match_case,
                direction_down: session.direction_down,
            },
            finder: None,
            modal: None,
            focus_editor: true,
            last_title: String::new(),
            last_dir,
            parent: None,
        };

        app.next_untitled = app.next_untitled.max(session.next_untitled.max(1));
        let mut startup_errors: Vec<String> = Vec::new();
        for mut saved in std::mem::take(&mut session.tabs) {
            // Clean file tabs do not keep their text in the session. Read them
            // from disk again, so the tab shows the current file.
            if !saved.dirty && saved.content.is_empty()
                && let Some(path) = saved.path.as_deref() {
                    match textfile::load_file(Path::new(path)) {
                        Ok((content, encoding, line_ending)) => {
                            saved.content = content;
                            saved.encoding = encoding;
                            saved.line_ending = line_ending;
                        }
                        Err(err) => {
                            startup_errors.push(format!("Could not reopen \"{path}\".\n\n{err}"));
                            continue;
                        }
                    }
                }
            let id = app.alloc_tab_id();
            if let Some(name) = &saved.untitled_name {
                app.bump_untitled_from_name(name);
            }
            app.tabs.push(Tab::from_session(id, saved));
        }
        if !app.tabs.is_empty() {
            app.active = session.active_tab.min(app.tabs.len() - 1);
        }

        let had_session_tabs = !app.tabs.is_empty();
        for path in cli_files {
            if let Err(err) = app.open_path(&path, true) {
                startup_errors.push(err);
            }
        }
        if app.tabs.is_empty() {
            app.push_blank_tab();
            app.active = 0;
        }
        app.focus_editor = true;
        if !startup_errors.is_empty() {
            app.modal = Some(Modal::Notice {
                title: "Open".to_owned(),
                message: startup_errors.join("\n\n"),
            });
        }
        // Opening files from the command line changes the saved session, but a
        // plain first start should not write anything until something changes.
        if !had_session_tabs && app.tabs.len() == 1 && app.tabs[0].content.is_empty() && app.tabs[0].path.is_none() {
            app.session_dirty = false;
        }
        app
    }

    fn alloc_tab_id(&mut self) -> u64 {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        id
    }

    fn bump_untitled_from_name(&mut self, name: &str) {
        if let Some(rest) = name.strip_prefix("Untitled ")
            && let Ok(number) = rest.parse::<u32>() {
                self.next_untitled = self.next_untitled.max(number + 1);
            }
    }

    // -- State helpers ------------------------------------------------------

    fn touch(&mut self) {
        self.session_dirty = true;
        self.autosave_blocked = false;
        self.last_change = Instant::now();
    }

    fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    fn tab_index_by_id(&self, tab_id: u64) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == tab_id)
    }

    fn window_title(&self) -> String {
        match self.active_tab() {
            Some(tab) => format!(
                "{}{} - Quill Notes",
                if tab.dirty { "*" } else { "" },
                tab.display_name()
            ),
            None => "Quill Notes".to_owned(),
        }
    }

    fn push_blank_tab(&mut self) {
        let number = self.next_untitled;
        let name = if number <= 1 { "Untitled".to_owned() } else { format!("Untitled {number}") };
        self.next_untitled = number.saturating_add(1);
        let id = self.alloc_tab_id();
        self.tabs.push(Tab::blank(id, name));
    }

    fn new_tab(&mut self) {
        self.push_blank_tab();
        self.active = self.tabs.len() - 1;
        self.focus_editor = true;
        self.touch();
    }

    fn switch_tab(&mut self, index: usize) {
        if index < self.tabs.len() && index != self.active {
            self.active = index;
            self.touch();
        }
        self.focus_editor = true;
    }

    fn next_tab(&mut self) {
        if self.tabs.len() > 1 {
            self.active = (self.active + 1) % self.tabs.len();
            self.touch();
        }
        self.focus_editor = true;
    }

    fn previous_tab(&mut self) {
        if self.tabs.len() > 1 {
            self.active = (self.active + self.tabs.len() - 1) % self.tabs.len();
            self.touch();
        }
        self.focus_editor = true;
    }

    fn force_close_tab(&mut self, tab_id: u64) {
        let Some(index) = self.tab_index_by_id(tab_id) else {
            return;
        };
        let was_active = index == self.active;
        self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.push_blank_tab();
            self.active = 0;
        } else if was_active {
            self.active = index.min(self.tabs.len() - 1);
        } else if index < self.active {
            self.active -= 1;
        }
        self.focus_editor = true;
        self.touch();
    }

    fn request_close_tab(&mut self, index: usize) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        if tab.dirty {
            self.modal = Some(Modal::ConfirmClose {
                tab_id: tab.id,
                name: tab.display_name().into_owned(),
            });
        } else {
            let tab_id = tab.id;
            self.force_close_tab(tab_id);
        }
    }

    fn request_close_active(&mut self) {
        self.request_close_tab(self.active);
    }

    fn set_zoom(&mut self, zoom: f32) {
        let zoom = (zoom.clamp(ZOOM_MIN, ZOOM_MAX) * 100.0).round() / 100.0;
        if (zoom - self.zoom).abs() > f32::EPSILON {
            self.zoom = zoom;
            self.focus_editor = true;
            self.touch();
        }
    }

    fn apply_fonts(&self, ctx: &Context, choice: &FontChoice) {
        self.catalog.apply(ctx, choice);
    }

    fn set_notice(&mut self, title: &str, message: String) {
        self.modal = Some(Modal::Notice {
            title: title.to_owned(),
            message,
        });
    }

    fn open_dialog(&self) -> rfd::FileDialog {
        let dialog = rfd::FileDialog::new();
        match &self.parent {
            Some(parent) => dialog.set_parent(parent),
            None => dialog,
        }
    }

    // -- Opening files ------------------------------------------------------

    fn open_file_dialog(&mut self) {
        let mut dialog = self.open_dialog().add_filter(
            "Text Documents",
            &["txt", "log", "md", "ini", "csv", "json", "xml", "yaml", "yml"],
        );
        dialog = dialog.add_filter("All Files", &["*"]);
        if self.last_dir.is_dir() {
            dialog = dialog.set_directory(&self.last_dir);
        }
        if let Some(path) = dialog.pick_file()
            && let Err(err) = self.open_path(&path, true) {
                self.set_notice("Open", err);
            }
        self.focus_editor = true;
    }

    /// Open a file in a new tab, or switch to its tab if it is already open.
    fn open_path(&mut self, path: &Path, activate: bool) -> Result<(), String> {
        let display = path.display().to_string();
        let absolute = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir().map(|dir| dir.join(path)).unwrap_or_else(|_| path.to_path_buf())
        };

        if let Some(index) = self.tabs.iter().position(|tab| tab.path.as_deref().is_some_and(|open| same_path(open, &absolute))) {
            if activate {
                self.switch_tab(index);
            }
            return Ok(());
        }

        let (content, encoding, line_ending) = textfile::load_file(&absolute)
            .map_err(|err| format!("Could not open \"{display}\".\n\n{err}"))?;
        let id = self.alloc_tab_id();
        let char_len = content.chars().count();
        let tab = Tab {
            id,
            path: Some(absolute.clone()),
            untitled_name: None,
            saved_content: content.clone(),
            content,
            dirty: false,
            encoding,
            line_ending,
            undo: Vec::new(),
            undo_chars: 0,
            redo: Vec::new(),
            last_undo_time: None,
            last_edit_cursor: None,
            live_cursor: CursorSel::default(),
            pending_cursor: Some(CursorSel::caret(0)),
            jump_scroll: false,
            char_len,
            content_version: 0,
            line_col_cache: None,
        };
        self.tabs.push(tab);
        if let Some(parent) = absolute.parent() {
            self.last_dir = parent.to_path_buf();
        }
        if activate || self.tabs.len() == 1 {
            self.active = self.tabs.len() - 1;
        }
        if activate {
            self.focus_editor = true;
        }
        self.touch();
        Ok(())
    }

    // -- Saving files -------------------------------------------------------

    fn save_tab(&mut self, tab_id: u64) {
        let Some(index) = self.tab_index_by_id(tab_id) else {
            return;
        };
        let path = self.tabs[index].path.clone();
        let Some(path) = path else {
            self.begin_save_as(tab_id, false);
            return;
        };
        let result = {
            let tab = &self.tabs[index];
            textfile::save_file(&path, &tab.content, tab.encoding, tab.line_ending)
        };
        match result {
            Ok(()) => {
                let tab = &mut self.tabs[index];
                tab.saved_content = tab.content.clone();
                tab.dirty = false;
                tab.end_undo_group();
                if let Some(parent) = path.parent() {
                    self.last_dir = parent.to_path_buf();
                }
                self.focus_editor = true;
                self.touch();
            }
            Err(err) => self.set_notice("Save", err),
        }
    }

    fn save_active(&mut self) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        let tab_id = tab.id;
        self.save_tab(tab_id);
    }

    fn save_active_as(&mut self) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        let tab_id = tab.id;
        self.begin_save_as(tab_id, false);
    }

    fn begin_save_as(&mut self, tab_id: u64, close_after_save: bool) {
        let Some(index) = self.tab_index_by_id(tab_id) else {
            return;
        };
        let tab = &self.tabs[index];
        let path_input = match &tab.path {
            Some(path) => path.display().to_string(),
            None => self
                .last_dir
                .join(format!("{}.txt", tab.display_name()))
                .display()
                .to_string(),
        };
        self.modal = Some(Modal::SaveAs(SaveAsState {
            tab_id,
            path_input,
            encoding: tab.encoding,
            line_ending: tab.line_ending,
            close_after_save,
            error: None,
            confirm_overwrite: false,
            focus: true,
        }));
    }

    fn save_tab_to(
        &mut self,
        tab_id: u64,
        path: &Path,
        encoding: Encoding,
        line_ending: LineEnding,
    ) -> Result<(), String> {
        let Some(index) = self.tab_index_by_id(tab_id) else {
            return Err("That tab is no longer open.".to_owned());
        };
        let result = {
            let tab = &self.tabs[index];
            textfile::save_file(path, &tab.content, encoding, line_ending)
        };
        result?;
        let tab = &mut self.tabs[index];
        tab.path = Some(path.to_path_buf());
        tab.untitled_name = None;
        tab.encoding = encoding;
        tab.line_ending = line_ending;
        tab.saved_content = tab.content.clone();
        tab.dirty = false;
        tab.end_undo_group();
        if let Some(parent) = path.parent() {
            self.last_dir = parent.to_path_buf();
        }
        self.focus_editor = true;
        self.touch();
        Ok(())
    }

    // -- Editing commands ---------------------------------------------------

    fn selection_text(&self) -> String {
        let Some(tab) = self.active_tab() else {
            return String::new();
        };
        let (start, end) = tab.selection();
        tab.content.chars().skip(start).take(end - start).collect()
    }

    fn set_clipboard_error(&mut self, err: impl std::fmt::Display) {
        self.set_notice("Clipboard", format!("Could not use the clipboard.\n\n{err}"));
    }

    fn copy_selection(&mut self) {
        let text = self.selection_text();
        if text.is_empty() {
            return;
        }
        match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(text)) {
            Ok(()) => {}
            Err(err) => self.set_clipboard_error(err),
        }
    }

    fn cut_selection(&mut self) {
        let Some(index) = self.tabs.get(self.active).map(|tab| {
            let (start, end) = tab.selection();
            (start, end)
        }) else {
            return;
        };
        if index.0 == index.1 {
            return;
        }
        let text = self.selection_text();
        match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(text)) {
            Ok(()) => {
                let tab = &mut self.tabs[self.active];
                tab.edit_range(index.0, index.1, "", index.0);
                self.focus_editor = true;
                self.touch();
            }
            Err(err) => self.set_clipboard_error(err),
        }
    }

    fn paste_clipboard(&mut self) {
        let text = match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
            Ok(text) => textfile::normalize_newlines(&text),
            Err(err) => {
                self.set_clipboard_error(err);
                return;
            }
        };
        self.insert_text_at_selection(&text);
    }

    fn insert_text_at_selection(&mut self, text: &str) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let (start, end) = tab.selection();
        let inserted_chars = text.chars().count();
        let tab = &mut self.tabs[self.active];
        tab.edit_range(start, end, text, start + inserted_chars);
        self.focus_editor = true;
        self.touch();
    }

    fn delete_selection(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let (start, end) = tab.selection();
        let tab = &mut self.tabs[self.active];
        if start != end {
            tab.edit_range(start, end, "", start);
        } else if start < tab.content.chars().count() {
            tab.edit_range(start, start + 1, "", start);
        }
        self.focus_editor = true;
        self.touch();
    }

    fn select_all(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let len = tab.char_len;
        let cursor = CursorSel { primary: len, secondary: 0 };
        tab.live_cursor = cursor;
        tab.pending_cursor = Some(cursor);
        tab.jump_scroll = true;
        self.focus_editor = true;
    }

    fn undo(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if tab.undo() {
            self.focus_editor = true;
            self.touch();
        }
    }

    fn redo(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if tab.redo() {
            self.focus_editor = true;
            self.touch();
        }
    }

    fn insert_time_date(&mut self) {
        let stamp = Local::now().format("%-I:%M %p %-m/%d/%Y").to_string();
        self.insert_text_at_selection(&stamp);
    }

    fn show_page_setup(&mut self) {
        self.modal = Some(Modal::PageSetup(PageSetupState {
            setup: self.page_setup.clone(),
            error: None,
        }));
    }

    fn print_active(&mut self) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        let doc_name = tab.display_name();
        let owner = self.parent.as_ref().map(ParentWindow::hwnd).unwrap_or(0);
        if let Err(err) =
            print::print_document(owner, doc_name.as_ref(), &tab.content, &self.font, &self.page_setup)
        {
            self.set_notice("Print", err);
        }
        self.focus_editor = true;
    }

    // -- Find and replace ---------------------------------------------------

    fn open_finder(&mut self, replace_mode: bool) {
        let selection = self.selection_text();
        let selection = if selection.contains('\n') { String::new() } else { selection };
        if self.finder.is_none() {
            let mut prefs = self.find_prefs.clone();
            if !selection.is_empty() {
                prefs.find_text = selection.chars().take(500).collect();
            }
            self.finder = Some(FindUi {
                prefs,
                replace_mode,
                message: None,
                just_opened: true,
            });
        } else if let Some(finder) = self.finder.as_mut() {
            finder.replace_mode = replace_mode;
            finder.message = None;
            finder.just_opened = true;
            if !selection.is_empty() {
                finder.prefs.find_text = selection.chars().take(500).collect();
            }
        }
    }

    fn close_finder(&mut self, focus_editor: bool) {
        if let Some(finder) = self.finder.take() {
            self.find_prefs = finder.prefs;
        }
        if focus_editor {
            self.focus_editor = true;
        }
    }

    fn set_finder_message(&mut self, message: Option<(String, bool)>) {
        if let Some(finder) = self.finder.as_mut() {
            finder.message = message;
        }
    }

    fn find_next_from_shortcut(&mut self, forward: bool) {
        let has_text = if let Some(finder) = &self.finder {
            !finder.prefs.find_text.is_empty()
        } else {
            !self.find_prefs.find_text.is_empty()
        };
        if !has_text {
            self.open_finder(false);
            return;
        }
        let from_finder = self.finder.is_some();
        if self.find_next(forward, from_finder) {
            // Keep focus in the Find window when it is open.
            if !from_finder {
                self.focus_editor = true;
            }
        } else if self.finder.is_none() {
            self.open_finder(false);
            self.set_finder_message(Some((self.not_found_message(), true)));
        }
    }

    fn current_find_prefs(&self) -> FindPrefs {
        self.finder
            .as_ref()
            .map(|finder| finder.prefs.clone())
            .unwrap_or_else(|| self.find_prefs.clone())
    }

    fn not_found_message(&self) -> String {
        format!("Cannot find \"{}\".", self.current_find_prefs().find_text)
    }

    /// Select the next match. Returns false when no match exists.
    fn find_next(&mut self, forward: bool, from_finder: bool) -> bool {
        let prefs = self.current_find_prefs();
        if prefs.find_text.is_empty() {
            if from_finder {
                self.set_finder_message(Some(("Enter the text to find.".to_owned(), true)));
            }
            return false;
        }
        let Some(index) = self.tabs.get(self.active).map(|_| self.active) else {
            return false;
        };
        let (start, end) = self.tabs[index].selection();
        let result = search::find(
            &self.tabs[index].content,
            &prefs.find_text,
            start,
            end,
            forward,
            prefs.match_case,
        );
        match result {
            Some((match_start, match_end)) => {
                let tab = &mut self.tabs[index];
                let cursor = CursorSel { primary: match_end, secondary: match_start };
                tab.live_cursor = cursor;
                tab.pending_cursor = Some(cursor);
                tab.jump_scroll = true;
                self.set_finder_message(None);
                true
            }
            None => {
                if from_finder {
                    self.set_finder_message(Some((self.not_found_message(), true)));
                }
                false
            }
        }
    }

    fn replace_one(&mut self) {
        let prefs = self.current_find_prefs();
        if prefs.find_text.is_empty() {
            self.set_finder_message(Some(("Enter the text to find.".to_owned(), true)));
            return;
        }
        let Some(index) = self.tabs.get(self.active).map(|_| self.active) else {
            return;
        };
        let (start, end) = self.tabs[index].selection();
        let selection_matches = start < end
            && search::find(&self.tabs[index].content, &prefs.find_text, start, start, true, prefs.match_case)
                == Some((start, end));

        if selection_matches {
            let replacement_chars = prefs.replace_text.chars().count();
            let forward = prefs.direction_down;
            {
                let tab = &mut self.tabs[index];
                tab.edit_range(start, end, &prefs.replace_text, start + replacement_chars);
                if forward {
                    // Continue after the replacement text.
                    tab.live_cursor = CursorSel::caret(start + replacement_chars);
                } else {
                    // Continue before the replaced range, so the replacement
                    // text cannot match again.
                    tab.live_cursor = CursorSel::caret(start);
                }
            }
            self.touch();
            if !self.find_next(forward, true) {
                self.set_finder_message(Some((self.not_found_message(), true)));
            }
        } else {
            let forward = prefs.direction_down;
            if !self.find_next(forward, true) {
                self.set_finder_message(Some((self.not_found_message(), true)));
            }
        }
    }

    fn replace_all(&mut self) {
        let prefs = self.current_find_prefs();
        if prefs.find_text.is_empty() {
            self.set_finder_message(Some(("Enter the text to find.".to_owned(), true)));
            return;
        }
        let Some(index) = self.tabs.get(self.active).map(|_| self.active) else {
            return;
        };
        let (new_content, count) = search::replace_all(
            &self.tabs[index].content,
            &prefs.find_text,
            &prefs.replace_text,
            prefs.match_case,
        );
        if count == 0 {
            self.set_finder_message(Some((self.not_found_message(), true)));
            return;
        }
        let tab = &mut self.tabs[index];
        let before = UndoState {
            content: tab.content.clone(),
            cursor: tab.live_cursor.clamped_to(tab.char_len),
        };
        tab.push_undo(before);
        tab.content = new_content;
        tab.refresh_len();
        let cursor = CursorSel::caret(tab.char_len);
        tab.live_cursor = cursor;
        tab.pending_cursor = Some(cursor);
        tab.redo.clear();
        tab.end_undo_group();
        tab.jump_scroll = true;
        tab.dirty = tab.content != tab.saved_content;
        self.touch();
        let noun = if count == 1 { "occurrence" } else { "occurrences" };
        self.set_finder_message(Some((format!("Replaced {count} {noun}."), false)));
    }

    fn show_finder(&mut self, ctx: &Context) {
        if self.finder.is_none() {
            return;
        }

        let mut open = true;
        let mut close_clicked = false;
        let mut search_action: Option<SearchAction> = None;
        let focused_id = ctx.memory(|memory| memory.focused());
        let enter_pressed = ctx.input(|i| i.key_pressed(Key::Enter));
        let enter_for_find = enter_pressed && focused_id == Some(find_input_id());
        let enter_for_replace = enter_pressed && focused_id == Some(replace_input_id());

        if let Some(finder) = self.finder.as_mut()
            && finder.just_opened {
                finder.just_opened = false;
                let count = finder.prefs.find_text.chars().count();
                select_text_field(ctx, find_input_id(), count, true);
            }

        if let Some(finder) = self.finder.as_mut() {
            let title = if finder.replace_mode { "Replace" } else { "Find" };
            let window = egui::Window::new(title)
                .id(Id::unique("quill_find_window"))
                .anchor(Align2::RIGHT_TOP, [-22.0, 94.0])
                .collapsible(false)
                .resizable(false)
                .movable(true)
                .default_width(380.0)
                .frame(Frame::window(&ctx.global_style()).inner_margin(Margin::same(14)))
                .open(&mut open);
            window.show(ctx, |ui| {
                ui.set_width(356.0);
                Grid::new("find_grid")
                    .num_columns(2)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Find what:");
                        let find_response = ui.add(
                            TextEdit::singleline(&mut finder.prefs.find_text)
                                .id(find_input_id())
                                .desired_width(240.0),
                        );
                        if find_response.changed() {
                            finder.message = None;
                        }
                        ui.end_row();

                        if finder.replace_mode {
                            ui.label("Replace with:");
                            let replace_response = ui.add(
                                TextEdit::singleline(&mut finder.prefs.replace_text)
                                    .id(replace_input_id())
                                    .desired_width(240.0),
                            );
                            if replace_response.changed() {
                                finder.message = None;
                            }
                            ui.end_row();
                        }
                    });

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.checkbox(&mut finder.prefs.match_case, "Match case");
                    ui.add_space(10.0);
                    ui.label("Direction:");
                    ui.radio_value(&mut finder.prefs.direction_down, true, "Down");
                    ui.radio_value(&mut finder.prefs.direction_down, false, "Up");
                });

                if let Some((message, is_error)) = &finder.message {
                    ui.add_space(2.0);
                    let t = theme::current();
                    ui.colored_label(if *is_error { t.danger } else { t.accent_dark }, message);
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if primary_button(ui, "Find Next").clicked() || enter_for_find {
                        search_action = Some(if finder.prefs.direction_down {
                            SearchAction::FindNext
                        } else {
                            SearchAction::FindPrevious
                        });
                    }
                    if finder.replace_mode {
                        let can_replace = !finder.prefs.find_text.is_empty();
                        if ui.add_enabled(can_replace, Button::new("Replace")).clicked() {
                            search_action = Some(SearchAction::ReplaceOne);
                        }
                        if ui.add_enabled(can_replace, Button::new("Replace All")).clicked() {
                            search_action = Some(SearchAction::ReplaceAll);
                        }
                        if enter_for_replace && search_action.is_none() {
                            search_action = Some(SearchAction::ReplaceOne);
                        }
                    }
                    if ui.button("Close").clicked() {
                        close_clicked = true;
                    }
                });
            });
        }

        if !open || close_clicked {
            self.close_finder(true);
            return;
        }

        if let Some(action) = search_action {
            match action {
                SearchAction::FindNext => {
                    self.find_next(true, true);
                }
                SearchAction::FindPrevious => {
                    self.find_next(false, true);
                }
                SearchAction::ReplaceOne => self.replace_one(),
                SearchAction::ReplaceAll => self.replace_all(),
            }
        }

        if self.finder.is_some() && ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.close_finder(true);
        }
    }

    // -- Menus and shortcuts ------------------------------------------------

    fn handle_shortcuts(&mut self, ctx: &Context) {
        if self.modal.is_some() {
            return;
        }

        let focused = ctx.memory(|memory| memory.focused());
        let finder_field_focused = focused == Some(find_input_id()) || focused == Some(replace_input_id());

        // Most shortcuts also work while the Find window has focus.
        let mut action: Option<Action> = None;

        if consume_shortcut(ctx, Modifiers::COMMAND, Key::N) || consume_shortcut(ctx, Modifiers::COMMAND, Key::T) {
            action = Some(Action::NewTab);
        } else if consume_shortcut(ctx, Modifiers::COMMAND, Key::W) {
            action = Some(Action::CloseTab);
        } else if consume_shortcut(ctx, Modifiers::COMMAND | Modifiers::SHIFT, Key::Tab) {
            action = Some(Action::PreviousTab);
        } else if consume_shortcut(ctx, Modifiers::COMMAND, Key::Tab) {
            action = Some(Action::NextTab);
        } else if consume_shortcut(ctx, Modifiers::COMMAND, Key::O) {
            action = Some(Action::Open);
        } else if consume_shortcut(ctx, Modifiers::COMMAND | Modifiers::SHIFT, Key::S) {
            action = Some(Action::SaveAs);
        } else if consume_shortcut(ctx, Modifiers::COMMAND, Key::S) {
            action = Some(Action::Save);
        } else if consume_shortcut(ctx, Modifiers::COMMAND, Key::P) {
            action = Some(Action::Print);
        } else if consume_shortcut(ctx, Modifiers::COMMAND, Key::F) {
            action = Some(Action::Find);
        } else if consume_shortcut(ctx, Modifiers::COMMAND, Key::H) {
            action = Some(Action::Replace);
        } else if consume_shortcut(ctx, Modifiers::COMMAND, Key::G) {
            action = Some(Action::GoTo);
        } else if consume_shortcut(ctx, Modifiers::NONE, Key::F3) {
            action = Some(Action::FindNext);
        } else if consume_shortcut(ctx, Modifiers::SHIFT, Key::F3) {
            action = Some(Action::FindPrevious);
        } else if consume_shortcut(ctx, Modifiers::NONE, Key::F5) {
            action = Some(Action::TimeDate);
        } else if !finder_field_focused && consume_shortcut(ctx, Modifiers::COMMAND, Key::Z) {
            action = Some(Action::Undo);
        } else if !finder_field_focused
            && (consume_shortcut(ctx, Modifiers::COMMAND, Key::Y)
                || consume_shortcut(ctx, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z))
        {
            action = Some(Action::Redo);
        } else if !finder_field_focused && consume_shortcut(ctx, Modifiers::COMMAND, Key::V) {
            action = Some(Action::Paste);
        } else if !finder_field_focused && consume_shortcut(ctx, Modifiers::COMMAND, Key::A) {
            action = Some(Action::SelectAll);
        } else if consume_shortcut(ctx, Modifiers::COMMAND, Key::Plus) || consume_shortcut(ctx, Modifiers::COMMAND, Key::Equals) {
            action = Some(Action::ZoomIn);
        } else if consume_shortcut(ctx, Modifiers::COMMAND, Key::Minus) {
            action = Some(Action::ZoomOut);
        } else if consume_shortcut(ctx, Modifiers::COMMAND, Key::Num0) {
            action = Some(Action::ZoomReset);
        }

        if let Some(action) = action {
            self.act(ctx, action);
        }
    }

    fn menu_bar(&mut self, ui: &mut Ui, ctx: &Context) {
        let has_tab = self.active_tab().is_some();
        let has_selection = self
            .active_tab()
            .map(|tab| {
                let (start, end) = tab.selection();
                start != end
            })
            .unwrap_or(false);
        let can_undo = self.active_tab().is_some_and(|tab| !tab.undo.is_empty());
        let can_redo = self.active_tab().is_some_and(|tab| !tab.redo.is_empty());
        let word_wrap = self.word_wrap;
        let status_bar = self.show_status_bar;
        let mut action: Option<Action> = None;

        Frame::new()
            .fill(theme::current().menu)
            .inner_margin(Margin { left: 7, right: 7, top: 0, bottom: 1 })
            .show(ui, |ui| {
                // The menu bar takes its minimum height from interact_size, so
                // set it before MenuBar::ui runs.
                ui.spacing_mut().interact_size.y = 16.0;
                let response = egui::MenuBar::new().ui(ui, |ui| {
                    ui.style_mut().text_styles.insert(
                        TextStyle::Button,
                        FontId::new(12.0, FontFamily::Proportional),
                    );
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.spacing_mut().button_padding = Vec2::new(8.0, 1.0);

                    ui.menu_button("File", |ui| {
                        if menu_item(ui, "New", "Ctrl+N", true) {
                            action = Some(Action::NewTab);
                            ui.close();
                        }
                        if menu_item(ui, "New Tab", "Ctrl+T", true) {
                            action = Some(Action::NewTab);
                            ui.close();
                        }
                        if menu_item(ui, "Open…", "Ctrl+O", true) {
                            action = Some(Action::Open);
                            ui.close();
                        }
                        if menu_item(ui, "Save", "Ctrl+S", has_tab) {
                            action = Some(Action::Save);
                            ui.close();
                        }
                        if menu_item(ui, "Save As…", "Ctrl+Shift+S", has_tab) {
                            action = Some(Action::SaveAs);
                            ui.close();
                        }
                        ui.separator();
                        if menu_item(ui, "Page Setup…", "", has_tab) {
                            action = Some(Action::PageSetup);
                            ui.close();
                        }
                        if menu_item(ui, "Print…", "Ctrl+P", has_tab) {
                            action = Some(Action::Print);
                            ui.close();
                        }
                        ui.separator();
                        if menu_item(ui, "Close Tab", "Ctrl+W", has_tab) {
                            action = Some(Action::CloseTab);
                            ui.close();
                        }
                        if menu_item(ui, "Exit", "", true) {
                            action = Some(Action::Exit);
                            ui.close();
                        }
                    });

                    ui.menu_button("Edit", |ui| {
                        if menu_item(ui, "Undo", "Ctrl+Z", can_undo) {
                            action = Some(Action::Undo);
                            ui.close();
                        }
                        if menu_item(ui, "Redo", "Ctrl+Y", can_redo) {
                            action = Some(Action::Redo);
                            ui.close();
                        }
                        ui.separator();
                        if menu_item(ui, "Cut", "Ctrl+X", has_selection) {
                            action = Some(Action::Cut);
                            ui.close();
                        }
                        if menu_item(ui, "Copy", "Ctrl+C", has_selection) {
                            action = Some(Action::Copy);
                            ui.close();
                        }
                        if menu_item(ui, "Paste", "Ctrl+V", has_tab) {
                            action = Some(Action::Paste);
                            ui.close();
                        }
                        if menu_item(ui, "Delete", "Del", has_tab) {
                            action = Some(Action::Delete);
                            ui.close();
                        }
                        ui.separator();
                        if menu_item(ui, "Find…", "Ctrl+F", has_tab) {
                            action = Some(Action::Find);
                            ui.close();
                        }
                        if menu_item(ui, "Find Next", "F3", has_tab) {
                            action = Some(Action::FindNext);
                            ui.close();
                        }
                        if menu_item(ui, "Replace…", "Ctrl+H", has_tab) {
                            action = Some(Action::Replace);
                            ui.close();
                        }
                        if menu_item(ui, "Go To…", "Ctrl+G", has_tab) {
                            action = Some(Action::GoTo);
                            ui.close();
                        }
                        ui.separator();
                        if menu_item(ui, "Select All", "Ctrl+A", has_tab) {
                            action = Some(Action::SelectAll);
                            ui.close();
                        }
                        if menu_item(ui, "Time/Date", "F5", has_tab) {
                            action = Some(Action::TimeDate);
                            ui.close();
                        }
                    });

                    ui.menu_button("Format", |ui| {
                        if menu_toggle(ui, "Word Wrap", "", word_wrap) {
                            action = Some(Action::ToggleWordWrap);
                            ui.close();
                        }
                        if menu_item(ui, "Font…", "", true) {
                            action = Some(Action::Font);
                            ui.close();
                        }
                        ui.separator();
                        ui.menu_button("Theme", |ui| {
                            let current = self.theme;
                            for id in ThemeId::ALL {
                                if menu_toggle(ui, id.label(), "", current == id) {
                                    action = Some(Action::SetTheme(id));
                                    ui.close();
                                }
                            }
                        });
                    });

                    ui.menu_button("View", |ui| {
                        if menu_toggle(ui, "Status Bar", "", status_bar) {
                            action = Some(Action::ToggleStatusBar);
                            ui.close();
                        }
                        ui.separator();
                        if menu_item(ui, "Zoom In", "Ctrl++", true) {
                            action = Some(Action::ZoomIn);
                            ui.close();
                        }
                        if menu_item(ui, "Zoom Out", "Ctrl+-", true) {
                            action = Some(Action::ZoomOut);
                            ui.close();
                        }
                        if menu_item(ui, "Restore Default Zoom", "Ctrl+0", true) {
                            action = Some(Action::ZoomReset);
                            ui.close();
                        }
                    });

                    ui.menu_button("Help", |ui| {
                        if menu_item(ui, "About Quill Notes", "", true) {
                            action = Some(Action::About);
                            ui.close();
                        }
                    });
                });
                ui.painter().hline(
                    response.response.rect.x_range(),
                    response.response.rect.bottom() + 1.0,
                    Stroke::new(1.0, theme::current().border),
                );
            });

        if let Some(action) = action {
            self.act(ctx, action);
        }
    }

    fn act(&mut self, ctx: &Context, action: Action) {
        match action {
            Action::NewTab => self.new_tab(),
            Action::Open => self.open_file_dialog(),
            Action::Save => self.save_active(),
            Action::SaveAs => self.save_active_as(),
            Action::PageSetup => self.show_page_setup(),
            Action::Print => self.print_active(),
            Action::Exit => {
                self.save_session_now(false);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Action::Undo => self.undo(),
            Action::Redo => self.redo(),
            Action::Cut => self.cut_selection(),
            Action::Copy => self.copy_selection(),
            Action::Paste => self.paste_clipboard(),
            Action::Delete => self.delete_selection(),
            Action::Find => self.open_finder(false),
            Action::FindNext => self.find_next_from_shortcut(true),
            Action::FindPrevious => self.find_next_from_shortcut(false),
            Action::Replace => self.open_finder(true),
            Action::GoTo => {
                self.modal = Some(Modal::GoTo(GoToState {
                    input: String::new(),
                    error: None,
                    focus: true,
                }));
            }
            Action::SelectAll => self.select_all(),
            Action::TimeDate => self.insert_time_date(),
            Action::ToggleWordWrap => {
                self.word_wrap = !self.word_wrap;
                self.focus_editor = true;
                self.touch();
            }
            Action::Font => {
                self.modal = Some(Modal::Font(FontDialogState {
                    family: self.font.family.clone(),
                    bold: self.font.bold,
                    italic: self.font.italic,
                    size: self.font.size,
                    filter: String::new(),
                    error: None,
                    changed: false,
                }));
            }
            Action::ToggleStatusBar => {
                self.show_status_bar = !self.show_status_bar;
                self.touch();
            }
            Action::SetTheme(id) => {
                self.theme = id;
                install_style(ctx, id);
                ctx.request_repaint();
                self.touch();
            }
            Action::ZoomIn => self.set_zoom(self.zoom + 0.1),
            Action::ZoomOut => self.set_zoom(self.zoom - 0.1),
            Action::ZoomReset => self.set_zoom(1.0),
            Action::NextTab => self.next_tab(),
            Action::PreviousTab => self.previous_tab(),
            Action::CloseTab => self.request_close_active(),
            Action::About => self.modal = Some(Modal::About),
        }
    }

    // -- Tab strip ----------------------------------------------------------

    fn tab_bar(&mut self, ui: &mut Ui) {
        let mut clicked: Option<usize> = None;
        let mut close: Option<usize> = None;
        let mut new_tab = false;
        let t = theme::current();

        Frame::new()
            .fill(t.tab)
            .inner_margin(Margin { left: 8, right: 8, top: 1, bottom: 0 })
            .show(ui, |ui| {
                ui.spacing_mut().interact_size.y = 18.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    let plus_width = 32.0;
                    let strip_width = (ui.available_width() - plus_width).max(120.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(strip_width, 21.0),
                        Layout::left_to_right(Align::Max),
                        |ui| {
                            ScrollArea::horizontal()
                                .id_salt("quill_tab_scroll")
                                .auto_shrink([false, true])
                                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 2.0;
                                        for (index, tab) in self.tabs.iter().enumerate() {
                                            let active = index == self.active;
                                            let name = tab.display_name();
                                            let label = if tab.dirty { Cow::Owned(format!("*{name}")) } else { name };
                                            let radius = CornerRadius { nw: 7, ne: 7, sw: 0, se: 0 };
                                            // Reserve a spot behind the tab for the hover color.
                                            let bg_index = ui.painter().add(egui::Shape::Noop);
                                            let frame = Frame::new()
                                                .fill(if active { t.tab_active } else { Color32::TRANSPARENT })
                                                .corner_radius(radius)
                                                .inner_margin(Margin { left: 10, right: 3, top: 0, bottom: 1 })
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.spacing_mut().item_spacing.x = 4.0;
                                                        let text_color = if active { t.text } else { t.tab_text };
                                                        let label = Label::new(
                                                            RichText::new(label.as_ref()).color(text_color).size(13.0),
                                                        )
                                                        .sense(Sense::click())
                                                        .selectable(false)
                                                        .truncate();
                                                        let mut response = ui.add(label);
                                                        if !active {
                                                            response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                                                        }
                                                        if response.clicked() {
                                                            clicked = Some(index);
                                                        }
                                                        if response.middle_clicked() {
                                                            close = Some(index);
                                                        }
                                                        response.on_hover_ui(|ui| {
                                                            ui.label(tab.tooltip());
                                                        });
                                                        let close_button = Button::new(
                                                            RichText::new("×")
                                                                .size(14.0)
                                                                .color(if active { t.tab_text } else { t.muted }),
                                                        )
                                                        .frame(false)
                                                        .min_size(Vec2::new(15.0, 15.0))
                                                        .corner_radius(4);
                                                        if ui.add(close_button).on_hover_text("Close tab").clicked() {
                                                            close = Some(index);
                                                        }
                                                    });
                                                });
                                            let rect = frame.response.rect;
                                            if active {
                                                let line_rect = egui::Rect::from_min_size(
                                                    rect.min,
                                                    Vec2::new(rect.width(), 2.0),
                                                );
                                                ui.painter().rect_filled(line_rect, 1.0, t.accent);
                                            } else {
                                                let tab_response = frame.response.interact(Sense::click());
                                                if ui.rect_contains_pointer(rect) {
                                                    ui.painter().set(
                                                        bg_index,
                                                        egui::Shape::rect_filled(rect, radius, t.tab_hover),
                                                    );
                                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                                }
                                                if tab_response.clicked() {
                                                    clicked = Some(index);
                                                }
                                                if tab_response.middle_clicked() {
                                                    close = Some(index);
                                                }
                                            }
                                        }
                                    });
                                });
                        },
                    );
                    if ui
                        .add(
                            Button::new(RichText::new("+").size(17.0).color(t.tab_text))
                                .frame(false)
                                .min_size(Vec2::new(28.0, 19.0))
                                .corner_radius(5),
                        )
                        .on_hover_text("New tab (Ctrl+T)")
                        .clicked()
                    {
                        new_tab = true;
                    }
                });
            });

        if let Some(index) = close {
            self.request_close_tab(index);
        } else if let Some(index) = clicked {
            self.switch_tab(index);
        }
        if new_tab {
            self.new_tab();
        }
    }

    // -- Editor -------------------------------------------------------------

    fn editor_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let viewport_width = ui.available_width();
        let viewport_height = ui.available_height();
        let wrap = self.word_wrap;
        let font_size = (self.font.size * POINTS_TO_PX * self.zoom).clamp(5.0, 250.0);
        let font_id = FontId::new(font_size, FontFamily::Name(EDITOR_FAMILY.into()));
        let row_height = ctx.fonts_mut(|fonts| fonts.row_height(&font_id)).max(8.0);
        let rows = ((viewport_height - 16.0).max(row_height) / row_height).ceil() as usize + 1;

        let Some(index) = self.tabs.get(self.active).map(|_| self.active) else {
            return;
        };
        let editor_id = self.tabs[index].editor_id();

        if let Some(cursor) = self.tabs[index].pending_cursor.take() {
            set_editor_cursor(&ctx, editor_id, cursor, false);
        }
        if self.focus_editor {
            ctx.memory_mut(|memory| memory.request_focus(editor_id));
            self.focus_editor = false;
        }

        let focused = ctx.memory(|memory| memory.has_focus(editor_id));
        let mutating_event = ctx.input(|input| {
            input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Text(_)
                        | egui::Event::Paste(_)
                        | egui::Event::Cut
                        | egui::Event::Ime(_)
                        | egui::Event::Key {
                            pressed: true,
                            key: Key::Backspace | Key::Delete | Key::Enter | Key::Tab,
                            ..
                        }
                )
            }) || (input.pointer.any_pressed() && input.pointer.has_pointer())
        });

        let tab = &mut self.tabs[index];
        let before_cursor = tab.live_cursor;
        // Clone the text only when this frame may change it, and skip the clone
        // when the edit joins the current undo group.
        let coalesce = mutating_event
            && tab.last_undo_time.is_some_and(|last| last.elapsed() < UNDO_COALESCE)
            && tab.last_edit_cursor == Some(before_cursor);
        let before_content = if focused && mutating_event && !coalesce {
            Some(tab.content.clone())
        } else {
            None
        };
        let jump = std::mem::take(&mut tab.jump_scroll);
        let wrap_width = (viewport_width - 24.0).max(120.0);
        let desired_width = if wrap { wrap_width } else { f32::INFINITY };
        let editor_id_for_closure = editor_id;
        let content_ref = &mut tab.content;
        let mut cursor_result: Option<CursorSel> = None;
        let mut changed = false;

        let t = theme::current();
        Frame::new().fill(t.editor_bg).show(ui, |ui| {
            ScrollArea::both()
                .id_salt(("quill_editor_scroll", tab.id, wrap))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let text_edit = TextEdit::multiline(content_ref)
                        .id(editor_id_for_closure)
                        .font(font_id.clone())
                        .text_color(t.editor_text)
                        .background_color(t.editor_bg)
                        .frame(Frame::NONE.fill(t.editor_bg).inner_margin(Margin::symmetric(12, 8)))
                        .desired_width(desired_width)
                        .desired_rows(rows)
                        .lock_focus(true);
                    let output = text_edit.show(ui);
                    if let Some(range) = output.cursor_range {
                        cursor_result = Some(CursorSel {
                            primary: range.primary.index.0,
                            secondary: range.secondary.index.0,
                        });
                    }
                    if jump {
                        let cursor = cursor_result.unwrap_or(before_cursor);
                        let caret_char = cursor.primary.max(cursor.secondary);
                        let rect = output.galley.pos_from_cursor(CCursor::new(caret_char));
                        let screen_rect = rect.translate(output.galley_pos.to_vec2()).expand2(Vec2::new(60.0, 40.0));
                        ui.scroll_to_rect(screen_rect, Some(Align::Center));
                    }
                    changed = output.response.changed();
                });
        });

        let tab = &mut self.tabs[index];
        if let Some(cursor) = cursor_result {
            tab.live_cursor = cursor;
        }
        if changed {
            // Text pasted through egui's own context menu may still contain CRLF.
            if tab.content.contains('\r') {
                let (cursor, _) = tab.live_cursor.sorted();
                let prefix: String = tab.content.chars().take(cursor).collect();
                let removed = prefix.matches('\r').count();
                let normalized = textfile::normalize_newlines(&tab.content);
                let len = normalized.chars().count();
                tab.content = normalized;
                tab.live_cursor = CursorSel::caret(cursor.saturating_sub(removed).min(len));
            }
            tab.refresh_len();
            if let Some(before) = before_content {
                tab.push_undo(UndoState {
                    cursor: before_cursor.clamped(&before),
                    content: before,
                });
            }
            tab.last_undo_time = Some(Instant::now());
            tab.last_edit_cursor = Some(tab.live_cursor);
            tab.redo.clear();
            tab.dirty = tab.content != tab.saved_content;
            self.touch();
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        let zoom_text = format!("{}%", (self.zoom * 100.0).round() as i32);
        let (line, col, selected, ending, encoding) = match self.tabs.get_mut(self.active) {
            Some(tab) => {
                let (start, end) = tab.selection();
                let (line, col) = tab.line_col();
                (
                    line,
                    col,
                    end.saturating_sub(start),
                    tab.line_ending.label(),
                    tab.encoding.label(),
                )
            }
            None => (1, 1, 0, LineEnding::Crlf.label(), Encoding::Utf8.label()),
        };

        Frame::new()
            .fill(theme::current().chrome)
            .inner_margin(Margin::symmetric(12, 1))
            .show(ui, |ui| {
                ui.spacing_mut().interact_size.y = 15.0;
                ui.horizontal(|ui| {
                    let mut left = format!("Ln {line}, Col {col}");
                    if selected > 0 {
                        left.push_str(&format!("    Sel {selected}"));
                    }
                    let t = theme::current();
                    ui.label(RichText::new(left).size(11.5).color(t.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(encoding).size(11.5).color(t.text));
                        ui.separator();
                        ui.label(RichText::new(ending).size(11.5).color(t.text));
                        ui.separator();
                        ui.label(RichText::new(zoom_text).size(11.5).color(t.text));
                    });
                });
            });
    }

    // -- Main window --------------------------------------------------------

    fn track_window(&mut self, ctx: &Context) {
        let (outer, inner, maximized, minimized) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.outer_rect,
                viewport.inner_rect,
                viewport.maximized.unwrap_or(false),
                viewport.minimized.unwrap_or(false),
            )
        });
        if minimized {
            return;
        }
        if maximized != self.window.maximized {
            self.window.maximized = maximized;
            self.touch();
        }
        if !maximized
            && let (Some(outer), Some(inner)) = (outer, inner) {
                let x = outer.min.x;
                let y = outer.min.y;
                let width = inner.width().max(MIN_WINDOW_WIDTH);
                let height = inner.height().max(MIN_WINDOW_HEIGHT);
                let changed = self.window.x.is_none_or(|old| (old - x).abs() > 0.75)
                    || self.window.y.is_none_or(|old| (old - y).abs() > 0.75)
                    || (self.window.width - width).abs() > 0.75
                    || (self.window.height - height).abs() > 0.75;
                if changed {
                    self.window.x = Some(x);
                    self.window.y = Some(y);
                    self.window.width = width;
                    self.window.height = height;
                    self.touch();
                }
            }
    }

    fn snapshot_session(&self) -> Session {
        let find_prefs = self
            .finder
            .as_ref()
            .map(|finder| finder.prefs.clone())
            .unwrap_or_else(|| self.find_prefs.clone());
        let tabs = self
            .tabs
            .iter()
            .map(|tab| TabSession {
                path: tab.path.as_ref().map(|path| path.to_string_lossy().into_owned()),
                untitled_name: tab.untitled_name.clone(),
                // Clean file tabs reload from disk, so only tabs with unsaved
                // edits (and untitled tabs) need their text in the session.
                content: if tab.dirty || tab.path.is_none() { tab.content.clone() } else { String::new() },
                saved_content: if tab.dirty { Some(tab.saved_content.clone()) } else { None },
                dirty: tab.dirty,
                encoding: tab.encoding,
                line_ending: tab.line_ending,
            })
            .collect();

        Session {
            version: SESSION_VERSION,
            window: self.window.clone(),
            tabs,
            active_tab: self.active,
            word_wrap: self.word_wrap,
            status_bar: self.show_status_bar,
            zoom: self.zoom,
            theme: self.theme,
            font: self.font.clone(),
            page_setup: self.page_setup.clone(),
            find_text: find_prefs.find_text,
            replace_text: find_prefs.replace_text,
            match_case: find_prefs.match_case,
            direction_down: find_prefs.direction_down,
            next_untitled: self.next_untitled,
        }
    }

    fn save_session_now(&mut self, user_visible: bool) -> bool {
        let session = self.snapshot_session();
        match session.save(&self.session_path) {
            Ok(()) => {
                self.session_dirty = false;
                self.session_error_shown = false;
                self.autosave_blocked = false;
                true
            }
            Err(err) => {
                // Do not retry on a timer. The next edit or a close tries again.
                self.autosave_blocked = true;
                eprintln!("Quill Notes: {err}");
                if !self.session_error_shown || user_visible {
                    self.session_error_shown = true;
                    if self.modal.is_none() {
                        self.modal = Some(Modal::Notice {
                            title: "Session could not be saved".to_owned(),
                            message: format!(
                                "{err}\n\nYour open tabs are still here, but they may not come back after you close Quill Notes."
                            ),
                        });
                    }
                }
                false
            }
        }
    }

    fn auto_save_if_due(&mut self, ctx: &Context) {
        if !self.session_dirty || self.autosave_blocked {
            return;
        }
        let elapsed = self.last_change.elapsed();
        if elapsed >= AUTOSAVE_DELAY {
            self.save_session_now(false);
        } else {
            ctx.request_repaint_after(AUTOSAVE_DELAY - elapsed);
        }
    }

    fn show_modal(&mut self, ctx: &Context) {
        let Some(modal) = self.modal.take() else {
            return;
        };
        let result = match modal {
            Modal::SaveAs(state) => self.modal_save_as(ctx, state),
            Modal::Font(state) => self.modal_font(ctx, state),
            Modal::GoTo(state) => self.modal_goto(ctx, state),
            Modal::PageSetup(state) => self.modal_page_setup(ctx, state),
            Modal::ConfirmClose { tab_id, name } => self.modal_confirm_close(ctx, tab_id, &name),
            Modal::About => self.modal_about(ctx),
            Modal::Notice { title, message } => self.modal_notice(ctx, &title, &message),
        };
        if let Some(modal) = result {
            self.modal = Some(modal);
        }
        if self.modal.is_none() {
            self.focus_editor = true;
        }
    }

    fn modal_shell<R>(&self, ctx: &Context, add: impl FnOnce(&mut Ui) -> R) -> R {
        let frame = Frame::window(&ctx.global_style())
            .fill(theme::current().window)
            .inner_margin(Margin::same(20));
        egui::Modal::new(Id::unique("quill_modal"))
            .frame(frame)
            .show(ctx, add)
            .inner
    }

    fn modal_save_as(&mut self, ctx: &Context, mut state: SaveAsState) -> Option<Modal> {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            return None;
        }
        if state.focus {
            state.focus = false;
            select_text_field(ctx, save_path_id(), state.path_input.chars().count(), true);
        }
        let enter_pressed = ctx.input(|i| i.key_pressed(Key::Enter))
            && ctx.memory(|memory| memory.focused()) == Some(save_path_id());
        let mut save_clicked = enter_pressed;
        let mut cancel_clicked = false;
        let mut browse_clicked = false;

        self.modal_shell(ctx, |ui| {
            ui.set_width(500.0);
            modal_title(ui, "Save As");
            Grid::new("save_as_grid")
                .num_columns(2)
                .spacing([12.0, 9.0])
                .show(ui, |ui| {
                    ui.label("File name:");
                    ui.horizontal(|ui| {
                        let response = ui.add(
                            TextEdit::singleline(&mut state.path_input)
                                .id(save_path_id())
                                .desired_width(320.0),
                        );
                        if response.changed() {
                            state.error = None;
                            state.confirm_overwrite = false;
                        }
                        if ui.button("Browse…").clicked() {
                            browse_clicked = true;
                        }
                    });
                    ui.end_row();

                    ui.label("Encoding:");
                    ComboBox::from_id_salt("save_encoding")
                        .width(190.0)
                        .selected_text(state.encoding.label())
                        .show_ui(ui, |ui| {
                            for encoding in Encoding::ALL {
                                ui.selectable_value(&mut state.encoding, encoding, encoding.label());
                            }
                        });
                    ui.end_row();

                    ui.label("Line endings:");
                    ComboBox::from_id_salt("save_line_endings")
                        .width(190.0)
                        .selected_text(state.line_ending.label())
                        .show_ui(ui, |ui| {
                            for ending in LineEnding::ALL {
                                ui.selectable_value(&mut state.line_ending, ending, ending.label());
                            }
                        });
                    ui.end_row();
                });

            if let Some(error) = &state.error {
                ui.add_space(8.0);
                let t = theme::current();
                ui.colored_label(if state.confirm_overwrite { t.warning } else { t.danger }, error);
            }
            ui.add_space(12.0);
            button_row(ui, |ui| {
                if ui.button("Cancel").clicked() {
                    cancel_clicked = true;
                }
                if primary_button(ui, "Save").clicked() {
                    save_clicked = true;
                }
            });
        });

        if cancel_clicked {
            return None;
        }

        if browse_clicked {
            let current = PathBuf::from(state.path_input.trim().trim_matches('"'));
            let (dir, name) = match (current.parent(), current.file_name()) {
                (Some(parent), Some(name)) if parent.is_dir() => (parent.to_path_buf(), name.to_string_lossy().into_owned()),
                _ => (self.last_dir.clone(), "Untitled.txt".to_owned()),
            };
            let dialog = self
                .open_dialog()
                .set_directory(&dir)
                .set_file_name(&name)
                .add_filter("Text Documents", &["txt"])
                .add_filter("All Files", &["*"]);
            if let Some(path) = dialog.save_file() {
                state.path_input = path.display().to_string();
                state.error = None;
                state.confirm_overwrite = false;
            }
            return Some(Modal::SaveAs(state));
        }

        if !save_clicked {
            return Some(Modal::SaveAs(state));
        }

        let path = match normalize_save_path(&state.path_input, &self.last_dir) {
            Ok(path) => path,
            Err(err) => {
                state.error = Some(err);
                state.confirm_overwrite = false;
                return Some(Modal::SaveAs(state));
            }
        };

        let current_path = self
            .tab_index_by_id(state.tab_id)
            .and_then(|index| self.tabs[index].path.clone());
        if path.exists() && current_path.as_deref() != Some(path.as_path()) && !state.confirm_overwrite {
            state.error = Some("That file already exists. Click Save again to replace it.".to_owned());
            state.confirm_overwrite = true;
            return Some(Modal::SaveAs(state));
        }

        match self.save_tab_to(state.tab_id, &path, state.encoding, state.line_ending) {
            Ok(()) => {
                if state.close_after_save {
                    self.force_close_tab(state.tab_id);
                }
                None
            }
            Err(err) => {
                state.error = Some(err);
                state.confirm_overwrite = false;
                Some(Modal::SaveAs(state))
            }
        }
    }

    fn modal_font(&mut self, ctx: &Context, mut state: FontDialogState) -> Option<Modal> {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.apply_fonts(ctx, &self.font.clone());
            return None;
        }
        if state.changed {
            self.apply_fonts(ctx, &state.choice());
            ctx.request_repaint();
            state.changed = false;
        }
        let mut accept = false;
        let mut cancel = false;
        let mut changed = false;
        let families = &self.catalog.families;
        let mut draft = state;
        let t = theme::current();

        self.modal_shell(ctx, |ui| {
            ui.set_width(600.0);
            modal_title(ui, "Font");
            ui.horizontal_top(|ui| {
                // Left column: family filter and list.
                ui.vertical(|ui| {
                    ui.set_width(260.0);
                    ui.label("Font:");
                    ui.add(
                        TextEdit::singleline(&mut draft.filter)
                            .id(font_filter_id())
                            .hint_text("Type to filter fonts")
                            .desired_width(250.0),
                    );
                    ui.add_space(3.0);
                    Frame::new()
                        .fill(t.window)
                        .stroke(Stroke::new(1.0, t.border))
                        .corner_radius(4)
                        .inner_margin(Margin::same(2))
                        .show(ui, |ui| {
                            ScrollArea::vertical()
                                .id_salt("font_family_list")
                                .max_height(240.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_width(244.0);
                                    let filter = draft.filter.trim().to_lowercase();
                                    let mut shown = 0usize;
                                    for family in families {
                                        if !filter.is_empty() && !family.to_lowercase().contains(&filter) {
                                            continue;
                                        }
                                        shown += 1;
                                        let selected = draft.family == *family;
                                        let button = if selected {
                                            Button::new(RichText::new(family).strong().color(t.accent_dark))
                                                .fill(t.accent_soft)
                                                .stroke(Stroke::new(1.0, t.accent))
                                        } else {
                                            Button::new(family).frame(false)
                                        };
                                        if ui.add(button.min_size(Vec2::new(236.0, 22.0))).clicked() {
                                            draft.family = family.clone();
                                            changed = true;
                                        }
                                    }
                                    if shown == 0 {
                                        ui.label(RichText::new("No matching fonts.").color(theme::current().muted));
                                    }
                                });
                        });
                });

                ui.add_space(18.0);

                // Right column: style, size, and a live preview in the editor font.
                ui.vertical(|ui| {
                    ui.label("Font style:");
                    for (label, bold, italic) in [
                        ("Regular", false, false),
                        ("Bold", true, false),
                        ("Italic", false, true),
                        ("Bold Italic", true, true),
                    ] {
                        let selected = draft.bold == bold && draft.italic == italic;
                        let button = if selected {
                            Button::new(RichText::new(label).strong().color(t.accent_dark))
                                .fill(t.accent_soft)
                                .stroke(Stroke::new(1.0, t.accent))
                        } else {
                            Button::new(label).frame(false)
                        };
                        if ui.add(button.min_size(Vec2::new(150.0, 24.0))).clicked() {
                            draft.bold = bold;
                            draft.italic = italic;
                            changed = true;
                        }
                    }
                    ui.add_space(10.0);
                    ui.label("Size:");
                    let sizes = [8.0f32, 9.0, 10.0, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 24.0, 26.0, 28.0, 36.0, 48.0, 72.0];
                    ComboBox::from_id_salt("font_size")
                        .width(90.0)
                        .selected_text(format!("{}", draft.size))
                        .show_ui(ui, |ui| {
                            for size in sizes {
                                if ui.selectable_value(&mut draft.size, size, format!("{size}")).changed() {
                                    changed = true;
                                }
                            }
                        });
                    ui.add_space(14.0);
                    ui.label("Preview:");
                    Frame::new()
                        .fill(t.faint)
                        .stroke(Stroke::new(1.0, t.border))
                        .corner_radius(5)
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(170.0, 88.0),
                                Layout::centered_and_justified(egui::Direction::TopDown),
                                |ui| {
                                    ui.label(
                                        RichText::new("AaBbCc 123")
                                            .font(FontId::new(26.0, FontFamily::Name(EDITOR_FAMILY.into())))
                                            .color(t.text),
                                    );
                                },
                            );
                        });
                });
            });

            ui.add_space(12.0);
            if let Some(error) = &draft.error {
                ui.colored_label(theme::current().danger, error);
                ui.add_space(4.0);
            }
            button_row(ui, |ui| {
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
                if primary_button(ui, "OK").clicked() {
                    accept = true;
                }
            });
        });

        draft.changed = changed || draft.changed;
        if cancel {
            self.apply_fonts(ctx, &self.font.clone());
            return None;
        }
        if accept {
            self.font = draft.choice();
            self.apply_fonts(ctx, &self.font.clone());
            self.touch();
            return None;
        }
        Some(Modal::Font(draft))
    }

    fn modal_goto(&mut self, ctx: &Context, mut state: GoToState) -> Option<Modal> {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            return None;
        }
        if state.focus {
            state.focus = false;
            select_text_field(ctx, goto_input_id(), 0, true);
        }
        let enter_pressed = ctx.input(|i| i.key_pressed(Key::Enter))
            && ctx.memory(|memory| memory.focused()) == Some(goto_input_id());
        let mut go_clicked = enter_pressed;
        let mut cancel_clicked = false;

        self.modal_shell(ctx, |ui| {
            ui.set_width(340.0);
            modal_title(ui, "Go To Line");
            ui.horizontal(|ui| {
                ui.label("Line number:");
                let response = ui.add(
                    TextEdit::singleline(&mut state.input)
                        .id(goto_input_id())
                        .desired_width(180.0),
                );
                if response.changed() {
                    state.error = None;
                }
            });
            if let Some(error) = &state.error {
                ui.add_space(6.0);
                ui.colored_label(theme::current().danger, error);
            }
            ui.add_space(12.0);
            button_row(ui, |ui| {
                if ui.button("Cancel").clicked() {
                    cancel_clicked = true;
                }
                if primary_button(ui, "Go To").clicked() {
                    go_clicked = true;
                }
            });
        });

        if cancel_clicked {
            return None;
        }
        if !go_clicked {
            return Some(Modal::GoTo(state));
        }

        let index = self.tabs.get(self.active).map(|_| self.active)?;
        let line_count = textfile::total_lines(&self.tabs[index].content);
        let parsed = state.input.trim().parse::<usize>();
        match parsed {
            Ok(line) if (1..=line_count).contains(&line) => {
                if let Some(char_index) = textfile::line_start_char(&self.tabs[index].content, line) {
                    let tab = &mut self.tabs[index];
                    let cursor = CursorSel::caret(char_index);
                    tab.live_cursor = cursor;
                    tab.pending_cursor = Some(cursor);
                    tab.jump_scroll = true;
                    self.focus_editor = true;
                    None
                } else {
                    state.error = Some("That line does not exist.".to_owned());
                    Some(Modal::GoTo(state))
                }
            }
            _ => {
                state.error = Some(format!("Enter a line number from 1 to {line_count}."));
                Some(Modal::GoTo(state))
            }
        }
    }

    fn modal_page_setup(&mut self, ctx: &Context, mut state: PageSetupState) -> Option<Modal> {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            return None;
        }
        let mut accept = false;
        let mut cancel = false;

        self.modal_shell(ctx, |ui| {
            ui.set_width(480.0);
            modal_title(ui, "Page Setup");
            Grid::new("page_setup_grid")
                .num_columns(4)
                .spacing([10.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Margins (inches):");
                    ui.end_row();

                    ui.label("Left:");
                    ui.add(egui::DragValue::new(&mut state.setup.left).speed(0.05).range(0.0..=5.0).fixed_decimals(2).suffix(" in"));
                    ui.label("Right:");
                    ui.add(egui::DragValue::new(&mut state.setup.right).speed(0.05).range(0.0..=5.0).fixed_decimals(2).suffix(" in"));
                    ui.end_row();

                    ui.label("Top:");
                    ui.add(egui::DragValue::new(&mut state.setup.top).speed(0.05).range(0.0..=5.0).fixed_decimals(2).suffix(" in"));
                    ui.label("Bottom:");
                    ui.add(egui::DragValue::new(&mut state.setup.bottom).speed(0.05).range(0.0..=5.0).fixed_decimals(2).suffix(" in"));
                    ui.end_row();

                    ui.label("Header:");
                    ui.add(
                        TextEdit::singleline(&mut state.setup.header)
                            .id(header_input_id())
                            .desired_width(330.0),
                    );
                    ui.end_row();

                    ui.label("Footer:");
                    ui.add(
                        TextEdit::singleline(&mut state.setup.footer)
                            .id(footer_input_id())
                            .desired_width(330.0),
                    );
                    ui.end_row();

                    ui.label("Orientation:");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut state.setup.landscape, false, "Portrait");
                        ui.radio_value(&mut state.setup.landscape, true, "Landscape");
                    });
                    ui.end_row();
                });

            ui.add_space(4.0);
            ui.label(
                RichText::new("Header and footer codes: &f file name, &d date, &t time, &p page number, &P page count, && ampersand.")
                    .size(11.5)
                    .color(theme::current().muted),
            );
            if let Some(error) = &state.error {
                ui.add_space(6.0);
                ui.colored_label(theme::current().danger, error);
            }
            ui.add_space(12.0);
            button_row(ui, |ui| {
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
                if primary_button(ui, "OK").clicked() {
                    accept = true;
                }
            });
        });

        if cancel {
            return None;
        }
        if !accept {
            return Some(Modal::PageSetup(state));
        }
        match state.setup.validate() {
            Ok(()) => {
                self.page_setup = state.setup;
                self.touch();
                None
            }
            Err(err) => {
                state.error = Some(err);
                Some(Modal::PageSetup(state))
            }
        }
    }

    fn modal_confirm_close(&mut self, ctx: &Context, tab_id: u64, name: &str) -> Option<Modal> {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            return None;
        }
        let mut choice: Option<u8> = None;
        self.modal_shell(ctx, |ui| {
            ui.set_width(410.0);
            modal_title(ui, "Quill Notes");
            ui.label(format!("Do you want to save changes to \"{name}\"?"));
            ui.add_space(14.0);
            button_row(ui, |ui| {
                if ui.button("Cancel").clicked() {
                    choice = Some(0);
                }
                if ui.button("Don't Save").clicked() {
                    choice = Some(1);
                }
                if primary_button(ui, "Save").clicked() {
                    choice = Some(2);
                }
            });
        });

        match choice {
            None | Some(0) => Some(Modal::ConfirmClose { tab_id, name: name.to_owned() }),
            Some(1) => {
                self.force_close_tab(tab_id);
                None
            }
            Some(2) => {
                let has_path = self
                    .tab_index_by_id(tab_id)
                    .and_then(|index| self.tabs[index].path.clone());
                match has_path {
                    Some(_) => {
                        self.save_tab(tab_id);
                        if self.modal.is_some() {
                            // Saving failed and opened an error dialog. Keep the tab.
                            return None;
                        }
                        self.force_close_tab(tab_id);
                        None
                    }
                    None => {
                        self.begin_save_as(tab_id, true);
                        None
                    }
                }
            }
            _ => None,
        }
    }

    fn modal_about(&mut self, ctx: &Context) -> Option<Modal> {
        if ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Enter)) {
            return None;
        }
        let mut close = false;
        self.modal_shell(ctx, |ui| {
            ui.set_width(440.0);
            ui.horizontal(|ui| {
                let t = theme::current();
                ui.label(RichText::new("Quill Notes").size(22.0).strong().color(t.text));
                ui.label(RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).size(12.0).color(t.muted));
            });
            ui.add_space(4.0);
            ui.label("A classic notepad with tabs and themes, written in Rust.");
            ui.add_space(10.0);
            ui.label("• Tabs for open documents");
            ui.label("• Remembers its size, position, and maximized state");
            ui.label("• Restores open tabs and unsaved changes on the next start");
            ui.label("• Page Setup, printing, fonts, word wrap, and status bar");
            ui.add_space(10.0);
            ui.label(
                RichText::new("Open tabs are saved automatically in:")
                    .size(12.0)
                    .color(theme::current().muted),
            );
            ui.label(
                RichText::new(self.session_path.display().to_string())
                    .size(12.0)
                    .color(theme::current().muted),
            );
            ui.add_space(14.0);
            button_row(ui, |ui| {
                if primary_button(ui, "OK").clicked() {
                    close = true;
                }
            });
        });
        if close {
            None
        } else {
            Some(Modal::About)
        }
    }

    fn modal_notice(&mut self, ctx: &Context, title: &str, message: &str) -> Option<Modal> {
        if ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Enter)) {
            return None;
        }
        let mut close = false;
        self.modal_shell(ctx, |ui| {
            ui.set_width(440.0);
            modal_title(ui, title);
            ui.label(message);
            ui.add_space(14.0);
            button_row(ui, |ui| {
                if primary_button(ui, "OK").clicked() {
                    close = true;
                }
            });
        });
        if close {
            None
        } else {
            Some(Modal::Notice {
                title: title.to_owned(),
                message: message.to_owned(),
            })
        }
    }
}

impl eframe::App for QuillApp {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Bars and the editor sit flush against each other. Panels take their
        // minimum height from interact_size, so keep the root value small too.
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.spacing_mut().interact_size.y = 16.0;

        if self.parent.is_none()
            && let Some(window) = frame.winit_window()
                && let (Ok(window_handle), Ok(display_handle)) = (window.window_handle(), window.display_handle()) {
                    self.parent = Some(ParentWindow {
                        window: window_handle.as_raw(),
                        display: display_handle.as_raw(),
                    });
                }

        self.track_window(&ctx);

        let title = self.window_title();
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }

        self.handle_shortcuts(&ctx);

        if ctx.input(|input| input.viewport().close_requested()) {
            self.save_session_now(false);
        }

        self.menu_bar(ui, &ctx);
        self.tab_bar(ui);

        if self.show_status_bar {
            egui::Panel::bottom("quill_status_bar")
                .frame(Frame::new().fill(theme::current().chrome))
                .show(ui, |ui| {
                    ui.painter().hline(
                        ui.max_rect().x_range(),
                        ui.max_rect().top(),
                        Stroke::new(1.0, theme::current().border),
                    );
                    self.status_bar(ui);
                });
        }

        egui::CentralPanel::default()
            .frame(Frame::new().fill(theme::current().editor_bg))
            .show(ui, |ui| {
                self.editor_ui(ui);
            });

        self.show_finder(&ctx);
        self.show_modal(&ctx);
        self.auto_save_if_due(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.save_session_now(false);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::current().chrome.to_normalized_gamma_f32()
    }
}

// ---------------------------------------------------------------------------
// Styling helpers
// ---------------------------------------------------------------------------

fn install_style(ctx: &Context, id: ThemeId) {
    theme::set(id);
    let t = theme::current();
    let mut visuals = if t.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    visuals.panel_fill = t.chrome;
    visuals.window_fill = t.window;
    visuals.window_stroke = Stroke::new(1.0, t.border);
    visuals.window_corner_radius = CornerRadius::same(9);
    visuals.menu_corner_radius = CornerRadius::same(6);
    visuals.extreme_bg_color = t.editor_bg;
    visuals.faint_bg_color = t.faint;
    visuals.override_text_color = Some(t.text);
    visuals.selection.bg_fill = t.selection;
    visuals.selection.stroke = Stroke::new(1.0, t.selection_text);
    visuals.hyperlink_color = t.link;
    visuals.widgets.noninteractive.bg_fill = t.chrome;
    visuals.widgets.noninteractive.weak_bg_fill = t.chrome;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, t.text);
    visuals.widgets.inactive.bg_fill = t.inactive;
    visuals.widgets.inactive.weak_bg_fill = t.inactive_weak;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, t.inactive_stroke);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, t.text);
    visuals.widgets.hovered.bg_fill = t.hovered;
    visuals.widgets.hovered.weak_bg_fill = t.hovered_weak;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, t.hovered_stroke);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, t.text);
    visuals.widgets.active.bg_fill = t.active_bg;
    visuals.widgets.active.weak_bg_fill = t.active_weak;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, t.accent_dark);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, t.text);
    visuals.widgets.open.bg_fill = t.hovered;
    visuals.widgets.open.weak_bg_fill = t.hovered_weak;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, t.hovered_stroke);

    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
        &mut visuals.widgets.noninteractive,
    ] {
        widget.corner_radius = CornerRadius::same(5);
    }
    ctx.set_theme(if t.dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.set_visuals(visuals);
    ctx.all_styles_mut(|style| {
        style.text_styles.insert(TextStyle::Body, FontId::new(13.0, FontFamily::Proportional));
        style.text_styles.insert(TextStyle::Button, FontId::new(13.0, FontFamily::Proportional));
        style.text_styles.insert(TextStyle::Small, FontId::new(11.5, FontFamily::Proportional));
        style.text_styles.insert(TextStyle::Heading, FontId::new(18.0, FontFamily::Proportional));
        style.text_styles.insert(TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace));
        style.spacing.button_padding = Vec2::new(10.0, 4.0);
        style.spacing.item_spacing = Vec2::new(6.0, 4.0);
        style.spacing.combo_width = 160.0;
        style.spacing.text_edit_width = 200.0;
        style.spacing.interact_size.y = 24.0;
    });
}

fn modal_title(ui: &mut Ui, title: &str) {
    ui.label(RichText::new(title).size(17.0).strong().color(theme::current().text));
    ui.add_space(10.0);
}

fn primary_button(ui: &mut Ui, text: &str) -> egui::Response {
    let t = theme::current();
    ui.add(
        Button::new(RichText::new(text).color(t.on_accent).strong())
            .fill(t.accent_dark)
            .stroke(Stroke::new(1.0, t.accent_dark))
            .corner_radius(5)
            .min_size(Vec2::new(78.0, 28.0)),
    )
}

/// A fixed-height row of right-aligned dialog buttons.
fn button_row(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), 32.0),
        Layout::right_to_left(Align::Center),
        add,
    );
}

fn menu_item(ui: &mut Ui, label: &str, shortcut: &str, enabled: bool) -> bool {
    let button = if shortcut.is_empty() {
        Button::new(label)
    } else {
        Button::new(label).shortcut_text(shortcut)
    };
    ui.add_enabled(enabled, button).clicked()
}

fn menu_toggle(ui: &mut Ui, label: &str, shortcut: &str, selected: bool) -> bool {
    let text = if selected { format!("✓   {label}") } else { format!("      {label}") };
    let button = if shortcut.is_empty() {
        Button::new(text)
    } else {
        Button::new(text).shortcut_text(shortcut)
    };
    ui.add(button).clicked()
}

fn consume_shortcut(ctx: &Context, modifiers: Modifiers, key: Key) -> bool {
    ctx.input_mut(|input| input.consume_shortcut(&KeyboardShortcut::new(modifiers, key)))
}

fn set_editor_cursor(ctx: &Context, id: Id, cursor: CursorSel, focus: bool) {
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange {
        primary: CCursor::new(cursor.primary),
        secondary: CCursor::new(cursor.secondary),
        h_pos: None,
    }));
    state.store(ctx, id);
    if focus {
        ctx.memory_mut(|memory| memory.request_focus(id));
    }
}

fn select_text_field(ctx: &Context, id: Id, char_count: usize, focus: bool) {
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(0),
        CCursor::new(char_count),
    )));
    state.store(ctx, id);
    if focus {
        ctx.memory_mut(|memory| memory.request_focus(id));
    }
}

// ---------------------------------------------------------------------------
// Path helpers
// ---------------------------------------------------------------------------

fn default_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);
    if let Some(home) = &home {
        let documents = home.join("Documents");
        if documents.is_dir() {
            return documents;
        }
    }
    #[cfg(not(windows))]
    if let Some(home) = home {
        if home.is_dir() {
            return home;
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

fn normalize_save_path(raw: &str, base: &Path) -> Result<PathBuf, String> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("Enter a file name.".to_owned());
    }
    if trimmed.contains('\0') {
        return Err("The file name contains an invalid character.".to_owned());
    }
    let mut path = PathBuf::from(trimmed);
    if path.is_relative() {
        path = base.join(path);
    }
    let Some(name) = path.file_name() else {
        return Err("Enter a file name, not only a folder.".to_owned());
    };
    if name.is_empty() {
        return Err("Enter a file name, not only a folder.".to_owned());
    }
    if path.extension().is_none() {
        path.set_extension("txt");
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_paths_get_txt_and_resolve_relative_names() {
        let base = Path::new("C:/Users/example/Documents");
        assert_eq!(
            normalize_save_path("notes", base).unwrap(),
            base.join("notes.txt")
        );
        assert_eq!(
            normalize_save_path("C:/tmp/readme.md", base).unwrap(),
            PathBuf::from("C:/tmp/readme.md")
        );
        assert_eq!(
            normalize_save_path("  \"diary\"  ", base).unwrap(),
            base.join("diary.txt")
        );
        assert!(normalize_save_path("   ", base).is_err());
    }

    #[test]
    fn undo_and_redo_restore_text_and_dirty_state() {
        let mut tab = Tab::blank(1, "Untitled".to_owned());
        tab.live_cursor = CursorSel::caret(0);
        tab.edit_range(0, 0, "hello", 5);
        assert_eq!(tab.content, "hello");
        assert!(tab.dirty);
        tab.edit_range(5, 5, " world", 11);
        assert_eq!(tab.content, "hello world");
        assert!(tab.undo());
        assert_eq!(tab.content, "hello");
        assert!(tab.undo());
        assert_eq!(tab.content, "");
        assert!(!tab.dirty);
        assert!(tab.redo());
        assert_eq!(tab.content, "hello");
        assert!(tab.dirty);
        tab.edit_range(5, 5, "!", 6);
        assert!(tab.redo.is_empty());
    }

    #[test]
    fn session_tab_restores_unsaved_changes_and_baseline() {
        let saved = TabSession {
            path: None,
            untitled_name: Some("Untitled".to_owned()),
            content: "changed".to_owned(),
            saved_content: Some("original".to_owned()),
            dirty: true,
            encoding: Encoding::Utf16Le,
            line_ending: LineEnding::Lf,
        };
        let tab = Tab::from_session(7, saved);
        assert_eq!(tab.content, "changed");
        assert_eq!(tab.saved_content, "original");
        assert!(tab.dirty);
        assert_eq!(tab.encoding, Encoding::Utf16Le);
    }
}
