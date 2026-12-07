use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

use gpui::{
    Anchor, AnimationExt, App, AppContext, Context, CursorStyle, ExternalPaths, FocusHandle,
    Focusable, FontFeatures, InteractiveElement, IntoElement, MouseButton, MouseMoveEvent,
    MouseUpEvent, ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement,
    Styled, UniformListScrollHandle, Window, WindowControlArea, div, point, px, svg, uniform_list,
};
use swiftleaf::pdf::{PdfDocument, SearchHit};

use crate::{
    actions::*,
    recent::{RecentFiles, config_dir},
    settings::Settings,
    theme::{Palette, Theme, Vibrancy},
};

use super::{
    annotation::AnnotationState,
    buttons::{icon_button, menu_button, nav_button, separator, text_button, window_control},
    controls::tooltip_view,
    editor::Editor,
    extensions::{CommandStore, PanelStore, ThemeRegistry, ThemeStore},
    info::{InfoData, InfoFields, panel as info_panel},
    menu::{MenuEntry, panel},
    page_cache::PageCache,
    page_view::{PageViewData, SelectionRect, render_page_item},
    plugin::PluginStore,
    progress::TrackBounds,
    settings::{keybinding_rows, panel_registry},
    sidebar::{SidebarData, SidebarTab, render_sidebar},
    text_field::TextField,
};

const ERROR_DURATION: Duration = Duration::from_millis(2600);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ViewMode {
    Continuous,
    Single,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FitMode {
    None,
    Page,
    Width,
}

pub struct Root {
    pub(crate) focus: FocusHandle,
    pub(crate) document: Option<Arc<PdfDocument>>,
    pub(crate) path: Option<PathBuf>,
    pub(crate) pending_path: Option<PathBuf>,
    pub(crate) show_password: bool,
    pub(crate) show_recent: bool,
    pub(crate) show_sidebar: bool,
    pub(crate) show_search: bool,
    pub(crate) show_settings: bool,
    pub(crate) show_info: bool,
    pub(crate) info_fields: InfoFields,
    pub(crate) toolbar_revealed: bool,
    pub(crate) editor_visible: bool,
    pub(crate) editor: gpui::Entity<super::editor::Editor>,
    pub(crate) settings_focus: FocusHandle,
    pub(crate) settings_search: gpui::Entity<TextField>,
    pub(crate) settings_category: super::settings::SettingsCategory,
    pub(crate) slider_drag: Option<(super::controls::SliderKind, super::controls::BoundsCell)>,
    pub(crate) open_menu: Option<&'static str>,
    pub(crate) pending_background_apply: bool,
    pub(crate) last_settings_json: String,
    pub(crate) page_editing: bool,
    pub(crate) theme: Theme,
    pub(crate) vibrancy: Vibrancy,
    pub(crate) palette: Palette,
    pub(crate) settings: Settings,
    pub(crate) themes: ThemeStore,
    pub(crate) panels: PanelStore,
    pub(crate) zoom: f32,
    pub(crate) rotation: usize,
    pub(crate) mode: ViewMode,
    pub(crate) fit_mode: FitMode,
    pub(crate) sidebar_tab: SidebarTab,
    pub(crate) current_page: usize,
    pub(crate) prefetch_epoch: u64,
    pub(crate) error: Option<SharedString>,
    pub(crate) error_epoch: u64,
    pub(crate) cache: Arc<Mutex<PageCache>>,
    pub(crate) recent: RecentFiles,
    pub(crate) search_field: gpui::Entity<TextField>,
    pub(crate) recent_search: gpui::Entity<TextField>,
    pub(crate) recent_query: String,
    pub(crate) password_field: gpui::Entity<TextField>,
    pub(crate) page_field: gpui::Entity<TextField>,
    pub(crate) annotation: AnnotationState,
    pub(crate) annotation_text: gpui::Entity<TextField>,
    pub(crate) search_query: String,
    pub(crate) hits: Vec<SearchHit>,
    pub(crate) active_hit: Option<usize>,
    pub(crate) continuous_scroll: UniformListScrollHandle,
    pub(crate) single_scroll: ScrollHandle,
    pub(crate) thumb_scroll: UniformListScrollHandle,
    pub(crate) selection: Option<SelectionRect>,
    pub(crate) track_bounds: TrackBounds,
    pub(crate) scrollbar_drag: bool,
    pub(crate) scrollbar_hover: Option<f32>,
}

impl Root {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let settings = Settings::load();
        let theme = Theme::from_id(&settings.theme).unwrap_or_default();
        let vibrancy = Vibrancy::from_id(&settings.vibrancy).unwrap_or_default();
        let themes = super::extensions::ThemeStore::with_builtins();
        let palette = themes
            .palette_for(&settings.theme, vibrancy, settings.vibrancy_opacity())
            .unwrap_or_else(|| {
                Palette::for_theme(theme).with_vibrancy(vibrancy, settings.vibrancy_opacity())
            });
        let weak = cx.weak_entity();
        let editor_root = weak.clone();
        let editor = cx.new(|cx| {
            Editor::new(cx, palette, move |_, app| {
                let _ = editor_root.update(app, |_, cx| cx.notify());
            })
        });
        let search = weak.clone();
        let recent = weak.clone();
        let password = weak.clone();
        let page = weak.clone();
        let search_field = cx.new(|cx| {
            TextField::new(cx, palette, move |text, app| {
                let _ = search.update(app, |root, cx| root.on_search_changed(text, cx));
            })
        });
        let recent_search = cx.new(|cx| {
            TextField::new(cx, palette, move |text, app| {
                let _ = recent.update(app, |root, cx| root.on_recent_search_changed(text, cx));
            })
            .placeholder("Search recent files")
            .borderless()
        });
        let password_field = cx.new(|cx| {
            TextField::new(cx, palette, move |_, app| {
                let _ = password.update(app, |_, cx| cx.notify());
            })
        });
        let page_field = cx.new(|cx| {
            TextField::new(cx, palette, move |_, app| {
                let _ = page.update(app, |_, cx| cx.notify());
            })
        });
        let annotation = weak.clone();
        let annotation_text = cx.new(|cx| {
            TextField::new(cx, palette, move |_, app| {
                let _ = annotation.update(app, |_, cx| cx.notify());
            })
            .placeholder("Text")
        });
        let info_fields = InfoFields::new(cx, palette, weak.clone());
        let commands = CommandStore::with_builtins();
        let plugins = PluginStore::load_directory(&config_dir().join("plugins"));
        let mut plugin_names: Vec<String> = Vec::with_capacity(plugins.len());
        plugin_names.extend(
            plugins
                .plugins()
                .iter()
                .map(|plugin| format!("{} {}", plugin.name, plugin.version)),
        );
        let plugin_errors: Vec<String> = plugins.errors().iter().map(ToString::to_string).collect();
        let mut panels = panel_registry(plugin_names, plugin_errors);
        panels.register(Box::new(super::settings::KeybindingsSection {
            rows: keybinding_rows(&commands),
        }));
        let settings_focus = cx.focus_handle();
        let settings_search_weak = weak.clone();
        let settings_search = cx.new(|cx| {
            TextField::new(cx, palette, move |_, app| {
                let _ = settings_search_weak.update(app, |_, cx| cx.notify());
            })
        });
        let mut root = Self {
            focus: cx.focus_handle(),
            document: None,
            path: None,
            pending_path: None,
            show_password: false,
            show_recent: false,
            show_sidebar: false,
            show_search: false,
            show_settings: false,
            show_info: false,
            info_fields,
            toolbar_revealed: false,
            editor_visible: false,
            editor,
            settings_focus,
            settings_search,
            settings_category: super::settings::SettingsCategory::Appearance,
            slider_drag: None,
            open_menu: None,
            pending_background_apply: false,
            last_settings_json: String::new(),
            page_editing: false,
            theme,
            vibrancy,
            palette,
            settings,
            themes,
            panels,
            zoom: 1.0,
            rotation: 0,
            mode: ViewMode::Continuous,
            fit_mode: FitMode::None,
            sidebar_tab: SidebarTab::Outline,
            current_page: 0,
            prefetch_epoch: 0,
            error: None,
            error_epoch: 0,
            cache: Arc::new(Mutex::new(PageCache::new())),
            recent: RecentFiles::load(),
            search_field,
            recent_search,
            recent_query: String::new(),
            password_field,
            page_field,
            annotation: AnnotationState::default(),
            annotation_text,
            search_query: String::new(),
            hits: Vec::new(),
            active_hit: None,
            continuous_scroll: UniformListScrollHandle::new(),
            single_scroll: ScrollHandle::new(),
            thumb_scroll: UniformListScrollHandle::new(),
            selection: None,
            track_bounds: Rc::new(RefCell::new(None)),
            scrollbar_drag: false,
            scrollbar_hover: None,
        };
        root.spawn_settings_watcher(cx);
        root
    }

    pub(crate) fn input_focused(&self, window: &Window, cx: &App) -> bool {
        self.search_field.read(cx).focus_handle().is_focused(window)
            || self
                .recent_search
                .read(cx)
                .focus_handle()
                .is_focused(window)
            || self
                .password_field
                .read(cx)
                .focus_handle()
                .is_focused(window)
            || self.page_field.read(cx).focus_handle().is_focused(window)
            || self
                .annotation_text
                .read(cx)
                .focus_handle()
                .is_focused(window)
            || self.editor.read(cx).focus_handle().is_focused(window)
            || self
                .info_fields
                .all()
                .iter()
                .any(|field| field.read(cx).focus_handle().is_focused(window))
    }

    pub(crate) fn page_count(&self) -> usize {
        self.document.as_ref().map_or(0, |doc| doc.page_count())
    }

    pub(crate) fn render_scale(&self) -> f32 {
        self.zoom * 96.0 / 72.0
    }

    pub(crate) fn show_error(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.error_epoch += 1;
        let epoch = self.error_epoch;
        self.error = Some(SharedString::from(message.into()));
        let timer = cx.background_executor().timer(ERROR_DURATION);
        let weak = cx.weak_entity();
        cx.spawn(async move |_, app| {
            timer.await;
            let _ = weak.update(app, |root: &mut Root, cx| {
                if root.error_epoch == epoch {
                    root.error = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn set_zoom(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(0.1, 8.0);
        self.fit_mode = FitMode::None;
    }

    pub(crate) fn item_height(&self) -> f32 {
        let Some(document) = self.document.as_ref() else {
            return 400.0;
        };
        let scale = self.render_scale();
        let mut max_height = 200.0f32;
        for index in 0..document.page_count() {
            let page = document.page(index);
            let height = if self.rotation.is_multiple_of(2) {
                page.height * scale
            } else {
                page.width * scale
            };
            max_height = max_height.max(height);
        }
        max_height + 48.0
    }
}

impl Focusable for Root {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

pub(crate) fn tabular() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".to_string(), 1)]))
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        window.set_rem_size(px(self.settings.font_size()));
        if self.pending_background_apply {
            window.set_background_appearance(self.vibrancy.into());
            self.pending_background_apply = false;
        }
        let palette = self.palette;
        let has_doc = self.document.is_some();
        let page_count = self.page_count();
        if self.current_page >= page_count && page_count > 0 {
            self.current_page = page_count - 1;
        }
        if let Some(document) = self.document.as_ref() {
            document.set_view_focus(self.current_page);
        }
        let weak = cx.weak_entity();

        let mut root_element = div()
            .key_context("Swiftleaf")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(palette.background)
            .text_color(palette.text)
            .on_action(cx.listener(Self::open))
            .on_action(cx.listener(Self::search))
            .on_action(cx.listener(Self::zoom_in))
            .on_action(cx.listener(Self::zoom_out))
            .on_action(cx.listener(Self::reset_zoom))
            .on_action(cx.listener(Self::next_page))
            .on_action(cx.listener(Self::previous_page))
            .on_action(cx.listener(Self::first_page))
            .on_action(cx.listener(Self::last_page))
            .on_action(cx.listener(Self::goto_page))
            .on_action(cx.listener(Self::copy_page_text))
            .on_action(cx.listener(Self::toggle_theme))
            .on_action(cx.listener(Self::toggle_vibrancy))
            .on_action(cx.listener(Self::rotate))
            .on_action(cx.listener(Self::export_page))
            .on_action(cx.listener(Self::print))
            .on_action(cx.listener(Self::toggle_mode))
            .on_action(cx.listener(Self::fit_page))
            .on_action(cx.listener(Self::fit_width))
            .on_action(cx.listener(Self::next_hit))
            .on_action(cx.listener(Self::previous_hit))
            .on_action(cx.listener(Self::toggle_editor))
            .on_action(cx.listener(Self::toggle_toolbar))
            .on_action(cx.listener(Self::toggle_info))
            .on_action(cx.listener(Self::undo_annotation_action))
            .on_action(cx.listener(Self::redo_annotation_action))
            .on_action(cx.listener(Self::delete_annotation))
            .on_action(cx.listener(Self::confirm_annotation_text))
            .on_action(cx.listener(Self::cancel_annotation))
            .on_action(cx.listener(Self::save_document))
            .on_action(cx.listener(Self::save_document_as))
            .on_action(cx.listener(Self::open_tex))
            .on_drop::<ExternalPaths>(cx.listener(Self::on_drop))
            .on_mouse_move(cx.listener(|root, event: &MouseMoveEvent, _, cx| {
                if root.slider_drag.is_some() {
                    root.slider_drag_move(event.position.x, cx);
                } else if root.scrollbar_drag {
                    root.scrollbar_drag_move(event, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|root, _: &MouseUpEvent, _, cx| {
                    root.slider_drag_end();
                    root.scrollbar_drag_end(cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|root, _: &MouseUpEvent, _, cx| {
                    root.slider_drag_end();
                    root.scrollbar_drag_end(cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|root, _, _, cx| {
                    if root.open_menu.take().is_some() {
                        cx.notify();
                    }
                }),
            );

        if let Some(family) = self.settings.font_family_name() {
            root_element = root_element.font_family(family);
        }
        if self.settings.show_toolbar {
            root_element = root_element.child(self.top_bar(cx, palette));
        } else {
            root_element = root_element.child(self.toolbar_reveal(cx, palette));
        }

        if self.editor_visible {
            root_element = root_element.child(self.editor.clone());
        } else if has_doc {
            let view = PageViewData {
                root: weak.clone(),
                document: self.document.clone(),
                cache: self.cache.clone(),
                scale: self.render_scale(),
                rotation: self.rotation,
                theme: self.theme,
                palette,
                item_height: self.item_height(),
                hits: self.hits.clone(),
                active_hit: self.active_hit.map(|index| (self.hits[index].page, index)),
                show_label: false,
                current_page: self.current_page,
                annotations: self
                    .document
                    .as_ref()
                    .and_then(|doc| {
                        doc.annotations()
                            .lock()
                            .ok()
                            .map(|store| store.annotations().to_vec())
                    })
                    .unwrap_or_default(),
                annotation_draft: self.annotation.draft.clone(),
                annotation_selected: self.annotation.selected,
            };
            let item_height = view.item_height;
            let canvas_view = view.clone();
            let scroll_handle = self.active_scroll_handle();
            let selection_overlay = self.selection_overlay(scroll_handle);

            let scroll_area = match self.mode {
                ViewMode::Continuous => {
                    let list_view = view.clone();
                    let list = uniform_list("pages", page_count, move |range, window, cx| {
                        range
                            .map(|index| render_page_item(index, &list_view, window, cx))
                            .collect::<Vec<_>>()
                    })
                    .track_scroll(&self.continuous_scroll)
                    .w_full()
                    .h_full();
                    div()
                        .id("page-scroll-continuous")
                        .relative()
                        .size_full()
                        .overflow_scroll()
                        .on_scroll_wheel(cx.listener(Self::scroll_wheel))
                        .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                        .on_mouse_move(cx.listener(Self::mouse_move))
                        .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
                        .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
                        .children(selection_overlay)
                        .child(list)
                }
                ViewMode::Single => {
                    let page = render_page_item(self.current_page, &canvas_view, window, cx);
                    div()
                        .id("page-scroll-single")
                        .relative()
                        .size_full()
                        .overflow_scroll()
                        .track_scroll(&self.single_scroll)
                        .on_scroll_wheel(cx.listener(Self::scroll_wheel))
                        .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                        .on_mouse_move(cx.listener(Self::mouse_move))
                        .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
                        .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
                        .children(selection_overlay)
                        .child(
                            div()
                                .w_full()
                                .min_h(px(item_height))
                                .flex()
                                .justify_center()
                                .child(page),
                        )
                }
            };
            let annotation_bar: Option<gpui::AnyElement> =
                if self.annotation.is_active() || self.annotation.selected.is_some() {
                    Some(
                        div()
                            .absolute()
                            .top(px(8.0))
                            .left_0()
                            .right_0()
                            .flex()
                            .justify_center()
                            .child(super::annotation::toolbar(
                                weak.clone(),
                                &self.annotation,
                                palette,
                            ))
                            .into_any_element(),
                    )
                } else {
                    None
                };
            let page_area = div()
                .relative()
                .size_full()
                .child(scroll_area)
                .children(self.progress_overlay(cx, palette))
                .children(annotation_bar);

            let sidebar = SidebarData {
                root: weak.clone(),
                document: self.document.clone(),
                cache: self.cache.clone(),
                palette,
                theme: self.theme,
                rotation: self.rotation,
                active_page: self.current_page,
                thumb_scroll: self.thumb_scroll.clone(),
                sidebar_width: self.settings.thumbnail_width(),
                animate: self.settings.animations,
            };
            let show_sidebar = self.show_sidebar;
            let sidebar_el: Option<gpui::AnyElement> = if show_sidebar {
                let sidebar_width = sidebar.sidebar_width;
                let content = render_sidebar(&sidebar, self.sidebar_tab);
                Some(if self.settings.animations {
                    div()
                        .flex_none()
                        .w(px(sidebar_width))
                        .h_full()
                        .overflow_hidden()
                        .child(
                            div()
                                .w(px(sidebar_width))
                                .h_full()
                                .child(content)
                                .with_animation(
                                    "sidebar-slide",
                                    gpui::Animation::new(Duration::from_millis(180))
                                        .with_easing(gpui::ease_out_quint()),
                                    move |el, delta| {
                                        el.ml(px(-sidebar_width * (1.0 - delta)))
                                            .opacity(0.5 + 0.5 * delta)
                                    },
                                ),
                        )
                        .into_any_element()
                } else {
                    div()
                        .flex_none()
                        .w(px(sidebar_width))
                        .h_full()
                        .child(content)
                        .into_any_element()
                })
            } else {
                None
            };
            let info_el: Option<gpui::AnyElement> = if self.show_info && has_doc {
                let document = self.document.as_ref().expect("document present");
                let metadata = document
                    .metadata()
                    .lock()
                    .map(|value| value.clone())
                    .unwrap_or_default();
                Some(info_panel(InfoData {
                    fields: &self.info_fields,
                    metadata: &metadata,
                    page_count,
                    size: self
                        .path
                        .as_ref()
                        .and_then(|path| std::fs::metadata(path).ok())
                        .map(|meta| meta.len()),
                    encrypted: document.is_encrypted(),
                    width: self.settings.thumbnail_width(),
                    palette,
                    animate: self.settings.animations,
                }))
            } else {
                None
            };
            root_element = root_element.child(
                div()
                    .flex_1()
                    .flex()
                    .min_h(px(0.0))
                    .children(sidebar_el.into_iter().collect::<Vec<_>>())
                    .child(page_area)
                    .children(info_el.into_iter().collect::<Vec<_>>()),
            );
        } else {
            root_element = root_element.child(self.empty_state(cx, palette));
        }

        let recent_visible = self.show_recent;
        let recent_paths: Vec<PathBuf> = self.recent.paths().to_vec();
        let password_visible = self.show_password;
        let search_visible = self.show_search;

        root_element
            .children(if recent_visible {
                vec![self.recent_menu(cx, palette, recent_paths)]
            } else {
                Vec::new()
            })
            .children(if password_visible {
                vec![self.password_modal(cx, palette)]
            } else {
                Vec::new()
            })
            .children(if search_visible {
                vec![self.search_popover(cx, palette)]
            } else {
                Vec::new()
            })
            .children(if self.show_settings {
                vec![self.settings_overlay(cx).into_any_element()]
            } else {
                Vec::new()
            })
            .children(if self.annotation.text_anchor.is_some() {
                vec![super::annotation::text_input_panel(
                    self.annotation_text.clone(),
                    palette,
                )]
            } else {
                Vec::new()
            })
            .children(if let Some(error) = self.error.clone() {
                vec![
                    div()
                        .absolute()
                        .bottom(px(24.0))
                        .left(px(0.0))
                        .right(px(0.0))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .px(px(10.0))
                                .py(px(5.0))
                                .text_xs()
                                .text_color(palette.text)
                                .bg(palette.panel)
                                .border_1()
                                .border_color(palette.border)
                                .rounded(px(4.0))
                                .child(error),
                        ),
                ]
            } else {
                Vec::new()
            })
    }
}

impl Root {
    fn toolbar_menu_entries(&self) -> Vec<MenuEntry> {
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
            MenuEntry::Section("Appearance"),
            MenuEntry::item("theme", "Toggle Theme", Some("D"), true, false),
            MenuEntry::item(
                "vibrancy",
                "Transparency",
                None,
                true,
                self.vibrancy.is_translucent(),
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

    fn toolbar_menu_action(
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
            "theme" => self.toggle_theme(&ToggleTheme, window, cx),
            "vibrancy" => self.toggle_vibrancy(&ToggleVibrancy, window, cx),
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

    fn toolbar_reveal(&mut self, cx: &mut Context<Self>, palette: Palette) -> impl IntoElement {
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

    fn floating_bar(&mut self, cx: &mut Context<Self>, palette: Palette) -> impl IntoElement {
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

    fn overflow_control(&mut self, cx: &mut Context<Self>, palette: Palette) -> impl IntoElement {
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

    fn top_bar(&mut self, cx: &mut Context<Self>, palette: Palette) -> impl IntoElement {
        let weak = cx.weak_entity();
        let has_doc = self.document.is_some();
        let page_count = self.page_count();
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
                    .w(px(52.0))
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
                    .w(px(52.0))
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
                    .child(format!("{} of {}", self.current_page + 1, page_count))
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

    fn search_popover(&self, cx: &mut Context<Self>, palette: Palette) -> impl IntoElement {
        let weak = cx.weak_entity();
        div()
            .id("search-popover")
            .absolute()
            .top(px(52.0))
            .right(px(12.0))
            .w(px(280.0))
            .p(px(6.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .bg(palette.panel)
            .border_1()
            .border_color(palette.border)
            .rounded(px(4.0))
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
            ))
    }

    fn empty_state(&self, cx: &mut Context<Self>, palette: Palette) -> impl IntoElement {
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
            .rounded(px(4.0))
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
                            .rounded(px(4.0))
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
                    .rounded(px(4.0))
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
                    .rounded(px(4.0))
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
                        .on_click(move |_, _, app| {
                            let _ = row_root.update(app, |root, cx| {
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

    fn recent_menu(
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
            .p(px(4.0))
            .bg(palette.panel)
            .border_1()
            .border_color(palette.border)
            .rounded(px(4.0))
            .occlude();
        for path in paths {
            let root = weak.clone();
            let label = path.to_string_lossy().into_owned();
            menu = menu.child(
                div()
                    .id(format!("recent-{label}"))
                    .w_full()
                    .px(px(8.0))
                    .py(px(6.0))
                    .text_sm()
                    .rounded(px(4.0))
                    .truncate()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |style| style.bg(palette.hover_overlay))
                    .active(move |style| style.bg(palette.active_overlay))
                    .on_mouse_down(MouseButton::Left, move |_, _window, cx| {
                        let _ = root.update(cx, |root, cx| {
                            root.show_recent = false;
                            root.open_path(path.clone(), cx);
                        });
                    })
                    .child(label),
            );
        }
        menu
    }

    fn password_modal(&self, cx: &mut Context<Self>, palette: Palette) -> impl IntoElement {
        let weak = cx.weak_entity();
        let field = cx.listener(Self::confirm_password);
        let cancel = weak.clone();
        div()
            .id("password-modal")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::hsla(0.0, 0.0, 0.0, 0.6))
            .occlude()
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
                    .rounded(px(4.0))
                    .shadow(vec![gpui::BoxShadow {
                        color: gpui::hsla(0.0, 0.0, 0.0, 0.3),
                        offset: gpui::point(px(0.0), px(8.0)),
                        blur_radius: px(24.0),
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
                                |root, _, cx| {
                                    root.show_password = false;
                                    root.pending_path = None;
                                    cx.notify();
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
            )
    }
}
