use gpui::Context;

use crate::editor::Editor;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum EditingMode {
    #[default]
    Standard,
    Vim,
    Emacs,
    Nano,
}

impl EditingMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::Vim => "Vim",
            Self::Emacs => "Emacs",
            Self::Nano => "Nano",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VimMode {
    #[default]
    Normal,
    Insert,
    Visual,
    VisualLine,
    Command,
}

impl VimMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Insert => "INSERT",
            Self::Visual => "VISUAL",
            Self::VisualLine => "VISUAL LINE",
            Self::Command => "COMMAND",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct VimState {
    pub mode: VimMode,
    pub pending: String,
    pub command_line: String,
    /// Anchor for visual modes (byte offset).
    pub visual_anchor: usize,
}

impl Editor {
    pub fn editing_mode_label(&self) -> String {
        match self.editing_mode {
            EditingMode::Standard => "Standard".to_string(),
            EditingMode::Vim => format!("Vim — {}", self.vim.mode.label()),
            EditingMode::Emacs => "Emacs".to_string(),
            EditingMode::Nano => "Nano".to_string(),
        }
    }

    pub fn set_editing_mode(&mut self, mode: EditingMode, cx: &mut Context<Self>) {
        self.editing_mode = mode;
        self.vim = VimState::default();
        if mode == EditingMode::Vim {
            self.vim.mode = VimMode::Normal;
            // In normal mode, collapse selection to cursor.
            self.anchor = self.cursor;
        }
        self.set_status(format!("Editing mode: {}", mode.label()), false);
        cx.notify();
    }

    pub fn vim_enter_insert(&mut self, cx: &mut Context<Self>) {
        self.vim.mode = VimMode::Insert;
        self.vim.pending.clear();
        cx.notify();
    }

    pub fn vim_enter_normal(&mut self, cx: &mut Context<Self>) {
        self.vim.mode = VimMode::Normal;
        self.vim.pending.clear();
        self.vim.command_line.clear();
        // collapse selection
        self.anchor = self.cursor;
        self.preferred_col = None;
        cx.notify();
    }

    pub fn vim_enter_visual(&mut self, line: bool, cx: &mut Context<Self>) {
        self.vim.mode = if line { VimMode::VisualLine } else { VimMode::Visual };
        self.vim.pending.clear();
        self.vim.visual_anchor = self.cursor;
        self.anchor = self.cursor;
        if line {
            // select current line
            let line_idx = self.line_of(self.cursor);
            let range = self.line_range_including_newline(line_idx);
            self.anchor = range.start;
            self.cursor = range.end;
        }
        cx.notify();
    }

    pub fn vim_enter_command(&mut self, cx: &mut Context<Self>) {
        self.vim.mode = VimMode::Command;
        self.vim.pending.clear();
        self.vim.command_line.clear();
        cx.notify();
    }

    /// Returns true if the text input was consumed as a vim command.
    pub fn handle_vim_text_input(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        if self.editing_mode != EditingMode::Vim {
            return false;
        }
        match self.vim.mode {
            VimMode::Insert => false, // let normal insertion happen
            VimMode::Command => {
                if text == "\n" {
                    self.vim_execute_command(cx);
                } else if text == "\u{1b}" {
                    self.vim_enter_normal(cx);
                } else {
                    // append chars (backspace handled separately)
                    for ch in text.chars() {
                        if !ch.is_control() {
                            self.vim.command_line.push(ch);
                        }
                    }
                    cx.notify();
                }
                true
            }
            VimMode::Normal | VimMode::Visual | VimMode::VisualLine => {
                for ch in text.chars() {
                    if ch == '\u{1b}' {
                        self.vim_enter_normal(cx);
                        continue;
                    }
                    if !ch.is_control() || ch == '\n' {
                        self.vim_handle_normal_char(ch, cx);
                    }
                }
                true
            }
        }
    }

    fn vim_handle_normal_char(&mut self, ch: char, cx: &mut Context<Self>) {
        // Build pending sequence
        self.vim.pending.push(ch);
        let pending = self.vim.pending.clone();

        // If in visual mode, some commands operate differently; handle basics.
        let visual = matches!(self.vim.mode, VimMode::Visual | VimMode::VisualLine);

        // Check for multi-key commands.
        if pending == "d" || pending == "c" || pending == "y" || pending == "g" {
            // wait for next key
            cx.notify();
            return;
        }
        if pending == "dd" {
            self.vim.pending.clear();
            self.delete_current_line(cx);
            return;
        }
        if pending == "yy" {
            self.vim.pending.clear();
            self.yank_current_line(cx);
            return;
        }
        if pending == "cc" {
            self.vim.pending.clear();
            self.change_current_line(cx);
            return;
        }
        if pending == "gg" {
            self.vim.pending.clear();
            self.move_doc_start(visual, cx);
            return;
        }
        // dw/cw/yw/d$/c$ etc
        if pending.len() == 2 {
            let mut chars = pending.chars();
            let op = chars.next().unwrap();
            let motion = chars.next().unwrap();
            if matches!(op, 'd' | 'c' | 'y') {
                let handled = self.vim_operator_motion(op, motion, cx);
                if handled {
                    self.vim.pending.clear();
                    return;
                }
                // unknown motion; fall through to reset
            }
        }

        // Single-key commands
        self.vim.pending.clear();
        match ch {
            'h' => self.move_left(visual, cx),
            'j' => self.move_down(visual, cx),
            'k' => self.move_up(visual, cx),
            'l' => self.move_right(visual, cx),
            'w' => self.move_word_right(visual, cx),
            'b' => self.move_word_left(visual, cx),
            '0' => self.move_line_start(visual, cx),
            '$' => self.move_line_end(visual, cx),
            '^' => self.move_line_start(visual, cx), // simplified
            'G' => self.move_doc_end(visual, cx),
            'i' => {
                if visual { /* ignore */ } else { self.vim_enter_insert(cx); }
            }
            'I' => {
                if !visual { self.move_line_start(false, cx); self.vim_enter_insert(cx); }
            }
            'a' => {
                if !visual {
                    self.move_right(false, cx);
                    self.vim_enter_insert(cx);
                }
            }
            'A' => {
                if !visual { self.move_line_end(false, cx); self.vim_enter_insert(cx); }
            }
            'o' => {
                if !visual {
                    self.move_line_end(false, cx);
                    self.insert_text("\n", cx);
                    self.vim.mode = VimMode::Insert;
                    cx.notify();
                }
            }
            'O' => {
                if !visual {
                    self.move_line_start(false, cx);
                    self.insert_text("\n", cx);
                    // move cursor back up to the new empty line
                    self.move_up(false, cx);
                    self.move_line_end(false, cx);
                    self.vim.mode = VimMode::Insert;
                    cx.notify();
                }
            }
            'x' => {
                if visual { self.delete_selection_or_char(cx); self.vim_enter_normal(cx); }
                else { self.delete_forward(cx); }
            }
            'p' => { self.paste(cx); if visual { self.vim_enter_normal(cx); } }
            'u' => self.undo(cx),
            'v' => {
                if self.vim.mode == VimMode::Visual { self.vim_enter_normal(cx); }
                else { self.vim_enter_visual(false, cx); }
            }
            'V' => {
                if self.vim.mode == VimMode::VisualLine { self.vim_enter_normal(cx); }
                else { self.vim_enter_visual(true, cx); }
            }
            ':' => { if !visual { self.vim_enter_command(cx); } }
            '/' => { self.open_find(false, cx); } // use existing find
            'n' => self.find_next(cx),
            'N' => self.find_prev(cx),
            '\n' => { /* ignore in normal */ }
            _ => {
                // unknown command, ignore
                cx.notify();
            }
        }
    }

    fn vim_operator_motion(&mut self, op: char, motion: char, cx: &mut Context<Self>) -> bool {
        // Simplified: select range by motion then apply op.
        let start = self.cursor;
        let anchor_before = self.anchor;
        let cursor_before = self.cursor;
        match motion {
            'w' => self.move_word_right(true, cx),
            'b' => self.move_word_left(true, cx),
            '$' => self.move_line_end(true, cx),
            '0' => self.move_line_start(true, cx),
            'd' if op == 'd' => { /* handled earlier */ return false; }
            'y' if op == 'y' => { return false; }
            'c' if op == 'c' => { return false; }
            _ => {
                // reset
                self.anchor = anchor_before;
                self.cursor = cursor_before;
                return false;
            }
        }
        let range = self.selection_range();
        if range.is_empty() {
            self.anchor = start;
            self.cursor = start;
            return true;
        }
        match op {
            'd' => {
                // yank then delete
                let text = self.text[range.clone()].to_string();
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                self.edit_range_public(range, "", crate::editor::EditKind::Delete, cx);
            }
            'c' => {
                let text = self.text[range.clone()].to_string();
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                self.edit_range_public(range, "", crate::editor::EditKind::Delete, cx);
                self.vim_enter_insert(cx);
                return true;
            }
            'y' => {
                let text = self.text[range.clone()].to_string();
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                self.anchor = start;
                self.cursor = start;
                self.set_status("Yanked".to_string(), false);
                cx.notify();
            }
            _ => {}
        }
        self.anchor = self.cursor;
        true
    }

    pub fn delete_current_line(&mut self, cx: &mut Context<Self>) {
        let line = self.line_of(self.cursor);
        let range = self.line_range_including_newline(line);
        let text = self.text[range.clone()].to_string();
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.edit_range_public(range, "", crate::editor::EditKind::Delete, cx);
        self.anchor = self.cursor;
    }

    pub fn yank_current_line(&mut self, cx: &mut Context<Self>) {
        let line = self.line_of(self.cursor);
        let range = self.line_range_including_newline(line);
        let text = self.text[range].to_string();
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.set_status("Yanked line".to_string(), false);
        cx.notify();
    }

    pub fn change_current_line(&mut self, cx: &mut Context<Self>) {
        let line = self.line_of(self.cursor);
        let range = self.line_range(line); // keep newline
        let text = self.text[range.clone()].to_string();
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.edit_range_public(range, "", crate::editor::EditKind::Delete, cx);
        self.vim_enter_insert(cx);
    }

    pub fn delete_selection_or_char(&mut self, cx: &mut Context<Self>) {
        if self.has_selection() {
            let range = self.selection_range();
            let text = self.text[range.clone()].to_string();
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
            self.edit_range_public(range, "", crate::editor::EditKind::Delete, cx);
            self.anchor = self.cursor;
        } else {
            self.delete_forward(cx);
        }
    }

    pub fn line_range_including_newline(&self, line: usize) -> std::ops::Range<usize> {
        let start = *self.line_starts.get(line).unwrap_or(&self.text.len());
        let end = if line + 1 < self.line_starts.len() {
            self.line_starts[line + 1]
        } else {
            // last line: no trailing newline; include from start of line to end
            // but also remove preceding newline if it's the only line? keep simple
            self.text.len()
        };
        // For last line when there is a preceding newline, include preceding newline to avoid empty line residue.
        if line + 1 >= self.line_starts.len() && line > 0 && start > 0 {
            (start - 1)..end
        } else {
            start..end
        }
    }

    fn vim_execute_command(&mut self, cx: &mut Context<Self>) {
        let cmd = self.vim.command_line.trim().to_string();
        match cmd.as_str() {
            "w" => {
                // save - we can't call window here; signal via status and action dispatch is elsewhere.
                // We'll set a flag-like status; actual save is triggered by action handlers.
                self.set_status("Use Ctrl+S to save (or :w via menu)".to_string(), false);
                self.vim_enter_normal(cx);
            }
            "q" => {
                self.set_status("Use Ctrl+W to close (or :q via menu)".to_string(), false);
                self.vim_enter_normal(cx);
            }
            "wq" => {
                self.set_status("Use Ctrl+S then Ctrl+W".to_string(), false);
                self.vim_enter_normal(cx);
            }
            "q!" => {
                self.allow_close = true;
                self.set_status("Force close enabled for next close".to_string(), false);
                self.vim_enter_normal(cx);
            }
            _ => {
                self.set_status(format!("Unknown command: :{}", cmd), true);
                self.vim_enter_normal(cx);
            }
        }
    }

    /// Handle backspace in vim command mode.
    pub fn vim_command_backspace(&mut self, cx: &mut Context<Self>) -> bool {
        if self.editing_mode == EditingMode::Vim && self.vim.mode == VimMode::Command {
            if self.vim.command_line.is_empty() {
                self.vim_enter_normal(cx);
            } else {
                self.vim.command_line.pop();
                cx.notify();
            }
            return true;
        }
        false
    }
}
