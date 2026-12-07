mod actions;
mod recent;
mod settings;
mod theme;
mod ui;

use std::path::PathBuf;

use gpui::{
    App, AppContext, Bounds, KeyBinding, SharedString, TitlebarOptions, WindowBounds,
    WindowOptions, px, size,
};
use gpui_platform::application;

use crate::{
    settings::Settings,
    theme::Vibrancy,
    ui::{Root, extensions::CommandRegistry, icons},
};

#[cfg(target_os = "windows")]
fn clear_window_frame(window: &gpui::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DwmSetWindowAttribute,
    };

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let color = DWMWA_COLOR_NONE;
    unsafe {
        DwmSetWindowAttribute(
            win32.hwnd.get() as *mut core::ffi::c_void,
            DWMWA_BORDER_COLOR as u32,
            &color as *const u32 as *const core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
    }
}

fn main() {
    let initial_path = std::env::args_os().nth(1).map(PathBuf::from);
    application()
        .with_assets(icons::IconAssets)
        .run(move |cx: &mut App| {
            let _ = cx.text_system().add_fonts(icons::embedded_font_files());
            let settings = Settings::load();
            let registry = crate::ui::extensions::CommandStore::with_builtins();
            let bindings: Vec<KeyBinding> = registry.key_bindings();
            cx.bind_keys(bindings);

            let bounds = Bounds::centered(None, size(px(1200.0), px(800.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_background: Vibrancy::from_id(&settings.vibrancy)
                        .unwrap_or_default()
                        .into(),
                    titlebar: Some(TitlebarOptions {
                        appears_transparent: true,
                        title: Some(SharedString::from("Swiftleaf")),
                        traffic_light_position: None,
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    #[cfg(target_os = "windows")]
                    clear_window_frame(window);
                    let root = cx.new(|cx| {
                        let mut root = Root::new(cx);
                        if let Some(path) = initial_path.clone() {
                            root.open_path(path, cx);
                        } else if root.settings.restore_last_document
                            && let Some(last) = root.settings.last_document.clone()
                        {
                            let path = PathBuf::from(last);
                            if path.exists() {
                                root.open_path(path, cx);
                            }
                        }
                        root
                    });
                    let close_root = root.downgrade();
                    window.on_window_should_close(cx, move |window, cx| {
                        close_root
                            .update(cx, |root, cx| root.request_close(window, cx))
                            .unwrap_or(true)
                    });
                    root
                },
            )
            .unwrap();
            cx.activate(true);
        });
}
