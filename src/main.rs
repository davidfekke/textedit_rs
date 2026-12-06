//! ters — a small cross-platform text editor built with GPUI.
//!
//! Usage:
//!     ters [OPTIONS] [FILE]
//!
//! The first non-option argument is opened in the editor. Relative paths are
//! resolved against the current working directory, so `ters .bashrc` edits the
//! file in the directory you launched from.

mod actions;
mod editor;
mod markdown;
#[cfg(any(not(target_os = "macos"), test))]
mod menu_bar;
mod menus;
mod mode;
mod scrollbar;
mod theme;
mod view;

#[cfg(test)]
mod tests;

use std::path::PathBuf;

use gpui::{
    App, AppContext, Application, Bounds, KeyBinding, WindowBounds, WindowOptions, px, size,
};

use crate::actions::*;
use crate::editor::{Editor, PendingAction};

#[cfg(target_os = "macos")]
fn set_macos_app_name(name: &str) {
    use objc::{class, msg_send, sel, sel_impl};
    unsafe {
        let c_name = std::ffi::CString::new(name).unwrap();
        let ns_string: *mut objc::runtime::Object =
            msg_send![class!(NSString), stringWithUTF8String: c_name.as_ptr()];
        let process_info: *mut objc::runtime::Object =
            msg_send![class!(NSProcessInfo), processInfo];
        let _: () = msg_send![process_info, setProcessName: ns_string];
    }
}

fn main() -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    set_macos_app_name(menus::APP_NAME);

    let mut path: Option<PathBuf> = None;
    let mut show_help = false;
    let mut show_version = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => show_help = true,
            "-V" | "--version" => show_version = true,
            "--" => {
                if let Some(next) = args.next() {
                    path = Some(PathBuf::from(next));
                }
                break;
            }
            _ if arg.starts_with('-') && arg != "-" => {
                eprintln!("ters: unknown option `{arg}`\n");
                show_help = true;
            }
            _ => path = Some(PathBuf::from(arg)),
        }
    }

    if show_help {
        print_help();
        return Ok(());
    }
    if show_version {
        println!("ters {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    Application::new().run(move |cx: &mut App| {
        cx.bind_keys(key_bindings());
        cx.set_menus(menus::native_menus());

        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1000.0), px(700.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            move |window, cx| {
                let (text, path) = load_initial(path.clone());
                let editor = cx.new(|cx| Editor::new(window, cx, text, path));

                let weak = editor.downgrade();
                window.on_window_should_close(cx, move |window, cx| {
                    let (dirty, allow_close) = weak
                        .read_with(cx, |editor, _| (editor.is_dirty(), editor.allow_close))
                        .unwrap_or((false, true));
                    if allow_close || !dirty {
                        return true;
                    }
                    weak.update(cx, |editor, cx| {
                        editor.confirm_unsaved(window, cx, PendingAction::Close);
                    })
                    .ok();
                    false
                });

                editor
            },
        )
        .unwrap();

        cx.activate(true);
    });

    Ok(())
}

fn load_initial(path: Option<PathBuf>) -> (String, Option<PathBuf>) {
    match path {
        Some(path) => {
            if path.is_file() {
                match std::fs::read_to_string(&path) {
                    Ok(text) => (text, Some(path)),
                    Err(error) => {
                        eprintln!("ters: could not read {}: {error}", path.display());
                        (String::new(), Some(path))
                    }
                }
            } else if path.exists() {
                eprintln!("ters: {} is not a regular file", path.display());
                (String::new(), None)
            } else {
                // A new file. Keep the path so Save writes there directly.
                (String::new(), Some(path))
            }
        }
        None => (String::new(), None),
    }
}

fn print_help() {
    println!(
        "ters {} — a small text editor built with GPUI\n\n\
         Usage:\n  \
         ters [OPTIONS] [FILE]\n\n\
         Arguments:\n  \
         FILE            File to open. If it does not exist it will be created on save.\n\n\
         Options:\n  \
         -h, --help      Print this help\n  \
         -V, --version   Print version\n",
        env!("CARGO_PKG_VERSION")
    );
}

fn key_bindings() -> Vec<KeyBinding> {
    let mut bindings = Vec::new();

    macro_rules! bind {
        ($context:expr, $($key:literal => $action:expr),* $(,)?) => {
            $(bindings.push(KeyBinding::new($key, $action, $context));)*
        };
    }

    #[cfg(any(not(target_os = "macos"), test))]
    bind!(None, "alt-f" => menu_bar::ToggleFileMenu, "f10" => menu_bar::ToggleFileMenu);

    // File / application.
    bind!(None, "cmd-q" => QuitApp, "ctrl-q" => QuitApp);
    bind!(None, "cmd-w" => CloseWindow, "ctrl-w" => CloseWindow);
    bind!(
        Some("Editor"),
        "cmd-n" => NewFile,
        "ctrl-n" => NewFile,
        "cmd-o" => OpenFile,
        "ctrl-o" => OpenFile,
        "cmd-s" => Save,
        "ctrl-s" => Save,
        "shift-cmd-s" => SaveAs,
        "shift-ctrl-s" => SaveAs,
    );

    // Edit.
    bind!(
        Some("Editor"),
        "cmd-z" => Undo,
        "ctrl-z" => Undo,
        "shift-cmd-z" => Redo,
        "shift-ctrl-z" => Redo,
        "ctrl-y" => Redo,
        "cmd-a" => SelectAll,
        "ctrl-a" => SelectAll,
        "cmd-c" => Copy,
        "ctrl-c" => Copy,
        "cmd-x" => Cut,
        "ctrl-x" => Cut,
        "cmd-v" => Paste,
        "ctrl-v" => Paste,
        "backspace" => Backspace,
        "delete" => DeleteForward,
        "enter" => InsertNewline,
        "tab" => InsertTab,
        "shift-tab" => Outdent,
    );

    // Navigation and selection.
    bind!(
        Some("Editor"),
        "left" => MoveLeft,
        "right" => MoveRight,
        "up" => MoveUp,
        "down" => MoveDown,
        "shift-left" => SelectLeft,
        "shift-right" => SelectRight,
        "shift-up" => SelectUp,
        "shift-down" => SelectDown,
        "alt-left" => WordLeft,
        "alt-right" => WordRight,
        "ctrl-left" => WordLeft,
        "ctrl-right" => WordRight,
        "shift-alt-left" => SelectWordLeft,
        "shift-alt-right" => SelectWordRight,
        "shift-ctrl-left" => SelectWordLeft,
        "shift-ctrl-right" => SelectWordRight,
        "home" => LineStart,
        "end" => LineEnd,
        "shift-home" => SelectLineStart,
        "shift-end" => SelectLineEnd,
        "cmd-left" => LineStart,
        "cmd-right" => LineEnd,
        "shift-cmd-left" => SelectLineStart,
        "shift-cmd-right" => SelectLineEnd,
        "cmd-up" => DocStart,
        "cmd-down" => DocEnd,
        "ctrl-up" => DocStart,
        "ctrl-down" => DocEnd,
        "cmd-home" => DocStart,
        "cmd-end" => DocEnd,
        "ctrl-home" => DocStart,
        "ctrl-end" => DocEnd,
        "shift-cmd-up" => SelectDocStart,
        "shift-cmd-down" => SelectDocEnd,
        "shift-ctrl-up" => SelectDocStart,
        "shift-ctrl-down" => SelectDocEnd,
        "shift-cmd-home" => SelectDocStart,
        "shift-cmd-end" => SelectDocEnd,
        "shift-ctrl-home" => SelectDocStart,
        "shift-ctrl-end" => SelectDocEnd,
        "pageup" => PageUp,
        "pagedown" => PageDown,
        "shift-pageup" => SelectPageUp,
        "shift-pagedown" => SelectPageDown,
        "alt-up" => ScrollLineUp,
        "alt-down" => ScrollLineDown,
    );

    // Finding.
    bind!(
        Some("Editor"),
        "cmd-f" => Find,
        "ctrl-f" => Find,
        "cmd-alt-f" => Replace,
        "ctrl-h" => Replace,
        "f3" => FindNext,
        "shift-f3" => FindPrev,
        "cmd-g" => GoToLine,
        "ctrl-g" => GoToLine,
        "escape" => Dismiss,
    );

    // View.
    bind!(
        Some("Editor"),
        "cmd-=" => IncreaseFontSize,
        "ctrl-=" => IncreaseFontSize,
        "cmd--" => DecreaseFontSize,
        "ctrl--" => DecreaseFontSize,
        "cmd-0" => ResetFontSize,
        "ctrl-0" => ResetFontSize,
        "shift-cmd-v" => ToggleMarkdownPreview,
        "shift-ctrl-v" => ToggleMarkdownPreview,
        "alt-z" => ToggleWordWrap,
    );

    // Mode-friendly extras.
    bind!(
        Some("Editor"),
        "ctrl-k" => KillLine,
        "ctrl-u" => Yank,
    );

    bindings
}
