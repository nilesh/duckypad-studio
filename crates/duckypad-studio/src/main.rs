//! duckyPad Studio: native macOS configurator for the duckyPad (2020).
//!
//! The window is a thin GPUI layer over `dp-workspace` (editing state),
//! `dp-device` (HID) and `dp-sync` (read, backup, save). See DEC-010.

extern crate gpui_kit as gpui;

#[allow(dead_code)] // tokens used by the mockup layout, in progress
mod design;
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
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            design::install_fonts(cx);
            cx.activate(true);
            let bounds = Bounds::centered(None, size(px(1280.), px(860.)), cx);
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("duckyPad Studio".into()),
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(980.), px(680.))),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| Studio::new(window, cx))
            })
            .detach_and_log_err(cx);
        });
}
