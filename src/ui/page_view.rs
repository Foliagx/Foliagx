use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use gpui::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, SharedString, Styled,
    WeakEntity, Window, div, img, px,
};
use foliagx::pdf::annotations::{Annotation, PdfRect};
use foliagx::pdf::{PdfDocument, SearchHit};

use crate::theme::Palette;

use super::{
    annotation::{OverlayData, overlay, screen_rect, text_overlay},
    page_cache::{ImageKey, PREVIEW_SCALE, PageCache, RenderKey, to_render_image},
    root::Root,
};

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
    /// Fallback font family identity, part of every render key.
    pub font: u16,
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

    let key = RenderKey::new(index, data.scale).with_font(data.font);
    let image_key = ImageKey::new(key, data.rotation, data.filter);
    let preview_key = RenderKey::new(index, PREVIEW_SCALE).with_font(data.font);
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
    } else if let Some(image) = cache.preview(index, data.rotation, data.filter, data.font) {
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
    let page_space = page_geometry.space();
    // Search hits arrive as top-left MediaBox rects. Route them through the
    // same MediaBox -> CropBox -> intrinsic rotation -> user rotation ->
    // render scale pipeline as text selection, so they stay glued to the
    // words at any zoom, crop or rotation.
    let hits: Vec<(usize, PdfRect)> = data
        .hits
        .iter()
        .enumerate()
        .filter(|(_, hit)| hit.page == index)
        .flat_map(|(hit_index, hit)| {
            hit.rects.iter().map(move |rect| {
                let media = PdfRect::new(rect.0, rect.1, rect.2, rect.3);
                let screen = screen_rect(
                    page_space.from_media(media),
                    page_space,
                    data.rotation,
                    page_geometry,
                    data.scale,
                );
                (hit_index, screen)
            })
        })
        .collect();
    for (hit_index, rect) in hits {
        let active = data.active_hit == Some((index, hit_index));
        page = page.child(
            div()
                .absolute()
                .left(px(rect.x))
                .top(px(rect.y))
                .w(px(rect.w))
                .h(px(rect.h))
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
    if super::annotation::ANNOTATIONS_ENABLED
        && (has_annotations || data.annotation_selected.is_some())
    {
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

#[cfg(test)]
mod tests {
    use super::*;
    use foliagx::pdf::PageGeometry;

    fn geometry(rotate: u16) -> PageGeometry {
        let media = PdfRect::new(0.0, 0.0, 600.0, 800.0);
        let crop = PdfRect::new(20.0, 40.0, 560.0, 720.0);
        PageGeometry {
            index: 0,
            width: crop.w,
            height: crop.h,
            media,
            crop,
            rotate,
        }
    }

    fn hit_screen_rect(rect: PdfRect, page: &PageGeometry, rotation: usize, scale: f32) -> PdfRect {
        let space = page.space();
        screen_rect(space.from_media(rect), space, rotation, page, scale)
    }

    #[test]
    fn search_hits_scale_with_the_render_scale() {
        let page = geometry(0);
        let rect = PdfRect::new(60.0, 100.0, 100.0, 16.0);
        let screen = hit_screen_rect(rect, &page, 0, 2.0);
        // CropBox origin (20, 40) is removed before scaling.
        assert_eq!(screen, PdfRect::new(80.0, 120.0, 200.0, 32.0));
    }

    #[test]
    fn search_hits_follow_intrinsic_rotation() {
        let page = geometry(90);
        let rect = PdfRect::new(60.0, 100.0, 100.0, 16.0);
        let screen = hit_screen_rect(rect, &page, 0, 1.0);
        assert_eq!(screen, PdfRect::new(644.0, 40.0, 16.0, 100.0));
    }
}
