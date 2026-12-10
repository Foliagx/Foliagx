use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

use gpui::{
    AnimationExt, App, AppContext, Context, CursorStyle, DispatchPhase, ExternalPaths, FocusHandle,
    Focusable, FontFeatures, InteractiveElement, IntoElement, MouseButton, MouseMoveEvent,
    MouseUpEvent, ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement,
    Styled, UniformListScrollHandle, Window, canvas, div, px, uniform_list,
};
use foliagx::pdf::annotations::PdfRect;
use foliagx::pdf::{PdfDocument, SearchHit};

use crate::{
    recent::RecentFiles,
    settings::Settings,
    theme::{Palette, Theme, Vibrancy},
};

use super::{
    annotation::AnnotationState,
    controls::progress_bar_full,
    editor::Editor,
    extensions::{CommandStore, PanelStore, ThemeRegistry, ThemeStore},
    info::{InfoData, InfoFields, panel as info_panel},
    page_cache::{PageCache, RenderEpoch, filter_key, font_key},
    page_view::{PageViewData, render_page_item},
    progress::TrackBounds,
    settings::{keybinding_rows, panel_registry},
    sidebar::{SidebarData, SidebarTab, current_outline_key, render_sidebar},
    text_field::TextField,
    text_selection::{CursorTool, HandDrag, TextSelectionState},
};

const ERROR_DURATION: Duration = Duration::from_millis(2600);
const EXIT_DURATION: Duration = Duration::from_millis(140);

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

#[derive(Clone, Copy)]
pub(crate) enum Exit {
    Menu,
    Recent,
    Search,
    Password,
    Sidebar,
    Info,
    Annotation,
}

impl Exit {
    const COUNT: usize = 7;
}

#[derive(Clone, Copy, Default)]
struct ExitState {
    visible: bool,
    closing: bool,
    epoch: u64,
}

fn advance_exit(state: &mut ExitState, visible: bool, animations: bool) -> bool {
    if state.visible == visible {
        return false;
    }
    state.visible = visible;
    state.epoch = state.epoch.wrapping_add(1);
    if visible || !animations {
        state.closing = false;
        return false;
    }
    state.closing = true;
    true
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
    /// 0.0 = frame hidden, 1.0 = fully revealed. Drives both the frame row
    /// height and the window height so the body keeps its size while opening.
    pub(crate) toolbar_reveal_progress: f32,
    /// Whether the frame renders as the full pinned toolbar. Stays true while
    /// a hide transition plays so the full bar collapses smoothly.
    pub(crate) toolbar_pinned_frame: bool,
    pub(crate) toolbar_anim_generation: u64,
    pub(crate) editor_visible: bool,
    pub(crate) editor: gpui::Entity<super::editor::Editor>,
    pub(crate) settings_focus: FocusHandle,
    pub(crate) settings_search: gpui::Entity<TextField>,
    pub(crate) settings_category: super::settings::SettingsCategory,
    pub(crate) slider_drag: Option<(super::controls::SliderKind, super::controls::BoundsCell)>,
    pub(crate) appearance_field: gpui::Entity<TextField>,
    pub(crate) accent_field: gpui::Entity<TextField>,
    pub(crate) json_field: gpui::Entity<TextField>,
    pub(crate) show_json: bool,
    pub(crate) open_menu: Option<&'static str>,
    pub(crate) pending_background_apply: bool,
    pub(crate) last_settings_json: String,
    /// Last title pushed to the native window (taskbar, Alt-Tab, hover).
    pub(crate) last_window_title: String,
    pub(crate) page_editing: bool,
    pub(crate) theme: Theme,
    /// Continuous light-to-dark position (0.0-1.0) driving the top-bar
    /// appearance bar. Contrast stays a discrete registry theme.
    pub(crate) appearance: f32,
    /// Appearance value the page cache filters with. It lags behind the
    /// slider while dragging so pages re-render once on release instead of
    /// on every pointer tick.
    pub(crate) filter_appearance: f32,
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
    pub(crate) render_notify_epoch: u64,
    pub(crate) open_epoch: u64,
    /// Bumped whenever a new document is installed; in-flight renders that
    /// captured an older epoch are discarded instead of polluting the cache.
    pub(crate) render_epoch: RenderEpoch,
    /// Welcome-screen ASCII logo hover state and animation generation.
    pub(crate) logo_hover: bool,
    pub(crate) logo_epoch: u64,
    /// Bumped on every search edit; the debounced background search only
    /// applies its results if the epoch is still current.
    pub(crate) search_epoch: u64,
    /// True while a document is being parsed in the background; shows the
    /// progress bar under the toolbar.
    pub(crate) opening: bool,
    /// Target and animation origin of the open progress bar (0-100).
    pub(crate) open_progress: u8,
    pub(crate) open_progress_from: u8,
    /// Keeps the bar mounted briefly after opening so it can reach 100%.
    pub(crate) open_bar_hold: bool,
    pub(crate) error: Option<SharedString>,
    pub(crate) error_epoch: u64,
    pub(crate) error_closing: bool,
    exits: [ExitState; Exit::COUNT],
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
    pub(crate) cursor_tool: CursorTool,
    pub(crate) hand_drag: Option<HandDrag>,
    pub(crate) text_selection: Option<TextSelectionState>,
    pub(crate) selected_text: String,
    /// Text selection as CropBox-space rects per page, derived from the
    /// active text selection.
    pub(crate) selection_spans: HashMap<usize, Vec<PdfRect>>,
    pub(crate) track_bounds: TrackBounds,
    pub(crate) scrollbar_drag: bool,
    pub(crate) scrollbar_hover: Option<f32>,
    /// Active info-panel edge resize: (pointer x at drag start, width then).
    pub(crate) info_drag: Option<(f32, f32)>,
    /// Active thumbnail sidebar edge resize: (pointer x at drag start, width then).
    pub(crate) thumbnail_width_drag: Option<(f32, f32)>,
    /// Overlay stays mounted for its exit animation after the close action.
    pub(crate) settings_closing: bool,
    pub(crate) json_closing: bool,
    /// Thumbnail sidebar scrollbar: mirrors the main scrollbar's
    /// hover/drag/apply pattern from progress.rs.
    pub(crate) thumb_track_bounds: TrackBounds,
    pub(crate) thumb_scrollbar_drag: bool,
    pub(crate) thumb_scrollbar_hover: Option<f32>,
    /// Collapsed outline rows, keyed by their stable path (`"0-2-1"`).
    pub(crate) outline_collapsed: HashSet<String>,
}

impl Root {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let settings = Settings::load();
        let theme = Theme::from_id(&settings.theme).unwrap_or_default();
        let vibrancy = Vibrancy::from_id(&settings.vibrancy).unwrap_or_default();
        let appearance = settings.appearance();
        let themes = super::extensions::ThemeStore::with_builtins();
        let palette = themes
            .palette_for(&settings.theme, vibrancy, settings.vibrancy_opacity())
            .unwrap_or_else(|| {
                Palette::for_theme(theme).with_vibrancy(vibrancy, settings.vibrancy_opacity())
            })
            .with_accent(settings.accent_color());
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
        let mut panels = panel_registry();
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
        let appearance_field = {
            let weak = weak.clone();
            cx.new(|cx| {
                TextField::new(cx, palette, move |text, app| {
                    let _ = weak.update(app, |root, cx| root.on_appearance_text_changed(text, cx));
                })
                .placeholder("0-100")
                // The wrapping entry already draws one border; the field
                // itself must not draw a second rectangle around it.
                .borderless()
            })
        };
        let accent_field = {
            let weak = weak.clone();
            cx.new(|cx| {
                TextField::new(cx, palette, move |text, app| {
                    let _ = weak.update(app, |root, cx| root.on_accent_text_changed(text, cx));
                })
                .placeholder("#ffffff")
                .borderless()
            })
        };
        accent_field.update(cx, |field, cx| {
            let seeded = settings
                .accent
                .clone()
                .unwrap_or_else(|| crate::theme::hex(palette.accent));
            field.set_text(seeded, cx);
        });
        let json_field = cx.new(|cx| TextField::new(cx, palette, |_, _| {}).multiline());
        // Seed the percent entry with the loaded appearance value.
        appearance_field.update(cx, |field, cx| {
            field.set_text(format!("{}%", (appearance * 100.0).round()), cx);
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
            toolbar_reveal_progress: if settings.show_toolbar { 1.0 } else { 0.0 },
            toolbar_pinned_frame: settings.show_toolbar,
            toolbar_anim_generation: 0,
            editor_visible: false,
            editor,
            settings_focus,
            settings_search,
            settings_category: super::settings::SettingsCategory::Appearance,
            slider_drag: None,
            appearance_field,
            accent_field,
            json_field,
            show_json: false,
            open_menu: None,

            pending_background_apply: false,
            last_settings_json: String::new(),
            last_window_title: String::new(),
            page_editing: false,
            theme,
            appearance,
            filter_appearance: appearance,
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
            render_notify_epoch: 0,
            open_epoch: 0,
            render_epoch: RenderEpoch::default(),
            logo_hover: false,
            logo_epoch: 0,
            search_epoch: 0,
            opening: false,
            open_progress: 0,
            open_progress_from: 0,
            open_bar_hold: false,
            error: None,
            error_epoch: 0,
            error_closing: false,
            exits: [ExitState::default(); Exit::COUNT],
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
            cursor_tool: CursorTool::default(),
            hand_drag: None,
            text_selection: None,
            selected_text: String::new(),
            selection_spans: HashMap::new(),
            track_bounds: Rc::new(RefCell::new(None)),
            scrollbar_drag: false,
            scrollbar_hover: None,
            info_drag: None,
            thumbnail_width_drag: None,
            settings_closing: false,
            json_closing: false,
            thumb_track_bounds: Rc::new(RefCell::new(None)),
            thumb_scrollbar_drag: false,
            thumb_scrollbar_hover: None,
            outline_collapsed: HashSet::new(),
        };
        root.spawn_settings_watcher(cx);
        root
    }

    pub(crate) fn focus_root(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus.clone(), cx);
    }

    pub(crate) fn exit_closing(&self, exit: Exit) -> bool {
        self.settings.animations && self.exits[exit as usize].closing
    }

    fn sync_exit(&mut self, exit: Exit, visible: bool, cx: &mut Context<Self>) {
        let state = &mut self.exits[exit as usize];
        if !advance_exit(state, visible, self.settings.animations) {
            return;
        }
        let epoch = state.epoch;
        let weak = cx.weak_entity();
        cx.spawn(async move |_, app| {
            app.background_executor().timer(EXIT_DURATION).await;
            let _ = weak.update(app, |root, cx| {
                let state = &mut root.exits[exit as usize];
                if state.epoch == epoch {
                    state.closing = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn toggle_recent(&mut self, cx: &mut Context<Self>) {
        self.show_recent = !self.show_recent;
        cx.notify();
    }

    pub(crate) fn toggle_outline_collapsed(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.outline_collapsed.insert(key.clone()) {
            self.outline_collapsed.remove(&key);
        }
        cx.notify();
    }

    pub(crate) fn input_focused(&self, window: &Window, cx: &App) -> bool {
        (self.show_search && self.search_field.read(cx).focus_handle().is_focused(window))
            || (self.show_recent
                && self
                    .recent_search
                    .read(cx)
                    .focus_handle()
                    .is_focused(window))
            || (self.show_password
                && self
                    .password_field
                    .read(cx)
                    .focus_handle()
                    .is_focused(window))
            || (self.page_editing && self.page_field.read(cx).focus_handle().is_focused(window))
            || (self.show_settings
                && self
                    .settings_search
                    .read(cx)
                    .focus_handle()
                    .is_focused(window))
            || (self.show_json && self.json_field.read(cx).focus_handle().is_focused(window))
            || self
                .appearance_field
                .read(cx)
                .focus_handle()
                .is_focused(window)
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

    pub(crate) fn set_open_progress(&mut self, percent: u8, cx: &mut Context<Self>) {
        let percent = percent.min(100);
        if percent != self.open_progress {
            self.open_progress_from = self.open_progress;
            self.open_progress = percent;
            cx.notify();
        }
    }

    pub(crate) fn show_error(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.error_epoch += 1;
        let epoch = self.error_epoch;
        self.error = Some(SharedString::from(message.into()));
        self.error_closing = false;
        let timer = cx.background_executor().timer(ERROR_DURATION);
        let weak = cx.weak_entity();
        cx.spawn(async move |_, app| {
            timer.await;
            let _ = weak.update(app, |root: &mut Root, cx| {
                if root.error_epoch == epoch {
                    root.error_closing = true;
                    cx.notify();
                }
            });
            app.background_executor().timer(EXIT_DURATION).await;
            let _ = weak.update(app, |root: &mut Root, cx| {
                if root.error_epoch == epoch {
                    root.error = None;
                    root.error_closing = false;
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
        self.clear_text_selection();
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

    /// Window-space rectangle `(left, top, width, height)` of a page, in px.
    ///
    /// `uniform_list` lays every item out at [`Self::item_height`] and centers
    /// the page inside it, so the rect is derived from the scroll offset.
    /// `ScrollHandle::bounds_for_item` cannot be used here: `uniform_list`
    /// computes its own visible items and never populates the handle's
    /// `child_bounds`, so it always returns `None` in continuous mode.
    pub(crate) fn page_rect_in_window(&self, index: usize) -> Option<(f32, f32, f32, f32)> {
        let item_height = self.item_height();
        self.page_rect_with_item_height(index, item_height)
    }

    /// Same as [`Self::page_rect_in_window`], with the (expensive) item height
    /// passed in so callers iterating over many pages compute it once.
    pub(crate) fn page_rect_with_item_height(
        &self,
        index: usize,
        item_height: f32,
    ) -> Option<(f32, f32, f32, f32)> {
        let document = self.document.as_ref()?;
        if index >= document.page_count() {
            return None;
        }
        let handle = self.active_scroll_handle();
        let bounds = handle.bounds();
        if bounds.size.width.as_f32() <= 0.0 {
            return None;
        }
        let offset = handle.offset();
        let page = document.page(index);
        let scale = self.render_scale();
        let (page_w, page_h) = if self.rotation.is_multiple_of(2) {
            (page.width * scale, page.height * scale)
        } else {
            (page.height * scale, page.width * scale)
        };
        let item_top = bounds.origin.y.as_f32()
            + offset.y.as_f32()
            + if self.mode == ViewMode::Continuous {
                index as f32 * item_height
            } else {
                0.0
            };
        let left = bounds.origin.x.as_f32()
            + offset.x.as_f32()
            + (bounds.size.width.as_f32() - page_w) * 0.5;
        let top = item_top + (item_height - page_h) * 0.5;
        Some((left, top, page_w, page_h))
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
        let title = self
            .path
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| format!("Foliagx — {}", name.to_string_lossy()))
            .unwrap_or_else(|| "Foliagx".to_string());
        if title != self.last_window_title {
            window.set_window_title(&title);
            self.last_window_title = title;
        }
        if self.pending_background_apply {
            window.set_background_appearance(self.vibrancy.into());
            crate::apply_window_frame(window, self.vibrancy);
            self.pending_background_apply = false;
        }
        let has_doc = self.document.is_some();
        let mut palette = self.palette;
        if !has_doc {
            palette.border = gpui::rgba(0x00000000);
        }
        let page_count = self.page_count();
        if self.current_page >= page_count && page_count > 0 {
            self.current_page = page_count - 1;
        }
        if let Some(document) = self.document.as_ref() {
            document.set_view_focus(self.current_page);
        }
        let weak = cx.weak_entity();
        let annotation_visible = super::annotation::ANNOTATIONS_ENABLED
            && (self.annotation.is_active() || self.annotation.selected.is_some());
        self.sync_exit(Exit::Menu, self.open_menu.is_some(), cx);
        self.sync_exit(Exit::Recent, self.show_recent, cx);
        self.sync_exit(Exit::Search, self.show_search, cx);
        self.sync_exit(Exit::Password, self.show_password, cx);
        self.sync_exit(Exit::Sidebar, self.show_sidebar, cx);
        self.sync_exit(Exit::Info, self.show_info && has_doc, cx);
        self.sync_exit(Exit::Annotation, annotation_visible, cx);

        let mut root_element = div()
            .key_context("Foliagx")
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
            .on_action(cx.listener(Self::toggle_settings_action))
            .on_action(cx.listener(Self::toggle_sidebar_action))
            .on_action(cx.listener(Self::toggle_search_action))
            .on_action(cx.listener(Self::undo_annotation_action))
            .on_action(cx.listener(Self::redo_annotation_action))
            .on_action(cx.listener(Self::delete_annotation))
            .on_action(cx.listener(Self::confirm_annotation_text))
            .on_action(cx.listener(Self::cancel_annotation))
            .on_action(cx.listener(Self::text_tool))
            .on_action(cx.listener(Self::hand_tool))
            .on_action(cx.listener(Self::save_document))
            .on_action(cx.listener(Self::save_document_as))
            .on_action(cx.listener(Self::open_tex))
            .on_key_down(cx.listener(Self::single_key_nav))
            .on_drop::<ExternalPaths>(cx.listener(Self::on_drop))
            .on_mouse_move(cx.listener(|root, event: &MouseMoveEvent, window, cx| {
                root.update_toolbar_reveal(event.position.y.into(), window, cx);
                if root.thumb_scrollbar_drag {
                    root.thumb_scrollbar_hover_move(event.position.y.as_f32(), cx);
                } else if root.slider_drag.is_some() {
                    root.slider_drag_move(event.position.x, cx);
                } else if root.scrollbar_drag {
                    root.scrollbar_drag_move(event, cx);
                } else if root.info_drag.is_some() {
                    root.info_drag_move(event.position.x, cx);
                } else if root.thumbnail_width_drag.is_some() {
                    root.thumbnail_width_drag_move(event.position.x, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|root, _: &MouseUpEvent, _, cx| {
                    root.thumb_drag_end(cx);
                    root.slider_drag_end(cx);
                    root.scrollbar_drag_end(cx);
                    root.info_drag_end(cx);
                    root.thumbnail_width_drag_end(cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|root, _: &MouseUpEvent, _, cx| {
                    root.thumb_drag_end(cx);
                    root.slider_drag_end(cx);
                    root.scrollbar_drag_end(cx);
                    root.info_drag_end(cx);
                    root.thumbnail_width_drag_end(cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|root, _, _, cx| {
                    let menu_open = root.open_menu.take().is_some();
                    let page_edit = root.page_editing;
                    root.page_editing = false;
                    if menu_open || page_edit {
                        cx.notify();
                    }
                }),
            );

        if let Some(family) = self.settings.font_family_name() {
            root_element = root_element.font_family(family);
        }
        if self.opening || self.open_bar_hold {
            // A large document can take seconds to read and parse in the
            // background; the bar fills across the full window width just
            // under the toolbar so the wait has a visible endpoint.
            let progress = self.open_progress;
            root_element =
                root_element.child(div().absolute().top(px(48.0)).left_0().right_0().child(
                    progress_bar_full(
                        ("open-progress", progress as u64),
                        palette,
                        self.open_progress_from,
                        progress,
                        self.settings.animations,
                    ),
                ));
        }
        if self.toolbar_pinned_frame && self.toolbar_reveal_progress >= 1.0 {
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
                filter: filter_key(self.filter_appearance),
                font: font_key(&self.settings.font_family),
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
                selection_spans: self.selection_spans.clone(),
            };
            let item_height = view.item_height;
            let canvas_view = view.clone();
            let cursor = if self.cursor_tool == CursorTool::Hand {
                CursorStyle::PointingHand
            } else {
                CursorStyle::IBeam
            };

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
                        .cursor(cursor)
                        .on_scroll_wheel(cx.listener(Self::scroll_wheel))
                        .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                        .on_mouse_move(cx.listener(Self::mouse_move))
                        .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
                        .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
                        .child(list)
                }
                ViewMode::Single => {
                    let page = render_page_item(self.current_page, &canvas_view, window, cx);
                    div()
                        .id("page-scroll-single")
                        .relative()
                        .size_full()
                        .overflow_scroll()
                        .cursor(cursor)
                        .track_scroll(&self.single_scroll)
                        .on_scroll_wheel(cx.listener(Self::scroll_wheel))
                        .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                        .on_mouse_move(cx.listener(Self::mouse_move))
                        .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
                        .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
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
                if annotation_visible || self.exit_closing(Exit::Annotation) {
                    let closing = !annotation_visible;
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
                        let id = if closing {
                            "annotation-toolbar-exit"
                        } else {
                            "annotation-toolbar"
                        };
                        bar.with_animation(
                            id,
                            gpui::Animation::new(Duration::from_millis(150))
                                .with_easing(gpui::ease_out_quint()),
                            move |el, delta| {
                                let t = if closing { 1.0 - delta } else { delta };
                                el.opacity(t).mt(px((1.0 - t) * -6.0))
                            },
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
            let page_area = page_area
                .with_animation(
                    format!(
                        "page-view-{:?}-{:?}-{}",
                        self.mode, self.fit_mode, self.rotation
                    ),
                    gpui::Animation::new(Duration::from_millis(180))
                        .with_easing(gpui::ease_out_quint()),
                    |el, delta| el.opacity(0.35 + 0.65 * delta),
                )
                .into_any_element();

            let sidebar = SidebarData {
                root: weak.clone(),
                document: self.document.clone(),
                cache: self.cache.clone(),
                palette,
                filter: filter_key(self.filter_appearance),
                font: font_key(&self.settings.font_family),
                rotation: self.rotation,
                active_page: self.current_page,
                thumb_scroll: self.thumb_scroll.clone(),
                sidebar_width: self.settings.thumbnail_width(),
                animate: self.settings.animations,
                thumb_track_bounds: self.thumb_track_bounds.clone(),
                thumb_scrollbar_active: self.thumb_scrollbar_drag
                    || self.thumb_scrollbar_hover.is_some(),
                collapsed: self.outline_collapsed.clone(),
                current_key: current_outline_key(
                    &self
                        .document
                        .as_ref()
                        .map(|document| document.outline_snapshot())
                        .unwrap_or_default(),
                    self.current_page,
                ),
            };
            let sidebar_visible = self.show_sidebar;
            let sidebar_el: Option<gpui::AnyElement> = if sidebar_visible
                || self.exit_closing(Exit::Sidebar)
            {
                let closing = !sidebar_visible;
                let sidebar_width = sidebar.sidebar_width;
                let content = render_sidebar(&sidebar, self.sidebar_tab);
                Some(if self.settings.animations {
                    let id = if closing {
                        "sidebar-exit"
                    } else {
                        "sidebar-slide"
                    };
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
                                    id,
                                    gpui::Animation::new(Duration::from_millis(180))
                                        .with_easing(gpui::ease_out_quint()),
                                    move |el, delta| {
                                        let t = if closing { 1.0 - delta } else { delta };
                                        el.ml(px(-sidebar_width * (1.0 - t))).opacity(0.5 + 0.5 * t)
                                    },
                                ),
                        )
                        .with_animation(
                            if closing {
                                "sidebar-width-exit"
                            } else {
                                "sidebar-width"
                            },
                            gpui::Animation::new(Duration::from_millis(180))
                                .with_easing(gpui::ease_out_quint()),
                            move |el, delta| {
                                let t = if closing { 1.0 - delta } else { delta };
                                el.w(px(sidebar_width * t))
                            },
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
            let info_visible = self.show_info && has_doc;
            let info_el: Option<gpui::AnyElement> =
                if has_doc && (info_visible || self.exit_closing(Exit::Info)) {
                    let document = self.document.as_ref().expect("document present");
                    let metadata = document.metadata().clone();
                    Some(info_panel(InfoData {
                        root: weak.clone(),
                        fields: &self.info_fields,
                        metadata: &metadata,
                        page_count,
                        size: self
                            .path
                            .as_ref()
                            .and_then(|path| std::fs::metadata(path).ok())
                            .map(|meta| meta.len()),
                        encrypted: document.is_encrypted(),
                        width: self.settings.info_width(),
                        palette,
                        animate: self.settings.animations,
                        closing: !info_visible,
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

        let recent_visible = self.show_recent || self.exit_closing(Exit::Recent);
        let recent_paths: Vec<PathBuf> = self.recent.paths().to_vec();
        let password_visible = self.show_password || self.exit_closing(Exit::Password);
        let search_visible = self.show_search || self.exit_closing(Exit::Search);

        // Window-wide drag plumbing: sliders and the scrollbar live under
        // occluding overlays and scroll containers, so during a drag the move
        // and up events are handled globally (per-frame paint listener).
        let drag_root = weak.clone();
        let drag_up_root = weak.clone();
        root_element = root_element.child(
            canvas(
                |_, _, _| 0u8,
                move |_, _, window, _| {
                    window.on_mouse_event({
                        let root = drag_root.clone();
                        move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = root.update(cx, |root, cx| {
                                    if root.slider_drag.is_some() {
                                        root.slider_drag_move(event.position.x, cx);
                                    } else if root.scrollbar_drag {
                                        root.scrollbar_drag_move(event, cx);
                                    } else if root.info_drag.is_some() {
                                        root.info_drag_move(event.position.x, cx);
                                    } else if root.thumbnail_width_drag.is_some() {
                                        root.thumbnail_width_drag_move(event.position.x, cx);
                                    }
                                });
                            }
                        }
                    });
                    window.on_mouse_event({
                        let root = drag_up_root.clone();
                        move |_: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = root.update(cx, |root, cx| {
                                    root.slider_drag_end(cx);
                                    root.scrollbar_drag_end(cx);
                                    root.info_drag_end(cx);
                                    root.thumbnail_width_drag_end(cx);
                                });
                            }
                        }
                    });
                },
            )
            .absolute()
            .size_full(),
        );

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
            .children(if self.show_settings || self.settings_closing {
                vec![self.settings_overlay(cx).into_any_element()]
            } else {
                Vec::new()
            })
            .children(if self.show_json || self.json_closing {
                vec![self.json_overlay(cx).into_any_element()]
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
                    .rounded(px(8.0))
                    .child(error);
                let toast: gpui::AnyElement = if self.settings.animations {
                    let closing = self.error_closing;
                    toast
                        .with_animation(
                            if closing {
                                "error-toast-exit"
                            } else {
                                "error-toast"
                            },
                            gpui::Animation::new(Duration::from_millis(150))
                                .with_easing(gpui::ease_out_quint()),
                            move |el, delta| {
                                let t = if closing { 1.0 - delta } else { delta };
                                el.opacity(t).mt(px((1.0 - t) * 4.0))
                            },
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

#[cfg(test)]
mod tests {
    use super::advance_exit;

    #[test]
    fn exit_state_keeps_hidden_element_mounted_for_animation() {
        let mut state = super::ExitState::default();
        assert!(!advance_exit(&mut state, true, true));
        assert!(!state.closing);
        assert!(advance_exit(&mut state, false, true));
        assert!(state.closing);
        assert!(!advance_exit(&mut state, false, true));
        assert!(state.closing);
        state.closing = false;
        assert!(!advance_exit(&mut state, false, true));
    }

    #[test]
    fn reopening_invalidates_a_pending_exit() {
        let mut state = super::ExitState::default();
        assert!(!advance_exit(&mut state, true, true));
        let opening_epoch = state.epoch;
        assert!(advance_exit(&mut state, false, true));
        let closing_epoch = state.epoch;
        assert!(!advance_exit(&mut state, true, true));
        assert!(!state.closing);
        assert_ne!(state.epoch, closing_epoch);
        assert_ne!(state.epoch, opening_epoch);
    }

    #[test]
    fn animations_off_unmount_immediately() {
        let mut state = super::ExitState::default();
        assert!(!advance_exit(&mut state, true, false));
        assert!(!advance_exit(&mut state, false, false));
        assert!(!state.closing);
    }
}
