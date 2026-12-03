use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    Bounds, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    StatefulInteractiveElement, Styled, WeakEntity, Window, canvas, div, px, rgba,
};

use crate::theme::Palette;

use super::root::{Root, tabular};

pub type BoundsCell = Rc<RefCell<Option<Bounds<Pixels>>>>;

const SLIDER_WIDTH: f32 = 140.0;
const SLIDER_THUMB: f32 = 12.0;

pub fn section_shell(title: &'static str, palette: Palette) -> gpui::Stateful<gpui::Div> {
    div()
        .id(format!("section-{title}"))
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .pb(px(4.0))
                .text_xs()
                .text_color(palette.muted)
                .child(title),
        )
}

pub fn option_row(
    label: &'static str,
    description: &'static str,
    palette: Palette,
    control: impl IntoElement,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(format!("row-{}", label.replace(' ', "-")))
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .py(px(8.0))
        .border_b_1()
        .border_color(palette.border)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .min_w_0()
                .child(
                    div()
                        .text_sm()
                        .text_color(palette.text)
                        .child(label.to_string()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(palette.muted)
                        .child(description.to_string()),
                ),
        )
        .child(control)
}

pub fn inline_option(
    root: WeakEntity<Root>,
    id: &'static str,
    label: &'static str,
    selected: bool,
    palette: Palette,
    on_click: impl Fn(&mut Root, &mut Window, &mut gpui::Context<Root>) + 'static,
) -> impl IntoElement {
    div()
        .id(format!("opt-{id}"))
        .flex()
        .flex_col()
        .rounded(px(4.0))
        .occlude()
        .hover(move |style| style.bg(palette.hover_overlay))
        .active(move |style| style.bg(palette.active_overlay))
        .on_click(move |_, window, app| {
            let _ = root.update(app, |root, cx| on_click(root, window, cx));
        })
        .child(
            div()
                .px(px(2.0))
                .pb(px(2.0))
                .text_sm()
                .text_color(if selected {
                    palette.accent
                } else {
                    palette.muted
                })
                .child(label),
        )
        .child(div().h(px(1.0)).mx(px(2.0)).bg(if selected {
            palette.accent
        } else {
            rgba(0x00000000)
        }))
}

pub fn toggle_switch(on: bool, palette: Palette) -> impl IntoElement {
    div()
        .w(px(28.0))
        .h(px(16.0))
        .rounded(px(8.0))
        .relative()
        .bg(if on { palette.accent } else { palette.surface })
        .border_1()
        .border_color(if on { palette.accent } else { palette.border })
        .child(
            div()
                .absolute()
                .top(px(1.5))
                .left(if on { px(13.0) } else { px(1.5) })
                .w(px(11.0))
                .h(px(11.0))
                .rounded(px(5.5))
                .bg(if on { palette.panel } else { palette.muted }),
        )
}

pub fn switch_row(
    label: &'static str,
    description: &'static str,
    on: bool,
    palette: Palette,
    root: WeakEntity<Root>,
    on_toggle: impl Fn(&mut Root, &mut gpui::Context<Root>) + 'static,
) -> gpui::Stateful<gpui::Div> {
    option_row(label, description, palette, toggle_switch(on, palette))
        .occlude()
        .hover(move |style| style.bg(palette.hover_overlay))
        .on_click(move |_, _, app| {
            let _ = root.update(app, |root, cx| on_toggle(root, cx));
        })
}

pub fn slider(
    root: WeakEntity<Root>,
    kind: SliderKind,
    fraction: f32,
    palette: Palette,
    bounds_cell: BoundsCell,
) -> impl IntoElement {
    let fraction = fraction.clamp(0.0, 1.0);
    let inner = SLIDER_WIDTH - 2.0;
    let travel = inner - SLIDER_THUMB;
    let canvas_cell = bounds_cell.clone();
    div()
        .id(format!("slider-{}", kind.id()))
        .w(px(SLIDER_WIDTH))
        .h(px(18.0))
        .flex()
        .items_center()
        .occlude()
        .child(
            div()
                .w(px(inner))
                .h(px(4.0))
                .rounded(px(2.0))
                .relative()
                .bg(palette.surface)
                .border_1()
                .border_color(palette.border)
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .w(px((inner - 2.0) * fraction))
                        .h_full()
                        .rounded(px(2.0))
                        .bg(palette.accent),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(1.0 + travel * fraction))
                        .top(px(-4.0))
                        .w(px(SLIDER_THUMB))
                        .h(px(SLIDER_THUMB))
                        .rounded(px(SLIDER_THUMB / 2.0))
                        .bg(palette.text)
                        .border_1()
                        .border_color(palette.border),
                ),
        )
        .child(
            canvas(
                move |bounds, _, _| {
                    *canvas_cell.borrow_mut() = Some(bounds);
                    bounds
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .on_mouse_down(MouseButton::Left, move |event, _, cx| {
            let _ = root.update(cx, |root, cx| {
                root.begin_slider_drag(kind, bounds_cell.clone(), event.position.x, cx)
            });
        })
}

pub fn slider_value_label(value: &str, palette: Palette) -> impl IntoElement {
    div()
        .w(px(44.0))
        .text_xs()
        .font_features(tabular())
        .text_color(palette.text)
        .flex()
        .justify_end()
        .child(value.to_string())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SliderKind {
    Opacity,
    ThumbnailWidth,
}

impl SliderKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Opacity => "opacity",
            Self::ThumbnailWidth => "thumbnail-width",
        }
    }
}
