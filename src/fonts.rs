//! Installed-font discovery and egui font registration.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use fontdb::{Database, Source, Stretch, Style};

use crate::session::FontChoice;

const UI_FONT: &str = "quill-ui";
const EDITOR_FONT: &str = "quill-editor";
pub const EDITOR_FAMILY: &str = "QuillEditor";

const RECOMMENDED: &[&str] = &[
    "Consolas",
    "Cascadia Mono",
    "Cascadia Code",
    "Lucida Console",
    "Courier New",
    "Segoe UI",
    "Calibri",
    "Arial",
    "Times New Roman",
    "Cambria",
    "Georgia",
    "Verdana",
    "Tahoma",
];

/// A font face on disk. The file is read only when the face is used.
#[derive(Clone)]
struct FaceRef {
    path: PathBuf,
    index: u32,
    weight: u16,
    stretch: u16,
}

impl FaceRef {
    fn score(&self, bold: bool) -> (u16, u16) {
        let target = if bold { 700 } else { 400 };
        (
            self.weight.abs_diff(target),
            self.stretch.abs_diff(Stretch::Normal.to_number()),
        )
    }
}

#[derive(Clone, Default)]
struct FamilyFaces {
    regular: Option<FaceRef>,
    bold: Option<FaceRef>,
    italic: Option<FaceRef>,
    bold_italic: Option<FaceRef>,
}

impl FamilyFaces {
    fn slot(&mut self, bold: bool, italic: bool) -> &mut Option<FaceRef> {
        match (bold, italic) {
            (false, false) => &mut self.regular,
            (true, false) => &mut self.bold,
            (false, true) => &mut self.italic,
            (true, true) => &mut self.bold_italic,
        }
    }

    fn pick(&self, bold: bool, italic: bool) -> Option<&FaceRef> {
        match (bold, italic) {
            (false, false) => self.regular.as_ref(),
            (true, false) => self.bold.as_ref().or(self.regular.as_ref()),
            (false, true) => self.italic.as_ref().or(self.regular.as_ref()),
            (true, true) => self
                .bold_italic
                .as_ref()
                .or(self.italic.as_ref())
                .or(self.bold.as_ref())
                .or(self.regular.as_ref()),
        }
    }
}

pub struct FontCatalog {
    faces: HashMap<String, FamilyFaces>,
    pub families: Vec<String>,
}

impl FontCatalog {
    pub fn new() -> Self {
        let mut db = Database::new();
        db.load_system_fonts();

        // Read the face list once and keep only paths. This lets the font
        // database and its face metadata be freed before the window opens.
        let mut available: BTreeSet<String> = BTreeSet::new();
        let mut faces: HashMap<String, FamilyFaces> = HashMap::new();
        for face in db.faces() {
            let Some((Source::File(path), index)) = db.face_source(face.id) else {
                continue;
            };
            let bold = face.weight.0 >= 600;
            let italic = matches!(face.style, Style::Italic | Style::Oblique);
            let face_ref = FaceRef {
                path,
                index,
                weight: face.weight.0,
                stretch: face.stretch.to_number(),
            };
            for (name, _) in &face.families {
                available.insert(name.clone());
                let slot = faces.entry(name.clone()).or_default().slot(bold, italic);
                let better = match slot {
                    Some(current) => face_ref.score(bold) < current.score(bold),
                    None => true,
                };
                if better {
                    *slot = Some(face_ref.clone());
                }
            }
        }
        drop(db);

        let mut families: Vec<String> = Vec::new();
        for name in RECOMMENDED {
            if available.contains(*name) {
                families.push((*name).to_owned());
            }
        }
        for name in &available {
            if !RECOMMENDED.contains(&name.as_str()) {
                families.push(name.clone());
            }
        }

        Self { faces, families }
    }

    fn face_data(&self, family: &str, bold: bool, italic: bool) -> Option<(Vec<u8>, u32)> {
        let face = self.faces.get(family)?.pick(bold, italic)?;
        let data = std::fs::read(&face.path).ok()?;
        Some((data, face.index))
    }

    /// Replace the egui font set with Segoe UI (when installed), the classic
    /// built-in fallbacks, and the selected editor face.
    pub fn apply(&self, ctx: &egui::Context, chosen: &FontChoice) {
        let mut defs = FontDefinitions::default();
        let mut have_ui_font = false;

        if let Some((data, index)) = self.face_data("Segoe UI", false, false) {
            let mut font = FontData::from_owned(data);
            font.index = index;
            defs.font_data.insert(UI_FONT.to_owned(), Arc::new(font));
            defs.families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, UI_FONT.to_owned());
            have_ui_font = true;
        }

        let mut editor_chain = Vec::new();
        if let Some((data, index)) = self.face_data(&chosen.family, chosen.bold, chosen.italic) {
            let mut font = FontData::from_owned(data);
            font.index = index;
            defs.font_data.insert(EDITOR_FONT.to_owned(), Arc::new(font));
            editor_chain.push(EDITOR_FONT.to_owned());
        }
        // "Hack" is one of egui's built-in monospace faces and always exists.
        editor_chain.push("Hack".to_owned());
        if have_ui_font {
            editor_chain.push(UI_FONT.to_owned());
        }
        defs.families
            .insert(FontFamily::Name(EDITOR_FAMILY.into()), editor_chain);

        ctx.set_fonts(defs);
    }
}
