//! Behavioural tests for the editor.
//!
//! These use GPUI's test harness so the real view, input handler and key
//! bindings are exercised rather than a parallel mock implementation.

use std::path::PathBuf;

use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point};

use crate::{actions::*, editor::Editor};

fn open<'a>(
    cx: &'a mut TestAppContext,
    text: &str,
    path: Option<PathBuf>,
) -> (Entity<Editor>, &'a mut VisualTestContext) {
    let text = text.to_string();
    let (editor, cx) = cx.add_window_view(move |window, cx| Editor::new(window, cx, text, path));
    cx.cx.update(|app| app.bind_keys(crate::key_bindings()));
    (editor, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        let _ = window.draw(cx);
    });
    cx.run_until_parked();
}

fn text(cx: &VisualTestContext, editor: &Entity<Editor>) -> String {
    cx.read(|app| editor.read(app).text.clone())
}

fn cursor(cx: &VisualTestContext, editor: &Entity<Editor>) -> usize {
    cx.read(|app| editor.read(app).cursor)
}

fn selection(cx: &VisualTestContext, editor: &Entity<Editor>) -> (usize, usize) {
    cx.read(|app| {
        let editor = editor.read(app);
        (editor.selection_range().start, editor.selection_range().end)
    })
}

fn dirty(cx: &VisualTestContext, editor: &Entity<Editor>) -> bool {
    cx.read(|app| editor.read(app).is_dirty())
}

fn edit<R>(
    cx: &mut VisualTestContext,
    editor: &Entity<Editor>,
    f: impl FnOnce(&mut Editor, &mut gpui::Context<Editor>) -> R,
) -> R {
    cx.cx.update(|app| editor.update(app, f))
}

fn click_menu_control(cx: &mut VisualTestContext, selector: &'static str) {
    draw(cx);
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

fn active_menu(cx: &VisualTestContext, editor: &Entity<Editor>) -> Option<String> {
    // GPUI 0.2.2 retains debug_bounds entries after elements disappear, so
    // inspect the menu state when checking dismissal rather than stale bounds.
    cx.read(|app| {
        editor
            .read(app)
            .menu_bar
            .read(app)
            .active_menu()
            .map(str::to_owned)
    })
}

fn preview_text(cx: &mut VisualTestContext, editor: &Entity<Editor>) -> String {
    draw(cx);
    cx.read(|app| editor.read(app).markdown.rendered_text())
}

#[gpui::test]
fn view_menu_toggles_word_wrap_without_editing_the_document(cx: &mut TestAppContext) {
    let content = "alpha beta gamma delta ".repeat(200);
    let (editor, cx) = open(cx, &content, None);
    cx.simulate_resize(gpui::size(gpui::px(500.0), gpui::px(300.0)));
    draw(cx);
    edit(cx, &editor, |editor, cx| editor.move_doc_end(false, cx));
    draw(cx);
    assert!(cx.read(|app| editor.read(app).scroll_left) > 0.0);

    click_menu_control(cx, "menu-View");
    click_menu_control(cx, "menu-item-Toggle Word Wrap");
    draw(cx);
    cx.read(|app| {
        let editor = editor.read(app);
        assert!(editor.word_wrap);
        assert_eq!(editor.line_count(), 1);
        assert!(editor.visual_row_count() > 1);
        assert_eq!(editor.scroll_left, 0.0);
        assert_eq!(editor.max_scroll_left(), 0.0);
        assert!(editor.scrollbars[0].is_some());
        assert!(editor.scrollbars[1].is_none());
        assert!(editor.scroll_top > 0.0);
        assert!(
            editor
                .wrapped_lines
                .iter()
                .all(|row| row.shaped.width <= editor.viewport.width)
        );
    });
    assert_eq!(text(cx, &editor), content);
    assert_eq!(cursor(cx, &editor), content.len());
    assert!(!dirty(cx, &editor));

    click_menu_control(cx, "menu-View");
    click_menu_control(cx, "menu-item-Toggle Word Wrap");
    draw(cx);
    cx.read(|app| {
        let editor = editor.read(app);
        assert!(!editor.word_wrap);
        assert_eq!(editor.visual_row_count(), 1);
        assert_eq!(editor.scroll_top, 0.0);
        assert!(editor.scroll_left > 0.0);
        assert!(editor.scrollbars[1].is_some());
    });
    // Focus returns to the editor and toggling never adds an undo entry.
    cx.simulate_keystrokes("X secondary-z");
    assert_eq!(text(cx, &editor), content);
    assert!(!dirty(cx, &editor));
}

#[gpui::test]
fn word_wrap_shortcut_toggles_and_updates_the_view_menu_checkmark(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "alpha beta gamma delta", None);
    draw(cx);

    assert!(!cx.read(|app| editor.read(app).word_wrap));
    assert!(!cx.read(|app| editor.read(app).menu_bar.read(app).word_wrap_checked()));

    // Alt+Z turns wrapping on and the View menu gains a checkmark.
    cx.simulate_keystrokes("alt-z");
    draw(cx);
    assert!(cx.read(|app| editor.read(app).word_wrap));
    assert!(cx.read(|app| editor.read(app).menu_bar.read(app).word_wrap_checked()));

    click_menu_control(cx, "menu-View");
    draw(cx);
    assert!(cx.debug_bounds("word-wrap-check").is_some());

    // Choosing the menu item turns wrapping off and clears the checkmark.
    click_menu_control(cx, "menu-item-Toggle Word Wrap");
    draw(cx);
    assert!(!cx.read(|app| editor.read(app).word_wrap));
    assert!(!cx.read(|app| editor.read(app).menu_bar.read(app).word_wrap_checked()));

    // The shortcut is a true toggle.
    cx.simulate_keystrokes("alt-z");
    draw(cx);
    assert!(cx.read(|app| editor.read(app).word_wrap));
}

#[gpui::test]
fn word_wrap_reflows_for_resize_zoom_and_preview(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, &"one two three four five ".repeat(100), None);
    cx.dispatch_action(ToggleWordWrap);
    draw(cx);
    let initial = cx.read(|app| editor.read(app).visual_row_count());
    cx.simulate_resize(gpui::size(gpui::px(500.0), gpui::px(400.0)));
    draw(cx);
    let narrow = cx.read(|app| editor.read(app).visual_row_count());
    assert!(narrow > initial);

    for _ in 0..6 {
        cx.dispatch_action(IncreaseFontSize);
    }
    draw(cx);
    let zoomed = cx.read(|app| editor.read(app).visual_row_count());
    assert!(zoomed > narrow);
    cx.dispatch_action(ToggleMarkdownPreview);
    draw(cx);
    assert!(cx.read(|app| editor.read(app).visual_row_count()) > zoomed);
    cx.read(|app| {
        let editor = editor.read(app);
        assert!(
            editor
                .wrapped_lines
                .iter()
                .all(|row| row.shaped.width <= editor.viewport.width)
        );
        assert_eq!(editor.scroll_left, 0.0);
    });
    cx.dispatch_action(ToggleMarkdownPreview);
    cx.dispatch_action(ResetFontSize);
    draw(cx);
    assert_eq!(cx.read(|app| editor.read(app).visual_row_count()), narrow);
}

#[gpui::test]
fn wrapped_rows_support_navigation_selection_mouse_and_ime_bounds(cx: &mut TestAppContext) {
    use gpui::EntityInputHandler;

    let (editor, cx) = open(cx, &"alpha beta gamma delta ".repeat(30), None);
    cx.simulate_resize(gpui::size(gpui::px(400.0), gpui::px(400.0)));
    cx.dispatch_action(ToggleWordWrap);
    draw(cx);
    edit(cx, &editor, |editor, cx| editor.move_to(2, false, cx));
    let next = cx.read(|app| editor.read(app).wrapped_lines[1].start + 2);
    cx.simulate_keystrokes("down");
    assert_eq!(cursor(cx, &editor), next);
    cx.simulate_keystrokes("up shift-down");
    assert_eq!(selection(cx, &editor), (2, next));
    cx.simulate_keystrokes("secondary-c");
    assert_eq!(
        cx.read_from_clipboard().unwrap().text().unwrap(),
        text(cx, &editor)[2..next]
    );

    let (position, expected) = cx.read(|app| {
        let editor = editor.read(app);
        let bounds = editor.last_text_bounds.unwrap();
        (
            point(
                bounds.left() + editor.char_width * 3.1,
                bounds.top() + editor.line_height * 2.5,
            ),
            editor.wrapped_lines[2].start + 3,
        )
    });
    cx.simulate_click(position, Modifiers::none());
    draw(cx);
    assert_eq!(cursor(cx, &editor), expected);
    cx.update(|window, cx| {
        editor.update(cx, |editor, cx| {
            let bounds = editor.last_text_bounds.unwrap();
            let caret = editor
                .bounds_for_range(expected..expected, bounds, window, cx)
                .unwrap();
            assert_eq!(caret.top(), bounds.top() + editor.line_height * 2.0);
            assert!(
                (f32::from(caret.left() - bounds.left() - editor.char_width * 3.0)).abs() < 0.1
            );
        })
    });

    // Clicking after the last character of a continuation row leaves the
    // caret on that row, even though its byte offset is also the next start.
    let position = cx.read(|app| {
        let editor = editor.read(app);
        let bounds = editor.last_text_bounds.unwrap();
        point(
            bounds.right() - gpui::px(1.0),
            bounds.top() + editor.line_height * 1.5,
        )
    });
    cx.simulate_click(position, Modifiers::none());
    draw(cx);
    assert_eq!(
        cx.read(|app| {
            let editor = editor.read(app);
            editor.visual_row_for_offset(editor.cursor)
        }),
        1
    );
    cx.simulate_keystrokes("down up");
    assert_eq!(
        cx.read(|app| {
            let editor = editor.read(app);
            editor.visual_row_for_offset(editor.cursor)
        }),
        1
    );
}

#[gpui::test]
fn word_wrap_preserves_tabs_graphemes_empty_lines_and_long_words(cx: &mut TestAppContext) {
    use unicode_segmentation::UnicodeSegmentation;

    let content = format!(
        "{}\n\n{}\n",
        "e\u{301}👩🏽‍💻界\t alpha ".repeat(20),
        "W".repeat(100)
    );
    let (editor, cx) = open(cx, &content, None);
    cx.simulate_resize(gpui::size(gpui::px(300.0), gpui::px(400.0)));
    cx.dispatch_action(ToggleWordWrap);
    draw(cx);
    cx.read(|app| {
        let editor = editor.read(app);
        let boundaries: Vec<_> = content
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .chain(std::iter::once(content.len()))
            .collect();
        for row in &editor.wrapped_lines {
            assert!(boundaries.contains(&row.start));
            assert!(boundaries.contains(&row.end));
            assert!(row.shaped.width <= editor.viewport.width);
            assert!(boundaries.contains(&row.source_for_x(row.shaped.width / 2.0)));
        }
        for line in 0..editor.line_count() {
            let displayed: String = editor
                .wrapped_lines
                .iter()
                .filter(|row| row.line == line)
                .map(|row| row.display.as_ref())
                .collect();
            assert_eq!(
                displayed,
                crate::editor::build_display(&content[editor.line_range(line)], 0).0
            );
        }
        assert_eq!(
            editor
                .wrapped_lines
                .iter()
                .filter(|row| row.line == 1)
                .count(),
            1
        );
        assert_eq!(
            editor
                .wrapped_lines
                .iter()
                .filter(|row| row.line == 3)
                .count(),
            1
        );
        assert!(
            editor
                .wrapped_lines
                .iter()
                .filter(|row| row.line == 2)
                .count()
                > 1
        );
    });
    // Even a viewport narrower than one glyph must make progress.
    cx.simulate_resize(gpui::size(gpui::px(75.0), gpui::px(400.0)));
    draw(cx);
    assert_eq!(text(cx, &editor), content);
}

#[gpui::test]
fn word_wrap_reflows_after_edits_undo_and_new_buffers(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "", None);
    cx.simulate_resize(gpui::size(gpui::px(500.0), gpui::px(300.0)));
    cx.dispatch_action(ToggleWordWrap);
    draw(cx);
    assert_eq!(cx.read(|app| editor.read(app).visual_row_count()), 1);
    let content = "word ".repeat(300);
    edit(cx, &editor, |editor, cx| editor.insert_text(&content, cx));
    draw(cx);
    let count = cx.read(|app| editor.read(app).visual_row_count());
    assert!(count > 1);
    assert!(cx.read(|app| editor.read(app).scroll_top) > 0.0);
    cx.simulate_keystrokes("secondary-z");
    draw(cx);
    assert_eq!(text(cx, &editor), "");
    assert_eq!(cx.read(|app| editor.read(app).visual_row_count()), 1);
    cx.simulate_keystrokes("shift-secondary-z");
    draw(cx);
    assert_eq!(text(cx, &editor), content);
    assert_eq!(cx.read(|app| editor.read(app).visual_row_count()), count);

    edit(cx, &editor, |editor, cx| {
        editor.scroll_by(100.0, -100.0, cx)
    });
    draw(cx);
    let scroll = cx.read(|app| editor.read(app).scroll_top);
    draw(cx);
    assert_eq!(cx.read(|app| editor.read(app).scroll_top), scroll);
    assert_eq!(cx.read(|app| editor.read(app).scroll_left), 0.0);

    edit(cx, &editor, |editor, cx| editor.new_buffer(cx));
    draw(cx);
    assert!(cx.read(|app| editor.read(app).word_wrap));
    assert_eq!(cx.read(|app| editor.read(app).visual_row_count()), 1);
    assert_eq!(cx.read(|app| editor.read(app).scroll_top), 0.0);
}

#[gpui::test]
fn markdown_button_splits_the_editor_and_preserves_typing_focus(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "# Hello", None);
    draw(cx);
    let full_width = cx.debug_bounds("editor-area").unwrap().size.width;
    assert!(!cx.read(|app| editor.read(app).markdown.open));

    click_menu_control(cx, "toggle-markdown-preview");
    draw(cx);
    let left = cx.debug_bounds("editor-area").unwrap();
    let right = cx.debug_bounds("markdown-preview").unwrap();
    assert!(left.size.width < full_width);
    assert!(left.right() <= right.left());
    assert!((f32::from(left.size.width - right.size.width)).abs() < 2.0);
    assert_eq!(preview_text(cx, &editor), "Hello");
    assert!(!dirty(cx, &editor));

    cx.simulate_keystrokes("secondary-end !");
    assert_eq!(text(cx, &editor), "# Hello!");
    assert_eq!(preview_text(cx, &editor), "Hello!");
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(preview_text(cx, &editor), "Hello");
    cx.simulate_keystrokes("shift-secondary-z");
    assert_eq!(preview_text(cx, &editor), "Hello!");

    // The shortcut closes it, and edits made while hidden appear on reopening.
    cx.simulate_keystrokes("shift-secondary-v !");
    draw(cx);
    assert!(!cx.read(|app| editor.read(app).markdown.open));
    assert_eq!(
        cx.debug_bounds("editor-area").unwrap().size.width,
        full_width
    );
    click_menu_control(cx, "toggle-markdown-preview");
    assert_eq!(preview_text(cx, &editor), "Hello!!");

    // Both panes continue fitting after a resize.
    cx.simulate_resize(gpui::size(gpui::px(600.0), gpui::px(400.0)));
    draw(cx);
    let left = cx.debug_bounds("editor-area").unwrap();
    let right = cx.debug_bounds("markdown-preview").unwrap();
    assert!(left.size.width > gpui::px(0.0));
    assert!(left.right() <= right.left());
    assert!(right.right() <= gpui::px(600.0));
}

#[gpui::test]
fn markdown_preview_tracks_replacements_new_files_and_open(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "# Old", None);
    click_menu_control(cx, "menu-View");
    click_menu_control(cx, "menu-item-Toggle Markdown Preview");
    assert_eq!(preview_text(cx, &editor), "Old");

    edit(cx, &editor, |editor, cx| {
        editor.find_input("Old", cx);
        editor.find.replacement = "New".into();
        editor.replace_all(cx);
    });
    assert_eq!(preview_text(cx, &editor), "New");
    edit(cx, &editor, |editor, cx| editor.new_buffer(cx));
    assert_eq!(preview_text(cx, &editor), "");
    assert!(cx.read(|app| editor.read(app).markdown.open));

    let path = std::env::temp_dir().join(format!("ters-preview-{}.md", std::process::id()));
    std::fs::write(&path, "## Opened\r\n\r\n**bold**").unwrap();
    edit(cx, &editor, |editor, cx| editor.open_path(path.clone(), cx));
    assert_eq!(preview_text(cx, &editor), "Openedbold");
    assert!(!dirty(cx, &editor));
    std::fs::remove_file(path).unwrap();
}

#[gpui::test]
fn markdown_panes_scroll_independently(cx: &mut TestAppContext) {
    use gpui::{ScrollDelta, ScrollWheelEvent, px};
    let content = (0..100)
        .map(|n| format!("## Heading {n}\n\nParagraph {n}.\n\n"))
        .collect::<String>();
    let (editor, cx) = open(cx, &content, None);
    click_menu_control(cx, "toggle-markdown-preview");
    draw(cx);
    let right = cx.debug_bounds("markdown-preview-scroll").unwrap();
    cx.simulate_event(ScrollWheelEvent {
        position: right.center(),
        delta: ScrollDelta::Pixels(point(px(0.0), px(-200.0))),
        ..Default::default()
    });
    draw(cx);
    let preview_offset = cx.read(|app| editor.read(app).markdown.scroll.offset());
    assert!(preview_offset.y < px(0.0));
    assert_eq!(cx.read(|app| editor.read(app).scroll_top), 0.0);

    let left = cx.debug_bounds("editor-area").unwrap();
    cx.simulate_event(ScrollWheelEvent {
        position: left.center(),
        delta: ScrollDelta::Pixels(point(px(0.0), px(120.0))),
        ..Default::default()
    });
    draw(cx);
    assert!(cx.read(|app| editor.read(app).scroll_top) > 0.0);
    assert_eq!(
        cx.read(|app| editor.read(app).markdown.scroll.offset()),
        preview_offset
    );

    // A normal edit retains the preview's reading position.
    edit(cx, &editor, |editor, cx| editor.insert_text("Text ", cx));
    draw(cx);
    assert_eq!(
        cx.read(|app| editor.read(app).markdown.scroll.offset()),
        preview_offset
    );
    edit(cx, &editor, |editor, cx| editor.new_buffer(cx));
    draw(cx);
    assert_eq!(
        cx.read(|app| editor.read(app).markdown.scroll.offset()),
        point(px(0.0), px(0.0))
    );
}

#[test]
fn native_file_menu_has_its_own_top_level_slot() {
    let menus = crate::menus::native_menus();
    let file_index = if cfg!(target_os = "macos") {
        assert_eq!(menus[0].name.as_ref(), "Ters");
        assert!(menus[0].items.iter().any(|item| {
            matches!(
                item,
                gpui::MenuItem::Action { name, action, .. }
                    if name.as_ref() == "About Ters" && action.as_any().is::<ShowAbout>()
            )
        }));
        1
    } else {
        0
    };
    assert_eq!(menus[file_index].name.as_ref(), "File");
    assert!(menus[file_index].items.iter().any(|item| {
        matches!(item, gpui::MenuItem::Action { action, .. } if action.as_any().is::<OpenFile>())
    }));
}

#[gpui::test]
fn about_menu_opens_and_dismisses_dialog(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "original", None);

    click_menu_control(cx, "menu-Help");
    click_menu_control(cx, "menu-item-About Ters");
    draw(cx);

    assert!(cx.read(|app| editor.read(app).about_open));
    assert!(cx.debug_bounds("about-dialog").is_some());
    assert_eq!(text(cx, &editor), "original");

    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(!cx.read(|app| editor.read(app).about_open));

    click_menu_control(cx, "menu-Help");
    click_menu_control(cx, "menu-item-About Ters");
    draw(cx);
    click_menu_control(cx, "about-close");
    assert!(!cx.read(|app| editor.read(app).about_open));
}

#[gpui::test]
fn file_menu_commands_preserve_unsaved_changes_on_cancel(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "", None);
    cx.simulate_keystrokes("h i");

    for selector in [
        "menu-item-New",
        "menu-item-Open…",
        "menu-item-Close Window",
        "menu-item-Quit",
    ] {
        click_menu_control(cx, "menu-File");
        click_menu_control(cx, selector);
        assert!(
            cx.has_pending_prompt(),
            "{selector} must confirm unsaved changes"
        );
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert_eq!(text(cx, &editor), "hi");
        assert!(dirty(cx, &editor));
        assert_eq!(cx.windows().len(), 1);
        draw(cx);
        assert_eq!(active_menu(cx, &editor), None);
    }

    click_menu_control(cx, "menu-File");
    click_menu_control(cx, "menu-item-New");
    cx.simulate_prompt_answer("Discard");
    cx.run_until_parked();
    assert_eq!(text(cx, &editor), "");
    assert!(!dirty(cx, &editor));
    cx.simulate_keystrokes("x");
    assert_eq!(text(cx, &editor), "x");
}

#[gpui::test]
fn file_menu_save_and_save_as_use_the_editor_handlers(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("ters-menu-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("original.txt");
    let copy = dir.join("copy.txt");
    let (editor, cx) = open(cx, "", Some(path.clone()));
    cx.simulate_keystrokes("h i");

    click_menu_control(cx, "menu-File");
    click_menu_control(cx, "menu-item-Save");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "hi");
    assert!(!dirty(cx, &editor));
    assert_eq!(cursor(cx, &editor), 2);

    click_menu_control(cx, "menu-File");
    click_menu_control(cx, "menu-item-Save As…");
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| Some(copy.clone()));
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), "hi");
    assert_eq!(
        cx.read(|app| editor.read(app).file_path.clone()),
        Some(copy)
    );
    assert!(!dirty(cx, &editor));
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
fn menu_keyboard_navigation_skips_separators_and_restores_focus(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "original", None);
    // New -> Open -> Save, skipping the separator. Enter invokes Save As for
    // an untitled buffer. Navigation and typing in the menu leave the text alone.
    cx.simulate_keystrokes("alt-f down down x enter");
    assert!(cx.did_prompt_for_new_path());
    assert_eq!(text(cx, &editor), "original");
    assert_eq!(cursor(cx, &editor), 0);
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();

    cx.simulate_keystrokes("secondary-a secondary-f f10 escape");
    assert_eq!(selection(cx, &editor), (0, 8));
    assert!(cx.read(|app| editor.read(app).find.open));
    assert!(cx.read(|app| editor.read(app).find.focused));
    draw(cx);
    assert_eq!(active_menu(cx, &editor), None);

    // Shortcuts continue to dispatch to the editor while the menu owns focus.
    cx.simulate_keystrokes("escape f10 secondary-s");
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
}

#[gpui::test]
fn menu_dismissal_switching_and_mouse_input(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "hello\nworld", None);
    click_menu_control(cx, "menu-File");
    click_menu_control(cx, "menu-File");
    draw(cx);
    assert_eq!(active_menu(cx, &editor), None);

    cx.simulate_keystrokes("f10 right");
    draw(cx);
    assert!(cx.debug_bounds("menu-item-Undo").is_some());
    assert_eq!(active_menu(cx, &editor).as_deref(), Some("Edit"));
    cx.simulate_keystrokes("left");
    draw(cx);
    assert!(cx.debug_bounds("menu-item-Save").is_some());
    assert_eq!(active_menu(cx, &editor).as_deref(), Some("File"));

    // Clicking outside the popup both dismisses it and reaches the editor.
    let bounds = cx.read(|app| editor.read(app).last_text_bounds.unwrap());
    let position = point(
        bounds.right() - gpui::px(10.0),
        bounds.top() + gpui::px(10.0),
    );
    cx.simulate_click(position, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    assert_eq!(active_menu(cx, &editor), None);
    assert_eq!(cursor(cx, &editor), 5);
    cx.simulate_keystrokes("!");
    assert_eq!(text(cx, &editor), "hello!\nworld");
}

#[gpui::test]
fn typing_and_editing_use_the_input_handler(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "", None);

    cx.simulate_keystrokes("h e l l o");
    assert_eq!(text(cx, &editor), "hello");
    assert_eq!(cursor(cx, &editor), 5);

    cx.simulate_keystrokes("left left");
    assert_eq!(cursor(cx, &editor), 3);

    cx.simulate_keystrokes("X");
    assert_eq!(text(cx, &editor), "helXlo");
    assert_eq!(cursor(cx, &editor), 4);

    cx.simulate_keystrokes("backspace");
    assert_eq!(text(cx, &editor), "hello");
    assert_eq!(cursor(cx, &editor), 3);

    cx.simulate_keystrokes("delete");
    assert_eq!(text(cx, &editor), "helo");

    assert!(dirty(cx, &editor));
}

#[gpui::test]
fn selection_clipboard_and_paste(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "hello world", None);

    cx.simulate_keystrokes("secondary-a secondary-c");
    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some("hello world")
    );
    assert_eq!(selection(cx, &editor), (0, 11));

    cx.simulate_keystrokes("secondary-x");
    assert_eq!(text(cx, &editor), "");

    cx.simulate_keystrokes("secondary-v");
    assert_eq!(text(cx, &editor), "hello world");
    assert_eq!(cursor(cx, &editor), 11);
}

#[gpui::test]
fn undo_and_redo(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "", None);

    cx.simulate_keystrokes("a b c");
    assert_eq!(text(cx, &editor), "abc");

    cx.simulate_keystrokes("secondary-z");
    assert_eq!(text(cx, &editor), "");

    cx.simulate_keystrokes("secondary-shift-z");
    assert_eq!(text(cx, &editor), "abc");
}

#[gpui::test]
fn word_and_line_navigation(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "alpha beta\ngamma delta", None);

    cx.simulate_keystrokes("alt-right");
    assert_eq!(cursor(cx, &editor), 5);
    cx.simulate_keystrokes("alt-right");
    assert_eq!(cursor(cx, &editor), 10);
    cx.simulate_keystrokes("down");
    assert_eq!(cursor(cx, &editor), 21);
    cx.simulate_keystrokes("end");
    assert_eq!(cursor(cx, &editor), 22);
    cx.simulate_keystrokes("home");
    assert_eq!(cursor(cx, &editor), 11);
    cx.simulate_keystrokes("up");
    assert_eq!(cursor(cx, &editor), 0);
}

#[gpui::test]
fn find_and_replace(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "one two one", None);

    cx.simulate_keystrokes("secondary-f");
    cx.simulate_keystrokes("o n e");

    let (open, query, matches, current) = cx.read(|app| {
        let editor = editor.read(app);
        (
            editor.find.open,
            editor.find.query.clone(),
            editor.find.matches.clone(),
            editor.find.current,
        )
    });
    assert!(open);
    assert_eq!(query, "one");
    assert_eq!(matches.len(), 2);
    assert_eq!(current, 0);
    assert_eq!(selection(cx, &editor), (0, 3));

    cx.simulate_keystrokes("enter");
    assert_eq!(selection(cx, &editor), (8, 11));

    edit(cx, &editor, |editor, cx| {
        editor.find.query.clear();
        editor.close_find(cx);
        editor.move_to(0, false, cx);
    });

    cx.dispatch_action(Replace);
    cx.simulate_keystrokes("o n e tab 1 enter");
    assert_eq!(text(cx, &editor), "1 two one");
    assert_eq!(selection(cx, &editor), (6, 9));

    cx.simulate_keystrokes("enter");
    assert_eq!(text(cx, &editor), "1 two 1");
}

#[gpui::test]
fn find_bar_is_not_modal(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "one two one", None);

    cx.simulate_keystrokes("secondary-f o n e");
    assert_eq!(cx.read(|app| editor.read(app).find.query.clone()), "one");

    draw(cx);
    let (bounds, char_width, line_height) = cx.read(|app| {
        let editor = editor.read(app);
        (
            editor.last_text_bounds.unwrap(),
            editor.char_width,
            editor.line_height,
        )
    });
    let position = point(
        bounds.left() + char_width * 2.2,
        bounds.top() + line_height * 0.5,
    );
    cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());

    assert!(cx.read(|app| editor.read(app).find.open));
    assert!(!cx.read(|app| editor.read(app).find.focused));

    cx.simulate_keystrokes("X");
    assert_eq!(text(cx, &editor), "onXe two one");
    assert_eq!(cx.read(|app| editor.read(app).find.query.clone()), "one");

    cx.simulate_keystrokes("secondary-f");
    assert!(cx.read(|app| editor.read(app).find.focused));
    cx.simulate_keystrokes("!");
    assert_eq!(cx.read(|app| editor.read(app).find.query.clone()), "one!");
    assert_eq!(text(cx, &editor), "onXe two one");
}

#[gpui::test]
fn replace_all(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "cat cat cat", None);

    cx.dispatch_action(Replace);
    cx.simulate_keystrokes("c a t tab d o g");
    cx.dispatch_action(ReplaceAll);

    assert_eq!(text(cx, &editor), "dog dog dog");
}

#[gpui::test]
fn goto_line(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "a\nb\nc", None);

    cx.simulate_keystrokes("secondary-g 2 enter");
    assert_eq!(cursor(cx, &editor), 2);
    assert_eq!(
        cx.read(|app| editor.read(app).line_col(editor.read(app).cursor)),
        (1, 0)
    );
}

#[gpui::test]
fn tabs_indent_and_outdent(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "x", None);

    cx.simulate_keystrokes("tab");
    assert_eq!(text(cx, &editor), "    x");
    assert_eq!(cursor(cx, &editor), 4);

    cx.simulate_keystrokes("secondary-a tab");
    assert_eq!(text(cx, &editor), "        x");

    cx.simulate_keystrokes("shift-tab");
    assert_eq!(text(cx, &editor), "    x");
}

#[gpui::test]
fn newline_preserves_indent_and_opens_braces(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "    foo", None);

    cx.simulate_keystrokes("secondary-end enter b a r");
    assert_eq!(text(cx, &editor), "    foo\n    bar");

    let (editor, cx) = open(cx, "{", None);
    cx.simulate_keystrokes("secondary-end enter");
    assert_eq!(text(cx, &editor), "{\n    ");
}

#[gpui::test]
fn unicode_backspace_removes_a_grapheme(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "", None);

    edit(cx, &editor, |editor, cx| editor.insert_text("héllo😊", cx));
    assert_eq!(cursor(cx, &editor), "héllo😊".len());

    cx.simulate_keystrokes("backspace");
    assert_eq!(text(cx, &editor), "héllo");
}

#[gpui::test]
fn open_and_save_file(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("ters-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("note.txt");
    std::fs::write(&path, "hello\nworld\n").unwrap();

    let (editor, cx) = open(cx, "", None);
    edit(cx, &editor, |editor, cx| editor.open_path(path.clone(), cx));

    assert_eq!(text(cx, &editor), "hello\nworld\n");
    assert!(!dirty(cx, &editor));

    edit(cx, &editor, |editor, cx| {
        editor.move_doc_end(false, cx);
        editor.insert_text("!", cx);
    });
    assert!(dirty(cx, &editor));

    cx.simulate_keystrokes("secondary-s");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello\nworld\n!");
    assert!(!dirty(cx, &editor));

    std::fs::remove_dir_all(&dir).ok();
}

#[gpui::test]
fn crlf_files_round_trip(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("ters-crlf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("crlf.txt");
    std::fs::write(&path, "a\r\nb\r\n").unwrap();

    let (editor, cx) = open(cx, "", None);
    edit(cx, &editor, |editor, cx| editor.open_path(path.clone(), cx));

    assert_eq!(text(cx, &editor), "a\nb\n");
    assert_eq!(cx.read(|app| editor.read(app).line_ending), "\r\n");

    edit(cx, &editor, |editor, cx| {
        editor.move_doc_end(false, cx);
        editor.insert_text("c", cx);
    });
    cx.simulate_keystrokes("secondary-s");

    assert_eq!(std::fs::read_to_string(&path).unwrap(), "a\r\nb\r\nc");

    std::fs::remove_dir_all(&dir).ok();
}

#[gpui::test]
fn ime_composition_tracks_the_marked_range(cx: &mut TestAppContext) {
    use gpui::EntityInputHandler;

    let (editor, cx) = open(cx, "abc", None);
    edit(cx, &editor, |editor, cx| editor.move_doc_end(false, cx));

    cx.update(|window, app| {
        editor.update(app, |editor, cx| {
            editor.replace_and_mark_text_in_range(None, "に", Some(0..1), window, cx);
        });
    });

    assert_eq!(text(cx, &editor), "abcに");
    assert_eq!(selection(cx, &editor), (3, "abcに".len()));
    assert_eq!(
        cx.read(|app| editor.read(app).marked_range.clone()),
        Some(3.."abcに".len())
    );

    cx.update(|window, app| {
        editor.update(app, |editor, cx| {
            editor.replace_text_in_range(None, "日本", window, cx);
        });
    });

    assert_eq!(text(cx, &editor), "abc日本");
    assert_eq!(cursor(cx, &editor), "abc日本".len());
}

#[gpui::test]
fn wheel_scrolling_does_not_snap_back_to_the_cursor(cx: &mut TestAppContext) {
    use gpui::{ScrollDelta, ScrollWheelEvent, px};

    let content = (0..200)
        .map(|index| format!("line {index} {}", "x".repeat(500)))
        .collect::<Vec<_>>()
        .join("\n");
    let (editor, cx) = open(cx, &content, None);
    draw(cx);

    let bounds = cx.read(|app| editor.read(app).last_text_bounds.unwrap());
    let position = point(
        bounds.left() + bounds.size.width * 0.5,
        bounds.top() + px(40.0),
    );

    cx.simulate_event(ScrollWheelEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.0), px(200.0))),
        ..Default::default()
    });

    assert!(cx.read(|app| editor.read(app).scroll_top) > 0.0);

    cx.simulate_event(ScrollWheelEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.0), px(120.0))),
        modifiers: Modifiers {
            shift: true,
            ..Default::default()
        },
        ..Default::default()
    });

    assert!(cx.read(|app| editor.read(app).scroll_left) > 0.0);
}

#[gpui::test]
fn scrollbar_thumbs_drag_without_changing_selection(cx: &mut TestAppContext) {
    use gpui::px;

    let content = (0..200)
        .map(|index| format!("line {index} {}", "x".repeat(500)))
        .collect::<Vec<_>>()
        .join("\n");
    let (editor, cx) = open(cx, &content, None);
    edit(cx, &editor, |editor, cx| {
        editor.move_to(1, false, cx);
        editor.select_to(4, cx);
    });
    draw(cx);

    let area = cx.debug_bounds("editor-area").unwrap();
    let bounds = cx.read(|app| editor.read(app).last_text_bounds.unwrap());
    for vertical in [true, false] {
        let start = if vertical {
            point(area.right() - px(5.0), bounds.top() + px(5.0))
        } else {
            point(bounds.left() + px(5.0), area.bottom() - px(5.0))
        };
        let end = if vertical {
            start + point(px(0.0), bounds.size.height * 0.25)
        } else {
            start + point(bounds.size.width * 0.25, px(0.0))
        };

        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        draw(cx);
        assert_eq!(selection(cx, &editor), (1, 4));
        assert_eq!(
            cx.read(|app| (editor.read(app).scroll_top, editor.read(app).scroll_left)),
            (0.0, 0.0),
            "grabbing a thumb must not jump the viewport"
        );

        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        draw(cx);
        cx.read(|app| {
            let editor = editor.read(app);
            let (changed, unchanged) = if vertical {
                (editor.scroll_top, editor.scroll_left)
            } else {
                (editor.scroll_left, editor.scroll_top)
            };
            assert!(changed > 0.0, "dragging the thumb must scroll its axis");
            assert_eq!(unchanged, 0.0);
        });
        assert_eq!(selection(cx, &editor), (1, 4));

        cx.simulate_mouse_move(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(start, MouseButton::Left, Modifiers::none());
        draw(cx);
        assert_eq!(
            cx.read(|app| (editor.read(app).scroll_top, editor.read(app).scroll_left)),
            (0.0, 0.0)
        );
        assert_eq!(selection(cx, &editor), (1, 4));
    }
}

#[gpui::test]
fn scrollbar_drags_reach_both_ends_and_release_outside_the_editor(cx: &mut TestAppContext) {
    use gpui::px;

    // Both axes have enough content to use the minimum thumb size.
    let content = format!("{}{}", "x".repeat(10_000), "\nline".repeat(3_000));
    let (editor, cx) = open(cx, &content, None);
    cx.dispatch_action(ToggleMarkdownPreview);
    draw(cx);
    let area = cx.debug_bounds("editor-area").unwrap();

    for index in 0..2 {
        let scrollbar = cx.read(|app| editor.read(app).scrollbars[index].unwrap());
        assert_eq!(scrollbar.thumb_length(), 20.0);
        let start = scrollbar.thumb.center();
        // Move across the pane boundary as well as beyond the track's end.
        let beyond_end = point(area.right() + px(40.0), area.bottom() + px(5.0));
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(beyond_end, MouseButton::Left, Modifiers::none());
        draw(cx);
        cx.read(|app| {
            let editor = editor.read(app);
            let scrollbar = editor.scrollbars[index].unwrap();
            if index == 0 {
                assert_eq!(editor.scroll_top, editor.max_scroll_top());
                assert_eq!(scrollbar.thumb.bottom(), scrollbar.track.bottom());
            } else {
                assert_eq!(editor.scroll_left, editor.max_scroll_left());
                assert_eq!(scrollbar.thumb.right(), scrollbar.track.right());
            }
        });
        assert_eq!(selection(cx, &editor), (0, 0));

        cx.simulate_mouse_up(beyond_end, MouseButton::Left, Modifiers::none());
        assert!(cx.read(|app| editor.read(app).scrollbar_drag.is_none()));
        cx.simulate_mouse_move(start, None, Modifiers::none());
        draw(cx);
        let end_thumb = cx.read(|app| {
            let editor = editor.read(app);
            if index == 0 {
                assert_eq!(editor.scroll_top, editor.max_scroll_top());
            } else {
                assert_eq!(editor.scroll_left, editor.max_scroll_left());
            }
            editor.scrollbars[index].unwrap().thumb
        });

        // A fresh drag from the far end can also reach the very beginning.
        let before_start = point(area.left() - px(5.0), area.top() - px(5.0));
        cx.simulate_mouse_down(end_thumb.center(), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(before_start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(before_start, MouseButton::Left, Modifiers::none());
        draw(cx);
        assert_eq!(
            cx.read(|app| (editor.read(app).scroll_top, editor.read(app).scroll_left)),
            (0.0, 0.0)
        );
        assert_eq!(selection(cx, &editor), (0, 0));
    }
    assert_eq!(
        cx.read(|app| editor.read(app).markdown.scroll.offset()),
        point(px(0.0), px(0.0))
    );
}

#[gpui::test]
fn scrollbar_track_clicks_scroll_and_missing_mouse_up_cancels_drag(cx: &mut TestAppContext) {
    let content = format!("{}{}", "x".repeat(500), "\nline".repeat(200));
    let (editor, cx) = open(cx, &content, None);
    draw(cx);

    for index in 0..2 {
        let scrollbar = cx.read(|app| editor.read(app).scrollbars[index].unwrap());
        cx.simulate_mouse_down(
            scrollbar.track.center(),
            MouseButton::Left,
            Modifiers::none(),
        );
        draw(cx);
        let scroll = cx.read(|app| {
            let editor = editor.read(app);
            let (scroll, max) = if index == 0 {
                (editor.scroll_top, editor.max_scroll_top())
            } else {
                (editor.scroll_left, editor.max_scroll_left())
            };
            assert!((scroll - max * 0.5).abs() < 0.01);
            (editor.scroll_top, editor.scroll_left)
        });

        // If release happened outside the window, an unpressed move cancels
        // the drag without moving the viewport or selecting text.
        cx.simulate_mouse_move(scrollbar.track.origin, None, Modifiers::none());
        draw(cx);
        assert!(cx.read(|app| editor.read(app).scrollbar_drag.is_none()));
        assert_eq!(
            cx.read(|app| (editor.read(app).scroll_top, editor.read(app).scroll_left)),
            scroll
        );
        assert_eq!(selection(cx, &editor), (0, 0));
    }
}

#[gpui::test]
fn cursor_visibility_scrolls_the_view(cx: &mut TestAppContext) {
    let content = (0..200)
        .map(|index| format!("line {index}"))
        .collect::<Vec<_>>()
        .join("\n");
    let (editor, cx) = open(cx, &content, None);

    edit(cx, &editor, |editor, cx| {
        editor.viewport = gpui::size(gpui::px(800.0), gpui::px(400.0));
        editor.move_doc_end(false, cx);
    });

    let scroll_top = cx.read(|app| editor.read(app).scroll_top);
    assert!(scroll_top > 0.0);
}

#[gpui::test]
fn mouse_click_moves_the_cursor(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "hello\nworld", None);
    draw(cx);

    let (bounds, char_width, line_height) = cx.read(|app| {
        let editor = editor.read(app);
        (
            editor.last_text_bounds.expect("text bounds after paint"),
            editor.char_width,
            editor.line_height,
        )
    });

    let position = point(
        bounds.left() + char_width * 2.2,
        bounds.top() + line_height * 0.5,
    );
    cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());

    assert_eq!(cursor(cx, &editor), 2);

    let second_line = point(
        bounds.left() + char_width * 1.2,
        bounds.top() + line_height * 1.5,
    );
    cx.simulate_mouse_down(second_line, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(second_line, MouseButton::Left, Modifiers::none());

    assert_eq!(cursor(cx, &editor), 7);
}

#[gpui::test]
fn window_title_reflects_path_and_dirt(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "", Some(PathBuf::from("/tmp/ters-note.txt")));
    draw(cx);

    assert_eq!(
        cx.window_title().as_deref(),
        Some("/tmp/ters-note.txt — Ters")
    );

    edit(cx, &editor, |editor, cx| editor.insert_text("x", cx));
    draw(cx);

    assert_eq!(
        cx.window_title().as_deref(),
        Some("/tmp/ters-note.txt • — Ters")
    );
}

#[gpui::test]
fn close_guard_prompts_for_dirty_buffers(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "", None);

    edit(cx, &editor, |editor, cx| editor.insert_text("x", cx));
    cx.simulate_keystrokes("secondary-w");

    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();

    assert_eq!(cx.windows().len(), 1);
    assert!(dirty(cx, &editor));
}

#[gpui::test]
fn close_guard_discard_closes_without_saving(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("ters-discard-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("discard.txt");
    std::fs::write(&path, "original").unwrap();

    let (editor, cx) = open(cx, "", None);
    edit(cx, &editor, |editor, cx| editor.open_path(path.clone(), cx));
    edit(cx, &editor, |editor, cx| {
        editor.move_doc_end(false, cx);
        editor.insert_text(" changed", cx);
    });

    cx.simulate_keystrokes("secondary-w");
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Discard");
    cx.run_until_parked();

    assert!(cx.windows().is_empty());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");

    std::fs::remove_dir_all(&dir).ok();
}

#[gpui::test]
fn save_as_for_untitled_buffer(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("ters-save-as-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("new.txt");

    let (editor, cx) = open(cx, "", None);
    edit(cx, &editor, |editor, cx| editor.insert_text("hello", cx));

    cx.simulate_keystrokes("secondary-s");
    assert!(cx.did_prompt_for_new_path());

    cx.simulate_new_path_selection(|_| Some(target.clone()));
    cx.run_until_parked();

    assert_eq!(std::fs::read_to_string(&target).unwrap(), "hello");
    assert_eq!(
        cx.read(|app| editor.read(app).file_path.clone()),
        Some(target)
    );
    assert!(!dirty(cx, &editor));

    std::fs::remove_dir_all(&dir).ok();
}

#[gpui::test]
fn close_guard_save_as_for_untitled_buffer(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("ters-close-save-as-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("closed.txt");

    let (editor, cx) = open(cx, "", None);
    edit(cx, &editor, |editor, cx| editor.insert_text("hello", cx));

    cx.simulate_keystrokes("secondary-w");
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Save");
    cx.run_until_parked();

    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| Some(target.clone()));
    cx.run_until_parked();

    assert!(cx.windows().is_empty());
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "hello");

    std::fs::remove_dir_all(&dir).ok();
}

#[gpui::test]
fn close_guard_save_writes_before_closing(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("ters-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("save.txt");
    std::fs::write(&path, "original").unwrap();

    let (editor, cx) = open(cx, "", None);
    edit(cx, &editor, |editor, cx| editor.open_path(path.clone(), cx));
    edit(cx, &editor, |editor, cx| {
        editor.move_doc_end(false, cx);
        editor.insert_text(" changed", cx);
    });

    cx.simulate_keystrokes("secondary-w");
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Save");
    cx.run_until_parked();

    assert!(cx.windows().is_empty());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "original changed");

    std::fs::remove_dir_all(&dir).ok();
}
