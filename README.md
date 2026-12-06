# Ters

A small, cross-platform GUI text editor written in Rust with [GPUI](https://crates.io/crates/gpui).

`Ters` is deliberately simple: one window, one buffer, no plugins. It opens a file
from the command line, gives you the editing basics you expect from a desktop
editor, and stays out of the way.

```sh
ters .bashrc
```

## Features

- Open, create, save and save-as files with native file dialogs.
- Native macOS menus, plus an in-window File, Edit, Find, View and Help menu bar on Windows and Linux.
- About Ters dialog with the application version.
- Undo/redo with sensible typing groups.
- Cut, copy, paste and select-all using the system clipboard.
- Mouse selection, double-click word selection and triple-click line selection.
- Full keyboard navigation: characters, words, lines, pages and document ends.
- Selection-aware Tab / Shift+Tab indentation and automatic indentation on Enter.
- Find and replace, including replace-all.
- Go to line.
- Zoom in/out/reset.
- Optional word wrap from the View menu (with a checkmark when active), adapting to the editor pane's width.
- Live Markdown preview beside the editor, with a magnifying-glass toggle button.
- Line numbers, current-line highlight, selection highlight and match highlight.
- Horizontal and vertical scrolling for long lines and large files, with draggable scrollbars.
- UTF-8 with grapheme-aware cursor movement and IME composition support.
- Preserves the file's original LF/CRLF/CR line endings when saving.
- Unsaved-changes prompt before closing, creating a new buffer or opening another file.

Tabs are expanded to four spaces for display and insertion. Choose **View → Toggle
Word Wrap** (or press `Alt+Z`) to wrap long lines to the editor pane's width. A
checkmark appears beside the menu item while wrapping is on. Wrapping is off by
default; turn it off again to scroll long lines horizontally. Wrapping keeps the
document's original line numbers and does not insert line breaks into the saved text.

Click **Markdown preview** in the toolbar, choose **View → Toggle Markdown Preview**,
or press **Cmd/Ctrl+Shift+V** to show the rendered document on the right. Keep
editing on the left; the preview updates without saving. Click **Hide preview**
to return to the full-width editor. The two panes scroll independently, and the
toggle works for any buffer, including untitled documents.

The preview supports headings, bold/italic text, strikethrough, nested lists,
task checkboxes, blockquotes, code blocks, links, horizontal rules and tables.
HTTP, HTTPS and email links open in your default application. Images show their
alt text; embedded HTML is displayed literally. Code blocks use monospace text
without syntax highlighting.

## Build and run

```sh
cargo run -- path/to/file.txt
```

Build an optimized binary:

```sh
cargo build --release
./target/release/ters path/to/file.txt
```

Install it on your `PATH`:

```sh
cargo install --path .
ters path/to/file.txt
```

If the file does not exist, `ters` starts with an empty buffer and saves to that
path the first time you save. With no arguments it opens an untitled buffer.

### macOS application bundle

On macOS you can build a double-clickable `Ters.app` with a Dock icon:

```sh
./scripts/bundle-macos.sh
open dist/Ters.app
```

The bundle is written to `dist/Ters.app`; drag it into `/Applications` if you
want it alongside your other apps. To open a file with the bundled app from the
terminal, pass an absolute path:

```sh
open dist/Ters.app --args "$PWD/.bashrc"
```

The icon is generated from `assets/icon.svg`. If you edit the SVG, rebuild the
committed `assets/ters.icns` with:

```sh
./scripts/make-icns.sh
```

`make-icns.sh` needs `rsvg-convert` (from librsvg) or ImageMagick, plus the
macOS `iconutil`/`sips` tools. The bundle is ad-hoc code signed for local use and
is not notarized; to distribute it, sign with a Developer ID certificate and
notarize it with Apple.

### Platform notes

`ters` uses GPUI's native backends on macOS, Windows and Linux, so the usual GPUI
build requirements for your platform apply (for example, Xcode command-line tools
on macOS and the X11/Wayland development libraries on Linux). The binary is not
bundled as a `.app`, `.exe` installer or Linux package; `cargo install` is enough
for everyday command-line use.

On macOS, menus appear in the system menu bar, with File beside the `Ters`
application menu. The `Ters` menu contains About Ters and Quit. On Windows and
Linux, the menu bar appears at the top of the editor window. File provides New,
Open, Save, Save As, Close Window and Quit; these commands use the same
unsaved-changes prompts as the keyboard shortcuts. Help provides About Ters.
On Windows and Linux, `Alt+F` or `F10` opens the menu. Use arrow keys to navigate,
`Enter` to choose a command, or `Escape` to return to the editor.

## Keyboard shortcuts

On macOS use `Cmd`; on Windows and Linux use `Ctrl`.

| Action | Shortcut |
| --- | --- |
| New | `Cmd/Ctrl+N` |
| Open | `Cmd/Ctrl+O` |
| Save | `Cmd/Ctrl+S` |
| Save As | `Cmd/Ctrl+Shift+S` |
| Close window | `Cmd/Ctrl+W` |
| Quit | `Cmd/Ctrl+Q` |
| Undo / Redo | `Cmd/Ctrl+Z` / `Cmd/Ctrl+Shift+Z` |
| Select all | `Cmd/Ctrl+A` |
| Cut / Copy / Paste | `Cmd/Ctrl+X` / `C` / `V` |
| Find | `Cmd/Ctrl+F` |
| Find next / previous | `F3` / `Shift+F3` |
| Replace | `Cmd+Alt+F` (macOS), `Ctrl+H` |
| Go to line | `Cmd/Ctrl+G` |
| Zoom in / out / reset | `Cmd/Ctrl+=` / `-` / `0` |
| Toggle word wrap | `Alt+Z` |
| Toggle Markdown preview | `Cmd/Ctrl+Shift+V` |
| Move by word | `Alt+Left/Right` or `Ctrl+Left/Right` |
| Start/end of line | `Home` / `End` (or `Cmd+Left/Right`) |
| Start/end of document | `Cmd/Ctrl+Up/Down` (or `Cmd/Ctrl+Home/End`) |
| Select with movement | Hold `Shift` with any navigation key |
| Indent / outdent | `Tab` / `Shift+Tab` |
| Dismiss find, go-to or selection | `Escape` |

In the find bar, `Enter` moves to the next match, `Shift+Enter` moves to the
previous match, and `Tab` switches between the search and replacement fields.
The bar is not modal: click back into the document to keep editing while the
matches stay highlighted, or press `Cmd/Ctrl+F` again to return to the search
field. `Enter` in the go-to bar jumps to the line.

## Project layout

- `src/main.rs` — command-line handling, key bindings and window setup.
- `src/menus.rs` — shared menu commands and native macOS menu setup.
- `src/menu_bar.rs` — in-window menu bar for Windows and Linux.
- `src/editor.rs` — buffer, selection, undo history, find state, file I/O and IME.
- `src/view.rs` — status/find/goto bars, action handlers and the custom GPUI text element.
- `src/scrollbar.rs` — shared scrollbar geometry for rendering and mouse dragging.
- `src/markdown.rs` — cached Markdown parsing and native preview rendering.
- `src/actions.rs` — GPUI action definitions.
- `src/theme.rs` — colors, fonts and layout constants.
- `src/tests.rs` — behavioural tests driven through GPUI's test harness.
- `assets/icon.svg` — app icon source; `assets/ters.icns` is generated from it.
- `scripts/` — macOS icon generation and `.app` bundling scripts.

Run the tests with:

```sh
cargo test
```
