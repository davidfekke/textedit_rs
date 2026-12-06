//! In-window menus for platforms where GPUI does not draw a native menu bar.

use gpui::{
    Action, AnchoredPositionMode, Context, FocusHandle, IntoElement, KeyDownEvent, Menu, MenuItem,
    MouseButton, Render, Window, actions, anchored, deferred, div, point, prelude::*, px,
};

use crate::{
    actions::{ShowAbout, ToggleWordWrap},
    menus::{APP_NAME, editor_menus},
    theme::Theme,
};

actions!(menu_bar, [ToggleFileMenu]);

const BAR_HEIGHT: f32 = 28.0;

pub struct MenuBar {
    menus: Vec<Menu>,
    open: Option<usize>,
    selected: usize,
    focus_handle: FocusHandle,
    editor_focus: FocusHandle,
    theme: Theme,
    word_wrap: bool,
}

impl MenuBar {
    #[cfg(test)]
    pub fn active_menu(&self) -> Option<&str> {
        self.open.map(|index| self.menus[index].name.as_ref())
    }

    #[cfg(test)]
    pub fn word_wrap_checked(&self) -> bool {
        self.word_wrap
    }

    pub fn new(editor_focus: FocusHandle, cx: &mut Context<Self>) -> Self {
        let mut menus = editor_menus();
        menus.push(Menu {
            name: "Help".into(),
            items: vec![MenuItem::action(format!("About {APP_NAME}"), ShowAbout)],
        });
        Self {
            menus,
            open: None,
            selected: 0,
            focus_handle: cx.focus_handle().tab_stop(false),
            editor_focus,
            theme: Theme::default(),
            word_wrap: false,
        }
    }

    /// Keep the View menu's checkmark in sync with the editor.
    pub fn set_word_wrap(&mut self, word_wrap: bool, cx: &mut Context<Self>) {
        if self.word_wrap != word_wrap {
            self.word_wrap = word_wrap;
            cx.notify();
        }
    }

    pub fn toggle_file_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open.is_some() {
            self.close(window, cx);
        } else {
            self.open_menu(0, window, cx);
        }
    }

    fn open_menu(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.open = Some(index);
        self.selected = 0;
        self.focus_handle.focus(window);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        self.editor_focus.focus(window);
        cx.notify();
    }

    fn dispatch(&mut self, action: Box<dyn Action>, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        // Dispatch after restoring focus, so the existing editor handlers own
        // file dialogs, saving, and unsaved-changes confirmation.
        window.dispatch_action(action, cx);
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.open else { return };
        let items = &self.menus[index].items;
        let selectable: Vec<_> = items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| matches!(item, MenuItem::Action { .. }).then_some(index))
            .collect();
        let current = selectable
            .iter()
            .position(|&item| item == self.selected)
            .unwrap_or(0);

        match event.keystroke.key.as_str() {
            "escape" | "tab" => self.close(window, cx),
            "left" => self.open_menu(
                (index + self.menus.len() - 1) % self.menus.len(),
                window,
                cx,
            ),
            "right" => self.open_menu((index + 1) % self.menus.len(), window, cx),
            "up" => self.selected = selectable[(current + selectable.len() - 1) % selectable.len()],
            "down" => self.selected = selectable[(current + 1) % selectable.len()],
            "home" => self.selected = selectable[0],
            "end" => self.selected = *selectable.last().unwrap(),
            "enter" | "space" => {
                if let MenuItem::Action { action, .. } = &items[self.selected] {
                    self.dispatch(action.boxed_clone(), window, cx);
                }
            }
            _ => {}
        }
        // Text input and navigation must not edit the buffer while a menu is open.
        cx.stop_propagation();
        cx.notify();
    }

    fn render_dropdown(
        &self,
        index: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = &self.theme;
        let mut popup = div()
            .id(("menu-popup", index))
            .debug_selector(|| "menu-popup".into())
            .w(px(250.0))
            .py_1()
            .bg(theme.panel)
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .shadow_lg()
            .occlude()
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.close(window, cx)));

        for (item_index, item) in self.menus[index].items.iter().enumerate() {
            match item {
                MenuItem::Separator => {
                    popup = popup.child(div().h(px(1.0)).mx_2().my_1().bg(theme.border));
                }
                MenuItem::Action { name, action, .. } => {
                    let action = action.boxed_clone();
                    let checked = self.word_wrap && action.as_ref().partial_eq(&ToggleWordWrap);
                    let shortcut = window
                        .bindings_for_action_in(action.as_ref(), &self.editor_focus)
                        .into_iter()
                        .find(|binding| {
                            binding.keystrokes().iter().all(|key| {
                                if cfg!(target_os = "macos") {
                                    !key.modifiers().control
                                } else {
                                    !key.modifiers().platform
                                }
                            })
                        })
                        .map(|binding| {
                            binding
                                .keystrokes()
                                .iter()
                                .map(ToString::to_string)
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                        .unwrap_or_default();
                    popup = popup.child(
                        div()
                            .id(("menu-item", item_index))
                            .debug_selector({
                                let name = name.clone();
                                move || format!("menu-item-{name}")
                            })
                            .flex()
                            .items_center()
                            .justify_between()
                            .px_3()
                            .h(px(28.0))
                            .cursor_pointer()
                            .when(self.selected == item_index, |row| row.bg(theme.hover))
                            .on_hover(cx.listener(move |this, hovered, _, cx| {
                                if *hovered {
                                    this.selected = item_index;
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.dispatch(action.boxed_clone(), window, cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child({
                                        let check = div()
                                            .w(px(14.0))
                                            .text_color(theme.accent)
                                            .child(if checked { "✓" } else { "" });
                                        if checked {
                                            check.debug_selector(|| "word-wrap-check".into())
                                        } else {
                                            check
                                        }
                                    })
                                    .child(name.clone()),
                            )
                            .child(
                                div()
                                    .text_color(theme.dim)
                                    .text_size(px(11.0))
                                    .child(shortcut),
                            ),
                    );
                }
                // The shared editor menus contain only actions and separators.
                _ => {}
            }
        }

        deferred(
            anchored()
                .position_mode(AnchoredPositionMode::Local)
                .position(point(px(0.0), px(BAR_HEIGHT)))
                .snap_to_window()
                .child(popup),
        )
    }
}

impl Render for MenuBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let mut bar =
            div()
                .id("menu-bar")
                .flex()
                .flex_shrink_0()
                .h(px(BAR_HEIGHT))
                .bg(theme.panel)
                .border_b_1()
                .border_color(theme.border)
                .text_color(theme.text)
                .text_size(px(12.0))
                .track_focus(&self.focus_handle)
                // Reuse the editor shortcuts, forwarding only menu commands. Other
                // keys are handled locally instead of reaching the text input handler.
                .key_context("Editor")
                .on_action(cx.listener(|this, _: &ToggleFileMenu, window, cx| {
                    this.toggle_file_menu(window, cx)
                }))
                .on_key_down(cx.listener(Self::on_key_down))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        if this.open.is_some() {
                            this.close(window, cx);
                        }
                    }),
                );

        for menu in &self.menus {
            for item in &menu.items {
                if let MenuItem::Action { action, .. } = item {
                    bar = bar.on_boxed_action(
                        action.as_ref(),
                        cx.listener(|this, action: &dyn Action, window, cx| {
                            this.dispatch(action.boxed_clone(), window, cx);
                        }),
                    );
                }
            }
        }

        for (index, menu) in self.menus.iter().enumerate() {
            let was_open = self.open == Some(index);
            let button = div()
                .id(("menu-button", index))
                .debug_selector({
                    let name = menu.name.clone();
                    move || format!("menu-{name}")
                })
                .h_full()
                .px_3()
                .flex()
                .items_center()
                .cursor_pointer()
                .when(self.open == Some(index), |button| button.bg(theme.hover))
                .hover(|style| style.bg(theme.hover))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        // Use the rendered state: the popup's outside-click
                        // handler may already have closed it during capture.
                        cx.stop_propagation();
                        if was_open {
                            this.close(window, cx);
                        } else {
                            this.open_menu(index, window, cx);
                        }
                    }),
                )
                .on_hover(cx.listener(move |this, hovered, window, cx| {
                    if *hovered && this.open.is_some() && this.open != Some(index) {
                        this.open_menu(index, window, cx);
                    }
                }))
                .child(menu.name.clone());
            let mut entry = div().relative().h_full().child(button);
            if self.open == Some(index) {
                entry = entry.child(self.render_dropdown(index, window, cx));
            }
            bar = bar.child(entry);
        }
        bar
    }
}
