//! Page Setup and printing. Printing uses the Windows GDI print dialog.

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

use crate::session::FontChoice;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PageSetup {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    pub header: String,
    pub footer: String,
    pub landscape: bool,
}

impl Default for PageSetup {
    fn default() -> Self {
        Self {
            left: 0.75,
            right: 0.75,
            top: 0.75,
            bottom: 0.75,
            header: "&f".to_owned(),
            footer: "Page &p".to_owned(),
            landscape: false,
        }
    }
}

impl PageSetup {
    /// Expand Notepad-style header/footer codes:
    /// `&f` file name, `&d` date, `&t` time, `&p` page, `&P` page count, `&&` ampersand.
    pub fn expand(&self, template: &str, page: usize, total: usize, doc_name: &str, now: &DateTime<Local>) -> String {
        let mut out = String::new();
        let mut chars = template.chars();
        while let Some(ch) = chars.next() {
            if ch != '&' {
                out.push(ch);
                continue;
            }
            match chars.next() {
                Some('f' | 'F') => out.push_str(doc_name),
                Some('d' | 'D') => out.push_str(&now.format("%m/%d/%Y").to_string()),
                Some('t' | 'T') => out.push_str(now.format("%-I:%M %p").to_string().trim_start()),
                Some('p') => out.push_str(&page.to_string()),
                Some('P') => out.push_str(&total.to_string()),
                Some('&') => out.push('&'),
                Some(other) => {
                    out.push('&');
                    out.push(other);
                }
                None => out.push('&'),
            }
        }
        out
    }

    /// Check that the margins leave usable room for a page.
    pub fn validate(&self) -> Result<(), String> {
        for (name, value) in [
            ("left", self.left),
            ("right", self.right),
            ("top", self.top),
            ("bottom", self.bottom),
        ] {
            if !value.is_finite() || !(0.0..=5.0).contains(&value) {
                return Err(format!("The {name} margin must be between 0 and 5 inches."));
            }
        }
        if self.left + self.right > 7.0 || self.top + self.bottom > 9.0 {
            return Err("The margins are too large for a page.".to_owned());
        }
        Ok(())
    }
}

fn expand_tabs(line: &str, tab_width: usize) -> String {
    let mut out = String::with_capacity(line.len() + 8);
    let mut col = 0usize;
    for ch in line.chars() {
        if ch == '\t' {
            let spaces = tab_width - (col % tab_width);
            out.extend(std::iter::repeat_n(' ', spaces));
            col += spaces;
        } else {
            out.push(ch);
            col += 1;
        }
    }
    out
}

#[cfg(not(windows))]
pub fn print_document(
    _owner_hwnd: usize,
    _doc_name: &str,
    _text: &str,
    _font: &FontChoice,
    _setup: &PageSetup,
) -> Result<(), String> {
    Err("Printing is only available on Windows.".to_owned())
}

#[cfg(windows)]
pub fn print_document(
    owner_hwnd: usize,
    doc_name: &str,
    text: &str,
    font: &FontChoice,
    setup: &PageSetup,
) -> Result<(), String> {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows_sys::Win32::UI::Controls::Dialogs::{
        PD_HIDEPRINTTOFILE, PD_NOPAGENUMS, PD_NOSELECTION, PD_RETURNDC, PRINTDLGW, PrintDlgW,
    };

    setup.validate()?;

    let mut pd: PRINTDLGW = unsafe { std::mem::zeroed() };
    pd.lStructSize = std::mem::size_of::<PRINTDLGW>() as u32;
    pd.hwndOwner = owner_hwnd as *mut core::ffi::c_void;
    pd.Flags = PD_RETURNDC | PD_NOSELECTION | PD_NOPAGENUMS | PD_HIDEPRINTTOFILE;

    let accepted = unsafe { PrintDlgW(&mut pd) };
    if accepted == 0 {
        // Cancel and failure both return zero.
        return Ok(());
    }

    // The DC returned by ResetDCW may differ from pd.hDC, so track the one we must delete.
    let mut owned_hdc = pd.hDC;
    let result = (|| -> Result<usize, String> {
        let mut hdc = pd.hDC;
        if hdc.is_null() {
            return Err("Windows did not return a printer.".to_owned());
        }

        // Apply the orientation from Page Setup to the printer's device mode.
        unsafe {
            use windows_sys::Win32::Graphics::Gdi::{
                DMORIENT_LANDSCAPE, DMORIENT_PORTRAIT, DM_ORIENTATION, ResetDCW,
            };
            if !pd.hDevMode.is_null() {
                let devmode = GlobalLock(pd.hDevMode) as *mut windows_sys::Win32::Graphics::Gdi::DEVMODEW;
                if !devmode.is_null() {
                    (*devmode).dmFields |= DM_ORIENTATION;
                    (*devmode).Anonymous1.Anonymous1.dmOrientation = if setup.landscape {
                        DMORIENT_LANDSCAPE as i16
                    } else {
                        DMORIENT_PORTRAIT as i16
                    };
                    let updated = ResetDCW(hdc, devmode);
                    GlobalUnlock(pd.hDevMode);
                    if !updated.is_null() {
                        hdc = updated;
                        owned_hdc = updated;
                    }
                }
            }
        }

        draw_document(hdc, doc_name, text, font, setup)
    })();

    unsafe {
        use windows_sys::Win32::Graphics::Gdi::DeleteDC;
        if !owned_hdc.is_null() {
            DeleteDC(owned_hdc);
        }
        if !pd.hDevMode.is_null() {
            GlobalFree(pd.hDevMode);
        }
        if !pd.hDevNames.is_null() {
            GlobalFree(pd.hDevNames);
        }
    }

    result.map(|_pages| ())
}

#[cfg(windows)]
fn draw_document(
    hdc: windows_sys::Win32::Graphics::Gdi::HDC,
    doc_name: &str,
    text: &str,
    font: &FontChoice,
    setup: &PageSetup,
) -> Result<usize, String> {
    use std::mem::size_of;

    use windows_sys::Win32::Foundation::SIZE;
    use windows_sys::Win32::Graphics::Gdi::{
        CreateFontW, DEFAULT_CHARSET, GetDeviceCaps, GetTextExtentPoint32W, GetTextMetricsW,
        HGDIOBJ, HORZRES, LOGPIXELSX, LOGPIXELSY, SelectObject, SetBkMode, SetTextColor,
        TEXTMETRICW, TRANSPARENT, TextOutW, VERTRES,
    };
    use windows_sys::Win32::Storage::Xps::{DOCINFOW, EndDoc, EndPage, StartDocW, StartPage};

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn text_width(hdc: windows_sys::Win32::Graphics::Gdi::HDC, text: &str) -> i32 {
        if text.is_empty() {
            return 0;
        }
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE { cx: 0, cy: 0 };
        let ok = unsafe { GetTextExtentPoint32W(hdc, units.as_ptr(), units.len() as i32, &mut size) };
        if ok == 0 { 0 } else { size.cx }
    }

    fn wrap_line(
        hdc: windows_sys::Win32::Graphics::Gdi::HDC,
        raw: &str,
        max_width: i32,
        space_width: i32,
    ) -> Vec<String> {
        let expanded = expand_tabs(raw, 8);
        let max_width = max_width.max(20);
        let mut lines: Vec<String> = Vec::new();
        let mut current = String::new();
        let mut current_width = 0i32;

        for ch in expanded.chars() {
            let char_width = if ch == ' ' {
                space_width
            } else {
                text_width(hdc, &ch.to_string()).max(1)
            };
            if current_width + char_width > max_width && !current.is_empty() {
                if ch == ' ' {
                    lines.push(std::mem::take(&mut current));
                    current_width = 0;
                    continue;
                }
                if let Some(pos) = current.rfind(' ') {
                    let (head, tail) = current.split_at(pos);
                    let tail = tail.trim_start_matches(' ');
                    if !head.is_empty() {
                        lines.push(head.to_owned());
                        current = format!("{tail}{ch}");
                        current_width = text_width(hdc, &current);
                        continue;
                    }
                }
                lines.push(std::mem::take(&mut current));
                current_width = 0;
            }
            current.push(ch);
            current_width += char_width;
        }
        if !current.is_empty() || expanded.is_empty() {
            lines.push(current);
        }
        lines
    }

    let dpi_x = unsafe { GetDeviceCaps(hdc, LOGPIXELSX as i32) }.max(1);
    let dpi_y = unsafe { GetDeviceCaps(hdc, LOGPIXELSY as i32) }.max(1);
    let page_w = unsafe { GetDeviceCaps(hdc, HORZRES as i32) };
    let page_h = unsafe { GetDeviceCaps(hdc, VERTRES as i32) };
    if page_w <= 0 || page_h <= 0 {
        return Err("The printer reported an invalid page size.".to_owned());
    }

    let margin_left = (setup.left * dpi_x as f32).round() as i32;
    let margin_right = (setup.right * dpi_x as f32).round() as i32;
    let margin_top = (setup.top * dpi_y as f32).round() as i32;
    let margin_bottom = (setup.bottom * dpi_y as f32).round() as i32;
    let content_width = page_w - margin_left - margin_right;
    if content_width < 100 {
        return Err("The left and right margins leave no room for text.".to_owned());
    }

    unsafe {
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, 0);
    }

    let body_px = -((font.size.clamp(4.0, 144.0) * dpi_y as f32 / 72.0).round() as i32).max(1);
    let body_face = wide(&font.family);
    let body_font = unsafe {
        CreateFontW(
            body_px,
            0,
            0,
            0,
            if font.bold { 700 } else { 400 },
            u32::from(font.italic),
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            5, // CLEARTYPE_QUALITY
            0,
            body_face.as_ptr(),
        )
    };
    let header_px = -((8.5 * dpi_y as f32 / 72.0).round() as i32).max(1);
    let header_face = wide("Segoe UI");
    let header_font = unsafe { CreateFontW(header_px, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 5, 0, header_face.as_ptr()) };
    if body_font.is_null() || header_font.is_null() {
        if !body_font.is_null() {
            unsafe { windows_sys::Win32::Graphics::Gdi::DeleteObject(body_font as HGDIOBJ) };
        }
        if !header_font.is_null() {
            unsafe { windows_sys::Win32::Graphics::Gdi::DeleteObject(header_font as HGDIOBJ) };
        }
        return Err("Could not create a font for the printer.".to_owned());
    }

    let old_body = unsafe { SelectObject(hdc, body_font as HGDIOBJ) };
    let mut metrics: TEXTMETRICW = unsafe { std::mem::zeroed() };
    unsafe { GetTextMetricsW(hdc, &mut metrics) };
    let line_height = metrics.tmHeight.max(1) + (dpi_y / 144).max(1);
    let space_width = text_width(hdc, " ").max(1);

    unsafe { SelectObject(hdc, header_font as HGDIOBJ) };
    let mut header_metrics: TEXTMETRICW = unsafe { std::mem::zeroed() };
    unsafe { GetTextMetricsW(hdc, &mut header_metrics) };
    let header_height = header_metrics.tmHeight.max(1);
    let header_gap = (dpi_y / 36).max(2);

    let has_header = !setup.header.trim().is_empty();
    let has_footer = !setup.footer.trim().is_empty();
    let header_reserve = if has_header { header_height + header_gap } else { 0 };
    let footer_reserve = if has_footer { header_height + header_gap } else { 0 };
    let body_top = margin_top + header_reserve;
    let body_height = page_h - body_top - margin_bottom - footer_reserve;
    if body_height < line_height {
        unsafe {
            SelectObject(hdc, old_body);
            windows_sys::Win32::Graphics::Gdi::DeleteObject(body_font as HGDIOBJ);
            windows_sys::Win32::Graphics::Gdi::DeleteObject(header_font as HGDIOBJ);
        }
        return Err("The top and bottom margins leave no room for text.".to_owned());
    }
    let lines_per_page = (body_height / line_height).max(1) as usize;

    // Lay out the document into pages. Select the body font while measuring.
    unsafe { SelectObject(hdc, body_font as HGDIOBJ) };
    let mut pages: Vec<Vec<String>> = vec![Vec::new()];
    for raw in text.split('\n') {
        for line in wrap_line(hdc, raw, content_width, space_width) {
            if pages.last().is_some_and(|page| page.len() >= lines_per_page) {
                pages.push(Vec::new());
            }
            pages.last_mut().expect("at least one page").push(line);
        }
    }
    let total_pages = pages.len();
    let now = Local::now();

    unsafe { SelectObject(hdc, body_font as HGDIOBJ) };
    let doc_title_wide = wide(&format!("Quill Notes - {doc_name}"));
    let doc_info = DOCINFOW {
        cbSize: size_of::<DOCINFOW>() as i32,
        lpszDocName: doc_title_wide.as_ptr(),
        lpszOutput: std::ptr::null(),
        lpszDatatype: std::ptr::null(),
        fwType: 0,
    };
    let job = unsafe { StartDocW(hdc, &doc_info) };
    if job <= 0 {
        unsafe {
            SelectObject(hdc, old_body);
            windows_sys::Win32::Graphics::Gdi::DeleteObject(body_font as HGDIOBJ);
            windows_sys::Win32::Graphics::Gdi::DeleteObject(header_font as HGDIOBJ);
        }
        return Err("The printer did not accept the document.".to_owned());
    }

    let mut print_result: Result<usize, String> = Ok(total_pages);
    'pages: for (index, lines) in pages.iter().enumerate() {
        let page_number = index + 1;
        if unsafe { StartPage(hdc) } <= 0 {
            print_result = Err("The printer could not start a page.".to_owned());
            break 'pages;
        }

        unsafe { SelectObject(hdc, body_font as HGDIOBJ) };
        for (row, line) in lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let units: Vec<u16> = line.encode_utf16().collect();
            let y = body_top + row as i32 * line_height;
            unsafe { TextOutW(hdc, margin_left, y, units.as_ptr(), units.len() as i32) };
        }

        unsafe { SelectObject(hdc, header_font as HGDIOBJ) };
        if has_header {
            let header = setup.expand(&setup.header, page_number, total_pages, doc_name, &now);
            let units: Vec<u16> = header.encode_utf16().collect();
            if !units.is_empty() {
                unsafe { TextOutW(hdc, margin_left, margin_top, units.as_ptr(), units.len() as i32) };
            }
        }
        if has_footer {
            let footer = setup.expand(&setup.footer, page_number, total_pages, doc_name, &now);
            let units: Vec<u16> = footer.encode_utf16().collect();
            if !units.is_empty() {
                let y = page_h - margin_bottom - header_height;
                unsafe { TextOutW(hdc, margin_left, y, units.as_ptr(), units.len() as i32) };
            }
        }

        if unsafe { EndPage(hdc) } <= 0 {
            print_result = Err("The printer reported an error while printing a page.".to_owned());
            break 'pages;
        }
    }

    let end_result = unsafe { EndDoc(hdc) };
    if print_result.is_ok() && end_result <= 0 {
        print_result = Err("The printer reported an error at the end of the job.".to_owned());
    }

    unsafe {
        // Select the original object back first; a selected font cannot be deleted.
        SelectObject(hdc, old_body);
        windows_sys::Win32::Graphics::Gdi::DeleteObject(body_font as HGDIOBJ);
        windows_sys::Win32::Graphics::Gdi::DeleteObject(header_font as HGDIOBJ);
    }
    print_result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_header_and_footer_codes() {
        use chrono::TimeZone;

        let now = Local.with_ymd_and_hms(2026, 12, 28, 15, 4, 5).single().unwrap();
        let setup = PageSetup::default();
        assert_eq!(setup.expand("&f", 1, 3, "notes.txt", &now), "notes.txt");
        assert_eq!(setup.expand("Page &p of &P", 2, 3, "a", &now), "Page 2 of 3");
        assert_eq!(setup.expand("&d &t", 1, 1, "a", &now), "12/28/2026 3:04 PM");
        assert_eq!(setup.expand("R&&D &&&p", 4, 4, "a", &now), "R&D &4");
        assert_eq!(setup.expand("no codes", 1, 1, "a", &now), "no codes");
    }

    #[test]
    fn tabs_expand_to_eight_column_stops() {
        assert_eq!(expand_tabs("a\tb", 8), "a       b");
        assert_eq!(expand_tabs("12345678\tx", 8), "12345678        x");
    }

    #[test]
    fn rejects_bad_margins() {
        let mut setup = PageSetup::default();
        assert!(setup.validate().is_ok());
        setup.left = 4.0;
        setup.right = 4.0;
        assert!(setup.validate().is_err());
        setup.left = f32::NAN;
        assert!(setup.validate().is_err());
    }
}
