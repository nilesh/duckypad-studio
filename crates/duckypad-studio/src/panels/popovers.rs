//! Popovers: ProfileMenu.dc.html, ProfileSettings.dc.html (no orientation,
//! DEC-003) and DevicePanel.dc.html.

use dp_model::{KeyId, Rgb};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Icon, IconName, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::design::*;
use crate::panels::editor_card::{rgb_text, swatch, well};
use crate::status::Tone;
use crate::studio::{ColorTarget, MenuMode, Screen, Studio};

/// Small outlined button of the popovers (`btn` in ProfileMenu.dc.html).
fn small_button(id: &'static str, enabled: bool, color: u32) -> Stateful<Div> {
    h_flex()
        .id(id)
        .min_h(px(30.))
        .px(px(10.))
        .gap(px(6.))
        .rounded(px(7.))
        .border_1()
        .border_color(c(BORDER))
        .bg(c(0xFFFFFF))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(color))
        .when(!enabled, |el| el.opacity(0.4))
}

fn primary_button(id: &'static str, enabled: bool, color: u32) -> Stateful<Div> {
    h_flex()
        .id(id)
        .min_h(px(30.))
        .px(px(12.))
        .rounded(px(7.))
        .border_1()
        .border_color(c(color))
        .bg(c(color))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(0xFFFFFF))
        .when(!enabled, |el| el.opacity(0.4))
}

fn close_on_outside(el: Div, cx: &mut Context<Studio>) -> Div {
    el.occlude()
        .on_mouse_down_out(cx.listener(|s, _, _, cx| s.close_popover(cx)))
}

/// Same checks as the mockup's rename field, plus the model's own.
fn name_error(s: &Studio, draft: &str) -> Option<&'static str> {
    let t = draft.trim();
    let current = s.ws.selected_profile().unwrap_or_default();
    if t.is_empty() {
        Some("Enter a name.")
    } else if t.chars().count() > 15 {
        Some("Up to 15 characters.")
    } else if !t.chars().all(|ch| ch == ' ' || ch.is_ascii_graphic()) {
        Some("Use plain letters, numbers and spaces.")
    } else if t.contains(['/', '\\']) {
        Some("No slashes.")
    } else if s
        .ws
        .profiles()
        .iter()
        .any(|p| p.name != current && p.name.eq_ignore_ascii_case(t))
    {
        Some("Another profile already has this name.")
    } else {
        None
    }
}

pub fn profile_menu(s: &Studio, cx: &mut Context<Studio>) -> impl IntoElement {
    let profiles = s.ws.profiles();
    let current = s.ws.selected_profile().unwrap_or_default().to_string();
    let cur_index = profiles.iter().position(|p| p.name == current).unwrap_or(0);
    let on_device = s.device_profile();
    let loaded = profiles.iter().filter(|p| p.loaded_by_firmware).count();
    let no_new = loaded >= dp_workspace::MAX_PROFILES;
    let no_up = cur_index == 0;
    let no_down = cur_index + 1 >= profiles.len();
    let no_delete = profiles.len() <= 1;

    let rows = profiles.iter().enumerate().map(|(i, p)| {
        let on = p.name == current;
        let name = p.name.clone();
        h_flex()
            .id(("menu-profile", i))
            .w_full()
            .min_h(px(34.))
            .px(px(8.))
            .gap(px(8.))
            .rounded(px(6.))
            .text_size(px(13.))
            .font_weight(if on {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .text_color(c(if on { BLUE_INK } else { INK }))
            .when(on, |el| el.bg(c(BLUE_TINT)))
            .child(
                div()
                    .w(px(16.))
                    .text_color(c(MUTED))
                    .flex()
                    .justify_end()
                    .child(format!("{}", i + 1)),
            )
            .child(div().flex_1().truncate().child(p.name.clone()))
            .when(!p.loaded_by_firmware, |el| {
                el.child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(AMBER_INK))
                        .bg(c(AMBER_TINT))
                        .rounded(px(8.))
                        .px(px(6.))
                        .py(px(1.))
                        .child("Not loaded"),
                )
            })
            .when(on_device == Some(p.number), |el| {
                el.child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(GREEN_INK))
                        .bg(c(GREEN_TINT))
                        .rounded(px(8.))
                        .px(px(6.))
                        .py(px(1.))
                        .child("On device"),
                )
            })
            .on_click(cx.listener(move |s, _, window, cx| {
                s.menu_mode = MenuMode::List;
                s.select_profile(&name, window, cx);
            }))
    });

    let body: AnyElement = match &s.menu_mode {
        MenuMode::List => v_flex()
            .gap(px(8.))
            .child(
                h_flex()
                    .id("new-profile")
                    .min_h(px(34.))
                    .px(px(8.))
                    .gap(px(8.))
                    .rounded(px(6.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c(BLUE))
                    .when(no_new, |el| el.opacity(0.4))
                    .child(Icon::new(IconName::Plus).size(px(14.)))
                    .child("New profile")
                    .when(!no_new, |el| {
                        el.on_click(cx.listener(|s, _, window, cx| {
                            let mut n = 1;
                            let name = loop {
                                let candidate = if n == 1 {
                                    "New profile".to_string()
                                } else {
                                    format!("New profile {n}")
                                };
                                if !s.ws.profiles().iter().any(|p| p.name.eq_ignore_ascii_case(&candidate)) {
                                    break candidate;
                                }
                                n += 1;
                            };
                            if let Err(e) = s.ws.add_profile(&name) {
                                window.push_notification(Notification::error(e.to_string()), cx);
                            }
                            s.sync_inputs(window, cx);
                        }))
                    }),
            )
            .child(div().h(px(1.)).w_full().bg(c(BORDER_SOFT)))
            .child(
                h_flex()
                    .px(px(4.))
                    .gap(px(4.))
                    .text_size(px(12.))
                    .text_color(c(MUTED))
                    .child("Selected:")
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(INK))
                            .child(current.clone()),
                    ),
            )
            .child(
                h_flex()
                    .px(px(4.))
                    .gap(px(6.))
                    .flex_wrap()
                    .child(small_button("rename", true, INK).child("Rename").on_click(
                        cx.listener(|s, _, window, cx| {
                            let current = s.ws.selected_profile().unwrap_or_default().to_string();
                            let input = cx.new(|cx| {
                                InputState::new(window, cx).default_value(current)
                            });
                            input.update(cx, |i, cx| i.focus(window, cx));
                            s.menu_mode = MenuMode::Rename(input);
                            cx.notify();
                        }),
                    ))
                    .child(
                        small_button("duplicate", !no_new, INK)
                            .child("Duplicate")
                            .when(!no_new, |el| {
                                el.on_click(cx.listener(|s, _, window, cx| {
                                    let from = s.ws.selected_profile().unwrap_or_default().to_string();
                                    let mut n = 1;
                                    let to = loop {
                                        let sfx = if n == 1 { " copy".to_string() } else { format!(" copy {n}") };
                                        let base: String = from.chars().take(15 - sfx.len().min(15)).collect();
                                        let candidate = format!("{base}{sfx}");
                                        if !s.ws.profiles().iter().any(|p| p.name.eq_ignore_ascii_case(&candidate)) {
                                            break candidate;
                                        }
                                        n += 1;
                                    };
                                    if let Err(e) = s.ws.duplicate_profile(&from, &to) {
                                        window.push_notification(Notification::error(e.to_string()), cx);
                                    }
                                    s.sync_inputs(window, cx);
                                }))
                            }),
                    )
                    .child(
                        small_button("move-up", !no_up, INK)
                            .child(Icon::new(IconName::ArrowUp).size(px(13.)))
                            .when(!no_up, |el| {
                                el.on_click(cx.listener(|s, _, _, cx| {
                                    let p = s.ws.selected_profile().unwrap_or_default().to_string();
                                    let _ = s.ws.move_profile(&p, -1);
                                    cx.notify();
                                }))
                            }),
                    )
                    .child(
                        small_button("move-down", !no_down, INK)
                            .child(Icon::new(IconName::ArrowDown).size(px(13.)))
                            .when(!no_down, |el| {
                                el.on_click(cx.listener(|s, _, _, cx| {
                                    let p = s.ws.selected_profile().unwrap_or_default().to_string();
                                    let _ = s.ws.move_profile(&p, 1);
                                    cx.notify();
                                }))
                            }),
                    )
                    .child(
                        small_button("delete", !no_delete, RED)
                            .child("Delete…")
                            .when(!no_delete, |el| {
                                el.on_click(cx.listener(|s, _, _, cx| {
                                    s.menu_mode = MenuMode::Delete;
                                    cx.notify();
                                }))
                            }),
                    ),
            )
            .child(
                div()
                    .px(px(6.))
                    .pb(px(4.))
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .text_color(c(MUTED))
                    .child("The order is the order the + and − buttons step through."),
            )
            .into_any_element(),
        MenuMode::Rename(input) => {
            let draft = input.read(cx).value().to_string();
            let err = name_error(s, &draft);
            let input2 = input.clone();
            v_flex()
                .gap(px(8.))
                .px(px(4.))
                .pt(px(6.))
                .border_t_1()
                .border_color(c(BORDER_SOFT))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(MUTED))
                        .child(format!("New name for {current}")),
                )
                .child(Input::new(input))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c(if err.is_some() { RED } else { MUTED }))
                        .child(err.unwrap_or("Up to 15 characters. This is also the folder name on the card.")),
                )
                .child(
                    h_flex()
                        .justify_end()
                        .gap(px(6.))
                        .child(small_button("rename-cancel", true, INK).child("Cancel").on_click(
                            cx.listener(|s, _, _, cx| {
                                s.menu_mode = MenuMode::List;
                                cx.notify();
                            }),
                        ))
                        .child(
                            primary_button("rename-ok", err.is_none(), BLUE)
                                .child("Rename")
                                .when(err.is_none(), |el| {
                                    el.on_click(cx.listener(move |s, _, window, cx| {
                                        let from = s.ws.selected_profile().unwrap_or_default().to_string();
                                        let to = input2.read(cx).value().trim().to_string();
                                        match s.ws.rename_profile(&from, &to) {
                                            Ok(()) => s.menu_mode = MenuMode::List,
                                            Err(e) => window.push_notification(
                                                Notification::error(e.to_string()),
                                                cx,
                                            ),
                                        }
                                        s.sync_inputs(window, cx);
                                    }))
                                }),
                        ),
                )
                .into_any_element()
        }
        MenuMode::Delete => v_flex()
            .gap(px(8.))
            .px(px(6.))
            .pt(px(10.))
            .border_t_1()
            .border_color(c(BORDER_SOFT))
            .child(
                div()
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .child(format!(
                        "Delete {current}? Its folder and key scripts are removed from the card on the next save. The backup keeps a copy."
                    )),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap(px(6.))
                    .child(small_button("delete-cancel", true, INK).child("Cancel").on_click(
                        cx.listener(|s, _, _, cx| {
                            s.menu_mode = MenuMode::List;
                            cx.notify();
                        }),
                    ))
                    .child(primary_button("delete-ok", true, RED).child("Delete profile").on_click(
                        cx.listener(|s, _, window, cx| {
                            let name = s.ws.selected_profile().unwrap_or_default().to_string();
                            if let Err(e) = s.ws.delete_profile(&name) {
                                window.push_notification(Notification::error(e.to_string()), cx);
                            }
                            s.menu_mode = MenuMode::List;
                            s.sync_inputs(window, cx);
                        }),
                    )),
            )
            .into_any_element(),
    };

    close_on_outside(
        popover()
            .p(px(10.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                h_flex()
                    .justify_between()
                    .px(px(6.))
                    .pt(px(4.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::BOLD)
                            .child("Profiles"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c(MUTED))
                            .child(format!("{loaded} of 31")),
                    ),
            )
            .child(
                v_flex()
                    .id("menu-rows")
                    .max_h(px(300.))
                    .overflow_y_scroll()
                    .gap(px(2.))
                    .children(rows),
            )
            .child(body),
        cx,
    )
}

pub fn profile_settings(s: &Studio, cx: &mut Context<Studio>) -> impl IntoElement {
    let name = s.ws.selected_profile().unwrap_or_default().to_string();
    let cfg = s.ws.config().ok();
    let bg = cfg
        .as_ref()
        .and_then(|c| c.bg_color())
        .unwrap_or(Rgb::DEFAULT_BG);
    let keydown = cfg.as_ref().and_then(|c| c.keydown_color());
    let dim = cfg.as_ref().is_none_or(dp_model::ProfileConfig::dim_unused);
    let used = KeyId::all()
        .filter(|k| s.ws.key_view(*k).is_ok_and(|v| v.used))
        .count();
    let label = |t: &'static str| {
        div()
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(c(MUTED))
            .child(t)
    };
    let seg = |id: &'static str, t: &'static str, on: bool| {
        div()
            .id(id)
            .px(px(14.))
            .py(px(5.))
            .rounded(px(5.))
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .map(|el| {
                if on {
                    el.bg(c(0xFFFFFF)).text_color(c(INK)).shadow(vec![shadow(
                        c(POPOVER_BORDER),
                        0.,
                        0.,
                        1.,
                    )])
                } else {
                    el.text_color(c(INK_2))
                }
            })
            .child(t)
    };
    let inverse = bg.inverse();
    close_on_outside(
        popover()
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                v_flex()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .child(format!("{name} profile settings")),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c(MUTED))
                            .child(format!("{used} of 15 keys used")),
                    ),
            )
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(
                        h_flex().gap(px(4.)).child(label("Profile colour")).child(
                            div()
                                .text_size(px(12.))
                                .text_color(c(MUTED))
                                .child("(keys without their own colour)"),
                        ),
                    )
                    .child(h_flex().gap(px(7.)).flex_wrap().children(
                        PROFILE_SWATCHES.iter().enumerate().map(|(i, (_, col))| {
                            let col = *col;
                            swatch(("profile-swatch", i), col, col == bg).on_click(cx.listener(
                                move |s, _, _, cx| {
                                    s.color_target = None;
                                    s.apply_color(ColorTarget::Background, col);
                                    cx.notify();
                                },
                            ))
                        }),
                    ))
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .child(
                                h_flex()
                                    .id("profile-other-colour")
                                    .gap(px(8.))
                                    .text_size(px(13.))
                                    .child(well("profile-well", bg))
                                    .child("Other colour…")
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.pick_color(ColorTarget::Background, bg, cx)
                                    })),
                            )
                            .child(
                                div()
                                    .font_family(MONO)
                                    .text_size(px(12.))
                                    .text_color(c(MUTED))
                                    .child(rgb_text(bg)),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap(px(5.))
                    .child(label("Colour while pressed"))
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .child(
                                h_flex()
                                    .p(px(2.))
                                    .rounded(px(7.))
                                    .bg(c(SEGMENT_BG))
                                    .child(
                                        seg(
                                            "kd-inverse",
                                            "Inverse of profile colour",
                                            keydown.is_none(),
                                        )
                                        .on_click(
                                            cx.listener(|s, _, _, cx| {
                                                if s.color_target == Some(ColorTarget::Keydown) {
                                                    s.color_target = None;
                                                }
                                                let _ = s.ws.set_keydown_color(None);
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        seg("kd-custom", "Custom…", keydown.is_some()).on_click(
                                            cx.listener(move |s, _, _, cx| {
                                                let start = keydown.unwrap_or(inverse);
                                                s.apply_color(ColorTarget::Keydown, start);
                                                s.pick_color(ColorTarget::Keydown, start, cx);
                                            }),
                                        ),
                                    ),
                            )
                            .when_some(keydown, |el, k| {
                                el.child(div().size(px(18.)).rounded(px(4.)).bg(of(k)))
                            }),
                    ),
            )
            .child(
                Checkbox::new("dim-unused")
                    .label("Dim unused keys")
                    .checked(dim)
                    .on_click(cx.listener(|s, on: &bool, _, cx| {
                        let _ = s.ws.set_dim_unused(*on);
                        cx.notify();
                    })),
            ),
        cx,
    )
}

pub fn device_panel(s: &Studio, cx: &mut Context<Studio>) -> impl IntoElement {
    let st = s.status();
    let info = match &s.conn {
        dp_device::ConnectionState::Ready { info, .. }
        | dp_device::ConnectionState::FileAccess { info } => Some(info.clone()),
        _ => None,
    };
    let (badge_fg, badge_bg, dot, badge) = match st.tone {
        Tone::Good => (GREEN_INK, GREEN_TINT, GREEN, "Ready"),
        Tone::Warn => (AMBER_INK, AMBER_TINT, 0xE8590C, "Read-only"),
        Tone::Busy => (BLUE_INK, BLUE_TINT, BLUE, "Busy"),
        Tone::Bad => (RED, RED_TINT, RED, "Error"),
        Tone::Off => (MUTED, SEGMENT_BG, 0x8A8A92, "Not connected"),
    };
    let on_device = s.device_profile().and_then(|n| {
        s.ws.profiles()
            .into_iter()
            .find(|p| p.number == n)
            .map(|p| p.name)
    });
    let row = |k: &'static str, v: AnyElement| {
        h_flex()
            .text_size(px(13.))
            .child(div().w(relative(0.5)).text_color(c(MUTED)).child(k))
            .child(div().w(relative(0.5)).child(v))
    };
    let text = |t: String| div().child(t).into_any_element();
    let firmware = info.as_ref().map_or_else(
        || "—".to_string(),
        |i| {
            if st.can_write || matches!(st.tone, Tone::Busy) {
                format!("{} (supported)", i.firmware)
            } else {
                format!("{} (not supported, read-only)", i.firmware)
            }
        },
    );
    let can_read = st.can_use && s.busy.is_none();
    close_on_outside(
        popover()
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .child("duckyPad (2020)"),
                    )
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .px(px(8.))
                            .py(px(2.))
                            .rounded(px(10.))
                            .bg(c(badge_bg))
                            .text_color(c(badge_fg))
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(div().size(px(7.)).rounded_full().bg(c(dot)))
                            .child(badge),
                    ),
            )
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(row(
                        "Serial",
                        div()
                            .font_family(MONO)
                            .text_size(px(12.))
                            .child(
                                info.as_ref()
                                    .map_or_else(|| "—".to_string(), |i| i.serial()),
                            )
                            .into_any_element(),
                    ))
                    .child(row("Firmware", text(firmware)))
                    .child(row(
                        "Connection",
                        text(if info.is_some() {
                            "USB".into()
                        } else {
                            "—".into()
                        }),
                    ))
                    .child(row(
                        "On the device now",
                        text(on_device.unwrap_or_else(|| "—".into())),
                    ))
                    .child(row(
                        "Last snapshot",
                        text(
                            s.snapshot_at
                                .clone()
                                .unwrap_or_else(|| "Not read yet".into()),
                        ),
                    )),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .flex_wrap()
                    .child(
                        small_button("dp-read", can_read, INK)
                            .min_h(px(32.))
                            .text_size(px(13.))
                            .child(lucide("download").size(px(14.)))
                            .child(if s.ws.is_loaded() {
                                "Read again"
                            } else {
                                "Read from duckyPad"
                            })
                            .when(can_read, |el| {
                                el.on_click(cx.listener(|s, _, window, cx| {
                                    s.close_popover(cx);
                                    s.read_device(window, cx);
                                }))
                            }),
                    )
                    .child(
                        small_button("dp-reconnect", true, INK)
                            .min_h(px(32.))
                            .text_size(px(13.))
                            .child(Icon::new(IconName::RefreshCw).size(px(14.)))
                            .child("Reconnect")
                            .on_click(cx.listener(|s, _, _, cx| s.retry(cx))),
                    )
                    .child(
                        small_button("dp-backups", true, INK)
                            .min_h(px(32.))
                            .text_size(px(13.))
                            .child(lucide("archive").size(px(14.)))
                            .child("Backups…")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.close_popover(cx);
                                s.show(Screen::Backups, cx);
                            })),
                    ),
            )
            .child(
                h_flex()
                    .gap(px(14.))
                    .child(
                        div()
                            .id("dp-settings")
                            .text_size(px(13.))
                            .text_color(c(BLUE))
                            .child("Settings and keyboard layouts")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.close_popover(cx);
                                s.show(Screen::Device, cx);
                            })),
                    )
                    .child(
                        div()
                            .id("dp-revert")
                            .text_size(px(13.))
                            .text_color(c(if s.ws.is_edited() { RED } else { MUTED_2 }))
                            .child("Revert edits…")
                            .when(s.ws.is_edited(), |el| {
                                el.on_click(cx.listener(|s, _, window, cx| {
                                    s.close_popover(cx);
                                    s.revert(window, cx);
                                }))
                            }),
                    )
                    .child(
                        div()
                            .id("dp-open-folder")
                            .text_size(px(13.))
                            .text_color(c(BLUE))
                            .child("Open a card folder…")
                            .on_click(cx.listener(|s, _, window, cx| {
                                s.close_popover(cx);
                                s.open_folder(window, cx);
                            })),
                    ),
            ),
        cx,
    )
}

/// One row of the undo menu (TitleBar.dc.html): label left, shortcut right.
fn menu_row(
    id: &'static str,
    label: String,
    shortcut: &'static str,
    enabled: bool,
    color: u32,
) -> Stateful<Div> {
    h_flex()
        .id(id)
        .px(px(10.))
        .py(px(7.))
        .gap(px(8.))
        .rounded(px(6.))
        .justify_between()
        .text_size(px(13.))
        .text_color(c(if enabled { color } else { 0x8E8E94 }))
        .when(enabled, |el| el.hover(|el| el.bg(c(BLUE_TINT))))
        .child(div().min_w_0().truncate().child(label))
        .child(
            div()
                .text_color(c(if enabled { MUTED } else { 0x8E8E94 }))
                .child(shortcut),
        )
}

/// Undo, redo and revert all (DPS-092, TitleBar.dc.html).
pub fn undo_menu(s: &Studio, cx: &mut Context<Studio>) -> impl IntoElement {
    let undo = s.ws.undo_label().map(str::to_string);
    let redo = s.ws.redo_label().map(str::to_string);
    let can_revert = s.ws.is_edited();
    let editable = s.can_edit();
    close_on_outside(
        popover()
            .w(px(260.))
            .rounded(px(10.))
            .p(px(6.))
            .flex()
            .flex_col()
            .gap(px(2.)),
        cx,
    )
    .child(
        menu_row(
            "undo-row",
            undo.as_ref()
                .map_or("Undo".to_string(), |l| format!("Undo {l}")),
            "⌘Z",
            editable && undo.is_some(),
            INK,
        )
        .when(editable && undo.is_some(), |el| {
            el.on_click(cx.listener(|s, _, window, cx| s.undo(window, cx)))
        }),
    )
    .child(
        menu_row(
            "redo-row",
            redo.as_ref()
                .map_or("Redo".to_string(), |l| format!("Redo {l}")),
            "⇧⌘Z",
            editable && redo.is_some(),
            INK,
        )
        .when(editable && redo.is_some(), |el| {
            el.on_click(cx.listener(|s, _, window, cx| s.redo(window, cx)))
        }),
    )
    .child(div().h(px(1.)).mx(px(2.)).my(px(4.)).bg(c(BORDER_SOFT)))
    .child(
        menu_row(
            "revert-row",
            "Revert all changes…".to_string(),
            "",
            editable && can_revert,
            RED,
        )
        .when(editable && can_revert, |el| {
            el.on_click(cx.listener(|s, _, window, cx| s.revert(window, cx)))
        }),
    )
    .child(
        div()
            .mx(px(10.))
            .mt(px(2.))
            .mb(px(4.))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(c(MUTED))
            .child(
                "Revert returns every profile to what was read from the duckyPad. You can undo it.",
            ),
    )
}
