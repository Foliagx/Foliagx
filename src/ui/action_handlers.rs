use super::{
    root::{FitMode, Root, ViewMode},
    sidebar::SidebarTab,
    text_selection::CursorTool,
};
use crate::actions::*;
use gpui::{Context, KeyDownEvent, PathPromptOptions, Window};

impl Root {
    /// Bare-letter navigation (`n`/`p`/`g`/`shift-g`). These live on a key
    /// listener instead of the static keymap: on Windows a static binding
    /// fires before the IME and swallows pinyin keystrokes, breaking CJK
    /// input in every text field. A listener only acts when no input field
    /// is focused, so typing always reaches the IME first.
    pub fn single_key_nav(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform || modifiers.function {
            return;
        }
        if self.document.is_none()
            || self.show_settings
            || self.show_json
            || self.show_recent
            || self.show_password
            || self.input_focused(window, cx)
        {
            return;
        }
        let shift = modifiers.shift;
        match event.keystroke.key.as_str() {
            "n" if !shift => {
                self.go_to_page(self.current_page + 1, window, cx);
                cx.stop_propagation();
            }
            "p" if !shift => {
                self.go_to_page(self.current_page.saturating_sub(1), window, cx);
                cx.stop_propagation();
            }
            "g" if !shift => {
                self.go_to_page(0, window, cx);
                cx.stop_propagation();
            }
            "g" if shift => {
                let last = self.page_count().saturating_sub(1);
                self.go_to_page(last, window, cx);
                cx.stop_propagation();
            }
            "v" if !shift => {
                self.set_cursor_tool(CursorTool::Text, cx);
                cx.stop_propagation();
            }
            "h" if !shift => {
                self.hand_tool(&HandTool, window, cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    pub(crate) fn set_cursor_tool(&mut self, tool: CursorTool, cx: &mut Context<Self>) {
        // Text selection and the hand tool replace any active annotation
        // tool; otherwise the annotation handler would swallow the drag.
        let had_annotation = self.annotation.tool.is_some();
        if had_annotation {
            self.set_annotation_tool(None, cx);
        }
        if self.cursor_tool != tool || self.hand_drag.is_some() || had_annotation {
            self.cursor_tool = tool;
            self.hand_drag = None;
            self.clear_text_selection();
            cx.notify();
        }
    }

    pub fn text_tool(&mut self, _: &TextTool, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_cursor_tool(CursorTool::Text, cx);
    }

    pub fn hand_tool(&mut self, _: &HandTool, _window: &mut Window, cx: &mut Context<Self>) {
        let tool = if self.cursor_tool == CursorTool::Hand {
            CursorTool::Text
        } else {
            CursorTool::Hand
        };
        self.set_cursor_tool(tool, cx);
    }

    pub fn open(&mut self, _: &Open, window: &mut Window, cx: &mut Context<Self>) {
        self.open_dialog(window, cx);
    }

    pub fn search(&mut self, _: &Search, window: &mut Window, cx: &mut Context<Self>) {
        self.show_search = true;
        let handle = self.search_field.read(cx).focus_handle().clone();
        window.focus(&handle, cx);
        cx.notify();
    }

    pub fn zoom_in(&mut self, _: &ZoomIn, _window: &mut Window, cx: &mut Context<Self>) {
        let zoom = self.zoom * 1.1;
        self.set_zoom(zoom);
        cx.notify();
        self.prefetch_neighbors(cx);
    }

    pub fn zoom_out(&mut self, _: &ZoomOut, _window: &mut Window, cx: &mut Context<Self>) {
        let zoom = self.zoom / 1.1;
        self.set_zoom(zoom);
        cx.notify();
        self.prefetch_neighbors(cx);
    }

    pub fn reset_zoom(&mut self, _: &ResetZoom, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_zoom(1.0);
        cx.notify();
        self.prefetch_neighbors(cx);
    }

    pub fn next_page(&mut self, _: &NextPage, window: &mut Window, cx: &mut Context<Self>) {
        if self.input_focused(window, cx) {
            return;
        }
        self.go_to_page(self.current_page + 1, window, cx);
    }

    pub fn previous_page(&mut self, _: &PreviousPage, window: &mut Window, cx: &mut Context<Self>) {
        if self.input_focused(window, cx) {
            return;
        }
        self.go_to_page(self.current_page.saturating_sub(1), window, cx);
    }

    pub fn first_page(&mut self, _: &FirstPage, window: &mut Window, cx: &mut Context<Self>) {
        if self.input_focused(window, cx) {
            return;
        }
        self.go_to_page(0, window, cx);
    }

    pub fn last_page(&mut self, _: &LastPage, window: &mut Window, cx: &mut Context<Self>) {
        if self.input_focused(window, cx) {
            return;
        }
        let last = self.page_count().saturating_sub(1);
        self.go_to_page(last, window, cx);
    }

    pub fn goto_page(&mut self, _: &GotoPage, window: &mut Window, cx: &mut Context<Self>) {
        self.enter_page_edit(window, cx);
    }

    pub fn copy_page_text(
        &mut self,
        _: &CopyPageText,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.input_focused(window, cx) {
            return;
        }
        self.copy_selection(window, cx);
    }

    /// Toggle the PDF content filter between the two ends. Only the rendered
    /// pages change — the app chrome keeps its current theme colors.
    pub fn toggle_theme(&mut self, _: &ToggleTheme, _window: &mut Window, cx: &mut Context<Self>) {
        let target = if self.appearance >= 0.5 { 0.0 } else { 1.0 };
        self.set_appearance(target, cx);
    }

    pub fn toggle_vibrancy(
        &mut self,
        _: &ToggleVibrancy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.vibrancy = self.vibrancy.cycle();
        self.settings.vibrancy = self.vibrancy.id().to_string();
        self.settings.save();
        window.set_background_appearance(self.vibrancy.into());
        crate::apply_window_frame(window, self.vibrancy);
        self.refresh_palette(cx);
    }

    pub fn rotate(&mut self, _: &Rotate, _window: &mut Window, cx: &mut Context<Self>) {
        self.rotation = (self.rotation + 1) % 4;
        self.clear_text_selection();
        cx.notify();
        self.prefetch_neighbors(cx);
    }

    pub fn export_page(&mut self, _: &ExportPage, _window: &mut Window, cx: &mut Context<Self>) {
        self.export_page_to_path(cx);
    }

    pub fn print(&mut self, _: &Print, _window: &mut Window, cx: &mut Context<Self>) {
        self.print_document(cx);
    }

    pub fn toggle_mode(&mut self, _: &ToggleMode, _window: &mut Window, cx: &mut Context<Self>) {
        self.mode = match self.mode {
            ViewMode::Continuous => ViewMode::Single,
            ViewMode::Single => ViewMode::Continuous,
        };
        self.clear_text_selection();
        cx.notify();
    }

    pub fn fit_page(&mut self, _: &FitPage, window: &mut Window, cx: &mut Context<Self>) {
        let Some(document) = self.document.as_ref() else {
            return;
        };
        let page = document.page(self.current_page);
        let size = window.viewport_size();
        let (w, h) = if self.rotation.is_multiple_of(2) {
            (page.width, page.height)
        } else {
            (page.height, page.width)
        };
        let scale = ((size.height.as_f32() - 110.0).max(100.0) / (h * 96.0 / 72.0).max(1.0))
            .min((size.width.as_f32() - 260.0).max(100.0) / (w * 96.0 / 72.0).max(1.0));
        self.zoom = scale.clamp(0.1, 8.0);
        self.fit_mode = FitMode::Page;
        cx.notify();
        self.prefetch_neighbors(cx);
    }

    pub fn fit_width(&mut self, _: &FitWidth, window: &mut Window, cx: &mut Context<Self>) {
        let Some(document) = self.document.as_ref() else {
            return;
        };
        let page = document.page(self.current_page);
        let size = window.viewport_size();
        let width = if self.rotation.is_multiple_of(2) {
            page.width
        } else {
            page.height
        };
        self.zoom = ((size.width.as_f32() - 260.0).max(100.0) / (width * 96.0 / 72.0).max(1.0))
            .clamp(0.1, 8.0);
        self.fit_mode = FitMode::Width;
        cx.notify();
        self.prefetch_neighbors(cx);
    }

    pub fn next_hit(&mut self, _: &NextHit, window: &mut Window, cx: &mut Context<Self>) {
        if self.hits.is_empty() {
            return;
        }
        let next = self
            .active_hit
            .map_or(0, |index| (index + 1) % self.hits.len());
        self.go_to_hit(next, window, cx);
    }

    pub fn previous_hit(&mut self, _: &PreviousHit, window: &mut Window, cx: &mut Context<Self>) {
        if self.hits.is_empty() {
            return;
        }
        let previous = self.active_hit.map_or(self.hits.len() - 1, |index| {
            (index + self.hits.len() - 1) % self.hits.len()
        });
        self.go_to_hit(previous, window, cx);
    }

    pub(crate) fn toggle_editor(
        &mut self,
        _: &ToggleEditor,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor_visible = !self.editor_visible;
        if self.editor_visible {
            self.show_settings = false;
        }
        cx.notify();
    }

    pub(crate) fn open_tex(
        &mut self,
        _: &EditorOpen,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let weak = cx.weak_entity();
        cx.spawn(async move |_, app| match receiver.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    match std::fs::read_to_string(&path) {
                        Ok(text) => {
                            let _ = weak.update(app, |root, cx| {
                                root.editor_visible = true;
                                root.editor.update(cx, |editor, cx| {
                                    editor.set_text(&text, Some(path), cx)
                                });
                            });
                        }
                        Err(err) => {
                            let _ = weak.update(app, |root, cx| {
                                root.show_error(format!("Could not read LaTeX source: {err}"), cx);
                            });
                        }
                    }
                }
            }
            Ok(Ok(None)) => {}
            _ => {
                let _ = weak.update(app, |root, cx| {
                    root.show_error("Could not open the file picker", cx);
                });
            }
        })
        .detach();
    }

    pub fn toggle_toolbar(
        &mut self,
        _: &ToggleToolbar,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_toolbar_visible(!self.settings.show_toolbar, window, cx);
    }

    pub(crate) fn set_toolbar_visible(
        &mut self,
        visible: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.show_toolbar = visible;
        self.settings.save();
        if visible {
            self.toolbar_pinned_frame = true;
            self.animate_toolbar_reveal(true, window, cx);
        } else {
            self.toolbar_revealed = false;
            self.animate_toolbar_reveal(false, window, cx);
        }
    }

    pub(crate) fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.show_sidebar = !self.show_sidebar;
        if self.show_sidebar {
            let has_outline = self
                .document
                .as_ref()
                .is_some_and(|doc| !doc.outline_snapshot().is_empty());
            if self.sidebar_tab == SidebarTab::Outline && !has_outline {
                self.sidebar_tab = SidebarTab::Thumbnails;
            }
        }
        cx.notify();
    }

    pub fn toggle_sidebar_action(
        &mut self,
        _: &ToggleSidebar,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_sidebar(cx);
    }

    pub fn toggle_search_action(
        &mut self,
        _: &ToggleSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_search(window, cx);
    }

    pub(crate) fn set_sidebar_tab(&mut self, tab: SidebarTab, cx: &mut Context<Self>) {
        if tab == SidebarTab::Outline
            && self
                .document
                .as_ref()
                .is_none_or(|doc| doc.outline_snapshot().is_empty())
        {
            return;
        }
        self.sidebar_tab = tab;
        cx.notify();
    }

    pub(crate) fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_search = !self.show_search;
        if self.show_search {
            let handle = self.search_field.read(cx).focus_handle().clone();
            window.focus(&handle, cx);
        } else {
            self.focus_root(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn cancel_search(
        &mut self,
        _: &CancelSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_search = false;
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }

    pub(crate) fn enter_page_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.document.is_none() {
            return;
        }
        self.page_editing = true;
        self.page_field.update(cx, |field, cx| field.clear(cx));
        let handle = self.page_field.read(cx).focus_handle().clone();
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(crate) fn cancel_page_edit(
        &mut self,
        _: &CancelPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.page_editing = false;
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }
}
