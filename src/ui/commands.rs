use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::Duration,
};

use gpui::{
    AppContext, ClipboardItem, Context, ExternalPaths, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathPromptOptions, ScrollHandle, ScrollWheelEvent, Styled,
    Window, div, px,
};
use swiftleaf::pdf::{OpenError, PdfDocument};

use crate::{actions::*, recent::config_dir};

use super::{
    page_cache::{
        ImageKey, RenderKey, page_at_offset, prefetch_pages, to_render_image, to_rgba_image,
    },
    page_view::SelectionRect,
    root::{FitMode, Root, ViewMode},
    sidebar::SidebarTab,
};
use crate::theme::Theme;

const PREFETCH_RADIUS: usize = 2;

impl Root {
    pub fn ensure_rendered(
        &mut self,
        index: usize,
        key: RenderKey,
        rotation: usize,
        theme: Theme,
        cancellable: bool,
        cx: &mut Context<Self>,
    ) {
        if !self
            .cache
            .lock()
            .expect("page cache lock")
            .mark_pending(key)
        {
            return;
        }
        let Some(document) = self.document.clone() else {
            self.cache
                .lock()
                .expect("page cache lock")
                .unmark_pending(key);
            return;
        };
        let cache = self.cache.clone();
        let weak = cx.weak_entity();
        let image_key = ImageKey::new(key, rotation, theme);
        let task = cx.background_spawn(async move {
            let result = if cancellable {
                document.render_page_cancellable(index, key.scale())
            } else {
                document.render_page(index, key.scale()).map(Some)
            };
            result.map(|page| {
                page.map(|page| {
                    let image = to_render_image(&page, rotation, theme);
                    (page, image)
                })
            })
        });
        cx.spawn(async move |_, app| {
            let result = task.await;
            let mut guard = cache.lock().expect("page cache lock");
            match result {
                Ok(Some((page, image))) => {
                    guard.insert_raw(key, page);
                    guard.insert_image(image_key, image);
                }
                Ok(None) => {
                    guard.unmark_pending(key);
                    return;
                }
                Err(err) => {
                    guard.unmark_pending(key);
                    let _ = weak.update(app, |root, cx| {
                        root.show_error(format!("Render failed: {err}"), cx);
                    });
                    return;
                }
            }
            drop(guard);
            let _ = weak.update(app, |_, cx| cx.notify());
        })
        .detach();
    }

    fn open_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let weak = cx.weak_entity();
        cx.spawn(async move |this, app| match receiver.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    let _ = this.update(app, |root, cx| root.open_path(path, cx));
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
        let _ = window;
    }

    pub(crate) fn open_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.open_path_with_password(path, None, cx);
    }

    fn open_path_with_password(
        &mut self,
        path: PathBuf,
        password: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let dirty = self.document.as_ref().is_some_and(|document| {
            document.metadata_is_dirty()
                || document
                    .annotations()
                    .lock()
                    .map(|store| store.is_dirty())
                    .unwrap_or(false)
        });
        if dirty {
            match self.save_to_current_path(cx) {
                Ok(()) => {}
                Err(error) if error.starts_with("Signed") || error.starts_with("Encrypted") => {
                    self.show_error("Save a copy before switching documents", cx);
                    return;
                }
                Err(error) => {
                    self.show_error(error, cx);
                    return;
                }
            }
        }
        match PdfDocument::open(&path, password) {
            Ok(document) => {
                self.document = Some(Arc::new(document));
                self.sync_info_fields(cx);
                self.path = Some(path.clone());
                self.pending_path = None;
                self.show_password = false;
                self.show_search = false;
                self.page_editing = false;
                self.recent_query.clear();
                self.recent_search.update(cx, |field, cx| field.clear(cx));
                self.current_page = 0;
                self.hits.clear();
                self.active_hit = None;
                self.selection = None;
                self.annotation.tool = None;
                self.annotation.selected = None;
                self.annotation.draft = None;
                self.annotation.drag = None;
                self.annotation.text_anchor = None;
                self.annotation.copy = false;
                self.zoom = 1.0;
                self.rotation = 0;
                self.fit_mode = FitMode::None;
                self.sidebar_tab = SidebarTab::Outline;
                self.cache.lock().expect("page cache lock").clear();
                self.recent.add(&path);
                self.settings.last_document = Some(path.to_string_lossy().into_owned());
                self.save_settings();
                self.prefetch_neighbors(cx);
                cx.spawn(async move |this, app| {
                    let _ = this.update(app, |_, cx| cx.notify());
                })
                .detach();
                self.single_scroll.set_offset(gpui::point(px(0.0), px(0.0)));
            }
            Err(OpenError::PasswordRequired) => {
                self.pending_path = Some(path);
                self.show_password = true;
                self.show_error("This PDF requires a password", cx);
                self.password_field.update(cx, |field, cx| {
                    field.clear(cx);
                });
            }
            Err(OpenError::InvalidPassword) => {
                self.show_error("Invalid password", cx);
                self.password_field.update(cx, |field, cx| field.clear(cx));
            }
            Err(err) => {
                self.show_password = false;
                self.show_error(format!("Could not open PDF: {err}"), cx);
            }
        }
    }

    pub(crate) fn on_search_changed(&mut self, query: &str, cx: &mut Context<Self>) {
        self.search_query = query.to_string();
        self.hits = self
            .document
            .as_ref()
            .map(|doc| doc.search(query))
            .unwrap_or_default();
        self.active_hit = if self.hits.is_empty() { None } else { Some(0) };
        cx.notify();
    }

    pub(crate) fn on_recent_search_changed(&mut self, query: &str, cx: &mut Context<Self>) {
        self.recent_query = query.to_string();
        cx.notify();
    }

    pub(crate) fn confirm_search(
        &mut self,
        _: &ConfirmSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.hits.is_empty() {
            self.go_to_hit(0, window, cx);
        }
    }

    pub(crate) fn confirm_password(
        &mut self,
        _: &ConfirmPassword,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.pending_path.clone() else {
            return;
        };
        let password = self.password_field.read(cx).text().to_string();
        self.open_path_with_password(path, Some(&password), cx);
    }

    pub(crate) fn confirm_page(
        &mut self,
        _: &ConfirmPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = self.page_field.read(cx).text().trim().to_string();
        match value.parse::<usize>() {
            Ok(page) if page > 0 => {
                self.page_editing = false;
                self.go_to_page(page - 1, window, cx);
            }
            _ => {
                self.show_error("Enter a page number", cx);
            }
        }
    }

    pub(crate) fn go_to_page(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.page_count();
        if count == 0 {
            return;
        }
        self.current_page = page.min(count - 1);
        match self.mode {
            ViewMode::Continuous => {
                self.continuous_scroll
                    .scroll_to_item(self.current_page, gpui::ScrollStrategy::Top);
            }
            ViewMode::Single => {
                self.single_scroll.set_offset(gpui::point(px(0.0), px(0.0)));
            }
        }
        window.refresh();
        cx.notify();
        self.prefetch_neighbors(cx);
    }

    pub(crate) fn prefetch_neighbors(&mut self, cx: &mut Context<Self>) {
        let count = self.page_count();
        if count == 0 {
            return;
        }
        let mut pages = prefetch_pages(self.current_page, count, PREFETCH_RADIUS);
        let current = self.current_page;
        pages.sort_by_key(|page| (page.abs_diff(current), *page));
        let rotation = self.rotation;
        let theme = self.theme;
        for index in pages {
            let key = RenderKey::new(index, self.render_scale());
            self.ensure_rendered(index, key, rotation, theme, true, cx);
        }
    }

    pub(crate) fn schedule_prefetch(&mut self, cx: &mut Context<Self>) {
        self.prefetch_epoch = self.prefetch_epoch.wrapping_add(1);
        let epoch = self.prefetch_epoch;
        let weak = cx.weak_entity();
        let timer = cx.background_executor().timer(Duration::from_millis(140));
        cx.spawn(async move |_, app| {
            timer.await;
            let _ = weak.update(app, |root, cx| {
                if root.prefetch_epoch == epoch {
                    root.prefetch_neighbors(cx);
                }
            });
        })
        .detach();
    }

    /// Keep the page indicator in sync while the continuous list scrolls.
    pub(crate) fn sync_current_page(&mut self, cx: &mut Context<Self>) {
        let count = self.page_count();
        if count == 0 || self.mode != ViewMode::Continuous {
            return;
        }
        let offset = -self
            .continuous_scroll
            .0
            .borrow()
            .base_handle
            .offset()
            .y
            .as_f32();
        let page = page_at_offset(offset, self.item_height(), count);
        if page != self.current_page {
            self.current_page = page;
            cx.notify();
            self.schedule_prefetch(cx);
        }
    }

    fn go_to_hit(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.hits.len() {
            return;
        }
        self.active_hit = Some(index);
        let page = self.hits[index].page;
        self.go_to_page(page, window, cx);
    }

    fn export_page_to_path(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            self.show_error("Open a PDF before exporting", cx);
            return;
        };
        let directory = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(config_dir);
        let receiver = cx.prompt_for_new_path(&directory, Some("page.png"));
        cx.spawn(async move |this, app| {
            if let Ok(Ok(Some(path))) = receiver.await {
                let _ = this.update(app, |root, cx| root.save_page(&path, cx));
            }
        })
        .detach();
    }

    fn save_page(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(document) = self.document.clone() else {
            self.show_error("Open a PDF before exporting", cx);
            return;
        };
        let bytes = match document.save_with_annotations() {
            Ok(bytes) => bytes,
            Err(err) => {
                self.show_error(err, cx);
                return;
            }
        };
        let family = self.settings.font_family_name();
        let page = match swiftleaf::pdf::render_bytes_with_annotations(
            bytes,
            self.current_page,
            self.render_scale(),
            family,
        ) {
            Ok(page) => page,
            Err(err) => {
                self.show_error(format!("Export failed: {err}"), cx);
                return;
            }
        };
        let image = to_rgba_image(&page, self.rotation);
        if let Err(err) = image::DynamicImage::ImageRgba8(image).save(path) {
            self.show_error(format!("Export failed: {err}"), cx);
        }
        cx.notify();
    }

    fn print_document(&mut self, cx: &mut Context<Self>) {
        let Some(document) = self.document.clone() else {
            self.show_error("Open a PDF before printing", cx);
            return;
        };
        let bytes = match document.save_with_annotations() {
            Ok(bytes) => bytes,
            Err(err) => {
                self.show_error(err, cx);
                return;
            }
        };
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("swiftleaf-print-{stamp}.pdf"));
        if let Err(err) = std::fs::write(&path, &bytes) {
            self.show_error(format!("Could not prepare the print file: {err}"), cx);
            return;
        }
        let result = std::thread::spawn(move || {
            #[cfg(target_os = "windows")]
            {
                Command::new("cmd")
                    .args(["/c", "start", "/print"])
                    .arg(&path)
                    .status()
                    .map(|_| ())
            }
            #[cfg(target_os = "macos")]
            {
                Command::new("open")
                    .args(["-a", "Preview"])
                    .arg(&path)
                    .status()
                    .map(|_| ())
            }
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            {
                Command::new("lp").arg(&path).status().map(|_| ())
            }
        })
        .join();
        match result {
            Ok(Ok(())) => {}
            _ => self.show_error("Could not start the system print dialog", cx),
        }
        cx.notify();
    }

    pub(crate) fn on_drop(
        &mut self,
        paths: &ExternalPaths,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(path) = paths.paths().iter().find(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
        }) {
            self.open_path(path.clone(), cx);
        } else {
            self.show_error("Drop a PDF file", cx);
        }
    }

    pub(crate) fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.annotation_mouse_down(event, window, cx) {
            return;
        }
        self.selection = Some(SelectionRect {
            start: event.position,
            end: event.position,
        });
        cx.notify();
    }

    pub(crate) fn mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.annotation_mouse_move(event, cx) {
            return;
        }
        if self.scrollbar_drag {
            self.scrollbar_drag_move(event, cx);
            return;
        }
        if event.pressed_button == Some(MouseButton::Left)
            && let Some(selection) = self.selection.as_mut()
        {
            selection.end = event.position;
            cx.notify();
        }
    }

    pub(crate) fn mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.annotation_mouse_up(cx) {
            self.scrollbar_drag_end(cx);
            return;
        }
        self.scrollbar_drag_end(cx);
        cx.notify();
    }

    pub(crate) fn scroll_wheel(
        &mut self,
        event: &ScrollWheelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.progress_bar && self.document.is_some() {
            cx.notify();
        }
        if self.mode == ViewMode::Continuous && self.document.is_some() {
            let weak = cx.weak_entity();
            window.on_next_frame(move |_, app| {
                let _ = weak.update(app, |root, cx| root.sync_current_page(cx));
            });
        }
        if !(event.modifiers.control || event.modifiers.platform) {
            return;
        }
        let delta = match event.delta {
            gpui::ScrollDelta::Pixels(point) => point.y.as_f32(),
            gpui::ScrollDelta::Lines(point) => point.y * 24.0,
        };
        if delta == 0.0 {
            return;
        }
        let factor = if delta < 0.0 { 1.1 } else { 1.0 / 1.1 };
        let previous = self.zoom;
        let next = (previous * factor).clamp(0.1, 8.0);
        if next == previous {
            return;
        }
        let handle = self.active_scroll_handle();
        let bounds = handle.bounds();
        let offset = handle.offset();
        let relative_x = event.position.x - bounds.origin.x;
        let relative_y = event.position.y - bounds.origin.y;
        let ratio = next / previous;
        handle.set_offset(gpui::point(
            (relative_x + offset.x) * ratio - relative_x,
            (relative_y + offset.y) * ratio - relative_y,
        ));
        self.set_zoom(next);
        cx.notify();
        self.prefetch_neighbors(cx);
    }

    pub(crate) fn active_scroll_handle(&self) -> ScrollHandle {
        match self.mode {
            ViewMode::Continuous => self.continuous_scroll.0.borrow().base_handle.clone(),
            ViewMode::Single => self.single_scroll.clone(),
        }
    }

    fn copy_selection(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(selection) = self.selection else {
            self.show_error("No text selected", cx);
            return;
        };
        let Some(document) = self.document.clone() else {
            return;
        };
        let scale = self.render_scale();
        let handle = self.active_scroll_handle();
        let bounds = handle.bounds();
        let offset = handle.offset();
        let left = f32::from(selection.start.x.min(selection.end.x) - bounds.origin.x + offset.x);
        let right = f32::from(selection.start.x.max(selection.end.x) - bounds.origin.x + offset.x);
        let top = f32::from(selection.start.y.min(selection.end.y) - bounds.origin.y + offset.y);
        let bottom = f32::from(selection.start.y.max(selection.end.y) - bounds.origin.y + offset.y);
        let pages: Vec<usize> = match self.mode {
            ViewMode::Continuous => (0..document.page_count()).collect(),
            ViewMode::Single => vec![self.current_page],
        };
        let mut pieces: Vec<(usize, f32, f32, String)> = Vec::new();
        for index in pages {
            let Some(item) = handle.bounds_for_item(index) else {
                continue;
            };
            let page = document.page(index);
            let (page_w, page_h) = if self.rotation.is_multiple_of(2) {
                (page.width * scale, page.height * scale)
            } else {
                (page.height * scale, page.width * scale)
            };
            let image_left = f32::from(item.origin.x) + (f32::from(item.size.width) - page_w) / 2.0;
            let image_top = f32::from(item.origin.y) + (f32::from(item.size.height) - page_h) / 2.0;
            let x0 = ((left - image_left) / scale).max(0.0);
            let y0 = ((top - image_top) / scale).max(0.0);
            let x1 = ((right - image_left) / scale).min(page.width);
            let y1 = ((bottom - image_top) / scale).min(page.height);
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            for span in document.text_spans(index) {
                let overlaps = span.x < x1
                    && span.x + span.width > x0
                    && span.y < y1
                    && span.y + span.height > y0;
                if overlaps {
                    pieces.push((index, span.y, span.x, span.text.clone()));
                }
            }
        }
        pieces.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then(a.1.total_cmp(&b.1))
                .then(a.2.total_cmp(&b.2))
        });
        let mut text = String::new();
        for piece in pieces {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&piece.3);
        }
        if text.is_empty() {
            self.show_error("No text in selection", cx);
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    pub(crate) fn selection_overlay(&self, handle: ScrollHandle) -> Option<impl IntoElement> {
        let selection = self.selection?;
        if (selection.start.x - selection.end.x).abs() < px(1.0)
            && (selection.start.y - selection.end.y).abs() < px(1.0)
        {
            return None;
        }
        let bounds = handle.bounds();
        let offset = handle.offset();
        let left = selection.start.x.min(selection.end.x) - bounds.origin.x + offset.x;
        let top = selection.start.y.min(selection.end.y) - bounds.origin.y + offset.y;
        let width = (selection.start.x - selection.end.x).abs();
        let height = (selection.start.y - selection.end.y).abs();
        Some(
            div()
                .absolute()
                .left(left)
                .top(top)
                .w(width)
                .h(height)
                .bg(self.palette.selection),
        )
    }
}

impl Root {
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
        self.copy_selection(window, cx);
    }

    pub fn toggle_theme(&mut self, _: &ToggleTheme, window: &mut Window, cx: &mut Context<Self>) {
        if self.input_focused(window, cx) {
            return;
        }
        self.theme = self.theme.cycle();
        self.settings.theme = self.theme.id().to_string();
        self.settings.save();
        self.refresh_palette(cx);
    }

    pub fn toggle_vibrancy(
        &mut self,
        _: &ToggleVibrancy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.input_focused(window, cx) {
            return;
        }
        self.vibrancy = self.vibrancy.cycle();
        self.settings.vibrancy = self.vibrancy.id().to_string();
        self.settings.save();
        window.set_background_appearance(self.vibrancy.into());
        self.refresh_palette(cx);
    }

    pub fn rotate(&mut self, _: &Rotate, _window: &mut Window, cx: &mut Context<Self>) {
        self.rotation = (self.rotation + 1) % 4;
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
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_toolbar_visible(!self.settings.show_toolbar, cx);
    }

    pub(crate) fn set_toolbar_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.settings.show_toolbar = visible;
        if !visible {
            self.toolbar_revealed = false;
        }
        self.settings.save();
        cx.notify();
    }

    pub(crate) fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.show_sidebar = !self.show_sidebar;
        if self.show_sidebar {
            let has_outline = self
                .document
                .as_ref()
                .is_some_and(|doc| !doc.outline().is_empty());
            if self.sidebar_tab == SidebarTab::Outline && !has_outline {
                self.sidebar_tab = SidebarTab::Thumbnails;
            }
        }
        cx.notify();
    }

    pub(crate) fn set_sidebar_tab(&mut self, tab: SidebarTab, cx: &mut Context<Self>) {
        self.sidebar_tab = tab;
        cx.notify();
    }

    pub(crate) fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_search = !self.show_search;
        if self.show_search {
            let handle = self.search_field.read(cx).focus_handle().clone();
            window.focus(&handle, cx);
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
