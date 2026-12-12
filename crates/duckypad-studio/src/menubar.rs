//! The menu bar item and how the app closes and quits while switching
//! (E10: DPS-120, DPS-121, DPS-122; DEC-015, DEC-016).
//!
//! Closing the main window while auto-switch is on hides the app instead of
//! destroying the window, so the card, unsaved edits and every field survive,
//! and "Open duckyPad Studio" brings the same window back.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use dp_macos::login_item::{self, LoginItemStatus};
use dp_macos::status_item::{MenuEntry, StatusItem};
use gpui_kit::component::{WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::autoswitch::{AutoSwitchGlobal, Mode};
use crate::design::*;
use crate::settings::{self, Settings};
use crate::studio::Studio;

/// The main window's view, for app-level actions.
pub struct MainView(
    pub WindowHandle<gpui_kit::component::Root>,
    pub WeakEntity<Studio>,
);
impl Global for MainView {}

pub struct MenuBarGlobal(pub Entity<MenuBar>);
impl Global for MenuBarGlobal {}

const ID_AUTO: u32 = 1;
const ID_PAUSE: u32 = 2;
const ID_OPEN: u32 = 3;
const ID_DOCK: u32 = 4;
const ID_LOGIN: u32 = 5;
const ID_APPROVE: u32 = 6;
const ID_QUIT: u32 = 7;

const ICON: &[u8] = include_bytes!("../../../assets/icon/MenuBarTemplate@2x.png");

pub struct MenuBar {
    item: Option<StatusItem>,
    clicks: Rc<RefCell<Vec<u32>>>,
    pub settings: Settings,
    settings_path: Option<PathBuf>,
    /// The main window is on screen (not hidden in the menu bar).
    pub window_shown: bool,
    login: LoginItemStatus,
    login_checked: Option<Instant>,
    login_error: Option<String>,
    _tick: Task<()>,
}

impl std::fmt::Debug for MenuBar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MenuBar")
            .field("window_shown", &self.window_shown)
            .finish()
    }
}

impl MenuBar {
    pub fn new(window_shown: bool, cx: &mut Context<Self>) -> Self {
        let settings_path = settings::default_path();
        let settings = settings_path
            .as_deref()
            .map(settings::load)
            .unwrap_or_default();
        let clicks = Rc::new(RefCell::new(Vec::new()));
        let queue = clicks.clone();
        let item = StatusItem::new(ICON, move |id| queue.borrow_mut().push(id));
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                if this.update(cx, |m, cx| m.tick(cx)).is_err() {
                    break;
                }
            }
        });
        Self {
            item,
            clicks,
            settings,
            settings_path,
            window_shown,
            login: LoginItemStatus::NotFound,
            login_checked: None,
            login_error: None,
            _tick: tick,
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<u32> = std::mem::take(&mut *self.clicks.borrow_mut());
        for id in ids {
            self.on_click(id, cx);
        }
        // The user can change the login item in System Settings; re-read it
        // every few seconds rather than on every tick.
        if self
            .login_checked
            .is_none_or(|t| t.elapsed() > Duration::from_secs(3))
        {
            self.login = login_item::status();
            self.login_checked = Some(Instant::now());
        }
        self.refresh(cx);
    }

    fn on_click(&mut self, id: u32, cx: &mut Context<Self>) {
        let auto = cx.try_global::<AutoSwitchGlobal>().map(|g| g.0.clone());
        match id {
            ID_AUTO => {
                if let Some(a) = auto {
                    a.update(cx, |a, cx| {
                        let on = a.rules.enabled;
                        a.set_enabled(!on, cx);
                    });
                }
            }
            ID_PAUSE => {
                if let Some(a) = auto {
                    a.update(cx, |a, cx| {
                        let p = a.paused;
                        a.set_paused(!p, cx);
                    });
                }
            }
            ID_OPEN => cx.defer(show_main_window),
            ID_DOCK => {
                self.settings.hide_dock_icon = !self.settings.hide_dock_icon;
                if let Some(path) = &self.settings_path
                    && let Err(e) = settings::save(path, &self.settings)
                {
                    tracing::warn!(error = %e, "settings.save_failed");
                }
                let shown = self.window_shown;
                cx.defer(move |cx| apply_policy(cx, shown));
            }
            ID_LOGIN => {
                let result = if self.login == LoginItemStatus::Enabled {
                    login_item::unregister()
                } else {
                    login_item::register()
                };
                self.login_error = result.err();
                if let Some(e) = &self.login_error {
                    tracing::warn!(error = %e, "login_item.failed");
                }
                self.login = login_item::status();
                self.login_checked = Some(Instant::now());
            }
            ID_APPROVE => login_item::open_settings(),
            ID_QUIT => cx.defer(quit_from_menu_bar),
            _ => {}
        }
        cx.notify();
    }

    fn refresh(&self, cx: &mut Context<Self>) {
        let Some(item) = &self.item else { return };
        let Some(auto) = cx.try_global::<AutoSwitchGlobal>().map(|g| g.0.clone()) else {
            return;
        };
        let a = auto.read(cx);
        let mode = a.mode();
        let (serial, profile) = a.device_summary();
        let title = match mode {
            Mode::On => profile.clone().unwrap_or_default(),
            Mode::Paused => "Paused".to_owned(),
            Mode::Off | Mode::NotConnected => String::new(),
        };
        let status = match (&serial, mode) {
            (None, _) | (_, Mode::NotConnected) => "duckyPad not connected".to_owned(),
            (Some(s), m) => {
                let on = profile
                    .as_deref()
                    .map(|p| format!(" · on {p}"))
                    .unwrap_or_default();
                let sw = match m {
                    Mode::On => " · switching on",
                    Mode::Paused => " · switching paused",
                    _ => " · switching off",
                };
                format!("duckyPad {s}{on}{sw}")
            }
        };
        let mut entries = vec![
            MenuEntry::Info(status),
            MenuEntry::Separator,
            MenuEntry::check(ID_AUTO, "Auto-switch profiles", a.rules.enabled),
            MenuEntry::Item {
                id: ID_PAUSE,
                title: if mode == Mode::Paused {
                    "Resume switching".into()
                } else {
                    "Pause switching".into()
                },
                checked: false,
                enabled: a.rules.enabled,
                key: None,
            },
            MenuEntry::Separator,
            MenuEntry::item(ID_OPEN, "Open duckyPad Studio"),
            MenuEntry::check(ID_DOCK, "Hide Dock icon", self.settings.hide_dock_icon),
        ];
        match self.login {
            LoginItemStatus::RequiresApproval => {
                entries.push(MenuEntry::check(ID_LOGIN, "Start at login", true));
                entries.push(MenuEntry::item(ID_APPROVE, "Approve in System Settings…"));
            }
            LoginItemStatus::NotFound if self.login_error.is_none() => {
                entries.push(MenuEntry::Item {
                    id: ID_LOGIN,
                    title: "Start at login".into(),
                    checked: false,
                    enabled: false,
                    key: None,
                })
            }
            s => entries.push(MenuEntry::check(
                ID_LOGIN,
                "Start at login",
                s == LoginItemStatus::Enabled,
            )),
        }
        if let Some(e) = &self.login_error {
            entries.push(MenuEntry::Info(format!("Start at login: {e}")));
        }
        entries.push(MenuEntry::Separator);
        entries.push(MenuEntry::Item {
            id: ID_QUIT,
            title: "Quit duckyPad Studio".into(),
            checked: false,
            enabled: true,
            key: Some("q".into()),
        });
        item.update(&title, entries);
    }
}

// ---------------- showing, hiding and quitting ----------------

fn menu_bar(cx: &App) -> Option<Entity<MenuBar>> {
    cx.try_global::<MenuBarGlobal>().map(|g| g.0.clone())
}

/// Auto-switch is turned on (paused or not).
pub fn auto_switch_on(cx: &App) -> bool {
    cx.try_global::<AutoSwitchGlobal>()
        .is_some_and(|g| g.0.read(cx).rules.enabled)
}

/// Dock icon and app menu: shown while the window is, unless Hide Dock icon.
pub fn apply_policy(cx: &mut App, window_shown: bool) {
    let hide = menu_bar(cx).is_some_and(|m| m.read(cx).settings.hide_dock_icon);
    let policy = if hide || !window_shown {
        ActivationPolicy::Accessory
    } else {
        ActivationPolicy::Regular
    };
    cx.set_activation_policy(policy);
    if policy == ActivationPolicy::Regular && window_shown {
        // GPUI: after switching to Regular, activate so the menu bar appears.
        cx.activate(true);
    }
}

fn set_shown(cx: &mut App, shown: bool) {
    if let Some(m) = menu_bar(cx) {
        m.update(cx, |m, cx| {
            m.window_shown = shown;
            cx.notify();
        });
    }
}

/// Closes the main window into the menu bar: the app keeps switching.
pub fn hide_to_menu_bar(cx: &mut App) {
    tracing::info!("window.hidden_to_menu_bar");
    set_shown(cx, false);
    cx.hide();
    apply_policy(cx, false);
}

/// Brings the main window back (menu bar, Dock click, opening the app again).
pub fn show_main_window(cx: &mut App) {
    set_shown(cx, true);
    apply_policy(cx, true);
    dp_macos::app::unhide();
    cx.activate(true);
    if let Some(MainView(window, _)) = cx
        .try_global::<MainView>()
        .map(|m| MainView(m.0, m.1.clone()))
    {
        let _ = window.update(cx, |_, window, _| window.activate_window());
    }
}

/// Runs the main window's quit checks (a read or save running, unsaved
/// edits), then quits if they allow it.
pub fn quit_checked(cx: &mut App) {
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

/// Quit in the menu bar menu: never asks about keeping auto-switch running.
/// If the quit checks need to ask (unsaved edits, a save), the window comes
/// back first so the question can be seen.
fn quit_from_menu_bar(cx: &mut App) {
    let needs_window = cx
        .try_global::<MainView>()
        .and_then(|m| m.1.upgrade())
        .is_some_and(|s| {
            let s = s.read(cx);
            s.busy.is_some() || s.ws.is_edited()
        });
    if needs_window {
        show_main_window(cx);
    }
    quit_checked(cx);
}

/// Cmd+Q and duckyPad Studio › Quit (DEC-016): with auto-switch on and the
/// window open, ask Keep Running or Quit; Escape cancels.
pub fn quit_requested(cx: &mut App) {
    let shown = menu_bar(cx).is_none_or(|m| m.read(cx).window_shown);
    if !auto_switch_on(cx) || !shown {
        quit_checked(cx);
        return;
    }
    let Some(MainView(window, _)) = cx
        .try_global::<MainView>()
        .map(|m| MainView(m.0, m.1.clone()))
    else {
        cx.quit();
        return;
    };
    cx.defer(move |cx| {
        let _ = window.update(cx, |_, window, cx| open_quit_prompt(window, cx));
    });
}

/// The QuitPrompt artboard as an alert over the main window.
fn open_quit_prompt(window: &mut Window, cx: &mut App) {
    window.open_alert_dialog(cx, |alert, _, _| {
        let button = |id: &'static str, primary: bool| {
            div()
                .id(id)
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .min_h(px(30.))
                .rounded(px(7.))
                .text_size(px(13.))
                .map(|el| {
                    if primary {
                        el.bg(c(BLUE)).text_color(c(0xFFFFFF)).font_weight(FontWeight::SEMIBOLD)
                    } else {
                        el.bg(c(0xFFFFFF))
                            .border_1()
                            .border_color(c(BORDER))
                            .text_color(c(INK))
                            .font_weight(FontWeight::MEDIUM)
                    }
                })
        };
        alert
            .width(px(300.))
            .icon(img(app_icon()).size(px(56.)))
            .title("Keep auto-switch running?")
            .description(
                "duckyPad Studio can keep switching your duckyPad's profile from the menu bar after its window closes.",
            )
            .keyboard(true)
            .footer(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(button("quit-prompt-keep", true).child("Keep Running").on_click(|_, window, cx| {
                        window.close_dialog(cx);
                        cx.defer(hide_to_menu_bar);
                    }))
                    .child(button("quit-prompt-quit", false).child("Quit").on_click(|_, window, cx| {
                        window.close_dialog(cx);
                        cx.defer(quit_checked);
                    })),
            )
    });
}
