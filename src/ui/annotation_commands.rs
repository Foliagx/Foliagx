use std::time::Duration;

use gpui::{Context, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Window};
use swiftleaf::pdf::{
    annotations::{Annotation, AnnotationKind, PdfRect},
    save,
};

use crate::actions::{
    CancelAnnotation, ConfirmAnnotationText, DeleteAnnotation, RedoAnnotation, SaveDocument,
    SaveDocumentAs, UndoAnnotation,
};

use super::{
    annotation::{self, AnnotationTool, Drag, DragMode},
    root::{Root, ViewMode},
};

type PointerPage = (usize, (f32, f32), (f32, f32));

impl Root {
    pub fn set_annotation_tool(&mut self, tool: Option<AnnotationTool>, cx: &mut Context<Self>) {
        self.annotation.tool = tool;
        self.annotation.draft = None;
        self.annotation.drag = None;
        self.annotation.text_anchor = None;
        if tool.is_none() {
            self.annotation.selected = None;
        } else {
            // Annotating and selecting text are exclusive: starting a drawing
            // tool drops any active text selection so the next drag draws.
            self.clear_text_selection();
        }
        cx.notify();
    }

    /// Maps a window position onto the page underneath it, returning
    /// `(page, (x, y) in CropBox space, (x, y) in item-local px)`.
    ///
    /// The page rectangle comes from [`Root::page_rect_in_window`], which
    /// derives it from the `uniform_list` geometry. `ScrollHandle::
    /// bounds_for_item` is unusable here because `uniform_list` never fills
    /// the handle's `child_bounds`, which is why annotations used to do
    /// nothing in continuous mode.
    ///
    /// When `clamp_to` is `Some(page)`, the pointer is forced onto that page
    /// with the position clamped to its bounds, so dragging past a page edge
    /// keeps drawing on the page the drag started on.
    pub(crate) fn pointer_page(
        &self,
        position: Point<Pixels>,
        clamp_to: Option<usize>,
    ) -> Option<PointerPage> {
        let document = self.document.as_ref()?;
        let handle = self.active_scroll_handle();
        let bounds = handle.bounds();
        if bounds.size.width.as_f32() <= 0.0 {
            return None;
        }
        let offset = handle.offset();
        // Scroll offsets are negative when scrolled down (see progress.rs),
        // so the viewport's content origin is `-offset`, not `+offset`.
        let content_y = (position.y - bounds.origin.y - offset.y).as_f32();
        let index = match self.mode {
            ViewMode::Continuous => {
                (content_y.max(0.0) / self.item_height().max(1.0)).floor() as usize
            }
            ViewMode::Single => self.current_page,
        };
        let index = clamp_to.unwrap_or(index);
        if index >= document.page_count() {
            return None;
        }
        // `bounds_for_item` is always `None` for a `uniform_list`, so derive
        // the page rectangle from the list geometry instead.
        let (left, top, page_w, page_h) = self.page_rect_in_window(index)?;
        let mut local_x = position.x.as_f32() - left;
        let mut local_y = position.y.as_f32() - top;
        if clamp_to.is_some() {
            local_x = local_x.clamp(0.0, page_w);
            local_y = local_y.clamp(0.0, page_h);
        }
        let page = document.page(index);
        let scale = self.render_scale();
        let (x, y) =
            annotation::page_point(local_x, local_y, page.space(), self.rotation, page, scale);
        Some((index, (x, y), (local_x, local_y)))
    }

    pub(crate) fn annotation_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(tool) = self.annotation.tool else {
            return false;
        };
        if event.button != MouseButton::Left {
            return false;
        }
        let Some((page, (x, y), (local_x, local_y))) = self.pointer_page(event.position, None)
        else {
            return false;
        };
        let Some(document) = self.document.clone() else {
            return false;
        };
        if tool != AnnotationTool::Select {
            let space = document.page(page).space();
            if x < 0.0 || y < 0.0 || x > space.width() || y > space.height() {
                return true;
            }
        }

        if tool == AnnotationTool::Text {
            self.annotation.text_anchor = Some((page, (x, y)));
            self.annotation_text.update(cx, |field, cx| field.clear(cx));
            let handle = self.annotation_text.read(cx).focus_handle().clone();
            window.focus(&handle, cx);
            cx.notify();
            return true;
        }

        if tool == AnnotationTool::Select {
            let store = document
                .annotations()
                .lock()
                .expect("annotation store lock");
            if let Some(id) = self.annotation.selected
                && let Some(annotation) = store.get(id).filter(|a| a.page == page).cloned()
            {
                let screen = annotation::screen_rect(
                    annotation.rect,
                    document.page(page).space(),
                    self.rotation,
                    document.page(page),
                    self.render_scale(),
                );
                if let Some(corner) = annotation::handle_at(screen, local_x, local_y) {
                    drop(store);
                    self.annotation.drag = Some(Drag {
                        mode: DragMode::Resize(corner),
                        page,
                        anchor: (x, y),
                        original: annotation,
                    });
                    cx.notify();
                    return true;
                }
            }
            let page_annotations: Vec<Annotation> = store.on_page(page).cloned().collect();
            if let Some(id) = annotation::annotation_at(&page_annotations, x, y) {
                let original = store.get(id).cloned().expect("hit annotation exists");
                drop(store);
                self.annotation.selected = Some(id);
                self.annotation.drag = Some(Drag {
                    mode: DragMode::Move,
                    page,
                    anchor: (x, y),
                    original,
                });
            } else {
                drop(store);
                self.annotation.selected = None;
            }
            cx.notify();
            return true;
        }

        let kind = tool.kind().expect("drawing tool has a kind");
        let id = document
            .annotations()
            .lock()
            .expect("annotation store lock")
            .next_id();
        let mut draft = Annotation::new(id, page, kind, PdfRect::new(x, y, 0.0, 0.0));
        draft.color = if tool == AnnotationTool::Text {
            [0.1, 0.1, 0.1]
        } else {
            self.annotation.current_color()
        };
        draft.stroke_width = self.annotation.width;
        if tool == AnnotationTool::Ink {
            draft.points.push((x, y));
        }
        if tool == AnnotationTool::Arrow {
            draft.points.push((x, y));
            draft.points.push((x, y));
        }
        self.annotation.selected = None;
        self.annotation.draft = Some(draft.clone());
        self.annotation.drag = Some(Drag {
            mode: DragMode::Move,
            page,
            anchor: (x, y),
            original: draft,
        });
        cx.notify();
        true
    }

    pub(crate) fn annotation_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(drag) = self.annotation.drag.clone() else {
            return false;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            return true;
        }
        // Clamp to the page the drag started on so strokes and shapes
        // survive the pointer wandering onto a neighbouring page.
        let Some((_, (x, y), _)) = self.pointer_page(event.position, Some(drag.page)) else {
            return true;
        };
        if let Some(draft) = self.annotation.draft.as_mut() {
            match draft.kind {
                AnnotationKind::Ink => {
                    if draft
                        .points
                        .last()
                        .is_none_or(|last| (last.0 - x).abs() + (last.1 - y).abs() > 0.4)
                    {
                        draft.points.push((x, y));
                    }
                    draft.rect = annotation::points_bounds(&draft.points);
                }
                AnnotationKind::Arrow => {
                    if draft.points.len() < 2 {
                        draft.points.push((x, y));
                    } else {
                        draft.points[1] = (x, y);
                    }
                    draft.rect = annotation::normalized(PdfRect::new(
                        drag.anchor.0,
                        drag.anchor.1,
                        x - drag.anchor.0,
                        y - drag.anchor.1,
                    ));
                }
                _ => {
                    draft.rect = annotation::normalized(PdfRect::new(
                        drag.anchor.0,
                        drag.anchor.1,
                        x - drag.anchor.0,
                        y - drag.anchor.1,
                    ));
                }
            }
            cx.notify();
            return true;
        }
        let mut updated = drag.original.clone();
        let dx = x - drag.anchor.0;
        let dy = y - drag.anchor.1;
        match drag.mode {
            DragMode::Move => annotation::translate(&mut updated, dx, dy),
            DragMode::Resize(corner) => annotation::resize(&mut updated, corner, dx, dy),
        }
        self.annotation.draft = Some(updated);
        cx.notify();
        true
    }

    pub(crate) fn annotation_mouse_up(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(mut draft) = self.annotation.draft.take() else {
            self.annotation.drag = None;
            return false;
        };
        self.annotation.drag = None;
        let Some(document) = self.document.clone() else {
            return true;
        };
        if draft.kind == AnnotationKind::Ink {
            draft.rect = annotation::points_bounds(&draft.points);
        }
        if draft.kind.is_markup() {
            let space = document.page(draft.page).space();
            let mut selection = annotation::normalized(draft.rect);
            // `try_text_spans` never blocks the UI thread; if the text layer
            // is still parsing, fall back to the plain rectangle.
            let spans = document.try_text_spans(draft.page).unwrap_or(&[]);
            // A mostly horizontal drag (the usual way to highlight a line)
            // yields a zero-height rect. Grow it to the height of the text
            // line under the pointer so the highlight is actually visible.
            if selection.h < 2.0 {
                let mut best: Option<(f32, PdfRect)> = None;
                for span in spans {
                    let line =
                        space.from_media(PdfRect::new(span.x, span.y, span.width, span.height));
                    if line.w <= 0.0 || line.h <= 0.0 {
                        continue;
                    }
                    let dy = if selection.y < line.y {
                        line.y - selection.y
                    } else if selection.y > line.bottom() {
                        selection.y - line.bottom()
                    } else {
                        0.0
                    };
                    if best.is_none_or(|(distance, _)| dy < distance) {
                        best = Some((dy, line));
                    }
                }
                if let Some((distance, line)) = best
                    && distance <= line.h
                {
                    selection.y = line.y;
                    selection.h = line.h;
                } else {
                    selection.y -= 6.0;
                    selection.h = 12.0;
                }
                draft.rect = selection;
            }
            let quads: Vec<PdfRect> = spans
                .iter()
                .filter_map(|span| {
                    let span =
                        space.from_media(PdfRect::new(span.x, span.y, span.width, span.height));
                    span.intersection(selection)
                })
                .collect();
            if !quads.is_empty() {
                draft.quads = quads;
            }
        }
        let keep = match draft.kind {
            AnnotationKind::Ink => draft.points.len() >= 2,
            AnnotationKind::Arrow => true,
            _ => draft.rect.w >= 1.0 || draft.rect.h >= 1.0,
        };
        if keep {
            let id = draft.id;
            let mut store = document
                .annotations()
                .lock()
                .expect("annotation store lock");
            if store.get(id).is_some() {
                store.update(draft);
            } else {
                store.add(draft);
            }
            drop(store);
            self.annotation.selected = Some(id);
            self.schedule_annotation_save(cx);
        }
        cx.notify();
        true
    }

    pub fn confirm_annotation_text(
        &mut self,
        _: &ConfirmAnnotationText,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((page, (x, y))) = self.annotation.text_anchor.take() else {
            return;
        };
        window.focus(&self.focus, cx);
        let text = self.annotation_text.read(cx).text().trim().to_string();
        self.annotation_text.update(cx, |field, cx| field.clear(cx));
        if text.is_empty() {
            cx.notify();
            return;
        }
        let Some(document) = self.document.clone() else {
            return;
        };
        let id = document
            .annotations()
            .lock()
            .expect("annotation store lock")
            .next_id();
        let mut annotation = Annotation::new(
            id,
            page,
            AnnotationKind::Text,
            PdfRect::new(x, y, 180.0, 42.0),
        );
        annotation.text = text;
        annotation.color = [0.1, 0.1, 0.1];
        annotation.stroke_width = self.annotation.width;
        document
            .annotations()
            .lock()
            .expect("annotation store lock")
            .add(annotation);
        self.annotation.selected = Some(id);
        self.schedule_annotation_save(cx);
        cx.notify();
    }

    pub fn cancel_annotation(
        &mut self,
        _: &CancelAnnotation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.annotation.text_anchor.take().is_some() {
            self.annotation_text.update(cx, |field, cx| field.clear(cx));
            window.focus(&self.focus, cx);
        } else if self.annotation.draft.take().is_some() {
            self.annotation.drag = None;
        } else {
            self.set_annotation_tool(None, cx);
            return;
        }
        cx.notify();
    }

    pub fn delete_annotation(
        &mut self,
        _: &DeleteAnnotation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.annotation_shortcuts_allowed(window, cx) {
            return;
        }
        let Some(id) = self.annotation.selected.take() else {
            return;
        };
        let Some(document) = self.document.clone() else {
            return;
        };
        if document
            .annotations()
            .lock()
            .expect("annotation store lock")
            .remove(id)
            .is_some()
        {
            self.schedule_annotation_save(cx);
            cx.notify();
        }
    }

    pub fn undo_annotation_action(
        &mut self,
        _: &UndoAnnotation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.annotation_shortcuts_allowed(window, cx) {
            return;
        }
        self.undo_annotation(cx);
    }

    pub fn redo_annotation_action(
        &mut self,
        _: &RedoAnnotation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.annotation_shortcuts_allowed(window, cx) {
            return;
        }
        self.redo_annotation(cx);
    }

    pub fn undo_annotation(&mut self, cx: &mut Context<Self>) {
        let Some(document) = self.document.clone() else {
            return;
        };
        if document
            .annotations()
            .lock()
            .expect("annotation store lock")
            .undo()
        {
            self.sync_annotation_selection();
            self.schedule_annotation_save(cx);
            cx.notify();
        }
    }

    pub fn redo_annotation(&mut self, cx: &mut Context<Self>) {
        let Some(document) = self.document.clone() else {
            return;
        };
        if document
            .annotations()
            .lock()
            .expect("annotation store lock")
            .redo()
        {
            self.sync_annotation_selection();
            self.schedule_annotation_save(cx);
            cx.notify();
        }
    }

    fn sync_annotation_selection(&mut self) {
        let Some(id) = self.annotation.selected else {
            return;
        };
        let exists = self.document.as_ref().is_some_and(|document| {
            document
                .annotations()
                .lock()
                .expect("annotation store lock")
                .get(id)
                .is_some()
        });
        if !exists {
            self.annotation.selected = None;
        }
    }

    fn annotation_shortcuts_allowed(&self, window: &Window, cx: &Context<Self>) -> bool {
        !self.input_focused(window, cx)
            && !self.show_settings
            && (self.annotation.is_active() || self.annotation.selected.is_some())
    }

    pub(crate) fn schedule_annotation_save(&mut self, cx: &mut Context<Self>) {
        self.annotation.autosave_epoch = self.annotation.autosave_epoch.wrapping_add(1);
        let epoch = self.annotation.autosave_epoch;
        let weak = cx.weak_entity();
        let timer = cx.background_executor().timer(Duration::from_millis(900));
        cx.spawn(async move |_, app| {
            timer.await;
            let _ = weak.update(app, |root, cx| {
                if root.annotation.autosave_epoch == epoch {
                    root.autosave_annotations(cx);
                }
            });
        })
        .detach();
    }

    fn autosave_annotations(&mut self, cx: &mut Context<Self>) {
        let Some(document) = self.document.as_ref() else {
            return;
        };
        if !self.annotation.copy
            && (document.is_encrypted() || save::is_signed(document.source_bytes()))
        {
            return;
        }
        if let Err(error) = self.save_to_current_path(cx) {
            self.show_error(error, cx);
        }
    }

    pub(crate) fn save_to_current_path(&mut self, _cx: &mut Context<Self>) -> Result<(), String> {
        let document = self
            .document
            .clone()
            .ok_or_else(|| "No document to save".to_string())?;
        let path = self
            .path
            .clone()
            .ok_or_else(|| "No file path to save to".to_string())?;
        if !self.annotation.copy && document.is_encrypted() {
            return Err("Encrypted document: use Save As".into());
        }
        if !self.annotation.copy && save::is_signed(document.source_bytes()) {
            return Err("Signed document: use Save As".into());
        }
        let bytes = document.save_with_annotations()?;
        save::write_atomic(&path, &bytes)?;
        if let Ok(mut store) = document.annotations().lock() {
            store.mark_clean();
        }
        document.mark_metadata_clean();
        Ok(())
    }

    fn annotation_bytes(&self) -> Result<Vec<u8>, String> {
        self.document
            .as_ref()
            .ok_or_else(|| "No document to save".to_string())?
            .save_with_annotations()
    }

    pub fn save_document(
        &mut self,
        _: &SaveDocument,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.save_to_current_path(cx) {
            Ok(()) => {}
            Err(error) if error.starts_with("Encrypted") || error.starts_with("Signed") => {
                self.save_document_as_dialog(cx)
            }
            Err(error) => self.show_error(error, cx),
        }
    }

    pub fn save_document_as(
        &mut self,
        _: &SaveDocumentAs,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.save_document_as_dialog(cx);
    }

    pub fn request_close(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> bool {
        let dirty = self.document.as_ref().is_some_and(|document| {
            document.metadata_is_dirty()
                || document
                    .annotations()
                    .lock()
                    .map(|store| store.is_dirty())
                    .unwrap_or(false)
        });
        if !dirty {
            return true;
        }
        match self.save_to_current_path(cx) {
            Ok(()) => true,
            Err(error) if error.starts_with("Encrypted") || error.starts_with("Signed") => {
                self.save_document_as_dialog(cx);
                false
            }
            Err(error) => {
                self.show_error(error, cx);
                false
            }
        }
    }

    fn save_document_as_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            self.show_error("No document to save", cx);
            return;
        };
        let directory = path
            .parent()
            .map(|parent| parent.to_path_buf())
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let suggested = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        let receiver = cx.prompt_for_new_path(&directory, suggested.as_deref());
        let weak = cx.weak_entity();
        cx.spawn(async move |_, app| match receiver.await {
            Ok(Ok(Some(destination))) => {
                let _ = weak.update(app, |root, cx| {
                    let result = root
                        .annotation_bytes()
                        .and_then(|bytes| save::write_atomic(&destination, &bytes));
                    match result {
                        Ok(()) => {
                            root.path = Some(destination);
                            root.annotation.copy = true;
                            if let Some(document) = root.document.as_ref() {
                                if let Ok(mut store) = document.annotations().lock() {
                                    store.mark_clean();
                                }
                                document.mark_metadata_clean();
                            }
                            cx.notify();
                        }
                        Err(error) => root.show_error(error, cx),
                    }
                });
            }
            Ok(Ok(None)) => {}
            _ => {
                let _ = weak.update(app, |root, cx| {
                    root.show_error("Could not open the save dialog", cx);
                });
            }
        })
        .detach();
    }

    pub(crate) fn annotation_menu_action(
        &mut self,
        id: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            "annotate" if annotation::ANNOTATIONS_ENABLED => {
                let tool = if self.annotation.is_active() {
                    None
                } else {
                    // Start on Highlight so the first drag does something
                    // visible; Select is still one click away in the toolbar.
                    Some(AnnotationTool::Highlight)
                };
                self.set_annotation_tool(tool, cx);
            }
            "save" => self.save_document(&SaveDocument, window, cx),
            "save-as" => self.save_document_as(&SaveDocumentAs, window, cx),
            _ => {}
        }
    }
}
