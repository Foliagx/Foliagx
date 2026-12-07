use super::{
    buttons::{icon_button, menu_button, nav_button, separator, window_control},
    controls::tooltip_view,
    menu::{MenuEntry, panel},
    root::{FitMode, Root, ViewMode, tabular},
};
use crate::{actions::*, theme::Palette};
use gpui::{
    Anchor, Animation, AnimationExt, AnyElement, Context, CursorStyle, InteractiveElement,
    IntoElement, MouseButton, ParentElement, StatefulInteractiveElement, Styled, Window,
    WindowControlArea, div, ease_out_quint, point, px, svg,
};
use std::time::Duration;
impl Root {
    pub(super) fn toolbar_menu_entries(&self) -> Vec<MenuEntry> {
        let has_doc = self.document.is_some();
        vec![
            MenuEntry::Section("View"),
            MenuEntry::item(
                "fit-page",
                "Fit Page",
                None,
                has_doc,
                self.fit_mode == FitMode::Page,
            ),
            MenuEntry::item(
                "fit-width",
                "Fit Width",
                None,
                has_doc,
                self.fit_mode == FitMode::Width,
            ),
            MenuEntry::item(
                "continuous",
                "Continuous",
                None,
                has_doc,
                self.mode == ViewMode::Continuous,
            ),
            MenuEntry::item(
                "single",
                "Single Page",
                None,
                has_doc,
                self.mode == ViewMode::Single,
            ),
            MenuEntry::item("rotate", "Rotate Right", None, has_doc, false),
            MenuEntry::item(
                "toolbar",
                if self.settings.show_toolbar {
                    "Hide Toolbar"
                } else {
                    "Show Toolbar"
                },
                Some("Ctrl Shift T"),
                true,
                false,
            ),
            MenuEntry::Separator,
            MenuEntry::Section("Document"),
            MenuEntry::item(
                "info",
                "Document Info",
                Some("Ctrl I"),
                has_doc,
                self.show_info,
            ),
            MenuEntry::item("export", "Export Page", None, has_doc, false),
            MenuEntry::item("print", "Print", None, has_doc, false),
            MenuEntry::Separator,
            MenuEntry::Section("Annotate"),
            MenuEntry::item(
                "annotate",
                if self.annotation.is_active() {
                    "End Annotating"
                } else {
                    "Annotate"
                },
                None,
                has_doc,
                self.annotation.is_active(),
            ),
            MenuEntry::item("save", "Save", Some("Ctrl S"), has_doc, false),
            MenuEntry::item("save-as", "Save As", Some("Ctrl Shift S"), has_doc, false),
            MenuEntry::Separator,
            MenuEntry::Section("Tools"),
            MenuEntry::item("recent", "Recent Files", None, true, self.show_recent),
            MenuEntry::item(
                "editor",
                "LaTeX Editor",
                Some("Ctrl Alt T"),
                true,
                self.editor_visible,
            ),
            MenuEntry::item("settings", "Settings", None, true, self.show_settings),
        ]
    }

    pub(super) fn toolbar_menu_action(
        &mut self,
        id: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            "fit-page" => self.fit_page(&FitPage, window, cx),
            "fit-width" => self.fit_width(&FitWidth, window, cx),
            "continuous" => {
                if self.mode != ViewMode::Continuous {
                    self.mode = ViewMode::Continuous;
                    cx.notify();
                }
            }
            "single" => {
                if self.mode != ViewMode::Single {
                    self.mode = ViewMode::Single;
                    cx.notify();
                }
            }
            "rotate" => self.rotate(&Rotate, window, cx),
            "toolbar" => self.set_toolbar_visible(!self.settings.show_toolbar, cx),
            "info" => self.toggle_info(&ToggleInfo, window, cx),
            "export" => self.export_page(&ExportPage, window, cx),
            "annotate" | "save" | "save-as" => self.annotation_menu_action(id, window, cx),
            "print" => self.print(&Print, window, cx),
            "recent" => {
                self.show_recent = !self.show_recent;
                cx.notify();
            }
            "editor" => self.toggle_editor(&ToggleEditor, window, cx),
            "settings" => self.toggle_settings(window, cx),
            _ => {}
        }
    }

    pub(super) fn appearance_control(
        &self,
        cx: &mut Context<Self>,
        palette: Palette,
    ) -> AnyElement {
        let weak = cx.weak_entity();
        let theme = icon_button(
            weak.clone(),
            "theme",
            "icons/theme.svg",
            false,
            false,
            palette,
            "Appearance · Ctrl Alt D",
            |root, window, cx| root.toggle_theme(&ToggleTheme, window, cx),
        );
        let vibrancy = icon_button(
            weak,
            "vibrancy",
            "icons/vibrancy.svg",
            self.vibrancy.is_translucent(),
            false,
            palette,
            "Transparency",
            |root, window, cx| root.toggle_vibrancy(&ToggleVibrancy, window, cx),
        );
        let row = div().flex().flex_none().items_center().gap(px(2.0));
        if !self.settings.animations {
            return row.child(theme).child(vibrancy).into_any_element();
        }
        row.child(div().child(theme).with_animation(
            format!("appearance-theme-{}", self.theme.id()),
            Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
            |el, delta| el.opacity(0.5 + 0.5 * delta).mt(px((1.0 - delta) * 3.0)),
        ))
        .child(div().child(vibrancy).with_animation(
            format!("appearance-vibrancy-{}", self.vibrancy.id()),
            Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
            |el, delta| el.opacity(0.5 + 0.5 * delta).mt(px((1.0 - delta) * 3.0)),
        ))
        .into_any_element()
    }

    pub(super) fn toolbar_reveal(
        &mut self,
        cx: &mut Context<Self>,
        palette: Palette,
    ) -> impl IntoElement {
        let revealed = self.toolbar_revealed || self.open_menu == Some("overflow");
        let height = if revealed { 46.0 } else { 6.0 };
        let bar: gpui::AnyElement = if revealed {
            self.floating_bar(cx, palette).into_any_element()
        } else {
            div().into_any_element()
        };
        div()
            .id("toolbar-reveal")
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .right(px(0.0))
            .h(px(height))
            .px(px(8.0))
            .flex()
            .justify_center()
            .on_hover(cx.listener(|root, hovered: &bool, _, cx| {
                if root.toolbar_revealed != *hovered {
                    root.toolbar_revealed = *hovered;
                    cx.notify();
                }
            }))
            .child(bar)
    }

    pub(super) fn floating_bar(
        &mut self,
        cx: &mut Context<Self>,
        palette: Palette,
    ) -> impl IntoElement {
        let file_name = self
            .path
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Swiftleaf".to_string());
        let bar = div()
            .id("floating-toolbar")
            .mt(px(6.0))
            .h(px(36.0))
            .w_full()
            .flex()
            .items_center()
            .gap(px(2.0))
            .px(px(6.0))
            .bg(palette.panel)
            .border_1()
            .border_color(palette.border)
            .rounded(px(4.0))
            .window_control_area(WindowControlArea::Drag)
            .shadow(vec![gpui::BoxShadow {
                color: gpui::hsla(0.0, 0.0, 0.0, 0.3),
                offset: point(px(0.0), px(4.0)),
                blur_radius: px(16.0),
                spread_radius: px(0.0),
            }])
            .on_mouse_down(MouseButton::Left, |event, window, cx| {
                if event.click_count == 2 {
                    window.zoom_window();
                    cx.stop_propagation();
                }
            })
            .child(
                svg()
                    .path("icons/leaf.svg")
                    .w(px(15.0))
                    .h(px(15.0))
                    .text_color(palette.muted),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(8.0))
                    .truncate()
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(palette.text)
                    .child(file_name),
            )
            .child(self.appearance_control(cx, palette))
            .child(self.overflow_control(cx, palette))
            .child(separator(palette))
            .child(window_control(
                "min",
                WindowControlArea::Min,
                "icons/minimize.svg",
                palette,
                "Minimize",
            ))
            .child(window_control(
                "max",
                WindowControlArea::Max,
                "icons/maximize.svg",
                palette,
                "Maximize",
            ))
            .child(window_control(
                "close",
                WindowControlArea::Close,
                "icons/close.svg",
                palette,
                "Close",
            ));
        if self.settings.animations {
            bar.with_animation(
                ("floating-toolbar", 0_u64),
                gpui::Animation::new(Duration::from_millis(140))
                    .with_easing(gpui::ease_out_quint()),
                |el, delta| el.opacity(delta).mt(px(6.0 - (1.0 - delta) * 4.0)),
            )
            .into_any_element()
        } else {
            bar.into_any_element()
        }
    }

    pub(super) fn overflow_control(
        &mut self,
        cx: &mut Context<Self>,
        palette: Palette,
    ) -> impl IntoElement {
        let weak = cx.weak_entity();
        let open = self.open_menu == Some("overflow");
        let entries = self.toolbar_menu_entries();
        let animate = self.settings.animations;
        div()
            .relative()
            .flex()
            .items_center()
            .child(menu_button(
                weak.clone(),
                "overflow",
                "icons/ellipsis.svg",
                open,
                false,
                palette,
                "More",
            ))
            .children(open.then(|| {
                panel(
                    weak,
                    "overflow",
                    entries,
                    Anchor::TopRight,
                    point(px(0.0), px(30.0)),
                    228.0,
                    palette,
                    animate,
                    |root, id, window, cx| root.toolbar_menu_action(id, window, cx),
                )
            }))
    }

    pub(super) fn top_bar(&mut self, cx: &mut Context<Self>, palette: Palette) -> impl IntoElement {
        let weak = cx.weak_entity();
        let has_doc = self.document.is_some();
        let file_name = self
            .path
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();

        let left = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.0))
            .child(icon_button(
                weak.clone(),
                "sidebar",
                "icons/sidebar.svg",
                self.show_sidebar && has_doc,
                !has_doc,
                palette,
                "Toggle Sidebar",
                |root, _, cx| root.toggle_sidebar(cx),
            ))
            .child(icon_button(
                weak.clone(),
                "open",
                "icons/open.svg",
                false,
                false,
                palette,
                "Open PDF",
                |root, window, cx| root.open(&Open, window, cx),
            ))
            .child(icon_button(
                weak.clone(),
                "recent",
                "icons/recent.svg",
                self.show_recent,
                false,
                palette,
                "Recent Files",
                |root, _, cx| {
                    root.show_recent = !root.show_recent;
                    cx.notify();
                },
            ));

        let center: gpui::AnyElement = if has_doc {
            div()
                .max_w_full()
                .truncate()
                .text_sm()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(palette.text)
                .child(file_name)
                .into_any_element()
        } else {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    svg()
                        .path("icons/leaf.svg")
                        .w(px(15.0))
                        .h(px(15.0))
                        .text_color(palette.muted),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(palette.muted)
                        .child("Swiftleaf"),
                )
                .into_any_element()
        };

        let zoom_label: gpui::AnyElement = if has_doc {
            let click_root = weak.clone();
            div()
                .id("zoom-label")
                .h(px(28.0))
                .px(px(6.0))
                .flex()
                .items_center()
                .rounded(px(4.0))
                .occlude()
                .cursor(CursorStyle::PointingHand)
                .text_xs()
                .text_color(palette.text)
                .font_features(tabular())
                .hover(move |style| style.bg(palette.hover_overlay))
                .active(move |style| style.bg(palette.active_overlay))
                .tooltip(move |_, cx| tooltip_view("Reset Zoom", palette, cx))
                .on_click(move |_, _, app| {
                    let _ = click_root.update(app, |root, cx| {
                        root.set_zoom(1.0);
                        cx.notify();
                    });
                })
                .child(format!("{:.0}%", self.zoom * 100.0))
                .into_any_element()
        } else {
            div()
                .h(px(28.0))
                .px(px(6.0))
                .flex()
                .items_center()
                .opacity(0.45)
                .text_xs()
                .font_features(tabular())
                .child(format!("{:.0}%", self.zoom * 100.0))
                .into_any_element()
        };

        let search_selected = self.show_search;

        let page_controls: gpui::AnyElement = if has_doc {
            let indicator: gpui::AnyElement = if self.page_editing {
                div()
                    .w(px(64.0))
                    .h(px(26.0))
                    .overflow_hidden()
                    .key_context("PageField")
                    .on_action(cx.listener(Self::confirm_page))
                    .on_action(cx.listener(Self::cancel_page_edit))
                    .child(self.page_field.clone())
                    .into_any_element()
            } else {
                let click_root = weak.clone();
                div()
                    .id("page-indicator")
                    .w(px(64.0))
                    .h(px(24.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .occlude()
                    .cursor(CursorStyle::PointingHand)
                    .text_xs()
                    .text_color(palette.text)
                    .font_features(tabular())
                    .hover(move |style| style.bg(palette.hover_overlay))
                    .tooltip(move |_, cx| tooltip_view("Go to Page", palette, cx))
                    .on_click(move |_, window, app| {
                        let _ = click_root.update(app, |root, cx| root.enter_page_edit(window, cx));
                    })
                    .child(format!("Page {}", self.current_page + 1))
                    .into_any_element()
            };
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .mr(px(4.0))
                .child(nav_button(
                    weak.clone(),
                    "prev-page",
                    "icons/chevron-left.svg",
                    false,
                    palette,
                    "Previous Page",
                    |root, window, cx| root.previous_page(&PreviousPage, window, cx),
                ))
                .child(indicator)
                .child(nav_button(
                    weak.clone(),
                    "next-page",
                    "icons/chevron-right.svg",
                    false,
                    palette,
                    "Next Page",
                    |root, window, cx| root.next_page(&NextPage, window, cx),
                ))
                .child(separator(palette))
                .into_any_element()
        } else {
            div().into_any_element()
        };

        let right = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.0))
            .ml_auto()
            .child(page_controls)
            .child(icon_button(
                weak.clone(),
                "zoom-out",
                "icons/zoom-out.svg",
                false,
                !has_doc,
                palette,
                "Zoom Out",
                |root, window, cx| root.zoom_out(&ZoomOut, window, cx),
            ))
            .child(zoom_label)
            .child(icon_button(
                weak.clone(),
                "zoom-in",
                "icons/zoom-in.svg",
                false,
                !has_doc,
                palette,
                "Zoom In",
                |root, window, cx| root.zoom_in(&ZoomIn, window, cx),
            ))
            .child(icon_button(
                weak.clone(),
                "search",
                "icons/search.svg",
                search_selected,
                !has_doc,
                palette,
                "Search",
                |root, window, cx| root.toggle_search(window, cx),
            ))
            .child(self.appearance_control(cx, palette))
            .child(self.overflow_control(cx, palette))
            .child(separator(palette))
            .child(window_control(
                "min",
                WindowControlArea::Min,
                "icons/minimize.svg",
                palette,
                "Minimize",
            ))
            .child(window_control(
                "max",
                WindowControlArea::Max,
                "icons/maximize.svg",
                palette,
                "Maximize",
            ))
            .child(window_control(
                "close",
                WindowControlArea::Close,
                "icons/close.svg",
                palette,
                "Close",
            ));

        div()
            .id("top-bar")
            .relative()
            .h(px(48.0))
            .w_full()
            .flex()
            .items_center()
            .px(px(8.0))
            .bg(palette.panel)
            .border_b_1()
            .border_color(palette.border)
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |event, window, cx| {
                if event.click_count == 2 {
                    window.zoom_window();
                    cx.stop_propagation();
                }
            })
            .child(left)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(8.0))
                    .child(center),
            )
            .child(right)
    }
}
