//! Small Windows-specific window checks.

/// Make sure a saved outer position still lands on a monitor. If it does not,
/// center the window on the primary monitor's work area.
#[cfg(windows)]
pub fn ensure_window_visible(x: f32, y: f32, width: f32, height: f32) -> (f32, f32, f32, f32) {
    use std::mem::size_of;

    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETWORKAREA, SystemParametersInfoW};

    unsafe {
        let rect = RECT {
            left: x.round() as i32,
            top: y.round() as i32,
            right: (x + width).round() as i32,
            bottom: (y + height).round() as i32,
        };
        let monitor = MonitorFromRect(&rect, MONITOR_DEFAULTTONULL);
        if !monitor.is_null() {
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(monitor, &mut info) != 0 {
                let work = info.rcWork;
                let overlap_w = rect.right.min(work.right) - rect.left.max(work.left);
                let overlap_h = rect.bottom.min(work.bottom) - rect.top.max(work.top);
                let work_w = (work.right - work.left) as f32;
                let work_h = (work.bottom - work.top) as f32;
                if overlap_w >= 120 && overlap_h >= 48 {
                    return (x, y, width.min(work_w).max(320.0), height.min(work_h).max(240.0));
                }
            }
        }

        let mut work: RECT = std::mem::zeroed();
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0) == 0 {
            return (x, y, width, height);
        }
        let work_w = (work.right - work.left) as f32;
        let work_h = (work.bottom - work.top) as f32;
        let w = width.min(work_w).max(320.0);
        let h = height.min(work_h).max(240.0);
        (
            work.left as f32 + ((work_w - w) * 0.5).max(0.0),
            work.top as f32 + ((work_h - h) * 0.5).max(0.0),
            w,
            h,
        )
    }
}

#[cfg(not(windows))]
pub fn ensure_window_visible(x: f32, y: f32, width: f32, height: f32) -> (f32, f32, f32, f32) {
    (x, y, width, height)
}
