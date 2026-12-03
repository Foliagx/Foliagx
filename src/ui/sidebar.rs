use std::sync::{Arc, Mutex};

use gpui::{
    AnyElement, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, UniformListScrollHandle, WeakEntity, div, px, uniform_list,
};
use swiftleaf::pdf::{OutlineItem, PdfDocument};

use crate::theme::{Palette, Theme};

use super::{
    page_cache::PageCache,
    page_view::{PageViewData, render_page_item},
    root::Root,
};

pub const THUMB_SCALE: f32 = 0.25 * 96.0 / 72.0;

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
    pub theme: Theme,
    pub rotation: usize,
    pub active_page: usize,
    pub thumb_scroll: UniformListScrollHandle,
}

pub fn render_sidebar(data: &SidebarData, tab: SidebarTab) -> impl IntoElement {
    let palette = data.palette;
    let root = data.root.clone();
    let outline = data
        .document
        .as_ref()
        .map(|doc| doc.outline().to_vec())
        .unwrap_or_default();

    let body: AnyElement = match tab {
        SidebarTab::Outline => div()
            .id("outline-scroll")
            .flex_1()
            .overflow_scroll()
            .px(px(4.0))
            .py(px(8.0))
            .children(outline_rows(&outline, 0, data))
            .into_any_element(),
        SidebarTab::Thumbnails => {
            let count = data.document.as_ref().map_or(0, |doc| doc.page_count());
            let view = PageViewData {
                root: data.root.clone(),
                document: data.document.clone(),
                cache: data.cache.clone(),
                scale: THUMB_SCALE,
                rotation: data.rotation,
                theme: data.theme,
                palette: data.palette,
                item_height: 132.0,
                hits: Vec::new(),
                active_hit: None,
                show_label: true,
            };
            uniform_list("thumbnails", count, move |range, window, cx| {
                range
                    .map(|index| render_page_item(index, &view, window, cx))
                    .collect::<Vec<_>>()
            })
            .track_scroll(&data.thumb_scroll)
            .flex_1()
            .into_any_element()
        }
    };

    div()
        .w(px(200.0))
        .h_full()
        .flex()
        .flex_col()
        .bg(palette.panel)
        .border_r_1()
        .border_color(palette.border)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .h(px(36.0))
                .px(px(6.0))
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
        .child(body)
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
        palette.accent
    } else {
        palette.muted
    };
    div()
        .id(format!("sidebar-tab-{id}"))
        .w(px(28.0))
        .h(px(28.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .bg(if selected {
            palette.selection
        } else {
            gpui::rgba(0x00000000)
        })
        .hover(move |style| {
            if selected {
                style.bg(palette.highlight)
            } else {
                style.bg(palette.hover_overlay)
            }
        })
        .active(move |style| style.bg(palette.active_overlay))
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

fn outline_rows(items: &[OutlineItem], depth: usize, data: &SidebarData) -> Vec<AnyElement> {
    let mut rows = Vec::new();
    for item in items {
        let root = data.root.clone();
        let page = item.page;
        let active = data.active_page == page;
        let row = div()
            .id(format!("outline-{page}-{}", item.title))
            .w_full()
            .px(px(8.0 + 12.0 * depth as f32))
            .py(px(6.0))
            .rounded(px(4.0))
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
