use std::{ops::Range, time::Duration};

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Pixels, Render, SharedString, Styled, UTF16Selection, Window, canvas, div, px, size,
};

use crate::theme::Palette;

gpui::actions!(
    text_field,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        Copy,
        Cut,
        Paste,
    ]
);

const CARET_BLINK: Duration = Duration::from_millis(530);

type OnChange = std::rc::Rc<dyn Fn(&str, &mut App) + 'static>;

pub struct TextField {
    text: String,
    focus: FocusHandle,
    selection: Range<usize>,
    /// Composition range reported to the platform IME while CJK input is in
    /// progress. Kept in UTF-16 units like `selection`.
    marked_range: Option<Range<usize>>,
    palette: Palette,
    placeholder: SharedString,
    bordered: bool,
    /// Multi-line editing mode (used by the settings.json floating editor).
    multiline: bool,
    focused: bool,
    caret_visible: bool,
    on_change: OnChange,
}

impl TextField {
    pub fn new(
        cx: &mut Context<Self>,
        palette: Palette,
        on_change: impl Fn(&str, &mut App) + 'static,
    ) -> Self {
        let field = Self {
            text: String::new(),
            focus: cx.focus_handle(),
            selection: 0..0,
            marked_range: None,
            palette,
            placeholder: SharedString::default(),
            bordered: true,
            multiline: false,
            focused: false,
            caret_visible: true,
            on_change: std::rc::Rc::new(on_change),
        };
        field.spawn_caret_blink(cx);
        field
    }

    fn spawn_caret_blink(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |field, cx| {
            loop {
                cx.background_executor().timer(CARET_BLINK).await;
                let alive = field.update(cx, |field, cx| {
                    if field.focused {
                        field.caret_visible = !field.caret_visible;
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn multiline(mut self) -> Self {
        self.multiline = true;
        self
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
        self.marked_range = None;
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
        self.marked_range = None;
        // The callback may itself update this field (e.g. the accent color
        // entry refreshes the palette of every field, this one included).
        // Calling it synchronously would re-borrow the entity mid-update and
        // panic, so run it on the next event-loop turn instead.
        let text = self.text.clone();
        let on_change = self.on_change.clone();
        cx.spawn(async move |_, app| {
            app.update(move |app| on_change(&text, app));
        })
        .detach();
        cx.notify();
    }

    fn cursor(&self) -> usize {
        self.selection.end
    }

    fn move_to(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selection = index..index;
        self.caret_visible = true;
        cx.notify();
    }

    fn select_to(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selection.end = index;
        if self.selection.end < self.selection.start {
            self.selection = self.selection.end..self.selection.start;
        }
        self.caret_visible = true;
        cx.notify();
    }

    fn prev_boundary(&self, index: usize) -> usize {
        prev_char_boundary(&self.text, index)
    }

    fn next_boundary(&self, index: usize) -> usize {
        next_char_boundary(&self.text, index)
    }

    fn selected_slice(&self) -> &str {
        &self.text[byte_index(&self.text, self.selection.start)
            ..byte_index(&self.text, self.selection.end)]
    }

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        if self.selection.is_empty() {
            let prev = self.prev_boundary(self.cursor());
            if prev == self.cursor() {
                return;
            }
            self.selection = prev..self.cursor();
        }
        self.replace(None, "", cx);
    }

    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        if self.selection.is_empty() {
            let next = self.next_boundary(self.cursor());
            if next == self.cursor() {
                return;
            }
            self.selection = self.cursor()..next;
        }
        self.replace(None, "", cx);
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if self.selection.is_empty() {
            let prev = self.prev_boundary(self.cursor());
            self.move_to(prev, cx);
        } else {
            self.move_to(self.selection.start, cx);
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.selection.is_empty() {
            let next = self.next_boundary(self.cursor());
            self.move_to(next, cx);
        } else {
            self.move_to(self.selection.end, cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        let prev = self.prev_boundary(self.cursor());
        self.select_to(prev, cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        let next = self.next_boundary(self.cursor());
        self.select_to(next, cx);
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        let end = utf16_len(&self.text);
        self.move_to(end, cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        let end = utf16_len(&self.text);
        self.selection = 0..end;
        cx.notify();
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selection.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.selected_slice().to_string()));
        }
    }

    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selection.is_empty() {
            let text = self.selected_slice().to_string();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.replace(None, "", cx);
        }
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = if self.multiline {
                text
            } else {
                text.replace(['\n', '\r'], " ")
            };
            self.replace(None, &text, cx);
        }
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
        self.marked_range.clone()
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.take().is_some() {
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range.or_else(|| self.marked_range.clone());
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
        let range = range
            .or_else(|| self.marked_range.clone())
            .unwrap_or(self.selection.clone());
        let start = range.start;
        let end = start + utf16_len(new_text);
        self.replace(Some(range), new_text, cx);
        self.marked_range = Some(start..end);
        if let Some(selected) = new_selected_range {
            self.selection = start + selected.start..start + selected.end;
        }
        cx.notify();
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
        if focused != self.focused {
            self.focused = focused;
            self.caret_visible = true;
        }
        let caret_shown = focused && self.caret_visible;
        // While an IME composition is active the marked span renders with an
        // underline (macOS/Windows convention) and takes precedence over the
        // selection highlight, which is usually collapsed inside it anyway.
        let marked = self.marked_range.clone();
        let (start_byte, end_byte) = if let Some(marked) = &marked {
            (
                byte_index(&self.text, marked.start),
                byte_index(&self.text, marked.end),
            )
        } else {
            (
                byte_index(&self.text, self.selection.start),
                byte_index(&self.text, self.selection.end),
            )
        };
        let before: SharedString = self.text[..start_byte].to_owned().into();
        let middle: SharedString = self.text[start_byte..end_byte].to_owned().into();
        let after: SharedString = self.text[end_byte..].to_owned().into();

        let mut field = div()
            .id("swiftleaf-text-field")
            .key_context("TextField")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                let focus = click_entity.read(cx).focus.clone();
                window.focus(&focus, cx);
            })
            .relative()
            .flex_1()
            .overflow_hidden()
            // Text fields need the I-beam and must opt out of any parent
            // window-drag region, otherwise clicks never reach the field.
            .cursor(CursorStyle::IBeam)
            .occlude()
            .rounded(px(6.0));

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

        let caret = || {
            div()
                .flex_none()
                .w(px(1.0))
                .h(px(14.0))
                .bg(self.palette.text)
        };
        if self.multiline {
            // Flow layout so wrapped lines grow the field inside its
            // scroll container instead of being clipped.
            // shortcut: no caret on wrapped multiline text, position it from
            // a shaped line if the settings.json editor needs one.
            field = field
                .w_full()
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
                .px(px(6.0))
                .py(px(6.0))
                .child(
                    div()
                        .text_xs()
                        .font_family("JetBrains Mono")
                        .text_color(text_color)
                        .child(display),
                );
        } else {
            let mut row = div()
                .absolute()
                .inset_0()
                .px(px(if self.bordered { 6.0 } else { 0.0 }))
                .flex()
                .items_center()
                .text_sm()
                .text_color(text_color);
            if empty {
                if caret_shown {
                    row = row.child(caret());
                }
                row = row.child(display);
            } else {
                row = row.child(before);
                if marked.is_some() {
                    // IME composition text: underline instead of selection fill.
                    row = row.child(div().flex_none().underline().child(middle));
                    if caret_shown {
                        row = row.child(caret());
                    }
                } else if !self.selection.is_empty() {
                    row = row.child(div().flex_none().bg(self.palette.selection).child(middle));
                } else if caret_shown {
                    row = row.child(caret());
                }
                row = row.child(after);
            }
            field = field.child(row);
        }
        field = field.child(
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
        );
        field
    }
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn prev_char_boundary(text: &str, index: usize) -> usize {
    let byte = byte_index(text, index);
    text[..byte]
        .chars()
        .next_back()
        .map_or(0, |ch| index - ch.len_utf16())
}

fn next_char_boundary(text: &str, index: usize) -> usize {
    let byte = byte_index(text, index);
    text[byte..]
        .chars()
        .next()
        .map_or(index, |ch| index + ch.len_utf16())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boundaries_step_one_char_across_utf16_widths() {
        let text = "a中🙂b";
        assert_eq!(prev_char_boundary(text, 5), 4);
        assert_eq!(prev_char_boundary(text, 4), 2);
        assert_eq!(prev_char_boundary(text, 2), 1);
        assert_eq!(prev_char_boundary(text, 1), 0);
        assert_eq!(prev_char_boundary(text, 0), 0);
        assert_eq!(next_char_boundary(text, 0), 1);
        assert_eq!(next_char_boundary(text, 1), 2);
        assert_eq!(next_char_boundary(text, 2), 4);
        assert_eq!(next_char_boundary(text, 4), 5);
        assert_eq!(next_char_boundary(text, 5), 5);
        assert_eq!(byte_index(text, 2), 4);
        assert_eq!(byte_index(text, 4), 8);
    }
}
