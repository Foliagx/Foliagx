use gpui::{
    AnyElement, CursorStyle, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, WeakEntity, div, point, px, rgba,
};

use crate::theme::Palette;

use super::annotation::{AnnotationState, AnnotationTool, HIGHLIGHT, color_rgba};
use super::buttons::{icon_button, separator};
use super::root::Root;

const RED: [f32; 3] = [0.86, 0.31, 0.29];
const BLUE: [f32; 3] = [0.31, 0.55, 0.86];
const GREEN: [f32; 3] = [0.36, 0.68, 0.45];

pub fn toolbar(root: WeakEntity<Root>, state: &AnnotationState, palette: Palette) -> AnyElement {
    let mut row = div()
        .id("annotation-toolbar")
        .h(px(40.0))
        .flex()
        .items_center()
        .gap(px(4.0))
        .px(px(10.0))
        .bg(palette.panel)
        .border_1()
        .border_color(palette.border)
        .rounded(px(8.0))
        .shadow(vec![gpui::BoxShadow {
            color: rgba(0x00000055).into(),
            offset: point(px(0.0), px(10.0)),
            blur_radius: px(28.0),
            spread_radius: px(0.0),
        }]);
    for tool in AnnotationTool::ALL {
        let id = tool.id();
        let weak = root.clone();
        row = row.child(icon_button(
            weak,
            id,
            tool.icon(),
            state.tool == Some(tool),
            false,
            palette,
            tool.label(),
            move |root, _, cx| root.set_annotation_tool(Some(tool), cx),
        ));
        if tool == AnnotationTool::Strike {
            row = row.child(div().w(px(8.0)));
        }
    }
    row = row.child(separator(palette));
    for color in [HIGHLIGHT, RED, BLUE, GREEN] {
        let weak = root.clone();
        let selected = state.current_color() == color;
        row = row.child(
            div()
                .id(format!("swatch-{color:?}"))
                .size(px(20.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |style| style.bg(palette.hover_overlay))
                .child(
                    div()
                        .size(px(12.0))
                        .rounded(px(3.0))
                        .bg(color_rgba(color, 1.0))
                        .border_1()
                        .border_color(if selected {
                            palette.text
                        } else {
                            palette.border
                        }),
                )
                .on_click(move |_, _, cx| {
                    let _ = weak.update(cx, |root, cx| {
                        root.annotation.color = color;
                        cx.notify();
                    });
                }),
        );
    }
    row = row.child(div().w(px(8.0)));
    row = row.child(separator(palette));
    for width in [1.0_f32, 2.0, 3.0] {
        let weak = root.clone();
        let selected = (state.width - width).abs() < 0.01;
        row =
            row.child(
                div()
                    .id(format!("width-{width}"))
                    .size(px(20.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.0))
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |style| style.bg(palette.hover_overlay))
                    .child(div().w(px(12.0)).h(px(width.max(1.0))).rounded(px(1.0)).bg(
                        if selected {
                            palette.text
                        } else {
                            palette.muted
                        },
                    ))
                    .on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |root, cx| {
                            root.annotation.width = width;
                            cx.notify();
                        });
                    }),
            );
    }
    let weak = root.clone();
    row = row.child(div().flex_1());
    row = row.child(icon_button(
        weak.clone(),
        "annotate-undo",
        "icons/undo.svg",
        false,
        false,
        palette,
        "Undo",
        |root, _, cx| root.undo_annotation(cx),
    ));
    row = row.child(icon_button(
        weak.clone(),
        "annotate-redo",
        "icons/redo.svg",
        false,
        false,
        palette,
        "Redo",
        |root, _, cx| root.redo_annotation(cx),
    ));
    let weak = root.clone();
    row = row.child(
        div()
            .id("annotate-done")
            .h(px(26.0))
            .px(px(10.0))
            .flex()
            .items_center()
            .rounded(px(6.0))
            .cursor(CursorStyle::PointingHand)
            .text_sm()
            .text_color(palette.text)
            .hover(move |style| style.bg(palette.hover_overlay))
            .child("Done")
            .on_click(move |_, _, cx| {
                let _ = weak.update(cx, |root, cx| root.set_annotation_tool(None, cx));
            }),
    );
    row.into_any_element()
}

pub fn text_input_panel(field: impl IntoElement, palette: Palette) -> AnyElement {
    div()
        .id("annotation-text-panel")
        .absolute()
        .left(px(0.0))
        .right(px(0.0))
        .bottom(px(18.0))
        .flex()
        .justify_center()
        .child(
            div()
                .w(px(320.0))
                .p(px(8.0))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .bg(palette.panel)
                .border_1()
                .border_color(palette.border)
                .rounded(px(6.0))
                .shadow(vec![gpui::BoxShadow {
                    color: rgba(0x00000066).into(),
                    offset: point(px(0.0), px(6.0)),
                    blur_radius: px(18.0),
                    spread_radius: px(0.0),
                }])
                .child(field)
                .child(
                    div()
                        .text_xs()
                        .text_color(palette.muted)
                        .child("Return to place text, Escape to cancel"),
                ),
        )
        .into_any_element()
}
