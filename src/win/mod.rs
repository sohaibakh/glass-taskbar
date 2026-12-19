//! The Windows app: a tray icon with the menu, the glass-edge windows that
//! sit just above each taskbar, and the hooks that notice when the taskbar
//! needs updating. The taskbar itself is changed by the worker in `shell`.

mod accent;
mod shell;
mod sys;

use glass_taskbar::geom::IRect;
use glass_taskbar::layout::Edge;
use glass_taskbar::overlay::{self, EdgeStyle};
use glass_taskbar::settings::*;
use shell::{Cmd, View};
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const MAIN_CLASS: PCWSTR = w!("GlassTaskbar.Main");
const EDGE_CLASS: PCWSTR = w!("GlassTaskbar.Edge");

const WM_TRAY: u32 = WM_APP + 1;
const WM_VIEWS: u32 = WM_APP + 2;
const WM_FG: u32 = WM_APP + 3;
const WM_SHOW_MENU: u32 = WM_APP + 4;

const C_LOOK: u32 = 100; // + Look index
const C_TINT: u32 = 120; // + Tint index
const C_STRENGTH: u32 = 140; // + 0..3
const C_SHAPE: u32 = 160; // + 0..3
const C_CORNERS: u32 = 170; // + 0..3
const C_GAP: u32 = 180; // + 0..3
const C_SOLID_MAX: u32 = 200;
const C_EDGE: u32 = 201;
const C_CENTRE: u32 = 202;
const C_AUTOHIDE: u32 = 203;
const C_PAUSE: u32 = 204;
const C_AUTOSTART: u32 = 205;
const C_RESET: u32 = 206;
const C_ABOUT: u32 = 207;
const C_QUIT: u32 = 208;

const LOOKS: [(Look, &str); 5] = [
    (Look::Glass, "Frosted glass"),
    (Look::Acrylic, "Acrylic (stronger frost)"),
    (Look::Clear, "Clear"),
    (Look::Tinted, "Tinted, no blur"),
    (Look::Windows, "Windows' own look"),
];
const STRENGTHS: [(Strength, &str); 3] = [(Strength::Light, "Light tint"), (Strength::Medium, "Medium tint"), (Strength::Strong, "Strong tint")];
const SHAPES: [(Shape, &str); 3] = [
    (Shape::Dock, "Mac-style dock (hugs your icons)"),
    (Shape::Floating, "Floating bar (full width)"),
    (Shape::Attached, "Normal bar (full width, on the edge)"),
];
const CORNERS: [(Corners, &str); 3] = [(Corners::Round, "Round ends"), (Corners::Soft, "Soft corners"), (Corners::Square, "Square corners")];
const GAPS: [(Gap, &str); 3] = [(Gap::None, "No space under the bar"), (Gap::Small, "A little space under the bar"), (Gap::Large, "More space under the bar")];

static MAIN: AtomicIsize = AtomicIsize::new(0);
static EXPLORER_PID: AtomicU32 = AtomicU32::new(0);

struct Edgewin {
    hwnd: HWND,
    bar: isize,
    key: Option<(Vec<IRect>, i32, u32, u32, bool, bool)>,
    at: IRect,
    shown: bool,
}

struct App {
    main: HWND,
    icon: HICON,
    s: Settings,
    tx: Sender<Cmd>,
    views: Arc<Mutex<Vec<View>>>,
    edges: Vec<Edgewin>,
    taskbar_created: u32,
    tray_added: bool,
    fullscreen: Option<IRect>,
    hooks: Vec<HWINEVENTHOOK>,
    max_hook: Option<HWINEVENTHOOK>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|c| c.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

pub fn run() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _mutex = CreateMutexW(None, true, w!("Local\\GlassTaskbar.Running"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // Already running: open its menu so the user can find it.
            if let Ok(h) = FindWindowW(MAIN_CLASS, PCWSTR::null()) {
                let _ = PostMessageW(Some(h), WM_SHOW_MENU, WPARAM(0), LPARAM(0));
            }
            return;
        }
        // If anything goes badly wrong, put the taskbar back before closing.
        std::panic::set_hook(Box::new(|_| shell::emergency_restore()));

        let hinst: HINSTANCE = GetModuleHandleW(None).map(|m| m.into()).unwrap_or_default();
        let icon = LoadImageW(Some(hinst), PCWSTR(1 as _), IMAGE_ICON, 0, 0, LR_DEFAULTSIZE | LR_SHARED).map(|h| HICON(h.0)).unwrap_or_default();
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst, lpszClassName: MAIN_CLASS, hIcon: icon, ..Default::default() };
        RegisterClassW(&wc);
        let wc2 = WNDCLASSW { lpfnWndProc: Some(edge_proc), hInstance: hinst, lpszClassName: EDGE_CLASS, ..Default::default() };
        RegisterClassW(&wc2);
        let Ok(main) = CreateWindowExW(WS_EX_TOOLWINDOW, MAIN_CLASS, w!("Glass Taskbar"), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinst), None) else {
            return;
        };
        MAIN.store(main.0 as isize, Ordering::Relaxed);

        let (s, existed) = sys::load_settings();
        if !existed {
            sys::save_settings(&s);
        }
        let (tx, rx) = channel();
        let views = Arc::new(Mutex::new(Vec::new()));
        {
            let (s, v, h) = (s.clone(), views.clone(), main.0 as isize);
            std::thread::spawn(move || shell::run(s, rx, v, h, WM_VIEWS));
        }
        let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        let mut app = App {
            main,
            icon,
            s,
            tx,
            views,
            edges: Vec::new(),
            taskbar_created,
            tray_added: false,
            fullscreen: None,
            hooks: Vec::new(),
            max_hook: None,
        };
        app.add_tray();
        app.hook();
        if !existed {
            app.balloon(
                "Glass Taskbar is on",
                "Right-click the glass icon by the clock to change the look. Quit puts your taskbar back as it was.",
            );
        }
        APP.with(|c| *c.borrow_mut() = Some(app));

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        with(|a| a.shutdown());
    }
}

// ----- hooks -----

fn post(msg: u32) {
    let h = MAIN.load(Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(h as _)), msg, WPARAM(0), LPARAM(0));
        }
    }
}

thread_local! {
    static TX: RefCell<Option<Sender<Cmd>>> = const { RefCell::new(None) };
}

fn send(c: Cmd) {
    TX.with(|t| {
        if let Some(tx) = t.borrow().as_ref() {
            let _ = tx.send(c);
        }
    });
}

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    send(Cmd::Foreground);
    post(WM_FG);
}

/// An app window appeared or went away: the taskbar buttons may change.
unsafe extern "system" fn on_show_hide(_: HWINEVENTHOOK, _: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if obj != OBJID_WINDOW.0 || child != 0 || h.0.is_null() {
        return;
    }
    if GetAncestor(h, GA_ROOT) != h {
        return;
    }
    let style = GetWindowLongW(h, GWL_STYLE) as u32;
    let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
    if style & WS_CHILD.0 != 0 {
        return;
    }
    let app_window = ex & WS_EX_APPWINDOW.0 != 0;
    let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.0.is_null());
    if !app_window && (ex & WS_EX_TOOLWINDOW.0 != 0 || owned || style & WS_CAPTION.0 != WS_CAPTION.0) {
        return;
    }
    send(Cmd::Windows);
}

/// Something in Explorer moved: a taskbar sliding or resizing, or its list.
unsafe extern "system" fn on_explorer_move(_: HWINEVENTHOOK, _: u32, h: HWND, obj: i32, _: i32, _: u32, _: u32) {
    if obj != OBJID_WINDOW.0 || h.0.is_null() {
        return;
    }
    let watched = shell::WATCH.lock().map(|w| w.contains(&(h.0 as isize))).unwrap_or(false);
    if watched {
        send(Cmd::Bar);
        post(WM_FG);
    }
}

/// Any window moved: only matters for "solid while a window is maximised".
unsafe extern "system" fn on_any_move(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, _: i32, _: u32, _: u32) {
    if obj != OBJID_WINDOW.0 || h.0.is_null() {
        return;
    }
    if ev == EVENT_OBJECT_LOCATIONCHANGE && h != GetForegroundWindow() {
        return;
    }
    send(Cmd::Foreground);
}

// ----- window procedures -----

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            let ev = (lp.0 as u32) & 0xFFFF;
            if ev == WM_RBUTTONUP || ev == WM_LBUTTONUP || ev == WM_CONTEXTMENU {
                show_menu();
            }
            return LRESULT(0);
        }
        WM_SHOW_MENU => {
            show_menu();
            return LRESULT(0);
        }
        WM_VIEWS => {
            with(|a| a.update_edges());
            return LRESULT(0);
        }
        WM_FG => {
            with(|a| {
                a.check_fullscreen();
                a.raise_edges();
            });
            return LRESULT(0);
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => {
            send(Cmd::Windows);
        }
        WM_QUERYENDSESSION => return LRESULT(1),
        WM_ENDSESSION => {
            if wp.0 != 0 {
                with(|a| a.shutdown());
            }
            return LRESULT(0);
        }
        _ => {}
    }
    if let Some(Some(r)) = with(|a| {
        if msg == a.taskbar_created && msg != 0 {
            // Explorer restarted: the tray icon and our changes are gone.
            a.tray_added = false;
            a.add_tray();
            a.hook();
            let _ = a.tx.send(Cmd::Reinit);
            Some(LRESULT(0))
        } else {
            None
        }
    }) {
        return r;
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

unsafe extern "system" fn edge_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

impl App {
    fn add_tray(&mut self) {
        let mut nid = self.nid();
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = self.icon;
        copy(&mut nid.szTip, "Glass Taskbar");
        unsafe {
            self.tray_added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        }
    }

    fn nid(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.main, uID: 1, ..Default::default() }
    }

    fn balloon(&self, title: &str, text: &str) {
        let mut nid = self.nid();
        nid.uFlags = NIF_INFO;
        copy(&mut nid.szInfoTitle, title);
        copy(&mut nid.szInfo, text);
        nid.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    /// (Re)installs the event hooks. Explorer's process id changes when it
    /// restarts, so this runs again then.
    fn hook(&mut self) {
        unsafe {
            for h in self.hooks.drain(..) {
                let _ = UnhookWinEvent(h);
            }
            if let Some(h) = self.max_hook.take() {
                let _ = UnhookWinEvent(h);
            }
            let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
            self.hooks.push(SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_foreground), 0, 0, flags));
            self.hooks.push(SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE, None, Some(on_show_hide), 0, 0, flags));
            let mut pid = 0u32;
            if let Ok(bar) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) {
                GetWindowThreadProcessId(bar, Some(&mut pid));
            }
            EXPLORER_PID.store(pid, Ordering::Relaxed);
            if pid != 0 {
                self.hooks.push(SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(on_explorer_move), pid, 0, flags));
            }
            self.hooks.retain(|h| !h.is_invalid());
        }
        TX.with(|t| *t.borrow_mut() = Some(self.tx.clone()));
        self.max_hook_update();
    }

    /// The extra hook for "solid while a window is maximised" runs only while
    /// that option is on, because it hears about every window move.
    fn max_hook_update(&mut self) {
        let want = self.s.solid_when_maximised && !self.s.paused && self.s.look != Look::Windows;
        unsafe {
            match (want, self.max_hook) {
                (true, None) => {
                    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
                    let h = SetWinEventHook(EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MINIMIZEEND, None, Some(on_any_move), 0, 0, flags);
                    let h2 = SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(on_any_move), 0, 0, flags);
                    if !h2.is_invalid() {
                        self.hooks.push(h2);
                    }
                    self.max_hook = (!h.is_invalid()).then_some(h);
                }
                (false, Some(h)) => {
                    let _ = UnhookWinEvent(h);
                    self.max_hook = None;
                    // The location hook was added to `hooks`; reinstall the rest.
                    self.hook();
                }
                _ => {}
            }
        }
    }

    fn check_fullscreen(&mut self) {
        let fs = sys::fullscreen_window(unsafe { GetForegroundWindow() });
        if fs != self.fullscreen {
            self.fullscreen = fs;
            self.update_edges();
        }
    }

    fn style(&self, v: &View) -> EdgeStyle {
        let down = match v.bar.edge() {
            Edge::Bottom => 1,
            Edge::Top => -1,
            _ => 0,
        };
        EdgeStyle {
            scale: v.bar.scale,
            light: self.s.tint.is_light() && self.s.look != Look::Windows,
            sheen: matches!(self.s.look, Look::Glass | Look::Acrylic | Look::Clear),
            attached: v.outline.is_whole(),
            down,
        }
    }

    /// Creates, moves, redraws or hides the glass edge for each taskbar.
    fn update_edges(&mut self) {
        let views = self.views.lock().unwrap().clone();
        let active = self.s.glass_edge && !self.s.paused;
        self.edges.retain(|e| {
            let keep = active && views.iter().any(|v| v.hwnd == e.bar);
            if !keep {
                unsafe {
                    let _ = DestroyWindow(e.hwnd);
                }
            }
            keep
        });
        if !active {
            return;
        }
        for v in &views {
            let i = match self.edges.iter().position(|e| e.bar == v.hwnd) {
                Some(i) => i,
                None => {
                    let ex = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
                    let hinst: HINSTANCE = unsafe { GetModuleHandleW(None).map(|m| m.into()).unwrap_or_default() };
                    let Ok(h) = (unsafe { CreateWindowExW(ex, EDGE_CLASS, w!("Glass Taskbar edge"), WS_POPUP, 0, 0, 1, 1, None, None, Some(hinst), None) }) else {
                        continue;
                    };
                    self.edges.push(Edgewin { hwnd: h, bar: v.hwnd, key: None, at: IRect::default(), shown: false });
                    self.edges.len() - 1
                }
            };
            let style = self.style(v);
            let segs: Vec<IRect> = if v.outline.is_whole() { vec![v.bar.rect] } else { v.outline.segs.clone() };
            let reach = if style.attached { 0 } else { overlay::reach(style.scale) };
            let area = segs.iter().fold(IRect::default(), |a, g| a.union(g)).inflate(reach, reach).intersect(&v.bar.monitor);
            let hidden_by_fs = self.fullscreen.is_some_and(|m| m == v.bar.monitor);
            let show = v.shown && !hidden_by_fs && !area.is_empty();
            let e = &mut self.edges[i];
            if !show {
                if e.shown {
                    unsafe {
                        let _ = ShowWindow(e.hwnd, SW_HIDE);
                    }
                    e.shown = false;
                }
                continue;
            }
            let local: Vec<IRect> = segs.iter().map(|g| g.offset(-area.l, -area.t)).collect();
            let key = (local.clone(), v.outline.radius, area.w() as u32, area.h() as u32, style.light, style.sheen);
            if e.key.as_ref() != Some(&key) {
                if let Some(pix) = overlay::render(area.w() as u32, area.h() as u32, &local, v.outline.radius, &style) {
                    paint_layered(e.hwnd, &pix, area);
                    e.key = Some(key);
                    e.at = area;
                }
            } else if e.at != area {
                unsafe {
                    let _ = SetWindowPos(e.hwnd, None, area.l, area.t, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                }
                e.at = area;
            }
            if !e.shown {
                unsafe {
                    let _ = ShowWindow(e.hwnd, SW_SHOWNOACTIVATE);
                }
                e.shown = true;
            }
        }
        self.raise_edges();
    }

    /// Keeps each edge window directly above its taskbar, so Start, the
    /// thumbnails and other pop-ups above the taskbar stay above it too.
    fn raise_edges(&self) {
        for e in self.edges.iter().filter(|e| e.shown) {
            unsafe {
                let bar = HWND(e.bar as _);
                let prev = GetWindow(bar, GW_HWNDPREV).ok().filter(|h| !h.0.is_null());
                if prev == Some(e.hwnd) {
                    continue;
                }
                let after = prev.unwrap_or(HWND_TOPMOST);
                let _ = SetWindowPos(e.hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }

    fn change(&mut self, f: impl FnOnce(&mut Settings)) {
        f(&mut self.s);
        sys::save_settings(&self.s);
        let _ = self.tx.send(Cmd::Apply(self.s.clone()));
        self.max_hook_update();
        // Colours of the edge depend on the look.
        for e in &mut self.edges {
            e.key = None;
        }
        self.update_edges();
    }

    fn shutdown(&mut self) {
        let (done_tx, done_rx) = channel();
        let _ = self.tx.send(Cmd::Restore(done_tx));
        let _ = done_rx.recv_timeout(Duration::from_secs(4));
        for e in self.edges.drain(..) {
            unsafe {
                let _ = DestroyWindow(e.hwnd);
            }
        }
        unsafe {
            for h in self.hooks.drain(..) {
                let _ = UnhookWinEvent(h);
            }
            if let Some(h) = self.max_hook.take() {
                let _ = UnhookWinEvent(h);
            }
            if self.tray_added {
                let nid = self.nid();
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                self.tray_added = false;
            }
        }
    }
}

fn copy(dst: &mut [u16], s: &str) {
    let v: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..v.len()].copy_from_slice(&v);
    dst[v.len()] = 0;
}

/// Puts a premultiplied picture into a layered window at `at`.
fn paint_layered(h: HWND, pix: &tiny_skia::Pixmap, at: IRect) {
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: pix.width() as i32,
                biHeight: -(pix.height() as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(dib) = CreateDIBSection(Some(mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
            return;
        };
        let len = (pix.width() * pix.height() * 4) as usize;
        overlay::to_bgra(pix, std::slice::from_raw_parts_mut(bits as *mut u8, len));
        let old = SelectObject(mem, dib.into());
        let pos = POINT { x: at.l, y: at.t };
        let size = SIZE { cx: pix.width() as i32, cy: pix.height() as i32 };
        let src = POINT::default();
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = UpdateLayeredWindow(h, Some(screen), Some(&pos), Some(&size), Some(mem), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
        SelectObject(mem, old);
        let _ = DeleteObject(dib.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
    }
}

fn show_menu() {
    let Some((main, s)) = with(|a| (a.main, a.s.clone())) else { return };
    let autostart = sys::autostart_enabled();
    let win11 = sys::build_number() >= 22000;
    unsafe {
        let menu = CreatePopupMenu().unwrap();
        let look = CreatePopupMenu().unwrap();
        let colour = CreatePopupMenu().unwrap();
        let shape = CreatePopupMenu().unwrap();
        let add = |m: HMENU, id: u32, label: &str, checked: bool| {
            let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
            let _ = AppendMenuW(m, flags, id as usize, &HSTRING::from(label));
        };
        let grey = |m: HMENU, label: &str| {
            let _ = AppendMenuW(m, MF_STRING | MF_GRAYED, 0, &HSTRING::from(label));
        };
        let sep = |m: HMENU| {
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        };
        for (i, (v, label)) in LOOKS.iter().enumerate() {
            add(look, C_LOOK + i as u32, label, s.look == *v);
        }
        sep(look);
        add(look, C_SOLID_MAX, "Go solid while a window is maximised", s.solid_when_maximised);
        if win11 {
            sep(look);
            grey(look, "On Windows 11 the frost and tint can be faint;");
            grey(look, "the shape and glass edge always show.");
        }
        for (i, t) in Tint::ALL.iter().enumerate() {
            add(colour, C_TINT + i as u32, t.name(), s.tint == *t);
        }
        sep(colour);
        for (i, (v, label)) in STRENGTHS.iter().enumerate() {
            add(colour, C_STRENGTH + i as u32, label, s.strength == *v);
        }
        for (i, (v, label)) in SHAPES.iter().enumerate() {
            add(shape, C_SHAPE + i as u32, label, s.shape == *v);
        }
        sep(shape);
        for (i, (v, label)) in CORNERS.iter().enumerate() {
            add(shape, C_CORNERS + i as u32, label, s.corners == *v);
        }
        sep(shape);
        for (i, (v, label)) in GAPS.iter().enumerate() {
            add(shape, C_GAP + i as u32, label, s.gap == *v);
        }

        grey(menu, "Glass Taskbar");
        sep(menu);
        let _ = AppendMenuW(menu, MF_POPUP, look.0 as usize, w!("Look"));
        let _ = AppendMenuW(menu, MF_POPUP, colour.0 as usize, w!("Colour"));
        let _ = AppendMenuW(menu, MF_POPUP, shape.0 as usize, w!("Shape"));
        add(menu, C_EDGE, "Glass edge and shadow", s.glass_edge);
        add(menu, C_CENTRE, "App icons in the middle", s.centre_icons);
        add(menu, C_AUTOHIDE, "Hide the taskbar until I point at it", s.auto_hide);
        sep(menu);
        add(menu, C_PAUSE, if s.paused { "Turn back on" } else { "Turn off for now (normal taskbar)" }, false);
        add(menu, C_AUTOSTART, "Start with Windows", autostart);
        add(menu, C_RESET, "Reset to defaults…", false);
        add(menu, C_ABOUT, "About", false);
        sep(menu);
        add(menu, C_QUIT, "Quit and put the taskbar back", false);

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(main);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, Some(0), main, None);
        let _ = PostMessageW(Some(main), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        run_command(cmd.0 as u32, main);
    }
}

fn pick<T: Copy>(list: &[(T, &str)], i: u32) -> Option<T> {
    list.get(i as usize).map(|(v, _)| *v)
}

fn run_command(cmd: u32, owner: HWND) {
    match cmd {
        0 => {}
        C_QUIT => unsafe { PostQuitMessage(0) },
        C_LOOK..=119 => {
            if let Some(v) = pick(&LOOKS, cmd - C_LOOK) {
                with(|a| a.change(|s| s.look = v));
            }
        }
        C_TINT..=139 => {
            if let Some(t) = Tint::ALL.get((cmd - C_TINT) as usize).copied() {
                with(|a| {
                    a.change(|s| {
                        s.tint = t;
                        // Picking a colour while on Windows' look means "use it".
                        if s.look == Look::Windows {
                            s.look = Look::Glass;
                        }
                    })
                });
            }
        }
        C_STRENGTH..=159 => {
            if let Some(v) = pick(&STRENGTHS, cmd - C_STRENGTH) {
                with(|a| a.change(|s| s.strength = v));
            }
        }
        C_SHAPE..=169 => {
            if let Some(v) = pick(&SHAPES, cmd - C_SHAPE) {
                with(|a| a.change(|s| s.shape = v));
            }
        }
        C_CORNERS..=179 => {
            if let Some(v) = pick(&CORNERS, cmd - C_CORNERS) {
                with(|a| a.change(|s| s.corners = v));
            }
        }
        C_GAP..=199 => {
            if let Some(v) = pick(&GAPS, cmd - C_GAP) {
                with(|a| a.change(|s| s.gap = v));
            }
        }
        C_SOLID_MAX => {
            with(|a| a.change(|s| s.solid_when_maximised = !s.solid_when_maximised));
        }
        C_EDGE => {
            with(|a| a.change(|s| s.glass_edge = !s.glass_edge));
        }
        C_CENTRE => {
            with(|a| a.change(|s| s.centre_icons = !s.centre_icons));
        }
        C_AUTOHIDE => {
            with(|a| a.change(|s| s.auto_hide = !s.auto_hide));
        }
        C_PAUSE => {
            with(|a| a.change(|s| s.paused = !s.paused));
        }
        C_AUTOSTART => {
            let on = !sys::autostart_enabled();
            if !sys::set_autostart(on) {
                sys::tell(owner, "Glass Taskbar", "Windows didn't let Glass Taskbar change this setting.");
            }
        }
        C_RESET => {
            if sys::ask(owner, "Glass Taskbar", "Put every Glass Taskbar setting back to how it started?") {
                with(|a| a.change(|s| *s = Settings::default()));
            }
        }
        C_ABOUT => {
            let text = "Glass Taskbar 1.0\n\nTurns your Windows taskbar into a floating glass dock, like a Mac's.\n\n\
                        It changes nothing permanently. Quit (or Turn off for now) puts the taskbar back as Windows draws it. \
                        Restarting Windows Explorer or your PC does too.\n\n\
                        Settings: %APPDATA%\\GlassTaskbar\\settings.json";
            sys::tell(owner, "About Glass Taskbar", text);
        }
        _ => {}
    }
}
