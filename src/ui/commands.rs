use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
    time::Duration,
};

use gpui::{
    AppContext, ClipboardItem, Context, ExternalPaths, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PathPromptOptions, ScrollHandle, ScrollWheelEvent, Window, px,
};

use foliagx::pdf::{OpenError, PdfDocument};

use crate::{actions::*, recent::config_dir};

use super::{
    page_cache::{
        ImageKey, PREVIEW_SCALE, RenderKey, font_key, page_at_offset, prefetch_pages,
        to_render_image, to_rgba_image,
    },
    root::{FitMode, Root, ViewMode},
    sidebar::SidebarTab,
    text_selection::{self, Caret, CursorTool, HandDrag, TextSelectionState},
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
        let epoch = self.render_epoch;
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
            let inserted = weak.update(app, |root, cx| {
                // A render that started before a document switch must not
                // publish pixels into the new document's cache.
                if !root.render_epoch.matches(epoch) {
                    return false;
                }
                let mut guard = root.cache.lock().expect("page cache lock");
                match result {
                    Ok(Some((page, image))) => {
                        guard.insert_raw(key, page);
                        guard.insert_image(image_key, image);
                    }
                    Ok(None) => {
                        guard.unmark_pending(key);
                        return false;
                    }
                    Err(err) => {
                        guard.unmark_pending(key);
                        drop(guard);
                        root.show_error(format!("Render failed: {err}"), cx);
                        return false;
                    }
                }
                true
            });
            if !matches!(inserted, Ok(true)) {
                return;
            }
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
        self.open_bar_hold = false;
        self.open_progress = 0;
        self.open_progress_from = 0;
        let password = password.map(str::to_owned);
        let open_path = path.clone();
        let weak = cx.weak_entity();
        let progress = Arc::new(AtomicU8::new(0));
        let open_progress = progress.clone();
        let task = cx.background_spawn(async move {
            PdfDocument::open_with_progress(&open_path, password.as_deref(), &open_progress)
        });
        let poll_progress = progress.clone();
        let poll_weak = weak.clone();
        cx.spawn(async move |_, app| {
            loop {
                app.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let running = poll_weak
                    .update(app, |root, cx| {
                        if root.open_epoch != epoch || !root.opening {
                            return false;
                        }
                        root.set_open_progress(poll_progress.load(Ordering::Relaxed), cx);
                        true
                    })
                    .unwrap_or(false);
                if !running {
                    break;
                }
            }
        })
        .detach();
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
        let was_opening = self.opening;
        self.opening = false;
        if was_opening {
            // Let the bar visibly finish at 100% before it disappears, so a
            // fast open still reads as a completed progress rather than a
            // bar that vanished part-way.
            self.set_open_progress(100, cx);
            self.open_bar_hold = true;
            let epoch = self.open_epoch;
            let weak = cx.weak_entity();
            cx.spawn(async move |_, app| {
                app.background_executor()
                    .timer(Duration::from_millis(260))
                    .await;
                let _ = weak.update(app, |root, cx| {
                    if root.open_epoch == epoch {
                        root.open_bar_hold = false;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        match result {
            Ok(document) => {
                self.document = Some(Arc::new(document));
                // Invalidate work started for the previous document before
                // any new render or search can be applied.
                self.render_epoch = self.render_epoch.bump();
                self.search_epoch = self.search_epoch.wrapping_add(1);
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
                self.search_query.clear();
                self.search_field.update(cx, |field, cx| field.clear(cx));
                self.clear_text_selection();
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
                            let _ = weak.update(app, |root, cx| {
                                if root.sidebar_tab == SidebarTab::Outline
                                    && document
                                        .as_ref()
                                        .is_some_and(|doc| doc.outline_snapshot().is_empty())
                                {
                                    root.sidebar_tab = SidebarTab::Thumbnails;
                                }
                                cx.notify();
                            });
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
        let document_id = Arc::as_ptr(&document) as usize;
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
                let current_document = root.document.as_ref().map(|doc| Arc::as_ptr(doc) as usize);
                if search_results_are_current(
                    epoch,
                    root.search_epoch,
                    document_id,
                    current_document,
                ) {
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
        self.clear_text_selection();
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
        let font = font_key(&self.settings.font_family);
        let scale = self.render_scale();
        for index in pages {
            let key = RenderKey::new(index, scale).with_font(font);
            if index.abs_diff(current) > 1 {
                // Far pages paint a fast low-res copy first so flipping
                // through shows content within a frame; the full render
                // follows behind it. The current page and its neighbours go
                // straight to full quality so they never wait behind a
                // queue of preview requests.
                let preview_key = RenderKey::new(index, PREVIEW_SCALE).with_font(font);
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
        let path = path.to_path_buf();
        let family = self.settings.font_family_name();
        let scale = self.render_scale();
        let page = self.current_page;
        let rotation = self.rotation;
        let weak = cx.weak_entity();
        // Serialisation, rasterisation and PNG encoding of a large annotated
        // page can take seconds; none of it may run on the UI thread.
        let task = cx.background_spawn(async move {
            let bytes = document.save_with_annotations()?;
            let rendered =
                foliagx::pdf::render_bytes_with_annotations(bytes, page, scale, family)?;
            let image = to_rgba_image(&rendered, rotation);
            image::DynamicImage::ImageRgba8(image)
                .save(&path)
                .map_err(|err| format!("Export failed: {err}"))
        });
        cx.spawn(async move |_, app| {
            if let Err(err) = task.await {
                let _ = weak.update(app, |root, cx| root.show_error(err, cx));
            }
        })
        .detach();
        cx.notify();
    }

    pub(super) fn print_document(&mut self, cx: &mut Context<Self>) {
        let Some(document) = self.document.clone() else {
            self.show_error("Open a PDF before printing", cx);
            return;
        };
        let weak = cx.weak_entity();
        let task = cx.background_spawn(async move {
            let bytes = document.save_with_annotations()?;
            let path = print_temp_path();
            std::fs::write(&path, &bytes)
                .map_err(|err| format!("Could not prepare the print file: {err}"))?;
            print_command(&path)
                .spawn()
                .map(|_| ())
                .map_err(|_| "Could not start the system print dialog".to_string())
        });
        cx.spawn(async move |_, app| {
            if let Err(err) = task.await {
                let _ = weak.update(app, |root, cx| root.show_error(err, cx));
            }
        })
        .detach();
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

    /// Open an external URL with the system browser.
    pub(crate) fn open_url(&mut self, url: &str, cx: &mut Context<Self>) {
        let url = url.to_string();
        let weak = cx.weak_entity();
        // Spawning a browser through `cmd /c start` or `xdg-open` can take
        // hundreds of milliseconds and must not stall the frame loop.
        let task = cx.background_spawn(async move {
            open_url_command(&url)
                .spawn()
                .map(|_| ())
                .map_err(|_| "Could not open link".to_string())
        });
        cx.spawn(async move |_, app| {
            if let Err(err) = task.await {
                let _ = weak.update(app, |root, cx| root.show_error(err, cx));
            }
        })
        .detach();
    }

    pub(crate) fn clear_text_selection(&mut self) {
        self.text_selection = None;
        self.selected_text.clear();
        self.selection_spans.clear();
    }

    /// Pages whose rendered rectangle intersects the scroll viewport.
    fn visible_pages(&self) -> Vec<usize> {
        let Some(document) = self.document.as_ref() else {
            return Vec::new();
        };
        if self.mode == ViewMode::Single {
            return vec![self.current_page];
        }
        let bounds = self.active_scroll_handle().bounds();
        let right = bounds.origin.x.as_f32() + bounds.size.width.as_f32();
        let bottom = bounds.origin.y.as_f32() + bounds.size.height.as_f32();
        let item_height = self.item_height();
        (0..document.page_count())
            .filter(|&index| {
                self.page_rect_with_item_height(index, item_height)
                    .is_some_and(|(left, top, width, height)| {
                        left < right
                            && left + width > bounds.origin.x.as_f32()
                            && top < bottom
                            && top + height > bounds.origin.y.as_f32()
                    })
            })
            .collect()
    }

    fn start_text_selection(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.clear_text_selection();
        let Some(document) = self.document.clone() else {
            return;
        };
        let pages = self.visible_pages();
        if pages.is_empty() {
            return;
        }
        let runs = text_selection::build_runs(&document, &pages);
        if runs.is_empty() {
            if !document.text_layer_ready() {
                self.show_error("Text layer is still loading — try again in a moment", cx);
            }
            return;
        }
        let Some((page, (x, y), _)) = self.pointer_page(position, None) else {
            return;
        };
        let Some(caret) = text_selection::caret_at(&runs, page, x, y) else {
            return;
        };
        self.text_selection = Some(TextSelectionState {
            anchor: caret,
            focus: caret,
            runs,
        });
        cx.notify();
    }

    fn update_text_selection(&mut self, focus: Caret, cx: &mut Context<Self>) {
        let Some(mut state) = self.text_selection.take() else {
            return;
        };
        state.focus = focus;
        let (rects, text) = text_selection::highlight(&state.runs, state.anchor, state.focus);
        self.selection_spans = rects;
        self.selected_text = text;
        self.text_selection = Some(state);
        cx.notify();
    }

    fn start_hand_drag(&mut self, event: &MouseDownEvent) {
        let handle = self.active_scroll_handle();
        self.hand_drag = Some(HandDrag {
            start: event.position,
            offset: handle.offset(),
            handle,
        });
    }

    fn move_hand_drag(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = self.hand_drag.clone() else {
            return;
        };
        let max = drag.handle.max_offset();
        let x = (drag.offset.x + (event.position.x - drag.start.x)).clamp(-max.x, px(0.0));
        let y = (drag.offset.y + (event.position.y - drag.start.y)).clamp(-max.y, px(0.0));
        drag.handle.set_offset(gpui::point(x, y));
        cx.notify();
    }

    pub(crate) fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left {
            return;
        }
        if self.annotation_mouse_down(event, window, cx) {
            return;
        }
        match self.cursor_tool {
            CursorTool::Hand => {
                self.clear_text_selection();
                self.start_hand_drag(event);
                cx.notify();
            }
            CursorTool::Text => self.start_text_selection(event.position, cx),
        }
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
        if event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        if self.hand_drag.is_some() {
            self.move_hand_drag(event, cx);
            return;
        }
        let focus = self.text_selection.as_ref().and_then(|state| {
            let (page, (x, y), _) = self.pointer_page(event.position, None)?;
            text_selection::caret_at(&state.runs, page, x, y)
        });
        if let Some(focus) = focus {
            self.update_text_selection(focus, cx);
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
        if self.hand_drag.take().is_some() {
            self.scrollbar_drag_end(cx);
            cx.notify();
            return;
        }
        let empty_click = self
            .text_selection
            .as_ref()
            .is_some_and(|state| state.anchor == state.focus);
        if empty_click {
            self.clear_text_selection();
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
        if self.selected_text.is_empty() {
            let loading = self.text_selection.is_some()
                && !self
                    .document
                    .as_ref()
                    .is_some_and(|document| document.text_layer_ready());
            if loading {
                self.show_error("Text layer is still loading — try again in a moment", cx);
            } else {
                self.show_error("No text selected", cx);
            }
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(self.selected_text.clone()));
    }
}

/// Search results may only be applied while the query epoch is current and
/// the document they were computed from is still the open one.
fn search_results_are_current(
    epoch: u64,
    current_epoch: u64,
    document: usize,
    current_document: Option<usize>,
) -> bool {
    epoch == current_epoch && current_document == Some(document)
}

fn print_temp_path() -> PathBuf {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis())
        .unwrap_or(0);
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "Foliagx-print-{}-{stamp}-{sequence}.pdf",
        std::process::id()
    ))
}

fn print_command(path: &Path) -> Command {
    #[cfg(target_os = "windows")]
    {
        let mut command = Command::new("cmd");
        command.args(["/c", "start", "/print"]).arg(path);
        command
    }
    #[cfg(target_os = "macos")]
    {
        let mut command = Command::new("open");
        command.args(["-a", "Preview"]).arg(path);
        command
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let mut command = Command::new("lp");
        command.arg(path);
        command
    }
}

fn open_url_command(url: &str) -> Command {
    #[cfg(target_os = "windows")]
    {
        let mut command = Command::new("cmd");
        command.args(["/c", "start", ""]).arg(url);
        command
    }
    #[cfg(target_os = "macos")]
    {
        let mut command = Command::new("open");
        command.arg(url);
        command
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let mut command = Command::new("xdg-open");
        command.arg(url);
        command
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_results_from_another_document_are_rejected() {
        assert!(search_results_are_current(4, 4, 42, Some(42)));
        assert!(!search_results_are_current(4, 5, 42, Some(42)));
        assert!(!search_results_are_current(4, 4, 42, Some(7)));
        assert!(!search_results_are_current(4, 4, 42, None));
    }

    #[test]
    fn print_temp_paths_are_unique_and_are_pdf_files() {
        let first = print_temp_path();
        let second = print_temp_path();
        assert_ne!(first, second);
        assert_eq!(first.extension().and_then(|ext| ext.to_str()), Some("pdf"));
    }

    #[test]
    fn external_commands_receive_the_url_without_joining() {
        let command = open_url_command("https://example.com");
        let arguments: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(arguments.iter().any(|arg| arg == "https://example.com"));
    }
}
