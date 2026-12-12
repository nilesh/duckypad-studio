//! duckyPad Studio: native macOS configurator for the duckyPad (2020).
//!
//! The window is a thin GPUI layer over `dp-workspace` (editing state),
//! `dp-device` (HID) and `dp-sync` (read, backup, save). See DEC-010.

extern crate gpui_kit as gpui;

mod design;
mod highlight;
mod panels;
mod status;
mod studio;
#[cfg(test)]
mod ui_tests;

use gpui_kit::*;

use crate::studio::Studio;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            design::install_fonts(cx);
            cx.activate(true);
            let bounds = Bounds::centered(None, size(px(1280.), px(900.)), cx);
            // The title bar is drawn by the app (TitleBar.dc.html); the
            // traffic lights sit in its 53 px row.
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("duckyPad Studio".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(16.), px(20.))),
                }),
                app_owns_titlebar_drag: true,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(1040.), px(760.))),
                ..gpui_kit::component::TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| Studio::new(window, cx))
            })
            .detach_and_log_err(cx);
        });
}
