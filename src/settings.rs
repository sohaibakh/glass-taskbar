//! What the user picked in the tray menu. Saved as JSON in
//! `%APPDATA%\GlassTaskbar\settings.json`.

use serde::{Deserialize, Serialize};

/// How the taskbar's background looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Look {
    /// Frosted glass: the desktop shows through, blurred, with a light tint.
    Glass,
    /// Windows' acrylic: a stronger frosted look with grain.
    Acrylic,
    /// See-through, no blur.
    Clear,
    /// A see-through tint, no blur.
    Tinted,
    /// Leave the background as Windows draws it.
    Windows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tint {
    Graphite,
    Black,
    White,
    Blue,
    Violet,
    Teal,
    Pink,
    Amber,
}

impl Tint {
    pub const ALL: [Tint; 8] = [Tint::Graphite, Tint::Black, Tint::White, Tint::Blue, Tint::Violet, Tint::Teal, Tint::Pink, Tint::Amber];
    pub fn name(self) -> &'static str {
        match self {
            Tint::Graphite => "Graphite",
            Tint::Black => "Black",
            Tint::White => "White",
            Tint::Blue => "Blue",
            Tint::Violet => "Violet",
            Tint::Teal => "Teal",
            Tint::Pink => "Pink",
            Tint::Amber => "Amber",
        }
    }
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Tint::Graphite => [32, 33, 38],
            Tint::Black => [0, 0, 0],
            Tint::White => [240, 242, 248],
            Tint::Blue => [28, 62, 140],
            Tint::Violet => [78, 48, 140],
            Tint::Teal => [16, 96, 100],
            Tint::Pink => [140, 38, 92],
            Tint::Amber => [140, 88, 18],
        }
    }
    pub fn is_light(self) -> bool {
        self == Tint::White
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Strength {
    Light,
    Medium,
    Strong,
}

impl Strength {
    /// Alpha of the tint colour over the blurred or clear background.
    pub fn alpha(self) -> u8 {
        match self {
            Strength::Light => 0x28,
            Strength::Medium => 0x66,
            Strength::Strong => 0xB0,
        }
    }
}

/// The outline of the taskbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shape {
    /// Windows' normal full-width bar.
    Attached,
    /// Full width, lifted off the screen edges, with round corners.
    Floating,
    /// Like a Mac dock: a pill around the app icons, and a small pill for
    /// the tray and clock.
    Dock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Corners {
    Square,
    Soft,
    Round,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Gap {
    None,
    Small,
    Large,
}

impl Gap {
    /// Logical pixels between the bar and the screen edge.
    pub fn px(self) -> f32 {
        match self {
            Gap::None => 0.0,
            Gap::Small => 5.0,
            Gap::Large => 10.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub look: Look,
    pub tint: Tint,
    pub strength: Strength,
    pub shape: Shape,
    pub corners: Corners,
    pub gap: Gap,
    /// Put the app icons in the middle of the bar.
    pub centre_icons: bool,
    /// Hide the taskbar until the mouse touches the screen edge.
    pub auto_hide: bool,
    /// The soft rim and shadow drawn around the bar.
    pub glass_edge: bool,
    /// Turn the bar solid while a window is maximised on its screen.
    pub solid_when_maximised: bool,
    /// Turned off from the menu: the taskbar is back to normal until turned on.
    pub paused: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            look: Look::Glass,
            tint: Tint::Graphite,
            strength: Strength::Medium,
            shape: Shape::Dock,
            corners: Corners::Round,
            gap: Gap::Small,
            centre_icons: true,
            auto_hide: false,
            glass_edge: true,
            solid_when_maximised: false,
            paused: false,
        }
    }
}

impl Settings {
    pub fn from_json(text: &str) -> Settings {
        serde_json::from_str(text).unwrap_or_default()
    }
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

/// Values the app changed in Windows' own settings, written before the change
/// so they can be put back on quit, or on the next start after a crash.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Restore {
    /// True once we changed Windows 11's icon alignment (TaskbarAl).
    pub taskbar_al_saved: bool,
    /// Its value before; None means the value didn't exist.
    pub taskbar_al: Option<u32>,
    /// Whether the taskbar was set to auto-hide before we changed it.
    pub auto_hide: Option<bool>,
}

impl Restore {
    pub fn is_empty(&self) -> bool {
        !self.taskbar_al_saved && self.auto_hide.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_defaults() {
        let s = Settings { tint: Tint::Teal, shape: Shape::Floating, ..Settings::default() };
        assert_eq!(Settings::from_json(&s.to_json()), s);
        assert_eq!(Settings::from_json("not json"), Settings::default());
        // Missing fields fall back to defaults.
        let p = Settings::from_json(r#"{"look":"Clear"}"#);
        assert_eq!(p.look, Look::Clear);
        assert_eq!(p.shape, Shape::Dock);
    }

    #[test]
    fn restore_records() {
        let mut r = Restore::default();
        assert!(r.is_empty());
        r.taskbar_al_saved = true;
        let back: Restore = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(back, r);
        assert!(!back.is_empty());
    }
}
