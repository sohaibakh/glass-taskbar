//! Works out the outline of the taskbar: which parts of it stay visible
//! (the "segments", as screen rectangles) and how round their corners are.
//! The Windows side turns the segments into a window region for the real
//! taskbar, and the overlay draws its rim and shadow around the same
//! segments.

use crate::geom::IRect;
use crate::settings::{Corners, Settings, Shape};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Bottom,
    Top,
    Left,
    Right,
}

/// One taskbar: its window rectangle, the monitor it's on and the screen
/// scale (1.0 at 100%).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub rect: IRect,
    pub monitor: IRect,
    pub scale: f32,
}

impl Bar {
    pub fn edge(&self) -> Edge {
        let r = self.rect;
        let m = self.monitor;
        if r.w() >= r.h() {
            // Horizontal: whichever edge it's nearer to.
            if (r.cy() - m.t) < (m.b - r.cy()) {
                Edge::Top
            } else {
                Edge::Bottom
            }
        } else if (r.cx() - m.l) < (m.r - r.cx()) {
            Edge::Left
        } else {
            Edge::Right
        }
    }
    pub fn horizontal(&self) -> bool {
        matches!(self.edge(), Edge::Bottom | Edge::Top)
    }
    /// Thickness of the bar (its height when it's along the bottom).
    pub fn thickness(&self) -> i32 {
        if self.horizontal() {
            self.rect.h()
        } else {
            self.rect.w()
        }
    }
    /// How much of the bar is on its monitor, from 0 to 1. An auto-hidden
    /// bar is almost all off screen.
    pub fn shown_fraction(&self) -> f32 {
        let on = self.rect.intersect(&self.monitor);
        let (a, b) = if self.horizontal() { (on.h(), self.rect.h()) } else { (on.w(), self.rect.w()) };
        if b <= 0 {
            0.0
        } else {
            a as f32 / b as f32
        }
    }
}

impl IRect {
    pub fn cy(&self) -> i32 {
        (self.t + self.b) / 2
    }
}

/// A clickable thing on the taskbar, as UI Automation (or a child window)
/// reports it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Raw {
    pub rect: IRect,
    pub class: String,
    pub id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub rect: IRect,
    pub tray: bool,
}

/// Names that mark the notification area, clock and Show desktop button on
/// Windows 10 and 11 (matched in lower case, anywhere in the class name or
/// automation id).
const TRAY_WORDS: &[&str] = &[
    "systemtray",
    "notifyitem",
    "notifyicon",
    "traynotify",
    "trayclock",
    "clock",
    "showdesktop",
    "notificationcenter",
    "controlcenter",
    "actioncenter",
    "omnibutton",
    "inputindicator",
    "trayinput",
    "tipband",
    "networkicon",
    "volumeicon",
    "batteryicon",
];

fn looks_like_tray(r: &Raw) -> bool {
    let c = r.class.to_ascii_lowercase();
    let i = r.id.to_ascii_lowercase();
    TRAY_WORDS.iter().any(|w| c.contains(w) || i.contains(w))
}

/// Sorts the raw elements into app buttons and tray buttons, and drops
/// containers and things that aren't on the bar.
pub fn items_from(bar: &Bar, raw: &[Raw], tray_window: Option<IRect>) -> Vec<Item> {
    let area = bar.rect.inflate(2, 2);
    let thick = bar.thickness();
    let along = if bar.horizontal() { bar.rect.w() } else { bar.rect.h() };
    let mut out: Vec<Item> = Vec::new();
    for r in raw {
        let x = r.rect;
        if x.is_empty() || !area.contains(&x) {
            continue;
        }
        let (xa, xc) = if bar.horizontal() { (x.w(), x.h()) } else { (x.h(), x.w()) };
        // Containers span most of the bar; tiny things are decorations.
        if xa * 100 > along * 45 || xc > thick + 4 || xa < 6 || xc < 6 {
            continue;
        }
        let in_tray_window = tray_window.is_some_and(|t| !t.is_empty() && t.inflate(1, 1).contains(&x));
        let tray = in_tray_window || looks_like_tray(r);
        if !out.iter().any(|o| o.rect == x) {
            out.push(Item { rect: x, tray });
        }
    }
    // Nothing named as tray: the group at the far end is the tray.
    if !out.is_empty() && !out.iter().any(|i| i.tray) {
        let groups = clusters(bar, &out.iter().map(|i| i.rect).collect::<Vec<_>>(), thick as f32 * 1.2);
        if groups.len() >= 2 {
            let last = *groups.last().unwrap();
            let end = if bar.horizontal() { bar.rect.r - last.r } else { bar.rect.b - last.b };
            if end < thick * 2 {
                for i in out.iter_mut() {
                    if last.contains(&i.rect) {
                        i.tray = true;
                    }
                }
            }
        }
    }
    out
}

/// Groups rectangles along the bar: neighbours closer than `join` merge.
/// Returned in order along the bar.
pub fn clusters(bar: &Bar, rects: &[IRect], join: f32) -> Vec<IRect> {
    let h = bar.horizontal();
    let mut v: Vec<IRect> = rects.iter().copied().filter(|r| !r.is_empty()).collect();
    v.sort_by_key(|r| if h { r.l } else { r.t });
    let mut out: Vec<IRect> = Vec::new();
    for r in v {
        if let Some(last) = out.last_mut() {
            let gap = if h { r.l - last.r } else { r.t - last.b };
            if (gap as f32) < join {
                *last = last.union(&r);
                continue;
            }
        }
        out.push(r);
    }
    out
}

/// The visible outline of one taskbar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outline {
    /// Screen rectangles that stay visible. Empty means "leave the bar whole".
    pub segs: Vec<IRect>,
    /// Corner radius in pixels.
    pub radius: i32,
}

impl Outline {
    pub fn whole() -> Outline {
        Outline::default()
    }
    pub fn is_whole(&self) -> bool {
        self.segs.is_empty()
    }
}

fn px(v: f32, scale: f32) -> i32 {
    (v * scale).round() as i32
}

/// Works out the outline for a bar from the settings and the buttons found
/// on it. Falls back to a floating bar when the buttons can't be found.
pub fn outline(bar: &Bar, items: &[Item], s: &Settings) -> Outline {
    if s.paused || s.shape == Shape::Attached {
        return Outline::whole();
    }
    let sc = bar.scale.max(0.5);
    let gap = px(s.gap.px(), sc);
    let thick = bar.thickness();
    // Away from the screen edge the gap is smaller, so the icons keep room.
    let inner = gap.min((thick as f32 * 0.1).round() as i32);
    let r = bar.rect;
    let (mut lo, mut hi) = match bar.edge() {
        Edge::Bottom => (r.t + inner, r.b - gap),
        Edge::Top => (r.t + gap, r.b - inner),
        Edge::Left => (r.l + gap, r.r - inner),
        Edge::Right => (r.l + inner, r.r - gap),
    };
    if hi - lo < thick / 2 {
        lo = if bar.horizontal() { r.t } else { r.l };
        hi = if bar.horizontal() { r.b } else { r.r };
    }
    let cross = hi - lo;
    let radius = match s.corners {
        Corners::Square => 0,
        Corners::Soft => px(8.0, sc).min(cross / 2),
        Corners::Round => cross / 2,
    };
    let make = |a: i32, b: i32| if bar.horizontal() { IRect::new(a, lo, b, hi) } else { IRect::new(lo, a, hi, b) };
    let (start, end) = if bar.horizontal() { (r.l + gap, r.r - gap) } else { (r.t + gap, r.b - gap) };
    let floating = Outline { segs: vec![make(start, end)], radius };

    if s.shape == Shape::Floating || !bar.horizontal() {
        return floating;
    }

    // Mac dock: a pill around each group of app buttons, one for the tray.
    let apps: Vec<IRect> = items.iter().filter(|i| !i.tray).map(|i| i.rect).collect();
    if apps.is_empty() {
        return floating;
    }
    let pad = px(6.0, sc);
    let join = thick as f32 * 2.5;
    let mut segs: Vec<IRect> = clusters(bar, &apps, join).iter().map(|c| make(c.l - pad, c.r + pad)).collect();
    let tray_l = items.iter().filter(|i| i.tray).map(|i| i.rect.l).min();
    if let Some(tl) = tray_l {
        segs.push(make(tl - pad, end));
    }
    // Keep inside the bar, and merge pills that would touch.
    let mut out: Vec<IRect> = Vec::new();
    segs.sort_by_key(|g| g.l);
    for mut g in segs {
        g.l = g.l.max(start);
        g.r = g.r.min(end);
        if g.w() < cross {
            continue;
        }
        if let Some(last) = out.last_mut() {
            if g.l <= last.r + pad * 2 {
                *last = last.union(&g);
                continue;
            }
        }
        out.push(g);
    }
    if out.is_empty() {
        return floating;
    }
    Outline { segs: out, radius }
}

/// Windows 10 only: where to move the app button list so its buttons sit in
/// the middle of the bar. `parent` is the list's parent window, `list` the
/// list window and `buttons` the union of the app buttons, all on screen.
/// Returns the list's new x inside its parent, or None if it's close enough.
pub fn centred_list_x(bar: IRect, parent: IRect, list: IRect, buttons: IRect) -> Option<i32> {
    if buttons.is_empty() || parent.is_empty() {
        return None;
    }
    let want = bar.cx() - buttons.w() / 2;
    let mut dx = want - buttons.l;
    // Keep every button inside the parent so none is cut off.
    let min_dx = parent.l - buttons.l;
    let max_dx = parent.r - buttons.r;
    if min_dx > max_dx {
        dx = min_dx;
    } else {
        dx = dx.clamp(min_dx, max_dx);
    }
    if dx.abs() <= 1 {
        return None;
    }
    Some(list.l + dx - parent.l)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Gap, Settings};

    fn win11_bar() -> Bar {
        Bar { rect: IRect::new(0, 1032, 1920, 1080), monitor: IRect::new(0, 0, 1920, 1080), scale: 1.0 }
    }

    fn raw(l: i32, w: i32, class: &str, id: &str) -> Raw {
        Raw { rect: IRect::new(l, 1036, l + w, 1076), class: class.into(), id: id.into() }
    }

    fn win11_raw() -> Vec<Raw> {
        let mut v = vec![
            raw(4, 160, "Taskbar.WidgetsButtonAutomationPeer", "WidgetsButton"),
            raw(768, 44, "ToggleButton", "StartButton"),
            raw(812, 44, "ToggleButton", "SearchButton"),
        ];
        for i in 0..6 {
            v.push(raw(856 + i * 44, 44, "Taskbar.TaskListButtonAutomationPeer", "Appid"));
        }
        v.push(raw(1640, 30, "SystemTray.NormalButton", "NotifyItemIcon"));
        v.push(raw(1700, 80, "SystemTray.OmniButton", "SystemTrayIcon"));
        v.push(raw(1780, 120, "SystemTray.NormalButton", "SystemTrayClock"));
        v.push(raw(1912, 8, "SystemTray.ShowDesktopButton", ""));
        // A container that spans the bar is ignored.
        v.push(Raw { rect: IRect::new(0, 1032, 1920, 1080), class: "Taskbar.TaskbarFrameAutomationPeer".into(), id: "".into() });
        v
    }

    #[test]
    fn edges() {
        assert_eq!(win11_bar().edge(), Edge::Bottom);
        let top = Bar { rect: IRect::new(0, 0, 1920, 40), ..win11_bar() };
        assert_eq!(top.edge(), Edge::Top);
        let left = Bar { rect: IRect::new(0, 0, 62, 1080), ..win11_bar() };
        assert_eq!(left.edge(), Edge::Left);
        let right = Bar { rect: IRect::new(1858, 0, 1920, 1080), ..win11_bar() };
        assert_eq!(right.edge(), Edge::Right);
        let hidden = Bar { rect: IRect::new(0, 1078, 1920, 1126), ..win11_bar() };
        assert!(hidden.shown_fraction() < 0.1);
        assert_eq!(win11_bar().shown_fraction(), 1.0);
    }

    #[test]
    fn classifies_win11() {
        let bar = win11_bar();
        let items = items_from(&bar, &win11_raw(), None);
        assert_eq!(items.len(), 13);
        assert_eq!(items.iter().filter(|i| i.tray).count(), 4);
    }

    #[test]
    fn tray_by_position_when_unnamed() {
        let bar = win11_bar();
        let v: Vec<Raw> = vec![raw(768, 44, "", ""), raw(812, 44, "", ""), raw(1700, 60, "", ""), raw(1800, 110, "", "")];
        let items = items_from(&bar, &v, None);
        assert_eq!(items.iter().filter(|i| i.tray).count(), 2);
    }

    #[test]
    fn tray_window_marks_tray() {
        let bar = win11_bar();
        let v = vec![raw(768, 44, "", ""), raw(1700, 30, "", "")];
        let items = items_from(&bar, &v, Some(IRect::new(1690, 1032, 1920, 1080)));
        assert!(items[1].tray && !items[0].tray);
    }

    #[test]
    fn dock_outline() {
        let bar = win11_bar();
        let items = items_from(&bar, &win11_raw(), None);
        let s = Settings::default();
        let o = outline(&bar, &items, &s);
        // Widgets, apps, tray.
        assert_eq!(o.segs.len(), 3, "{:?}", o.segs);
        let apps = o.segs[1];
        assert_eq!(apps.l, 768 - 6);
        assert_eq!(apps.r, 856 + 6 * 44 + 6);
        // Lifted 5 px off the bottom, 5 px in from the top (10% of 48 rounds to 5).
        assert_eq!(apps.b, 1080 - 5);
        assert_eq!(apps.t, 1032 + 5);
        assert_eq!(o.radius, apps.h() / 2);
        let tray = o.segs[2];
        assert_eq!(tray.r, 1920 - 5);
        assert_eq!(tray.l, 1640 - 6);
    }

    #[test]
    fn dock_falls_back_to_floating() {
        let bar = win11_bar();
        let o = outline(&bar, &[], &Settings::default());
        assert_eq!(o.segs, vec![IRect::new(5, 1037, 1915, 1075)]);
        let side = Bar { rect: IRect::new(0, 0, 62, 1080), ..bar };
        let o = outline(&side, &[], &Settings::default());
        assert_eq!(o.segs.len(), 1);
        assert_eq!(o.segs[0].l, 5);
    }

    #[test]
    fn attached_and_paused_are_whole() {
        let bar = win11_bar();
        let s = Settings { shape: crate::settings::Shape::Attached, ..Settings::default() };
        assert!(outline(&bar, &[], &s).is_whole());
        let p = Settings { paused: true, ..Settings::default() };
        assert!(outline(&bar, &[], &p).is_whole());
    }

    #[test]
    fn scaled_gap_and_no_gap() {
        let bar = Bar { rect: IRect::new(0, 2088, 3840, 2160), monitor: IRect::new(0, 0, 3840, 2160), scale: 1.5 };
        let s = Settings { shape: crate::settings::Shape::Floating, gap: Gap::Large, ..Settings::default() };
        let o = outline(&bar, &[], &s);
        assert_eq!(o.segs[0].b, 2160 - 15);
        assert_eq!(o.segs[0].t, 2088 + 7);
        let s0 = Settings { gap: Gap::None, ..s };
        assert_eq!(outline(&bar, &[], &s0).segs[0], bar.rect);
    }

    #[test]
    fn close_pills_merge() {
        let bar = win11_bar();
        let items = vec![
            Item { rect: IRect::new(1500, 1036, 1600, 1076), tray: false },
            Item { rect: IRect::new(1610, 1036, 1700, 1076), tray: true },
        ];
        let o = outline(&bar, &items, &Settings::default());
        assert_eq!(o.segs.len(), 1);
    }

    #[test]
    fn win10_centring() {
        let bar = IRect::new(0, 1040, 1920, 1080);
        let parent = IRect::new(200, 1040, 1500, 1080);
        let list = IRect::new(200, 1040, 1500, 1080);
        let buttons = IRect::new(200, 1040, 440, 1080);
        // 240 wide -> first button at 840, list moves by 640 inside parent.
        assert_eq!(centred_list_x(bar, parent, list, buttons), Some(640));
        // Already centred.
        let b2 = IRect::new(840, 1040, 1080, 1080);
        let l2 = IRect::new(840, 1040, 2140, 1080);
        assert_eq!(centred_list_x(bar, parent, l2, b2), None);
        // Too many buttons to centre: moves only as far as fits.
        let wide = IRect::new(200, 1040, 1490, 1080);
        assert_eq!(centred_list_x(bar, parent, list, wide), Some(10));
    }
}
