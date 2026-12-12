//! duckyPad Studio: native macOS configurator for the duckyPad (2020).
//!
//! The window is a thin GPUI layer over `dp-workspace` (editing state),
//! `dp-device` (HID) and `dp-sync` (read, backup, save). See DEC-010.

extern crate gpui_kit as gpui;

mod autoswitch;
mod design;
mod highlight;
mod panels;
mod status;
mod studio;
#[cfg(test)]
mod ui_tests;
mod windows;

use gpui_kit::*;

use crate::autoswitch::{AutoSwitch, AutoSwitchGlobal};
use crate::studio::Studio;

actions!(
    duckypad_studio,
    [
        Quit,
        CloseWindow,
        Undo,
        Redo,
        RevertAll,
        ShowBackups,
        OpenScriptEditor
    ]
);

/// The main window's view, for app-level actions (Quit).
struct MainView(WindowHandle<gpui_kit::component::Root>, WeakEntity<Studio>);
impl Global for MainView {}

/// Runs the quit checks in the main window, then quits if they allow it.
fn quit(cx: &mut App) {
    let Some(MainView(window, studio)) = cx
        .try_global::<MainView>()
        .map(|m| MainView(m.0, m.1.clone()))
    else {
        cx.quit();
        return;
    };
    // Deferred: a menu or key action can arrive while a window is being
    // updated, and the main window cannot be updated from inside it.
    cx.defer(move |cx| {
        let allowed = window
            .update(cx, |_, window, cx| {
                studio
                    .update(cx, |s, cx| s.request_quit(window, cx))
                    .unwrap_or(true)
            })
            .unwrap_or(true);
        if allowed {
            cx.quit();
        }
    });
}

/// Cmd+W: closes the Backups or script editor window in front; on the
/// main window it is the same as Quit.
fn close_window(cx: &mut App) {
    let main = cx.try_global::<MainView>().map(|m| m.0.window_id());
    match cx.active_window() {
        Some(w) if Some(w.window_id()) != main => {
            cx.defer(move |cx| {
                let _ = w.update(cx, |_, window, _| window.remove_window());
            });
        }
        _ => quit(cx),
    }
}

/// Runs `f` on the main window's Studio, if the window is open.
fn with_studio(
    cx: &mut App,
    f: impl FnOnce(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) {
    let Some(MainView(window, studio)) = cx
        .try_global::<MainView>()
        .map(|m| MainView(m.0, m.1.clone()))
    else {
        return;
    };
    // Deferred for the same reason as in `quit`.
    cx.defer(move |cx| {
        let result = window.update(cx, |_, window, cx| {
            let _ = studio.update(cx, |s, cx| f(s, window, cx));
        });
        if let Err(e) = result {
            tracing::warn!(%e, "main window not available for an app action");
        }
    });
}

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
            cx.bind_keys([
                KeyBinding::new("cmd-q", Quit, None),
                KeyBinding::new("cmd-w", CloseWindow, None),
                // A focused text field binds Cmd+Z in its own context and
                // undoes its typing first (DPS-092).
                KeyBinding::new("cmd-z", Undo, None),
                KeyBinding::new("cmd-shift-z", Redo, None),
                KeyBinding::new("cmd-shift-e", OpenScriptEditor, None),
            ]);
            crate::panels::script_window::bind_keys(cx);
            cx.on_action(|_: &Quit, cx| quit(cx));
            cx.on_action(|_: &CloseWindow, cx| close_window(cx));
            cx.on_action(|_: &Undo, cx| with_studio(cx, |s, w, cx| s.undo(w, cx)));
            cx.on_action(|_: &Redo, cx| with_studio(cx, |s, w, cx| s.redo(w, cx)));
            cx.on_action(|_: &RevertAll, cx| with_studio(cx, |s, w, cx| s.revert(w, cx)));
            cx.on_action(|_: &OpenScriptEditor, cx| {
                with_studio(cx, |s, _, cx| s.open_script_window(cx))
            });
            cx.on_action(|_: &ShowBackups, cx| {
                with_studio(cx, |s, _, cx| s.open_backups_window(cx))
            });
            cx.set_menus([
                Menu {
                    name: "duckyPad Studio".into(),
                    items: vec![
                        MenuItem::action("Backups…", ShowBackups),
                        MenuItem::separator(),
                        MenuItem::action("Quit duckyPad Studio", Quit),
                    ],
                    disabled: false,
                },
                Menu {
                    name: "Edit".into(),
                    items: vec![
                        MenuItem::action("Undo", Undo),
                        MenuItem::action("Redo", Redo),
                        MenuItem::separator(),
                        MenuItem::action("Cut", gpui_kit::component::input::Cut),
                        MenuItem::action("Copy", gpui_kit::component::input::Copy),
                        MenuItem::action("Paste", gpui_kit::component::input::Paste),
                        MenuItem::action("Select All", gpui_kit::component::input::SelectAll),
                        MenuItem::separator(),
                        MenuItem::action("Revert All Changes…", RevertAll),
                        MenuItem::separator(),
                        MenuItem::action("Open Script Editor", OpenScriptEditor),
                    ],
                    disabled: false,
                },
            ]);
            // Closing the last window quits, as for a single-window utility.
            // Closing the main window quits (after its checks); closing the
            // Backups or script editor window does not.
            cx.on_window_closed(|cx, closed| {
                let main = cx.try_global::<MainView>().map(|m| m.0.window_id());
                tracing::info!(?closed, ?main, left = cx.windows().len(), "window closed");
                if Some(closed) == main || cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            // One device thread for the app, shared by the main window and the
            // auto-switcher, which keeps running without a window (E9, E10).
            let device = Studio::spawn_device();
            let auto = cx.new(|cx| {
                AutoSwitch::new(device.clone(), crate::autoswitch::default_rules_path(), cx)
            });
            cx.set_global(AutoSwitchGlobal(auto));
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
            let opened = gpui_kit::open_window(options, cx, move |window, cx| {
                let studio = cx.new(|cx| Studio::new(device.clone(), window, cx));
                let weak = studio.downgrade();
                // The red close button: same checks as Quit.
                window.on_window_should_close(cx, move |window, cx| {
                    weak.update(cx, |s, cx| s.request_quit(window, cx))
                        .unwrap_or(true)
                });
                studio
            });
            cx.spawn(async move |cx| {
                if let Ok((handle, studio)) = opened.await {
                    cx.update(|cx| {
                        if let Some(root) = handle.downcast::<gpui_kit::component::Root>() {
                            cx.set_global(MainView(root, studio.downgrade()));
                        }
                    });
                }
            })
            .detach();
        });
}
