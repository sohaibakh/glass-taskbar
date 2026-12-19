"""Paints mock desktops for the preview pictures.

The taskbar outline, the button positions and the glass edge come from the
app's own code (`cargo run --release --bin preview -- <dir>`). This script
only paints what Windows would draw: the wallpaper, the blur and tint behind
the bar, and simple stand-in icons. It is a mock-up, not a screenshot.

Usage: python3 -I tools/compose.py <preview-dir> <out-dir>
"""
import json
import math
import random
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

W, H = 1920, 1080
FONT = "/usr/share/fonts/opentype/inter/Inter-Regular.otf"
FONT_MED = "/usr/share/fonts/opentype/inter/Inter-Medium.otf"
FONT_SEMI = "/usr/share/fonts/opentype/inter/Inter-SemiBold.otf"


def font(size, path=FONT):
    return ImageFont.truetype(path, size)


def wallpaper():
    rnd = random.Random(7)
    img = Image.new("RGB", (W, H))
    px = img.load()
    for y in range(H):
        t = y / H
        for x in range(0, W):
            s = x / W
            r = int(20 + 40 * s + 30 * t)
            g = int(24 + 20 * (1 - s) + 10 * t)
            b = int(70 + 80 * (1 - t) + 30 * s)
            px[x, y] = (r, g, b)
    blobs = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(blobs)
    for (cx, cy, rad, col) in [
        (380, 820, 360, (255, 110, 170, 170)),
        (1500, 300, 420, (90, 170, 255, 150)),
        (980, 1060, 300, (255, 190, 90, 160)),
        (1650, 980, 260, (120, 240, 210, 150)),
        (250, 180, 280, (150, 110, 255, 140)),
    ]:
        d.ellipse([cx - rad, cy - rad, cx + rad, cy + rad], fill=col)
    blobs = blobs.filter(ImageFilter.GaussianBlur(110))
    img = Image.alpha_composite(img.convert("RGBA"), blobs)
    # Fine detail, so clear and frosted glass look different.
    det = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(det)
    for i in range(-40, 90):
        x0 = i * 26
        d.line([(x0, H), (x0 + 600, H - 600)], fill=(255, 255, 255, 26), width=2)
    for _ in range(60):
        x, y, r = rnd.randint(0, W), rnd.randint(700, H), rnd.randint(6, 26)
        d.ellipse([x - r, y - r, x + r, y + r], fill=(255, 255, 255, rnd.randint(30, 80)))
    det = det.filter(ImageFilter.GaussianBlur(1.2))
    return Image.alpha_composite(img, det)


def app_window(img):
    """A plain app window, so the desktop doesn't look empty."""
    shadow = Image.new("RGBA", img.size, (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rounded_rectangle([430, 150, 1490, 760], 10, fill=(0, 0, 0, 120))
    img.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(24)))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([420, 130, 1480, 740], 9, fill=(246, 247, 250, 255), outline=(200, 205, 215, 255))
    d.rectangle([421, 131, 1479, 172], fill=(236, 238, 243, 255))
    d.text((442, 141), "Notes", font=font(15, FONT_MED), fill=(40, 40, 50))
    for i, x in enumerate([1340, 1385, 1430]):
        d.line([(x, 152), (x + 12, 152)], fill=(60, 60, 70), width=1) if i == 0 else None
    d.rectangle([1384, 146, 1396, 158], outline=(60, 60, 70))
    d.line([(1430, 146), (1442, 158)], fill=(60, 60, 70)); d.line([(1442, 146), (1430, 158)], fill=(60, 60, 70))
    y = 200
    for line in ["Groceries", "Finish lab report for Friday", "Call about the internship", "Buy a new charger"]:
        d.ellipse([452, y + 6, 464, y + 18], outline=(120, 130, 150), width=2)
        d.text((478, y), line, font=font(17), fill=(50, 52, 62))
        y += 44


def mask_for(scene, size):
    m = Image.new("L", size, 0)
    d = ImageDraw.Draw(m)
    if scene["segs"]:
        rad = scene["radius"]
        for l, t, r, b in scene["segs"]:
            # Windows regions have no smoothing; the app's glass edge covers it.
            d.rounded_rectangle([l, t, r - 1, b - 1], rad, fill=255)
    else:
        l, t, r, b = scene["bar"]
        d.rectangle([l, t, r - 1, b - 1], fill=255)
    return m


def background(scene, wall):
    look = scene["look"]
    tint = tuple(scene["tint"])
    a = scene["alpha"]
    if look == "Windows":
        base = wall.filter(ImageFilter.GaussianBlur(40))
        over = Image.new("RGBA", wall.size, (32, 32, 34, 222))
        return Image.alpha_composite(base, over)
    if look == "Glass":
        base = wall.filter(ImageFilter.GaussianBlur(14))
    elif look == "Acrylic":
        base = wall.filter(ImageFilter.GaussianBlur(30))
        a = max(a, 0x40)
        noise = Image.effect_noise(wall.size, 18).convert("L")
        n = Image.merge("RGBA", (noise, noise, noise, Image.new("L", wall.size, 10)))
        base = Image.alpha_composite(base, n)
    else:
        base = wall.copy()
    if look == "Clear":
        a = 0
    return Image.alpha_composite(base, Image.new("RGBA", wall.size, tint + (a,)))


APP_COLOURS = [
    ((255, 205, 80), (240, 150, 40), "folder"),
    ((80, 170, 255), (30, 100, 235), "globe"),
    ((255, 110, 150), (220, 50, 110), "note"),
    ((110, 225, 150), (30, 160, 100), "chat"),
    ((170, 130, 255), (110, 70, 220), "code"),
    ((90, 200, 240), (20, 120, 200), "mail"),
    ((70, 75, 90), (35, 38, 48), "term"),
]


def grad_square(size, c1, c2, radius):
    im = Image.new("RGBA", (size, size))
    d = ImageDraw.Draw(im)
    for y in range(size):
        t = y / max(size - 1, 1)
        col = tuple(int(c1[i] * (1 - t) + c2[i] * t) for i in range(3)) + (255,)
        d.line([(0, y), (size, y)], fill=col)
    m = Image.new("L", (size * 4, size * 4), 0)
    ImageDraw.Draw(m).rounded_rectangle([0, 0, size * 4 - 1, size * 4 - 1], radius * 4, fill=255)
    im.putalpha(m.resize((size, size), Image.LANCZOS))
    return im


def glyph(d, kind, cx, cy, s, col=(255, 255, 255, 235)):
    if kind == "folder":
        d.rounded_rectangle([cx - s, cy - s * 0.5, cx + s, cy + s * 0.7], 2, fill=col)
    elif kind == "globe":
        d.ellipse([cx - s, cy - s, cx + s, cy + s], outline=col, width=2)
        d.line([(cx - s, cy), (cx + s, cy)], fill=col, width=2)
        d.ellipse([cx - s * 0.4, cy - s, cx + s * 0.4, cy + s], outline=col, width=2)
    elif kind == "note":
        d.ellipse([cx - s * 0.8, cy + s * 0.1, cx - s * 0.1, cy + s * 0.8], fill=col)
        d.line([(cx - s * 0.15, cy + s * 0.5), (cx - s * 0.15, cy - s * 0.9), (cx + s * 0.7, cy - s * 0.6)], fill=col, width=3)
    elif kind == "chat":
        d.rounded_rectangle([cx - s, cy - s * 0.7, cx + s, cy + s * 0.5], 5, fill=col)
        d.polygon([(cx - s * 0.5, cy + s * 0.4), (cx - s * 0.6, cy + s), (cx, cy + s * 0.4)], fill=col)
    elif kind == "code":
        d.line([(cx - s * 0.3, cy - s * 0.7), (cx - s, cy), (cx - s * 0.3, cy + s * 0.7)], fill=col, width=3)
        d.line([(cx + s * 0.3, cy - s * 0.7), (cx + s, cy), (cx + s * 0.3, cy + s * 0.7)], fill=col, width=3)
    elif kind == "mail":
        d.rectangle([cx - s, cy - s * 0.65, cx + s, cy + s * 0.65], outline=col, width=2)
        d.line([(cx - s, cy - s * 0.65), (cx, cy + s * 0.1), (cx + s, cy - s * 0.65)], fill=col, width=2)
    elif kind == "term":
        d.line([(cx - s * 0.8, cy - s * 0.5), (cx - s * 0.2, cy), (cx - s * 0.8, cy + s * 0.5)], fill=col, width=3)
        d.line([(cx, cy + s * 0.6), (cx + s * 0.8, cy + s * 0.6)], fill=col, width=3)


def draw_items(img, scene, light):
    d = ImageDraw.Draw(img)
    fg = (25, 27, 35, 255) if light else (255, 255, 255, 240)
    sub = (25, 27, 35, 200) if light else (255, 255, 255, 190)
    app_i = 0
    win10 = scene["win10"]
    for it in scene["items"]:
        l, t, r, b = it["r"]
        cx, cy = (l + r) // 2, (t + b) // 2
        iid, cls = it["id"], it["class"]
        if iid == "WidgetsButton":
            d.ellipse([l + 10, cy - 12, l + 30, cy + 8], fill=(255, 200, 70, 255))
            d.text((l + 40, cy - 18), "24°C", font=font(14, FONT_MED), fill=fg)
            d.text((l + 40, cy + 1), "Clear", font=font(12), fill=sub)
        elif iid == "StartButton" or cls == "Start":
            s = 8 if not win10 else 7
            for dx in (-1, 1):
                for dy in (-1, 1):
                    x0 = cx + (dx - 1) * s // 2 + (1 if dx > 0 else -1)
                    y0 = cy + (dy - 1) * s // 2 + (1 if dy > 0 else -1)
                    d.rounded_rectangle([x0, y0, x0 + s, y0 + s], 2, fill=(120, 190, 255, 255) if not light else (40, 110, 220, 255))
        elif iid == "SearchButton":
            d.ellipse([cx - 9, cy - 9, cx + 5, cy + 5], outline=fg, width=2)
            d.line([(cx + 4, cy + 4), (cx + 10, cy + 10)], fill=fg, width=2)
        elif cls == "TrayDummySearchControl":
            d.rectangle([l + 2, t + 2, r - 2, b - 2], fill=(255, 255, 255, 40) if not light else (255, 255, 255, 160))
            d.ellipse([l + 14, cy - 8, l + 26, cy + 4], outline=fg, width=2)
            d.text((l + 40, cy - 9), "Type here to search", font=font(14), fill=sub)
        elif cls == "TrayButton":
            d.rectangle([cx - 10, cy - 7, cx - 1, cy + 7], outline=fg, width=2)
            d.rectangle([cx + 2, cy - 7, cx + 10, cy + 7], outline=fg, width=2)
        elif iid == "app":
            c1, c2, kind = APP_COLOURS[app_i % len(APP_COLOURS)]
            size = 26 if not win10 else 24
            sq = grad_square(size, c1, c2, 6)
            img.alpha_composite(sq, (cx - size // 2, cy - size // 2 - 2))
            d = ImageDraw.Draw(img)
            glyph(d, kind, cx, cy - 2, 7)
            if app_i in (0, 1, 3):
                if win10:
                    d.rectangle([l + 4, b - 3, r - 4, b - 1], fill=(130, 190, 255, 255))
                else:
                    w = 16 if app_i == 1 else 6
                    col = (130, 190, 255, 255) if app_i == 1 else (200, 200, 210, 230)
                    d.rounded_rectangle([cx - w // 2, b - 6, cx + w // 2, b - 3], 2, fill=col)
            app_i += 1
        elif iid == "SystemTrayChevron" or (win10 and r - l < 30):
            d.line([(cx - 5, cy + 2), (cx, cy - 3), (cx + 5, cy + 2)], fill=fg, width=2)
        elif iid == "SystemTrayIcon" or (win10 and cls != "TrayClockWClass" and 100 <= r - l <= 130):
            x = l + 14
            # wifi
            for k, rr in enumerate([12, 8, 4]):
                d.arc([x - rr, cy - rr + 4, x + rr, cy + rr + 4], 225, 315, fill=fg, width=2)
            x += 30
            d.polygon([(x - 6, cy - 3), (x - 2, cy - 3), (x + 3, cy - 8), (x + 3, cy + 8), (x - 2, cy + 3), (x - 6, cy + 3)], fill=fg)
            d.arc([x, cy - 7, x + 10, cy + 7], 300, 60, fill=fg, width=2)
            x += 28
            d.rounded_rectangle([x - 8, cy - 5, x + 10, cy + 5], 2, outline=fg, width=2)
            d.rectangle([x - 5, cy - 2, x + 5, cy + 2], fill=fg)
            d.rectangle([x + 11, cy - 2, x + 13, cy + 2], fill=fg)
        elif iid == "SystemTrayClock" or cls == "TrayClockWClass":
            f1, f2 = font(13, FONT_MED), font(12)
            t1, t2 = "9:41 PM", "12/17/2026"
            w1 = d.textlength(t1, font=f1); w2 = d.textlength(t2, font=f2)
            d.text((r - 12 - w1, cy - 17), t1, font=f1, fill=fg)
            d.text((r - 12 - w2, cy + 1), t2, font=f2, fill=fg)


def compose(scene, wall, src):
    img = wall.copy()
    app_window(img)
    bg = background(scene, wall)
    mask = mask_for(scene, wall.size)
    img.paste(bg, (0, 0), mask)
    if scene["look"] == "Windows":
        l, t, r, b = scene["bar"]
        ImageDraw.Draw(img).line([(l, t), (r, t)], fill=(255, 255, 255, 28))
    # Icons are drawn on the taskbar, so the region clips them too.
    icons = Image.new("RGBA", wall.size, (0, 0, 0, 0))
    draw_items(icons, scene, scene["light"])
    clipped = Image.new("RGBA", wall.size, (0, 0, 0, 0))
    clipped.paste(icons, (0, 0), mask)
    img.alpha_composite(clipped)
    if scene["edge"]:
        edge = Image.open(src / scene["edge"]).convert("RGBA")
        img.alpha_composite(edge, tuple(scene["edge_at"]))
    return img


def caption_strip(img, text, crop_top=830):
    band = img.crop((0, crop_top, W, H))
    head = 56
    out = Image.new("RGBA", (W, band.height + head), (18, 19, 24, 255))
    d = ImageDraw.Draw(out)
    d.text((28, 16), text, font=font(24, FONT_SEMI), fill=(240, 242, 248))
    out.paste(band, (0, head))
    return out


def main():
    src, dst = Path(sys.argv[1]), Path(sys.argv[2])
    dst.mkdir(parents=True, exist_ok=True)
    scenes = json.loads((src / "scenes.json").read_text())
    wall = wallpaper()
    strips = []
    for sc in scenes:
        img = compose(sc, wall, src)
        strip = caption_strip(img, sc["caption"])
        strip.convert("RGB").save(dst / f"{sc['name']}.png", optimize=True)
        strips.append(strip)
        if sc["name"] == "02-dock-frosted":
            img.convert("RGB").save(dst / "00-full-screen-dock.png", optimize=True)
            # Close-up of the middle pill, twice the size.
            l, t, r, b = sc["segs"][1]
            box = (l - 60, t - 50, r + 60, 1080)
            zoom = img.crop(box)
            zoom = zoom.resize((zoom.width * 2, zoom.height * 2), Image.LANCZOS)
            zoom.convert("RGB").save(dst / "02b-dock-close-up.png", optimize=True)
        if sc["name"] == "01-before":
            img.convert("RGB").save(dst / "00-full-screen-before.png", optimize=True)
    # Overview: before and five looks, scaled to half size.
    pick = [s for s in strips[:6]] + [strips[9]]
    half = [s.resize((s.width // 2, s.height // 2), Image.LANCZOS) for s in pick]
    ov = Image.new("RGBA", (W // 2 * 2 + 12, (half[0].height + 12) * math.ceil(len(half) / 2)), (10, 10, 14, 255))
    for i, s in enumerate(half):
        ov.paste(s, ((i % 2) * (W // 2 + 12), (i // 2) * (s.height + 12)))
    ov.convert("RGB").save(dst / "00-overview.png", optimize=True)
    print("wrote", len(scenes), "scenes")


main()
