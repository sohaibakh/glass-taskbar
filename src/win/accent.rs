//! The taskbar's background effect, through user32's
//! SetWindowCompositionAttribute (not in the public headers, but present on
//! Windows 10 and 11 and used by apps like TranslucentTB).

use glass_taskbar::settings::{Look, Settings};
use std::sync::OnceLock;
use windows::core::{s, BOOL};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::*;

const WCA_ACCENT_POLICY: u32 = 19;
pub const ACCENT_TRANSPARENT_GRADIENT: u32 = 2;
pub const ACCENT_BLUR: u32 = 3;
pub const ACCENT_ACRYLIC: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Accent {
    pub state: u32,
    pub flags: u32,
    /// Colour as 0xAABBGGRR.
    pub color: u32,
    pub animation: u32,
}

#[repr(C)]
struct Data {
    attrib: u32,
    data: *mut std::ffi::c_void,
    size: usize,
}

type Fn = unsafe extern "system" fn(HWND, *mut Data) -> BOOL;

fn funcs() -> &'static (Option<Fn>, Option<Fn>) {
    static F: OnceLock<(Option<Fn>, Option<Fn>)> = OnceLock::new();
    F.get_or_init(|| unsafe {
        let Ok(user32) = GetModuleHandleW(windows::core::w!("user32.dll")) else {
            return (None, None);
        };
        let set = GetProcAddress(user32, s!("SetWindowCompositionAttribute")).map(|f| std::mem::transmute::<_, Fn>(f));
        let get = GetProcAddress(user32, s!("GetWindowCompositionAttribute")).map(|f| std::mem::transmute::<_, Fn>(f));
        (set, get)
    })
}

fn abgr(rgb: [u8; 3], a: u8) -> u32 {
    (a as u32) << 24 | (rgb[2] as u32) << 16 | (rgb[1] as u32) << 8 | rgb[0] as u32
}

/// The effect for these settings, or None to leave Windows' own look.
pub fn wanted(s: &Settings, maximised: bool) -> Option<Accent> {
    if s.paused {
        return None;
    }
    let rgb = s.tint.rgb();
    let a = s.strength.alpha();
    if maximised && s.solid_when_maximised && s.look != Look::Windows {
        return Some(Accent { state: ACCENT_TRANSPARENT_GRADIENT, flags: 2, color: abgr(rgb, 0xF2), animation: 0 });
    }
    let (state, alpha) = match s.look {
        Look::Windows => return None,
        Look::Glass => (ACCENT_BLUR, a),
        // Acrylic misdraws with a fully clear colour.
        Look::Acrylic => (ACCENT_ACRYLIC, a.max(0x40)),
        Look::Clear => (ACCENT_TRANSPARENT_GRADIENT, 0),
        Look::Tinted => (ACCENT_TRANSPARENT_GRADIENT, a),
    };
    Some(Accent { state, flags: 2, color: abgr(rgb, alpha), animation: 0 })
}

pub fn set(h: HWND, mut a: Accent) -> bool {
    let Some(f) = funcs().0 else { return false };
    let mut d = Data { attrib: WCA_ACCENT_POLICY, data: &mut a as *mut Accent as *mut _, size: std::mem::size_of::<Accent>() };
    unsafe { f(h, &mut d).as_bool() }
}

/// The effect the window has now, if Windows lets us read it.
pub fn get(h: HWND) -> Option<Accent> {
    let f = funcs().1?;
    let mut a = Accent::default();
    let mut d = Data { attrib: WCA_ACCENT_POLICY, data: &mut a as *mut Accent as *mut _, size: std::mem::size_of::<Accent>() };
    unsafe { f(h, &mut d).as_bool().then_some(a) }
}

/// Asks Explorer to draw the taskbar its own way again.
pub fn give_back(h: HWND) {
    unsafe {
        let _ = SendMessageTimeoutW(h, WM_THEMECHANGED, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG | SMTO_NORMAL, 1000, None);
    }
}
