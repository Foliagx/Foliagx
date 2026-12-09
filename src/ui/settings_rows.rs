use super::{
    buttons::text_button,
    controls::{
        BoundsCell, CARD_PADDING, SliderKind, option_row, row_divider, section_shell, select_menu,
        slider, slider_value_label, switch_row,
    },
    extensions::ThemeRegistry,
    root::Root,
    settings::{CATEGORIES, SETTINGS_KEYS, SettingsCategory},
};
use crate::{
    actions::CloseSettings,
    settings::{
        FONT_JETBRAINS_MONO, FONT_PLEX_SANS, FONT_PLEX_SERIF, FONT_SYSTEM, MAX_FONT_SIZE,
        MAX_THUMBNAIL_WIDTH, MIN_FONT_SIZE, MIN_THUMBNAIL_WIDTH, MIN_VIBRANCY_OPACITY,
    },
    theme::Palette,
};
use gpui::{
    Animation, AnimationExt, AnyElement, Context, CursorStyle, InteractiveElement, IntoElement,
    MouseButton, ParentElement, StatefulInteractiveElement, Styled, div, ease_out_quint, hsla, px,
};
use std::{cell::RefCell, rc::Rc, time::Duration};
impl Root {
    pub(crate) fn settings_overlay(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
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
            .gap(px(14.0))
            .px(px(8.0));
        // Keybindings, plugins and about render their own section cards;
        // every other category's rows are wrapped in one here so the text
        // never touches the card edges.
        let push_rows = |content: gpui::Stateful<gpui::Div>,
                         category,
                         rows: Vec<AnyElement>|
         -> gpui::Stateful<gpui::Div> {
            if rows.is_empty() {
                return content;
            }
            if matches!(
                category,
                SettingsCategory::Keybindings | SettingsCategory::Plugins | SettingsCategory::About
            ) {
                let mut wrapper = div().flex().flex_col();
                for row in rows {
                    wrapper = wrapper.child(row);
                }
                content.child(wrapper)
            } else {
                let mut card = section_shell(category.label(), palette);
                for (index, row) in rows.into_iter().enumerate() {
                    if index > 0 {
                        card = card.child(row_divider(palette));
                    }
                    card = card.child(row);
                }
                content.child(card)
            }
        };
        if searching {
            for category in CATEGORIES {
                let rows = self.category_rows(category, cx, palette, &query);
                content = push_rows(content, category, rows);
            }
        } else {
            let rows = self.category_rows(active, cx, palette, "");
            content = push_rows(content, active, rows);
        }

        let content = content.with_animation(
            format!(
                "settings-content-{}",
                if searching {
                    "search".to_string()
                } else {
                    active.id().to_string()
                }
            ),
            Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
            |el, delta| el.opacity(delta).ml(px((1.0 - delta) * 8.0)),
        );

        let mut nav = div().w(px(140.0)).flex().flex_col().gap(px(2.0));
        for category in CATEGORIES {
            let selected = !searching && category == active;
            let weak = cx.weak_entity();
            nav = nav.child(
                div()
                    .id(format!("settings-nav-{}", category.id()))
                    .relative()
                    .w_full()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .text_sm()
                    .text_color(if selected {
                        palette.accent
                    } else {
                        palette.muted
                    })
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |style| {
                        if selected {
                            style
                        } else {
                            style.bg(palette.hover_overlay)
                        }
                    })
                    .children(if selected {
                        vec![
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(px(4.0))
                                .bg(palette.selection)
                                .with_animation(
                                    format!("settings-nav-selected-{}", category.id()),
                                    Animation::new(Duration::from_millis(160))
                                        .with_easing(ease_out_quint()),
                                    |el, delta| el.opacity(delta),
                                )
                                .into_any_element(),
                        ]
                    } else {
                        Vec::new()
                    })
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        let _ = weak.update(cx, |root, cx| {
                            root.select_settings_category(category, window, cx)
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

        let animate = self.settings.animations && !self.settings_closing;
        let panel = div()
            .id("settings-panel")
            .key_context("Settings")
            .track_focus(&self.settings_focus)
            .on_action(cx.listener(Self::close_settings))
            .flex_none()
            .w(px(700.0))
            .max_h(px(620.0))
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .bg(palette.opaque_panel())
            .border_1()
            .border_color(palette.border)
            .rounded(px(12.0))
            .shadow(vec![gpui::BoxShadow {
                color: hsla(0.0, 0.0, 0.0, 0.3),
                offset: gpui::point(px(0.0), px(16.0)),
                blur_radius: px(40.0),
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
                    |el, delta| el.mt(px((1.0 - delta) * 6.0)),
                )
                .into_any_element()
        } else {
            panel.into_any_element()
        };

        // Only the category content animates (keyed by category and wrapped
        // in `content.with_animation` above); the panel stays at its natural
        // height and the window is never resized.
        let measured: AnyElement = div()
            .w(px(700.0))
            .items_start()
            .child(panel)
            .into_any_element();

        let overlay = div()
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
            .child(measured);
        if self.settings_closing {
            overlay
                .with_animation(
                    "settings-exit",
                    Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
                    |el, delta| el.mt(px(delta * 6.0)),
                )
                .into_any_element()
        } else {
            overlay.into_any_element()
        }
    }

    pub(super) fn category_rows(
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
                    "Accent color",
                    "Highlight color for the progress bar, sliders, and selections.",
                ]) {
                    let accent_root = cx.weak_entity();
                    let control = div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .w(px(112.0))
                                .h(px(26.0))
                                .px(px(6.0))
                                .flex()
                                .items_center()
                                .rounded(px(4.0))
                                .border_1()
                                .border_color(palette.border)
                                .child(self.accent_field.clone()),
                        )
                        .child(
                            div()
                                .w(px(18.0))
                                .h(px(18.0))
                                .rounded(px(3.0))
                                .bg(palette.accent),
                        )
                        .child(text_button(
                            accent_root,
                            "accent-reset",
                            "Reset",
                            false,
                            palette,
                            "Use the theme's default accent",
                            |root, _, cx| root.reset_accent(cx),
                        ));
                    rows.push(
                        option_row(
                            "Accent color",
                            "Highlight color for the progress bar, sliders, and selections.",
                            palette,
                            control,
                        )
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
                    "Window material: opaque, blurred, or mica. Fully transparent is not offered.",
                ]) {
                    let options = vec![
                        ("opaque", "Opaque"),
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
                            "Window material: opaque, blurred, or mica.",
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
                                    140.0,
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
                                    140.0,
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
                if included(&["Edit settings.json", "Edit all settings as JSON."]) {
                    let json_root = cx.weak_entity();
                    rows.push(
                        option_row(
                            "Edit settings.json",
                            "Edit all settings in a floating editor. Changes apply on Apply.",
                            palette,
                            text_button(
                                json_root,
                                "edit-settings-json",
                                "Edit",
                                false,
                                palette,
                                "Open the settings.json editor",
                                |root, _, cx| root.open_json_editor(cx),
                            ),
                        )
                        .into_any_element(),
                    );
                }
                if included(&["Available keys", "theme", "vibrancy", "font_family"]) {
                    rows.push(
                        div()
                            .w_full()
                            .mx(px(-CARD_PADDING))
                            .px(px(CARD_PADDING))
                            .py(px(8.0))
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
