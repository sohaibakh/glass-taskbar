//! Works out the taskbar outline and draws the glass edge for a set of
//! example taskbars, using the same code as the app, and writes them out for
//! tools/compose.py, which paints the mock desktops for the preview pictures.
//!
//! Usage: preview <out-dir>

use glass_taskbar::geom::IRect;
use glass_taskbar::layout::{self, Bar, Edge, Raw};
use glass_taskbar::overlay::{self, EdgeStyle};
use glass_taskbar::settings::*;
use serde_json::json;

fn raw(l: i32, w: i32, t: i32, h: i32, class: &str, id: &str) -> Raw {
    Raw { rect: IRect::new(l, t, l + w, t + h), class: class.into(), id: id.into() }
}

/// A Windows 11 bar at 1920 x 1080, 100%: widgets on the left, Start, search
/// and seven apps in the middle, tray and clock on the right.
fn win11(apps: usize) -> (Bar, Vec<Raw>, Option<IRect>) {
    let bar = Bar { rect: IRect::new(0, 1032, 1920, 1080), monitor: IRect::new(0, 0, 1920, 1080), scale: 1.0 };
    let (t, h) = (1036, 40);
    let mut v = vec![raw(8, 150, t, h, "Taskbar.WidgetsButtonAutomationPeer", "WidgetsButton")];
    let n = 2 + apps as i32;
    let left = 960 - n * 44 / 2;
    v.push(raw(left, 44, t, h, "ToggleButton", "StartButton"));
    v.push(raw(left + 44, 44, t, h, "ToggleButton", "SearchButton"));
    for i in 0..apps as i32 {
        v.push(raw(left + 88 + i * 44, 44, t, h, "Taskbar.TaskListButtonAutomationPeer", "app"));
    }
    v.push(raw(1652, 28, t, h, "SystemTray.NormalButton", "SystemTrayChevron"));
    v.push(raw(1682, 92, t, h, "SystemTray.OmniButton", "SystemTrayIcon"));
    v.push(raw(1776, 128, t, h, "SystemTray.NormalButton", "SystemTrayClock"));
    v.push(raw(1910, 10, t, h, "SystemTray.ShowDesktopButton", "ShowDesktop"));
    (bar, v, None)
}

/// A Windows 10 bar at 1920 x 1080, 100%: Start, search box and Task View
/// on the left, apps (centred by the app), tray on the right.
fn win10(apps: usize) -> (Bar, Vec<Raw>, Option<IRect>) {
    let bar = Bar { rect: IRect::new(0, 1040, 1920, 1080), monitor: IRect::new(0, 0, 1920, 1080), scale: 1.0 };
    let (t, h) = (1040, 40);
    let mut v = vec![raw(0, 48, t, h, "Start", ""), raw(48, 300, t, h, "TrayDummySearchControl", ""), raw(348, 48, t, h, "TrayButton", "")];
    let w = 48 * apps as i32;
    let left = 960 - w / 2;
    for i in 0..apps as i32 {
        v.push(raw(left + i * 48, 48, t, h, "", "app"));
    }
    v.push(raw(1660, 24, t, h, "", ""));
    v.push(raw(1690, 120, t, h, "", ""));
    v.push(raw(1810, 100, t, h, "TrayClockWClass", ""));
    (bar, v, Some(IRect::new(1650, 1040, 1915, 1080)))
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "preview-out".into());
    std::fs::create_dir_all(&out).unwrap();
    let d = Settings::default();
    let scenes: Vec<(&str, &str, Settings, (Bar, Vec<Raw>, Option<IRect>))> = vec![
        ("01-before", "Before: Windows 11's own taskbar", Settings { shape: Shape::Attached, look: Look::Windows, glass_edge: false, ..d.clone() }, win11(7)),
        ("02-dock-frosted", "Mac-style dock, frosted glass (the default)", d.clone(), win11(7)),
        ("03-dock-clear", "Mac-style dock, clear", Settings { look: Look::Clear, ..d.clone() }, win11(7)),
        ("04-dock-acrylic-violet", "Mac-style dock, acrylic, violet tint", Settings { look: Look::Acrylic, tint: Tint::Violet, ..d.clone() }, win11(7)),
        ("05-dock-blue-more-space", "Mac-style dock, blue tint, more space under it", Settings { tint: Tint::Blue, gap: Gap::Large, strength: Strength::Strong, ..d.clone() }, win11(5)),
        ("06-floating-frosted", "Floating bar, frosted glass", Settings { shape: Shape::Floating, ..d.clone() }, win11(7)),
        ("07-floating-soft-teal", "Floating bar, soft corners, teal tint", Settings { shape: Shape::Floating, corners: Corners::Soft, look: Look::Tinted, tint: Tint::Teal, ..d.clone() }, win11(7)),
        ("08-dock-white", "Mac-style dock, white frost", Settings { tint: Tint::White, ..d.clone() }, win11(7)),
        ("09-attached-glass", "Normal full bar, just the glass look", Settings { shape: Shape::Attached, ..d.clone() }, win11(7)),
        ("10-windows10-dock", "Windows 10: icons moved to the middle, dock shape", d.clone(), win10(6)),
    ];
    let mut index = Vec::new();
    for (name, caption, s, (bar, raw, tray)) in scenes {
        let items = layout::items_from(&bar, &raw, tray);
        let outline = layout::outline(&bar, &items, &s);
        let down = if bar.edge() == Edge::Bottom { 1 } else { -1 };
        let st = EdgeStyle {
            scale: bar.scale,
            light: s.tint.is_light() && s.look != Look::Windows,
            sheen: matches!(s.look, Look::Glass | Look::Acrylic | Look::Clear),
            attached: outline.is_whole(),
            down,
        };
        let segs = if outline.is_whole() { vec![bar.rect] } else { outline.segs.clone() };
        let reach = if st.attached { 0 } else { overlay::reach(st.scale) };
        let area = segs.iter().fold(IRect::default(), |a, g| a.union(g)).inflate(reach, reach).intersect(&bar.monitor);
        let local: Vec<IRect> = segs.iter().map(|g| g.offset(-area.l, -area.t)).collect();
        let mut edge_file = serde_json::Value::Null;
        if s.glass_edge {
            let pix = overlay::render(area.w() as u32, area.h() as u32, &local, outline.radius, &st).unwrap();
            let f = format!("{name}-edge.png");
            pix.save_png(format!("{out}/{f}")).unwrap();
            edge_file = json!(f);
        }
        let r = |g: &IRect| json!([g.l, g.t, g.r, g.b]);
        index.push(json!({
            "name": name,
            "caption": caption,
            "bar": r(&bar.rect),
            "screen": r(&bar.monitor),
            "segs": outline.segs.iter().map(r).collect::<Vec<_>>(),
            "radius": outline.radius,
            "look": format!("{:?}", s.look),
            "tint": s.tint.rgb(),
            "alpha": s.strength.alpha(),
            "light": s.tint.is_light() && s.look != Look::Windows,
            "edge": edge_file,
            "edge_at": [area.l, area.t],
            "items": raw.iter().map(|x| json!({"r": r(&x.rect), "id": x.id, "class": x.class})).collect::<Vec<_>>(),
            "win10": bar.rect.h() == 40,
        }));
        println!("{name}: {} pill(s), radius {}", outline.segs.len(), outline.radius);
    }
    std::fs::write(format!("{out}/scenes.json"), serde_json::to_string_pretty(&index).unwrap()).unwrap();
}
