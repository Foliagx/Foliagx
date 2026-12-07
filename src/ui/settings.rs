use std::process::Command;
use std::time::Duration;

use gpui::{AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, div, px};

use crate::{
    actions::CloseSettings,
    recent::config_dir,
    settings::{
        MAX_FONT_SIZE, MAX_THUMBNAIL_WIDTH, MIN_FONT_SIZE, MIN_THUMBNAIL_WIDTH,
        MIN_VIBRANCY_OPACITY, Settings,
    },
    theme::{Palette, Theme, Vibrancy},
};

use super::{
    controls::{BoundsCell, SliderKind, section_shell},
    extensions::{CommandStore, PanelSection, PanelStore},
    root::Root,
};

const WATCH_INTERVAL: Duration = Duration::from_secs(1);

pub(super) const SETTINGS_KEYS: &str = "theme: dark | light | contrast\n\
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

pub(super) const CATEGORIES: [SettingsCategory; 7] = [
    SettingsCategory::Appearance,
    SettingsCategory::Typography,
    SettingsCategory::Reading,
    SettingsCategory::Keybindings,
    SettingsCategory::Advanced,
    SettingsCategory::Plugins,
    SettingsCategory::About,
];

impl SettingsCategory {
    pub(super) fn label(self) -> &'static str {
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

    pub(super) fn id(self) -> &'static str {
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
