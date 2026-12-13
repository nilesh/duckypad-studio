//! duckyPad Studio: native macOS configurator for the duckyPad (2020).
//!
//! The window is a thin GPUI layer over `dp-workspace` (editing state),
//! `dp-device` (HID) and `dp-sync` (read, backup, save). See DEC-010.

extern crate gpui_kit as gpui;

mod autoswitch;
mod design;
mod firmware;
mod highlight;
mod menubar;
mod panels;
mod settings;
mod status;
mod studio;
#[cfg(test)]
mod ui_tests;
mod windows;

use gpui_kit::*;

use crate::autoswitch::{AutoSwitch, AutoSwitchGlobal};
use crate::menubar::{MainView, MenuBar, MenuBarGlobal};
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

/// Cmd+W: closes the Backups or script editor window in front; on the
/// main window it does what the red button does.
fn close_window(cx: &mut App) {
    let main = cx.try_global::<MainView>().map(|m| m.0.window_id());
    match cx.active_window() {
        Some(w) if Some(w.window_id()) != main => {
            cx.defer(move |cx| {
                let _ = w.update(cx, |_, window, _| window.remove_window());
            });
        }
        _ => close_main(cx),
    }
}

/// The main window's red button or Cmd+W (DEC-016): with auto-switch on the
/// app keeps running in the menu bar; otherwise it quits after its checks.
fn close_main(cx: &mut App) {
    if menubar::auto_switch_on(cx) {
        cx.defer(menubar::hide_to_menu_bar);
    } else {
        menubar::quit_checked(cx);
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

    // Started by the login agent (DPS-122, DEC-015): menu bar only, no window.
    let at_login = dp_macos::login_item::launched_at_login();
    let app = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);
    // Clicking the Dock icon, or opening the app again from Finder or
    // Spotlight while it runs in the menu bar, brings the window back.
    app.on_reopen(menubar::show_main_window);
    app.run(move |cx| {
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
        cx.on_action(|_: &Quit, cx| menubar::quit_requested(cx));
        cx.on_action(|_: &CloseWindow, cx| close_window(cx));
        cx.on_action(|_: &Undo, cx| with_studio(cx, |s, w, cx| s.undo(w, cx)));
        cx.on_action(|_: &Redo, cx| with_studio(cx, |s, w, cx| s.redo(w, cx)));
        cx.on_action(|_: &RevertAll, cx| with_studio(cx, |s, w, cx| s.revert(w, cx)));
        cx.on_action(|_: &OpenScriptEditor, cx| {
            with_studio(cx, |s, _, cx| s.open_script_window(cx))
        });
        cx.on_action(|_: &ShowBackups, cx| with_studio(cx, |s, _, cx| s.open_backups_window(cx)));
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
        // The main window is only destroyed when quitting (closing it
        // while auto-switch is on hides the app instead, DEC-016).
        // Closing the Backups or script editor window never quits.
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
        let auto = cx
            .new(|cx| AutoSwitch::new(device.clone(), crate::autoswitch::default_rules_path(), cx));
        cx.set_global(AutoSwitchGlobal(auto));
        let bar = cx.new(|cx| MenuBar::new(!at_login, cx));
        cx.set_global(MenuBarGlobal(bar));
        menubar::apply_policy(cx, !at_login);
        if !at_login {
            cx.activate(true);
        }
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
            // Fixed size (Nilesh, 12 Dec 2026): the window stays at the size
            // it is designed for. Without the resizable style macOS also
            // disables full screen and zoom on the green button.
            is_resizable: false,
            // A login launch keeps the window hidden until Open duckyPad Studio.
            show: !at_login,
            ..gpui_kit::component::TitleBar::window_options()
        };
        let opened = gpui_kit::open_window(options, cx, move |window, cx| {
            let studio = cx.new(|cx| Studio::new(device.clone(), window, cx));
            let weak = studio.downgrade();
            // The red close button (DEC-016): with auto-switch on, hide
            // into the menu bar and keep switching; otherwise the same
            // checks as Quit.
            window.on_window_should_close(cx, move |window, cx| {
                if menubar::auto_switch_on(cx) {
                    cx.defer(menubar::hide_to_menu_bar);
                    return false;
                }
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
