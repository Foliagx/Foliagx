use std::rc::Rc;

use gpui::{
    Anchor, Animation, AnimationExt, AnyElement, BoxShadow, Context, CursorStyle,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point,
    StatefulInteractiveElement, Styled, WeakEntity, Window, anchored, deferred, div,
    ease_out_quint, hsla, point, px, rgba,
};

use std::time::Duration;

use crate::theme::Palette;

use super::root::Root;

const ANIMATION_MS: u64 = 150;

#[derive(Clone, Debug)]
pub enum MenuEntry {
    Section(&'static str),
    Separator,
    Item {
        id: &'static str,
        label: &'static str,
        shortcut: Option<&'static str>,
        enabled: bool,
        selected: bool,
    },
}

impl MenuEntry {
    pub fn item(
        id: &'static str,
        label: &'static str,
        shortcut: Option<&'static str>,
        enabled: bool,
        selected: bool,
    ) -> Self {
        Self::Item {
            id,
            label,
            shortcut,
            enabled,
            selected,
        }
    }
}

const IS_MACOS: bool = cfg!(target_os = "macos");

fn split_keys(token: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    for (index, ch) in token.char_indices() {
        if ch == '-' {
            if current.is_empty() {
                if index > 0 {
                    parts.push("-".to_string());
                }
            } else {
                parts.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

fn mac_key(part: &str) -> String {
    match part.to_ascii_lowercase().as_str() {
        "cmd" | "command" | "super" | "meta" => "⌘".to_string(),
        "ctrl" | "control" => "⌘".to_string(),
        "alt" | "option" | "opt" => "⌥".to_string(),
        "shift" => "⇧".to_string(),
        "enter" | "return" => "↩".to_string(),
        "backspace" => "⌫".to_string(),
        "delete" => "⌦".to_string(),
        "escape" | "esc" => "⎋".to_string(),
        "tab" => "⇥".to_string(),
        "space" => "Space".to_string(),
        "pageup" => "⇞".to_string(),
        "pagedown" => "⇟".to_string(),
        "home" => "↖".to_string(),
        "end" => "↘".to_string(),
        "left" => "←".to_string(),
        "right" => "→".to_string(),
        "up" => "↑".to_string(),
        "down" => "↓".to_string(),
        other => other.to_uppercase(),
    }
}

fn windows_key(part: &str) -> String {
    match part.to_ascii_lowercase().as_str() {
        "ctrl" | "control" => "Ctrl".to_string(),
        "shift" => "Shift".to_string(),
        "alt" | "option" | "opt" => "Alt".to_string(),
        "cmd" | "command" | "super" | "meta" => "Win".to_string(),
        "enter" | "return" => "Enter".to_string(),
        "backspace" => "Backspace".to_string(),
        "delete" => "Del".to_string(),
        "escape" | "esc" => "Esc".to_string(),
        "pageup" => "PgUp".to_string(),
        "pagedown" => "PgDn".to_string(),
        "space" => "Space".to_string(),
        "tab" => "Tab".to_string(),
        other => other.to_uppercase(),
    }
}

/// Turns stored keymap notation (`ctrl-shift-t`) or menu labels
/// (`Ctrl Shift T`) into platform-appropriate groups of key labels. On macOS
/// a `cmd` alternative replaces the `ctrl` one and modifiers collapse into
/// glyphs; on Windows command-key alternatives are dropped entirely.
fn shortcut_groups(shortcut: &str) -> Vec<Vec<String>> {
    let groups: Vec<Vec<String>> = shortcut.split_whitespace().map(split_keys).collect();
    let has_primary = groups.iter().any(|parts| {
        parts.first().is_some_and(|part| {
            matches!(
                part.to_ascii_lowercase().as_str(),
                "cmd" | "command" | "super" | "meta"
            )
        })
    });
    groups
        .into_iter()
        .filter(|parts| {
            let Some(first) = parts.first() else {
                return false;
            };
            let first = first.to_ascii_lowercase();
            if IS_MACOS {
                !(has_primary && matches!(first.as_str(), "ctrl" | "control"))
            } else {
                !matches!(first.as_str(), "cmd" | "command" | "super" | "meta")
            }
        })
        .map(|parts| {
            if IS_MACOS {
                parts.iter().map(|part| mac_key(part)).collect()
            } else {
                parts.iter().map(|part| windows_key(part)).collect()
            }
        })
        .collect()
}

pub fn keycaps(shortcut: &str, palette: Palette) -> AnyElement {
    let mut row = div().flex().flex_none().items_center().gap(px(2.0));
    for parts in shortcut_groups(shortcut) {
        let label = if IS_MACOS {
            parts.concat()
        } else {
            parts.join("+")
        };
        row = row.child(
            div()
                .h(px(17.0))
                .min_w(px(18.0))
                .px(px(4.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.0))
                .bg(palette.surface)
                .border_1()
                .border_color(palette.border)
                .text_xs()
                .text_color(palette.muted)
                .font_features(super::root::tabular())
                .child(label),
        );
    }
    row.into_any_element()
}

type PickHandler = Rc<dyn Fn(&mut Root, &'static str, &mut Window, &mut Context<Root>)>;

#[allow(clippy::too_many_arguments)]
pub fn panel(
    root: WeakEntity<Root>,
    id: &'static str,
    entries: Vec<MenuEntry>,
    anchor: Anchor,
    offset: Point<Pixels>,
    width: f32,
    palette: Palette,
    animate: bool,
    closing: bool,
    on_pick: impl Fn(&mut Root, &'static str, &mut Window, &mut Context<Root>) + 'static,
) -> AnyElement {
    let on_pick: PickHandler = Rc::new(on_pick);
    let menu = div()
        .id(format!("popover-{id}"))
        .w(px(width))
        .p(px(6.0))
        .flex()
        .flex_col()
        .bg(palette.opaque_panel())
        .border_1()
        .border_color(palette.border)
        .rounded(px(10.0))
        .occlude()
        .shadow(vec![BoxShadow {
            color: hsla(0.0, 0.0, 0.0, 0.34),
            offset: point(px(0.0), px(12.0)),
            blur_radius: px(36.0),
            spread_radius: px(0.0),
        }])
        .children(entries.into_iter().map(|entry| {
            match entry {
                MenuEntry::Section(label) => div()
                    .px(px(10.0))
                    .pt(px(6.0))
                    .pb(px(4.0))
                    .text_xs()
                    .text_color(palette.muted)
                    .child(label)
                    .into_any_element(),
                MenuEntry::Separator => div()
                    .h(px(1.0))
                    .my(px(4.0))
                    .bg(palette.border)
                    .into_any_element(),
                MenuEntry::Item {
                    id,
                    label,
                    shortcut,
                    enabled,
                    selected,
                } => {
                    let item_root = root.clone();
                    let callback = on_pick.clone();
                    let item = div()
                        .id(format!("popover-{id}-{label}"))
                        .w_full()
                        .h(px(26.0))
                        .px(px(8.0))
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .rounded(px(6.0))
                        .text_sm()
                        .text_color(if enabled { palette.text } else { palette.muted })
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |style| {
                            if enabled {
                                style.bg(palette.hover_overlay)
                            } else {
                                style
                            }
                        })
                        .active(move |style| {
                            if enabled {
                                style.bg(palette.active_overlay)
                            } else {
                                style
                            }
                        })
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            if !enabled {
                                return;
                            }
                            let _ = item_root.update(cx, |root, cx| {
                                root.open_menu = None;
                                callback(root, id, window, cx);
                            });
                        })
                        .child(
                            div()
                                .w(px(12.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(div().w(px(5.0)).h(px(5.0)).rounded(px(2.5)).bg(
                                    if selected {
                                        palette.accent
                                    } else {
                                        rgba(0x00000000)
                                    },
                                )),
                        )
                        .child(div().flex_1().truncate().child(label))
                        .children(shortcut.map(|hint| keycaps(hint, palette)));
                    if animate {
                        item.with_animation(
                            format!("popover-item-{id}-{label}"),
                            Animation::new(Duration::from_millis(ANIMATION_MS))
                                .with_easing(ease_out_quint()),
                            |el, delta| {
                                el.opacity(0.25 + 0.75 * delta).ml(px((1.0 - delta) * -4.0))
                            },
                        )
                        .into_any_element()
                    } else {
                        item.into_any_element()
                    }
                }
            }
        }));

    let menu: AnyElement = if animate {
        menu.with_animation(
            format!(
                "popover-anim-{id}-{}",
                if closing { "exit" } else { "open" }
            ),
            Animation::new(Duration::from_millis(ANIMATION_MS)).with_easing(ease_out_quint()),
            move |el, delta| {
                let t = if closing { 1.0 - delta } else { delta };
                el.mt(px((1.0 - t) * -3.0)).opacity(0.25 + 0.75 * t)
            },
        )
        .into_any_element()
    } else {
        menu.into_any_element()
    };

    deferred(
        anchored()
            .anchor(anchor)
            .offset(offset)
            .snap_to_window_with_margin(px(8.0))
            .child(menu),
    )
    .priority(2)
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_literal_hyphen_key() {
        assert_eq!(split_keys("ctrl--"), vec!["ctrl", "-"]);
        assert_eq!(split_keys("cmd-shift-t"), vec!["cmd", "shift", "t"]);
    }

    #[test]
    fn primary_shortcut_follows_the_platform() {
        let groups = shortcut_groups("ctrl-o cmd-o");
        assert_eq!(groups.len(), 1);
        if IS_MACOS {
            assert_eq!(groups[0], vec!["⌘", "O"]);
        } else {
            assert_eq!(groups[0], vec!["Ctrl", "O"]);
        }
    }

    #[test]
    fn menu_labels_use_platform_modifiers() {
        let groups = shortcut_groups("Ctrl Shift T");
        if IS_MACOS {
            assert_eq!(groups, vec![vec!["⌘"], vec!["⇧"], vec!["T"]]);
        } else {
            assert_eq!(groups, vec![vec!["Ctrl"], vec!["Shift"], vec!["T"]]);
        }
    }

    #[test]
    fn items_keep_shortcut_enabled_and_selected_state() {
        let entry = MenuEntry::item("fit", "Fit Page", Some("Ctrl 1"), true, true);
        match entry {
            MenuEntry::Item {
                id,
                label,
                shortcut,
                enabled,
                selected,
            } => {
                assert_eq!(id, "fit");
                assert_eq!(label, "Fit Page");
                assert_eq!(shortcut, Some("Ctrl 1"));
                assert!(enabled);
                assert!(selected);
            }
            _ => panic!("expected item entry"),
        }
    }

    #[test]
    fn sections_and_separators_are_distinct_entries() {
        assert!(matches!(
            MenuEntry::Section("View"),
            MenuEntry::Section("View")
        ));
        assert!(matches!(MenuEntry::Separator, MenuEntry::Separator));
    }
}
