use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::Duration,
};

use std::collections::HashMap;

use gpui::{
    AppContext, ClipboardItem, Context, ExternalPaths, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathPromptOptions, ScrollHandle, ScrollWheelEvent,
    Window, px,
};
use swiftleaf::pdf::annotations::PdfRect;

use swiftleaf::pdf::{OpenError, PdfDocument};

use crate::{actions::*, recent::config_dir};

use super::{
    annotation::page_point,
    page_cache::{
        ImageKey, RenderKey, page_at_offset, prefetch_pages, to_render_image, to_rgba_image,
        PREVIEW_SCALE,
    },
    page_view::SelectionRect,
    root::{FitMode, Root, ViewMode},
    sidebar::SidebarTab,
};

const PREFETCH_RADIUS: usize = 6;

impl Root {
    pub fn ensure_rendered(
        &mut self,
        index: usize,
        key: RenderKey,
        rotation: usize,
        filter: u16,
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
        let image_key = ImageKey::new(key, rotation, filter);
        let task = cx.background_spawn(async move {
            let result = if cancellable {
                document.render_page_cancellable(index, key.scale())
            } else {
                document.render_page(index, key.scale()).map(Some)
            };
            result.map(|page| {
                page.map(|page| {
                    let image = to_render_image(&page, rotation, filter);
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
            // Coalesce completion repaints: a prefetch burst finishes one
            // page at a time and repainting the whole window per page stalls
            // the frame loop. One repaint per 60ms window shows everything.
            let _ = weak.update(app, |root, cx| root.schedule_render_notify(cx));
        })
        .detach();
    }

    /// Repaint at most once per 60ms while a prefetch burst completes.
    pub(crate) fn schedule_render_notify(&mut self, cx: &mut Context<Self>) {
        self.render_notify_epoch = self.render_notify_epoch.wrapping_add(1);
        let epoch = self.render_notify_epoch;
        let weak = cx.weak_entity();
        cx.spawn(async move |_, app| {
            app.background_executor()
                .timer(Duration::from_millis(60))
                .await;
            let _ = weak.update(app, |root, cx| {
                if root.render_notify_epoch == epoch {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn open_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_root(window, cx);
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
    }

    pub(crate) fn open_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.open_path_with_password(path, None, cx);
    }

    pub(super) fn open_path_with_password(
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
        let epoch = self.open_epoch.wrapping_add(1);
        self.open_epoch = epoch;
        self.opening = true;
        let password = password.map(str::to_owned);
        let open_path = path.clone();
        let weak = cx.weak_entity();
        let task =
            cx.background_spawn(async move { PdfDocument::open(&open_path, password.as_deref()) });
        cx.spawn(async move |_, app| {
            let result = task.await;
            let _ = weak.update(app, |root, cx| {
                if root.open_epoch == epoch {
                    root.finish_open(path, result, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn finish_open(
        &mut self,
        path: PathBuf,
        result: Result<PdfDocument, OpenError>,
        cx: &mut Context<Self>,
    ) {
        self.opening = false;
        match result {
            Ok(document) => {
                self.document = Some(Arc::new(document));
                if self.show_info {
                    self.sync_info_fields(cx);
                }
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
                self.single_scroll.set_offset(gpui::point(px(0.0), px(0.0)));
                let document = self.document.clone();
                let weak = cx.weak_entity();
                cx.spawn(async move |_, app| {
                    for _ in 0..100 {
                        app.background_executor()
                            .timer(Duration::from_millis(100))
                            .await;
                        if document.as_ref().is_none_or(|doc| doc.outline_ready()) {
                            let _ = weak.update(app, |_, cx| cx.notify());
                            break;
                        }
                    }
                })
                .detach();
                cx.notify();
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
        self.search_epoch = self.search_epoch.wrapping_add(1);
        let epoch = self.search_epoch;
        self.hits.clear();
        self.active_hit = None;
        cx.notify();
        if query.is_empty() {
            return;
        }
        let Some(document) = self.document.clone() else {
            return;
        };
        // Full-text search over hundreds of pages extracts the whole text
        // layer on first use — running that on the UI thread froze the app
        // completely on large documents. Debounce, then search in the
        // background and apply only the latest query's results.
        let query = query.to_string();
        let weak = cx.weak_entity();
        cx.spawn(async move |_, app| {
            app.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let task = weak.update(app, |root, cx| {
                if root.search_epoch == epoch {
                    Some(cx.background_spawn(async move { document.search(&query) }))
                } else {
                    None
                }
            });
            let Some(task) = task.ok().flatten() else {
                return;
            };
            let hits = task.await;
            let _ = weak.update(app, |root, cx| {
                if root.search_epoch == epoch {
                    root.hits = hits;
                    root.active_hit = if root.hits.is_empty() { None } else { Some(0) };
                    cx.notify();
                }
            });
        })
        .detach();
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
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.pending_path.clone() else {
            return;
        };
        let password = self.password_field.read(cx).text().to_string();
        self.focus_root(window, cx);
        self.open_path_with_password(path, Some(&password), cx);
    }

    pub(crate) fn cancel_password(
        &mut self,
        _: &CancelPassword,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_password = false;
        self.pending_path = None;
        window.focus(&self.focus.clone(), cx);
        cx.notify();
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
        self.selection = None;
        self.selection_spans.clear();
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
        let filter = super::page_cache::filter_key(self.appearance);
        let scale = self.render_scale();
        for index in pages {
            let key = RenderKey::new(index, scale);
            if index.abs_diff(current) > 1 {
                // Far pages paint a fast low-res copy first so flipping
                // through shows content within a frame; the full render
                // follows behind it. The current page and its neighbours go
                // straight to full quality so they never wait behind a
                // queue of preview requests.
                let preview_key = RenderKey::new(index, PREVIEW_SCALE);
                self.ensure_rendered(index, preview_key, rotation, filter, false, cx);
            }
            self.ensure_rendered(index, key, rotation, filter, true, cx);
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
            self.prefetch_neighbors(cx);
        }
    }

    pub(super) fn go_to_hit(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.hits.len() {
            return;
        }
        self.active_hit = Some(index);
        let page = self.hits[index].page;
        self.go_to_page(page, window, cx);
    }

    pub(super) fn export_page_to_path(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn save_page(&mut self, path: &Path, cx: &mut Context<Self>) {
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

    pub(super) fn print_document(&mut self, cx: &mut Context<Self>) {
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

    /// Derives the per-page highlighted text rects from the current
    /// selection rect by intersecting it with each page's text spans.
    /// Geometry is captured on the UI thread (item bounds are only valid
    /// while the list is laid out); the span math — including any first
    /// text-layer extraction — runs in the background so large documents
    /// never freeze the UI. Rects are stored in CropBox space; rendering
    /// maps them through `screen_rect` with the live rotation and scale.
    pub(crate) fn update_selection_spans(&mut self, cx: &mut Context<Self>) {
        self.selection_spans.clear();
        self.selection_epoch = self.selection_epoch.wrapping_add(1);
        let Some(selection) = self.selection else {
            return;
        };
        if (selection.start.x - selection.end.x).abs() < px(2.0)
            && (selection.start.y - selection.end.y).abs() < px(2.0)
        {
            return;
        }
        let Some(document) = self.document.clone() else {
            return;
        };
        let handle = self.active_scroll_handle();
        let bounds = handle.bounds();
        let offset = handle.offset();
        let scale = self.render_scale();
        let rotation = self.rotation;
        let current = self.current_page;
        let single = self.mode == ViewMode::Single;
        let left = f32::from(selection.start.x.min(selection.end.x) - bounds.origin.x + offset.x);
        let right = f32::from(selection.start.x.max(selection.end.x) - bounds.origin.x + offset.x);
        let top = f32::from(selection.start.y.min(selection.end.y) - bounds.origin.y + offset.y);
        let bottom = f32::from(selection.start.y.max(selection.end.y) - bounds.origin.y + offset.y);
        let items: Vec<(usize, (f32, f32, f32, f32))> = (0..document.page_count())
            .filter_map(|index| {
                handle.bounds_for_item(index).map(|item| {
                    (
                        index,
                        (
                            f32::from(item.origin.x),
                            f32::from(item.origin.y),
                            f32::from(item.size.width),
                            f32::from(item.size.height),
                        ),
                    )
                })
            })
            .collect();
        let epoch = self.selection_epoch;
        let weak = cx.weak_entity();
        let task = cx.background_spawn(async move {
            compute_selection_spans(
                &document,
                (left, top, right, bottom),
                &items,
                scale,
                rotation,
                single,
                current,
            )
        });
        cx.spawn(async move |_, app| {
            let spans = task.await;
            let _ = weak.update(app, |root, cx| {
                if root.selection_epoch == epoch {
                    root.selection_spans = spans;
                    cx.notify();
                }
            });
        })
        .detach();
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
        self.update_selection_spans(cx);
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
            self.update_selection_spans(cx);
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
            // Scrolling can stall inside one page; the debounced prefetch
            // still tops up the neighbourhood once the wheel settles.
            self.schedule_prefetch(cx);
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

    pub(super) fn copy_selection(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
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
        if !document.text_layer_ready() {
            // The background text-layer parse has not finished yet; blocking
            // on it here would freeze the UI on large documents.
            self.show_error("Text layer is still loading — try again in a moment", cx);
            return;
        }
        let mut pieces: Vec<(usize, f32, f32, String)> = Vec::new();
        for index in pages {
            let Some(item) = handle.bounds_for_item(index) else {
                continue;
            };
            let page = document.page(index);
            let space = page.space();
            let (page_w, page_h) = if self.rotation.is_multiple_of(2) {
                (page.width * scale, page.height * scale)
            } else {
                (page.height * scale, page.width * scale)
            };
            let image_left = f32::from(item.origin.x) + (f32::from(item.size.width) - page_w) / 2.0;
            let image_top = f32::from(item.origin.y) + (f32::from(item.size.height) - page_h) / 2.0;
            let (first_x, first_y) = page_point(
                left - image_left,
                top - image_top,
                space,
                self.rotation,
                page,
                scale,
            );
            let (last_x, last_y) = page_point(
                right - image_left,
                bottom - image_top,
                space,
                self.rotation,
                page,
                scale,
            );
            let x0 = first_x.min(last_x);
            let x1 = first_x.max(last_x);
            let y0 = first_y.min(last_y);
            let y1 = first_y.max(last_y);
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            for span in document.text_spans(index) {
                let rect = space.from_media(PdfRect::new(span.x, span.y, span.width, span.height));
                if rect.x >= x1 || rect.x + rect.w <= x0 || rect.y >= y1 || rect.y + rect.h <= y0 {
                    continue;
                }
                let from = ((x0 - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
                let to = ((x1 - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
                let text = clipped_span_text(&span.text, from, to);
                if !text.is_empty() {
                    pieces.push((index, rect.y, rect.x, text));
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

}

/// Background half of [`Root::update_selection_spans`]: maps the selection
/// onto each laid-out page and intersects it with the page's text spans.
/// A span counts as selected when the selection covers at least half its
/// height, and is clipped horizontally to the selection, matching normal
/// text-select behaviour. Uses `try_text_spans` so a still-parsing text
/// layer yields no spans instead of blocking the worker.
fn compute_selection_spans(
    document: &PdfDocument,
    sel_px: (f32, f32, f32, f32),
    items: &[(usize, (f32, f32, f32, f32))],
    scale: f32,
    rotation: usize,
    single: bool,
    current: usize,
) -> HashMap<usize, Vec<PdfRect>> {
    let (left, top, right, bottom) = sel_px;
    let mut result: HashMap<usize, Vec<PdfRect>> = HashMap::new();
    for (index, (origin_x, origin_y, size_w, size_h)) in items {
        if single && *index != current {
            continue;
        }
        let page = document.page(*index);
        let space = page.space();
        let (page_w, page_h) = if rotation.is_multiple_of(2) {
            (page.width * scale, page.height * scale)
        } else {
            (page.height * scale, page.width * scale)
        };
        let image_left = origin_x + (size_w - page_w) / 2.0;
        let image_top = origin_y + (size_h - page_h) / 2.0;
        let sel_left = ((left - image_left) / scale).max(0.0);
        let sel_top = ((top - image_top) / scale).max(0.0);
        let sel_right = ((right - image_left) / scale).min(space.width());
        let sel_bottom = ((bottom - image_top) / scale).min(space.height());
        if sel_right <= sel_left || sel_bottom <= sel_top {
            continue;
        }
        // Map both corners into CropBox space; rotation makes the corners
        // trade places, so normalise into an axis-aligned rect.
        let (ax, ay) = page_point(sel_left, sel_top, space, rotation, page, scale);
        let (bx, by) = page_point(sel_right, sel_bottom, space, rotation, page, scale);
        let sel = PdfRect::new(ax.min(bx), ay.min(by), (bx - ax).abs(), (by - ay).abs());
        let Some(spans) = document.try_text_spans(*index) else {
            continue;
        };
        let mut rects: Vec<PdfRect> = Vec::new();
        for span in spans {
            let span = space.from_media(PdfRect::new(span.x, span.y, span.width, span.height));
            let Some(overlap) = span.intersection(sel) else {
                continue;
            };
            if overlap.h < span.h * 0.5 || overlap.w < 0.5 {
                continue;
            }
            let x = span.x.max(sel.x);
            let x1 = span.right().min(sel.right());
            rects.push(PdfRect::new(x, span.y, x1 - x, span.h));
        }
        if !rects.is_empty() {
            result.insert(*index, rects);
        }
    }
    result
}

fn clipped_span_text(text: &str, from: f32, to: f32) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    let start = (from * chars.len() as f32).floor() as usize;
    let end = ((to * chars.len() as f32).ceil() as usize).min(chars.len());
    chars[start.min(end)..end].iter().collect()
}

#[cfg(test)]
mod tests {
    use super::clipped_span_text;

    #[test]
    fn selection_clips_span_to_characters() {
        assert_eq!(clipped_span_text("hello", 0.0, 1.0), "hello");
        assert_eq!(clipped_span_text("hello", 0.0, 0.5), "hel");
        assert_eq!(clipped_span_text("hello", 0.4, 0.8), "ll");
        assert_eq!(clipped_span_text("hello", 0.8, 1.0), "o");
        assert_eq!(clipped_span_text("你好", 0.0, 0.5), "你");
    }
}
