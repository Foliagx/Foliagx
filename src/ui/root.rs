use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

use gpui::{
    AnimationExt, App, AppContext, Context, ExternalPaths, FocusHandle, Focusable, FontFeatures,
    InteractiveElement, IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement,
    Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    UniformListScrollHandle, Window, div, px, uniform_list,
};
use swiftleaf::pdf::{PdfDocument, SearchHit};

use crate::{
    recent::{RecentFiles, config_dir},
    settings::Settings,
    theme::{Palette, Theme, Vibrancy},
};

use super::{
    annotation::AnnotationState,
    editor::Editor,
    extensions::{CommandStore, PanelStore, ThemeRegistry, ThemeStore},
    info::{InfoData, InfoFields, panel as info_panel},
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
                    let bar = div()
                        .absolute()
                        .top(px(8.0))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(super::annotation_toolbar::toolbar(
                            weak.clone(),
                            &self.annotation,
                            palette,
                        ));
                    Some(if self.settings.animations {
                        bar.with_animation(
                            "annotation-toolbar",
                            gpui::Animation::new(Duration::from_millis(150))
                                .with_easing(gpui::ease_out_quint()),
                            |el, delta| el.opacity(delta).mt(px((1.0 - delta) * -6.0)),
                        )
                        .into_any_element()
                    } else {
                        bar.into_any_element()
                    })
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
                let metadata = document.metadata().clone();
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
                vec![super::annotation_toolbar::text_input_panel(
                    self.annotation_text.clone(),
                    palette,
                )]
            } else {
                Vec::new()
            })
            .children(if let Some(error) = self.error.clone() {
                let toast = div()
                    .px(px(10.0))
                    .py(px(5.0))
                    .text_xs()
                    .text_color(palette.text)
                    .bg(palette.panel)
                    .border_1()
                    .border_color(palette.border)
                    .rounded(px(4.0))
                    .child(error);
                let toast: gpui::AnyElement = if self.settings.animations {
                    toast
                        .with_animation(
                            "error-toast",
                            gpui::Animation::new(Duration::from_millis(150))
                                .with_easing(gpui::ease_out_quint()),
                            |el, delta| el.opacity(delta).mt(px((1.0 - delta) * 4.0)),
                        )
                        .into_any_element()
                } else {
                    toast.into_any_element()
                };
                vec![
                    div()
                        .absolute()
                        .bottom(px(24.0))
                        .left(px(0.0))
                        .right(px(0.0))
                        .flex()
                        .justify_center()
                        .child(toast),
                ]
            } else {
                Vec::new()
            })
    }
}
