//! Glass Taskbar: turns the real Windows taskbar into a floating glass dock.
//!
//! Everything in this library is plain Rust that also builds on Linux, so the
//! tests and the preview pictures use the exact shape and drawing code that
//! the Windows app uses. The Windows side lives in `src/win` (Windows only).

pub mod geom;
pub mod layout;
pub mod overlay;
pub mod settings;
