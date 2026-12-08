use gpui::{
    ClickEvent, Context, CursorStyle, Div, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Stateful, StatefulInteractiveElement, Styled, WeakEntity, Window, div, px, rgba,
    svg,
};

use crate::theme::Palette;

use super::controls::tooltip_view;
use super::root::Root;

type ButtonAction = Box<dyn Fn(&mut Root, &mut Window, &mut Context<Root>)>;

const BUTTON: f32 = 28.0;
const BUTTON_SMALL: f32 = 24.0;
const ICON: f32 = 16.0;

fn icon(path: &'static str, color: gpui::Hsla) -> gpui::AnyElement {
    svg()
        .path(path)
        .w(px(ICON))
        .h(px(ICON))
        .text_color(color)
        .into_any_element()
}

fn base_button(
    id: &'static str,
    size: f32,
    disabled: bool,
    hover_fill: gpui::Hsla,
    palette: Palette,
) -> Stateful<Div> {
    div()
        .id(format!("btn-{id}"))
        .w(px(size))
        .h(px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .cursor(CursorStyle::PointingHand)
        .occlude()
        .opacity(if disabled { 0.45 } else { 1.0 })
        .hover(move |style| {
            if disabled {
                style
            } else {
                style.bg(hover_fill)
            }
        })
        .active(move |style| {
            if disabled {
                style
            } else {
                style.bg(palette.active_overlay)
            }
        })
}

fn finish(
    button: Stateful<Div>,
    _id: &'static str,
    root: WeakEntity<Root>,
    disabled: bool,
    action: ButtonAction,
    tooltip: &'static str,
    palette: Palette,
) -> Stateful<Div> {
    let mut button = button.on_click(move |_: &ClickEvent, window, app| {
        if !disabled {
            let _ = root.update(app, |root, cx| action(root, window, cx));
        }
    });
    if !tooltip.is_empty() {
        button = button.tooltip(move |_, cx| tooltip_view(tooltip, palette, cx));
    }
    button
}

#[allow(clippy::too_many_arguments)]
pub fn icon_button(
    root: WeakEntity<Root>,
    id: &'static str,
    icon_path: &'static str,
    selected: bool,
    disabled: bool,
    palette: Palette,
    tooltip: &'static str,
    action: impl Fn(&mut Root, &mut Window, &mut Context<Root>) + 'static,
) -> impl IntoElement {
    let color = if selected {
        palette.on_selected
    } else {
        palette.text
    };
    let button = base_button(
        id,
        BUTTON,
        disabled,
        if selected {
            palette.active_overlay.into()
        } else {
            palette.hover_overlay.into()
        },
        palette,
    )
    .bg(if selected {
        palette.selected
    } else {
        rgba(0x00000000)
    });
    finish(
        button,
        id,
        root,
        disabled,
        Box::new(action),
        tooltip,
        palette,
    )
    .child(icon(icon_path, color.into()))
}

pub fn menu_button(
    root: WeakEntity<Root>,
    id: &'static str,
    icon_path: &'static str,
    selected: bool,
    disabled: bool,
    palette: Palette,
    tooltip: &'static str,
) -> impl IntoElement {
    let color = if selected {
        palette.on_selected
    } else {
        palette.text
    };
    base_button(
        id,
        BUTTON,
        disabled,
        if selected {
            palette.active_overlay.into()
        } else {
            palette.hover_overlay.into()
        },
        palette,
    )
    .bg(if selected {
        palette.selected
    } else {
        rgba(0x00000000)
    })
    .tooltip(move |_, cx| tooltip_view(tooltip, palette, cx))
    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
        if disabled {
            return;
        }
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
    .child(icon(icon_path, color.into()))
}

pub fn nav_button(
    root: WeakEntity<Root>,
    id: &'static str,
    icon_path: &'static str,
    disabled: bool,
    palette: Palette,
    tooltip: &'static str,
    action: impl Fn(&mut Root, &mut Window, &mut Context<Root>) + 'static,
) -> impl IntoElement {
    let button = base_button(
        id,
        BUTTON_SMALL,
        disabled,
        palette.hover_overlay.into(),
        palette,
    );
    finish(
        button,
        id,
        root,
        disabled,
        Box::new(action),
        tooltip,
        palette,
    )
    .child(icon(icon_path, palette.muted.into()))
}

pub fn text_button(
    root: WeakEntity<Root>,
    id: &'static str,
    label: &'static str,
    disabled: bool,
    palette: Palette,
    tooltip: &'static str,
    action: impl Fn(&mut Root, &mut Window, &mut Context<Root>) + 'static,
) -> impl IntoElement {
    let button = div()
        .id(format!("btn-{id}"))
        .h(px(BUTTON))
        .px(px(10.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .text_sm()
        .text_color(palette.text)
        .cursor(CursorStyle::PointingHand)
        .occlude()
        .opacity(if disabled { 0.45 } else { 1.0 })
        .hover(move |style| {
            if disabled {
                style
            } else {
                style.bg(palette.hover_overlay)
            }
        })
        .active(move |style| {
            if disabled {
                style
            } else {
                style.bg(palette.active_overlay)
            }
        });
    finish(
        button,
        id,
        root,
        disabled,
        Box::new(action),
        tooltip,
        palette,
    )
    .child(label)
}

pub fn window_control(
    id: &'static str,
    area: gpui::WindowControlArea,
    icon_path: &'static str,
    palette: Palette,
    tooltip: &'static str,
) -> impl IntoElement {
    div()
        .id(format!("btn-{id}"))
        .w(px(BUTTON))
        .h(px(BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .cursor(CursorStyle::PointingHand)
        .occlude()
        .text_color(palette.muted)
        .window_control_area(area)
        .hover(move |style| style.bg(palette.hover_overlay))
        .active(move |style| style.bg(palette.active_overlay))
        .tooltip(move |_, cx| tooltip_view(tooltip, palette, cx))
        .child(icon(icon_path, palette.muted.into()))
}

pub fn separator(palette: Palette) -> impl IntoElement {
    div().w(px(1.0)).h(px(20.0)).mx(px(4.0)).bg(palette.border)
}
