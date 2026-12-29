//! Reading, decoding, encoding, and atomically saving plain-text files.

use std::fs;
use std::io::Write;
use std::path::Path;

use encoding_rs::WINDOWS_1252;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Encoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Ansi,
}

impl Encoding {
    pub const ALL: [Encoding; 5] = [
        Encoding::Utf8,
        Encoding::Utf8Bom,
        Encoding::Utf16Le,
        Encoding::Utf16Be,
        Encoding::Ansi,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf8Bom => "UTF-8 with BOM",
            Encoding::Utf16Le => "UTF-16 LE",
            Encoding::Utf16Be => "UTF-16 BE",
            Encoding::Ansi => "ANSI",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineEnding {
    #[default]
    Crlf,
    Lf,
    Cr,
}

impl LineEnding {
    pub const ALL: [LineEnding; 3] = [LineEnding::Crlf, LineEnding::Lf, LineEnding::Cr];

    pub fn label(self) -> &'static str {
        match self {
            LineEnding::Crlf => "Windows (CRLF)",
            LineEnding::Lf => "Unix (LF)",
            LineEnding::Cr => "Macintosh (CR)",
        }
    }

    pub fn separator(self) -> &'static str {
        match self {
            LineEnding::Crlf => "\r\n",
            LineEnding::Lf => "\n",
            LineEnding::Cr => "\r",
        }
    }
}

/// Decode arbitrary bytes into text and report which encoding was detected.
/// Line endings are kept as-is so the original style can be detected. Call
/// [`normalize_newlines`] before editing the text.
pub fn decode(bytes: &[u8]) -> (String, Encoding) {
    let (raw, encoding) = if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        (String::from_utf8_lossy(rest).into_owned(), Encoding::Utf8Bom)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        (decode_utf16(rest, true), Encoding::Utf16Le)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        (decode_utf16(rest, false), Encoding::Utf16Be)
    } else {
        match std::str::from_utf8(bytes) {
            Ok(text) => (text.to_owned(), Encoding::Utf8),
            Err(_) => {
                let (text, _, _) = WINDOWS_1252.decode(bytes);
                (text.into_owned(), Encoding::Ansi)
            }
        }
    };

    (raw, encoding)
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> String {
    let units = bytes.as_chunks::<2>().0.iter().map(|pair| {
        if little_endian {
            u16::from_le_bytes([pair[0], pair[1]])
        } else {
            u16::from_be_bytes([pair[0], pair[1]])
        }
    });
    char::decode_utf16(units)
        .map(|item| item.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// Find which line ending the text uses first. Defaults to Windows CRLF.
pub fn detect_line_ending(text: &str) -> LineEnding {
    let crlf = text.find("\r\n");
    let lf = text.find('\n').filter(|&i| i == 0 || text.as_bytes()[i - 1] != b'\r');
    let cr = text.find('\r').filter(|&i| text.as_bytes().get(i + 1) != Some(&b'\n'));

    let next = [
        (crlf, LineEnding::Crlf),
        (lf, LineEnding::Lf),
        (cr, LineEnding::Cr),
    ]
    .into_iter()
    .filter_map(|(pos, ending)| pos.map(|p| (p, ending)))
    .min_by_key(|(pos, _)| *pos);

    next.map(|(_, ending)| ending).unwrap_or_default()
}

pub fn normalize_newlines(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_owned();
    }
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Convert internal `\n` line endings to the requested style and encode the text.
pub fn encode(text: &str, encoding: Encoding, line_ending: LineEnding) -> Result<Vec<u8>, String> {
    let sep = line_ending.separator();
    let with_endings = if sep == "\n" {
        text.to_owned()
    } else {
        text.replace('\n', sep)
    };

    match encoding {
        Encoding::Utf8 => Ok(with_endings.into_bytes()),
        Encoding::Utf8Bom => {
            let mut out = Vec::with_capacity(with_endings.len() + 3);
            out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            out.extend_from_slice(with_endings.as_bytes());
            Ok(out)
        }
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let mut out = Vec::with_capacity(with_endings.len() * 2 + 2);
            if encoding == Encoding::Utf16Le {
                out.extend_from_slice(&[0xFF, 0xFE]);
            } else {
                out.extend_from_slice(&[0xFE, 0xFF]);
            }
            for unit in with_endings.encode_utf16() {
                let bytes = if encoding == Encoding::Utf16Le {
                    unit.to_le_bytes()
                } else {
                    unit.to_be_bytes()
                };
                out.extend_from_slice(&bytes);
            }
            Ok(out)
        }
        Encoding::Ansi => {
            let (encoded, _, had_errors) = WINDOWS_1252.encode(&with_endings);
            if had_errors {
                Err("Some characters cannot be saved as ANSI. Save the file as UTF-8 instead.".to_owned())
            } else {
                Ok(encoded.into_owned())
            }
        }
    }
}

pub fn load_file(path: &Path) -> Result<(String, Encoding, LineEnding), String> {
    let bytes = fs::read(path).map_err(|err| format!("Could not open the file:\n{err}"))?;
    let (decoded, encoding) = decode(&bytes);
    let line_ending = detect_line_ending(&decoded);
    Ok((normalize_newlines(&decoded), encoding, line_ending))
}

pub fn save_file(
    path: &Path,
    text: &str,
    encoding: Encoding,
    line_ending: LineEnding,
) -> Result<(), String> {
    let bytes = encode(text, encoding, line_ending)?;
    atomic_write(path, &bytes)
}

/// Write bytes to a temporary file next to the destination and then rename it.
/// A crash or full disk leaves the old file intact.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    if !parent.as_os_str().is_empty() && !parent.exists() {
        fs::create_dir_all(parent).map_err(|err| format!("Could not create the folder:\n{err}"))?;
    }
    let name = path
        .file_name()
        .ok_or_else(|| "The file name is not valid.".to_owned())?
        .to_string_lossy();
    let tmp = parent.join(format!(".{name}.{}.tmp", std::process::id()));

    let write_result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();

    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Could not save the file:\n{err}"));
    }
    Ok(())
}

/// 1-based line and column for a cursor position measured in characters.
pub fn line_col(text: &str, char_index: usize) -> (usize, usize) {
    let mut line = 1usize;
    let mut col = 1usize;
    for ch in text.chars().take(char_index) {
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

/// Character index at which the given 1-based line starts. Clamped to the text.
pub fn line_start_char(text: &str, line_number: usize) -> Option<usize> {
    if line_number == 0 {
        return None;
    }
    let mut line = 1usize;
    if line == line_number {
        return Some(0);
    }
    for (index, ch) in text.chars().enumerate() {
        if ch == '\n' {
            line += 1;
            if line == line_number {
                return Some(index + 1);
            }
        }
    }
    None
}

pub fn total_lines(text: &str) -> usize {
    text.chars().filter(|&ch| ch == '\n').count() + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_every_encoding_and_line_ending() {
        let text = "Hello, café!\nSecond line";
        for encoding in Encoding::ALL {
            for ending in LineEnding::ALL {
                let bytes = encode(text, encoding, ending).unwrap();
                let (decoded, detected) = decode(&bytes);
                assert_eq!(detected, encoding);
                assert_eq!(detect_line_ending(&decoded), ending, "{encoding:?} {ending:?}");
                assert_eq!(normalize_newlines(&decoded), text);
            }
        }
    }

    #[test]
    fn detects_crlf_and_old_mac_endings() {
        assert_eq!(detect_line_ending("a\r\nb\nc"), LineEnding::Crlf);
        assert_eq!(detect_line_ending("a\rb\r\nc"), LineEnding::Cr);
        assert_eq!(detect_line_ending("plain"), LineEnding::Crlf);
    }

    #[test]
    fn ansi_reports_unrepresentable_characters() {
        assert!(encode("日本語", Encoding::Ansi, LineEnding::Crlf).is_err());
        assert!(encode("café", Encoding::Ansi, LineEnding::Crlf).is_ok());
    }

    #[test]
    fn line_and_column_are_one_based() {
        let text = "abc\ndef";
        assert_eq!(line_col(text, 0), (1, 1));
        assert_eq!(line_col(text, 3), (1, 4));
        assert_eq!(line_col(text, 4), (2, 1));
        assert_eq!(line_col(text, 6), (2, 3));
        assert_eq!(line_start_char(text, 1), Some(0));
        assert_eq!(line_start_char(text, 2), Some(4));
        assert_eq!(line_start_char(text, 3), None);
        assert_eq!(total_lines("a\nb\n"), 3);
    }

    #[test]
    fn partial_bom_and_truncated_utf16_do_not_panic() {
        let (text, encoding) = decode(&[0xEF, 0xBB]);
        assert_eq!(encoding, Encoding::Ansi);
        assert!(!text.is_empty());
        let (text, encoding) = decode(&[0xFF, 0xFE, 0x41, 0x00, 0x42]);
        assert_eq!(encoding, Encoding::Utf16Le);
        assert_eq!(text, "A");
    }
}
