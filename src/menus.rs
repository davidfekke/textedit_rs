//! Shared commands for the native macOS menus and the Windows/Linux menu bar.

use gpui::{Menu, MenuItem};

use crate::actions::*;

pub fn editor_menus() -> Vec<Menu> {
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
                MenuItem::action("Toggle Word Wrap", ToggleWordWrap),
                MenuItem::action("Toggle Markdown Preview", ToggleMarkdownPreview),
                MenuItem::separator(),
                MenuItem::action("Zoom In", IncreaseFontSize),
                MenuItem::action("Zoom Out", DecreaseFontSize),
                MenuItem::action("Reset Zoom", ResetFontSize),
            ],
        },
    ]
}

pub fn native_menus() -> Vec<Menu> {
    let mut menus = Vec::new();
    // AppKit reserves the first menu for the application name. Without this,
    // File's commands appear under "ters" and there is no visible File menu.
    #[cfg(target_os = "macos")]
    menus.push(Menu {
        name: "ters".into(),
        items: vec![MenuItem::action("Quit ters", QuitApp)],
    });
    menus.extend(editor_menus());
    menus
}
