use std::collections::HashMap;

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, WeakEntity, div, hsla, px,
};

use crate::{
    actions::CloseSettings,
    settings::{
        FONT_JETBRAINS_MONO, FONT_PLEX_SANS, FONT_PLEX_SERIF, FONT_SYSTEM, MAX_FONT_SIZE,
        MIN_FONT_SIZE,
    },
    theme::{Palette, Theme, Vibrancy},
};

use super::{
    buttons::text_button,
    extensions::{CommandStore, PanelSection, PanelStore, ThemeRegistry},
    root::Root,
};

pub(crate) struct KeybindingsSection {
    pub(crate) rows: Vec<(SharedString, SharedString)>,
}

impl PanelSection for KeybindingsSection {
    fn id(&self) -> &'static str {
        "keybindings"
    }

    fn title(&self) -> &'static str {
        "Keybindings"
    }

    fn render(&self, palette: Palette) -> AnyElement {
        let mut section = section_shell(self.title(), palette);
        for (name, keys) in &self.rows {
            section = section.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .py(px(8.0))
                    .border_b_1()
                    .border_color(palette.border)
                    .child(
                        div()
                            .text_sm()
                            .text_color(palette.text)
                            .truncate()
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.muted)
                            .font_features(tabular())
                            .child(keys.clone()),
                    ),
            );
        }
        section.into_any_element()
    }
}

pub(crate) struct AboutSection;

impl PanelSection for AboutSection {
    fn id(&self) -> &'static str {
        "about"
    }

    fn title(&self) -> &'static str {
        "About"
    }

    fn render(&self, palette: Palette) -> AnyElement {
        section_shell(self.title(), palette)
            .child(
                div()
                    .text_sm()
                    .text_color(palette.text)
                    .child(format!("Swiftleaf {}", env!("CARGO_PKG_VERSION"))),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(palette.muted)
                    .child("Apache-2.0"),
            )
            .into_any_element()
    }
}

pub(crate) fn panel_registry() -> PanelStore {
    let mut panels = PanelStore::default();
    panels.register(Box::new(AboutSection));
    panels
}

pub(crate) fn keybinding_rows(commands: &CommandStore) -> Vec<(SharedString, SharedString)> {
    let mut order: Vec<SharedString> = Vec::new();
    let mut keys: HashMap<SharedString, Vec<&'static str>> = HashMap::new();
    for binding in commands.commands() {
        let name = binding.name();
        let entry = keys.entry(name.clone()).or_insert_with(|| {
            order.push(name.clone());
            Vec::new()
        });
        entry.push(binding.keymap);
    }
    order
        .into_iter()
        .map(|name| {
            let keymaps = keys.remove(&name).unwrap_or_default().join("  ");
            (name, SharedString::from(keymaps))
        })
        .collect()
}

fn tabular() -> gpui::FontFeatures {
    gpui::FontFeatures(std::sync::Arc::new(vec![("tnum".to_string(), 1)]))
}

const FONT_OPTIONS: [(&str, &str); 4] = [
    (FONT_SYSTEM, "System Default"),
    (FONT_PLEX_SANS, "Plex Sans"),
    (FONT_PLEX_SERIF, "Plex Serif"),
    (FONT_JETBRAINS_MONO, "JetBrains Mono"),
];

fn next_font_family(current: &str) -> &'static str {
    let index = FONT_OPTIONS
        .iter()
        .position(|(id, _)| *id == current)
        .unwrap_or(0);
    FONT_OPTIONS[(index + 1) % FONT_OPTIONS.len()].0
}

fn section_shell(title: &'static str, palette: Palette) -> gpui::Stateful<gpui::Div> {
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

fn inline_option(
    root: WeakEntity<Root>,
    id: &'static str,
    label: &'static str,
    selected: bool,
    palette: Palette,
    on_click: impl Fn(&mut Root, &mut gpui::Window, &mut Context<Root>) + 'static,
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
            gpui::rgba(0x00000000)
        }))
}

fn switch(on: bool, palette: Palette) -> impl IntoElement {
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

fn row_shell(label: &'static str, palette: Palette) -> gpui::Stateful<gpui::Div> {
    div()
        .id(format!("row-{}", label.replace(' ', "-")))
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .py(px(8.0))
        .border_b_1()
        .border_color(palette.border)
        .child(div().text_sm().text_color(palette.text).child(label))
}

impl Root {
    pub(crate) fn settings_overlay(
        &self,
        cx: &mut Context<Self>,
        palette: Palette,
    ) -> impl IntoElement {
        let backdrop_root = cx.weak_entity();
        let mut panel = div()
            .id("settings-panel")
            .key_context("Settings")
            .track_focus(&self.settings_focus)
            .on_action(cx.listener(Self::close_settings))
            .w(px(420.0))
            .max_h(px(620.0))
            .overflow_scroll()
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .bg(palette.panel)
            .border_1()
            .border_color(palette.border)
            .rounded(px(4.0))
            .shadow(vec![gpui::BoxShadow {
                color: hsla(0.0, 0.0, 0.0, 0.3),
                offset: gpui::point(px(0.0), px(8.0)),
                blur_radius: px(24.0),
                spread_radius: px(0.0),
            }])
            .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                let _ = backdrop_root.update(cx, |root, cx| {
                    let focus = root.settings_focus.clone();
                    window.focus(&focus, cx);
                });
            })
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(palette.text)
                    .child("Settings"),
            );

        panel = panel.child(self.appearance_section(cx, palette));
        panel = panel.child(self.typography_section(cx, palette));
        panel = panel.child(self.progress_section(cx, palette));
        for section in self.panels.sections() {
            panel = panel.child(section.render(palette));
        }

        div()
            .id("settings-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(hsla(0.0, 0.0, 0.0, 0.35))
            .occlude()
            .child(panel)
    }

    fn appearance_section(&self, cx: &mut Context<Self>, palette: Palette) -> AnyElement {
        let mut section = section_shell("Appearance", palette);
        let mut themes = div().flex().items_center().gap(px(12.0));
        for entry in self.themes.themes() {
            let weak = cx.weak_entity();
            let id = entry.id;
            themes = themes.child(inline_option(
                weak,
                id,
                entry.label,
                self.theme.id() == id,
                palette,
                |root, _, cx| root.set_theme_id(id, cx),
            ));
        }
        section = section.child(row_shell("Theme", palette).child(themes));

        let vibrancies: [(&'static str, &'static str); 3] = [
            ("opaque", "Opaque"),
            ("blurred", "Blurred"),
            ("mica", "Mica"),
        ];
        let mut vibrancy_row = div().flex().items_center().gap(px(12.0));
        for (id, label) in vibrancies {
            let weak = cx.weak_entity();
            vibrancy_row = vibrancy_row.child(inline_option(
                weak,
                id,
                label,
                self.vibrancy.id() == id,
                palette,
                |root, window, cx| root.set_vibrancy_id(id, window, cx),
            ));
        }
        section
            .child(row_shell("Vibrancy", palette).child(vibrancy_row))
            .into_any_element()
    }

    fn typography_section(&self, cx: &mut Context<Self>, palette: Palette) -> AnyElement {
        let mut section = section_shell("Typography", palette);
        let current = FONT_OPTIONS
            .iter()
            .find(|(id, _)| *id == self.settings.font_family)
            .unwrap_or(&FONT_OPTIONS[0]);
        let weak = cx.weak_entity();
        section = section.child(
            row_shell("Font", palette).child(
                div()
                    .id("font-cycle")
                    .text_sm()
                    .text_color(palette.accent)
                    .occlude()
                    .rounded(px(4.0))
                    .hover(move |style| style.bg(palette.hover_overlay))
                    .on_click(move |_, _, app| {
                        let _ = weak.update(app, |root, cx| {
                            let family = next_font_family(&root.settings.font_family);
                            root.set_font_family(family, cx);
                        });
                    })
                    .child(current.1),
            ),
        );

        let weak = cx.weak_entity();
        let size = self.settings.font_size();
        section = section.child(
            row_shell("UI font size", palette).child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(text_button(
                        weak.clone(),
                        "font-size-dec",
                        "\u{2212}",
                        size <= MIN_FONT_SIZE,
                        palette,
                        |root, _, cx| root.step_font_size(-1.0, cx),
                    ))
                    .child(
                        div()
                            .w(px(40.0))
                            .text_xs()
                            .text_color(palette.text)
                            .font_features(tabular())
                            .flex()
                            .justify_center()
                            .child(format!("{:.0} px", size)),
                    )
                    .child(text_button(
                        weak,
                        "font-size-inc",
                        "+",
                        size >= MAX_FONT_SIZE,
                        palette,
                        |root, _, cx| root.step_font_size(1.0, cx),
                    )),
            ),
        );
        section.into_any_element()
    }

    fn progress_section(&self, cx: &mut Context<Self>, palette: Palette) -> AnyElement {
        let weak = cx.weak_entity();
        let on = self.settings.progress_bar;
        section_shell("Progress", palette)
            .child(
                row_shell("Show scrollbar", palette)
                    .occlude()
                    .hover(move |style| style.bg(palette.hover_overlay))
                    .on_click(move |_, _, app| {
                        let _ = weak.update(app, |root, cx| root.set_progress_bar(!on, cx));
                    })
                    .child(switch(on, palette)),
            )
            .into_any_element()
    }
}

impl Root {
    pub(crate) fn toggle_settings(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if self.show_settings {
            self.close_settings(&CloseSettings, window, cx);
        } else {
            self.open_settings(window, cx);
        }
    }

    pub(crate) fn open_settings(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.show_settings = true;
        let focus = self.settings_focus.clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(crate) fn close_settings(
        &mut self,
        _: &CloseSettings,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.show_settings = false;
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }

    pub(crate) fn set_theme_id(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if let Some(theme) = Theme::from_id(id) {
            self.theme = theme;
            self.settings.theme = id.to_string();
            self.settings.save();
            self.refresh_palette(cx);
        }
    }

    pub(crate) fn set_vibrancy_id(
        &mut self,
        id: &'static str,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(vibrancy) = Vibrancy::from_id(id) {
            self.vibrancy = vibrancy;
            self.settings.vibrancy = id.to_string();
            self.settings.save();
            window.set_background_appearance(vibrancy.into());
            self.refresh_palette(cx);
        }
    }

    pub(crate) fn set_font_family(&mut self, id: &'static str, cx: &mut Context<Self>) {
        self.settings.font_family = id.to_string();
        self.settings.save();
        cx.notify();
    }

    pub(crate) fn step_font_size(&mut self, delta: f32, cx: &mut Context<Self>) {
        let next = (self.settings.font_size() + delta).clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        if next != self.settings.font_size {
            self.settings.font_size = next;
            self.settings.save();
            cx.notify();
        }
    }

    pub(crate) fn set_progress_bar(&mut self, on: bool, cx: &mut Context<Self>) {
        self.settings.progress_bar = on;
        self.settings.save();
        cx.notify();
    }

    pub(crate) fn refresh_palette(&mut self, cx: &mut Context<Self>) {
        self.palette = Palette::for_theme(self.theme).with_vibrancy(self.vibrancy);
        let palette = self.palette;
        for field in [&self.search_field, &self.password_field, &self.page_field] {
            field.update(cx, |field, cx| field.set_palette(palette, cx));
        }
        cx.notify();
    }
}
