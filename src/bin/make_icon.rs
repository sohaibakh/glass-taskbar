//! Draws the app icon (res/app.ico): a glass dock with three icons.
//! Usage: make-icon <out.ico> [preview.png]

use glass_taskbar::overlay::rounded;
use tiny_skia::*;

fn grad(x0: f32, y0: f32, x1: f32, y1: f32, a: Color, b: Color) -> Shader<'static> {
    LinearGradient::new(Point::from_xy(x0, y0), Point::from_xy(x1, y1), vec![GradientStop::new(0.0, a), GradientStop::new(1.0, b)], SpreadMode::Pad, Transform::identity()).unwrap()
}

fn fill(p: &mut Pixmap, path: Option<Path>, shader: Shader) {
    if let Some(path) = path {
        let paint = Paint { shader, anti_alias: true, ..Paint::default() };
        p.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn draw(size: u32) -> Pixmap {
    let s = size as f32;
    let mut p = Pixmap::new(size, size).unwrap();
    let small = size <= 32;
    if !small {
        // Wallpaper tile.
        fill(&mut p, rounded(s * 0.04, s * 0.04, s * 0.92, s * 0.92, s * 0.22), grad(0.0, 0.0, s, s, Color::from_rgba8(58, 92, 200, 255), Color::from_rgba8(160, 80, 175, 255)));
        fill(&mut p, PathBuilder::from_circle(s * 0.3, s * 0.3, s * 0.16), Shader::SolidColor(Color::from_rgba8(255, 200, 150, 55)));
    }
    // The dock: a frosted pill.
    let (w, h) = if small { (s * 0.98, s * 0.6) } else { (s * 0.76, s * 0.26) };
    let (x, y) = if small { ((s - w) / 2.0, (s - h) / 2.0) } else { ((s - w) / 2.0, s * 0.62) };
    fill(&mut p, rounded(x, y, w, h, h / 2.0), Shader::SolidColor(Color::from_rgba8(20, 22, 30, if small { 235 } else { 150 })));
    fill(&mut p, rounded(x, y, w, h * 0.5, h / 2.0), Shader::SolidColor(Color::from_rgba8(255, 255, 255, if small { 40 } else { 50 })));
    if let Some(path) = rounded(x + 0.5, y + 0.5, w - 1.0, h - 1.0, h / 2.0 - 0.5) {
        let paint = Paint { shader: Shader::SolidColor(Color::from_rgba8(255, 255, 255, 150)), anti_alias: true, ..Paint::default() };
        p.stroke_path(&path, &paint, &Stroke { width: (s / 48.0).max(1.0), ..Stroke::default() }, Transform::identity(), None);
    }
    // Three app icons.
    let a = h * 0.56;
    let gap = a * 0.32;
    let total = a * 3.0 + gap * 2.0;
    let colours = [
        (Color::from_rgba8(90, 200, 255, 255), Color::from_rgba8(40, 110, 240, 255)),
        (Color::from_rgba8(255, 210, 90, 255), Color::from_rgba8(255, 120, 60, 255)),
        (Color::from_rgba8(130, 240, 160, 255), Color::from_rgba8(30, 170, 120, 255)),
    ];
    for (i, (c1, c2)) in colours.iter().enumerate() {
        let ix = x + (w - total) / 2.0 + i as f32 * (a + gap);
        let iy = y + (h - a) / 2.0;
        fill(&mut p, rounded(ix, iy, a, a, a * 0.26), grad(ix, iy, ix + a, iy + a, *c1, *c2));
    }
    p
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "res/app.ico".into());
    let sizes = [16u32, 20, 24, 32, 48, 64, 128, 256];
    let pngs: Vec<Vec<u8>> = sizes.iter().map(|&s| draw(s).encode_png().unwrap()).collect();
    let mut ico = Vec::new();
    ico.extend_from_slice(&[0, 0, 1, 0]);
    ico.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (s, png) in sizes.iter().zip(&pngs) {
        let b = if *s >= 256 { 0 } else { *s as u8 };
        ico.extend_from_slice(&[b, b, 0, 0, 1, 0, 32, 0]);
        ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for png in &pngs {
        ico.extend_from_slice(png);
    }
    std::fs::write(&out, ico).unwrap();
    if let Some(prev) = std::env::args().nth(2) {
        draw(256).save_png(&prev).unwrap();
        draw(32).save_png(prev.replace(".png", "-32.png")).unwrap();
    }
    println!("wrote {out}");
}
