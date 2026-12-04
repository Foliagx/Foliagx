use std::ops::Range;

use gpui::{
    App, Bounds, Context, CursorStyle, ElementInputHandler, Entity, EntityInputHandler,
    FocusHandle, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Render,
    SharedString, Styled, UTF16Selection, Window, canvas, div, px, size,
};

use crate::theme::Palette;

type OnChange = Box<dyn Fn(&str, &mut App) + 'static>;

pub struct TextField {
    text: String,
    focus: FocusHandle,
    selection: Range<usize>,
    palette: Palette,
    placeholder: SharedString,
    bordered: bool,
    on_change: OnChange,
}

impl TextField {
    pub fn new(
        cx: &mut Context<Self>,
        palette: Palette,
        on_change: impl Fn(&str, &mut App) + 'static,
    ) -> Self {
        Self {
            text: String::new(),
            focus: cx.focus_handle(),
            selection: 0..0,
            palette,
            placeholder: SharedString::default(),
            bordered: true,
            on_change: Box::new(on_change),
        }
    }

    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn borderless(mut self) -> Self {
        self.bordered = false;
        self
    }

    pub fn set_palette(&mut self, palette: Palette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.text = text.into();
        self.selection = utf16_len(&self.text)..utf16_len(&self.text);
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.set_text(String::new(), cx);
    }

    fn replace(&mut self, range: Option<Range<usize>>, new_text: &str, cx: &mut Context<Self>) {
        let range = range.unwrap_or(self.selection.clone());
        let start = byte_index(&self.text, range.start);
        let end = byte_index(&self.text, range.end);
        self.text.replace_range(start..end, new_text);
        let caret = range.start + utf16_len(new_text);
        self.selection = caret..caret;
        let text = self.text.clone();
        (self.on_change)(&text, cx);
        cx.notify();
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let start = byte_index(&self.text, range.start);
        let end = byte_index(&self.text, range.end);
        *adjusted_range = Some(range);
        Some(self.text.get(start..end)?.to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.selection.clone(),
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace(range, text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace(range, new_text, cx);
        if let Some(range) = new_selected_range {
            self.selection = range;
            cx.notify();
        }
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(Bounds {
            origin: element_bounds.origin,
            size: size(px(1.0), element_bounds.size.height),
        })
    }

    fn character_index_for_point(
        &mut self,
        _point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.selection.end)
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity: Entity<Self> = cx.entity();
        let focus = self.focus.clone();
        let click_entity = entity.clone();
        let empty = self.text.is_empty();
        let display = if empty {
            self.placeholder.clone()
        } else {
            SharedString::from(self.text.clone())
        };
        let text_color = if empty {
            self.palette.muted
        } else {
            self.palette.text
        };
        let focused = self.focus.is_focused(window);

        let mut field = div()
            .id("swiftleaf-text-field")
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                let focus = click_entity.read(cx).focus.clone();
                window.focus(&focus, cx);
            })
            .relative()
            .flex_1()
            .overflow_hidden()
            .cursor(CursorStyle::PointingHand)
            .rounded(px(4.0));

        if self.bordered {
            field = field
                .h(px(26.0))
                .bg(if focused {
                    self.palette.surface
                } else {
                    self.palette.background
                })
                .border_1()
                .border_color(if focused {
                    self.palette.accent
                } else {
                    self.palette.border
                })
                .px(px(6.0));
        } else {
            field = field.h_full();
        }

        field
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .px(px(if self.bordered { 6.0 } else { 0.0 }))
                    .flex()
                    .items_center()
                    .text_sm()
                    .text_color(text_color)
                    .child(display),
            )
            .child(
                canvas(
                    move |_, _, _| focus.clone(),
                    move |bounds, focus, window, cx| {
                        window.handle_input(
                            &focus,
                            ElementInputHandler::new(bounds, entity.clone()),
                            cx,
                        );
                    },
                )
                .absolute()
                .inset_0(),
            )
    }
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn byte_index(text: &str, utf16_index: usize) -> usize {
    let mut units = 0;
    for (index, ch) in text.char_indices() {
        if units >= utf16_index {
            return index;
        }
        units += ch.len_utf16();
    }
    text.len()
}
