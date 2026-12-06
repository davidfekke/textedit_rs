//! Rendering for ters.
//!
//! The text area is a custom GPUI `Element`. Painting it ourselves gives us
//! precise control over the gutter, selection, find highlights, cursor and
//! scrolling while still using GPUI's platform text shaping.

use gpui::{
    App, Bounds, Context, CursorStyle, Element, ElementId, ElementInputHandler, GlobalElementId,
    Hitbox, HitboxBehavior, IntoElement, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PaintQuad, PathBuilder, Pixels, Point, Render, ScrollDelta, ScrollWheelEvent,
    SharedString, Size, Style, Window, canvas, div, fill, point, prelude::*, px, relative, rgba,
    size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    actions::*,
    editor::{Editor, FindField, LineGeom, PendingAction, build_display},
    scrollbar::{Scrollbar, ScrollbarAxis, ScrollbarDrag},
    theme::{FONT_SIZE, MONO_FONT, PADDING_X, PADDING_Y, Theme, UI_FONT},
};

// ----------------------------------------------------------------------------
// Small UI helpers
// ----------------------------------------------------------------------------

/// Draw the icon directly so it works without platform-specific glyphs or assets.
fn magnifying_glass(color: gpui::Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let at = |x, y| bounds.origin + point(px(x), px(y));
            let mut path = PathBuilder::stroke(px(1.5));
            path.move_to(at(11.5, 6.5));
            path.arc_to(point(px(5.0), px(5.0)), px(0.0), false, true, at(1.5, 6.5));
            path.arc_to(point(px(5.0), px(5.0)), px(0.0), false, true, at(11.5, 6.5));
            path.move_to(at(10.0, 10.0));
            path.line_to(at(15.0, 15.0));
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .size(px(17.0))
    .flex_shrink_0()
}

macro_rules! bar_button {
    ($cx:expr, $theme:expr, $id:expr, $label:expr, $action:expr) => {{
        let dim = $theme.dim;
        let text = $theme.text;
        let hover = $theme.hover;
        div()
            .id($id)
            .px_2()
            .py_1()
            .rounded_md()
            .text_size(px(11.0))
            .text_color(dim)
            .cursor_pointer()
            .hover(move |style| style.bg(hover).text_color(text))
            .on_click($cx.listener(move |this, _, window, cx| {
                this.dispatch($action, window, cx);
            }))
            .child($label)
    }};
}

macro_rules! with_editor_actions {
    ($el:expr, $cx:expr, [$($method:ident),* $(,)?]) => {
        $el $(.on_action($cx.listener(Self::$method)))*
    };
}

// ----------------------------------------------------------------------------
// Root view
// ----------------------------------------------------------------------------

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_window_title(&self.window_title());
        window.set_window_edited(self.is_dirty());

        let theme = self.theme.clone();
        let focus_handle = self.focus_handle.clone();
        let editor = cx.entity();
        let font_size = self.font_size;
        let line_height = self.line_height;

        let mut root = div()
            .id("ters-root")
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .bg(theme.bg)
            .text_color(theme.text)
            .font_family(UI_FONT)
            .text_size(px(13.0));

        // GPUI installs a native menu bar only on macOS. Exercise the portable
        // bar in tests as well, so its input behavior is checked on every host.
        #[cfg(any(not(target_os = "macos"), test))]
        {
            root = root
                .on_action(
                    cx.listener(|this, _: &crate::menu_bar::ToggleFileMenu, window, cx| {
                        this.menu_bar
                            .update(cx, |bar, cx| bar.toggle_file_menu(window, cx));
                    }),
                )
                .child(self.menu_bar.clone());
        }

        root = root.child(self.render_toolbar(&theme, cx));

        if self.find.open {
            root = root.child(self.render_find_bar(&theme, cx));
        }
        if self.goto.is_some() {
            root = root.child(self.render_goto_bar(&theme, cx));
        }

        let editor_area = div()
            .id("editor-area")
            .debug_selector(|| "editor-area".into())
            .flex_1()
            .min_w_0()
            .h_full()
            .relative()
            .overflow_hidden()
            .bg(theme.bg)
            .font_family(MONO_FONT)
            .text_size(font_size)
            .line_height(line_height)
            .text_color(theme.text)
            .cursor(CursorStyle::IBeam)
            .key_context("Editor")
            .track_focus(&focus_handle)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_scroll_wheel(cx.listener(Self::on_scroll_wheel))
            .child(EditorElement { editor });

        let editor_area = with_editor_actions!(
            editor_area,
            cx,
            [
                on_new,
                on_open,
                on_save,
                on_save_as,
                on_close_window,
                on_quit,
                on_about,
                on_undo,
                on_redo,
                on_select_all,
                on_copy,
                on_cut,
                on_paste,
                on_backspace,
                on_delete_forward,
                on_insert_newline,
                on_insert_tab,
                on_outdent,
                on_move_left,
                on_move_right,
                on_move_up,
                on_move_down,
                on_select_left,
                on_select_right,
                on_select_up,
                on_select_down,
                on_word_left,
                on_word_right,
                on_select_word_left,
                on_select_word_right,
                on_line_start,
                on_line_end,
                on_select_line_start,
                on_select_line_end,
                on_doc_start,
                on_doc_end,
                on_select_doc_start,
                on_select_doc_end,
                on_page_up,
                on_page_down,
                on_select_page_up,
                on_select_page_down,
                on_find,
                on_find_next,
                on_find_prev,
                on_replace,
                on_replace_next,
                on_replace_all,
                on_goto_line,
                on_dismiss,
                on_increase_font,
                on_decrease_font,
                on_reset_font,
                on_toggle_word_wrap,
                on_toggle_markdown_preview,
                on_scroll_line_up,
                on_scroll_line_down,
                on_scroll_page_up,
                on_scroll_page_down,
                on_set_standard_mode,
                on_set_vim_mode,
                on_set_emacs_mode,
                on_set_nano_mode,
                on_kill_line,
                on_yank,
            ]
        );

        let mut panes = div()
            .flex()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(editor_area);
        if self.markdown.open {
            panes = panes.child(self.markdown.render(&self.text, &theme, font_size));
        }

        let root = root.child(panes).child(self.render_status_bar(&theme, cx));
        if self.about_open {
            root.child(self.render_about(&theme, cx))
        } else {
            root
        }
    }
}

impl Editor {
    fn render_about(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("about-overlay")
            .debug_selector(|| "about-overlay".into())
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000099))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_about(window, cx)),
            )
            .child(
                div()
                    .id("about-dialog")
                    .debug_selector(|| "about-dialog".into())
                    .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                    .w(px(420.0))
                    .p_6()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .text_center()
                    .bg(theme.panel)
                    .border_1()
                    .border_color(theme.border)
                    .rounded_lg()
                    .shadow_lg()
                    .child(
                        div()
                            .text_size(px(30.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme.text)
                            .child(crate::menus::APP_NAME),
                    )
                    .child(
                        div()
                            .text_color(theme.accent)
                            .child(format!("Version {}", env!("CARGO_PKG_VERSION"))),
                    )
                    .child(
                        div()
                            .text_color(theme.dim)
                            .child("A small text editor built with GPUI."),
                    )
                    .child(
                        div()
                            .mt_3()
                            .text_size(px(12.0))
                            .text_color(theme.faint)
                            .child("Free and open source under the MIT license."),
                    )
                    .child(
                        div()
                            .id("about-close")
                            .debug_selector(|| "about-close".into())
                            .mt_4()
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(theme.hover)
                            .text_color(theme.text)
                            .cursor_pointer()
                            .hover(move |style| style.bg(theme.border))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_about(window, cx);
                            }))
                            .child("Close"),
                    ),
            )
    }

    fn render_toolbar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.markdown.open;
        let color = if active { theme.accent } else { theme.dim };
        div()
            .flex()
            .items_center()
            .justify_between()
            .flex_shrink_0()
            .px_3()
            .py_1()
            .bg(theme.panel)
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme.dim)
                    .child("Editor"),
            )
            .child(
                div()
                    .id("toggle-markdown-preview")
                    .debug_selector(|| "toggle-markdown-preview".into())
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .text_size(px(12.0))
                    .text_color(color)
                    .cursor_pointer()
                    .when(active, |button| button.bg(theme.hover))
                    .hover(|style| style.bg(theme.hover))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.dispatch(ToggleMarkdownPreview, window, cx);
                    }))
                    .child(magnifying_glass(color))
                    .child(if active {
                        "Hide preview"
                    } else {
                        "Markdown preview"
                    }),
            )
    }

    fn dispatch<A: gpui::Action + 'static>(
        &mut self,
        action: A,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle);
        window.dispatch_action(Box::new(action), cx);
    }

    /// True when typing should edit the document rather than the find/goto bars.
    fn buffer_has_input_focus(&self) -> bool {
        self.goto.is_none() && !(self.find.open && self.find.focused)
    }

    fn render_status_bar(&self, theme: &Theme, _cx: &mut Context<Self>) -> impl IntoElement {
        let (line, col) = self.line_col(self.cursor);
        let selection = self.selection_range();
        let selected_chars = if selection.is_empty() {
            0
        } else {
            self.text[selection].chars().count()
        };
        let status = self.status_line();

        let mut left = div()
            .flex()
            .items_center()
            .gap_3()
            .child(div().text_color(theme.dim).child(self.display_name()))
            .child(div().child(format!("{} · UTF-8", self.line_ending_name())));

        if let Some((message, error)) = status {
            left = left.child(
                div()
                    .text_color(if error { theme.danger } else { theme.success })
                    .child(message),
            );
        }

        let right = div()
            .flex()
            .items_center()
            .gap_3()
            .child(div().text_color(theme.accent).child(self.editing_mode_label()))
            .child(div().child(if selected_chars > 0 {
                format!("{selected_chars} selected")
            } else {
                String::new()
            }))
            .child(div().child(format!("Ln {}, Col {}", line + 1, col + 1)))
            .child(div().child(format!("{} lines", self.line_count())));

        div()
            .flex()
            .items_center()
            .justify_between()
            .px_3()
            .py_1()
            .bg(theme.panel)
            .border_t_1()
            .border_color(theme.border)
            .text_size(px(11.0))
            .text_color(theme.faint)
            .child(left)
            .child(right)
    }

    fn line_ending_name(&self) -> &'static str {
        match self.line_ending {
            "\r\n" => "CRLF",
            "\r" => "CR",
            _ => "LF",
        }
    }

    fn render_find_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let count = if self.find.matches.is_empty() {
            0
        } else {
            self.find.current + 1
        };
        let total = self.find.matches.len();

        let mut bar = div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_2()
            .bg(theme.panel_alt)
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(12.0))
            .child(div().text_color(theme.dim).child("Find"))
            .child(self.render_find_field(theme, cx, FindField::Query, &self.find.query, "Search…"))
            .child(
                div()
                    .text_color(theme.faint)
                    .child(format!("{count}/{total}")),
            )
            .child(bar_button!(cx, theme, "find-prev", "Prev", FindPrev))
            .child(bar_button!(cx, theme, "find-next", "Next", FindNext));

        if self.find.replace_open {
            bar = bar
                .child(div().text_color(theme.dim).child("Replace"))
                .child(self.render_find_field(
                    theme,
                    cx,
                    FindField::Replacement,
                    &self.find.replacement,
                    "Replace with…",
                ))
                .child(bar_button!(
                    cx,
                    theme,
                    "replace-one",
                    "Replace",
                    ReplaceNext
                ))
                .child(bar_button!(cx, theme, "replace-all", "All", ReplaceAll));
        }

        bar.child(div().flex_1())
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme.faint)
                    .child(if self.find.focused {
                        "Enter next · Shift+Enter prev · Esc close"
                    } else {
                        "Click a field to search · Esc close"
                    }),
            )
            .child(bar_button!(cx, theme, "find-close", "×", Dismiss))
    }

    fn render_find_field(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
        field: FindField,
        value: &str,
        placeholder: &'static str,
    ) -> impl IntoElement {
        let active = self.find.focused && self.find.active_field == field;
        let border = if active { theme.accent } else { theme.border };
        let color = if value.is_empty() {
            theme.faint
        } else {
            theme.text
        };
        let label = if value.is_empty() {
            placeholder.to_string()
        } else {
            value.to_string()
        };

        let mut container = div()
            .flex()
            .items_center()
            .w(px(220.0))
            .px_2()
            .py_1()
            .rounded_md()
            .bg(theme.panel)
            .border_1()
            .border_color(border)
            .font_family(MONO_FONT)
            .text_size(px(12.0))
            .text_color(color)
            .child(label);

        if active {
            container = container.child(div().w(px(1.0)).h(px(14.0)).bg(theme.accent));
        }

        container.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                this.find.focused = true;
                this.find.active_field = field;
                window.focus(&this.focus_handle);
                cx.notify();
            }),
        )
    }

    fn render_goto_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let value = self.goto.clone().unwrap_or_default();
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_2()
            .bg(theme.panel_alt)
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(12.0))
            .child(div().text_color(theme.dim).child("Go to line"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .w(px(120.0))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(theme.panel)
                    .border_1()
                    .border_color(theme.accent)
                    .font_family(MONO_FONT)
                    .text_color(if value.is_empty() {
                        theme.faint
                    } else {
                        theme.text
                    })
                    .child(if value.is_empty() {
                        "Line number…".to_string()
                    } else {
                        value
                    })
                    .child(div().w(px(1.0)).h(px(14.0)).bg(theme.accent)),
            )
            .child(bar_button!(cx, theme, "goto-go", "Go", InsertNewline))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme.faint)
                    .child("Enter to jump · Esc to cancel"),
            )
    }
}

// ----------------------------------------------------------------------------
// Action handlers
// ----------------------------------------------------------------------------

impl Editor {
    fn on_new(&mut self, _: &NewFile, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_unsaved(window, cx, PendingAction::New);
    }

    fn on_open(&mut self, _: &OpenFile, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing_mode == crate::mode::EditingMode::Nano {
            // Nano: Ctrl-O is "Write Out" (save).
            self.save(window, cx);
        } else {
            self.confirm_unsaved(window, cx, PendingAction::Open);
        }
    }

    fn on_save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        self.save(window, cx);
    }

    fn on_save_as(&mut self, _: &SaveAs, window: &mut Window, cx: &mut Context<Self>) {
        self.save_as(window, cx);
    }

    fn on_close_window(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_unsaved(window, cx, PendingAction::Close);
    }

    fn on_quit(&mut self, _: &QuitApp, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_unsaved(window, cx, PendingAction::Quit);
    }

    fn on_about(&mut self, _: &ShowAbout, window: &mut Window, cx: &mut Context<Self>) {
        self.about_open = true;
        window.focus(&self.focus_handle);
        cx.notify();
    }

    fn close_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.about_open {
            self.about_open = false;
            window.focus(&self.focus_handle);
            cx.notify();
        }
    }

    fn on_undo(&mut self, _: &Undo, _window: &mut Window, cx: &mut Context<Self>) {
        self.undo(cx);
    }

    fn on_redo(&mut self, _: &Redo, _window: &mut Window, cx: &mut Context<Self>) {
        if self.editing_mode == crate::mode::EditingMode::Emacs {
            // Emacs: Ctrl-Y is yank (paste).
            self.paste(cx);
        } else {
            self.redo(cx);
        }
    }

    fn on_select_all(&mut self, _: &SelectAll, _window: &mut Window, cx: &mut Context<Self>) {
        match self.editing_mode {
            crate::mode::EditingMode::Emacs | crate::mode::EditingMode::Nano => {
                // Emacs/Nano: Ctrl-A moves to beginning of line.
                self.move_line_start(false, cx);
            }
            crate::mode::EditingMode::Vim => {
                // In Vim, ignore select-all binding (visual mode uses other keys).
                if self.vim.mode == crate::mode::VimMode::Insert {
                    self.select_all(cx);
                }
            }
            crate::mode::EditingMode::Standard => self.select_all(cx),
        }
    }

    fn on_copy(&mut self, _: &Copy, _window: &mut Window, cx: &mut Context<Self>) {
        self.copy(cx);
    }

    fn on_cut(&mut self, _: &Cut, _window: &mut Window, cx: &mut Context<Self>) {
        self.cut(cx);
    }

    fn on_paste(&mut self, _: &Paste, _window: &mut Window, cx: &mut Context<Self>) {
        if self.find.open && self.find.focused {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                let text = text.replace(['\n', '\r'], " ");
                self.find_input(&text, cx);
            }
        } else if self.goto.is_some() {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                let digits: String = text.chars().filter(char::is_ascii_digit).collect();
                self.goto_input(&digits, cx);
            }
        } else {
            self.paste(cx);
        }
    }

    fn on_backspace(&mut self, _: &Backspace, _window: &mut Window, cx: &mut Context<Self>) {
        if self.goto.is_some() {
            self.goto_backspace(cx);
        } else if self.find.open && self.find.focused {
            self.find_backspace(cx);
        } else if self.vim_command_backspace(cx) {
            // handled
        } else if self.editing_mode == crate::mode::EditingMode::Vim
            && self.vim.mode != crate::mode::VimMode::Insert
        {
            // In Vim normal/visual, backspace moves left (common behavior).
            self.move_left(false, cx);
        } else {
            self.backspace(cx);
        }
    }

    fn on_delete_forward(
        &mut self,
        _: &DeleteForward,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.buffer_has_input_focus() {
            self.delete_forward(cx);
        }
    }

    fn on_insert_newline(
        &mut self,
        _: &InsertNewline,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.goto.is_some() {
            self.goto_commit(cx);
        } else if self.find.open && self.find.focused {
            if self.find.active_field == FindField::Query {
                self.find_next(cx);
            } else {
                self.replace_current(cx);
            }
        } else if self.editing_mode == crate::mode::EditingMode::Vim {
            match self.vim.mode {
                crate::mode::VimMode::Command => {
                    // execute command
                    let cmd = self.vim.command_line.trim().to_string();
                    match cmd.as_str() {
                        "w" => {
                            // Can't save without window here; prompt user to use normal save.
                            self.set_status("Use Save (Ctrl+S / Cmd+S)".to_string(), false);
                            self.vim_enter_normal(cx);
                        }
                        "q" => {
                            self.set_status("Use Close Window (Ctrl+W / Cmd+W)".to_string(), false);
                            self.vim_enter_normal(cx);
                        }
                        "wq" | "x" => {
                            self.set_status("Use Save then Close Window".to_string(), false);
                            self.vim_enter_normal(cx);
                        }
                        "q!" => {
                            self.allow_close = true;
                            self.set_status("Force-close enabled for next close".to_string(), false);
                            self.vim_enter_normal(cx);
                        }
                        "" => self.vim_enter_normal(cx),
                        _ => {
                            self.set_status(format!("Unknown command: :{}", cmd), true);
                            self.vim_enter_normal(cx);
                        }
                    }
                }
                crate::mode::VimMode::Normal | crate::mode::VimMode::Visual | crate::mode::VimMode::VisualLine => {
                    // no-op in normal mode
                }
                crate::mode::VimMode::Insert => self.insert_newline(cx),
            }
        } else {
            self.insert_newline(cx);
        }
    }

    fn on_insert_tab(&mut self, _: &InsertTab, _window: &mut Window, cx: &mut Context<Self>) {
        if self.find.open && self.find.focused {
            if self.find.replace_open {
                self.find.active_field = if self.find.active_field == FindField::Query {
                    FindField::Replacement
                } else {
                    FindField::Query
                };
                cx.notify();
            }
        } else if self.goto.is_none() {
            self.insert_tab(cx);
        }
    }

    fn on_outdent(&mut self, _: &Outdent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer_has_input_focus() {
            self.outdent(cx);
        }
    }

    fn on_move_left(&mut self, _: &MoveLeft, _window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer_has_input_focus() {
            self.move_left(false, cx);
        }
    }

    fn on_move_right(&mut self, _: &MoveRight, _window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer_has_input_focus() {
            self.move_right(false, cx);
        }
    }

    fn on_move_up(&mut self, _: &MoveUp, _window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer_has_input_focus() {
            self.move_up(false, cx);
        }
    }

    fn on_move_down(&mut self, _: &MoveDown, _window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer_has_input_focus() {
            self.move_down(false, cx);
        }
    }

    fn on_select_left(&mut self, _: &SelectLeft, _window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer_has_input_focus() {
            self.move_left(true, cx);
        }
    }

    fn on_select_right(&mut self, _: &SelectRight, _window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer_has_input_focus() {
            self.move_right(true, cx);
        }
    }

    fn on_select_up(&mut self, _: &SelectUp, _window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer_has_input_focus() {
            self.move_up(true, cx);
        }
    }

    fn on_select_down(&mut self, _: &SelectDown, _window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer_has_input_focus() {
            self.move_down(true, cx);
        }
    }

    fn on_word_left(&mut self, _: &WordLeft, _window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer_has_input_focus() {
            self.move_word_left(false, cx);
        }
    }

    fn on_word_right(&mut self, _: &WordRight, _window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer_has_input_focus() {
            self.move_word_right(false, cx);
        }
    }

    fn on_select_word_left(
        &mut self,
        _: &SelectWordLeft,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.buffer_has_input_focus() {
            self.move_word_left(true, cx);
        }
    }

    fn on_select_word_right(
        &mut self,
        _: &SelectWordRight,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.buffer_has_input_focus() {
            self.move_word_right(true, cx);
        }
    }

    fn on_line_start(&mut self, _: &LineStart, _window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer_has_input_focus() {
            self.move_line_start(false, cx);
        }
    }

    fn on_line_end(&mut self, _: &LineEnd, _window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer_has_input_focus() {
            self.move_line_end(false, cx);
        }
    }

    fn on_select_line_start(
        &mut self,
        _: &SelectLineStart,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.buffer_has_input_focus() {
            self.move_line_start(true, cx);
        }
    }

    fn on_select_line_end(
        &mut self,
        _: &SelectLineEnd,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.buffer_has_input_focus() {
            self.move_line_end(true, cx);
        }
    }

    fn on_doc_start(&mut self, _: &DocStart, _window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer_has_input_focus() {
            self.move_doc_start(false, cx);
        }
    }

    fn on_doc_end(&mut self, _: &DocEnd, _window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer_has_input_focus() {
            self.move_doc_end(false, cx);
        }
    }

    fn on_select_doc_start(
        &mut self,
        _: &SelectDocStart,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.buffer_has_input_focus() {
            self.move_doc_start(true, cx);
        }
    }

    fn on_select_doc_end(
        &mut self,
        _: &SelectDocEnd,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.buffer_has_input_focus() {
            self.move_doc_end(true, cx);
        }
    }

    fn on_page_up(&mut self, _: &PageUp, _window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer_has_input_focus() {
            self.page_up(false, cx);
        }
    }

    fn on_page_down(&mut self, _: &PageDown, _window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer_has_input_focus() {
            self.page_down(false, cx);
        }
    }

    fn on_select_page_up(
        &mut self,
        _: &SelectPageUp,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.buffer_has_input_focus() {
            self.page_up(true, cx);
        }
    }

    fn on_select_page_down(
        &mut self,
        _: &SelectPageDown,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.buffer_has_input_focus() {
            self.page_down(true, cx);
        }
    }

    fn on_find(&mut self, _: &Find, _window: &mut Window, cx: &mut Context<Self>) {
        self.open_find(false, cx);
    }

    fn on_find_next(&mut self, _: &FindNext, _window: &mut Window, cx: &mut Context<Self>) {
        if self.find.open {
            self.find_next(cx);
        } else {
            self.open_find(false, cx);
            self.find_next(cx);
        }
    }

    fn on_find_prev(&mut self, _: &FindPrev, _window: &mut Window, cx: &mut Context<Self>) {
        if self.find.open {
            self.find_prev(cx);
        } else {
            self.open_find(false, cx);
            self.find_prev(cx);
        }
    }

    fn on_replace(&mut self, _: &Replace, _window: &mut Window, cx: &mut Context<Self>) {
        self.open_find(true, cx);
    }

    fn on_replace_next(&mut self, _: &ReplaceNext, _window: &mut Window, cx: &mut Context<Self>) {
        if self.find.open {
            self.replace_current(cx);
        } else {
            self.open_find(true, cx);
        }
    }

    fn on_replace_all(&mut self, _: &ReplaceAll, _window: &mut Window, cx: &mut Context<Self>) {
        if self.find.open {
            self.replace_all(cx);
        } else {
            self.open_find(true, cx);
        }
    }

    fn on_goto_line(&mut self, _: &GoToLine, _window: &mut Window, cx: &mut Context<Self>) {
        self.open_goto(cx);
    }

    fn on_dismiss(&mut self, _: &Dismiss, _window: &mut Window, cx: &mut Context<Self>) {
        if self.about_open {
            self.about_open = false;
            cx.notify();
        } else if self.goto.is_some() {
            self.goto = None;
            cx.notify();
        } else if self.find.open {
            self.close_find(cx);
        } else if self.editing_mode == crate::mode::EditingMode::Vim {
            match self.vim.mode {
                crate::mode::VimMode::Insert
                | crate::mode::VimMode::Visual
                | crate::mode::VimMode::VisualLine
                | crate::mode::VimMode::Command => {
                    self.vim_enter_normal(cx);
                }
                crate::mode::VimMode::Normal => {
                    if self.has_selection() {
                        let cursor = self.cursor;
                        self.move_to(cursor, false, cx);
                    }
                }
            }
        } else if self.has_selection() {
            let cursor = self.cursor;
            self.move_to(cursor, false, cx);
        }
    }

    fn on_increase_font(
        &mut self,
        _: &IncreaseFontSize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_font_size(f32::from(self.font_size) + 1.0, cx);
    }

    fn on_toggle_markdown_preview(
        &mut self,
        _: &ToggleMarkdownPreview,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.markdown.open = !self.markdown.open;
        cx.notify();
    }

    fn on_toggle_word_wrap(
        &mut self,
        _: &ToggleWordWrap,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.word_wrap = !self.word_wrap;
        self.invalidate_wrap();
        self.last_lines.clear();
        self.preferred_col = None;
        self.scroll_left = 0.0;
        self.scrollbar_drag = None;
        self.ensure_cursor_visible();

        // Keep the checkmark beside "Toggle Word Wrap" in sync. The in-window
        // menu bar draws it itself; macOS needs the native menu rebuilt because
        // GPUI menu items are immutable once created.
        #[cfg(any(not(target_os = "macos"), test))]
        {
            let word_wrap = self.word_wrap;
            self.menu_bar
                .update(cx, |bar, cx| bar.set_word_wrap(word_wrap, cx));
        }
        #[cfg(all(target_os = "macos", not(test)))]
        cx.set_menus(crate::menus::native_menus_with_word_wrap(self.word_wrap));

        cx.notify();
    }

    fn on_decrease_font(
        &mut self,
        _: &DecreaseFontSize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_font_size(f32::from(self.font_size) - 1.0, cx);
    }

    fn on_reset_font(&mut self, _: &ResetFontSize, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_font_size(FONT_SIZE, cx);
    }

    fn set_font_size(&mut self, size: f32, cx: &mut Context<Self>) {
        let size = size.clamp(9.0, 32.0);
        self.font_size = px(size);
        self.line_height = px((size * 1.5).round());
        self.invalidate_wrap();
        self.last_lines.clear();
        self.ensure_cursor_visible();
        cx.notify();
    }

    fn on_scroll_line_up(
        &mut self,
        _: &ScrollLineUp,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let delta = f32::from(self.line_height) * 3.0;
        self.scroll_by(0.0, -delta, cx);
    }

    fn on_scroll_line_down(
        &mut self,
        _: &ScrollLineDown,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let delta = f32::from(self.line_height) * 3.0;
        self.scroll_by(0.0, delta, cx);
    }

    fn on_scroll_page_up(
        &mut self,
        _: &ScrollPageUp,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let delta = f32::from(self.viewport.height) * 0.9;
        self.scroll_by(0.0, -delta, cx);
    }

    fn on_scroll_page_down(
        &mut self,
        _: &ScrollPageDown,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let delta = f32::from(self.viewport.height) * 0.9;
        self.scroll_by(0.0, delta, cx);
    }

    // ------------------------------------------------------------------
    // Mouse
    // ------------------------------------------------------------------

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left {
            return;
        }

        // Scrollbar presses must never move the caret or start a text selection.
        if let Some(scrollbar) = self
            .scrollbars
            .iter()
            .flatten()
            .copied()
            .find(|scrollbar| scrollbar.track.contains(&event.position))
        {
            let offset = scrollbar.axis.position(event.position)
                - scrollbar.axis.position(scrollbar.thumb.origin);
            let on_thumb = (0.0..=scrollbar.thumb_length()).contains(&offset);
            self.set_selecting(false);
            self.scrollbar_drag = Some(ScrollbarDrag {
                axis: scrollbar.axis,
                grab_offset: if on_thumb {
                    offset
                } else {
                    scrollbar.thumb_length() / 2.0
                },
            });
            if !on_thumb {
                self.drag_scrollbar_to(event.position, cx);
            }
            cx.notify();
            cx.stop_propagation();
            return;
        }

        window.focus(&self.focus_handle);

        // Clicking the document leaves the find bar open but moves input focus
        // back to the buffer. The transient go-to bar is dismissed outright.
        let input_focus_changed = self.find.focused || self.goto.is_some();
        self.find.focused = false;
        self.goto = None;

        let in_gutter = self
            .last_text_bounds
            .map(|bounds| event.position.x < bounds.left())
            .unwrap_or(false);

        let Some(offset) = self.offset_for_window_point(event.position) else {
            if input_focus_changed {
                cx.notify();
            }
            return;
        };
        let wrap_row = self.wrap_row_at_point(event.position);

        if in_gutter {
            self.select_line_at(offset, cx);
            self.set_selecting(false);
            return;
        }

        if event.click_count >= 3 {
            self.select_line_at(offset, cx);
            self.set_selecting(false);
        } else if event.click_count == 2 {
            self.select_word_at(offset, cx);
            self.set_selecting(true);
        } else if event.modifiers.shift {
            self.select_to(offset, cx);
            self.set_selecting(true);
        } else {
            self.move_to(offset, false, cx);
            self.set_selecting(true);
        }
        if event.click_count < 2 {
            self.wrap_cursor_row = wrap_row;
            self.ensure_cursor_visible();
        }
        cx.notify();
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_selecting() {
            return;
        }
        if let Some(offset) = self.offset_for_window_point(event.position) {
            let wrap_row = self.wrap_row_at_point(event.position);
            self.select_to(offset, cx);
            self.wrap_cursor_row = wrap_row;
            self.ensure_cursor_visible();
        }
    }

    fn wrap_row_at_point(&self, position: Point<Pixels>) -> Option<usize> {
        if self.word_wrap
            && let Some(bounds) = self.last_text_bounds
        {
            let row = ((f32::from(position.y - bounds.top()) + self.scroll_top)
                / f32::from(self.line_height).max(1.0))
            .floor()
            .max(0.0) as usize;
            return Some(row.min(self.visual_row_count().saturating_sub(1)));
        }
        None
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _cx: &mut Context<Self>) {
        self.set_selecting(false);
    }

    fn drag_scrollbar_to(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.scrollbar_drag else {
            return;
        };
        let Some(scrollbar) = self
            .scrollbars
            .iter()
            .flatten()
            .copied()
            .find(|scrollbar| scrollbar.axis == drag.axis)
        else {
            self.scrollbar_drag = None;
            cx.notify();
            return;
        };
        let scroll = scrollbar.scroll_for_pointer(position, drag.grab_offset);
        match drag.axis {
            ScrollbarAxis::Vertical => self.scroll_top = scroll,
            ScrollbarAxis::Horizontal => self.scroll_left = scroll,
        }
        cx.notify();
    }

    fn on_scroll_wheel(
        &mut self,
        event: &ScrollWheelEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let line_height = f32::from(self.line_height);
        let char_width = f32::from(self.char_width);
        let (mut dx, mut dy) = match event.delta {
            ScrollDelta::Pixels(delta) => (f32::from(delta.x), f32::from(delta.y)),
            ScrollDelta::Lines(delta) => (delta.x * char_width * 4.0, delta.y * line_height * 3.0),
        };
        if event.modifiers.shift && dx == 0.0 {
            std::mem::swap(&mut dx, &mut dy);
        }
        self.scroll_by(dx, dy, cx);
    }
}

// ----------------------------------------------------------------------------
// Custom text element
// ----------------------------------------------------------------------------

fn shape_row(
    editor: &Editor,
    line: usize,
    row: usize,
    range: std::ops::Range<usize>,
    initial_col: usize,
    window: &Window,
) -> LineGeom {
    let (display, src_to_col, col_to_src, col_to_byte, cols) =
        build_display(&editor.text[range.clone()], initial_col);
    let style = window.text_style();
    let runs = if display.is_empty() {
        Vec::new()
    } else {
        vec![style.to_run(display.len())]
    };
    let display = SharedString::from(display);
    let shaped = window.text_system().shape_line(
        display.clone(),
        style.font_size.to_pixels(window.rem_size()),
        &runs,
        None,
    );
    LineGeom {
        line,
        row,
        start: range.start,
        end: range.end,
        shaped,
        display,
        src_to_col,
        col_to_src,
        col_to_byte,
        cols,
    }
}

/// Cache reflow only when the text, font or available width changes. Break at
/// whitespace where possible, and at grapheme boundaries for overlong words.
fn wrap_lines(editor: &Editor, width: Pixels, window: &Window) -> Vec<LineGeom> {
    let mut rows = Vec::new();
    for line in 0..editor.line_count() {
        let range = editor.line_range(line);
        let full = shape_row(editor, line, rows.len(), range.clone(), 0, window);
        if full.shaped.width <= width || range.is_empty() {
            rows.push(full);
            continue;
        }
        let mut boundaries = vec![(range.start, px(0.0), false)];
        boundaries.extend(
            editor.text[range.clone()]
                .grapheme_indices(true)
                .map(|(i, g)| {
                    let end = range.start + i + g.len();
                    (
                        end,
                        full.x_for_source(end),
                        g.chars().all(char::is_whitespace),
                    )
                }),
        );
        let mut start = 0;
        while start + 1 < boundaries.len() {
            let mut end = start;
            let mut word_break = None;
            while end + 1 < boundaries.len() {
                let next = end + 1;
                if next > start + 1 && boundaries[next].1 - boundaries[start].1 > width {
                    break;
                }
                end = next;
                if boundaries[end].2 {
                    word_break = Some(end);
                }
            }
            if end + 1 < boundaries.len() {
                end = word_break.unwrap_or(end);
            }
            let row_range = boundaries[start].0..boundaries[end].0;
            let initial_col = full.src_to_col[row_range.start - range.start];
            rows.push(shape_row(
                editor,
                line,
                rows.len(),
                row_range,
                initial_col,
                window,
            ));
            start = end;
        }
    }
    rows
}

struct PrepaintState {
    text_bounds: Bounds<Pixels>,
    line_height: Pixels,
    font_size: Pixels,
    char_width: Pixels,
    scroll_top: f32,
    scroll_left: f32,
    viewport: Size<Pixels>,
    lines: Vec<LineGeom>,
    gutter_numbers: Vec<(gpui::ShapedLine, Point<Pixels>)>,
    bg_quads: Vec<PaintQuad>,
    gutter_quads: Vec<PaintQuad>,
    fg_quads: Vec<PaintQuad>,
    scrollbars: [Option<Scrollbar>; 2],
    scrollbar_hitboxes: Vec<Hitbox>,
}

struct EditorElement {
    editor: gpui::Entity<Editor>,
}

impl IntoElement for EditorElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let editor = self.editor.read(cx);
        let style = window.text_style();
        let line_height = window.line_height();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let theme = editor.theme.clone();

        let line_count = editor.line_count();

        // Measure the monospace advance so the gutter and scroll bounds line up.
        let sample = window.text_system().shape_line(
            SharedString::from("0"),
            font_size,
            &[style.to_run(1)],
            None,
        );
        let char_width = sample.x_for_index(1);

        let gutter_padding = px(10.0);
        let gutter_digits = line_count.max(1).to_string().len().max(3);
        let gutter_width = gutter_padding * 2.0 + char_width * gutter_digits as f32;
        let gutter_right = bounds.left() + gutter_width;

        let text_left = gutter_right + px(PADDING_X);
        let text_top = bounds.top() + px(PADDING_Y);
        let text_width = (bounds.size.width - gutter_width - px(PADDING_X * 2.0)).max(px(0.0));
        let text_height = (bounds.size.height - px(PADDING_Y * 2.0)).max(px(0.0));
        let text_bounds = Bounds::new(point(text_left, text_top), size(text_width, text_height));
        let viewport = size(text_width, text_height);
        let viewport_changed = editor.viewport != viewport;
        let reflow = editor.word_wrap && editor.wrap_width != Some(text_width);
        self.editor.update(cx, |editor, _| {
            editor.viewport = viewport;
            editor.char_width = char_width;
            editor.font_size = font_size;
            editor.line_height = line_height;
            if reflow {
                // Reserve space for the caret at the right edge.
                editor.wrapped_lines =
                    wrap_lines(editor, (text_width - px(2.0)).max(px(1.0)), window);
                editor.wrap_width = Some(text_width);
                editor.wrap_cursor_row = None;
                editor.preferred_x = None;
            }
            if viewport_changed || reflow {
                editor.ensure_cursor_visible();
            }
        });
        let editor = self.editor.read(cx);
        let selection = editor.selection_range();
        let cursor_line = editor.line_of(editor.cursor);
        let cursor_row = editor.visual_row_for_offset(editor.cursor);
        let focused = editor.focus_handle.is_focused(window);
        let row_count = editor.visual_row_count();
        let content_height = line_height * row_count as f32;
        let scroll_top = editor.scroll_top.clamp(0.0, editor.max_scroll_top());
        let content_width = if editor.word_wrap {
            text_width
        } else {
            char_width * editor.max_display_cols as f32 + char_width * 2.0
        };
        let scroll_left = editor.scroll_left.clamp(0.0, editor.max_scroll_left());

        let line_height_f = f32::from(line_height).max(1.0);
        let first_line = (scroll_top / line_height_f).floor().max(0.0) as usize;
        let last_line = (((scroll_top + f32::from(text_height)) / line_height_f).ceil() as usize
            + 1)
        .min(row_count);

        let mut lines = Vec::with_capacity(last_line.saturating_sub(first_line));
        let mut gutter_numbers = Vec::with_capacity(lines.capacity());
        let mut bg_quads = Vec::new();
        let mut gutter_quads = Vec::new();
        let mut fg_quads = Vec::new();

        // The gutter is painted *after* the text so that horizontally scrolled
        // lines are cleanly clipped at the gutter edge.
        gutter_quads.push(fill(
            Bounds::new(bounds.origin, size(gutter_width, bounds.size.height)),
            theme.panel_alt,
        ));
        gutter_quads.push(fill(
            Bounds::new(
                point(gutter_right - px(1.0), bounds.top()),
                size(px(1.0), bounds.size.height),
            ),
            theme.border,
        ));

        for row in first_line..last_line {
            let geom = if editor.word_wrap {
                editor.wrapped_lines[row].clone()
            } else {
                shape_row(editor, row, row, editor.line_range(row), 0, window)
            };
            let line = geom.line;
            let range = geom.start..geom.end;
            let line_y = text_top + line_height * row as f32 - px(scroll_top);

            if focused && selection.is_empty() && cursor_row == row {
                bg_quads.push(fill(
                    Bounds::new(point(text_left, line_y), size(text_width, line_height)),
                    theme.current_line,
                ));
            }

            if !selection.is_empty() && selection.start <= range.end && selection.end >= range.start
            {
                let start = selection.start.max(range.start).min(range.end);
                let end = selection.end.max(range.start).min(range.end);
                if start < end {
                    let x1 = geom.x_for_source(start);
                    let x2 = geom.x_for_source(end);
                    let left = text_left + x1 - px(scroll_left);
                    let right = text_left + x2 - px(scroll_left);
                    if right > left {
                        bg_quads.push(fill(
                            Bounds::new(point(left, line_y), size(right - left, line_height)),
                            theme.selection,
                        ));
                    }
                }
                if range.end == editor.line_range(line).end
                    && selection.end > range.end
                    && selection.start <= range.end
                {
                    let x = geom.x_for_source(range.end);
                    let left = text_left + x - px(scroll_left);
                    bg_quads.push(fill(
                        Bounds::new(point(left, line_y), size(char_width * 0.5, line_height)),
                        theme.selection,
                    ));
                }
            }

            if editor.find.open {
                for (index, matched) in editor.find.matches.iter().enumerate() {
                    if matched.start <= range.end && matched.end >= range.start {
                        let start = matched.start.max(range.start).min(range.end);
                        let end = matched.end.max(range.start).min(range.end);
                        if start < end {
                            let x1 = geom.x_for_source(start);
                            let x2 = geom.x_for_source(end);
                            let left = text_left + x1 - px(scroll_left);
                            let right = text_left + x2 - px(scroll_left);
                            let color = if index == editor.find.current {
                                theme.find_current
                            } else {
                                theme.find_match
                            };
                            bg_quads.push(fill(
                                Bounds::new(point(left, line_y), size(right - left, line_height)),
                                color,
                            ));
                        }
                    }
                }
            }

            if focused && selection.is_empty() && cursor_row == row {
                let x = geom.x_for_source(editor.cursor);
                let left = text_left + x - px(scroll_left);
                fg_quads.push(fill(
                    Bounds::new(
                        point(left, line_y + px(2.0)),
                        size(px(2.0), (line_height - px(4.0)).max(px(2.0))),
                    ),
                    theme.cursor,
                ));
            }

            lines.push(geom);

            if range.start != editor.line_starts[line] {
                continue;
            }
            let number = (line + 1).to_string();
            let mut run = style.to_run(number.len());
            run.color = if line == cursor_line {
                theme.gutter_active
            } else {
                theme.gutter_text
            };
            let number_line = window.text_system().shape_line(
                SharedString::from(number.clone()),
                font_size,
                &[run],
                None,
            );
            let number_width = number_line.x_for_index(number.len());
            let origin = point(gutter_right - gutter_padding - number_width, line_y);
            gutter_numbers.push((number_line, origin));
        }

        let scrollbars = [
            Scrollbar::new(
                ScrollbarAxis::Vertical,
                Bounds::new(
                    point(bounds.right() - px(10.0), text_top),
                    size(px(10.0), text_height),
                ),
                content_height,
                scroll_top,
            ),
            Scrollbar::new(
                ScrollbarAxis::Horizontal,
                Bounds::new(
                    point(text_left, bounds.bottom() - px(10.0)),
                    size(text_width, px(10.0)),
                ),
                content_width,
                scroll_left,
            ),
        ];
        let mut scrollbar_hitboxes = Vec::new();
        for scrollbar in scrollbars.iter().flatten() {
            fg_quads.push(fill(scrollbar.thumb, theme.scrollbar));
            scrollbar_hitboxes.push(window.insert_hitbox(scrollbar.track, HitboxBehavior::Normal));
        }

        PrepaintState {
            text_bounds,
            line_height,
            font_size,
            char_width,
            scroll_top,
            scroll_left,
            viewport,
            lines,
            gutter_numbers,
            bg_quads,
            gutter_quads,
            fg_quads,
            scrollbars,
            scrollbar_hitboxes,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.editor.read(cx).focus_handle.clone();
        for hitbox in &prepaint.scrollbar_hitboxes {
            window.set_cursor_style(CursorStyle::Arrow, hitbox);
        }
        if self.editor.read(cx).scrollbar_drag.is_some() {
            window.set_window_cursor_style(CursorStyle::Arrow);
        }

        // Window listeners keep the drag alive after the pointer leaves the
        // scrollbar or editor pane, and catch releases outside the pane.
        let editor = self.editor.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            if phase.capture() && editor.read(cx).scrollbar_drag.is_some() {
                editor.update(cx, |editor, cx| {
                    if event.dragging() {
                        editor.drag_scrollbar_to(event.position, cx);
                    } else {
                        editor.scrollbar_drag = None;
                        cx.notify();
                    }
                    cx.stop_propagation();
                });
            }
        });
        let editor = self.editor.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase.capture()
                && event.button == MouseButton::Left
                && editor.read(cx).scrollbar_drag.is_some()
            {
                editor.update(cx, |editor, cx| {
                    editor.drag_scrollbar_to(event.position, cx);
                    editor.scrollbar_drag = None;
                    cx.notify();
                    cx.stop_propagation();
                });
            }
        });
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(prepaint.text_bounds, self.editor.clone()),
            cx,
        );

        for quad in prepaint.bg_quads.drain(..) {
            window.paint_quad(quad);
        }

        for geom in &prepaint.lines {
            let origin = point(
                prepaint.text_bounds.left() - px(prepaint.scroll_left),
                prepaint.text_bounds.top() + prepaint.line_height * geom.row as f32
                    - px(prepaint.scroll_top),
            );
            geom.shaped
                .paint(origin, prepaint.line_height, window, cx)
                .ok();
        }

        for quad in prepaint.gutter_quads.drain(..) {
            window.paint_quad(quad);
        }

        for (line, origin) in &prepaint.gutter_numbers {
            line.paint(*origin, prepaint.line_height, window, cx).ok();
        }

        for quad in prepaint.fg_quads.drain(..) {
            window.paint_quad(quad);
        }

        let lines = std::mem::take(&mut prepaint.lines);
        let text_bounds = prepaint.text_bounds;
        let line_height = prepaint.line_height;
        let font_size = prepaint.font_size;
        let char_width = prepaint.char_width;
        let viewport = prepaint.viewport;
        let scroll_top = prepaint.scroll_top;
        let scroll_left = prepaint.scroll_left;

        self.editor.update(cx, |editor, cx| {
            let previous_scroll = (editor.scroll_top, editor.scroll_left);
            editor.scroll_top = scroll_top;
            editor.scroll_left = scroll_left;
            editor.line_height = line_height;
            editor.font_size = font_size;
            editor.char_width = char_width;
            editor.viewport = viewport;
            editor.last_text_bounds = Some(text_bounds);
            editor.last_lines = lines;
            editor.scrollbars = prepaint.scrollbars;

            if (editor.scroll_top, editor.scroll_left) != previous_scroll {
                cx.notify();
            }
        });
    }
}

impl Editor {
    fn on_set_standard_mode(
        &mut self,
        _: &SetStandardMode,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_editing_mode(crate::mode::EditingMode::Standard, cx);
    }

    fn on_set_vim_mode(&mut self, _: &SetVimMode, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_editing_mode(crate::mode::EditingMode::Vim, cx);
    }

    fn on_set_emacs_mode(
        &mut self,
        _: &SetEmacsMode,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_editing_mode(crate::mode::EditingMode::Emacs, cx);
    }

    fn on_set_nano_mode(
        &mut self,
        _: &SetNanoMode,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_editing_mode(crate::mode::EditingMode::Nano, cx);
    }

    fn on_kill_line(&mut self, _: &KillLine, _window: &mut Window, cx: &mut Context<Self>) {
        if self.editing_mode == crate::mode::EditingMode::Nano {
            // Nano: cut whole line.
            let line = self.line_of(self.cursor);
            let range = self.line_range_including_newline(line);
            let text = self.text[range.clone()].to_string();
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
            self.edit_range_public(range, "", crate::editor::EditKind::Delete, cx);
            self.anchor = self.cursor;
            return;
        }

        // Emacs/Standard: kill to end of line (or newline if at EOL).
        if self.has_selection() {
            self.cut(cx);
            return;
        }
        let line = self.line_of(self.cursor);
        let line_end = self.line_range(line).end;
        let range = if self.cursor < line_end {
            self.cursor..line_end
        } else if line_end < self.text.len() {
            // at EOL, kill the newline
            line_end..(line_end + 1)
        } else {
            return;
        };
        let text = self.text[range.clone()].to_string();
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.edit_range_public(range, "", crate::editor::EditKind::Delete, cx);
    }

    fn on_yank(&mut self, _: &Yank, _window: &mut Window, cx: &mut Context<Self>) {
        // Emacs yank / Nano uncut = paste.
        self.paste(cx);
    }
}
