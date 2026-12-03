use std::{cell::RefCell, rc::Rc};

use gpui::{
    AnyElement, Bounds, Context, InteractiveElement, IntoElement, MouseDownEvent, MouseMoveEvent,
    ParentElement, Pixels, StatefulInteractiveElement, Styled, canvas, div, point, px,
};

use crate::theme::Palette;

use super::root::{Root, ViewMode};

const ZONE_WIDTH: f32 = 10.0;
const TRACK_THIN: f32 = 4.0;
const TRACK_WIDE: f32 = 8.0;
const MIN_THUMB: f32 = 24.0;

pub(crate) type TrackBounds = Rc<RefCell<Option<Bounds<Pixels>>>>;

impl Root {
    pub(crate) fn scroll_extents(&self) -> Option<(f32, f32, f32)> {
        let count = self.page_count();
        if count == 0 {
            return None;
        }
        let handle = self.active_scroll_handle();
        let viewport = handle.bounds().size.height.as_f32();
        if viewport <= 0.0 {
            return None;
        }
        let total = match self.mode {
            ViewMode::Continuous => self.item_height() * count as f32,
            ViewMode::Single => viewport.max(self.item_height()),
        };
        let max_scroll = (total - viewport).max(0.0);
        Some((viewport, total, max_scroll))
    }

    fn progress(&self) -> f32 {
        let Some((_, _, max_scroll)) = self.scroll_extents() else {
            return 0.0;
        };
        if max_scroll <= 0.0 {
            return 0.0;
        }
        let offset = -self.active_scroll_handle().offset().y.as_f32();
        offset.clamp(0.0, max_scroll) / max_scroll
    }

    fn thumb_frac(&self) -> f32 {
        match self.scroll_extents() {
            Some((viewport, total, _)) => (viewport / total).clamp(0.05, 1.0),
            None => 1.0,
        }
    }

    fn track_geometry(&self) -> (f32, f32) {
        let bounds = self.track_bounds.borrow();
        bounds.map_or((0.0, 0.0), |bounds| {
            (bounds.size.height.as_f32(), bounds.origin.y.as_f32())
        })
    }

    fn ratio_at(&self, y: f32) -> f32 {
        let (track_h, track_top) = self.track_geometry();
        if track_h <= 0.0 {
            return 0.0;
        }
        ((y - track_top) / track_h).clamp(0.0, 1.0)
    }

    fn page_for_ratio(&self, ratio: f32) -> usize {
        let count = self.page_count();
        if count == 0 {
            return 0;
        }
        let Some((_, _, max_scroll)) = self.scroll_extents() else {
            return self.current_page;
        };
        let scroll_top = ratio * max_scroll;
        ((scroll_top / self.item_height()).floor() as usize).min(count - 1)
    }

    fn scrollbar_apply(&mut self, ratio: f32, cx: &mut Context<Self>) {
        let Some((_, _, max_scroll)) = self.scroll_extents() else {
            return;
        };
        let scroll_top = ratio * max_scroll;
        self.active_scroll_handle()
            .set_offset(point(px(0.0), px(-scroll_top)));
        if self.mode == ViewMode::Continuous {
            self.current_page = self.page_for_ratio(ratio);
        }
        cx.notify();
        self.prefetch_neighbors(cx);
    }

    pub(crate) fn scrollbar_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if self.scroll_extents().is_none() {
            return;
        }
        let ratio = self.ratio_at(event.position.y.as_f32());
        self.scrollbar_drag = true;
        self.scrollbar_hover = Some(ratio);
        self.scrollbar_apply(ratio, cx);
        cx.stop_propagation();
    }

    pub(crate) fn scrollbar_hover_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let ratio = self.ratio_at(event.position.y.as_f32());
        if self.scrollbar_drag {
            self.scrollbar_apply(ratio, cx);
        }
        if self.scrollbar_hover != Some(ratio) {
            self.scrollbar_hover = Some(ratio);
            cx.notify();
        }
    }

    pub(crate) fn scrollbar_mouse_up(
        &mut self,
        _: &gpui::MouseUpEvent,
        _window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.scrollbar_drag_end(cx);
    }

    pub(crate) fn scrollbar_hover_end(
        &mut self,
        hovered: &bool,
        _window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if !*hovered && !self.scrollbar_drag && self.scrollbar_hover.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn scrollbar_drag_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let ratio = self.ratio_at(event.position.y.as_f32());
        self.scrollbar_apply(ratio, cx);
    }

    pub(crate) fn scrollbar_drag_end(&mut self, cx: &mut Context<Self>) {
        if self.scrollbar_drag {
            self.scrollbar_drag = false;
            cx.notify();
        }
    }

    pub(crate) fn progress_overlay(
        &self,
        cx: &mut Context<Self>,
        palette: Palette,
    ) -> Option<AnyElement> {
        if !self.settings.progress_bar || self.page_count() == 0 {
            return None;
        }
        let (track_h, _) = self.track_geometry();
        let progress = self.progress();
        let thumb_frac = self.thumb_frac();
        let thumb_h = (thumb_frac * track_h).clamp(MIN_THUMB, track_h.max(MIN_THUMB));
        let thumb_top = progress * (track_h - thumb_h).max(0.0);

        let active = self.scrollbar_drag || self.scrollbar_hover.is_some();
        let track_width = if active { TRACK_WIDE } else { TRACK_THIN };
        let track_right = px((ZONE_WIDTH - track_width) / 2.0);

        let bounds_cell = self.track_bounds.clone();
        let capture = canvas(
            move |bounds, _, _| {
                *bounds_cell.borrow_mut() = Some(bounds);
                bounds
            },
            move |_, _, _, _| {},
        )
        .absolute()
        .size_full();

        let mut zone = div()
            .id("progress-zone")
            .absolute()
            .top_0()
            .right_0()
            .h_full()
            .w(px(ZONE_WIDTH))
            .block_mouse_except_scroll()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(Self::scrollbar_mouse_down),
            )
            .on_mouse_move(cx.listener(Self::scrollbar_hover_move))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(Self::scrollbar_mouse_up),
            )
            .on_hover(cx.listener(Self::scrollbar_hover_end))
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
                    .h(px(thumb_h))
                    .rounded(px(track_width / 2.0))
                    .bg(palette.accent),
            );

        if let Some(ratio) = self.scrollbar_hover {
            let count = self.page_count();
            let page = if self.mode == ViewMode::Continuous {
                self.page_for_ratio(ratio)
            } else {
                self.current_page
            };
            let bubble_top = (ratio * track_h - 11.0).clamp(0.0, (track_h - 22.0).max(0.0));
            zone = zone.child(
                div()
                    .absolute()
                    .right(px(ZONE_WIDTH + 6.0))
                    .top(px(bubble_top))
                    .px(px(8.0))
                    .py(px(3.0))
                    .text_xs()
                    .text_color(palette.text)
                    .font_features(super::root::tabular())
                    .bg(palette.panel)
                    .border_1()
                    .border_color(palette.border)
                    .rounded(px(4.0))
                    .child(format!("{} / {}", page + 1, count)),
            );
        }
        Some(zone.into_any_element())
    }
}
