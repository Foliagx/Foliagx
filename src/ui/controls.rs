use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    Anchor, Animation, AnimationExt, AnyElement, AnyView, App, AppContext, Bounds, BoxShadow,
    Context, CursorStyle, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    Render, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, canvas, div,
    ease_out_quint, hsla, point, px,
};

use std::time::Duration;

use crate::theme::Palette;

use super::menu::MenuEntry;
use super::root::{Root, tabular};

pub type BoundsCell = Rc<RefCell<Option<Bounds<Pixels>>>>;

type SelectHandler = Rc<dyn Fn(&mut Root, &'static str, &mut Window, &mut Context<Root>)>;

pub(crate) const APPEARANCE_BAR_WIDTH: f32 = 96.0;
const SLIDER_THUMB: f32 = 12.0;
const ANIMATION_MS: u64 = 160;

fn animation() -> Animation {
    Animation::new(Duration::from_millis(ANIMATION_MS)).with_easing(ease_out_quint())
}

/// Inner padding of a settings card. Rows counter it with a matching
/// negative margin so their hover highlight bleeds to the card edges while
/// the text keeps a clear gap from the highlight's edge.
pub(crate) const CARD_PADDING: f32 = 14.0;

/// A macOS System Settings style group: a rounded surface card with inner
/// padding, its muted title inside the card. Rows appended by callers keep
/// clear of the card edges instead of touching the border.
pub fn section_shell(title: &'static str, palette: Palette) -> gpui::Stateful<gpui::Div> {
    div()
        .id(format!("section-{title}"))
        .w_full()
        .flex()
        .flex_col()
        .bg(palette.surface)
        .border_1()
        .border_color(palette.border)
        .rounded(px(10.0))
        .overflow_hidden()
        .px(px(CARD_PADDING))
        .py(px(10.0))
        .child(
            div()
                .pb(px(6.0))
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
        .mx(px(-CARD_PADDING))
        .px(px(CARD_PADDING))
        .py(px(8.0))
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

pub fn toggle_switch(on: bool, palette: Palette, animate: bool) -> impl IntoElement {
    let left = if on { 13.0 } else { 1.5 };
    let knob = div()
        .absolute()
        .top(px(1.5))
        .w(px(11.0))
        .h(px(11.0))
        .rounded(px(5.5))
        // macOS style: the knob is always white with a soft shadow.
        .bg(gpui::rgba(0xffffffff))
        .shadow(vec![gpui::BoxShadow {
            color: gpui::hsla(0.0, 0.0, 0.0, 0.25),
            offset: gpui::point(px(0.0), px(1.0)),
            blur_radius: px(2.0),
            spread_radius: px(0.0),
        }]);
    let knob: gpui::AnyElement = if animate {
        knob.with_animation(
            ("toggle-knob", if on { 1_u64 } else { 0_u64 }),
            animation(),
            move |el, delta| {
                let from = if on { 1.5 } else { 13.0 };
                el.left(px(from + (left - from) * delta))
            },
        )
        .into_any_element()
    } else {
        knob.left(px(left)).into_any_element()
    };
    div()
        .w(px(28.0))
        .h(px(16.0))
        .rounded(px(8.0))
        .relative()
        .bg(if on { palette.accent } else { palette.surface })
        .border_1()
        .border_color(if on { palette.accent } else { palette.border })
        .child(knob)
}

pub fn switch_row(
    label: &'static str,
    description: &'static str,
    on: bool,
    palette: Palette,
    root: WeakEntity<Root>,
    animate: bool,
    on_toggle: impl Fn(&mut Root, &mut gpui::Context<Root>) + 'static,
) -> gpui::Stateful<gpui::Div> {
    option_row(
        label,
        description,
        palette,
        toggle_switch(on, palette, animate),
    )
    .cursor(CursorStyle::PointingHand)
    .occlude()
    .hover(move |style| style.bg(palette.hover_overlay))
    .tooltip(move |_, cx| tooltip_view(label, palette, cx))
    .on_click(move |_, _, app| {
        let _ = root.update(app, |root, cx| on_toggle(root, cx));
    })
}

pub fn select_button(
    root: WeakEntity<Root>,
    id: &'static str,
    value: &'static str,
    open: bool,
    palette: Palette,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(format!("select-{id}"))
        .w(px(148.0))
        .h(px(26.0))
        .px(px(8.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .rounded(px(5.0))
        .border_1()
        .border_color(if open { palette.accent } else { palette.border })
        .bg(palette.surface)
        .hover(move |style| style.bg(palette.hover_overlay))
        .cursor(CursorStyle::PointingHand)
        .tooltip(move |_, cx| tooltip_view(format!("Choose {value}"), palette, cx))
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            let _ = root.update(cx, |root, cx| {
                root.open_menu = if root.open_menu == Some(id) {
                    None
                } else {
                    Some(id)
                };
                cx.notify();
            });
        })
        .child(
            div()
                .text_sm()
                .text_color(palette.text)
                .truncate()
                .child(value),
        )
        .child(
            gpui::svg()
                .path("icons/chevron-down.svg")
                .w(px(12.0))
                .h(px(12.0))
                .text_color(palette.muted),
        )
}

#[allow(clippy::too_many_arguments)]
/// A VSCode-style select: a compact trigger plus a deferred floating menu.
/// `deferred` keeps the menu above the settings scroller so it is never clipped.
pub fn select_menu(
    root: WeakEntity<Root>,
    id: &'static str,
    options: Vec<(&'static str, &'static str)>,
    selected: &str,
    open: bool,
    palette: Palette,
    animate: bool,
    on_select: impl Fn(&mut Root, &'static str, &mut Window, &mut Context<Root>) + 'static,
) -> impl IntoElement {
    let selected_label = options
        .iter()
        .find(|(value, _)| *value == selected)
        .map_or_else(
            || options.first().map_or("", |(_, label)| *label),
            |(_, label)| *label,
        );
    let mut container = div().relative().child(select_button(
        root.clone(),
        id,
        selected_label,
        open,
        palette,
    ));
    if open {
        let callback: SelectHandler = Rc::new(on_select);
        let entries = options
            .into_iter()
            .map(|(value, label)| MenuEntry::item(value, label, None, true, value == selected))
            .collect();
        let menu = super::menu::panel(
            root.clone(),
            id,
            entries,
            Anchor::TopLeft,
            point(px(0.0), px(30.0)),
            160.0,
            palette,
            animate,
            false,
            move |root, value, window, cx| callback(root, value, window, cx),
        );
        container = container.child(menu);
    }
    container.into_any_element()
}

struct TooltipView {
    label: SharedString,
    palette: Palette,
}

impl Render for TooltipView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        // Tooltips may carry a shortcut after a " · " separator; it is
        // rendered as inert keycaps, the way macOS menus show shortcuts.
        let (name, keys) = match self.label.split_once(" \u{b7} ") {
            Some((name, keys)) => (name.to_string(), Some(keys.to_string())),
            None => (self.label.to_string(), None),
        };
        div()
            .px(px(8.0))
            .py(px(5.0))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .text_xs()
            .text_color(self.palette.text)
            .bg(self.palette.opaque_panel())
            .border_1()
            .border_color(self.palette.border)
            .rounded(px(6.0))
            .shadow(vec![BoxShadow {
                color: hsla(0.0, 0.0, 0.0, 0.28),
                offset: point(px(0.0), px(4.0)),
                blur_radius: px(12.0),
                spread_radius: px(0.0),
            }])
            .whitespace_nowrap()
            .child(name)
            .children(keys.map(|keys| super::menu::keycaps(&keys, self.palette)))
    }
}

pub fn tooltip_view(label: impl Into<SharedString>, palette: Palette, cx: &mut App) -> AnyView {
    cx.new(|_| TooltipView {
        label: label.into(),
        palette,
    })
    .into()
}

pub fn slider(
    root: WeakEntity<Root>,
    kind: SliderKind,
    fraction: f32,
    palette: Palette,
    bounds_cell: BoundsCell,
    width: f32,
) -> impl IntoElement {
    let fraction = fraction.clamp(0.0, 1.0);
    let inner = width - 2.0;
    let travel = inner - SLIDER_THUMB;
    let canvas_cell = bounds_cell.clone();
    div()
        .id(format!("slider-{}", kind.id()))
        .w(px(width))
        .h(px(18.0))
        .flex()
        .items_center()
        .cursor(CursorStyle::PointingHand)
        .occlude()
        .child(
            div()
                .w(px(inner))
                .h(px(4.0))
                .relative()
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .w(px(inner))
                        .h(px(4.0))
                        .rounded(px(2.0))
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
                        ),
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

pub fn progress_bar(
    id: impl Into<gpui::ElementId>,
    width: f32,
    palette: Palette,
    animate: bool,
) -> AnyElement {
    let width = width.max(1.0);
    let segment = (width * 0.38).max(6.0).min(width);
    let travel = (width - segment).max(0.0);
    let bar = div()
        .absolute()
        .top(px(0.0))
        .bottom(px(0.0))
        .w(px(segment))
        .rounded(px(1.0))
        .bg(palette.accent);
    let bar: AnyElement = if animate {
        bar.with_animation(
            id,
            Animation::new(Duration::from_millis(1100)).repeat(),
            move |el, delta| el.left(px(travel * delta)),
        )
        .into_any_element()
    } else {
        bar.left(px(travel * 0.5)).into_any_element()
    };
    div()
        .absolute()
        .left(px(0.0))
        .bottom(px(0.0))
        .w(px(width))
        .h(px(2.0))
        .overflow_hidden()
        .bg(palette.hover_overlay)
        .child(bar)
        .into_any_element()
}

/// Full-width determinate bar used while a document is opened. The filled
/// portion animates from the previously reported percentage to the new one so
/// coarse parse stages still look continuous.
pub fn progress_bar_full(
    id: impl Into<gpui::ElementId>,
    palette: Palette,
    from: u8,
    to: u8,
    animate: bool,
) -> AnyElement {
    let from = from.min(100) as f32 / 100.0;
    let to = to.min(100) as f32 / 100.0;
    let fill = div()
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .bottom(px(0.0))
        .rounded(px(1.0))
        .bg(palette.accent);
    let fill: AnyElement = if animate {
        fill.with_animation(
            id,
            Animation::new(Duration::from_millis(240)).with_easing(ease_out_quint()),
            move |el, delta| {
                let width = (from + (to - from) * delta).max(0.02);
                el.w(gpui::relative(width))
            },
        )
        .into_any_element()
    } else {
        fill.w(gpui::relative(to.max(0.02))).into_any_element()
    };
    div()
        .absolute()
        .left(px(0.0))
        .right(px(0.0))
        .top(px(0.0))
        .h(px(2.0))
        .overflow_hidden()
        .bg(palette.hover_overlay)
        .child(fill)
        .into_any_element()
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
    Appearance,
    Opacity,
    ThumbnailWidth,
}

impl SliderKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Appearance => "appearance",
            Self::Opacity => "opacity",
            Self::ThumbnailWidth => "thumbnail-width",
        }
    }
}
