use super::{
    buttons::{nav_button, text_button},
    controls::tooltip_view,
    root::{Exit, Root},
};
use crate::{actions::*, theme::Palette};
use gpui::{
    Animation, AnimationExt, AnyElement, Context, CursorStyle, InteractiveElement, IntoElement,
    MouseButton, ParentElement, StatefulInteractiveElement, Styled, div, ease_out_quint, px, svg,
};
use std::path::PathBuf;
use std::time::Duration;
impl Root {
    pub(super) fn search_popover(&self, cx: &mut Context<Self>, palette: Palette) -> AnyElement {
        let weak = cx.weak_entity();
        let popover = div()
            .id("search-popover")
            .absolute()
            .top(px(52.0))
            .right(px(12.0))
            .w(px(280.0))
            .p(px(8.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .bg(palette.opaque_panel())
            .border_1()
            .border_color(palette.border)
            .rounded(px(8.0))
            .occlude()
            .child(
                div()
                    .flex_1()
                    .key_context("SearchField")
                    .on_action(cx.listener(Self::confirm_search))
                    .on_action(cx.listener(Self::cancel_search))
                    .child(self.search_field.clone()),
            )
            .child(nav_button(
                weak.clone(),
                "prev-hit",
                "icons/chevron-left.svg",
                self.hits.is_empty(),
                palette,
                "Previous Match",
                |root, window, cx| root.previous_hit(&PreviousHit, window, cx),
            ))
            .child(nav_button(
                weak,
                "next-hit",
                "icons/chevron-right.svg",
                self.hits.is_empty(),
                palette,
                "Next Match",
                |root, window, cx| root.next_hit(&NextHit, window, cx),
            ));
        if self.settings.animations {
            let closing = self.exit_closing(Exit::Search);
            popover
                .with_animation(
                    if closing {
                        "search-popover-exit"
                    } else {
                        "search-popover"
                    },
                    Animation::new(Duration::from_millis(150)).with_easing(ease_out_quint()),
                    move |el, delta| {
                        let t = if closing { 1.0 - delta } else { delta };
                        el.mt(px((1.0 - t) * -4.0)).opacity(t)
                    },
                )
                .into_any_element()
        } else {
            popover.into_any_element()
        }
    }

    pub(super) fn empty_state(&self, cx: &mut Context<Self>, palette: Palette) -> impl IntoElement {
        let weak = cx.weak_entity();
        let all_recent = self.recent.paths();
        let has_recent = !all_recent.is_empty();
        let query = self.recent_query.trim().to_lowercase();
        let paths: Vec<PathBuf> = all_recent
            .iter()
            .filter(|path| {
                query.is_empty() || path.to_string_lossy().to_lowercase().contains(&query)
            })
            .cloned()
            .collect();

        let open_root = weak.clone();
        let open = div()
            .id("empty-open")
            .h(px(34.0))
            .px(px(14.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(palette.border)
            .text_sm()
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(palette.text)
            .cursor(CursorStyle::PointingHand)
            .occlude()
            .hover(move |style| style.bg(palette.hover_overlay))
            .active(move |style| style.bg(palette.active_overlay))
            .tooltip(move |_, cx| tooltip_view("Open PDF", palette, cx))
            .on_click(move |_, window, app| {
                let _ = open_root.update(app, |root, cx| root.open(&Open, window, cx));
            })
            .child(
                svg()
                    .path("icons/open.svg")
                    .w(px(15.0))
                    .h(px(15.0))
                    .text_color(palette.muted),
            )
            .child("Open PDF");

        let mut content = div()
            .w(px(620.0))
            .max_w_full()
            .flex()
            .flex_col()
            .gap(px(24.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(16.0))
                    .child(
                        div()
                            .w(px(64.0))
                            .h(px(64.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(palette.border)
                            .bg(palette.panel)
                            .child(
                                svg()
                                    .path("icons/leaf.svg")
                                    .w(px(30.0))
                                    .h(px(30.0))
                                    .text_color(palette.text),
                            ),
                    )
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(palette.text)
                            .child("Swiftleaf"),
                    )
                    .child(open),
            );

        if has_recent {
            content = content.child(
                div()
                    .w_full()
                    .h(px(38.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(10.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(palette.border)
                    .bg(palette.panel)
                    .child(
                        svg()
                            .path("icons/search.svg")
                            .w(px(15.0))
                            .h(px(15.0))
                            .text_color(palette.muted),
                    )
                    .child(self.recent_search.clone()),
            );

            let list: gpui::AnyElement = if paths.is_empty() {
                div()
                    .w_full()
                    .h(px(96.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(palette.muted)
                    .child("No matching files")
                    .into_any_element()
            } else {
                let mut list = div()
                    .id("empty-recent")
                    .w_full()
                    .max_h(px(320.0))
                    .flex()
                    .flex_col()
                    .overflow_scroll()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(palette.border)
                    .bg(palette.panel);

                let count = paths.len();
                for (index, path) in paths.iter().enumerate() {
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.to_string_lossy().into_owned());
                    let folder = path
                        .parent()
                        .filter(|parent| !parent.as_os_str().is_empty())
                        .map(|parent| parent.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let row_root = weak.clone();
                    let row_path = path.clone();
                    let mut row = div()
                        .id(format!("empty-recent-{index}"))
                        .w_full()
                        .h(px(52.0))
                        .flex_none()
                        .px(px(12.0))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |style| style.bg(palette.hover_overlay))
                        .active(move |style| style.bg(palette.active_overlay))
                        .on_click(move |_, window, app| {
                            let _ = row_root.update(app, |root, cx| {
                                root.focus_root(window, cx);
                                root.open_path(row_path.clone(), cx);
                            });
                        })
                        .child(
                            svg()
                                .path("icons/document.svg")
                                .w(px(16.0))
                                .h(px(16.0))
                                .text_color(palette.muted),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .truncate()
                                        .text_sm()
                                        .text_color(palette.text)
                                        .child(name),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_xs()
                                        .text_color(palette.muted)
                                        .child(folder),
                                ),
                        )
                        .child(
                            svg()
                                .path("icons/chevron-right.svg")
                                .w(px(14.0))
                                .h(px(14.0))
                                .text_color(palette.muted),
                        );
                    if index + 1 < count {
                        row = row.border_b_1().border_color(palette.border);
                    }
                    list = list.child(row);
                }
                list.into_any_element()
            };

            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .px(px(2.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .text_color(palette.muted)
                            .child("Recent")
                            .child(format!("{}", paths.len())),
                    )
                    .child(list),
            );
        }

        div()
            .id("empty-state")
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .items_center()
            .justify_center()
            .overflow_scroll()
            .py(px(32.0))
            .child(content)
    }

    pub(super) fn recent_menu(
        &self,
        cx: &mut Context<Self>,
        palette: Palette,
        paths: Vec<PathBuf>,
    ) -> impl IntoElement {
        let weak = cx.weak_entity();
        let mut menu = div()
            .id("recent-menu")
            .absolute()
            .top(px(52.0))
            .left(px(8.0))
            .w(px(380.0))
            .max_h(px(360.0))
            .overflow_scroll()
            .p(px(6.0))
            .bg(palette.opaque_panel())
            .border_1()
            .border_color(palette.border)
            .rounded(px(8.0))
            .occlude();
        for path in paths {
            let root = weak.clone();
            let label = path.to_string_lossy().into_owned();
            menu = menu.child(
                div()
                    .id(format!("recent-{label}"))
                    .w_full()
                    .px(px(10.0))
                    .py(px(7.0))
                    .text_sm()
                    .rounded(px(6.0))
                    .truncate()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |style| style.bg(palette.hover_overlay))
                    .active(move |style| style.bg(palette.active_overlay))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        let _ = root.update(cx, |root, cx| {
                            root.show_recent = false;
                            root.focus_root(window, cx);
                            root.open_path(path.clone(), cx);
                        });
                    })
                    .child(label),
            );
        }
        if self.settings.animations {
            let closing = self.exit_closing(Exit::Recent);
            menu.with_animation(
                if closing {
                    "recent-menu-exit"
                } else {
                    "recent-menu"
                },
                Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
                move |el, delta| {
                    let t = if closing { 1.0 - delta } else { delta };
                    el.mt(px((1.0 - t) * -4.0)).opacity(t)
                },
            )
            .into_any_element()
        } else {
            menu.into_any_element()
        }
    }

    pub(super) fn password_modal(
        &self,
        cx: &mut Context<Self>,
        palette: Palette,
    ) -> impl IntoElement {
        let weak = cx.weak_entity();
        let field = cx.listener(Self::confirm_password);
        let cancel = weak.clone();
        let modal = div()
            .id("password-modal")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::hsla(0.0, 0.0, 0.0, 0.6))
            .occlude()
            .on_mouse_down(MouseButton::Left, {
                let backdrop = weak.clone();
                move |_, window, cx| {
                    let _ = backdrop.update(cx, |root, cx| {
                        root.cancel_password(&CancelPassword, window, cx)
                    });
                }
            })
            .child(
                div()
                    .w(px(320.0))
                    .p(px(16.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .bg(palette.panel)
                    .border_1()
                    .border_color(palette.border)
                    .rounded(px(10.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .shadow(vec![gpui::BoxShadow {
                        color: gpui::hsla(0.0, 0.0, 0.0, 0.3),
                        offset: gpui::point(px(0.0), px(12.0)),
                        blur_radius: px(36.0),
                        spread_radius: px(0.0),
                    }])
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(palette.text)
                            .child("Password"),
                    )
                    .child(
                        div()
                            .h(px(30.0))
                            .key_context("PasswordField")
                            .on_action(field)
                            .on_action(cx.listener(Self::cancel_password))
                            .child(self.password_field.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.0))
                            .child(text_button(
                                cancel,
                                "cancel",
                                "Cancel",
                                false,
                                palette,
                                "Cancel",
                                |root, window, cx| {
                                    root.cancel_password(&CancelPassword, window, cx)
                                },
                            ))
                            .child(text_button(
                                weak.clone(),
                                "confirm-password",
                                "Open",
                                false,
                                palette,
                                "Open",
                                |root, window, cx| {
                                    root.confirm_password(&ConfirmPassword, window, cx)
                                },
                            )),
                    ),
            );
        if self.settings.animations {
            let closing = self.exit_closing(Exit::Password);
            modal
                .with_animation(
                    if closing {
                        "password-modal-exit"
                    } else {
                        "password-modal"
                    },
                    Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
                    move |el, delta| {
                        let t = if closing { 1.0 - delta } else { delta };
                        el.opacity(t)
                    },
                )
                .into_any_element()
        } else {
            modal.into_any_element()
        }
    }
}
