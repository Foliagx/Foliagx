use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use gpui::{
    Animation, AnimationExt, AnyElement, App, Context, CursorStyle, InteractiveElement,
    IntoElement, MouseButton, ParentElement, StatefulInteractiveElement, Styled,
    UniformListScrollHandle, WeakEntity, canvas, div, ease_out_quint, img, point, px, uniform_list,
};
use std::time::Duration;
use foliagx::pdf::{OutlineItem, PdfDocument};

use crate::settings::{MAX_THUMBNAIL_WIDTH, MIN_THUMBNAIL_WIDTH};
use crate::theme::Palette;

use super::{
    annotation::{OverlayData, overlay, text_overlay},
    controls::{progress_bar, tooltip_view},
    page_cache::{ImageKey, PageCache, RenderKey, THUMB_PREVIEW_SCALE, to_render_image},
    progress::TrackBounds,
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
/// Thumbnail scrollbar geometry (mirrors the main progress scrollbar).
const THUMB_ZONE_WIDTH: f32 = 10.0;
const THUMB_TRACK_THIN: f32 = 4.0;
const THUMB_TRACK_WIDE: f32 = 8.0;
const THUMB_MIN_LEN: f32 = 24.0;
/// Approximate rendered height of the muted page-number label.
const THUMB_LABEL_H: f32 = 16.0;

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
    /// Fallback font family identity, part of every render key.
    pub font: u16,
    pub rotation: usize,
    pub active_page: usize,
    pub thumb_scroll: UniformListScrollHandle,
    pub sidebar_width: f32,
    pub animate: bool,
    pub thumb_track_bounds: TrackBounds,
    pub thumb_scrollbar_active: bool,
    /// Collapsed outline rows, keyed by stable path (`"0-2-1"`).
    pub collapsed: HashSet<String>,
    /// Key of the outline row matching the active page (or nearest before it).
    pub current_key: Option<String>,
}

pub fn render_sidebar(data: &SidebarData, tab: SidebarTab) -> impl IntoElement {
    let palette = data.palette;
    let root = data.root.clone();
    let outline = data
        .document
        .as_ref()
        .map(|doc| doc.outline_snapshot())
        .unwrap_or_default();
    let has_outline = !outline.is_empty();

    let body: AnyElement = match tab {
        SidebarTab::Outline => div()
            .id("outline-scroll")
            .flex_1()
            .overflow_scroll()
            .px(px(SIDEBAR_PADDING))
            .py(px(SIDEBAR_PADDING))
            .children(outline_rows(&outline, 0, "", data))
            .into_any_element(),
        SidebarTab::Thumbnails => {
            let count = data.document.as_ref().map_or(0, |doc| doc.page_count());
            let doc = data.document.clone();
            let cache = data.cache.clone();
            let rotation = data.rotation;
            let filter = data.filter;
            let font = data.font;
            let thumb_palette = data.palette;
            let thumb_root = data.root.clone();
            let active = data.active_page;
            let animate = data.animate;
            let thumb_max_w = data.sidebar_width - 2.0 * SIDEBAR_PADDING;
            let list = uniform_list("thumbnails", count, move |range, _window, cx| {
                range
                    .map(|index| {
                        thumbnail_item(
                            index,
                            active,
                            &doc,
                            &cache,
                            rotation,
                            filter,
                            font,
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
            .pt(px(SIDEBAR_PADDING));

            // Self-drawn scrollbar on the right edge, mirroring the main
            // reading-progress scrollbar (gpui paints none by itself).
            let list: AnyElement = if count > 0 {
                let scroll = data.thumb_scroll.0.borrow();
                let viewport_h = scroll.base_handle.bounds().size.height.as_f32();
                let offset_y = scroll.base_handle.offset().y.as_f32();
                drop(scroll);
                let (progress, thumb_len) = data
                    .document
                    .as_ref()
                    .filter(|document| document.page_count() > 0)
                    .map(|document| {
                        let page = document.page(0);
                        let item_h =
                            thumbnail_display_size(page.width, page.height, rotation, thumb_max_w)
                                .1
                                + 2.0
                                + THUMB_FRAME_GAP
                                + THUMB_LABEL_H
                                + THUMB_GAP_Y;
                        thumb_scrollbar_metrics(viewport_h, offset_y, count, item_h)
                    })
                    .unwrap_or((0.0, THUMB_MIN_LEN));
                let thumb_top = (progress * (viewport_h - thumb_len).max(0.0)).max(0.0);
                let wheel_root = data.root.clone();
                let zone = thumbnail_scrollbar(
                    data.root.clone(),
                    data.thumb_track_bounds.clone(),
                    data.thumb_scrollbar_active,
                    palette,
                    thumb_top,
                    thumb_len,
                );
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .on_scroll_wheel(move |_, _, cx| {
                        let _ = wheel_root.update(cx, |_, cx| cx.notify());
                    })
                    .child(list)
                    .child(zone)
                    .into_any_element()
            } else {
                list.into_any_element()
            };
            list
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

    let resize_root = data.root.clone();
    let resize = div()
        .id("sidebar-resize")
        .absolute()
        .top(px(0.0))
        .right(px(0.0))
        .bottom(px(0.0))
        .w(px(5.0))
        .occlude()
        .cursor(CursorStyle::ResizeLeftRight)
        .hover(move |style| style.bg(palette.hover_overlay))
        .on_mouse_down(MouseButton::Left, move |event, _, cx| {
            let _ = resize_root.update(cx, |root, cx| {
                root.begin_thumbnail_width_drag(event.position.x.as_f32(), cx);
            });
        });

    let panel = div()
        .relative()
        .w(px(data.sidebar_width))
        .h_full()
        .flex()
        .flex_col()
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
                .child(tab_button(
                    "outline",
                    "icons/outline.svg",
                    SidebarTab::Outline,
                    tab,
                    has_outline,
                    palette,
                    root.clone(),
                ))
                .child(tab_button(
                    "thumbnails",
                    "icons/pages.svg",
                    SidebarTab::Thumbnails,
                    tab,
                    true,
                    palette,
                    root.clone(),
                )),
        )
        .child(body)
        .child(resize);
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
    enabled: bool,
    palette: Palette,
    root: WeakEntity<Root>,
) -> impl IntoElement {
    let selected = tab == active;
    let color = if selected {
        palette.accent
    } else {
        palette.muted
    };
    let tooltip = match tab {
        SidebarTab::Outline if !enabled => "No outline",
        SidebarTab::Outline => "Outline",
        SidebarTab::Thumbnails => "Thumbnails",
    };
    let mut button = div()
        .id(format!("sidebar-tab-{id}"))
        .w(px(28.0))
        .h(px(28.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .bg(if selected {
            palette.selection
        } else {
            gpui::rgba(0x00000000)
        })
        .opacity(if enabled { 1.0 } else { 0.45 })
        .tooltip(move |_, cx| tooltip_view(tooltip, palette, cx));
    if enabled {
        button = button
            .hover(move |style| {
                if selected {
                    style.bg(palette.active_overlay)
                } else {
                    style.bg(palette.hover_overlay)
                }
            })
            .active(move |style| style.bg(palette.active_overlay))
            .cursor(CursorStyle::PointingHand)
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                let _ = root.update(cx, |root, cx| root.set_sidebar_tab(tab, cx));
            });
    }
    button.child(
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
    font: u16,
    palette: Palette,
    root: &WeakEntity<Root>,
    thumb_max_w: f32,
    animate: bool,
    cx: &mut App,
) -> AnyElement {
    let Some(document) = document.as_ref() else {
        return div().into_any_element();
    };

    let key = RenderKey::new(index, THUMB_SCALE).with_font(font);
    let image_key = ImageKey::new(key, rotation, filter);
    let preview_key = RenderKey::new(index, THUMB_PREVIEW_SCALE).with_font(font);
    let preview_image_key = ImageKey::new(preview_key, rotation, filter);
    let mut cache = cache.lock().expect("page cache lock");
    let image = cached_image(&mut cache, key, image_key, rotation, filter);
    let preview = if image.is_none() {
        let cached = cache.thumb_preview(index, rotation, filter, font);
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

/// Returns `(progress 0..1, thumb length px)` for the thumbnail scrollbar.
fn thumb_scrollbar_metrics(
    viewport_h: f32,
    offset_y: f32,
    count: usize,
    item_h: f32,
) -> (f32, f32) {
    if viewport_h <= 0.0 || count == 0 || item_h <= 0.0 {
        return (0.0, THUMB_MIN_LEN);
    }
    let total = item_h * count as f32;
    let max_scroll = (total - viewport_h).max(0.0);
    let progress = if max_scroll > 0.0 {
        ((-offset_y) / max_scroll).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let visible_frac = (viewport_h / total).clamp(0.05, 1.0);
    let thumb_len = (visible_frac * viewport_h).clamp(THUMB_MIN_LEN, viewport_h.max(THUMB_MIN_LEN));
    (progress, thumb_len)
}

fn thumbnail_scrollbar(
    root: WeakEntity<Root>,
    track_bounds: TrackBounds,
    active: bool,
    palette: Palette,
    thumb_top: f32,
    thumb_len: f32,
) -> AnyElement {
    let track_width = if active {
        THUMB_TRACK_WIDE
    } else {
        THUMB_TRACK_THIN
    };
    let track_right = px((THUMB_ZONE_WIDTH - track_width) / 2.0);
    let capture = canvas(
        {
            let cell = track_bounds;
            move |bounds, _, _| {
                *cell.borrow_mut() = Some(bounds);
                bounds
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full();
    div()
        .id("thumb-scrollbar-zone")
        .absolute()
        .top_0()
        .right_0()
        .h_full()
        .w(px(THUMB_ZONE_WIDTH))
        .cursor(CursorStyle::PointingHand)
        .block_mouse_except_scroll()
        .on_mouse_down(MouseButton::Left, {
            let root = root.clone();
            move |event, _, cx| {
                let _ = root.update(cx, |root, cx| {
                    root.thumb_scrollbar_mouse_down(event.position.y.as_f32(), cx)
                });
            }
        })
        .on_mouse_move({
            let root = root.clone();
            move |event, _, cx| {
                let _ = root.update(cx, |root, cx| {
                    root.thumb_scrollbar_hover_move(event.position.y.as_f32(), cx)
                });
            }
        })
        .on_mouse_up(MouseButton::Left, {
            let root = root.clone();
            move |_, _, cx| {
                let _ = root.update(cx, |root, cx| root.thumb_scrollbar_mouse_up(cx));
            }
        })
        .on_hover({
            let root = root.clone();
            move |hovered, _, cx| {
                let _ = root.update(cx, |root, cx| root.thumb_hover_end(hovered, cx));
            }
        })
        .child(capture)
        .child(
            div()
                .absolute()
                .top_0()
                .right(track_right)
                .w(px(track_width))
                .h_full()
                .rounded(px(track_width / 2.0))
                .bg(palette.border),
        )
        .child(
            div()
                .absolute()
                .right(track_right)
                .top(px(thumb_top))
                .w(px(track_width))
                .h(px(thumb_len))
                .rounded(px(track_width / 2.0))
                .bg(palette.accent),
        )
        .into_any_element()
}

impl Root {
    /// `(progress, max_scroll)` for the thumbnail scrollbar, mirroring the
    /// main scrollbar's metrics. Uses the measured first item height, which
    /// is how uniform_list lays out the whole list.
    fn thumb_metrics(&self) -> Option<(f32, f32)> {
        let document = self.document.as_ref()?;
        let count = document.page_count();
        if count == 0 {
            return None;
        }
        let handle = self.thumb_scroll.0.borrow().base_handle.clone();
        let viewport_h = handle.bounds().size.height.as_f32();
        if viewport_h <= 0.0 {
            return None;
        }

        let page = document.page(0);
        let thumb_max_w = self.settings.thumbnail_width() - 2.0 * SIDEBAR_PADDING;
        let item_h = thumbnail_display_size(page.width, page.height, self.rotation, thumb_max_w).1
            + 2.0
            + THUMB_FRAME_GAP
            + THUMB_LABEL_H
            + THUMB_GAP_Y;
        let total = item_h * count as f32;
        let max_scroll = (total - viewport_h).max(0.0);
        Some((viewport_h, max_scroll))
    }

    fn thumb_ratio_at(&self, y: f32) -> f32 {
        let bounds = self.thumb_track_bounds.borrow();
        let Some(bounds) = *bounds else {
            return 0.0;
        };
        let track_h = bounds.size.height.as_f32();
        if track_h <= 0.0 {
            return 0.0;
        }
        ((y - bounds.origin.y.as_f32()) / track_h).clamp(0.0, 1.0)
    }

    pub(crate) fn thumb_scrollbar_apply(&mut self, ratio: f32, cx: &mut Context<Self>) {
        let Some((_, max_scroll)) = self.thumb_metrics() else {
            return;
        };
        let scroll_top = ratio * max_scroll;
        self.thumb_scroll
            .0
            .borrow()
            .base_handle
            .set_offset(point(px(0.0), px(-scroll_top)));
        cx.notify();
    }

    pub(crate) fn thumb_scrollbar_mouse_down(&mut self, y: f32, cx: &mut Context<Self>) {
        if self.thumb_metrics().is_none() {
            return;
        }
        let ratio = self.thumb_ratio_at(y);
        self.thumb_scrollbar_drag = true;
        self.thumb_scrollbar_hover = Some(ratio);
        self.thumb_scrollbar_apply(ratio, cx);
    }

    pub(crate) fn thumb_scrollbar_hover_move(&mut self, y: f32, cx: &mut Context<Self>) {
        let ratio = self.thumb_ratio_at(y);
        if self.thumb_scrollbar_drag {
            self.thumb_scrollbar_apply(ratio, cx);
        }
        if self.thumb_scrollbar_hover != Some(ratio) {
            self.thumb_scrollbar_hover = Some(ratio);
            cx.notify();
        }
    }

    pub(crate) fn thumb_scrollbar_mouse_up(&mut self, cx: &mut Context<Self>) {
        self.thumb_drag_end(cx);
    }

    pub(crate) fn thumb_drag_end(&mut self, cx: &mut Context<Self>) {
        if self.thumb_scrollbar_drag {
            self.thumb_scrollbar_drag = false;
            cx.notify();
        }
    }

    pub(crate) fn thumb_hover_end(&mut self, hovered: &bool, cx: &mut Context<Self>) {
        if !*hovered && !self.thumb_scrollbar_drag && self.thumb_scrollbar_hover.take().is_some() {
            cx.notify();
        }
    }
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

/// Stable key for an outline row: the chain of child indices from the root.
pub fn outline_key(parent: &str, index: usize) -> String {
    if parent.is_empty() {
        index.to_string()
    } else {
        format!("{parent}-{index}")
    }
}

/// Key of the row to mark as current: an exact page match if present,
/// otherwise the last top-level row whose page is at or before `page`.
pub fn current_outline_key(items: &[OutlineItem], page: usize) -> Option<String> {
    fn walk(
        items: &[OutlineItem],
        page: usize,
        parent: &str,
        fallback: &mut Option<(String, usize)>,
    ) -> Option<String> {
        for (index, item) in items.iter().enumerate() {
            let key = outline_key(parent, index);
            if item.page == page {
                return Some(key);
            }
            if item.page <= page {
                let replace = parent.is_empty()
                    && fallback.as_ref().is_none_or(|(_, best)| item.page > *best);
                if replace {
                    *fallback = Some((key.clone(), item.page));
                }
            }
            if let Some(found) = walk(&item.children, page, &key, fallback) {
                return Some(found);
            }
        }
        None
    }
    let mut fallback = None;
    if let Some(exact) = walk(items, page, "", &mut fallback) {
        return Some(exact);
    }
    fallback.map(|(key, _)| key)
}

fn outline_rows(
    items: &[OutlineItem],
    depth: usize,
    parent_key: &str,
    data: &SidebarData,
) -> Vec<AnyElement> {
    let mut rows = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let key = outline_key(parent_key, index);
        let has_children = !item.children.is_empty();
        let collapsed = data.collapsed.contains(&key);
        let current = data.current_key.as_deref() == Some(key.as_str());
        let root = data.root.clone();
        let indent = 10.0 + 14.0 * depth as f32;

        let mut row = div()
            .id(format!("outline-{key}"))
            .w_full()
            .h(px(28.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .pl(px(indent))
            .pr(px(6.0))
            .rounded(px(6.0))
            .text_sm()
            .cursor(CursorStyle::PointingHand)
            .bg(if current {
                data.palette.selection
            } else {
                gpui::rgba(0x00000000)
            })
            .hover(move |style| {
                if current {
                    style.bg(data.palette.highlight)
                } else {
                    style.bg(data.palette.hover_overlay)
                }
            });

        if has_children {
            let toggle_root = root.clone();
            let toggle_key = key.clone();
            row = row.child(
                div()
                    .id(format!("outline-toggle-{key}"))
                    .w(px(16.0))
                    .h(px(16.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |style| style.bg(data.palette.hover_overlay))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        let _ = toggle_root.update(cx, |root, cx| {
                            root.toggle_outline_collapsed(toggle_key.clone(), cx)
                        });
                    })
                    .child(
                        gpui::svg()
                            .path(if collapsed {
                                "icons/chevron-right.svg"
                            } else {
                                "icons/chevron-down.svg"
                            })
                            .w(px(12.0))
                            .h(px(12.0))
                            .text_color(data.palette.muted),
                    ),
            );
        } else {
            row = row.child(div().w(px(16.0)).flex_none());
        }

        let mut title = div().flex_1().min_w_0().truncate();
        if item.italic {
            title.text_style().font_style = Some(gpui::FontStyle::Italic);
        }
        if item.bold {
            title = title.font_weight(gpui::FontWeight::MEDIUM);
        }
        let title_root = root.clone();
        let title_url = item.url.clone();
        let title_page = item.page;
        let title = title.child(item.title.clone()).on_mouse_down(
            MouseButton::Left,
            move |_, window, cx| {
                let _ = title_root.update(cx, |root, cx| {
                    if let Some(url) = title_url.clone() {
                        root.open_url(&url, cx);
                    } else {
                        root.go_to_page(title_page, window, cx);
                    }
                });
            },
        );
        row = row.child(title);

        if item.url.is_some() {
            row = row.child(
                gpui::svg()
                    .path("icons/link.svg")
                    .w(px(13.0))
                    .h(px(13.0))
                    .text_color(data.palette.muted),
            );
        }

        rows.push(row.into_any_element());
        if has_children && !collapsed {
            rows.extend(outline_rows(&item.children, depth + 1, &key, data));
        }
    }
    rows
}

impl Root {
    pub(crate) fn begin_thumbnail_width_drag(&mut self, x: f32, cx: &mut Context<Self>) {
        self.thumbnail_width_drag = Some((x, self.settings.thumbnail_width()));
        cx.notify();
    }

    pub(crate) fn thumbnail_width_drag_move(&mut self, x: gpui::Pixels, cx: &mut Context<Self>) {
        let Some((start_x, start_width)) = self.thumbnail_width_drag else {
            return;
        };
        let next =
            (start_width + (x.as_f32() - start_x)).clamp(MIN_THUMBNAIL_WIDTH, MAX_THUMBNAIL_WIDTH);
        self.set_thumbnail_width(next, cx);
    }

    pub(crate) fn thumbnail_width_drag_end(&mut self, cx: &mut Context<Self>) {
        if self.thumbnail_width_drag.take().is_some() {
            self.save_settings();
            cx.notify();
        }
    }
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

    fn outline_item(title: &str, page: usize, children: Vec<OutlineItem>) -> OutlineItem {
        OutlineItem {
            title: title.to_string(),
            page,
            url: None,
            bold: false,
            italic: false,
            children,
        }
    }

    #[test]
    fn outline_keys_are_stable_paths() {
        assert_eq!(outline_key("", 0), "0");
        assert_eq!(outline_key("0", 2), "0-2");
        assert_eq!(outline_key("0-2", 1), "0-2-1");
    }

    #[test]
    fn current_outline_prefers_exact_then_nearest() {
        let items = vec![
            outline_item("A", 0, vec![outline_item("A1", 1, vec![])]),
            outline_item("B", 5, vec![]),
        ];
        assert_eq!(current_outline_key(&items, 1), Some("0-0".to_string()));
        assert_eq!(current_outline_key(&items, 3), Some("0".to_string()));
        assert_eq!(current_outline_key(&items, 9), Some("1".to_string()));
        assert_eq!(current_outline_key(&items, 0), Some("0".to_string()));
    }
}
