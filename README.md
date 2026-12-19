# Glass Taskbar 1.0

Glass Taskbar is a small Windows app, written in Rust, that restyles your real Windows taskbar so it looks more like a Mac dock. It does not replace the taskbar. Your Start button, search, pinned apps, tray and clock keep working exactly as before. The app changes how the bar is shaped and drawn.

It uses very little: no injection into Explorer, no drivers, no services. It waits for Windows to tell it that something changed, and otherwise looks at the taskbar only every few seconds.

## What it does

- **Dock shape (default):** the bar becomes separate rounded pills, one around your app icons and one around the tray and clock, floating a few pixels above the screen edge, like a Mac dock.
- **Floating bar:** one rounded bar with a gap around it.
- **Attached:** the normal full-width bar, just with the new look.
- **Looks:** frosted glass, acrylic, clear, tinted, or Windows' own look.
- **Colours:** graphite, black, white, blue, violet, teal, pink or amber, at three strengths.
- **Corners:** square, soft or fully round. **Gap:** none, small or large.
- **Glass edge and shadow:** a thin light rim and soft shadow drawn around each pill, which also smooths the corners.
- **App icons in the middle:** on Windows 11 this uses Windows' own "centre" setting; on Windows 10 the app moves the icons itself.
- **Hide the taskbar until I point at it:** turns on Windows' own auto-hide, like the Mac dock.
- **Go solid while a window is maximised** (under Look): makes the bar solid when an app fills the screen.

Everything is in the menu of the app's tray icon (near the clock). Right-click or left-click it.

## Running it

1. Copy `GlassTaskbar.exe` anywhere, for example your Documents folder.
2. Double-click it. Windows SmartScreen will probably say it doesn't recognise the app, because the file isn't signed. Click **More info**, then **Run anyway**.
3. The taskbar changes within a second. A glass-pill icon appears in the tray.
4. If you want it every time you sign in, tick **Start with Windows** in its menu.

Running the exe a second time just opens the menu of the copy that's already running.

## Turning it off and getting the normal taskbar back

- **Quit and put the taskbar back** (in the tray menu) undoes everything: the shape, the look, the centred icons, auto-hide, and the Windows settings it changed. Then it closes.
- **Turn off for now** puts the normal taskbar back but keeps the app in the tray, so you can turn it back on with one click.
- Signing out or shutting down also puts the taskbar back first.
- If the app is ever closed by force (for example from Task Manager), the shape stays until Explorer redraws the bar. Restart Windows Explorer from Task Manager, or sign out and in. Windows settings it changed (centred icons, auto-hide) are remembered in a small file and put back the next time you start the app, or when you start it and choose Quit.
- To remove it completely: quit it, untick **Start with Windows** first if you ticked it, and delete the exe. Its settings are in `%APPDATA%\GlassTaskbar`, which you can delete too.

## What it changes on your PC

- The taskbar window's shape and background effect, only while it runs.
- On Windows 11, Windows' "Taskbar alignment" setting, if you leave icons in the middle on and your bar was set to the left. The old value is saved and put back on quit.
- Windows' "Automatically hide the taskbar" setting, only if you turn that option on. It is put back on quit.
- If you tick Start with Windows, a "Glass Taskbar" entry under your user's Run key. Unticking removes it.
- Its own `settings.json` and `restore.json` in `%APPDATA%\GlassTaskbar`.

## Windows 11 notes

Windows 11's taskbar paints its own background on top of the effect apps can set, so the frosted glass and the colour tint may look faint, or you may see Windows' own colour instead. The dock shape, the rounded pills, the gap and the glass edge work on both Windows 10 and 11. Setting Windows to dark mode and turning on transparency effects (Settings, Personalisation, Colours) usually gives the best result.

## Known limits

- The pills are cut with Windows' window regions, which can't be anti-aliased, so the glass edge is drawn over the corners to smooth them. With the glass edge turned off, the corners look a little stepped.
- When you open or close apps, the dock pill takes a moment (well under a second) to grow or shrink.
- On Windows 10, centred icons may jump briefly when Explorer rearranges its buttons.
- With multiple monitors, each taskbar is restyled separately.
- Vertical taskbars (on the left or right) use the floating bar shape.

## Building from source

You need Rust. On Windows:

```
cargo build --release
```

From Linux, with mingw-w64 installed:

```
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu --bin glass-taskbar
```

`cargo test --lib` runs the layout and settings tests on any system. `cargo run --bin preview -- <dir>` writes the shapes used for the mock-up pictures, and `tools/compose.py` paints them.

## How it works, briefly

- `src/layout.rs` works out where the icons are and which pills to draw.
- `src/overlay.rs` draws the glass edge and shadow.
- `src/win/shell.rs` applies the shape (`SetWindowRgn`), the look (`SetWindowCompositionAttribute`) and the centring, and undoes them.
- `src/win/mod.rs` runs the tray menu, listens for taskbar and window changes, and keeps the edge window above the bar.
- Icon positions come from Windows UI Automation, so nothing is injected into Explorer.

## About the pictures

The pictures in `screenshots` are mock-ups painted from the app's own layout code on a made-up desktop, not screenshots from a real PC. They show the shapes and looks the app makes; the real colours depend on your wallpaper and Windows version.

## Download

[**GlassTaskbar.exe**](downloads/GlassTaskbar.exe) (784K). Download it on Windows and run it. If SmartScreen warns you, choose More info, then Run anyway.
