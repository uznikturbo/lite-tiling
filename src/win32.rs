use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, RECT, TRUE};
use windows_sys::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForMonitor, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BeginDeferWindowPos, DeferWindowPos, EndDeferWindowPos, EnumWindows, GetForegroundWindow,
    GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed, PostMessageW,
    SetForegroundWindow, ShowWindow, GWL_EXSTYLE, GW_OWNER, SWP_NOACTIVATE, SWP_NOZORDER,
    SW_RESTORE, WM_CLOSE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};

const DWMWA_BORDER_COLOR: u32 = 34;
const DWMWA_COLOR_DEFAULT: u32 = 0xFFFF_FFFF;

pub fn set_window_border_color(hwnd_raw: isize, rgb: Option<u32>) {
    unsafe {
        let hwnd = hwnd_raw as HWND;
        if IsWindow(hwnd) == 0 {
            return;
        }

        let color: u32 = match rgb {
            Some(c) => {
                let r = (c >> 16) & 0xFF;
                let g = (c >> 8) & 0xFF;
                let b = c & 0xFF;
                (b << 16) | (g << 8) | r
            }
            None => DWMWA_COLOR_DEFAULT,
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &color as *const u32 as *const c_void,
            size_of::<u32>() as u32,
        );
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(self) -> i32 {
        self.right - self.left
    }

    pub fn height(self) -> i32 {
        self.bottom - self.top
    }

    pub fn center(self) -> (i32, i32) {
        ((self.left + self.right) / 2, (self.top + self.bottom) / 2)
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

impl From<RECT> for Rect {
    fn from(r: RECT) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

#[derive(Clone, Debug)]
pub struct MonitorInfo {
    pub handle: isize,
    pub device_name: String,
    pub work_area: Rect,
    pub scale: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct WindowPlacement {
    pub hwnd: isize,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

pub fn enable_dpi_awareness() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

pub fn get_monitors() -> Vec<MonitorInfo> {
    let mut monitors: Vec<MonitorInfo> = Vec::new(); 
    let ptr = &mut monitors as *mut Vec<MonitorInfo> as LPARAM;
    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(enum_monitor_proc), ptr);
    }
    monitors
}

unsafe extern "system" fn enum_monitor_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let monitors = &mut * (lparam as *mut Vec<MonitorInfo>);

    let mut info: MONITORINFOEXW = zeroed();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;

    if GetMonitorInfoW(hmonitor, &mut info as *mut MONITORINFOEXW as *mut _) != 0 {
        let mut dpi_x: u32 = 96;
        let mut dpi_y: u32 = 96;
        let _ = GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);

        let device_name = utf16_z_to_string(&info.szDevice);
        monitors.push(MonitorInfo {
            handle: hmonitor as isize,
            device_name,
            work_area: Rect::from(info.monitorInfo.rcWork),
            scale: dpi_x as f32 / 96.0,
        });
    }

    TRUE
}

pub fn get_manageable_windows() -> Vec<isize> {
    let mut windows: Vec<isize> = Vec::new();
    let ptr = &mut windows as *mut Vec<isize> as LPARAM;
    unsafe {
        EnumWindows(Some(enum_window_proc), ptr);
    }
    windows
}

unsafe extern "system" fn enum_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if is_manageable_window(hwnd as isize) {
        let windows = &mut *(lparam as *mut Vec<isize>);
        windows.push(hwnd as isize);
    }
    TRUE
}

pub fn is_manageable_window(hwnd_raw: isize) -> bool {
    let hwnd = hwnd_raw as HWND;
    if hwnd.is_null() {
        return false;
    }

    unsafe {
        if IsWindow(hwnd) == 0 || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return false;
        }

        if GetWindowTextLengthW(hwnd) == 0 {
            return false;
        }

        let mut cloaked: u32 = 0;
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut u32 as *mut c_void,
            size_of::<u32>() as u32,
        );
        if hr == 0 && cloaked != 0 {
            return false;
        }

        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & WS_EX_TOOLWINDOW) != 0 || (ex_style & WS_EX_NOACTIVATE) != 0 {
            return false;
        }

        let has_app_window = (ex_style & WS_EX_APPWINDOW) != 0;
        if !GetWindow(hwnd, GW_OWNER).is_null() && !has_app_window {
            return false;
        }

        true
    }
}

pub fn get_window_rect(hwnd_raw: isize) -> Option<Rect> {
    unsafe {
        let mut rect: RECT = zeroed();
        if GetWindowRect(hwnd_raw as HWND, &mut rect) != 0 {
            Some(Rect::from(rect))
        } else {
            None
        }
    }
}

pub fn get_window_title(hwnd_raw: isize) -> String {
    unsafe {
        let hwnd = hwnd_raw as HWND;
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), len + 1);
        if copied <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}

pub fn get_window_exe_name(hwnd_raw: isize) -> String {
    unsafe {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd_raw as HWND, &mut pid);
        if pid == 0 {
            return String::new();
        }

        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return String::new();
        }

        let mut buf = vec![0u16; 1012];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(process);

        if ok == 0 || size == 0 {
            return String::new();
        }

        let full_path = String::from_utf16_lossy(&buf[..size as usize]);
        full_path
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or("")
            .to_string()
        }
}

pub fn get_invisible_borders(hwnd_raw: isize) -> (i32, i32, i32, i32) {
    unsafe {
        let hwnd = hwnd_raw as HWND;
        let mut win_rect: RECT = zeroed();
        let mut frame_rect: RECT = zeroed();

        if GetWindowRect(hwnd, &mut win_rect) == 0 {
            return (0, 0, 0, 0);
        }

        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            &mut frame_rect as *mut RECT as *mut c_void,
            size_of::<RECT>() as u32,
        );

        if hr != 0 {
            return (0, 0, 0, 0);
        }

        let left = frame_rect.left - win_rect.left;
        let top  = frame_rect.top - win_rect.top;
        let right = frame_rect.right - win_rect.right;
        let bottom = frame_rect.bottom - win_rect.bottom;

        (left, top, right, bottom)
    }
}

pub fn apply_placements(placements: &[WindowPlacement]) {
    if placements.is_empty() {
        return;
    }

    unsafe {
        let hdwp = BeginDeferWindowPos(placements.len() as i32);
        if hdwp.is_null() {
            return;
        }

        let mut current = hdwp;
        for p in placements {
            let hwnd = p.hwnd as HWND;
            if IsWindow(hwnd) == 0 {
                continue;
            }

            if IsZoomed(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }

            let (bl, bt, br, bb) = get_invisible_borders(p.hwnd);
            let x = p.x - bl;
            let y = p.y - bt;
            let w = (p.width + bl + br).max(100);
            let h = (p.height + bt + bb).max(100);

            let next = DeferWindowPos(
                current,
                hwnd,
                null_mut(),
                x,
                y,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            if !next.is_null() {
                current = next;
            }
        }

        EndDeferWindowPos(current);
    }
}

pub fn get_foreground_window() -> Option<isize> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            None
        } else {
            Some(hwnd as isize)
        }
    }
}

pub fn focus_window(hwnd_raw: isize) {
    unsafe {
        let hwnd = hwnd_raw as HWND;
        if IsWindow(hwnd) != 0 {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            SetForegroundWindow(hwnd);
        }
    }
}

pub fn close_window(hwnd_raw: isize) {
    unsafe {
        let hwnd = hwnd_raw as HWND;
        if IsWindow(hwnd) != 0 {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    }
}

fn utf16_z_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

