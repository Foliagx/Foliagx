mod actions;
mod recent;
mod settings;
mod theme;
mod ui;

use std::path::PathBuf;

use gpui::{
    App, AppContext, Bounds, KeyBinding, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};
use gpui_platform::application;

use crate::{
    settings::Settings,
    theme::Vibrancy,
    ui::{Root, extensions::CommandRegistry, icons},
};

/// Match the DWM frame to the window material: clear the caption and border
/// fills so no opaque strip sits around the translucent client area, and keep
/// exactly one blur composition path active.
#[cfg(target_os = "windows")]
pub(crate) fn apply_window_frame(window: &gpui::Window, vibrancy: Vibrancy) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::{
        DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR,
        DWMWA_COLOR_NONE, DWMWA_SYSTEMBACKDROP_TYPE, DwmSetWindowAttribute,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{ICON_SMALL, SendMessageW, WM_SETICON};

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = win32.hwnd.get() as *mut core::ffi::c_void;
    let backdrop = DWMSBT_NONE as u32;

    match vibrancy {
        // The DWM system acrylic covers the whole window surface, frame
        // included, so the client glass and the frame share one material.
        Vibrancy::Blurred => {
            set_accent_policy(hwnd, 0); // ACCENT_DISABLED
            let acrylic = DWMSBT_TRANSIENTWINDOW as u32;
            unsafe {
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE as u32,
                    &acrylic as *const u32 as *const core::ffi::c_void,
                    std::mem::size_of::<u32>() as u32,
                );
            }
        }
        Vibrancy::Opaque => {
            set_accent_policy(hwnd, 0); // ACCENT_DISABLED
            unsafe {
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE as u32,
                    &backdrop as *const u32 as *const core::ffi::c_void,
                    std::mem::size_of::<u32>() as u32,
                );
            }
        }
        // GPUI already requested the Mica backdrop; only its ACCENT fallback
        // must be off so the two compositions do not fight.
        Vibrancy::Mica => set_accent_policy(hwnd, 0),
    }

    let none = DWMWA_COLOR_NONE;
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR as u32,
            &none as *const u32 as *const core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            &none as *const u32 as *const core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, 0);
    }
}

/// Toggle GPUI's undocumented ACCENT composition path directly.
#[cfg(target_os = "windows")]
fn set_accent_policy(hwnd: *mut core::ffi::c_void, state: u32) {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

    #[repr(C)]
    struct AccentPolicy {
        accent_state: u32,
        accent_flags: u32,
        gradient_color: u32,
        animation_id: u32,
    }
    #[repr(C)]
    struct CompositionAttribData {
        attrib: u32, // WCA_ACCENT_POLICY
        data: *mut AccentPolicy,
        size_of_data: usize,
    }

    let module = unsafe { GetModuleHandleA(c"user32.dll".as_ptr().cast()) };
    if module.is_null() {
        return;
    }
    // SetWindowCompositionAttribute is undocumented and therefore absent from
    // windows-sys; resolve it dynamically like other WCA users do.
    let proc_addr =
        unsafe { GetProcAddress(module, c"SetWindowCompositionAttribute".as_ptr().cast()) };
    let Some(proc) = proc_addr else {
        return;
    };
    type SetAccent =
        unsafe extern "system" fn(*mut core::ffi::c_void, *const CompositionAttribData) -> i32;
    let mut policy = AccentPolicy {
        accent_state: state,
        accent_flags: 0,
        gradient_color: 0,
        animation_id: 0,
    };
    let data = CompositionAttribData {
        attrib: 19,
        data: &mut policy as *mut AccentPolicy,
        size_of_data: std::mem::size_of::<AccentPolicy>(),
    };
    let func: SetAccent = unsafe { std::mem::transmute(proc) };
    unsafe { func(hwnd, &data) };
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn apply_window_frame(_window: &gpui::Window, _vibrancy: Vibrancy) {}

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
                        title: None,
                        traffic_light_position: None,
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    apply_window_frame(
                        window,
                        Vibrancy::from_id(&settings.vibrancy).unwrap_or_default(),
                    );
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
