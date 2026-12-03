mod actions;
mod recent;
mod theme;
mod ui;

use std::path::PathBuf;

use gpui::{
    App, AppContext, Bounds, KeyBinding, SharedString, TitlebarOptions, WindowBounds,
    WindowOptions, px, size,
};
use gpui_platform::application;

use crate::{
    actions::*,
    theme::Vibrancy,
    ui::{Root, icons::IconAssets},
};

fn main() {
    let initial_path = std::env::args_os().nth(1).map(PathBuf::from);
    application()
        .with_assets(IconAssets)
        .run(move |cx: &mut App| {
            let mut bindings = Root::bindings();
            bindings.extend([
                KeyBinding::new("enter", ConfirmSearch, Some("SearchField")),
                KeyBinding::new("escape", CancelSearch, Some("SearchField")),
                KeyBinding::new("enter", ConfirmPassword, Some("PasswordField")),
                KeyBinding::new("enter", ConfirmPage, Some("PageField")),
                KeyBinding::new("escape", CancelPage, Some("PageField")),
            ]);
            cx.bind_keys(bindings);

            let bounds = Bounds::centered(None, size(px(1200.0), px(800.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_background: Vibrancy::load().into(),
                    titlebar: Some(TitlebarOptions {
                        appears_transparent: true,
                        title: Some(SharedString::from("Swiftleaf")),
                        traffic_light_position: None,
                    }),
                    ..Default::default()
                },
                |_, cx| {
                    cx.new(|cx| {
                        let mut root = Root::new(cx);
                        if let Some(path) = initial_path.clone() {
                            root.open_path(path, cx);
                        }
                        root
                    })
                },
            )
            .unwrap();
            cx.activate(true);
        });
}
