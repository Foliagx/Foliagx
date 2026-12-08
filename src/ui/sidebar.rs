use std::sync::{Arc, Mutex};

use gpui::{
    Animation, AnimationExt, AnyElement, App, CursorStyle, InteractiveElement, IntoElement,
    MouseButton, ParentElement, StatefulInteractiveElement, Styled, UniformListScrollHandle,
    WeakEntity, div, ease_out_quint, img, px, uniform_list,
};
use std::time::Duration;
use swiftleaf::pdf::{OutlineItem, PdfDocument};

use crate::theme::Palette;

use super::{
    annotation::{OverlayData, overlay, text_overlay},
    controls::{progress_bar, tooltip_view},
    page_cache::{ImageKey, PageCache, RenderKey, THUMB_PREVIEW_SCALE, to_render_image},
    root::Root,
};

pub const THUMB_SCALE: f32 = 0.25 * 96.0 / 72.0;

/// Sidebar thumbnails layout (Apple Preview rhythm).
/// 12px outer padding, 10px gap between items, hairline frame around each
/// page, muted page number centered underneath with a 4px gap.
const SIDEBAR_PADDING: f32 = 12.0;
const THUMB_GAP_Y: f32 = 10.0;
const THUMB_FRAME_GAP: f32 = 4.0;
const THUMB_MAX_H: f32 = 184.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SidebarTab {
    Outline,
    Thumbnails,
}

#[derive(Clone)]
pub struct SidebarData {
    pub root: WeakEntity<Root>,
    pub document: Option<Arc<PdfDocument>>,
    pub cache: Arc<Mutex<PageCache>>,
    pub palette: Palette,
    /// PDF content filter fraction (0 = original, 1000 = inverted).
    pub filter: u16,
    pub rotation: usize,
    pub active_page: usize,
    pub thumb_scroll: UniformListScrollHandle,
    pub sidebar_width: f32,
    pub animate: bool,
}

pub fn render_sidebar(data: &SidebarData, tab: SidebarTab) -> impl IntoElement {
    let palette = data.palette;
    let root = data.root.clone();
    let outline = data
        .document
        .as_ref()
        .map(|doc| doc.outline_snapshot())
        .unwrap_or_default();

    let body: AnyElement = match tab {
        SidebarTab::Outline => div()
            .id("outline-scroll")
            .flex_1()
            .overflow_scroll()
            .px(px(SIDEBAR_PADDING))
            .py(px(SIDEBAR_PADDING))
            .children(outline_rows(&outline, 0, data))
            .into_any_element(),
        SidebarTab::Thumbnails => {
            let count = data.document.as_ref().map_or(0, |doc| doc.page_count());
            let doc = data.document.clone();
            let cache = data.cache.clone();
            let rotation = data.rotation;
            let filter = data.filter;
            let thumb_palette = data.palette;
            let thumb_root = data.root.clone();
            let active = data.active_page;
            let animate = data.animate;
            let thumb_max_w = data.sidebar_width - 2.0 * SIDEBAR_PADDING;
            uniform_list("thumbnails", count, move |range, _window, cx| {
                range
                    .map(|index| {
                        thumbnail_item(
                            index,
                            active,
                            &doc,
                            &cache,
                            rotation,
                            filter,
                            thumb_palette,
                            &thumb_root,
                            thumb_max_w,
                            animate,
                            cx,
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .track_scroll(&data.thumb_scroll)
            .flex_1()
            .px(px(SIDEBAR_PADDING))
            .pt(px(SIDEBAR_PADDING))
            .into_any_element()
        }
    };

    let body: AnyElement = div()
        .flex_1()
        .min_h(px(0.0))
        .flex()
        .flex_col()
        .child(body)
        .with_animation(
            format!("sidebar-body-{:?}", tab),
            Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
            |el, delta| el.opacity(delta).mt(px((1.0 - delta) * 6.0)),
        )
        .into_any_element();

    let panel = div()
        .w(px(data.sidebar_width))
        .h_full()
        .flex()
        .flex_col()
        .border_r_1()
        .border_color(palette.border)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .h(px(36.0))
                // Aligned with the toolbar's sidebar toggle above: both
                // buttons are 28px wide and inset 12px, so the icons sit on
                // the same vertical axis.
                .px(px(12.0))
                .border_b_1()
                .border_color(palette.border)
                .child(tab_button(
                    "outline",
                    "icons/outline.svg",
                    SidebarTab::Outline,
                    tab,
                    palette,
                    root.clone(),
                ))
                .child(tab_button(
                    "thumbnails",
                    "icons/pages.svg",
                    SidebarTab::Thumbnails,
                    tab,
                    palette,
                    root.clone(),
                )),
        )
        .child(body);
    if palette.is_translucent() {
        panel
    } else {
        panel.bg(palette.panel)
    }
}

fn tab_button(
    id: &'static str,
    icon: &'static str,
    tab: SidebarTab,
    active: SidebarTab,
    palette: Palette,
    root: WeakEntity<Root>,
) -> impl IntoElement {
    let selected = tab == active;
    let color = if selected {
        palette.on_selected
    } else {
        palette.muted
    };
    let tooltip = match tab {
        SidebarTab::Outline => "Outline",
        SidebarTab::Thumbnails => "Thumbnails",
    };
    div()
        .id(format!("sidebar-tab-{id}"))
        .w(px(28.0))
        .h(px(28.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .bg(if selected {
            palette.selected
        } else {
            gpui::rgba(0x00000000)
        })
        .hover(move |style| {
            if selected {
                style.bg(palette.active_overlay)
            } else {
                style.bg(palette.hover_overlay)
            }
        })
        .active(move |style| style.bg(palette.active_overlay))
        .cursor(CursorStyle::PointingHand)
        .tooltip(move |_, cx| tooltip_view(tooltip, palette, cx))
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            let _ = root.update(cx, |root, cx| root.set_sidebar_tab(tab, cx));
        })
        .child(
            gpui::svg()
                .path(icon)
                .w(px(16.0))
                .h(px(16.0))
                .text_color(color),
        )
}

#[allow(clippy::too_many_arguments)]
fn thumbnail_item(
    index: usize,
    active_page: usize,
    document: &Option<Arc<PdfDocument>>,
    cache: &Arc<Mutex<PageCache>>,
    rotation: usize,
    filter: u16,
    palette: Palette,
    root: &WeakEntity<Root>,
    thumb_max_w: f32,
    animate: bool,
    cx: &mut App,
) -> AnyElement {
    let Some(document) = document.as_ref() else {
        return div().into_any_element();
    };

    let key = RenderKey::new(index, THUMB_SCALE);
    let image_key = ImageKey::new(key, rotation, filter);
    let preview_key = RenderKey::new(index, THUMB_PREVIEW_SCALE);
    let preview_image_key = ImageKey::new(preview_key, rotation, filter);
    let mut cache = cache.lock().expect("page cache lock");
    let image = cached_image(&mut cache, key, image_key, rotation, filter);
    let preview = if image.is_none() {
        let cached = cache.thumb_preview(index, rotation, filter);
        cached
            .or_else(|| cached_image(&mut cache, preview_key, preview_image_key, rotation, filter))
    } else {
        None
    };
    let needs_full = image.is_none();
    let needs_preview = needs_full && preview.is_none();
    drop(cache);
    if needs_preview || needs_full {
        let root = root.clone();
        let _ = root.update(cx, |root, cx| {
            if needs_preview {
                root.ensure_rendered(index, preview_key, rotation, filter, false, cx);
            }
            if needs_full {
                root.ensure_rendered(index, key, rotation, filter, false, cx);
            }
        });
    }

    let page = document.page(index);
    let (w, h) = thumbnail_display_size(page.width, page.height, rotation, thumb_max_w);
    let base_w = if rotation.is_multiple_of(2) {
        page.width * THUMB_SCALE
    } else {
        page.height * THUMB_SCALE
    };
    let thumb_scale = if base_w > 0.0 {
        THUMB_SCALE * (w / base_w)
    } else {
        THUMB_SCALE
    };
    let page_annotations: Vec<_> = document
        .annotations()
        .lock()
        .map(|store| store.on_page(index).cloned().collect())
        .unwrap_or_default();
    let annotation_overlay = (!page_annotations.is_empty()).then(|| {
        overlay(OverlayData {
            page: index,
            space: page.space(),
            rotation,
            geometry: page,
            scale: thumb_scale,
            annotations: &page_annotations,
            draft: None,
            selected: None,
            palette,
        })
    });
    let annotation_text = text_overlay(
        index,
        &page_annotations,
        None,
        page.space(),
        rotation,
        page,
        thumb_scale,
    );

    let selected = active_page == index;
    let frame_border = if selected {
        palette.accent
    } else {
        palette.border
    };
    let frame_fill = if selected {
        palette.selection
    } else {
        gpui::rgba(0x00000000)
    };

    let pending = image.is_none();
    let shown = image.or(preview);
    let page_frame = div()
        .w(px(w))
        .h(px(h))
        .relative()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .bg(frame_fill)
        .border_1()
        .border_color(frame_border)
        .child(if let Some(image) = shown {
            img(image).w_full().h_full().into_any_element()
        } else {
            div()
                .text_xs()
                .text_color(palette.muted)
                .child(format!("Page {}", index + 1))
                .into_any_element()
        })
        .children(annotation_overlay)
        .children(annotation_text)
        .children(
            pending.then(|| progress_bar(("thumb-progress", index as u64), w, palette, animate)),
        );

    let label = format!("{}", index + 1);
    let click_root = root.clone();
    div()
        .id(("thumbnail", index))
        .w_full()
        .pb(px(THUMB_GAP_Y))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .cursor(CursorStyle::PointingHand)
        .hover(move |style| style.bg(palette.hover_overlay))
        .active(move |style| style.bg(palette.active_overlay))
        .on_click(move |_, window, cx| {
            let _ = click_root.update(cx, |root, cx| root.go_to_page(index, window, cx));
        })
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(THUMB_FRAME_GAP))
                .child(page_frame)
                .child(
                    div()
                        .text_xs()
                        .font_features(super::root::tabular())
                        .text_color(palette.muted)
                        .child(label),
                ),
        )
        .into_any_element()
}

fn cached_image(
    cache: &mut PageCache,
    key: RenderKey,
    image_key: ImageKey,
    rotation: usize,
    filter: u16,
) -> Option<Arc<gpui::RenderImage>> {
    if let Some(image) = cache.image(image_key) {
        return Some(image);
    }
    let raw = cache.raw(key)?;
    let image = to_render_image(&raw, rotation, filter);
    cache.insert_image(image_key, image.clone());
    Some(image)
}

/// Display size (px) of a page thumbnail at `THUMB_SCALE`, fitted inside the
/// sidebar thumbnail box (`thumb_max_w` x `THUMB_MAX_H`), honoring rotation.
fn thumbnail_display_size(
    page_width: f32,
    page_height: f32,
    rotation: usize,
    thumb_max_w: f32,
) -> (f32, f32) {
    let (w, h) = if rotation.is_multiple_of(2) {
        (page_width * THUMB_SCALE, page_height * THUMB_SCALE)
    } else {
        (page_height * THUMB_SCALE, page_width * THUMB_SCALE)
    };
    let fit = (thumb_max_w / w).min(THUMB_MAX_H / h).min(1.0);
    (w * fit, h * fit)
}

fn outline_rows(items: &[OutlineItem], depth: usize, data: &SidebarData) -> Vec<AnyElement> {
    let mut rows = Vec::new();
    for item in items {
        let root = data.root.clone();
        let page = item.page;
        let active = data.active_page == page;
        let row = div()
            .id(format!("outline-{page}-{}", item.title))
            .w_full()
            .px(px(10.0 + 16.0 * depth as f32))
            .py(px(8.0))
            .rounded(px(6.0))
            .text_sm()
            .truncate()
            .bg(if active {
                data.palette.selection
            } else {
                gpui::rgba(0x00000000)
            })
            .text_color(data.palette.text)
            .hover(move |style| {
                if active {
                    style.bg(data.palette.highlight)
                } else {
                    style.bg(data.palette.hover_overlay)
                }
            })
            .active(move |style| style.bg(data.palette.active_overlay))
            .cursor(CursorStyle::PointingHand)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                let _ = root.update(cx, |root, cx| root.go_to_page(page, window, cx));
            })
            .child(item.title.clone())
            .into_any_element();
        rows.push(row);
        rows.extend(outline_rows(&item.children, depth + 1, data));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT_THUMB_MAX_W: f32 = 200.0 - 2.0 * SIDEBAR_PADDING;

    // US Letter portrait (612 x 792 pt) at THUMB_SCALE fills the height cap.
    #[test]
    fn thumbnail_portrait_fills_height_cap() {
        let (w, h) = thumbnail_display_size(612.0, 792.0, 0, DEFAULT_THUMB_MAX_W);
        let expected_w = 612.0 * THUMB_SCALE * (THUMB_MAX_H / (792.0 * THUMB_SCALE));
        assert!((w - expected_w).abs() < 0.01, "width {w}");
        assert!((h - THUMB_MAX_H).abs() < 0.001, "height {h}");
        assert!(w <= DEFAULT_THUMB_MAX_W && h <= THUMB_MAX_H);
    }

    // Landscape pages rotate into portrait bounds and never exceed the box.
    #[test]
    fn thumbnail_rotated_landscape_fits_box() {
        let (w, h) = thumbnail_display_size(792.0, 612.0, 1, DEFAULT_THUMB_MAX_W);
        assert!(w <= DEFAULT_THUMB_MAX_W && h <= THUMB_MAX_H, "{w} x {h}");
        assert!(h > w, "rotated landscape should be portrait: {w} x {h}");
    }

    // The 90-degree rotations preserve the page aspect ratio.
    #[test]
    fn thumbnail_rotation_swaps_dimensions() {
        let (w0, h0) = thumbnail_display_size(800.0, 600.0, 0, DEFAULT_THUMB_MAX_W);
        let (w1, h1) = thumbnail_display_size(800.0, 600.0, 1, DEFAULT_THUMB_MAX_W);
        assert!(
            w0 <= DEFAULT_THUMB_MAX_W
                && h0 <= THUMB_MAX_H
                && w1 <= DEFAULT_THUMB_MAX_W
                && h1 <= THUMB_MAX_H
        );
        assert!(
            (h1 / w1 - w0 / h0).abs() < 0.01,
            "rotated aspect should match: {w1}/{h1} vs {w0}/{h0}"
        );
    }
}
