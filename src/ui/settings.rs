use std::time::Duration;

use gpui::{
    AnimationExt, AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, hsla, px,
};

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
    buttons::text_button,
    controls::{BoundsCell, CARD_PADDING, SliderKind, row_divider, section_shell},
    extensions::{CommandStore, PanelSection, PanelStore},
    menu::keycaps,
    root::Root,
};

const WATCH_INTERVAL: Duration = Duration::from_secs(1);

pub(super) const SETTINGS_KEYS: &str = "theme: dark | light | contrast\n\
vibrancy: opaque | transparent | blurred | mica\n\
vibrancy_opacity: 0.1 - 1.0\n\
font_family: system | plex-sans | plex-serif | jetbrains-mono\n\
font_size: 12 - 18\n\
accent: #rrggbb or empty for the theme default\n\
progress_bar: true | false\n\
animations: true | false\n\
thumbnail_width: 160 - 320\n\
info_width: 220 - 520\n\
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
        for (index, (name, keys)) in self.rows.iter().enumerate() {
            if index > 0 {
                section = section.child(row_divider(palette));
            }
            section = section.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .mx(px(-CARD_PADDING))
                    .px(px(CARD_PADDING))
                    .py(px(8.0))
                    .child(
                        div()
                            .text_sm()
                            .text_color(palette.text)
                            .truncate()
                            .child(name.clone()),
                    )
                    .child(keycaps(keys, palette)),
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
                    .child(format!("Foliagx {}", env!("CARGO_PKG_VERSION"))),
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
    /// Switches the visible settings category. Only the category content
    /// animates; the panel keeps its natural height and the window never
    /// resizes.
    pub(crate) fn select_settings_category(
        &mut self,
        category: SettingsCategory,
        _window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings_category == category {
            return;
        }
        self.settings_category = category;
        cx.notify();
    }

    pub(crate) fn toggle_settings(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if self.show_settings {
            self.close_settings(&CloseSettings, window, cx);
        } else {
            self.open_settings(window, cx);
        }
    }

    pub(crate) fn toggle_settings_action(
        &mut self,
        _: &crate::actions::ToggleSettings,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_settings(window, cx);
    }

    pub(crate) fn open_settings(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.show_settings = true;
        self.settings_closing = false;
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
        // Keep the overlay mounted for its exit animation.
        if self.settings.animations && !self.settings_closing {
            self.settings_closing = true;
            let weak = cx.weak_entity();
            cx.spawn(async move |_, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(140))
                    .await;
                let _ = weak.update(cx, |root, cx| {
                    root.settings_closing = false;
                    cx.notify();
                });
            })
            .detach();
        } else {
            self.settings_closing = false;
        }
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
            let font_changed = next.font_family != self.settings.font_family;
            self.settings = next;
            if font_changed {
                foliagx::pdf::invalidate_font_cache();
            }
            self.toolbar_pinned_frame = self.settings.show_toolbar;
            self.toolbar_reveal_progress = if self.settings.show_toolbar { 1.0 } else { 0.0 };
            self.theme = Theme::from_id(&self.settings.theme).unwrap_or(self.theme);
            self.vibrancy = Vibrancy::from_id(&self.settings.vibrancy).unwrap_or(self.vibrancy);
            self.appearance = self.settings.appearance();
            self.filter_appearance = self.appearance;
            if appearance_changed {
                self.pending_background_apply = true;
            }
            self.refresh_palette(cx);
            let seeded = self
                .settings
                .accent
                .clone()
                .unwrap_or_else(|| crate::theme::hex(self.palette.accent));
            self.accent_field
                .update(cx, |field, cx| field.set_text(seeded, cx));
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
            SliderKind::Appearance => {
                self.set_appearance(fraction, cx);
            }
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

    pub(crate) fn slider_drag_end(&mut self, cx: &mut Context<Self>) {
        if self.slider_drag.take().is_some() {
            self.filter_appearance = self.appearance;
            self.save_settings();
            cx.notify();
        }
    }

    pub(crate) fn set_vibrancy_opacity(&mut self, opacity: f32, cx: &mut Context<Self>) {
        let next = opacity.clamp(MIN_VIBRANCY_OPACITY, 1.0);
        if (next - self.settings.vibrancy_opacity).abs() > 0.005 {
            self.settings.vibrancy_opacity = next;
            if self.slider_drag.is_none() {
                self.save_settings();
            }
            self.refresh_palette(cx);
        }
    }

    pub(crate) fn set_thumbnail_width(&mut self, width: f32, cx: &mut Context<Self>) {
        let next = width.clamp(MIN_THUMBNAIL_WIDTH, MAX_THUMBNAIL_WIDTH);
        if (next - self.settings.thumbnail_width).abs() > 0.01 {
            self.settings.thumbnail_width = next;
            if self.slider_drag.is_none() {
                self.save_settings();
            }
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

    /// Continuous PDF content filter drag (0.0 = original, 1.0 = inverted).
    /// Only the rendered pages change 鈥?the app chrome keeps its theme.
    /// The tint applies live while the bar is dragged; the quantized cache
    /// key converts cached raw pages cheaply per tick.
    pub(crate) fn set_appearance(&mut self, t: f32, cx: &mut Context<Self>) {
        self.apply_appearance(t, true, cx);
    }

    /// `sync_field`: rewrite the percent entry (dragging the bar). While the
    /// user is typing, the text must never be rewritten or the caret reset.
    pub(crate) fn apply_appearance(&mut self, t: f32, sync_field: bool, cx: &mut Context<Self>) {
        let next = t.clamp(0.0, 1.0);
        if (next - self.appearance).abs() > 0.002 {
            self.appearance = next;
            self.settings.appearance = Some(next);
            // Pages re-tint while the bar moves, not only on release.
            self.filter_appearance = next;
            if self.slider_drag.is_none() {
                self.save_settings();
            }
            if sync_field {
                self.sync_appearance_field(cx);
            }
            cx.notify();
        }
    }

    /// Keep the percent entry next to the appearance bar in step with drags.
    pub(crate) fn sync_appearance_field(&mut self, cx: &mut Context<Self>) {
        let text = format!("{}%", (self.appearance * 100.0).round());
        self.appearance_field.update(cx, |field, cx| {
            if field.text() != text {
                field.set_text(text, cx);
            }
        });
    }

    /// Percent typed into the appearance bar entry ("50", "50%", "50 %").
    pub(crate) fn on_appearance_text_changed(&mut self, text: &str, cx: &mut Context<Self>) {
        let cleaned = text.trim().trim_end_matches('%').trim();
        if let Ok(value) = cleaned.parse::<f32>() {
            self.apply_appearance(value / 100.0, false, cx);
        }
    }

    /// Typed accent color; applied as soon as it is a complete hex value so
    /// the progress bar, sliders, and marks update while the user edits.
    pub(crate) fn on_accent_text_changed(&mut self, text: &str, cx: &mut Context<Self>) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            if self.settings.accent.take().is_some() {
                self.save_settings();
                self.refresh_palette(cx);
            }
            return;
        }
        let Some(color) = crate::theme::parse_hex(trimmed) else {
            return;
        };
        let hex = crate::theme::hex(color);
        if self.settings.accent.as_deref() != Some(hex.as_str()) {
            self.settings.accent = Some(hex);
            self.save_settings();
            self.refresh_palette(cx);
        }
    }

    pub(crate) fn reset_accent(&mut self, cx: &mut Context<Self>) {
        let changed = self.settings.accent.take().is_some();
        if changed {
            self.save_settings();
            self.refresh_palette(cx);
        }
        let default = crate::theme::hex(Palette::for_theme(self.theme).accent);
        self.accent_field
            .update(cx, |field, cx| field.set_text(default, cx));
    }

    pub(crate) fn open_json_editor(&mut self, cx: &mut Context<Self>) {
        let text = self.settings.serialize();
        self.json_field
            .update(cx, |field, cx| field.set_text(text, cx));
        self.show_json = true;
        self.json_closing = false;
        self.show_settings = false;
        self.open_menu = None;
        cx.notify();
    }

    pub(crate) fn close_json_editor(
        &mut self,
        _: &crate::actions::CloseSettings,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.show_json = false;
        window.focus(&self.focus.clone(), cx);
        if self.settings.animations && !self.json_closing {
            self.json_closing = true;
            let weak = cx.weak_entity();
            cx.spawn(async move |_, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(140))
                    .await;
                let _ = weak.update(cx, |root, cx| {
                    root.json_closing = false;
                    cx.notify();
                });
            })
            .detach();
        } else {
            self.json_closing = false;
        }
        cx.notify();
    }

    pub(crate) fn apply_json_editor(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let text = self.json_field.read(cx).text().to_string();
        if let Ok(next) = serde_json::from_str::<Settings>(&text) {
            let appearance_changed = next.vibrancy != self.settings.vibrancy;
            let font_changed = next.font_family != self.settings.font_family;
            self.settings = next;
            if font_changed {
                foliagx::pdf::invalidate_font_cache();
            }
            self.toolbar_pinned_frame = self.settings.show_toolbar;
            self.toolbar_reveal_progress = if self.settings.show_toolbar { 1.0 } else { 0.0 };
            self.theme = Theme::from_id(&self.settings.theme).unwrap_or(self.theme);
            self.vibrancy = Vibrancy::from_id(&self.settings.vibrancy).unwrap_or(self.vibrancy);
            self.appearance = self.settings.appearance();
            self.filter_appearance = self.appearance;
            self.last_settings_json = self.settings.serialize();
            self.settings.save();
            if appearance_changed {
                self.pending_background_apply = true;
            }
            self.refresh_palette(cx);
            self.close_json_editor(&crate::actions::CloseSettings, window, cx);
        } else {
            self.show_error("settings.json is not valid JSON", cx);
        }
    }

    /// Solid (never transparent) floating editor for settings.json. Runs in
    /// app so no external program has to be launched.
    pub(crate) fn json_overlay(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let animate = self.settings.animations && !self.json_closing;
        let closing = self.json_closing;
        let field = self.json_field.clone();
        let focus_field = self.json_field.clone();
        let close_root = cx.weak_entity();
        let apply_root = cx.weak_entity();
        let backdrop_root = cx.weak_entity();

        // The editor panel must be readable at all times: force full opacity
        // even when the rest of the window uses frosted translucency.
        let solid = palette.opaque_panel();
        let panel = div()
            .id("json-editor-panel")
            .key_context("Settings")
            .on_action(
                cx.listener(|root, _: &crate::actions::CloseSettings, window, cx| {
                    root.close_json_editor(&crate::actions::CloseSettings, window, cx)
                }),
            )
            .w(px(720.0))
            .h(px(560.0))
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .bg(solid)
            .border_1()
            .border_color(palette.border)
            .rounded(px(12.0))
            .shadow(vec![gpui::BoxShadow {
                color: hsla(0.0, 0.0, 0.0, 0.3),
                offset: gpui::point(px(0.0), px(16.0)),
                blur_radius: px(40.0),
                spread_radius: px(0.0),
            }])
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                let focus = focus_field.read(cx).focus_handle().clone();
                window.focus(&focus, cx);
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(palette.text)
                            .child("settings.json"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.muted)
                            .child("Edits apply on Apply"),
                    ),
            )
            .child(
                div()
                    .id("json-editor-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_scroll()
                    .child(field),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(text_button(
                        apply_root,
                        "apply-settings-json",
                        "Apply",
                        false,
                        palette,
                        "Apply and save settings.json",
                        |root, window, cx| root.apply_json_editor(window, cx),
                    ))
                    .child(text_button(
                        close_root,
                        "close-settings-json",
                        "Close",
                        false,
                        palette,
                        "Close without applying",
                        |root, window, cx| {
                            root.close_json_editor(&crate::actions::CloseSettings, window, cx)
                        },
                    )),
            );
        let panel: AnyElement = if animate {
            panel
                .with_animation(
                    "json-editor-appear",
                    gpui::Animation::new(Duration::from_millis(160))
                        .with_easing(gpui::ease_out_quint()),
                    |el, delta| el.mt(px((1.0 - delta) * 6.0)),
                )
                .into_any_element()
        } else {
            panel.into_any_element()
        };

        let overlay = div()
            .id("json-editor-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(hsla(0.0, 0.0, 0.0, 0.45))
            .occlude()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                let _ = backdrop_root.update(cx, |root, cx| {
                    root.close_json_editor(&crate::actions::CloseSettings, window, cx)
                });
            })
            .child(panel);
        if closing {
            overlay
                .with_animation(
                    "json-editor-exit",
                    gpui::Animation::new(Duration::from_millis(140))
                        .with_easing(gpui::ease_out_quint()),
                    |el, delta| el.mt(px(delta * 6.0)),
                )
                .into_any_element()
        } else {
            overlay.into_any_element()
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
            crate::apply_window_frame(window, vibrancy);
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
            .with_vibrancy(self.vibrancy, self.settings.vibrancy_opacity())
            .with_accent(self.settings.accent_color());
        let palette = self.palette;
        for field in [
            &self.search_field,
            &self.recent_search,
            &self.password_field,
            &self.page_field,
            &self.settings_search,
            &self.appearance_field,
            &self.accent_field,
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
