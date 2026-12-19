//! Small Windows helpers: settings files, registry values, start with
//! Windows, message boxes and window queries.

use glass_taskbar::geom::IRect;
use glass_taskbar::settings::{Restore, Settings};
use std::path::PathBuf;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub fn rect(r: RECT) -> IRect {
    IRect::new(r.left, r.top, r.right, r.bottom)
}

pub fn window_rect(h: HWND) -> IRect {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    rect(r)
}

pub fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn monitor_of(h: HWND) -> (HMONITOR, IRect) {
    unsafe {
        let m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut mi);
        (m, rect(mi.rcMonitor))
    }
}

// ----- files -----

pub fn settings_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("GlassTaskbar")
}

fn settings_path() -> PathBuf {
    settings_dir().join("settings.json")
}

fn restore_path() -> PathBuf {
    settings_dir().join("restore.json")
}

/// The settings, and whether the file was already there (first run if not).
pub fn load_settings() -> (Settings, bool) {
    match std::fs::read_to_string(settings_path()) {
        Ok(t) => (Settings::from_json(&t), true),
        Err(_) => (Settings::default(), false),
    }
}

pub fn save_settings(s: &Settings) {
    let _ = std::fs::create_dir_all(settings_dir());
    let _ = std::fs::write(settings_path(), s.to_json());
}

pub fn load_restore() -> Restore {
    std::fs::read_to_string(restore_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_restore(r: &Restore) {
    if r.is_empty() {
        let _ = std::fs::remove_file(restore_path());
    } else {
        let _ = std::fs::create_dir_all(settings_dir());
        let _ = std::fs::write(restore_path(), serde_json::to_string_pretty(r).unwrap_or_default());
    }
}

// ----- registry -----

pub const ADVANCED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");

pub fn reg_dword(root: HKEY, key: PCWSTR, value: PCWSTR) -> Option<u32> {
    let mut data = 0u32;
    let mut len = 4u32;
    let r = unsafe { RegGetValueW(root, key, value, RRF_RT_REG_DWORD, None, Some(&mut data as *mut u32 as *mut _), Some(&mut len)) };
    r.is_ok().then_some(data)
}

pub fn set_reg_dword(key: PCWSTR, value: PCWSTR, data: Option<u32>) -> bool {
    unsafe {
        let mut k = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, key, None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut k, None).is_err() {
            return false;
        }
        let ok = match data {
            Some(d) => RegSetValueExW(k, value, None, REG_DWORD, Some(&d.to_le_bytes())).is_ok(),
            None => {
                let r = RegDeleteValueW(k, value);
                r.is_ok() || r == ERROR_FILE_NOT_FOUND
            }
        };
        let _ = RegCloseKey(k);
        ok
    }
}

/// Windows' build number, e.g. 19045 (Windows 10) or 22631 (Windows 11).
pub fn build_number() -> u32 {
    let mut buf = [0u16; 32];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut len),
        )
    };
    if r.is_err() {
        return 0;
    }
    from_wide(&buf).trim().parse().unwrap_or(0)
}

/// Tells Explorer that the taskbar settings changed, so it reads them again.
pub fn announce_tray_settings() {
    unsafe {
        let s = wide("TraySettings");
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(s.as_ptr() as isize), SMTO_ABORTIFHUNG, 300, None);
    }
}

// ----- start with Windows -----

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: PCWSTR = w!("Glass Taskbar");

fn exe_command() -> String {
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    format!("\"{exe}\"")
}

pub fn autostart_enabled() -> bool {
    let mut buf = [0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len)) };
    r.is_ok() && from_wide(&buf).eq_ignore_ascii_case(&exe_command())
}

pub fn set_autostart(on: bool) -> bool {
    unsafe {
        let mut key = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut key, None).is_err() {
            return false;
        }
        let ok = if on {
            let v = wide(&exe_command());
            let bytes = std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2);
            RegSetValueExW(key, RUN_VALUE, None, REG_SZ, Some(bytes)).is_ok()
        } else {
            let r = RegDeleteValueW(key, RUN_VALUE);
            r.is_ok() || r == ERROR_FILE_NOT_FOUND
        };
        let _ = RegCloseKey(key);
        ok
    }
}

// ----- dialogs -----

pub fn ask(owner: HWND, title: &str, text: &str) -> bool {
    unsafe { MessageBoxW(Some(owner), &HSTRING::from(text), &HSTRING::from(title), MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND) == IDYES }
}

pub fn tell(owner: HWND, title: &str, text: &str) {
    unsafe {
        MessageBoxW(Some(owner), &HSTRING::from(text), &HSTRING::from(title), MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND);
    }
}

#[allow(dead_code)]
pub fn open_path(path: &str) {
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// True when the window in front fills its whole screen (a game, a video,
/// a presentation). The desktop and the taskbar don't count.
pub fn fullscreen_window(h: HWND) -> Option<IRect> {
    unsafe {
        if h.0.is_null() || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return None;
        }
        let c = class_name(h);
        if matches!(c.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") || c.starts_with("GlassTaskbar.") {
            return None;
        }
        let (_, mon) = monitor_of(h);
        let r = window_rect(h);
        (r.l <= mon.l && r.t <= mon.t && r.r >= mon.r && r.b >= mon.b).then_some(mon)
    }
}
