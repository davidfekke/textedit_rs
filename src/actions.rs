//! Keyboard and menu actions understood by ters.

use gpui::actions;

actions!(
    ters,
    [
        // File
        NewFile,
        OpenFile,
        Save,
        SaveAs,
        CloseWindow,
        QuitApp,
        ShowAbout,
        // Edit
        Undo,
        Redo,
        SelectAll,
        Copy,
        Cut,
        Paste,
        Backspace,
        DeleteForward,
        InsertNewline,
        InsertTab,
        Outdent,
        // Horizontal / vertical navigation
        MoveLeft,
        MoveRight,
        MoveUp,
        MoveDown,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        LineStart,
        LineEnd,
        SelectLineStart,
        SelectLineEnd,
        DocStart,
        DocEnd,
        SelectDocStart,
        SelectDocEnd,
        PageUp,
        PageDown,
        SelectPageUp,
        SelectPageDown,
        // Finding
        Find,
        FindNext,
        FindPrev,
        Replace,
        ReplaceNext,
        ReplaceAll,
        GoToLine,
        Dismiss,
        // View
        IncreaseFontSize,
        DecreaseFontSize,
        ResetFontSize,
        ToggleWordWrap,
        ToggleMarkdownPreview,
        // Scrolling (keyboard / menu)
        ScrollLineUp,
        ScrollLineDown,
        ScrollPageUp,
        ScrollPageDown,
        // Editing modes
        SetStandardMode,
        SetVimMode,
        SetEmacsMode,
        SetNanoMode,
        // Mode-friendly commands
        KillLine,
        Yank,
    ]
);
