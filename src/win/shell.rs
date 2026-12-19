//! The worker that changes the real taskbar. It runs on its own thread so a
//! busy Explorer never freezes the tray menu.
//!
//! What it changes, and how it's undone:
//! - the taskbar window's region (its visible outline): set back to none;
//! - the background effect: Explorer is asked to redraw its own look;
//! - Windows 10: the app button list's position: moved back;
//! - Windows 11 icon alignment (TaskbarAl) and auto-hide: the old values are
//!   written to restore.json first and put back on quit, or on the next start
//!   after a crash. Restarting Explorer also undoes the first three.

use super::accent::{self, Accent};
use super::sys;
use glass_taskbar::geom::IRect;
use glass_taskbar::layout::{self, Bar, Outline, Raw};
use glass_taskbar::settings::{Restore, Settings, Shape};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub enum Cmd {
    /// New settings from the menu.
    Apply(Settings),
    /// Apps opened or closed: the buttons may have changed.
    Windows,
    /// A taskbar (or its button list) moved or resized.
    Bar,
    /// The active window changed.
    Foreground,
    /// Explorer restarted: find the taskbars again.
    Reinit,
    /// Put everything back, then reply.
    Restore(Sender<()>),
}

/// What the main thread needs to draw the glass edge.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub hwnd: isize,
    pub bar: Bar,
    pub outline: Outline,
    /// The bar is on screen (not auto-hidden or sliding).
    pub shown: bool,
}

/// Windows the hooks care about: taskbars and their button lists.
pub static WATCH: Mutex<Vec<isize>> = Mutex::new(Vec::new());

struct BarState {
    hwnd: HWND,
    /// Outline we set, in the bar's window coordinates.
    region: Option<(Vec<IRect>, i32)>,
    accent: Option<Accent>,
    /// Windows 10: the button list we moved and its original x.
    list: Option<(HWND, i32)>,
    /// Last measured bar rectangle and outline, to follow the bar as it slides.
    memory: Option<(IRect, Outline)>,
}

struct Worker {
    s: Settings,
    bars: Vec<BarState>,
    uia: Option<IUIAutomation>,
    win11: bool,
    restore: Restore,
    out: Arc<Mutex<Vec<View>>>,
    notify: isize,
    notify_msg: u32,
}

pub fn run(s: Settings, rx: Receiver<Cmd>, out: Arc<Mutex<Vec<View>>>, notify: isize, notify_msg: u32) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let uia: Option<IUIAutomation> = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok() };
    let mut w = Worker { s, bars: Vec::new(), uia, win11: sys::build_number() >= 22000, restore: sys::load_restore(), out, notify, notify_msg };
    w.windows_settings();

    let mut due: Option<Instant> = Some(Instant::now());
    let mut later: Vec<Instant> = Vec::new();
    let mut last_full = Instant::now();
    loop {
        let now = Instant::now();
        if let Some(i) = later.iter().position(|t| *t <= now) {
            later.remove(i);
            due = Some(due.map_or(now, |d| d.min(now)));
        }
        let next = due.into_iter().chain(later.iter().copied()).min();
        let wait = next.map(|t| t.saturating_duration_since(now)).unwrap_or(Duration::from_secs(4));
        match rx.recv_timeout(wait) {
            Ok(Cmd::Apply(s)) => {
                let was_paused = w.s.paused;
                w.s = s;
                if w.s.paused && !was_paused {
                    w.restore_all();
                    w.publish(Vec::new());
                } else {
                    w.windows_settings();
                    due = Some(Instant::now());
                    later.push(Instant::now() + Duration::from_millis(700));
                }
            }
            Ok(Cmd::Windows) => {
                let soon = Instant::now() + Duration::from_millis(150);
                due = Some(due.map_or(soon, |d| d.min(soon)));
                // Windows 11 slides its icons into place: measure again after.
                later.retain(|t| *t > Instant::now() + Duration::from_millis(200));
                later.push(Instant::now() + Duration::from_millis(650));
            }
            Ok(Cmd::Bar) => {
                if !w.s.paused {
                    w.quick();
                    let soon = Instant::now() + Duration::from_millis(250);
                    due = Some(due.map_or(soon, |d| d.min(soon)));
                }
            }
            Ok(Cmd::Foreground) => {
                if !w.s.paused {
                    w.accents();
                }
            }
            Ok(Cmd::Reinit) => {
                // Explorer started over, so nothing of ours is on the new bars.
                w.bars.clear();
                if !w.s.paused {
                    w.windows_settings();
                }
                due = Some(Instant::now() + Duration::from_millis(400));
                later.push(Instant::now() + Duration::from_millis(1500));
            }
            Ok(Cmd::Restore(done)) => {
                w.restore_all();
                let _ = done.send(());
            }
            Err(RecvTimeoutError::Disconnected) => {
                w.restore_all();
                return;
            }
            Err(RecvTimeoutError::Timeout) => {
                if due.is_some_and(|d| d <= Instant::now()) {
                    due = None;
                    if !w.s.paused {
                        w.full();
                        last_full = Instant::now();
                    }
                } else if !w.s.paused {
                    // Every few seconds: check nothing undid our changes, and
                    // now and then measure again in case we missed a change.
                    if last_full.elapsed() > Duration::from_secs(20) {
                        w.full();
                        last_full = Instant::now();
                    } else {
                        w.check();
                    }
                }
            }
        }
    }
}

fn find_bars() -> Vec<HWND> {
    let mut v = Vec::new();
    unsafe {
        if let Ok(h) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) {
            v.push(h);
        }
        let mut after: Option<HWND> = None;
        while let Ok(h) = FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), PCWSTR::null()) {
            v.push(h);
            after = Some(h);
            if v.len() > 16 {
                break;
            }
        }
    }
    v
}

fn bar_of(h: HWND) -> Bar {
    let (_, mon) = sys::monitor_of(h);
    let dpi = unsafe { GetDpiForWindow(h) };
    Bar { rect: sys::window_rect(h), monitor: mon, scale: if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 } }
}

struct Children {
    raw: Vec<Raw>,
    tray: Option<IRect>,
    list: Option<(HWND, HWND)>,
}

unsafe extern "system" fn child_proc(h: HWND, lp: LPARAM) -> BOOL {
    let c = &mut *(lp.0 as *mut Children);
    let class = sys::class_name(h);
    let visible = IsWindowVisible(h).as_bool();
    let r = sys::window_rect(h);
    match class.as_str() {
        "Start" | "TrayDummySearchControl" | "TrayButton" if visible && !r.is_empty() => {
            c.raw.push(Raw { rect: r, class: class.clone(), id: String::new() });
        }
        "TrayNotifyWnd" if visible && !r.is_empty() => c.tray = Some(r),
        "MSTaskListWClass" if visible => {
            if let Ok(p) = GetParent(h) {
                c.list = Some((h, p));
            }
        }
        _ => {}
    }
    TRUE
}

/// Where a bar is: (out of the way, settled). Out of the way means hidden or
/// almost all off screen, as when auto-hidden; settled means fully on screen.
fn placement(h: HWND, bar: &Bar) -> (bool, bool) {
    let visible = unsafe { IsWindowVisible(h).as_bool() };
    let f = bar.shown_fraction();
    (!visible || f < 0.15, visible && f > 0.97)
}

fn bstr(b: windows::core::Result<windows::core::BSTR>) -> String {
    b.map(|s| String::from_utf16_lossy(&s)).unwrap_or_default()
}

impl Worker {
    /// Windows' own settings that we change for the user: icon alignment on
    /// Windows 11, and auto-hide. Old values are saved before any change.
    fn windows_settings(&mut self) {
        let active = !self.s.paused;
        if self.win11 {
            let want = active && self.s.centre_icons;
            let now = sys::reg_dword(HKEY_CURRENT_USER, sys::ADVANCED, w!("TaskbarAl"));
            if want && now == Some(0) {
                if !self.restore.taskbar_al_saved {
                    self.restore.taskbar_al_saved = true;
                    self.restore.taskbar_al = now;
                    sys::save_restore(&self.restore);
                }
                sys::set_reg_dword(sys::ADVANCED, w!("TaskbarAl"), Some(1));
                sys::announce_tray_settings();
            } else if !want && self.restore.taskbar_al_saved {
                sys::set_reg_dword(sys::ADVANCED, w!("TaskbarAl"), self.restore.taskbar_al);
                self.restore.taskbar_al_saved = false;
                self.restore.taskbar_al = None;
                sys::save_restore(&self.restore);
                sys::announce_tray_settings();
            }
        }
        let want_hide = active && self.s.auto_hide;
        let hidden = auto_hide_on();
        if want_hide && !hidden {
            if self.restore.auto_hide.is_none() {
                self.restore.auto_hide = Some(false);
                sys::save_restore(&self.restore);
            }
            set_auto_hide(true);
        } else if !want_hide {
            if let Some(old) = self.restore.auto_hide.take() {
                if old != hidden {
                    set_auto_hide(old);
                }
                sys::save_restore(&self.restore);
            }
        }
    }

    fn sync_bars(&mut self) {
        let found = find_bars();
        self.bars.retain(|b| found.contains(&b.hwnd));
        for h in found {
            if !self.bars.iter().any(|b| b.hwnd == h) {
                self.bars.push(BarState { hwnd: h, region: None, accent: None, list: None, memory: None });
            }
        }
        let mut watch = WATCH.lock().unwrap();
        watch.clear();
        for b in &self.bars {
            watch.push(b.hwnd.0 as isize);
            if let Some((l, _)) = b.list {
                watch.push(l.0 as isize);
            }
        }
    }

    fn measure(&self, h: HWND) -> (Vec<Raw>, Option<IRect>, Option<(HWND, HWND)>) {
        let mut c = Children { raw: Vec::new(), tray: None, list: None };
        unsafe {
            let _ = EnumChildWindows(Some(h), Some(child_proc), LPARAM(&mut c as *mut Children as isize));
        }
        if let Some(uia) = &self.uia {
            if let Ok(found) = uia_buttons(uia, h) {
                c.raw.extend(found);
            }
        }
        (c.raw, c.tray, c.list)
    }

    /// Measures every bar again and applies the outline and look.
    fn full(&mut self) {
        self.sync_bars();
        let mut views = Vec::new();
        let need_items = self.s.shape == Shape::Dock || (!self.win11 && self.s.centre_icons);
        for i in 0..self.bars.len() {
            let h = self.bars[i].hwnd;
            let bar = bar_of(h);
            if bar.rect.is_empty() {
                continue;
            }
            let (out_of_way, settled) = placement(h, &bar);
            let mut outline = Outline::whole();
            if settled {
                let mut items = Vec::new();
                if need_items {
                    let (raw, tray, list) = self.measure(h);
                    items = layout::items_from(&bar, &raw, tray);
                    if !self.win11 {
                        self.centre_win10(i, &bar, list, &items);
                    }
                }
                outline = layout::outline(&bar, &items, &self.s);
                self.bars[i].memory = Some((bar.rect, outline.clone()));
            } else if !out_of_way {
                outline = self.remembered(i, &bar);
            }
            self.set_region(i, &bar, &outline);
            views.push(View { hwnd: h.0 as isize, bar, outline, shown: settled });
        }
        self.accents();
        self.publish(views);
    }

    /// The last measured outline, moved to where the bar is now; or the
    /// whole bar when its size changed since.
    fn remembered(&self, i: usize, bar: &Bar) -> Outline {
        match &self.bars[i].memory {
            Some((r, o)) if r.w() == bar.rect.w() && r.h() == bar.rect.h() => {
                let (dx, dy) = (bar.rect.l - r.l, bar.rect.t - r.t);
                Outline { segs: o.segs.iter().map(|g| g.offset(dx, dy)).collect(), radius: o.radius }
            }
            _ => Outline::whole(),
        }
    }

    /// A bar moved (auto-hide sliding, resolution change): follow it without
    /// measuring the buttons again. A full measure follows shortly.
    fn quick(&mut self) {
        let mut views = self.out.lock().unwrap().clone();
        let mut changed = false;
        for i in 0..self.bars.len() {
            let h = self.bars[i].hwnd;
            let bar = bar_of(h);
            let (out_of_way, settled) = placement(h, &bar);
            let Some(vi) = views.iter().position(|v| v.hwnd == h.0 as isize) else { continue };
            if views[vi].bar == bar && views[vi].shown == settled {
                continue;
            }
            changed = true;
            // While hidden, keep the whole bar so the thin strip that brings
            // it back stays under the mouse.
            let o = if out_of_way { Outline::whole() } else { self.remembered(i, &bar) };
            self.set_region(i, &bar, &o);
            views[vi] = View { hwnd: h.0 as isize, bar, outline: o, shown: settled };
        }
        if changed {
            self.publish(views);
        }
    }

    /// Checks that nothing undid our outline or look.
    fn check(&mut self) {
        let views = self.out.lock().unwrap().clone();
        for b in self.bars.iter_mut() {
            if let Some((segs, _)) = &b.region {
                let mut r = RECT::default();
                let kind = unsafe { GetWindowRgnBox(b.hwnd, &mut r) };
                let want = segs.iter().fold(IRect::default(), |a, g| a.union(g));
                let have = sys::rect(r);
                if kind == GDI_REGION_TYPE(0) || (have.l - want.l).abs() > 1 || (have.r - want.r).abs() > 2 || (have.t - want.t).abs() > 1 {
                    b.region = None;
                }
            }
        }
        if self.bars.iter().any(|b| b.region.is_none()) {
            for v in &views {
                if let Some(i) = self.bars.iter().position(|b| b.hwnd.0 as isize == v.hwnd) {
                    if v.shown {
                        self.set_region(i, &v.bar, &v.outline);
                    }
                }
            }
        }
        // Explorer resets the effect now and then (Start menu, theme change).
        for b in self.bars.iter_mut() {
            if let (Some(want), Some(have)) = (b.accent, accent::get(b.hwnd)) {
                if have.state != want.state || have.color != want.color {
                    accent::set(b.hwnd, want);
                }
            }
        }
    }

    fn set_region(&mut self, i: usize, bar: &Bar, o: &Outline) {
        let b = &mut self.bars[i];
        if o.is_whole() {
            if b.region.take().is_some() {
                unsafe {
                    let _ = SetWindowRgn(b.hwnd, None, true);
                }
            }
            return;
        }
        let local: Vec<IRect> = o.segs.iter().map(|g| g.offset(-bar.rect.l, -bar.rect.t)).collect();
        if b.region.as_ref() == Some(&(local.clone(), o.radius)) {
            return;
        }
        unsafe {
            let all = CreateRectRgn(0, 0, 0, 0);
            for g in &local {
                let d = o.radius * 2;
                let part = if d > 0 { CreateRoundRectRgn(g.l, g.t, g.r + 1, g.b + 1, d + 1, d + 1) } else { CreateRectRgn(g.l, g.t, g.r, g.b) };
                CombineRgn(Some(all), Some(all), Some(part), RGN_OR);
                let _ = DeleteObject(part.into());
            }
            // Windows owns the region from here on.
            if SetWindowRgn(b.hwnd, Some(all), true) == 0 {
                let _ = DeleteObject(all.into());
                return;
            }
        }
        b.region = Some((local, o.radius));
    }

    /// Windows 10: moves the app buttons to the middle of the bar.
    fn centre_win10(&mut self, i: usize, bar: &Bar, list: Option<(HWND, HWND)>, items: &[layout::Item]) {
        let Some((lh, parent)) = list else { return };
        if !bar.horizontal() {
            return;
        }
        let lr = sys::window_rect(lh);
        let pr = sys::window_rect(parent);
        let b = &mut self.bars[i];
        if b.list.is_none() {
            b.list = Some((lh, lr.l - pr.l));
        }
        let buttons = items.iter().filter(|it| !it.tray && lr.contains(&it.rect)).fold(IRect::default(), |a, it| a.union(&it.rect));
        let x = if self.s.centre_icons { layout::centred_list_x(bar.rect, pr, lr, buttons) } else { b.list.map(|(_, x)| x).filter(|x| *x != lr.l - pr.l) };
        if let Some(x) = x {
            unsafe {
                let _ = SetWindowPos(lh, None, x, lr.t - pr.t, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
            }
        }
    }

    fn maximised_on(&self, h: HWND) -> bool {
        if !self.s.solid_when_maximised {
            return false;
        }
        let (mon, _) = sys::monitor_of(h);
        struct Find {
            mon: HMONITOR,
            hit: bool,
        }
        unsafe extern "system" fn each(w: HWND, lp: LPARAM) -> BOOL {
            let f = &mut *(lp.0 as *mut Find);
            if IsWindowVisible(w).as_bool() && IsZoomed(w).as_bool() && !IsIconic(w).as_bool() {
                let mut cloaked = 0u32;
                let _ = windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(w, windows::Win32::Graphics::Dwm::DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4);
                if cloaked == 0 && MonitorFromWindow(w, MONITOR_DEFAULTTONULL) == f.mon {
                    f.hit = true;
                    return FALSE;
                }
            }
            TRUE
        }
        let mut f = Find { mon, hit: false };
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut f as *mut Find as isize));
        }
        f.hit
    }

    fn accents(&mut self) {
        for i in 0..self.bars.len() {
            let h = self.bars[i].hwnd;
            let want = accent::wanted(&self.s, self.maximised_on(h));
            let had = self.bars[i].accent;
            match want {
                Some(a) => {
                    accent::set(h, a);
                    self.bars[i].accent = Some(a);
                }
                None => {
                    if had.is_some() {
                        accent::give_back(h);
                        self.bars[i].accent = None;
                    }
                }
            }
        }
    }

    fn publish(&self, views: Vec<View>) {
        *self.out.lock().unwrap() = views;
        unsafe {
            let _ = PostMessageW(Some(HWND(self.notify as _)), self.notify_msg, WPARAM(0), LPARAM(0));
        }
    }

    /// Puts the taskbar back exactly as Windows draws it.
    fn restore_all(&mut self) {
        for b in self.bars.iter_mut() {
            unsafe {
                if b.region.take().is_some() {
                    let _ = SetWindowRgn(b.hwnd, None, true);
                }
                if let Some((lh, x)) = b.list.take() {
                    if IsWindow(Some(lh)).as_bool() {
                        let lr = sys::window_rect(lh);
                        let pr = GetParent(lh).map(sys::window_rect).unwrap_or(lr);
                        let _ = SetWindowPos(lh, None, x, lr.t - pr.t, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
                    }
                }
            }
            if b.accent.take().is_some() {
                accent::give_back(b.hwnd);
            }
        }
        // Belt and braces: also clear bars we lost track of.
        for h in find_bars() {
            if !self.bars.iter().any(|b| b.hwnd == h) {
                unsafe {
                    let _ = SetWindowRgn(h, None, true);
                }
            }
        }
        put_back_windows_settings(&mut self.restore);
    }
}

/// Undoes the registry changes recorded in `r` and clears the record.
pub fn put_back_windows_settings(r: &mut Restore) {
    if r.taskbar_al_saved {
        sys::set_reg_dword(sys::ADVANCED, w!("TaskbarAl"), r.taskbar_al);
        r.taskbar_al_saved = false;
        r.taskbar_al = None;
        sys::announce_tray_settings();
    }
    if let Some(old) = r.auto_hide.take() {
        if auto_hide_on() != old {
            set_auto_hide(old);
        }
    }
    sys::save_restore(r);
}

/// Last-resort undo from a crash handler, without the worker's records.
pub fn emergency_restore() {
    for h in find_bars() {
        unsafe {
            let _ = SetWindowRgn(h, None, true);
        }
        accent::give_back(h);
    }
    let mut r = sys::load_restore();
    put_back_windows_settings(&mut r);
}

fn appbar() -> APPBARDATA {
    let h = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).unwrap_or_default() };
    APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() }
}

fn auto_hide_on() -> bool {
    let mut d = appbar();
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut d) } as u32;
    state & ABS_AUTOHIDE != 0
}

fn set_auto_hide(on: bool) {
    let mut d = appbar();
    d.lParam = LPARAM(if on { ABS_AUTOHIDE } else { ABS_ALWAYSONTOP } as isize);
    unsafe {
        SHAppBarMessage(ABM_SETSTATE, &mut d);
    }
}

fn uia_buttons(uia: &IUIAutomation, h: HWND) -> windows::core::Result<Vec<Raw>> {
    unsafe {
        let root = uia.ElementFromHandle(h)?;
        let cache = uia.CreateCacheRequest()?;
        cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
        cache.AddProperty(UIA_ClassNamePropertyId)?;
        cache.AddProperty(UIA_AutomationIdPropertyId)?;
        let mut conds = Vec::new();
        for t in [UIA_ButtonControlTypeId, UIA_SplitButtonControlTypeId, UIA_MenuItemControlTypeId, UIA_ListItemControlTypeId] {
            conds.push(Some(uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &windows::Win32::System::Variant::VARIANT::from(t.0))?));
        }
        let c1 = uia.CreateOrCondition(conds[0].as_ref(), conds[1].as_ref())?;
        let c2 = uia.CreateOrCondition(conds[2].as_ref(), conds[3].as_ref())?;
        let cond = uia.CreateOrCondition(&c1, &c2)?;
        let all = root.FindAllBuildCache(TreeScope_Descendants, &cond, &cache)?;
        let n = all.Length()?;
        let mut out = Vec::with_capacity(n as usize);
        for i in 0..n.min(400) {
            let Ok(e) = all.GetElement(i) else { continue };
            let Ok(r) = e.CachedBoundingRectangle() else { continue };
            out.push(Raw { rect: sys::rect(r), class: bstr(e.CachedClassName()), id: bstr(e.CachedAutomationId()) });
        }
        Ok(out)
    }
}
