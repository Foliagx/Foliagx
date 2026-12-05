use std::cell::RefCell;
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, Context, CursorStyle, InteractiveElement, IntoElement,
    MouseButton, ParentElement, SharedString, StatefulInteractiveElement, Styled, div,
    ease_out_quint, hsla, px, rgba,
};

use crate::{
    actions::CloseSettings,
    recent::config_dir,
    settings::{
        FONT_JETBRAINS_MONO, FONT_PLEX_SANS, FONT_PLEX_SERIF, FONT_SYSTEM, MAX_FONT_SIZE,
        MAX_THUMBNAIL_WIDTH, MIN_FONT_SIZE, MIN_THUMBNAIL_WIDTH, MIN_VIBRANCY_OPACITY, Settings,
    },
    theme::{Palette, Theme, Vibrancy},
};

use super::{
    buttons::text_button,
    controls::{
        BoundsCell, SliderKind, option_row, section_shell, select_menu, slider, slider_value_label,
        switch_row,
    },
    extensions::{CommandStore, PanelSection, PanelStore, ThemeRegistry},
    root::Root,
};

const WATCH_INTERVAL: Duration = Duration::from_secs(1);

const SETTINGS_KEYS: &str = "theme: dark | light | contrast\n\
vibrancy: opaque | transparent | blurred | mica\n\
vibrancy_opacity: 0.1 - 1.0\n\
font_family: system | plex-sans | plex-serif | jetbrains-mono\n\
font_size: 12 - 18\n\
progress_bar: true | false\n\
animations: true | false\n\
thumbnail_width: 160 - 320\n\
restore_last_document: true | false\n\
last_document: path";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SettingsCategory {
    Appearance,
    Typography,
    Reading,
    Keybindings,
    Advanced,
    Plugins,
    About,
}

const CATEGORIES: [SettingsCategory; 7] = [
    SettingsCategory::Appearance,
    SettingsCategory::Typography,
    SettingsCategory::Reading,
    SettingsCategory::Keybindings,
    SettingsCategory::Advanced,
    SettingsCategory::Plugins,
    SettingsCategory::About,
];

impl SettingsCategory {
    fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Typography => "Typography",
            Self::Reading => "Reading",
            Self::Keybindings => "Keybindings",
            Self::Advanced => "Advanced",
            Self::Plugins => "Plugins",
            Self::About => "About",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Appearance => "appearance",
            Self::Typography => "typography",
            Self::Reading => "reading",
            Self::Keybindings => "keybindings",
            Self::Advanced => "advanced",
            Self::Plugins => "plugins",
            Self::About => "about",
        }
    }
}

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
                            .font_features(super::root::tabular())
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

pub(crate) struct PluginSection {
    names: Vec<String>,
    errors: Vec<String>,
}

impl PanelSection for PluginSection {
    fn id(&self) -> &'static str {
        "plugins"
    }

    fn title(&self) -> &'static str {
        "Plugins"
    }

    fn render(&self, palette: Palette) -> AnyElement {
        let mut section = section_shell(self.title(), palette);
        if self.names.is_empty() {
            section = section.child(
                div()
                    .text_sm()
                    .text_color(palette.text)
                    .child("No plugins loaded"),
            );
        } else {
            for name in &self.names {
                section =
                    section.child(div().text_sm().text_color(palette.text).child(name.clone()));
            }
        }
        for error in &self.errors {
            section = section.child(
                div()
                    .text_xs()
                    .text_color(palette.muted)
                    .child(error.clone()),
            );
        }
        section
            .child(
                div()
                    .text_xs()
                    .text_color(palette.muted)
                    .child("Manifest-only; dynamic loading is not enabled"),
            )
            .into_any_element()
    }
}

pub(crate) fn panel_registry(plugin_names: Vec<String>, plugin_errors: Vec<String>) -> PanelStore {
    let mut panels = PanelStore::default();
    panels.register(Box::new(AboutSection));
    panels.register(Box::new(PluginSection {
        names: plugin_names,
        errors: plugin_errors,
    }));
    panels
}

pub(crate) fn keybinding_rows(commands: &CommandStore) -> Vec<(SharedString, SharedString)> {
    let mut order: Vec<SharedString> = Vec::new();
    let mut keys: std::collections::HashMap<SharedString, Vec<&'static str>> =
        std::collections::HashMap::new();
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
        self.slider_drag = None;
        self.open_menu = None;
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }

    pub(crate) fn save_settings(&mut self) {
        self.last_settings_json = self.settings.serialize();
        self.settings.save();
    }

    pub(crate) fn reload_external_settings(&mut self, cx: &mut Context<Self>) -> bool {
        let text = std::fs::read_to_string(config_dir().join("settings.json")).unwrap_or_default();
        if text == self.last_settings_json {
            return false;
        }
        self.last_settings_json = text.clone();
        if let Ok(next) = serde_json::from_str::<Settings>(&text) {
            let appearance_changed = next.vibrancy != self.settings.vibrancy;
            self.settings = next;
            self.theme = Theme::from_id(&self.settings.theme).unwrap_or(self.theme);
            self.vibrancy = Vibrancy::from_id(&self.settings.vibrancy).unwrap_or(self.vibrancy);
            if appearance_changed {
                self.pending_background_apply = true;
            }
            self.refresh_palette(cx);
        }
        true
    }

    pub(crate) fn begin_slider_drag(
        &mut self,
        kind: SliderKind,
        bounds_cell: BoundsCell,
        x: gpui::Pixels,
        cx: &mut Context<Self>,
    ) {
        self.slider_drag = Some((kind, bounds_cell));
        self.slider_drag_move(x, cx);
    }

    pub(crate) fn slider_drag_move(&mut self, x: gpui::Pixels, cx: &mut Context<Self>) {
        let Some((kind, cell)) = &self.slider_drag else {
            return;
        };
        let Some(bounds) = *cell.borrow() else {
            return;
        };
        let width = bounds.size.width.as_f32().max(1.0);
        let fraction = ((x.as_f32() - bounds.origin.x.as_f32()) / width).clamp(0.0, 1.0);
        match kind {
            SliderKind::Opacity => {
                let value = MIN_VIBRANCY_OPACITY + fraction * (1.0 - MIN_VIBRANCY_OPACITY);
                self.set_vibrancy_opacity(value, cx);
            }
            SliderKind::ThumbnailWidth => {
                let value =
                    MIN_THUMBNAIL_WIDTH + fraction * (MAX_THUMBNAIL_WIDTH - MIN_THUMBNAIL_WIDTH);
                self.set_thumbnail_width(value, cx);
            }
        }
    }

    pub(crate) fn slider_drag_end(&mut self) {
        self.slider_drag = None;
    }

    pub(crate) fn open_settings_json(&mut self, cx: &mut Context<Self>) {
        let path = config_dir().join("settings.json");
        let result = std::thread::spawn(move || {
            #[cfg(target_os = "windows")]
            {
                Command::new("cmd")
                    .args(["/c", "start", ""])
                    .arg(&path)
                    .status()
                    .map(|_| ())
            }
            #[cfg(target_os = "macos")]
            {
                Command::new("open").arg(&path).status().map(|_| ())
            }
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            {
                Command::new("xdg-open").arg(&path).status().map(|_| ())
            }
        })
        .join();
        match result {
            Ok(Ok(())) => {}
            _ => self.show_error("Could not open settings.json", cx),
        }
    }

    pub(crate) fn set_vibrancy_opacity(&mut self, opacity: f32, cx: &mut Context<Self>) {
        let next = opacity.clamp(MIN_VIBRANCY_OPACITY, 1.0);
        if (next - self.settings.vibrancy_opacity).abs() > 0.005 {
            self.settings.vibrancy_opacity = next;
            self.save_settings();
            self.refresh_palette(cx);
        }
    }

    pub(crate) fn set_thumbnail_width(&mut self, width: f32, cx: &mut Context<Self>) {
        let next = width.clamp(MIN_THUMBNAIL_WIDTH, MAX_THUMBNAIL_WIDTH);
        if (next - self.settings.thumbnail_width).abs() > 0.01 {
            self.settings.thumbnail_width = next;
            self.save_settings();
            cx.notify();
        }
    }

    pub(crate) fn set_restore_last_document(&mut self, on: bool, cx: &mut Context<Self>) {
        self.settings.restore_last_document = on;
        self.save_settings();
        cx.notify();
    }

    pub(crate) fn set_theme_id(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if let Some(theme) = Theme::from_id(id) {
            self.theme = theme;
            self.settings.theme = id.to_string();
            self.save_settings();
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
            self.save_settings();
            window.set_background_appearance(vibrancy.into());
            self.refresh_palette(cx);
        }
    }

    pub(crate) fn set_font_family(&mut self, id: &'static str, cx: &mut Context<Self>) {
        self.settings.font_family = id.to_string();
        self.save_settings();
        cx.notify();
    }

    pub(crate) fn step_font_size(&mut self, delta: f32, cx: &mut Context<Self>) {
        let next = (self.settings.font_size() + delta).clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        if next != self.settings.font_size {
            self.settings.font_size = next;
            self.save_settings();
            cx.notify();
        }
    }

    pub(crate) fn set_progress_bar(&mut self, on: bool, cx: &mut Context<Self>) {
        self.settings.progress_bar = on;
        self.save_settings();
        cx.notify();
    }

    pub(crate) fn set_animations(&mut self, on: bool, cx: &mut Context<Self>) {
        self.settings.animations = on;
        self.save_settings();
        cx.notify();
    }

    pub(crate) fn refresh_palette(&mut self, cx: &mut Context<Self>) {
        self.palette = Palette::for_theme(self.theme)
            .with_vibrancy(self.vibrancy, self.settings.vibrancy_opacity());
        let palette = self.palette;
        for field in [
            &self.search_field,
            &self.recent_search,
            &self.password_field,
            &self.page_field,
            &self.settings_search,
        ] {
            field.update(cx, |field, cx| field.set_palette(palette, cx));
        }
        self.editor
            .update(cx, |editor, cx| editor.set_palette(palette, cx));
        cx.notify();
    }

    pub(crate) fn spawn_settings_watcher(&mut self, cx: &mut Context<Self>) {
        self.last_settings_json =
            std::fs::read_to_string(config_dir().join("settings.json")).unwrap_or_default();
        let weak = cx.weak_entity();
        cx.spawn(async move |_, app| {
            loop {
                app.background_executor().timer(WATCH_INTERVAL).await;
                let _ = weak.update(app, |root, cx| {
                    if root.reload_external_settings(cx) {
                        root.show_error("Settings reloaded from settings.json", cx);
                    }
                });
            }
        })
        .detach();
    }
}

impl Root {
    pub(crate) fn settings_overlay(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::for_theme(self.theme);
        let backdrop_root = cx.weak_entity();
        let query = self.settings_search.read(cx).text().to_lowercase();
        let searching = !query.is_empty();
        let active = self.settings_category;

        let mut content = div()
            .id("settings-content")
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .overflow_scroll()
            .pr(px(4.0));
        if searching {
            for category in CATEGORIES {
                let rows = self.category_rows(category, cx, palette, &query);
                if !rows.is_empty() {
                    content = content.child(section_shell(category.label(), palette));
                    for row in rows {
                        content = content.child(row);
                    }
                }
            }
        } else {
            for row in self.category_rows(active, cx, palette, "") {
                content = content.child(row);
            }
        }

        let mut nav = div().w(px(140.0)).flex().flex_col().gap(px(2.0));
        for category in CATEGORIES {
            let selected = !searching && category == active;
            let weak = cx.weak_entity();
            nav = nav.child(
                div()
                    .id(format!("settings-nav-{}", category.id()))
                    .w_full()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .text_sm()
                    .text_color(if selected {
                        palette.text
                    } else {
                        palette.muted
                    })
                    .cursor(CursorStyle::PointingHand)
                    .bg(if selected {
                        palette.selection
                    } else {
                        rgba(0x00000000)
                    })
                    .hover(move |style| {
                        if selected {
                            style
                        } else {
                            style.bg(palette.hover_overlay)
                        }
                    })
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        let _ = weak.update(cx, |root, cx| {
                            root.settings_category = category;
                            cx.notify();
                        });
                    })
                    .child(category.label()),
            );
        }

        let search_empty = self.settings_search.read(cx).text().is_empty();
        let mut search_box = div()
            .relative()
            .flex_1()
            .max_w(px(320.0))
            .child(self.settings_search.clone());
        if search_empty {
            search_box = search_box.child(
                div()
                    .absolute()
                    .top(px(5.0))
                    .left(px(8.0))
                    .text_xs()
                    .text_color(palette.muted)
                    .child("Search settings"),
            );
        }

        let animate = self.settings.animations;
        let panel = div()
            .id("settings-panel")
            .key_context("Settings")
            .track_focus(&self.settings_focus)
            .on_action(cx.listener(Self::close_settings))
            .w(px(700.0))
            .max_h(px(620.0))
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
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
                cx.stop_propagation();
                let _ = backdrop_root.update(cx, |root, cx| {
                    root.open_menu = None;
                    let focus = root.settings_focus.clone();
                    window.focus(&focus, cx);
                });
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(palette.text)
                            .child("Settings"),
                    )
                    .child(search_box),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.0))
                    .gap(px(12.0))
                    .child(nav)
                    .child(content),
            );
        let panel: AnyElement = if animate {
            panel
                .with_animation(
                    "settings-panel-appear",
                    Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
                    |el, delta| el.opacity(delta).mt(px((1.0 - delta) * 6.0)),
                )
                .into_any_element()
        } else {
            panel.into_any_element()
        };

        div()
            .id("settings-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(hsla(0.0, 0.0, 0.0, 0.35))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|root, _, window, cx| {
                    root.close_settings(&CloseSettings, window, cx);
                }),
            )
            .child(panel)
    }

    fn category_rows(
        &mut self,
        category: SettingsCategory,
        cx: &mut Context<Self>,
        palette: Palette,
        query: &str,
    ) -> Vec<AnyElement> {
        let included = |texts: &[&str]| {
            query.is_empty() || texts.iter().any(|text| text.to_lowercase().contains(query))
        };
        let weak = cx.weak_entity();
        match category {
            SettingsCategory::Appearance => {
                let mut rows = Vec::new();
                if included(&["Theme", "Color scheme for the interface."]) {
                    let options = self
                        .themes
                        .themes()
                        .iter()
                        .map(|entry| (entry.id, entry.label))
                        .collect();
                    let control = select_menu(
                        weak.clone(),
                        "theme",
                        options,
                        self.theme.id(),
                        self.open_menu == Some("theme"),
                        palette,
                        self.settings.animations,
                        |root, id, _, cx| root.set_theme_id(id, cx),
                    );
                    rows.push(
                        option_row("Theme", "Color scheme for the interface.", palette, control)
                            .into_any_element(),
                    );
                }
                if included(&[
                    "Animations",
                    "Animate panels, menus, switches, and the sidebar.",
                ]) {
                    let animate_root = cx.weak_entity();
                    let on = self.settings.animations;
                    rows.push(
                        switch_row(
                            "Animations",
                            "Animate panels, menus, switches, and the sidebar.",
                            on,
                            palette,
                            animate_root,
                            on,
                            |root, cx| root.set_animations(!root.settings.animations, cx),
                        )
                        .into_any_element(),
                    );
                }
                if included(&[
                    "Transparency",
                    "Window material: transparent, blurred, or mica.",
                ]) {
                    let options = vec![
                        ("opaque", "Opaque"),
                        ("transparent", "Transparent"),
                        ("blurred", "Blurred"),
                        ("mica", "Mica"),
                    ];
                    let control = select_menu(
                        weak.clone(),
                        "vibrancy",
                        options,
                        self.vibrancy.id(),
                        self.open_menu == Some("vibrancy"),
                        palette,
                        self.settings.animations,
                        |root, id, window, cx| root.set_vibrancy_id(id, window, cx),
                    );
                    rows.push(
                        option_row(
                            "Transparency",
                            "Window material: transparent, blurred, or mica.",
                            palette,
                            control,
                        )
                        .into_any_element(),
                    );
                }
                if included(&[
                    "Window opacity",
                    "Window transparency when transparent, blurred or mica is enabled.",
                ]) {
                    let opacity = self.settings.vibrancy_opacity();
                    let fraction = (opacity - MIN_VIBRANCY_OPACITY) / (1.0 - MIN_VIBRANCY_OPACITY);
                    let bounds_cell: BoundsCell = Rc::new(RefCell::new(None));
                    rows.push(
                        option_row(
                            "Window opacity",
                            "Window transparency when transparent, blurred or mica is enabled.",
                            palette,
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(slider(
                                    weak.clone(),
                                    SliderKind::Opacity,
                                    fraction,
                                    palette,
                                    bounds_cell,
                                ))
                                .child(slider_value_label(
                                    &format!("{:.0}%", opacity * 100.0),
                                    palette,
                                )),
                        )
                        .into_any_element(),
                    );
                }
                rows
            }
            SettingsCategory::Typography => {
                let mut rows = Vec::new();
                if included(&["Font", "UI typeface used across the interface."]) {
                    let options = vec![
                        (FONT_SYSTEM, "System"),
                        (FONT_PLEX_SANS, "Plex Sans"),
                        (FONT_PLEX_SERIF, "Plex Serif"),
                        (FONT_JETBRAINS_MONO, "JetBrains Mono"),
                    ];
                    let control = select_menu(
                        weak.clone(),
                        "font",
                        options,
                        &self.settings.font_family,
                        self.open_menu == Some("font"),
                        palette,
                        self.settings.animations,
                        |root, id, _, cx| root.set_font_family(id, cx),
                    );
                    rows.push(
                        option_row(
                            "Font",
                            "UI typeface used across the interface.",
                            palette,
                            control,
                        )
                        .into_any_element(),
                    );
                }
                if included(&["UI font size", "Base interface text size in pixels."]) {
                    let size = self.settings.font_size();
                    let size_root = cx.weak_entity();
                    rows.push(
                        option_row(
                            "UI font size",
                            "Base interface text size in pixels.",
                            palette,
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(text_button(
                                    size_root.clone(),
                                    "font-size-dec",
                                    "\u{2212}",
                                    size <= MIN_FONT_SIZE,
                                    palette,
                                    "Decrease font size",
                                    |root, _, cx| root.step_font_size(-1.0, cx),
                                ))
                                .child(
                                    div()
                                        .w(px(40.0))
                                        .text_xs()
                                        .font_features(super::root::tabular())
                                        .text_color(palette.text)
                                        .flex()
                                        .justify_center()
                                        .child(format!("{:.0} px", size)),
                                )
                                .child(text_button(
                                    size_root,
                                    "font-size-inc",
                                    "+",
                                    size >= MAX_FONT_SIZE,
                                    palette,
                                    "Increase font size",
                                    |root, _, cx| root.step_font_size(1.0, cx),
                                )),
                        )
                        .into_any_element(),
                    );
                }
                rows
            }
            SettingsCategory::Reading => {
                let mut rows = Vec::new();
                if included(&[
                    "Show scrollbar",
                    "Reading progress indicator on the right edge.",
                ]) {
                    let progress_root = cx.weak_entity();
                    let on = self.settings.progress_bar;
                    rows.push(
                        switch_row(
                            "Show scrollbar",
                            "Reading progress indicator on the right edge.",
                            on,
                            palette,
                            progress_root,
                            self.settings.animations,
                            |root, cx| root.set_progress_bar(!root.settings.progress_bar, cx),
                        )
                        .into_any_element(),
                    );
                }
                if included(&["Thumbnail width", "Sidebar width used for page thumbnails."]) {
                    let width = self.settings.thumbnail_width();
                    let fraction =
                        (width - MIN_THUMBNAIL_WIDTH) / (MAX_THUMBNAIL_WIDTH - MIN_THUMBNAIL_WIDTH);
                    let bounds_cell: BoundsCell = Rc::new(RefCell::new(None));
                    rows.push(
                        option_row(
                            "Thumbnail width",
                            "Sidebar width used for page thumbnails.",
                            palette,
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(slider(
                                    weak.clone(),
                                    SliderKind::ThumbnailWidth,
                                    fraction,
                                    palette,
                                    bounds_cell,
                                ))
                                .child(slider_value_label(&format!("{:.0} px", width), palette)),
                        )
                        .into_any_element(),
                    );
                }
                if included(&[
                    "Restore last document",
                    "Reopen the most recent PDF at startup.",
                ]) {
                    let restore_root = cx.weak_entity();
                    let on = self.settings.restore_last_document;
                    rows.push(
                        switch_row(
                            "Restore last document",
                            "Reopen the most recent PDF at startup.",
                            on,
                            palette,
                            restore_root,
                            self.settings.animations,
                            |root, cx| {
                                root.set_restore_last_document(
                                    !root.settings.restore_last_document,
                                    cx,
                                )
                            },
                        )
                        .into_any_element(),
                    );
                }
                rows
            }
            SettingsCategory::Keybindings => self
                .panels
                .sections()
                .iter()
                .filter(|section| section.id() == "keybindings")
                .map(|section| section.render(palette))
                .collect(),
            SettingsCategory::Advanced => {
                let mut rows = Vec::new();
                if included(&["Open settings.json", "Edit all settings as JSON."]) {
                    let json_root = cx.weak_entity();
                    rows.push(
                        option_row(
                            "Open settings.json",
                            "Edit all settings as JSON. Changes apply within a second.",
                            palette,
                            text_button(
                                json_root,
                                "open-settings-json",
                                "Open",
                                false,
                                palette,
                                "Open settings.json",
                                |root, _, cx| root.open_settings_json(cx),
                            ),
                        )
                        .into_any_element(),
                    );
                }
                if included(&["Available keys", "theme", "vibrancy", "font_family"]) {
                    rows.push(
                        div()
                            .w_full()
                            .py(px(8.0))
                            .border_b_1()
                            .border_color(palette.border)
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(palette.text)
                                    .child("Available keys"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family("JetBrains Mono")
                                    .text_color(palette.muted)
                                    .child(SETTINGS_KEYS),
                            )
                            .into_any_element(),
                    );
                }
                rows
            }
            SettingsCategory::Plugins => self
                .panels
                .sections()
                .iter()
                .filter(|section| section.id() == "plugins")
                .map(|section| section.render(palette))
                .collect(),
            SettingsCategory::About => self
                .panels
                .sections()
                .iter()
                .filter(|section| section.id() == "about")
                .map(|section| section.render(palette))
                .collect(),
        }
    }
}
