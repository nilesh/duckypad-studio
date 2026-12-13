//! Title bar (TitleBar.dc.html): app icon and name, sections, device status
//! with the device panel, and Save N changes. Plus the notice banners.

use gpui_kit::component::TitleBar;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::design::*;
use crate::panels::popovers;
use crate::status::{INPUT_MONITORING_URL, Tone};
use crate::studio::{Pop, Screen, Studio};

/// Height of the mockup's title bar.
pub const HEIGHT: f32 = 53.;

fn nav(id: &'static str, label: &'static str, icon: &'static str, on: bool) -> Stateful<Div> {
    h_flex()
        .id(id)
        .min_h(px(32.))
        .px(px(10.))
        .gap(px(6.))
        .rounded(px(7.))
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(if on { BLUE_INK } else { INK_2 }))
        .when(on, |el| el.bg(c(BLUE_TINT)))
        .child(
            lucide(icon)
                .size(px(15.))
                .text_color(c(if on { BLUE_INK } else { INK_2 })),
        )
        .child(label)
}

pub fn render(s: &Studio, cx: &mut Context<Studio>) -> impl IntoElement {
    let st = s.status();
    let (pill_fg, pill_bg, dot, pill_text) = match st.tone {
        Tone::Good => (GREEN_INK, GREEN_TINT, GREEN, "duckyPad ready"),
        Tone::Warn => (AMBER_INK, AMBER_TINT, 0xE8590C, "duckyPad read-only"),
        Tone::Busy => (BLUE_INK, BLUE_TINT, BLUE, "duckyPad busy"),
        Tone::Bad if st.needs_permission => (RED, RED_TINT, RED, "Permission needed"),
        Tone::Bad => (RED, RED_TINT, RED, "duckyPad error"),
        Tone::Off => (MUTED, SEGMENT_BG, 0x8A8A92, "No duckyPad"),
    };
    let changes = s.change_count();
    let save_label = match changes {
        0 => "No changes".to_string(),
        1 => "Save 1 change".to_string(),
        n => format!("Save {n} changes"),
    };
    let can_save = s.ws.is_loaded() && s.busy.is_none() && st.can_write && changes > 0;
    let device_open = s.popover == Some(Pop::Device);
    let undo_open = s.popover == Some(Pop::Undo);
    let has_history =
        s.ws.undo_label().is_some() || s.ws.redo_label().is_some() || s.ws.is_edited();

    TitleBar::new()
        .h(px(HEIGHT))
        .bg(c(0xFFFFFF))
        .border_color(c(BORDER_SOFT))
        .pr(px(16.))
        .child(
            h_flex()
                .w_full()
                .gap(px(8.))
                .font_family(SANS)
                .text_color(c(INK))
                .child(
                    h_flex()
                        .gap(px(8.))
                        .child(img(app_icon()).size(px(22.)))
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::BOLD)
                                .child("duckyPad Studio"),
                        ),
                )
                .child(div().flex_1())
                .child(
                    h_flex()
                        .gap(px(2.))
                        .child(
                            nav("nav-keys", "Keys", "keyboard", s.screen == Screen::Editor)
                                .on_click(cx.listener(|s, _, _, cx| s.show(Screen::Editor, cx))),
                        )
                        .child({
                            let mode = cx
                                .try_global::<crate::autoswitch::AutoSwitchGlobal>()
                                .map(|g| g.0.read(cx).mode());
                            let (text, fg, bg) = match mode {
                                Some(crate::autoswitch::Mode::Off) | None => {
                                    ("Off", INK_2, SEGMENT_BG)
                                }
                                Some(crate::autoswitch::Mode::Paused) => {
                                    ("Paused", AMBER_INK, AMBER_TINT)
                                }
                                Some(_) => ("On", GREEN_INK, GREEN_TINT),
                            };
                            nav(
                                "nav-auto",
                                "Auto-switch",
                                "arrow-left-right",
                                s.screen == Screen::AutoSwitch,
                            )
                            .child(
                                div()
                                    .px(px(6.))
                                    .py(px(1.))
                                    .rounded(px(8.))
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(fg))
                                    .bg(c(bg))
                                    .child(text),
                            )
                            .on_click(cx.listener(|s, _, _, cx| s.show(Screen::AutoSwitch, cx)))
                        })
                        .child(
                            nav(
                                "nav-firmware",
                                "Firmware",
                                "download",
                                s.screen == Screen::Firmware,
                            )
                            .on_click(cx.listener(|s, _, _, cx| s.fw_open(cx))),
                        )
                        .child(
                            nav(
                                "nav-help",
                                "Help",
                                "circle-question-mark",
                                s.screen == Screen::Help,
                            )
                            .on_click(cx.listener(|s, _, _, cx| s.show(Screen::Help, cx))),
                        ),
                )
                .child(
                    div()
                        .relative()
                        .ml(px(6.))
                        .child(
                            h_flex()
                                .id("device-pill")
                                .gap(px(6.))
                                .px(px(10.))
                                .py(px(6.))
                                .rounded(px(12.))
                                .bg(c(pill_bg))
                                .text_color(c(pill_fg))
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(div().size(px(7.)).rounded_full().bg(c(dot)))
                                .child(pill_text)
                                .child(
                                    gpui_kit::component::Icon::new(
                                        gpui_kit::component::IconName::ChevronDown,
                                    )
                                    .size(px(11.))
                                    .text_color(c(pill_fg)),
                                )
                                .on_click(
                                    cx.listener(|s, _, _, cx| s.toggle_popover(Pop::Device, cx)),
                                ),
                        )
                        .when(device_open, |el| {
                            el.child(
                                div().absolute().top(px(40.)).right(px(0.)).child(deferred(
                                    anchored().child(popovers::device_panel(s, cx)),
                                )),
                            )
                        }),
                )
                .child(
                    div()
                        .relative()
                        .child(
                            h_flex()
                                .id("undo-menu")
                                .size(px(32.))
                                .justify_center()
                                .rounded(px(7.))
                                .border_1()
                                .border_color(c(BORDER))
                                .bg(c(0xFFFFFF))
                                .when(!has_history, |el| el.opacity(0.4))
                                .child(lucide("undo-2").size(px(15.)).text_color(c(INK)))
                                .tooltip(|window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(
                                        "Undo or revert changes",
                                    )
                                    .build(window, cx)
                                })
                                .when(has_history, |el| {
                                    el.on_click(
                                        cx.listener(|s, _, _, cx| s.toggle_popover(Pop::Undo, cx)),
                                    )
                                }),
                        )
                        .when(undo_open, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .top(px(40.))
                                    .right(px(0.))
                                    .child(deferred(anchored().child(popovers::undo_menu(s, cx)))),
                            )
                        }),
                )
                .child(
                    Button::new("save")
                        .primary()
                        .label(save_label)
                        .disabled(!can_save)
                        .on_click(cx.listener(|s, _, window, cx| s.save(window, cx))),
                ),
        )
}

pub fn banners(s: &Studio, cx: &mut Context<Studio>) -> Vec<AnyElement> {
    let st = s.status();
    let mut out = Vec::new();
    let bar = |bg: u32, fg: u32| {
        h_flex()
            .px(px(16.))
            .py(px(8.))
            .gap(px(12.))
            .bg(c(bg))
            .border_b_1()
            .border_color(c(BORDER_SOFT))
            .text_size(px(13.))
            .text_color(c(fg))
            .font_family(SANS)
    };
    if st.needs_permission || s.permission_denied {
        out.push(
            bar(AMBER_TINT, INK)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("macOS needs your permission to talk to the duckyPad"),
                        )
                        .child(div().text_color(c(MUTED)).child(
                            if dp_macos::input_monitoring() == dp_macos::Access::Granted {
                                "Input Monitoring is on, but macOS still refuses this copy of the app. Another app may be holding the duckyPad: quit the official configurator or autoswitcher if one is open, and this app connects by itself. Otherwise the app was rebuilt with a different signature: in Privacy & Security > Input Monitoring, remove duckyPad Studio with −, add it again, then choose Retry."
                            } else {
                                "The duckyPad includes a keyboard, so macOS files this under Input Monitoring. duckyPad Studio only exchanges commands with the duckyPad; it does not read your keyboard. Turn on duckyPad Studio in Privacy & Security > Input Monitoring, then choose Retry."
                            },
                        )),
                )
                .child(
                    Button::new("perm-open")
                        .small()
                        .label("Open System Settings")
                        .on_click(|_, _, cx| cx.open_url(INPUT_MONITORING_URL)),
                )
                .child(
                    Button::new("perm-retry")
                        .small()
                        .primary()
                        .label("Retry")
                        .on_click(cx.listener(|s, _, _, cx| s.retry(cx))),
                )
                .into_any_element(),
        );
    }
    if let Some((backup, journal)) = &s.unfinished {
        out.push(
            bar(RED_TINT, INK)
                .child(div().flex_1().min_w_0().child(format!(
                    "A save to this duckyPad stopped after {} of {} changes. A full backup was taken first: {}",
                    journal.done,
                    journal.ops.len(),
                    backup.dir.display()
                )))
                .child(
                    Button::new("resume")
                        .small()
                        .primary()
                        .label("Resume save")
                        .disabled(s.busy.is_some() || !st.can_write)
                        .on_click(cx.listener(|s, _, window, cx| s.resume(window, cx))),
                )
                .into_any_element(),
        );
    }
    out
}
