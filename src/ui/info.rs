use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, AppContext, Context, Entity, IntoElement, ParentElement,
    SharedString, Styled, WeakEntity, Window, div, ease_out_quint, px,
};
use swiftleaf::pdf::metadata::Metadata;

use crate::actions::ToggleInfo;
use crate::theme::Palette;

use super::root::Root;
use super::text_field::TextField;

pub struct InfoFields {
    pub title: Entity<TextField>,
    pub author: Entity<TextField>,
    pub subject: Entity<TextField>,
    pub keywords: Entity<TextField>,
}

impl InfoFields {
    pub fn new(cx: &mut Context<Root>, palette: Palette, root: WeakEntity<Root>) -> Self {
        let mut field = |key: &'static str| {
            let weak = root.clone();
            cx.new(|cx| {
                TextField::new(cx, palette, move |text, app| {
                    let _ = weak.update(app, |root, cx| root.on_info_changed(key, text, cx));
                })
            })
        };
        Self {
            title: field("title"),
            author: field("author"),
            subject: field("subject"),
            keywords: field("keywords"),
        }
    }

    pub fn all(&self) -> [&Entity<TextField>; 4] {
        [&self.title, &self.author, &self.subject, &self.keywords]
    }
}

pub struct InfoData<'a> {
    pub fields: &'a InfoFields,
    pub metadata: &'a Metadata,
    pub page_count: usize,
    pub size: Option<u64>,
    pub encrypted: bool,
    pub width: f32,
    pub palette: Palette,
    pub animate: bool,
}

pub fn panel(data: InfoData<'_>) -> AnyElement {
    let InfoData {
        fields,
        metadata,
        page_count,
        size,
        encrypted,
        width,
        palette,
        animate,
    } = data;
    let mut content = div()
        .w(px(width))
        .h_full()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .p(px(12.0))
        .bg(palette.panel)
        .border_l_1()
        .border_color(palette.border);

    content = content
        .child(section_title("Document", palette))
        .child(labeled_field("Title", &fields.title, palette))
        .child(labeled_field("Author", &fields.author, palette))
        .child(labeled_field("Subject", &fields.subject, palette))
        .child(labeled_field("Keywords", &fields.keywords, palette))
        .child(div().h(px(1.0)).bg(palette.border))
        .child(section_title("File", palette));

    let size_label = size.map(|bytes| {
        if bytes >= 1024 * 1024 {
            format!("{:.1} MB", bytes as f32 / (1024.0 * 1024.0))
        } else {
            format!("{} KB", bytes / 1024)
        }
    });
    for (label, value) in [
        ("Pages", page_count.to_string()),
        ("Size", size_label.unwrap_or_else(|| "—".into())),
        ("Version", metadata.version.clone()),
        ("Encryption", if encrypted { "Yes" } else { "No" }.into()),
    ] {
        content = content.child(fact_row(label, &value, palette));
    }
    for (label, value) in [
        ("Creator", metadata.creator.as_str()),
        ("Producer", metadata.producer.as_str()),
        ("Created", metadata.creation.as_str()),
        ("Modified", metadata.modified.as_str()),
    ] {
        if !value.is_empty() {
            content = content.child(fact_row(label, value, palette));
        }
    }
    let content: AnyElement = if animate {
        content
            .with_animation(
                "info-slide",
                Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
                move |el, delta| el.ml(px(width * (1.0 - delta))).opacity(0.5 + 0.5 * delta),
            )
            .into_any_element()
    } else {
        content.into_any_element()
    };
    div()
        .flex_none()
        .w(px(width))
        .h_full()
        .overflow_hidden()
        .child(content)
        .into_any_element()
}

fn section_title(text: &'static str, palette: Palette) -> AnyElement {
    div()
        .text_xs()
        .text_color(palette.muted)
        .child(text)
        .into_any_element()
}

fn labeled_field(label: &'static str, field: &Entity<TextField>, palette: Palette) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(div().text_xs().text_color(palette.muted).child(label))
        .child(field.clone())
        .into_any_element()
}

fn fact_row(label: &'static str, value: &str, palette: Palette) -> AnyElement {
    div()
        .flex()
        .items_start()
        .gap(px(8.0))
        .text_xs()
        .child(
            div()
                .w(px(64.0))
                .flex_none()
                .text_color(palette.muted)
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_color(palette.text)
                .child(SharedString::from(value.to_string())),
        )
        .into_any_element()
}

impl Root {
    pub fn toggle_info(&mut self, _: &ToggleInfo, _window: &mut Window, cx: &mut Context<Self>) {
        self.show_info = !self.show_info;
        cx.notify();
    }

    pub(crate) fn on_info_changed(
        &mut self,
        key: &'static str,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = self.document.clone() else {
            return;
        };
        let changed = {
            let mut metadata = document.metadata().lock().expect("metadata lock");
            let field = match key {
                "title" => Some(&mut metadata.title),
                "author" => Some(&mut metadata.author),
                "subject" => Some(&mut metadata.subject),
                "keywords" => Some(&mut metadata.keywords),
                _ => None,
            };
            match field {
                Some(field) if field != text => {
                    *field = text.to_string();
                    true
                }
                _ => false,
            }
        };
        if changed {
            document.mark_metadata_dirty();
            self.schedule_annotation_save(cx);
        }
    }

    pub(crate) fn sync_info_fields(&mut self, cx: &mut Context<Self>) {
        let Some(document) = self.document.clone() else {
            return;
        };
        let metadata = document.metadata().lock().expect("metadata lock").clone();
        drop(document);
        let fields = [
            (&self.info_fields.title, metadata.title.as_str()),
            (&self.info_fields.author, metadata.author.as_str()),
            (&self.info_fields.subject, metadata.subject.as_str()),
            (&self.info_fields.keywords, metadata.keywords.as_str()),
        ];
        for (field, text) in fields {
            let field = field.clone();
            field.update(cx, |field, cx| field.set_text(text, cx));
        }
    }
}
