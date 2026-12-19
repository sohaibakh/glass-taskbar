//! Draws the glass edge: a soft shadow under each pill of the taskbar and a
//! thin, bright rim around it with a highlight along the top. The picture
//! goes into a click-through window that sits just above the taskbar. It
//! also hides the stair-stepped edge of the taskbar's window region, which
//! Windows can't smooth.
//!
//! The inside of each pill is left almost clear so the taskbar's icons show
//! through untouched.

use crate::geom::IRect;
use tiny_skia::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeStyle {
    pub scale: f32,
    /// A light (white) tint: a darker rim reads better.
    pub light: bool,
    /// Add a faint sheen across the top half of each pill.
    pub sheen: bool,
    /// The bar is full width and attached to the edge: draw only the top line.
    pub attached: bool,
    /// Which side faces the screen edge (for the shadow's direction):
    /// +1 when the bar is at the bottom, -1 at the top, 0 on a side.
    pub down: i32,
}

/// How far the shadow reaches outside the pills, in pixels.
pub fn reach(scale: f32) -> i32 {
    (12.0 * scale).ceil() as i32
}

pub fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r <= 0.01 {
        return PathBuilder::from_rect(Rect::from_xywh(x, y, w, h)?).into();
    }
    // Circle-like corners (0.5523 is the usual bezier constant).
    let k = r * 0.4477;
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(x + w - r, y);
    p.cubic_to(x + w - k, y, x + w, y + k, x + w, y + r);
    p.line_to(x + w, y + h - r);
    p.cubic_to(x + w, y + h - k, x + w - k, y + h, x + w - r, y + h);
    p.line_to(x + r, y + h);
    p.cubic_to(x + k, y + h, x, y + h - k, x, y + h - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + k, x + k, y, x + r, y);
    p.close();
    p.finish()
}

fn solid(c: Color) -> Paint<'static> {
    Paint { shader: Shader::SolidColor(c), anti_alias: true, ..Paint::default() }
}

/// Draws the edge for `segs` (in the picture's own coordinates) into a
/// premultiplied picture of `w` x `h` pixels.
pub fn render(w: u32, h: u32, segs: &[IRect], radius: i32, st: &EdgeStyle) -> Option<Pixmap> {
    let mut pix = Pixmap::new(w.max(1), h.max(1))?;
    let s = st.scale.max(0.5);
    let id = Transform::identity();

    if st.attached {
        // A single bright line along the side that faces the screen.
        for g in segs {
            let y = if st.down >= 0 { g.t as f32 } else { g.b as f32 - s };
            let shader = LinearGradient::new(
                Point::from_xy(g.l as f32, 0.0),
                Point::from_xy(g.r as f32, 0.0),
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(255, 255, 255, 10)),
                    GradientStop::new(0.5, Color::from_rgba8(255, 255, 255, if st.light { 60 } else { 70 })),
                    GradientStop::new(1.0, Color::from_rgba8(255, 255, 255, 10)),
                ],
                SpreadMode::Pad,
                id,
            )?;
            let paint = Paint { shader, anti_alias: false, ..Paint::default() };
            pix.fill_rect(Rect::from_xywh(g.l as f32, y, g.w() as f32, s.max(1.0))?, &paint, id, None);
        }
        return Some(pix);
    }

    let reach = reach(s) as f32;
    let dy = st.down as f32 * 1.5 * s;
    // Shadow: stacked, growing rounded shapes, darkest near the pill.
    let layers = 10;
    for g in segs {
        let (x, y, gw, gh) = (g.l as f32, g.t as f32 + dy, g.w() as f32, g.h() as f32);
        for i in (1..=layers).rev() {
            let t = i as f32 / layers as f32;
            let grow = reach * t;
            let a = (1.0 - t).powf(1.6) * 0.075 + 0.004;
            let p = rounded(x - grow, y - grow, gw + 2.0 * grow, gh + 2.0 * grow, radius as f32 + grow);
            if let Some(p) = p {
                pix.fill_path(&p, &solid(Color::from_rgba(0.0, 0.0, 0.0, a)?), FillRule::Winding, id, None);
            }
        }
    }
    // Keep the inside clear, so the icons aren't darkened.
    for g in segs {
        if let Some(p) = rounded(g.l as f32, g.t as f32, g.w() as f32, g.h() as f32, radius as f32) {
            let paint = Paint { blend_mode: BlendMode::Clear, anti_alias: true, ..Paint::default() };
            pix.fill_path(&p, &paint, FillRule::Winding, id, None);
        }
    }
    let width = (1.1 * s).max(1.0);
    for g in segs {
        let (x, y, gw, gh) = (g.l as f32, g.t as f32, g.w() as f32, g.h() as f32);
        let r = radius as f32;
        if st.sheen {
            // Faint light across the top half, fading out by the middle.
            if let Some(p) = rounded(x, y, gw, gh, r) {
                let shader = LinearGradient::new(
                    Point::from_xy(0.0, y),
                    Point::from_xy(0.0, y + gh * 0.55),
                    vec![GradientStop::new(0.0, Color::from_rgba8(255, 255, 255, 22)), GradientStop::new(1.0, Color::from_rgba8(255, 255, 255, 0))],
                    SpreadMode::Pad,
                    id,
                )?;
                pix.fill_path(&p, &Paint { shader, anti_alias: true, ..Paint::default() }, FillRule::Winding, id, None);
            }
        }
        // The rim sits on the pill's edge, so it covers the region's steps.
        let half = width / 2.0;
        if let Some(p) = rounded(x + half - 0.25, y + half - 0.25, gw - width + 0.5, gh - width + 0.5, (r - half).max(0.0)) {
            let base = if st.light { Color::from_rgba8(0, 0, 0, 46) } else { Color::from_rgba8(255, 255, 255, 40) };
            let stroke = Stroke { width, ..Stroke::default() };
            pix.stroke_path(&p, &solid(base), &stroke, id, None);
            // Brighter along the top, like light catching the glass.
            let (top, bottom) = if st.down >= 0 { (y, y + gh * 0.5) } else { (y + gh, y + gh * 0.5) };
            let shader = LinearGradient::new(
                Point::from_xy(0.0, top),
                Point::from_xy(0.0, bottom),
                vec![GradientStop::new(0.0, Color::from_rgba8(255, 255, 255, if st.light { 150 } else { 110 })), GradientStop::new(1.0, Color::from_rgba8(255, 255, 255, 0))],
                SpreadMode::Pad,
                id,
            )?;
            pix.stroke_path(&p, &Paint { shader, anti_alias: true, ..Paint::default() }, &stroke, id, None);
        }
    }
    Some(pix)
}

/// Copies a premultiplied RGBA picture into a premultiplied BGRA buffer,
/// the layout Windows' layered windows use.
pub fn to_bgra(pix: &Pixmap, out: &mut [u8]) {
    for (d, s) in out.chunks_exact_mut(4).zip(pix.data().chunks_exact(4)) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style() -> EdgeStyle {
        EdgeStyle { scale: 1.0, light: false, sheen: true, attached: false, down: 1 }
    }

    #[test]
    fn rim_and_shadow_but_clear_middle() {
        let seg = IRect::new(20, 20, 220, 60);
        let pix = render(240, 80, &[seg], 20, &style()).unwrap();
        let px = |x: u32, y: u32| pix.pixel(x, y).unwrap();
        // Middle of the pill is almost clear (just the faint sheen or nothing).
        assert!(px(120, 50).alpha() < 8, "{:?}", px(120, 50));
        // The rim at the top middle is bright.
        let rim = px(120, 20);
        assert!(rim.alpha() > 40 && rim.red() > 30, "{rim:?}");
        // The shadow sits just outside, below the pill.
        let sh = px(120, 64);
        assert!(sh.alpha() > 5 && sh.red() == 0, "{sh:?}");
        // Far corners are empty.
        assert_eq!(px(0, 0).alpha(), 0);
    }

    #[test]
    fn attached_draws_a_line_only() {
        let st = EdgeStyle { attached: true, ..style() };
        let pix = render(200, 40, &[IRect::new(0, 0, 200, 40)], 0, &st).unwrap();
        assert!(pix.pixel(100, 0).unwrap().alpha() > 30);
        assert_eq!(pix.pixel(100, 20).unwrap().alpha(), 0);
    }

    #[test]
    fn bgra_swap() {
        let mut p = Pixmap::new(1, 1).unwrap();
        p.fill(Color::from_rgba8(10, 20, 30, 255));
        let mut out = [0u8; 4];
        to_bgra(&p, &mut out);
        assert_eq!(out, [30, 20, 10, 255]);
    }
}
