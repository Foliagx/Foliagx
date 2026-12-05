use std::ops::Range;
use std::path::PathBuf;

use gpui::{
    App, Bounds, Context, CursorStyle, ElementInputHandler, Entity, EntityInputHandler,
    FocusHandle, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Render,
    SharedString, StatefulInteractiveElement, Styled, UTF16Selection, Window, canvas, div, font,
    px, size,
};
use swiftleaf::latex::{CompileError, TextBuffer, TokenKind, command_completions, tokenize};

use crate::{
    actions::{
        EditorBackspace, EditorCompile, EditorComplete, EditorDelete, EditorDown, EditorLeft,
        EditorRight, EditorUp,
    },
    theme::Palette,
};

type OnChange = Box<dyn Fn(&str, &mut App) + 'static>;

pub struct Editor {
    buffer: TextBuffer,
    focus: FocusHandle,
    selection: Range<usize>,
    palette: Palette,
    path: Option<PathBuf>,
    errors: Vec<CompileError>,
    on_change: OnChange,
}

impl Editor {
    pub fn new(
        cx: &mut Context<Self>,
        palette: Palette,
        on_change: impl Fn(&str, &mut App) + 'static,
    ) -> Self {
        Self {
            buffer: TextBuffer::new(),
            focus: cx.focus_handle(),
            selection: 0..0,
            palette,
            path: None,
            errors: Vec::new(),
            on_change: Box::new(on_change),
        }
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn set_palette(&mut self, palette: Palette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn set_text(&mut self, text: &str, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.buffer = TextBuffer::from_text(text);
        self.path = path;
        self.selection = utf16_len(text)..utf16_len(text);
        cx.notify();
    }

    pub fn set_errors(&mut self, errors: Vec<CompileError>, cx: &mut Context<Self>) {
        self.errors = errors;
        cx.notify();
    }

    pub fn backspace(&mut self, _: &EditorBackspace, _window: &mut Window, cx: &mut Context<Self>) {
        if self.selection.is_empty() {
            let offset = byte_index(self.buffer.text(), self.selection.start);
            let Some(start) = self.buffer.text()[..offset]
                .char_indices()
                .next_back()
                .map(|(i, _)| i)
            else {
                return;
            };
            let _ = self.buffer.remove(start, offset);
            self.selection =
                utf16_len(&self.buffer.text()[..start])..utf16_len(&self.buffer.text()[..start]);
        } else {
            self.replace(Some(self.selection.clone()), "");
        }
        self.changed(cx);
    }

    pub fn delete(&mut self, _: &EditorDelete, _window: &mut Window, cx: &mut Context<Self>) {
        if self.selection.is_empty() {
            let offset = byte_index(self.buffer.text(), self.selection.end);
            let Some(character) = self.buffer.text()[offset..].chars().next() else {
                return;
            };
            let _ = self.buffer.remove(offset, offset + character.len_utf8());
        } else {
            self.replace(Some(self.selection.clone()), "");
        }
        self.changed(cx);
    }

    pub fn move_left(&mut self, _: &EditorLeft, _window: &mut Window, cx: &mut Context<Self>) {
        if self.selection.start > 0 {
            let position = self.selection.start - 1;
            self.selection = position..position;
            cx.notify();
        }
    }

    pub fn move_right(&mut self, _: &EditorRight, _window: &mut Window, cx: &mut Context<Self>) {
        let length = utf16_len(self.buffer.text());
        if self.selection.end < length {
            let position = self.selection.end + 1;
            self.selection = position..position;
            cx.notify();
        }
    }

    pub fn move_up(&mut self, _: &EditorUp, _window: &mut Window, cx: &mut Context<Self>) {
        let offset = byte_index(self.buffer.text(), self.selection.start);
        let Some((line, column)) = self.buffer.line_and_column(offset) else {
            return;
        };
        if line == 0 {
            return;
        }
        if let Some(previous) = self.buffer.line_start(line - 1) {
            let target =
                (previous + column).min(self.buffer.line_end(line - 1).unwrap_or(previous));
            let position = utf16_len(&self.buffer.text()[..target]);
            self.selection = position..position;
            cx.notify();
        }
    }

    pub fn move_down(&mut self, _: &EditorDown, _window: &mut Window, cx: &mut Context<Self>) {
        let offset = byte_index(self.buffer.text(), self.selection.start);
        let Some((line, column)) = self.buffer.line_and_column(offset) else {
            return;
        };
        if line + 1 >= self.buffer.line_count() {
            return;
        }
        if let Some(next) = self.buffer.line_start(line + 1) {
            let target = (next + column).min(self.buffer.line_end(line + 1).unwrap_or(next));
            let position = utf16_len(&self.buffer.text()[..target]);
            self.selection = position..position;
            cx.notify();
        }
    }

    pub fn complete(&mut self, _: &EditorComplete, _window: &mut Window, cx: &mut Context<Self>) {
        let caret = byte_index(self.buffer.text(), self.selection.end);
        let prefix_start = self.buffer.text()[..caret].rfind('\\').unwrap_or(caret);
        let prefix = &self.buffer.text()[prefix_start..caret];
        let Some(completion) = command_completions(prefix).into_iter().next() else {
            return;
        };
        let _ = self.buffer.remove(prefix_start, caret);
        let _ = self.buffer.insert(prefix_start, &completion.snippet);
        let position = utf16_len(&self.buffer.text()[..prefix_start + completion.snippet.len()]);
        self.selection = position..position;
        self.changed(cx);
    }

    pub fn compile(&mut self, _: &EditorCompile, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            return;
        };
        let output = path.parent().unwrap_or(std::path::Path::new("."));
        match swiftleaf::latex::compile("pdflatex", &path, output) {
            Ok(result) => self.set_errors(result.errors, cx),
            Err(err) => self.set_errors(
                vec![CompileError {
                    file: path.to_string_lossy().into_owned(),
                    line: 0,
                    message: err.to_string(),
                }],
                cx,
            ),
        }
    }

    fn replace(&mut self, range: Option<Range<usize>>, new_text: &str) {
        let range = range.unwrap_or(self.selection.clone());
        let start = byte_index(self.buffer.text(), range.start);
        let end = byte_index(self.buffer.text(), range.end);
        if self.buffer.remove(start, end).is_err() {
            return;
        }
        if self.buffer.insert(start, new_text).is_err() {
            return;
        }
        let position = utf16_len(&self.buffer.text()[..start + new_text.len()]);
        self.selection = position..position;
    }

    fn changed(&self, cx: &mut Context<Self>) {
        let text = self.buffer.text().to_string();
        (self.on_change)(&text, cx);
        cx.notify();
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let text = self.buffer.text();
        let start = byte_index(text, range.start);
        let end = byte_index(text, range.end);
        *adjusted_range = Some(range);
        Some(text.get(start..end)?.to_string())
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
        self.replace(range, text);
        self.changed(cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace(range, new_text);
        if let Some(range) = new_selected_range {
            self.selection = range;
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

impl Render for Editor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity: Entity<Self> = cx.entity();
        let focus = self.focus.clone();
        let click_entity = entity.clone();
        let palette = self.palette;
        let text = self.buffer.text().to_string();
        let mut lines = div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .font(font("JetBrains Mono"))
            .text_sm();
        for (index, line) in text.lines().enumerate() {
            let mut row = div().flex().gap(px(8.0)).h(px(18.0));
            row = row.child(
                div()
                    .w(px(32.0))
                    .text_right()
                    .text_color(palette.muted)
                    .child(SharedString::from(format!("{}", index + 1))),
            );
            let mut content = div().flex().whitespace_nowrap();
            for token in tokenize(line) {
                let color = match token.kind {
                    TokenKind::Command | TokenKind::Environment => palette.accent,
                    TokenKind::Comment => palette.muted,
                    TokenKind::Math => palette.text,
                    TokenKind::Brace | TokenKind::Text => palette.text,
                };
                content = content.child(
                    div()
                        .text_color(color)
                        .child(SharedString::from(line[token.start..token.end].to_string())),
                );
            }
            lines = lines.child(row.child(content));
        }
        if self.errors.is_empty() {
            lines = lines.child(
                div()
                    .pl(px(40.0))
                    .text_xs()
                    .text_color(palette.muted)
                    .child("No compile errors"),
            );
        } else {
            for error in &self.errors {
                lines = lines.child(
                    div()
                        .pl(px(40.0))
                        .text_xs()
                        .text_color(palette.text)
                        .child(format!("{}:{} {}", error.file, error.line, error.message)),
                );
            }
        }

        div()
            .id("latex-editor")
            .key_context("Editor")
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                let focus = click_entity.read(cx).focus.clone();
                window.focus(&focus, cx);
            })
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::move_left))
            .on_action(cx.listener(Self::move_right))
            .on_action(cx.listener(Self::move_up))
            .on_action(cx.listener(Self::move_down))
            .on_action(cx.listener(Self::complete))
            .on_action(cx.listener(Self::compile))
            .relative()
            .size_full()
            .overflow_scroll()
            .bg(palette.background)
            .cursor(CursorStyle::IBeam)
            .p(px(12.0))
            .child(lines)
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
    for (index, character) in text.char_indices() {
        if units >= utf16_index {
            return index;
        }
        units += character.len_utf16();
    }
    text.len()
}
