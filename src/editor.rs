//! The document model behind ters.
//!
//! `Editor` owns the buffer, selection, undo history, find state and the
//! platform file handles. It also implements GPUI's `EntityInputHandler` so
//! that typed text and IME composition are routed into the buffer.

use std::{
    ops::Range,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui::{
    App, Bounds, ClipboardItem, Context, EntityInputHandler, FocusHandle, Focusable,
    PathPromptOptions, Pixels, Point, PromptButton, PromptLevel, SharedString, UTF16Selection,
    Window, point, px, size,
};
use unicode_segmentation::UnicodeSegmentation;

#[cfg(any(not(target_os = "macos"), test))]
use gpui::AppContext;

use crate::mode::{EditingMode, VimState};
use crate::theme::{FONT_SIZE, LINE_HEIGHT, TAB_WIDTH, Theme};

const MAX_UNDO: usize = 250;
const UNDO_GROUP: Duration = Duration::from_millis(700);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum EditKind {
    Insert,
    Delete,
    Other,
}

#[derive(Clone)]
struct Snapshot {
    text: String,
    cursor: usize,
    anchor: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum FindField {
    #[default]
    Query,
    Replacement,
}

#[derive(Default)]
pub struct FindState {
    pub open: bool,
    /// True while the find fields should receive typed input. Clicking back
    /// into the document leaves the bar open but routes input to the buffer.
    pub focused: bool,
    pub replace_open: bool,
    pub query: String,
    pub replacement: String,
    pub active_field: FindField,
    pub matches: Vec<Range<usize>>,
    pub current: usize,
    pub case_sensitive: bool,
}

/// What should happen after an unsaved-changes prompt is answered.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PendingAction {
    New,
    Open,
    Close,
    Quit,
}

/// Geometry and display text for one visual row (possibly part of a logical line).
#[derive(Clone)]
pub struct LineGeom {
    pub line: usize,
    pub row: usize,
    pub start: usize,
    pub end: usize,
    pub shaped: gpui::ShapedLine,
    pub display: SharedString,
    /// Source byte offset (0..=line length) -> display column.
    pub src_to_col: Vec<usize>,
    /// Display column -> source byte offset (0..=line length).
    pub col_to_src: Vec<usize>,
    /// Display column -> byte offset inside `display`.
    pub col_to_byte: Vec<usize>,
    pub cols: usize,
}

impl LineGeom {
    pub fn x_for_source(&self, offset: usize) -> Pixels {
        let rel = offset
            .saturating_sub(self.start)
            .min(self.end.saturating_sub(self.start));
        let col = self
            .src_to_col
            .get(rel)
            .copied()
            .unwrap_or(self.cols)
            .min(self.cols);
        let byte = self
            .col_to_byte
            .get(col)
            .copied()
            .unwrap_or(self.display.len());
        self.shaped.x_for_index(byte)
    }

    pub fn source_for_x(&self, x: Pixels) -> usize {
        let byte = self.shaped.closest_index_for_x(x).min(self.display.len());
        let byte = self
            .display
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .chain(std::iter::once(self.display.len()))
            .take_while(|&i| i <= byte)
            .last()
            .unwrap_or(0);
        let col = self
            .display
            .get(..byte)
            .map(|s| s.chars().count())
            .unwrap_or(self.cols)
            .min(self.cols);
        let rel = self
            .col_to_src
            .get(col)
            .copied()
            .unwrap_or(self.end - self.start);
        self.start + rel
    }
}

/// Expand tabs into spaces for display, producing the maps needed to translate
/// between source byte offsets and display columns.
/// Continuation rows retain the tab stops of their logical line.
pub fn build_display(
    line: &str,
    initial_col: usize,
) -> (String, Vec<usize>, Vec<usize>, Vec<usize>, usize) {
    let mut display = String::with_capacity(line.len());
    let mut src_to_col = vec![0usize; line.len() + 1];
    let mut col_to_src = Vec::new();
    let mut col_to_byte = Vec::new();
    let mut col = 0usize;
    let mut display_byte = 0usize;

    let mut iter = line.char_indices().peekable();
    while let Some((i, ch)) = iter.next() {
        let next_i = iter.peek().map(|(j, _)| *j).unwrap_or(line.len());
        for slot in src_to_col.iter_mut().take(next_i).skip(i) {
            *slot = col;
        }
        if ch == '\t' {
            let spaces = TAB_WIDTH - ((initial_col + col) % TAB_WIDTH);
            for _ in 0..spaces {
                col_to_src.push(i);
                col_to_byte.push(display_byte);
                display.push(' ');
                display_byte += 1;
                col += 1;
            }
        } else {
            col_to_src.push(i);
            col_to_byte.push(display_byte);
            display.push(ch);
            display_byte += ch.len_utf8();
            col += 1;
        }
    }
    src_to_col[line.len()] = col;
    col_to_src.push(line.len());
    col_to_byte.push(display.len());
    (display, src_to_col, col_to_src, col_to_byte, col)
}

fn display_width(line: &str) -> usize {
    let mut col = 0;
    for ch in line.chars() {
        if ch == '\t' {
            col += TAB_WIDTH - (col % TAB_WIDTH);
        } else {
            col += 1;
        }
    }
    col
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Convert a UTF-16 offset inside `text` to a byte offset. Used for IME
/// selections, which are expressed relative to the text being composed.
fn utf16_to_byte_offset(text: &str, offset: usize) -> usize {
    let mut utf16 = 0;
    for (byte, ch) in text.char_indices() {
        if utf16 >= offset {
            return byte;
        }
        utf16 += ch.len_utf16();
    }
    text.len()
}

fn normalize_newlines(text: String) -> (String, &'static str) {
    if text.contains("\r\n") {
        (text.replace("\r\n", "\n"), "\r\n")
    } else if text.contains('\r') {
        (text.replace('\r', "\n"), "\r")
    } else {
        (text, if cfg!(windows) { "\r\n" } else { "\n" })
    }
}

pub struct Editor {
    pub text: String,
    pub cursor: usize,
    pub anchor: usize,
    pub preferred_col: Option<usize>,
    pub line_starts: Vec<usize>,
    pub max_display_cols: usize,
    pub file_path: Option<PathBuf>,
    pub saved_text: String,
    pub line_ending: &'static str,
    pub focus_handle: FocusHandle,
    #[cfg(any(not(target_os = "macos"), test))]
    pub menu_bar: gpui::Entity<crate::menu_bar::MenuBar>,
    pub marked_range: Option<Range<usize>>,
    pub scroll_top: f32,
    pub scroll_left: f32,
    pub scrollbars: [Option<crate::scrollbar::Scrollbar>; 2],
    pub scrollbar_drag: Option<crate::scrollbar::ScrollbarDrag>,
    pub line_height: Pixels,
    pub font_size: Pixels,
    pub char_width: Pixels,
    pub viewport: gpui::Size<Pixels>,
    pub last_text_bounds: Option<Bounds<Pixels>>,
    pub last_lines: Vec<LineGeom>,
    pub word_wrap: bool,
    pub wrapped_lines: Vec<LineGeom>,
    pub wrap_width: Option<Pixels>,
    pub wrap_cursor_row: Option<usize>,
    pub preferred_x: Option<Pixels>,
    pub theme: Theme,
    pub markdown: crate::markdown::MarkdownPreview,
    pub find: FindState,
    pub goto: Option<String>,
    pub status_message: Option<(String, Instant, bool)>,
    pub allow_close: bool,
    pub prompt_open: bool,
    pub about_open: bool,
    pub pending_after_save: Option<PendingAction>,
    pub editing_mode: EditingMode,
    pub vim: VimState,
    is_selecting: bool,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last_edit: Option<(EditKind, Instant)>,
}

impl Editor {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        text: String,
        path: Option<PathBuf>,
    ) -> Self {
        let (text, line_ending) = normalize_newlines(text);
        let focus_handle = cx.focus_handle().tab_stop(false);
        focus_handle.focus(window);

        #[cfg(any(not(target_os = "macos"), test))]
        let menu_bar = cx.new(|cx| crate::menu_bar::MenuBar::new(focus_handle.clone(), cx));

        let mut editor = Self {
            text,
            cursor: 0,
            anchor: 0,
            preferred_col: None,
            line_starts: vec![0],
            max_display_cols: 0,
            file_path: path,
            saved_text: String::new(),
            line_ending,
            focus_handle,
            #[cfg(any(not(target_os = "macos"), test))]
            menu_bar,
            marked_range: None,
            scroll_top: 0.0,
            scroll_left: 0.0,
            scrollbars: [None; 2],
            scrollbar_drag: None,
            line_height: px(LINE_HEIGHT),
            font_size: px(FONT_SIZE),
            char_width: px(8.0),
            viewport: size(px(0.0), px(0.0)),
            last_text_bounds: None,
            last_lines: Vec::new(),
            word_wrap: false,
            wrapped_lines: Vec::new(),
            wrap_width: None,
            wrap_cursor_row: None,
            preferred_x: None,
            theme: Theme::default(),
            markdown: crate::markdown::MarkdownPreview::default(),
            find: FindState::default(),
            goto: None,
            status_message: None,
            allow_close: false,
            prompt_open: false,
            about_open: false,
            pending_after_save: None,
            editing_mode: EditingMode::default(),
            vim: VimState::default(),
            is_selecting: false,
            undo: Vec::new(),
            redo: Vec::new(),
            last_edit: None,
        };
        editor.saved_text = editor.text.clone();
        editor.recompute_lines();
        editor
    }

    // ------------------------------------------------------------------
    // Buffer / line helpers
    // ------------------------------------------------------------------

    pub fn line_count(&self) -> usize {
        self.line_starts.len().max(1)
    }

    pub fn recompute_lines(&mut self) {
        self.invalidate_wrap();
        self.markdown.invalidate();
        self.line_starts.clear();
        self.line_starts.push(0);
        let mut max_cols = 0;
        let mut line_start = 0;
        for (i, b) in self.text.bytes().enumerate() {
            if b == b'\n' {
                max_cols = max_cols.max(display_width(&self.text[line_start..i]));
                self.line_starts.push(i + 1);
                line_start = i + 1;
            }
        }
        max_cols = max_cols.max(display_width(&self.text[line_start..]));
        self.max_display_cols = max_cols;
    }

    pub fn invalidate_wrap(&mut self) {
        self.wrapped_lines.clear();
        self.wrap_width = None;
        self.wrap_cursor_row = None;
        self.preferred_x = None;
    }

    pub fn visual_row_for_offset(&self, offset: usize) -> usize {
        if !self.word_wrap || self.wrapped_lines.is_empty() {
            return self.line_of(offset);
        }
        // A caret at a soft break may belong to either side. Preserve the row
        // chosen by a mouse click or vertical movement at that boundary.
        if offset == self.cursor
            && let Some(row) = self.wrap_cursor_row
            && let Some(geom) = self.wrapped_lines.get(row)
            && (geom.start..=geom.end).contains(&offset)
        {
            return row;
        }
        self.wrapped_lines
            .partition_point(|geom| geom.start <= offset)
            .saturating_sub(1)
    }

    pub fn visual_row_count(&self) -> usize {
        if self.word_wrap && !self.wrapped_lines.is_empty() {
            self.wrapped_lines.len()
        } else {
            self.line_count()
        }
    }

    pub fn position_for_offset(&self, offset: usize) -> (usize, Pixels) {
        let row = self.visual_row_for_offset(offset);
        let geom = if self.word_wrap {
            self.wrapped_lines.get(row)
        } else {
            self.last_lines.iter().find(|geom| geom.row == row)
        };
        let x = geom
            .map(|geom| geom.x_for_source(offset))
            .unwrap_or_else(|| self.char_width * self.display_col_of(offset) as f32);
        (row, x)
    }

    pub fn line_of(&self, offset: usize) -> usize {
        match self.line_starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        }
    }

    pub(crate) fn line_range(&self, line: usize) -> Range<usize> {
        let start = *self.line_starts.get(line).unwrap_or(&self.text.len());
        let end = if line + 1 < self.line_starts.len() {
            self.line_starts[line + 1] - 1
        } else {
            self.text.len()
        };
        start..end
    }

    pub fn line_col(&self, offset: usize) -> (usize, usize) {
        let offset = self.clamp_offset(offset);
        let line = self.line_of(offset);
        let start = self.line_starts[line];
        (line, self.text[start..offset].chars().count())
    }

    pub fn display_col_of(&self, offset: usize) -> usize {
        let offset = self.clamp_offset(offset);
        let line = self.line_of(offset);
        let start = self.line_starts[line];
        display_width(&self.text[start..offset])
    }

    pub fn offset_for_display_col(&self, line: usize, dcol: usize) -> usize {
        let range = self.line_range(line);
        let mut col = 0;
        for (i, ch) in self.text[range.clone()].char_indices() {
            if dcol <= col {
                return range.start + i;
            }
            let next = if ch == '\t' {
                col + TAB_WIDTH - (col % TAB_WIDTH)
            } else {
                col + 1
            };
            if dcol < next {
                return range.start + i;
            }
            col = next;
        }
        range.end
    }

    fn clamp_offset(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.text.len());
        while offset > 0 && !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    fn clamp_range(&self, range: Range<usize>) -> Range<usize> {
        let start = self.clamp_offset(range.start);
        let end = self.clamp_offset(range.end.max(start));
        start..end
    }

    // ------------------------------------------------------------------
    // Selection
    // ------------------------------------------------------------------

    pub fn selection_range(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    pub fn has_selection(&self) -> bool {
        self.anchor != self.cursor
    }

    pub fn selected_text(&self) -> String {
        let range = self.selection_range();
        self.text[range].to_string()
    }

    pub fn is_dirty(&self) -> bool {
        self.text != self.saved_text
    }

    pub fn display_name(&self) -> String {
        self.file_path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| "Untitled".to_string())
    }

    pub fn window_title(&self) -> String {
        let name = self
            .file_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "Untitled".to_string());
        let mark = if self.is_dirty() { " •" } else { "" };
        format!("{name}{mark} — {}", crate::menus::APP_NAME)
    }

    // ------------------------------------------------------------------
    // Undo / redo
    // ------------------------------------------------------------------

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            text: self.text.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        }
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.text = snapshot.text;
        self.cursor = self.clamp_offset(snapshot.cursor);
        self.anchor = self.clamp_offset(snapshot.anchor);
        self.marked_range = None;
        self.preferred_col = None;
        self.preferred_x = None;
        self.wrap_cursor_row = None;
        self.recompute_lines();
    }

    fn record_history(&mut self, before: Snapshot, kind: EditKind) {
        let now = Instant::now();
        let merge = matches!(kind, EditKind::Insert | EditKind::Delete)
            && self
                .last_edit
                .map(|(k, t)| k == kind && now.duration_since(t) < UNDO_GROUP)
                .unwrap_or(false)
            && !self.undo.is_empty();
        if !merge {
            self.undo.push(before);
            if self.undo.len() > MAX_UNDO {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
        self.last_edit = Some((kind, now));
    }

    fn break_group(&mut self) {
        self.last_edit = None;
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(snapshot) = self.undo.pop() {
            self.redo.push(self.snapshot());
            self.restore(snapshot);
            self.break_group();
            self.last_lines.clear();
            if self.find.open && !self.find.query.is_empty() {
                self.recompute_find_matches();
            }
            self.ensure_cursor_visible();
            cx.notify();
        }
    }

    pub fn redo(&mut self, cx: &mut Context<Self>) {
        if let Some(snapshot) = self.redo.pop() {
            self.undo.push(self.snapshot());
            self.restore(snapshot);
            self.break_group();
            self.last_lines.clear();
            if self.find.open && !self.find.query.is_empty() {
                self.recompute_find_matches();
            }
            self.ensure_cursor_visible();
            cx.notify();
        }
    }

    // ------------------------------------------------------------------
    // Mutation
    // ------------------------------------------------------------------

    pub(crate) fn edit_range_public(
        &mut self,
        range: Range<usize>,
        new_text: &str,
        kind: EditKind,
        cx: &mut Context<Self>,
    ) {
        self.edit_range(range, new_text, kind, cx);
    }

    fn edit_range(
        &mut self,
        range: Range<usize>,
        new_text: &str,
        kind: EditKind,
        cx: &mut Context<Self>,
    ) {
        let range = self.clamp_range(range);
        if range.is_empty() && new_text.is_empty() {
            return;
        }
        let before = self.snapshot();
        self.text.replace_range(range.clone(), new_text);
        self.cursor = self.clamp_offset(range.start + new_text.len());
        self.anchor = self.cursor;
        self.preferred_col = None;
        self.preferred_x = None;
        self.wrap_cursor_row = None;
        self.marked_range = None;
        self.recompute_lines();
        self.record_history(before, kind);
        self.after_edit(cx);
    }

    fn after_edit(&mut self, cx: &mut Context<Self>) {
        self.last_lines.clear();
        if self.find.open && !self.find.query.is_empty() {
            self.recompute_find_matches();
        }
        self.ensure_cursor_visible();
        cx.notify();
    }

    pub fn insert_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if text.is_empty() {
            return;
        }
        let kind = if text.chars().count() == 1 && !text.contains('\n') {
            EditKind::Insert
        } else {
            EditKind::Other
        };
        let range = self.selection_range();
        self.edit_range(range, text, kind, cx);
    }

    pub fn backspace(&mut self, cx: &mut Context<Self>) {
        if self.has_selection() {
            let range = self.selection_range();
            self.edit_range(range, "", EditKind::Delete, cx);
        } else if self.cursor > 0 {
            let previous = self.previous_boundary(self.cursor);
            self.edit_range(previous..self.cursor, "", EditKind::Delete, cx);
        }
    }

    pub fn delete_forward(&mut self, cx: &mut Context<Self>) {
        if self.has_selection() {
            let range = self.selection_range();
            self.edit_range(range, "", EditKind::Delete, cx);
        } else if self.cursor < self.text.len() {
            let next = self.next_boundary(self.cursor);
            self.edit_range(self.cursor..next, "", EditKind::Delete, cx);
        }
    }

    pub fn insert_newline(&mut self, cx: &mut Context<Self>) {
        let line = self.line_of(self.cursor);
        let range = self.line_range(line);
        let indent: String = self.text[range]
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let mut insert = String::from("\n");
        insert.push_str(&indent);
        if matches!(
            self.text[..self.cursor].chars().next_back(),
            Some('{') | Some('(') | Some('[')
        ) {
            insert.push_str("    ");
        }
        let selection = self.selection_range();
        self.edit_range(selection, &insert, EditKind::Insert, cx);
    }

    pub fn insert_tab(&mut self, cx: &mut Context<Self>) {
        if self.has_selection() {
            self.indent_selection(cx);
        } else {
            let col = self.display_col_of(self.cursor);
            let spaces = TAB_WIDTH - (col % TAB_WIDTH);
            let text = " ".repeat(spaces);
            let selection = self.selection_range();
            self.edit_range(selection, &text, EditKind::Other, cx);
        }
    }

    pub fn outdent(&mut self, cx: &mut Context<Self>) {
        let selection = self.selection_range();
        let first_line = self.line_of(selection.start);
        let last_line = self.line_of(selection.end.max(selection.start));
        let before = self.snapshot();
        let mut cursor = self.cursor;
        let mut anchor = self.anchor;

        for line in (first_line..=last_line).rev() {
            let range = self.line_range(line);
            let remove = {
                let line_text = &self.text[range.clone()];
                if line_text.starts_with('\t') {
                    1
                } else {
                    line_text
                        .chars()
                        .take(TAB_WIDTH)
                        .take_while(|c| *c == ' ')
                        .count()
                }
            };
            if remove > 0 {
                self.text
                    .replace_range(range.start..range.start + remove, "");
                if cursor > range.start {
                    cursor = cursor.saturating_sub(remove).max(range.start);
                }
                if anchor > range.start {
                    anchor = anchor.saturating_sub(remove).max(range.start);
                }
            }
        }

        self.cursor = self.clamp_offset(cursor);
        self.anchor = self.clamp_offset(anchor);
        self.preferred_col = None;
        self.preferred_x = None;
        self.wrap_cursor_row = None;
        self.recompute_lines();
        self.record_history(before, EditKind::Other);
        self.after_edit(cx);
    }

    fn indent_selection(&mut self, cx: &mut Context<Self>) {
        let selection = self.selection_range();
        let first_line = self.line_of(selection.start);
        let last_line = self.line_of(selection.end.max(selection.start));
        let before = self.snapshot();
        let mut cursor = self.cursor;
        let mut anchor = self.anchor;

        for line in (first_line..=last_line).rev() {
            let start = self.line_starts[line];
            self.text.insert_str(start, "    ");
            if cursor >= start {
                cursor += 4;
            }
            if anchor >= start {
                anchor += 4;
            }
        }

        self.cursor = self.clamp_offset(cursor);
        self.anchor = self.clamp_offset(anchor);
        self.preferred_col = None;
        self.preferred_x = None;
        self.wrap_cursor_row = None;
        self.recompute_lines();
        self.record_history(before, EditKind::Other);
        self.after_edit(cx);
    }

    // ------------------------------------------------------------------
    // Navigation
    // ------------------------------------------------------------------

    fn previous_boundary(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.text.len())
    }

    fn prev_char(&self, offset: usize) -> Option<char> {
        self.text[..offset].chars().next_back()
    }

    fn next_char(&self, offset: usize) -> Option<char> {
        self.text[offset..].chars().next()
    }

    fn word_left_offset(&self, offset: usize) -> usize {
        let mut i = offset;
        while let Some(c) = self.prev_char(i) {
            if c.is_whitespace() {
                i -= c.len_utf8();
            } else {
                break;
            }
        }
        while let Some(c) = self.prev_char(i) {
            if is_word_char(c) {
                i -= c.len_utf8();
            } else {
                break;
            }
        }
        i
    }

    fn word_right_offset(&self, offset: usize) -> usize {
        let mut i = offset;
        while let Some(c) = self.next_char(i) {
            if c.is_whitespace() {
                i += c.len_utf8();
            } else {
                break;
            }
        }
        while let Some(c) = self.next_char(i) {
            if is_word_char(c) {
                i += c.len_utf8();
            } else {
                break;
            }
        }
        i
    }

    pub fn move_to(&mut self, offset: usize, select: bool, cx: &mut Context<Self>) {
        let offset = self.clamp_offset(offset);
        if !select {
            self.anchor = offset;
        }
        self.cursor = offset;
        self.preferred_col = None;
        self.preferred_x = None;
        self.wrap_cursor_row = None;
        self.break_group();
        self.ensure_cursor_visible();
        cx.notify();
    }

    pub fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.cursor = self.clamp_offset(offset);
        self.preferred_col = None;
        self.preferred_x = None;
        self.wrap_cursor_row = None;
        self.break_group();
        self.ensure_cursor_visible();
        cx.notify();
    }

    pub fn move_left(&mut self, select: bool, cx: &mut Context<Self>) {
        if !select && self.has_selection() {
            let start = self.selection_range().start;
            self.move_to(start, false, cx);
        } else if select {
            let target = self.previous_boundary(self.cursor);
            self.select_to(target, cx);
        } else {
            let target = self.previous_boundary(self.cursor);
            self.move_to(target, false, cx);
        }
    }

    pub fn move_right(&mut self, select: bool, cx: &mut Context<Self>) {
        if !select && self.has_selection() {
            let end = self.selection_range().end;
            self.move_to(end, false, cx);
        } else if select {
            let target = self.next_boundary(self.cursor);
            self.select_to(target, cx);
        } else {
            let target = self.next_boundary(self.cursor);
            self.move_to(target, false, cx);
        }
    }

    pub fn move_word_left(&mut self, select: bool, cx: &mut Context<Self>) {
        let target = self.word_left_offset(self.cursor);
        if select {
            self.select_to(target, cx);
        } else {
            self.move_to(target, false, cx);
        }
    }

    pub fn move_word_right(&mut self, select: bool, cx: &mut Context<Self>) {
        let target = self.word_right_offset(self.cursor);
        if select {
            self.select_to(target, cx);
        } else {
            self.move_to(target, false, cx);
        }
    }

    fn move_vertical(&mut self, delta: isize, select: bool, cx: &mut Context<Self>) {
        if self.word_wrap && !self.wrapped_lines.is_empty() {
            let (row, x) = self.position_for_offset(self.cursor);
            let x = self.preferred_x.unwrap_or(x);
            let target =
                (row as isize + delta).clamp(0, self.wrapped_lines.len() as isize - 1) as usize;
            let offset = self.wrapped_lines[target].source_for_x(x);
            self.cursor = offset;
            if !select {
                self.anchor = offset;
            }
            self.wrap_cursor_row = Some(target);
            self.preferred_x = Some(x);
            self.break_group();
            self.ensure_cursor_visible();
            cx.notify();
            return;
        }
        let line = self.line_of(self.cursor);
        let col = self
            .preferred_col
            .unwrap_or_else(|| self.display_col_of(self.cursor));
        self.preferred_col = Some(col);
        let target_line =
            (line as isize + delta).clamp(0, self.line_count().saturating_sub(1) as isize) as usize;
        let offset = self.offset_for_display_col(target_line, col);
        if !select {
            self.anchor = offset;
        }
        self.cursor = offset;
        self.break_group();
        self.ensure_cursor_visible();
        cx.notify();
    }

    pub fn move_up(&mut self, select: bool, cx: &mut Context<Self>) {
        self.move_vertical(-1, select, cx);
    }

    pub fn move_down(&mut self, select: bool, cx: &mut Context<Self>) {
        self.move_vertical(1, select, cx);
    }

    pub fn move_line_start(&mut self, select: bool, cx: &mut Context<Self>) {
        let line = self.line_of(self.cursor);
        let range = self.line_range(line);
        let first_non_ws = self.text[range.clone()]
            .char_indices()
            .find(|(_, c)| !c.is_whitespace())
            .map(|(i, _)| range.start + i)
            .unwrap_or(range.end);
        let target = if self.cursor == first_non_ws {
            range.start
        } else {
            first_non_ws
        };
        if select {
            self.select_to(target, cx);
        } else {
            self.move_to(target, false, cx);
        }
    }

    pub fn move_line_end(&mut self, select: bool, cx: &mut Context<Self>) {
        let line = self.line_of(self.cursor);
        let target = self.line_range(line).end;
        if select {
            self.select_to(target, cx);
        } else {
            self.move_to(target, false, cx);
        }
    }

    pub fn move_doc_start(&mut self, select: bool, cx: &mut Context<Self>) {
        if select {
            self.select_to(0, cx);
        } else {
            self.move_to(0, false, cx);
        }
    }

    pub fn move_doc_end(&mut self, select: bool, cx: &mut Context<Self>) {
        let end = self.text.len();
        if select {
            self.select_to(end, cx);
        } else {
            self.move_to(end, false, cx);
        }
    }

    fn page_lines(&self) -> isize {
        let line_height = f32::from(self.line_height).max(1.0);
        let height = f32::from(self.viewport.height).max(line_height);
        ((height / line_height).floor() as isize - 1).max(1)
    }

    pub fn page_up(&mut self, select: bool, cx: &mut Context<Self>) {
        let delta = -self.page_lines();
        self.move_vertical(delta, select, cx);
    }

    pub fn page_down(&mut self, select: bool, cx: &mut Context<Self>) {
        let delta = self.page_lines();
        self.move_vertical(delta, select, cx);
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.anchor = 0;
        self.cursor = self.text.len();
        self.preferred_col = None;
        self.preferred_x = None;
        self.wrap_cursor_row = None;
        self.break_group();
        self.ensure_cursor_visible();
        cx.notify();
    }

    pub fn select_word_at(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = self.clamp_offset(offset);
        let mut start = offset;
        while let Some(c) = self.prev_char(start) {
            if is_word_char(c) {
                start -= c.len_utf8();
            } else {
                break;
            }
        }
        let mut end = offset;
        while let Some(c) = self.next_char(end) {
            if is_word_char(c) {
                end += c.len_utf8();
            } else {
                break;
            }
        }
        self.anchor = start;
        self.cursor = end;
        self.preferred_col = None;
        self.preferred_x = None;
        self.wrap_cursor_row = None;
        self.break_group();
        self.ensure_cursor_visible();
        cx.notify();
    }

    pub fn select_line_at(&mut self, offset: usize, cx: &mut Context<Self>) {
        let line = self.line_of(self.clamp_offset(offset));
        let start = self.line_starts[line];
        let end = if line + 1 < self.line_starts.len() {
            self.line_starts[line + 1]
        } else {
            self.text.len()
        };
        self.anchor = start;
        self.cursor = end;
        self.preferred_col = None;
        self.preferred_x = None;
        self.wrap_cursor_row = None;
        self.break_group();
        self.ensure_cursor_visible();
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Scrolling
    // ------------------------------------------------------------------

    pub fn max_scroll_top(&self) -> f32 {
        (self.visual_row_count() as f32 * f32::from(self.line_height)
            - f32::from(self.viewport.height))
        .max(0.0)
    }

    pub fn max_scroll_left(&self) -> f32 {
        if self.word_wrap {
            return 0.0;
        }
        (self.max_display_cols as f32 * f32::from(self.char_width)
            + f32::from(self.char_width) * 2.0
            - f32::from(self.viewport.width))
        .max(0.0)
    }

    pub fn scroll_by(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        self.scroll_top = (self.scroll_top + dy).clamp(0.0, self.max_scroll_top());
        self.scroll_left = (self.scroll_left + dx).clamp(0.0, self.max_scroll_left());
        cx.notify();
    }

    pub fn ensure_cursor_visible(&mut self) {
        // Reflow after an edit happens during layout; don't scroll using stale
        // logical-line coordinates while waiting for the new rows.
        if self.word_wrap && self.wrap_width.is_none() {
            self.scroll_left = 0.0;
            return;
        }
        let (line, x) = self.position_for_offset(self.cursor);
        let line_height = f32::from(self.line_height).max(1.0);
        let char_width = f32::from(self.char_width).max(1.0);
        let viewport_height = f32::from(self.viewport.height);
        let viewport_width = f32::from(self.viewport.width);

        if viewport_height > 0.0 {
            let top = line as f32 * line_height;
            let bottom = top + line_height;
            if top < self.scroll_top {
                self.scroll_top = top;
            }
            if bottom > self.scroll_top + viewport_height {
                self.scroll_top = bottom - viewport_height;
            }
        }

        if viewport_width > 0.0 && !self.word_wrap {
            let x = f32::from(x);
            if x < self.scroll_left {
                self.scroll_left = x;
            }
            if x + char_width > self.scroll_left + viewport_width {
                self.scroll_left = x + char_width - viewport_width;
            }
        }

        self.scroll_top = self.scroll_top.clamp(0.0, self.max_scroll_top());
        self.scroll_left = self.scroll_left.clamp(0.0, self.max_scroll_left());
    }

    // ------------------------------------------------------------------
    // Mouse / hit testing
    // ------------------------------------------------------------------

    pub fn offset_for_window_point(&self, position: Point<Pixels>) -> Option<usize> {
        let bounds = self.last_text_bounds?;
        let local = point(position.x - bounds.left(), position.y - bounds.top());
        Some(self.offset_for_local_point(local))
    }

    fn offset_for_local_point(&self, local: Point<Pixels>) -> usize {
        let content_x = local.x + px(self.scroll_left);
        let content_y = local.y + px(self.scroll_top);
        let line_height = f32::from(self.line_height).max(1.0);
        let line = (f32::from(content_y) / line_height).floor().max(0.0) as usize;
        let line = line.min(self.visual_row_count().saturating_sub(1));

        if self.word_wrap
            && let Some(geom) = self.wrapped_lines.get(line)
        {
            return geom.source_for_x(content_x);
        }

        if let Some(geom) = self.last_lines.iter().find(|g| g.line == line) {
            geom.source_for_x(content_x)
        } else {
            let char_width = f32::from(self.char_width).max(1.0);
            let dcol = (f32::from(content_x) / char_width).round().max(0.0) as usize;
            self.offset_for_display_col(line, dcol)
        }
    }

    pub fn is_selecting(&self) -> bool {
        self.is_selecting
    }

    pub fn set_selecting(&mut self, selecting: bool) {
        self.is_selecting = selecting;
    }

    // ------------------------------------------------------------------
    // Clipboard
    // ------------------------------------------------------------------

    pub fn copy(&mut self, cx: &mut Context<Self>) {
        if self.has_selection() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.selected_text()));
            self.set_status("Copied", false);
        }
        cx.notify();
    }

    pub fn cut(&mut self, cx: &mut Context<Self>) {
        if self.has_selection() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.selected_text()));
            let range = self.selection_range();
            self.edit_range(range, "", EditKind::Other, cx);
            self.set_status("Cut", false);
        }
    }

    pub fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = text.replace("\r\n", "\n").replace('\r', "\n");
            self.insert_text(&text, cx);
        }
    }

    // ------------------------------------------------------------------
    // Find / replace
    // ------------------------------------------------------------------

    pub fn open_find(&mut self, replace: bool, cx: &mut Context<Self>) {
        let selection = self.selection_range();
        if !selection.is_empty() && !self.text[selection.clone()].contains('\n') {
            self.find.query = self.text[selection].to_string();
        }
        self.find.open = true;
        self.find.focused = true;
        self.find.replace_open = replace;
        self.find.active_field = FindField::Query;
        self.goto = None;
        self.recompute_and_select_from_cursor(cx);
        cx.notify();
    }

    pub fn close_find(&mut self, cx: &mut Context<Self>) {
        self.find.open = false;
        self.find.focused = false;
        self.find.replace_open = false;
        self.find.matches.clear();
        self.find.current = 0;
        cx.notify();
    }

    fn recompute_find_matches(&mut self) {
        self.find.matches.clear();
        if self.find.query.is_empty() {
            self.find.current = 0;
            return;
        }
        let haystack = if self.find.case_sensitive {
            self.text.clone()
        } else {
            self.text.to_ascii_lowercase()
        };
        let needle = if self.find.case_sensitive {
            self.find.query.clone()
        } else {
            self.find.query.to_ascii_lowercase()
        };
        if needle.is_empty() {
            return;
        }
        let mut start = 0;
        while start <= haystack.len() {
            match haystack[start..].find(&needle) {
                Some(index) => {
                    let position = start + index;
                    self.find.matches.push(position..position + needle.len());
                    start = position + needle.len().max(1);
                }
                None => break,
            }
        }
        if self.find.current >= self.find.matches.len() {
            self.find.current = 0;
        }
    }

    fn recompute_and_select_from_cursor(&mut self, cx: &mut Context<Self>) {
        self.recompute_find_matches();
        if let Some(index) = self
            .find
            .matches
            .iter()
            .position(|range| range.start >= self.cursor)
        {
            self.find.current = index;
        } else if !self.find.matches.is_empty() {
            self.find.current = 0;
        }
        self.select_current_match(cx);
    }

    fn select_current_match(&mut self, cx: &mut Context<Self>) {
        if let Some(range) = self.find.matches.get(self.find.current).cloned() {
            self.anchor = range.start;
            self.cursor = range.end;
            self.preferred_col = None;
            self.preferred_x = None;
            self.wrap_cursor_row = None;
            self.ensure_cursor_visible();
            cx.notify();
        }
    }

    pub fn find_next(&mut self, cx: &mut Context<Self>) {
        if self.find.matches.is_empty() {
            return;
        }
        self.find.current = (self.find.current + 1) % self.find.matches.len();
        self.select_current_match(cx);
    }

    pub fn find_prev(&mut self, cx: &mut Context<Self>) {
        if self.find.matches.is_empty() {
            return;
        }
        self.find.current =
            (self.find.current + self.find.matches.len() - 1) % self.find.matches.len();
        self.select_current_match(cx);
    }

    pub fn replace_current(&mut self, cx: &mut Context<Self>) {
        if let Some(range) = self.find.matches.get(self.find.current).cloned() {
            let replacement = self.find.replacement.clone();
            self.edit_range(range, &replacement, EditKind::Other, cx);
            self.recompute_and_select_from_cursor(cx);
        }
    }

    pub fn replace_all(&mut self, cx: &mut Context<Self>) {
        if self.find.matches.is_empty() {
            return;
        }
        let before = self.snapshot();
        let replacement = self.find.replacement.clone();
        let matches = self.find.matches.clone();
        let mut new_text = String::with_capacity(self.text.len());
        let mut last = 0;
        for range in &matches {
            new_text.push_str(&self.text[last..range.start]);
            new_text.push_str(&replacement);
            last = range.end;
        }
        new_text.push_str(&self.text[last..]);

        self.text = new_text;
        self.cursor = 0;
        self.anchor = 0;
        self.preferred_col = None;
        self.preferred_x = None;
        self.wrap_cursor_row = None;
        self.marked_range = None;
        self.recompute_lines();
        self.record_history(before, EditKind::Other);
        self.recompute_find_matches();
        self.after_edit(cx);
    }

    pub fn find_input(&mut self, text: &str, cx: &mut Context<Self>) {
        if text.contains('\n') || text.contains('\r') {
            return;
        }
        match self.find.active_field {
            FindField::Query => self.find.query.push_str(text),
            FindField::Replacement => self.find.replacement.push_str(text),
        }
        if self.find.active_field == FindField::Query {
            self.recompute_and_select_from_cursor(cx);
        }
        cx.notify();
    }

    pub fn find_backspace(&mut self, cx: &mut Context<Self>) {
        match self.find.active_field {
            FindField::Query => {
                self.find.query.pop();
                self.recompute_and_select_from_cursor(cx);
            }
            FindField::Replacement => {
                self.find.replacement.pop();
            }
        }
        cx.notify();
    }

    pub fn open_goto(&mut self, cx: &mut Context<Self>) {
        self.goto = Some(String::new());
        self.find.open = false;
        self.find.focused = false;
        self.find.replace_open = false;
        cx.notify();
    }

    pub fn goto_input(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(buffer) = &mut self.goto {
            if text.chars().all(|c| c.is_ascii_digit()) {
                buffer.push_str(text);
            }
            cx.notify();
        }
    }

    pub fn goto_backspace(&mut self, cx: &mut Context<Self>) {
        if let Some(buffer) = &mut self.goto {
            buffer.pop();
            cx.notify();
        }
    }

    pub fn goto_commit(&mut self, cx: &mut Context<Self>) {
        if let Some(buffer) = self.goto.take()
            && let Ok(number) = buffer.parse::<usize>()
        {
            let line = number
                .saturating_sub(1)
                .min(self.line_count().saturating_sub(1));
            let offset = self.line_starts[line];
            self.anchor = offset;
            self.cursor = offset;
            self.preferred_col = None;
            self.preferred_x = None;
            self.wrap_cursor_row = None;
            self.ensure_cursor_visible();
        }
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Files
    // ------------------------------------------------------------------

    pub(crate) fn set_status(&mut self, message: impl Into<String>, error: bool) {
        self.status_message = Some((message.into(), Instant::now(), error));
    }

    pub fn status_line(&self) -> Option<(String, bool)> {
        self.status_message
            .as_ref()
            .and_then(|(message, at, error)| {
                if at.elapsed() < Duration::from_secs(4) {
                    Some((message.clone(), *error))
                } else {
                    None
                }
            })
    }

    pub fn new_buffer(&mut self, cx: &mut Context<Self>) {
        self.markdown.reset_scroll();
        self.text.clear();
        self.cursor = 0;
        self.anchor = 0;
        self.preferred_col = None;
        self.preferred_x = None;
        self.wrap_cursor_row = None;
        self.file_path = None;
        self.saved_text.clear();
        self.line_ending = if cfg!(windows) { "\r\n" } else { "\n" };
        self.undo.clear();
        self.redo.clear();
        self.last_edit = None;
        self.scroll_top = 0.0;
        self.scroll_left = 0.0;
        self.find = FindState::default();
        self.goto = None;
        self.marked_range = None;
        self.recompute_lines();
        self.last_lines.clear();
        cx.notify();
    }

    pub fn open_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        match std::fs::read_to_string(&path) {
            Ok(contents) => {
                self.markdown.reset_scroll();
                let (text, line_ending) = normalize_newlines(contents);
                self.text = text;
                self.file_path = Some(path);
                self.saved_text = self.text.clone();
                self.line_ending = line_ending;
                self.cursor = 0;
                self.anchor = 0;
                self.preferred_col = None;
                self.preferred_x = None;
                self.wrap_cursor_row = None;
                self.scroll_top = 0.0;
                self.scroll_left = 0.0;
                self.undo.clear();
                self.redo.clear();
                self.last_edit = None;
                self.marked_range = None;
                self.find = FindState::default();
                self.goto = None;
                self.recompute_lines();
                self.last_lines.clear();
                self.set_status(format!("Opened {}", self.display_name()), false);
            }
            Err(error) => {
                self.set_status(format!("Could not open {}: {error}", path.display()), true);
            }
        }
        cx.notify();
    }

    fn save_sync(&mut self) -> bool {
        let Some(path) = self.file_path.clone() else {
            return false;
        };
        let mut contents = self.text.clone();
        if self.line_ending != "\n" {
            contents = contents.replace('\n', self.line_ending);
        }
        match std::fs::write(&path, contents) {
            Ok(()) => {
                self.saved_text = self.text.clone();
                self.set_status(format!("Saved {}", path.display()), false);
                true
            }
            Err(error) => {
                self.set_status(format!("Could not save {}: {error}", path.display()), true);
                false
            }
        }
    }

    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_path.is_some() {
            self.save_sync();
            cx.notify();
        } else {
            self.save_as(window, cx);
        }
    }

    pub fn save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let directory = self
            .file_path
            .as_ref()
            .and_then(|path| path.parent())
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let suggested = self
            .file_path
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("untitled.txt")
            .to_string();

        let receiver = cx.prompt_for_new_path(&directory, Some(&suggested));
        let this = cx.entity().downgrade();
        window
            .spawn(cx, async move |cx| {
                if let Ok(Ok(Some(path))) = receiver.await {
                    this.update_in(cx, |editor, window, cx| {
                        window.focus(&editor.focus_handle);
                        let saved = editor.write_to(&path);
                        let pending = editor.pending_after_save.take();
                        if saved && let Some(action) = pending {
                            editor.perform(action, window, cx);
                        }
                        cx.notify();
                    })
                    .ok();
                } else {
                    this.update_in(cx, |editor, window, _cx| {
                        editor.pending_after_save = None;
                        window.focus(&editor.focus_handle);
                    })
                    .ok();
                }
            })
            .detach();
    }

    fn write_to(&mut self, path: &Path) -> bool {
        let mut contents = self.text.clone();
        if self.line_ending != "\n" {
            contents = contents.replace('\n', self.line_ending);
        }
        match std::fs::write(path, contents) {
            Ok(()) => {
                self.file_path = Some(path.to_path_buf());
                self.saved_text = self.text.clone();
                self.set_status(format!("Saved {}", path.display()), false);
                true
            }
            Err(error) => {
                self.set_status(format!("Could not save {}: {error}", path.display()), true);
                false
            }
        }
    }

    pub fn open_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open".into()),
        });
        let this = cx.entity().downgrade();
        window
            .spawn(cx, async move |cx| {
                if let Ok(Ok(Some(paths))) = receiver.await
                    && let Some(path) = paths.into_iter().next()
                {
                    this.update_in(cx, |editor, window, cx| {
                        window.focus(&editor.focus_handle);
                        editor.open_path(path, cx);
                    })
                    .ok();
                } else {
                    this.update_in(cx, |editor, window, _cx| {
                        window.focus(&editor.focus_handle);
                    })
                    .ok();
                }
            })
            .detach();
    }

    pub fn perform(&mut self, action: PendingAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            PendingAction::New => self.new_buffer(cx),
            PendingAction::Open => self.open_dialog(window, cx),
            PendingAction::Close | PendingAction::Quit => {
                self.allow_close = true;
                window.remove_window();
            }
        }
    }

    pub fn confirm_unsaved(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        action: PendingAction,
    ) {
        if !self.is_dirty() {
            self.perform(action, window, cx);
            return;
        }
        if self.prompt_open {
            return;
        }
        self.prompt_open = true;

        let receiver = window.prompt(
            PromptLevel::Warning,
            "You have unsaved changes",
            Some("Save your changes before continuing?"),
            &[
                PromptButton::Cancel("Cancel".into()),
                PromptButton::Other("Discard".into()),
                PromptButton::Ok("Save".into()),
            ],
            cx,
        );
        let this = cx.entity().downgrade();
        window
            .spawn(cx, async move |cx| {
                let choice = receiver.await.unwrap_or(0);
                this.update_in(cx, |editor, window, cx| {
                    editor.prompt_open = false;
                    window.focus(&editor.focus_handle);
                    match choice {
                        1 => editor.perform(action, window, cx),
                        2 => {
                            if editor.file_path.is_some() {
                                if editor.save_sync() {
                                    editor.perform(action, window, cx);
                                } else {
                                    cx.notify();
                                }
                            } else {
                                editor.pending_after_save = Some(action);
                                editor.save_as(window, cx);
                            }
                        }
                        _ => {}
                    }
                })
                .ok();
            })
            .detach();
    }

    // ------------------------------------------------------------------
    // UTF-16 conversion (for the platform input handler)
    // ------------------------------------------------------------------

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for ch in self.text.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;
        for ch in self.text.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }
        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }
}

impl Focusable for Editor {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.clamp_range(self.range_from_utf16(&range_utf16));
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.text[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selection_range()),
            reversed: self.cursor < self.anchor,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.find.open && self.find.focused {
            self.find_input(new_text, cx);
            return;
        }
        if self.goto.is_some() {
            self.goto_input(new_text, cx);
            return;
        }
        if self.handle_vim_text_input(new_text, cx) {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|range| self.range_from_utf16(range))
            .or(self.marked_range.clone())
            .unwrap_or(self.selection_range());
        self.marked_range = None;
        let kind = if new_text.chars().count() == 1 && !new_text.contains('\n') {
            EditKind::Insert
        } else {
            EditKind::Other
        };
        self.edit_range(range, new_text, kind, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.find.open && self.find.focused {
            self.find_input(new_text, cx);
            return;
        }
        if self.goto.is_some() {
            self.goto_input(new_text, cx);
            return;
        }
        if self.handle_vim_text_input(new_text, cx) {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|range| self.range_from_utf16(range))
            .or(self.marked_range.clone())
            .unwrap_or(self.selection_range());
        let range = self.clamp_range(range);
        let before = self.snapshot();
        self.text.replace_range(range.clone(), new_text);
        self.marked_range = if new_text.is_empty() {
            None
        } else {
            Some(range.start..range.start + new_text.len())
        };
        let base = range.start;
        let selection = new_selected_range_utf16
            .map(|selection| {
                let start = utf16_to_byte_offset(new_text, selection.start);
                let end = utf16_to_byte_offset(new_text, selection.end);
                base + start..base + end
            })
            .unwrap_or_else(|| {
                let end = base + new_text.len();
                end..end
            });
        self.cursor = self.clamp_offset(selection.end);
        self.anchor = self.clamp_offset(selection.start);
        self.preferred_col = None;
        self.preferred_x = None;
        self.wrap_cursor_row = None;
        self.recompute_lines();
        self.record_history(before, EditKind::Other);
        self.after_edit(cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        let offset = self.clamp_offset(range.start);
        let (line, x) = self.position_for_offset(offset);
        let x = bounds.left() + x - px(self.scroll_left);
        let y = bounds.top() + self.line_height * line as f32 - px(self.scroll_top);
        Some(Bounds::new(point(x, y), size(px(2.0), self.line_height)))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let bounds = self.last_text_bounds?;
        let local = bounds.localize(&point)?;
        let offset = self.offset_for_local_point(local);
        Some(self.offset_to_utf16(offset))
    }
}
