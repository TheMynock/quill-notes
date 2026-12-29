#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod fonts;
mod platform;
mod print;
mod search;
mod session;
mod textfile;
mod theme;

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{IconData, ViewportBuilder};

use crate::app::QuillApp;
use crate::session::{
    MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, load_or_backup, session_path,
};

fn main() -> eframe::Result {
    let path = session_path();
    let session = load_or_backup(&path).unwrap_or_default();
    let cli_files: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .filter(|arg| !arg.is_empty())
        .map(PathBuf::from)
        .collect();

    let saved_window = session.window.clone();
    let icon_rgba = include_bytes!("../assets/icon_256.rgba").to_vec();

    let mut viewport = ViewportBuilder::default()
        .with_title("Quill Notes")
        .with_app_id("QuillNotes")
        .with_inner_size([
            saved_window.width.max(MIN_WINDOW_WIDTH),
            saved_window.height.max(MIN_WINDOW_HEIGHT),
        ])
        .with_min_inner_size([MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT])
        .with_icon(Arc::new(IconData {
            rgba: icon_rgba,
            width: 256,
            height: 256,
        }));

    let mut centered = true;
    if let (Some(x), Some(y)) = (saved_window.x, saved_window.y) {
        let (x, y, width, height) =
            platform::ensure_window_visible(x, y, saved_window.width, saved_window.height);
        viewport = viewport
            .with_position([x, y])
            .with_inner_size([width.max(MIN_WINDOW_WIDTH), height.max(MIN_WINDOW_HEIGHT)]);
        centered = false;
    }
    if saved_window.maximized {
        viewport = viewport.with_maximized(true);
    }

    let options = eframe::NativeOptions {
        viewport,
        centered,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        "Quill Notes",
        options,
        Box::new(move |cc| {
            Ok(Box::new(QuillApp::new(
                cc,
                path.clone(),
                session,
                cli_files,
            )))
        }),
    )
}
