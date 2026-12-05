//! Visual constants for ters.
//!
//! The editor intentionally uses a single, calm dark theme. All colours are
//! defined here so the rest of the UI never hard-codes a value.

use gpui::{Hsla, rgb, rgba};

/// Editor font size, in logical pixels.
pub const FONT_SIZE: f32 = 14.0;

/// Height of a single editor line, in logical pixels.
pub const LINE_HEIGHT: f32 = 21.0;

/// Number of columns a tab advances by.
pub const TAB_WIDTH: usize = 4;

/// Horizontal padding around the text area.
pub const PADDING_X: f32 = 12.0;

/// Vertical padding above the first line.
pub const PADDING_Y: f32 = 10.0;

/// A platform-appropriate monospace family.
#[cfg(target_os = "macos")]
pub const MONO_FONT: &str = "Menlo";

#[cfg(target_os = "windows")]
pub const MONO_FONT: &str = "Consolas";

#[cfg(all(unix, not(target_os = "macos")))]
pub const MONO_FONT: &str = "monospace";

/// A platform-appropriate UI family.
#[cfg(target_os = "macos")]
pub const UI_FONT: &str = ".SystemUIFont";

#[cfg(target_os = "windows")]
pub const UI_FONT: &str = "Segoe UI";

#[cfg(all(unix, not(target_os = "macos")))]
pub const UI_FONT: &str = "sans-serif";

#[derive(Clone)]
pub struct Theme {
    pub bg: Hsla,
    pub panel: Hsla,
    pub panel_alt: Hsla,
    pub text: Hsla,
    pub dim: Hsla,
    pub faint: Hsla,
    pub accent: Hsla,
    pub selection: Hsla,
    pub current_line: Hsla,
    pub gutter_text: Hsla,
    pub gutter_active: Hsla,
    pub border: Hsla,
    pub cursor: Hsla,
    pub find_match: Hsla,
    pub find_current: Hsla,
    pub hover: Hsla,
    pub scrollbar: Hsla,
    pub danger: Hsla,
    pub success: Hsla,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            bg: rgb(0x1e1e2e).into(),
            panel: rgb(0x181825).into(),
            panel_alt: rgb(0x11111b).into(),
            text: rgb(0xcdd6f4).into(),
            dim: rgb(0x9399b2).into(),
            faint: rgb(0x6c7086).into(),
            accent: rgb(0x89b4fa).into(),
            selection: rgba(0x585b7066).into(),
            current_line: rgb(0x252536).into(),
            gutter_text: rgb(0x585b70).into(),
            gutter_active: rgb(0xbac2de).into(),
            border: rgb(0x313244).into(),
            cursor: rgb(0xf5e0dc).into(),
            find_match: rgba(0xf9e2af33).into(),
            find_current: rgba(0xf9e2af77).into(),
            hover: rgb(0x313244).into(),
            scrollbar: rgba(0x585b7099).into(),
            danger: rgb(0xf38ba8).into(),
            success: rgb(0xa6e3a1).into(),
        }
    }
}
