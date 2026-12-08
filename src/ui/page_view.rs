use std::{collections::HashMap, sync::{Arc, Mutex}};

use gpui::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, SharedString, Styled,
    WeakEntity, Window, div, img, px,
};
use swiftleaf::pdf::annotations::{Annotation, PdfRect};
use swiftleaf::pdf::{PdfDocument, SearchHit};

use crate::theme::Palette;

use super::{
    annotation::{OverlayData, overlay, screen_rect, text_overlay},
    page_cache::{ImageKey, PageCache, PREVIEW_SCALE, RenderKey, to_render_image},
    root::Root,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct SelectionRect {
    pub start: gpui::Point<gpui::Pixels>,
    pub end: gpui::Point<gpui::Pixels>,
}

/// How far from the focused page a still-unrendered page may sit and still
/// get a render kicked off when it becomes visible (e.g. after a page jump).
const RENDER_RADIUS: usize = 12;

#[derive(Clone)]
pub struct PageViewData {
    pub root: WeakEntity<Root>,
    pub document: Option<Arc<PdfDocument>>,
    pub cache: Arc<Mutex<PageCache>>,
    pub scale: f32,
    pub rotation: usize,
    /// PDF content filter fraction (0 = original, 1000 = inverted).
    pub filter: u16,
    pub palette: Palette,
    pub item_height: f32,
    pub hits: Vec<SearchHit>,
    pub active_hit: Option<(usize, usize)>,
    pub show_label: bool,
    pub current_page: usize,
    pub annotations: Vec<Annotation>,
    pub annotation_draft: Option<Annotation>,
    pub annotation_selected: Option<u64>,
    /// Text selection highlight rects in CropBox space, keyed by page.
    pub selection_spans: HashMap<usize, Vec<PdfRect>>,
}

impl PageViewData {
    pub fn page_size(&self, index: usize) -> (f32, f32) {
        let Some(document) = self.document.as_ref() else {
            return (0.0, 0.0);
        };
        let page = document.page(index);
        if self.rotation.is_multiple_of(2) {
            (page.width * self.scale, page.height * self.scale)
        } else {
            (page.height * self.scale, page.width * self.scale)
        }
    }
}

pub fn render_page_item(
    index: usize,
    data: &PageViewData,
    _window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Some(document) = data.document.as_ref() else {
        return div().h(px(data.item_height)).w_full().into_any_element();
    };

    let key = RenderKey::new(index, data.scale);
    let image_key = ImageKey::new(key, data.rotation, data.filter);
    let preview_key = RenderKey::new(index, PREVIEW_SCALE);
    let preview_image_key = ImageKey::new(preview_key, data.rotation, data.filter);
    let mut cache = data.cache.lock().expect("page cache lock");
    let mut preview = false;
    let image = if let Some(image) = cache.image(image_key) {
        Some(image)
    } else if let Some(raw) = cache.raw(key) {
        let image = to_render_image(&raw, data.rotation, data.filter);
        cache.insert_image(image_key, image.clone());
        Some(image)
    } else if let Some(raw) = cache.raw(preview_key) {
        // The full render is not ready, but a fast low-res render already
        // landed: convert it on the spot so scrolling shows content instead
        // of an empty placeholder.
        let image = to_render_image(&raw, data.rotation, data.filter);
        cache.insert_image(preview_image_key, image.clone());
        preview = true;
        Some(image)
    } else if let Some(image) = cache.preview(index, data.rotation, data.filter) {
        preview = true;
        Some(image)
    } else {
        None
    };
    let display_size = cache.display_size(key, data.rotation);
    drop(cache);

    if (image.is_none() || preview) && data.current_page.abs_diff(index) <= RENDER_RADIUS {
        let root = data.root.clone();
        let full_pending = image.is_some() && !preview;
        let _ = root.update(cx, |root, cx| {
            if !full_pending {
                // Queue the cheap low-res render first: it lands within a
                // frame of the page scrolling into view. The full render
                // follows in the background and replaces it when done.
                root.ensure_rendered(index, preview_key, data.rotation, data.filter, false, cx);
            }
            root.ensure_rendered(index, key, data.rotation, data.filter, true, cx);
        });
    }

    let (page_width, page_height) = data.page_size(index);
    let (width, height) = if display_size.0 > 1.0 && display_size.1 > 1.0 {
        display_size
    } else {
        (page_width, page_height)
    };
    let (width, height) = if width > 1.0 && height > 1.0 {
        (width, height)
    } else {
        (240.0, 320.0)
    };

    let mut page = div()
        .relative()
        .w(px(width))
        .h(px(height))
        .bg(data.palette.background);
    if let Some(image) = image {
        page = page.child(img(image).w_full().h_full());
    } else {
        page = page.child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size_full()
                .text_sm()
                .text_color(data.palette.muted)
                .child(format!("Page {}", index + 1)),
        );
    }

    let page_geometry = document.page(index);
    let hits: Vec<(usize, (f32, f32, f32, f32))> = data
        .hits
        .iter()
        .enumerate()
        .filter(|(_, hit)| hit.page == index)
        .flat_map(|(hit_index, hit)| {
            hit.rects
                .iter()
                .map(move |rect| (hit_index, rotated_rect(rect, page_geometry, data.rotation)))
        })
        .collect();
    for (hit_index, (x, y, w, h)) in hits {
        let active = data.active_hit == Some((index, hit_index));
        page = page.child(
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .h(px(h))
                .bg(if active {
                    data.palette.accent
                } else {
                    data.palette.highlight
                })
                .border_1()
                .border_color(if active {
                    data.palette.accent
                } else {
                    data.palette.highlight
                }),
        );
    }

    // Text selection highlight: CropBox rects mapped through the same
    // pipeline as annotation overlays (intrinsic rotation + user rotation
    // + render scale), so highlights track the drawn page exactly.
    let page_space = page_geometry.space();
    if let Some(rects) = data.selection_spans.get(&index) {
        for rect in rects {
            let screen = screen_rect(*rect, page_space, data.rotation, page_geometry, data.scale);
            page = page.child(
                div()
                    .absolute()
                    .left(px(screen.x))
                    .top(px(screen.y))
                    .w(px(screen.w))
                    .h(px(screen.h))
                    .bg(data.palette.selection),
            );
        }
    }

    let label = SharedString::from(format!("{}", index + 1));
    let has_annotations = data
        .annotations
        .iter()
        .any(|annotation| annotation.page == index)
        || data
            .annotation_draft
            .as_ref()
            .is_some_and(|annotation| annotation.page == index);
    if has_annotations || data.annotation_selected.is_some() {
        page = page.child(overlay(OverlayData {
            page: index,
            space: document.page(index).space(),
            rotation: data.rotation,
            geometry: document.page(index),
            scale: data.scale,
            annotations: &data.annotations,
            draft: data.annotation_draft.as_ref(),
            selected: data.annotation_selected,
            palette: data.palette,
        }));
        for text in text_overlay(
            index,
            &data.annotations,
            data.annotation_draft.as_ref(),
            document.page(index).space(),
            data.rotation,
            document.page(index),
            data.scale,
        ) {
            page = page.child(text);
        }
    }
    let mut item = div()
        .id(("page", index))
        .w_full()
        .h(px(data.item_height))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(page);
    if data.show_label {
        item = item.child(div().text_xs().text_color(data.palette.muted).child(label));
    }
    item.into_any_element()
}

pub fn rotated_rect(
    rect: &(f32, f32, f32, f32),
    page: &swiftleaf::pdf::PageGeometry,
    rotation: usize,
) -> (f32, f32, f32, f32) {
    let (x, y, w, h) = *rect;
    match rotation % 4 {
        1 => (y, page.width - x - w, h, w),
        2 => (page.width - x - w, page.height - y - h, w, h),
        3 => (page.height - y - h, x, h, w),
        _ => (x, y, w, h),
    }
}
