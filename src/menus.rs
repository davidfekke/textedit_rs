//! Shared commands for the native macOS menus and the Windows/Linux menu bar.

use gpui::{Menu, MenuItem};

use crate::actions::*;

/// Capitalized application name used by the GUI. The command-line binary stays
/// `ters`.
pub const APP_NAME: &str = "Ters";

#[cfg(any(not(target_os = "macos"), test))]
pub fn editor_menus() -> Vec<Menu> {
    editor_menus_with_word_wrap(false)
}

/// The shared editor menus, with a checkmark shown beside Word Wrap when it is
/// active. GPUI's `MenuItem` has no checked state, so the checkmark is part of
/// the item's title.
pub fn editor_menus_with_word_wrap(word_wrap: bool) -> Vec<Menu> {
    let word_wrap_name = if word_wrap {
        "✓ Toggle Word Wrap"
    } else {
        "Toggle Word Wrap"
    };
    vec![
        Menu {
            name: "File".into(),
            items: vec![
                MenuItem::action("New", NewFile),
                MenuItem::action("Open…", OpenFile),
                MenuItem::separator(),
                MenuItem::action("Save", Save),
                MenuItem::action("Save As…", SaveAs),
                MenuItem::separator(),
                MenuItem::action("Close Window", CloseWindow),
                MenuItem::action("Quit", QuitApp),
            ],
        },
        Menu {
            name: "Edit".into(),
            items: vec![
                MenuItem::action("Undo", Undo),
                MenuItem::action("Redo", Redo),
                MenuItem::separator(),
                MenuItem::action("Cut", Cut),
                MenuItem::action("Copy", Copy),
                MenuItem::action("Paste", Paste),
                MenuItem::separator(),
                MenuItem::action("Select All", SelectAll),
            ],
        },
        Menu {
            name: "Find".into(),
            items: vec![
                MenuItem::action("Find…", Find),
                MenuItem::action("Find Next", FindNext),
                MenuItem::action("Find Previous", FindPrev),
                MenuItem::separator(),
                MenuItem::action("Replace…", Replace),
                MenuItem::action("Go to Line…", GoToLine),
            ],
        },
        Menu {
            name: "View".into(),
            items: vec![
                MenuItem::action(word_wrap_name, ToggleWordWrap),
                MenuItem::action("Toggle Markdown Preview", ToggleMarkdownPreview),
                MenuItem::separator(),
                MenuItem::action("Zoom In", IncreaseFontSize),
                MenuItem::action("Zoom Out", DecreaseFontSize),
                MenuItem::action("Reset Zoom", ResetFontSize),
            ],
        },
        Menu {
            name: "Mode".into(),
            items: vec![
                MenuItem::action("Standard", SetStandardMode),
                MenuItem::action("Vim", SetVimMode),
                MenuItem::action("Emacs", SetEmacsMode),
                MenuItem::action("Nano", SetNanoMode),
            ],
        },
    ]
}

pub fn native_menus() -> Vec<Menu> {
    native_menus_with_word_wrap(false)
}

pub fn native_menus_with_word_wrap(word_wrap: bool) -> Vec<Menu> {
    let mut menus = Vec::new();
    // AppKit reserves the first menu for the application name. Without this,
    // File's commands appear under "Ters" and there is no visible File menu.
    #[cfg(target_os = "macos")]
    menus.push(Menu {
        name: APP_NAME.into(),
        items: vec![
            MenuItem::action(format!("About {APP_NAME}"), ShowAbout),
            MenuItem::separator(),
            MenuItem::action(format!("Quit {APP_NAME}"), QuitApp),
        ],
    });
    menus.extend(editor_menus_with_word_wrap(word_wrap));
    menus
}
