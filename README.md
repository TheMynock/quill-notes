# Quill Notes

A simple classic notepad with tabs, session restore, and a familiar feel. Written in Rust with egui (eframe).

## Features

- Tabs for open documents
- Remembers window size, position, and maximized state
- Restores open tabs and unsaved changes on the next start
- Save As, Find and Replace, Go To line
- Fonts, word wrap, status bar
- Page Setup and printing (Windows only)
- Eight color themes under Format → Theme: Windows Light, Windows Dark, Windows Classic, Midnight, High Contrast, Gruvbox Light, Gruvbox Dark, Dracula
- Plain-text encodings: UTF-8, UTF-8 with BOM, UTF-16, ANSI; CRLF, LF, or CR line endings

## Download

Get the latest build from the [Releases](../../releases) page.

- **Windows x64**: `QuillNotes-windows-x64.exe`
- **Linux x64**: `QuillNotes-linux-x64`
- **macOS (Apple Silicon and Intel)**: `QuillNotes-macos-universal`

The Windows build is tested. The Linux and macOS builds are made by GitHub Actions from the same source and are not tested by hand.

## Build from source

You need Rust 1.95 or newer.

```sh
cargo build --release
```

The program is written in `target/release/QuillNotes` (`QuillNotes.exe` on Windows).

On Linux, install these packages first:

```sh
sudo apt-get install -y libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libgtk-3-dev
```

## Platform notes

The program uses Windows for these parts:

- **Printing and Page Setup** use the Windows print dialog and GDI. On Linux and macOS the Print command shows a message that printing is only available on Windows.
- **Window position check** uses the Windows monitor API. On other systems the saved position is used as-is.
- **Icon and file details** in the `.exe` are set with a Windows resource.

Everything else works the same on all systems: editor, tabs, sessions, fonts, file dialogs, and themes.

## Where settings are stored

- Windows: `%APPDATA%\Quill Notes\session.json`
- macOS: `~/Library/Application Support/Quill Notes/session.json`
- Linux: `$XDG_DATA_HOME/Quill Notes/session.json` or `~/.local/share/Quill Notes/session.json`

Set `QUILL_NOTES_DATA_DIR` to use another folder.

## Project layout

- `src/main.rs`: program start and window setup
- `src/app.rs`: the application, menus, tabs, dialogs
- `src/theme.rs`: color themes
- `src/session.rs`: session save and restore
- `src/textfile.rs`: reading, decoding, and saving text files
- `src/search.rs`: find and replace
- `src/fonts.rs`: installed font discovery
- `src/print.rs`: Page Setup and printing
- `src/platform.rs`: window position checks
- `assets/`: icon files
- `tools/make_icon.py`: script that made the icon
