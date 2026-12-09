use super::{
    buttons::{icon_button, menu_button, nav_button, separator, window_control},
    controls::{APPEARANCE_BAR_WIDTH, BoundsCell, SliderKind, slider, tooltip_view},
    menu::{MenuEntry, panel},
    root::{Exit, FitMode, Root, ViewMode, tabular},
    text_selection::CursorTool,
};
use crate::{actions::*, theme::Palette};
use gpui::{
    Anchor, AnimationExt, AnyElement, Context, CursorStyle, InteractiveElement, IntoElement,
    MouseButton, ParentElement, StatefulInteractiveElement, Styled, Window, WindowControlArea, div,
    point, px, svg,
};
use std::{cell::RefCell, rc::Rc, time::Duration};
impl Root {
    pub(super) fn toolbar_menu_entries(&self) -> Vec<MenuEntry> {
        let has_doc = self.document.is_some();
        vec![
            MenuEntry::Section("View"),
            MenuEntry::item(
                "fit-page",
                "Fit Page",
                Some("Ctrl 1"),
                has_doc,
                self.fit_mode == FitMode::Page,
            ),
            MenuEntry::item(
                "fit-width",
                "Fit Width",
                Some("Ctrl 2"),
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
            MenuEntry::item("rotate", "Rotate Right", Some("Ctrl R"), has_doc, false),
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
            MenuEntry::item(
                "export",
                "Export Page",
                Some("Ctrl Shift E"),
                has_doc,
                false,
            ),
            MenuEntry::item("print", "Print", Some("Ctrl P"), has_doc, false),
            MenuEntry::Separator,
            MenuEntry::item("save", "Save", Some("Ctrl S"), has_doc, false),
            MenuEntry::item("save-as", "Save As", Some("Ctrl Shift S"), has_doc, false),
            MenuEntry::Separator,
            MenuEntry::Section("Tools"),
            MenuEntry::item(
                "text-tool",
                "Text Selection",
                Some("V"),
                has_doc,
                self.cursor_tool == CursorTool::Text,
            ),
            MenuEntry::item(
                "hand-tool",
                "Hand Tool",
                Some("H"),
                has_doc,
                self.cursor_tool == CursorTool::Hand,
            ),
            MenuEntry::item("recent", "Recent Files", None, true, self.show_recent),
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
            "toolbar" => self.set_toolbar_visible(!self.settings.show_toolbar, window, cx),
            "info" => self.toggle_info(&ToggleInfo, window, cx),
            "export" => self.export_page(&ExportPage, window, cx),
            "annotate" | "save" | "save-as" => self.annotation_menu_action(id, window, cx),
            "text-tool" => self.text_tool(&TextTool, window, cx),
            "hand-tool" => self.hand_tool(&HandTool, window, cx),
            "print" => self.print(&Print, window, cx),
            "recent" => {
                self.focus_root(window, cx);
                self.toggle_recent(cx);
            }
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
        // Silent frosted-glass toggle: never shows a selected/pressed state,
        // switching happens quietly without remounting or animating itself.
        let vibrancy = icon_button(
            weak,
            "vibrancy",
            "icons/vibrancy.svg",
            false,
            false,
            palette,
            "Transparency",
            |root, window, cx| root.toggle_vibrancy(&ToggleVibrancy, window, cx),
        );
        // Continuous light-to-dark bar, like a CSS filter percentage slider,
        // with a percent entry next to it for exact values.
        let bounds_cell: BoundsCell = Rc::new(RefCell::new(None));
        let bar_root = cx.weak_entity();
        let bar = div()
            .id("appearance-bar")
            .flex()
            .flex_none()
            .items_center()
            .px(px(4.0))
            .occlude()
            .cursor(CursorStyle::PointingHand)
            .tooltip(move |_, cx| tooltip_view("PDF Colors · Ctrl Alt D", palette, cx))
            .child(slider(
                bar_root,
                SliderKind::Appearance,
                self.appearance,
                palette,
                bounds_cell,
                APPEARANCE_BAR_WIDTH,
            ));
        let entry = div()
            .id("appearance-percent")
            .w(px(52.0))
            .h(px(20.0))
            .px(px(4.0))
            .flex()
            .items_center()
            .occlude()
            .rounded(px(5.0))
            .bg(palette.surface)
            .border_1()
            .border_color(palette.border)
            .text_xs()
            .font_features(tabular())
            .child(self.appearance_field.clone());
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .child(bar)
            .child(entry)
            .child(vibrancy)
            .into_any_element()
    }

    pub(super) fn toolbar_reveal(
        &mut self,
        cx: &mut Context<Self>,
        palette: Palette,
    ) -> impl IntoElement {
        let progress = self.toolbar_reveal_progress.clamp(0.0, 1.0);
        let height = 48.0 * progress;
        let bar: gpui::AnyElement = if progress > 0.0 {
            if self.toolbar_pinned_frame {
                self.top_bar(cx, palette).into_any_element()
            } else {
                self.floating_bar(cx, palette).into_any_element()
            }
        } else {
            div().into_any_element()
        };
        div()
            .id("toolbar-reveal")
            .flex_none()
            .w_full()
            .h(px(height))
            .overflow_hidden()
            .child(bar)
    }

    /// Opens or closes the hidden frame. The frame row and the window height
    /// grow by the same amount so the body keeps its size instead of being
    /// squeezed, and the window resize is stepped to play as an animation.
    pub(super) fn animate_toolbar_reveal(
        &mut self,
        expanded: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = if expanded { 1.0 } else { 0.0 };
        let start = self.toolbar_reveal_progress;
        if (start - target).abs() < f32::EPSILON {
            return;
        }
        self.toolbar_anim_generation = self.toolbar_anim_generation.wrapping_add(1);
        let generation = self.toolbar_anim_generation;
        let viewport = window.viewport_size();
        let base_hidden = f32::from(viewport.height) - 48.0 * start;

        if window.is_maximized() {
            self.toolbar_reveal_progress = target;
            self.toolbar_pinned_frame = self.settings.show_toolbar;
            cx.notify();
            return;
        }

        let width = viewport.width;
        let weak = cx.weak_entity();
        cx.spawn_in(window, async move |_, cx| {
            const STEPS: u32 = 10;
            let ease = gpui::ease_out_quint();
            for step in 1..=STEPS {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let progress = start + (target - start) * ease(step as f32 / STEPS as f32);
                let alive = weak
                    .update_in(cx, |root, window, cx| {
                        if root.toolbar_anim_generation != generation {
                            return false;
                        }
                        root.toolbar_reveal_progress = progress;
                        if !window.is_maximized() {
                            window.resize(gpui::size(width, px(base_hidden + 48.0 * progress)));
                        }
                        if step == STEPS {
                            root.toolbar_pinned_frame = root.settings.show_toolbar;
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    /// Reveals the hidden toolbar when the pointer is near the top edge and
    /// retracts it once the pointer leaves the strip. The window's resize
    /// border swallows the first few pixels, so the trigger sits below it
    /// instead of relying on hover inside a 6px in-client strip.
    pub(super) fn update_toolbar_reveal(
        &mut self,
        pointer_y: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.toolbar_pinned_frame {
            return;
        }
        let enter = pointer_y <= 24.0;
        let stay = self.toolbar_revealed && pointer_y <= 52.0;
        let revealed = enter || stay;
        if self.toolbar_revealed != revealed {
            self.toolbar_revealed = revealed;
            self.animate_toolbar_reveal(revealed, window, cx);
        }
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
            .h(px(48.0))
            .w_full()
            .flex()
            .items_center()
            .gap(px(4.0))
            .px(px(12.0))
            .border_b_1()
            .border_color(palette.border)
            .window_control_area(WindowControlArea::Drag)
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
            .child(self.settings_button(cx, palette))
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
        let bar = if palette.is_translucent() {
            bar
        } else {
            bar.bg(palette.panel)
        };
        if self.settings.animations {
            bar.with_animation(
                ("floating-toolbar", 0_u64),
                gpui::Animation::new(Duration::from_millis(140))
                    .with_easing(gpui::ease_out_quint()),
                |el, delta| el.opacity(delta),
            )
            .into_any_element()
        } else {
            bar.into_any_element()
        }
    }

    /// Settings entry directly on the toolbar, outside the overflow menu.
    pub(super) fn settings_button(
        &self,
        cx: &mut Context<Self>,
        palette: Palette,
    ) -> impl IntoElement {
        let weak = cx.weak_entity();
        icon_button(
            weak,
            "open-settings",
            "icons/settings.svg",
            false,
            false,
            palette,
            "Settings",
            |root, window, cx| root.toggle_settings(window, cx),
        )
    }

    pub(super) fn overflow_control(
        &mut self,
        cx: &mut Context<Self>,
        palette: Palette,
    ) -> impl IntoElement {
        let weak = cx.weak_entity();
        let open = self.open_menu == Some("overflow");
        let closing = !open && self.exit_closing(Exit::Menu);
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
            .children((open || closing).then(|| {
                panel(
                    weak,
                    "overflow",
                    entries,
                    Anchor::TopRight,
                    point(px(0.0), px(30.0)),
                    228.0,
                    palette,
                    animate,
                    closing,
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
            .gap(px(4.0))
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
                |root, window, cx| {
                    root.focus_root(window, cx);
                    root.toggle_recent(cx);
                },
            ))
            .child(icon_button(
                weak.clone(),
                "text-tool",
                "icons/text-select.svg",
                self.cursor_tool == CursorTool::Text,
                !has_doc,
                palette,
                "Text Selection · V",
                |root, window, cx| root.text_tool(&TextTool, window, cx),
            ))
            .child(icon_button(
                weak.clone(),
                "hand-tool",
                "icons/hand.svg",
                self.cursor_tool == CursorTool::Hand,
                !has_doc,
                palette,
                "Hand Tool · H",
                |root, window, cx| root.hand_tool(&HandTool, window, cx),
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
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
                .gap(px(4.0))
                .mr(px(6.0))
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
            .gap(px(4.0))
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
            .child(self.settings_button(cx, palette))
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

        let bar = div()
            .id("top-bar")
            .relative()
            .h(px(48.0))
            .w_full()
            .flex()
            .items_center()
            .px(px(12.0))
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
            .child(right);
        if palette.is_translucent() {
            bar
        } else {
            bar.bg(palette.panel)
        }
    }
}
