//! Key settings under the script, grouped by what they change (Main
//! artboard, DPS-093): this key, this profile, the whole duckyPad. Each
//! colour shows only its current choice; its menu holds the swatches and
//! Other colour… (the macOS colour panel). Only settings firmware 3.0.4 reads.

use dp_model::{KeyId, Rgb};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::design::*;
use crate::panels::editor_card::swatch;
use crate::studio::{ColorTarget, Pop, Screen, Studio};

/// The swatches of every colour menu (Main artboard `allPal`).
pub const MENU_SWATCHES: [(&str, Rgb); 9] = [
    ("Purple", Rgb(0x54, 0x16, 0xB4)),
    ("Green", Rgb(0x1F, 0x8A, 0x43)),
    ("Orange", Rgb(0xE8, 0x59, 0x0C)),
    ("Amber", Rgb(0xF5, 0x9E, 0x0B)),
    ("Blue", Rgb(0x25, 0x63, 0xEB)),
    ("Violet", Rgb(0x7C, 0x3A, 0xED)),
    ("Teal", Rgb(0x08, 0x91, 0xB2)),
    ("Pink", Rgb(0xDB, 0x27, 0x77)),
    ("White", Rgb(0xF4, 0xF4, 0xF6)),
];

/// "Amber" for a menu colour, otherwise "#RRGGBB".
pub fn colour_name(c: Rgb) -> String {
    MENU_SWATCHES.iter().find(|(_, s)| *s == c).map_or_else(
        || format!("#{:02X}{:02X}{:02X}", c.0, c.1, c.2),
        |(n, _)| (*n).to_string(),
    )
}

/// The colour a key lights while pressed on firmware 3.0.4 with the official
/// line order (DEC-014): a key with its own colour lights its opposite; other
/// keys light the profile's pressed colour, or the opposite of the profile
/// colour when none is set.
pub fn pressed_color(own: Option<Rgb>, bg: Rgb, keydown: Option<Rgb>) -> Rgb {
    match own {
        Some(c) => c.inverse(),
        None => keydown.unwrap_or_else(|| bg.inverse()),
    }
}

/// The collapsed Profile row: "Purple · opposite colour when pressed · unused
/// keys dimmed".
pub fn profile_summary(bg: Rgb, keydown: Option<Rgb>, dim: bool) -> String {
    let pressed = match keydown {
        Some(k) => format!("{} when pressed", colour_name(k)),
        None => "opposite colour when pressed".to_string(),
    };
    let mut s = format!("{} · {pressed}", colour_name(bg));
    if dim {
        s.push_str(" · unused keys dimmed");
    }
    s
}

fn dot(color: Rgb) -> Div {
    div()
        .size(px(12.))
        .flex_none()
        .rounded_full()
        .bg(of(color))
        .shadow(vec![shadow(ca(0x000000, 0.15), 0., 0., 1.)])
}

/// Half key colour, half its opposite: "opposite colour".
fn split_dot(color: Rgb) -> Div {
    div()
        .size(px(12.))
        .flex_none()
        .rounded_full()
        .overflow_hidden()
        .bg(linear_gradient(
            135.,
            linear_color_stop(of(color), 0.5),
            linear_color_stop(of(color.inverse()), 0.5),
        ))
        .shadow(vec![shadow(ca(0x000000, 0.15), 0., 0., 1.)])
}

fn chip(id: &'static str, lead: Div, text: String) -> Stateful<Div> {
    h_flex()
        .id(id)
        .h(px(32.))
        .px(px(10.))
        .gap(px(8.))
        .rounded(px(8.))
        .border_1()
        .border_color(c(BORDER))
        .bg(c(0xFFFFFF))
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(INK))
        .child(lead)
        .child(text)
        .child(
            Icon::new(IconName::ChevronDown)
                .size(px(12.))
                .text_color(c(MUTED)),
        )
}

fn row_label(t: &'static str) -> Div {
    div().w(px(110.)).flex_none().text_size(px(13.)).child(t)
}

fn mini(color: Rgb) -> Div {
    div()
        .size(px(18.))
        .rounded(px(4.))
        .bg(of(color))
        .shadow(vec![shadow(with_alpha(color, 0.55), 0., 6., 0.)])
}

fn menu_row(id: &'static str, on: bool) -> Stateful<Div> {
    h_flex()
        .id(id)
        .w_full()
        .px(px(10.))
        .py(px(7.))
        .gap(px(10.))
        .rounded(px(6.))
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(INK))
        .map(|el| {
            if on {
                el.bg(c(BLUE_TINT))
            } else {
                el.hover(|el| el.bg(c(WINDOW_BG)))
            }
        })
}

fn note(t: &'static str) -> Div {
    div()
        .mx(px(8.))
        .mt(px(2.))
        .mb(px(4.))
        .text_size(px(11.))
        .line_height(px(15.))
        .text_color(c(MUTED))
        .child(t)
}

/// One colour menu: optional first choice, the swatches, Other colour….
fn colour_menu(
    target: ColorTarget,
    current: Option<Rgb>,
    start: Rgb,
    first: Option<AnyElement>,
    footnote: Option<&'static str>,
    cx: &mut Context<Studio>,
) -> Div {
    // 8 swatches of 26 px with 8 px gaps per row, as on the artboard.
    let grid = h_flex()
        .w(px(280.))
        .flex_wrap()
        .gap(px(8.))
        .px(px(8.))
        .py(px(6.))
        .children(MENU_SWATCHES.iter().enumerate().map(|(i, (_, col))| {
            let col = *col;
            swatch(("menu-swatch", i), col, current == Some(col)).on_click(
                cx.listener(move |s, _, window, cx| s.choose_color(target, Some(col), window, cx)),
            )
        }));
    popover()
        .w(px(300.))
        .rounded(px(10.))
        .p(px(6.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .occlude()
        .on_mouse_down_out(cx.listener(|s, _, _, cx| s.close_popover(cx)))
        .when_some(first, |el, first| {
            el.child(first)
                .child(div().h(px(1.)).mx(px(2.)).my(px(4.)).bg(c(0xEFEFF2)))
        })
        .child(grid)
        .child(
            menu_row("other-colour", false)
                .text_color(c(BLUE))
                .child("Other colour…")
                .child(
                    div()
                        .ml_auto()
                        .text_size(px(11.))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(c(MUTED))
                        .child("macOS colours"),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.close_popover(cx);
                    s.pick_color(target, start, cx);
                })),
        )
        .when_some(footnote, |el, t| el.child(note(t)))
}

fn anchored_menu(menu: Div) -> Div {
    div()
        .absolute()
        .top(px(40.))
        .left(px(122.))
        .child(deferred(anchored().child(menu)))
}

fn group(id: &'static str) -> Div {
    let _ = id;
    v_flex()
        .border_1()
        .border_color(c(BORDER_SOFT))
        .rounded(px(10.))
        .px(px(14.))
}

fn scope_note(t: &'static str) -> Div {
    div()
        .flex_none()
        .text_size(px(12.))
        .font_weight(FontWeight::NORMAL)
        .text_color(c(MUTED))
        .child(t)
}

/// A collapsible group's heading row.
fn heading(
    id: &'static str,
    open: bool,
    title: String,
    summary: Option<AnyElement>,
    scope: &'static str,
) -> Stateful<Div> {
    h_flex()
        .id(id)
        .w_full()
        .py(px(12.))
        .gap(px(10.))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(
            Icon::new(if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .size(px(12.))
            .text_color(c(MUTED)),
        )
        .child(div().flex_none().child(title))
        .when_some(summary.filter(|_| !open), |el, s| el.child(s))
        .child(div().ml_auto().child(scope_note(scope)))
}

pub fn render(s: &Studio, key: KeyId, cx: &mut Context<Studio>) -> Div {
    let cfg = s.ws.config().ok();
    let bg = cfg
        .as_ref()
        .and_then(|c| c.bg_color())
        .unwrap_or(Rgb::DEFAULT_BG);
    let own = cfg.as_ref().and_then(|c| c.key_color(key));
    let keydown = cfg.as_ref().and_then(|c| c.keydown_color());
    let dim = cfg.as_ref().is_none_or(dp_model::ProfileConfig::dim_unused);
    let view = s.ws.key_view(key).ok();
    let name = view.as_ref().and_then(|v| v.name.clone());
    let key_color = own.unwrap_or(bg);
    let pressed = pressed_color(own, bg, keydown);
    let follows = KeyId::all()
        .filter(|k| {
            s.ws.key_view(*k).is_ok_and(|v| {
                cfg.as_ref().is_none_or(|c| c.key_color(*k).is_none()) && (v.used || !dim)
            })
        })
        .count();
    let others = KeyId::all()
        .filter(|k| *k != key)
        .filter(|k| {
            s.ws.key_view(*k)
                .is_ok_and(|v| v.used && cfg.as_ref().is_none_or(|c| c.key_color(*k).is_none()))
        })
        .count();
    let allow_abort = view.as_ref().is_some_and(|v| v.allow_abort);
    let dont_repeat = view.as_ref().is_some_and(|v| v.dont_repeat);
    let profile = s.ws.selected_profile().unwrap_or_default().to_string();
    let pop = s.popover;

    // ---- this key ----
    let key_first = menu_row("key-use-profile", own.is_none())
        .child(dot(bg))
        .child(div().flex_1().child("Profile colour"))
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::NORMAL)
                .text_color(c(MUTED))
                .child(match others {
                    0 => "no other keys".to_string(),
                    1 => "like 1 other key".to_string(),
                    n => format!("like {n} other keys"),
                }),
        )
        .on_click(cx.listener(move |s, _, window, cx| {
            s.choose_color(ColorTarget::Key(key), None, window, cx)
        }))
        .into_any_element();
    let key_group = group("key")
        .py(px(14.))
        .gap(px(10.))
        .child(
            h_flex()
                .justify_between()
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(match &name {
                            Some(n) => format!("Key {} · {n}", key.get()),
                            None => format!("Key {}", key.get()),
                        }),
                )
                .child(scope_note("This key only")),
        )
        .child(
            h_flex()
                .relative()
                .gap(px(12.))
                .child(row_label("Colour"))
                .child(
                    chip(
                        "key-colour",
                        dot(key_color),
                        own.map_or("Profile colour".to_string(), colour_name),
                    )
                    .on_click(cx.listener(|s, _, _, cx| s.toggle_popover(Pop::KeyColour, cx))),
                )
                .child(
                    h_flex()
                        .ml_auto()
                        .gap(px(8.))
                        .text_size(px(11.))
                        .text_color(c(MUTED))
                        .child(mini(key_color))
                        .child("Normal")
                        .child(mini(pressed))
                        .child("Pressed"),
                )
                .when(pop == Some(Pop::KeyColour), |el| {
                    el.child(anchored_menu(colour_menu(
                        ColorTarget::Key(key),
                        own,
                        key_color,
                        Some(key_first),
                        None,
                        cx,
                    )))
                }),
        )
        .child(
            Checkbox::new("stop-on-any-key")
                .label("Stop the script if any key is pressed")
                .checked(allow_abort)
                .on_click(cx.listener(move |s, on: &bool, _, cx| {
                    if let Ok(jobs) = s.ws.set_allow_abort(key, *on) {
                        s.schedule_compile(jobs, cx);
                    }
                    cx.notify();
                })),
        )
        .child(
            h_flex()
                .justify_between()
                .child(
                    Checkbox::new("repeat-while-held")
                        .label("Repeat while held")
                        .checked(!dont_repeat)
                        .on_click(cx.listener(move |s, on: &bool, _, cx| {
                            if let Ok(jobs) = s.ws.set_dont_repeat(key, !*on) {
                                s.schedule_compile(jobs, cx);
                            }
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .id("clear-key")
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(RED))
                        .child("Clear key…")
                        .on_click(cx.listener(move |_, _, window, cx| {
                            crate::panels::confirm_clear(key, window, cx)
                        })),
                ),
        );

    // ---- this profile ----
    let profile_open = s.profile_group_open;
    let kd_first = menu_row("kd-opposite", keydown.is_none())
        .child(split_dot(Rgb(0xE8, 0x59, 0x0C)))
        .child(div().flex_1().child("Opposite of each key’s colour"))
        .on_click(
            cx.listener(|s, _, window, cx| s.choose_color(ColorTarget::Keydown, None, window, cx)),
        )
        .into_any_element();
    let summary = h_flex()
        .min_w_0()
        .gap(px(8.))
        .text_size(px(12.))
        .font_weight(FontWeight::NORMAL)
        .text_color(c(INK_2))
        .child(dot(bg))
        .child(div().truncate().child(profile_summary(bg, keydown, dim)))
        .into_any_element();
    let profile_group = group("profile")
        .child(
            heading(
                "profile-group",
                profile_open,
                format!("Profile {profile}"),
                Some(summary),
                "All keys in this profile",
            )
            .on_click(cx.listener(|s, _, _, cx| {
                s.profile_group_open = !s.profile_group_open;
                s.close_popover(cx);
                cx.notify();
            })),
        )
        .when(profile_open, |el| {
            el.child(
                v_flex()
                    .gap(px(10.))
                    .pb(px(14.))
                    .child(
                        h_flex()
                            .relative()
                            .gap(px(12.))
                            .child(row_label("Profile colour"))
                            .child(
                                chip("bg-colour", dot(bg), colour_name(bg)).on_click(
                                    cx.listener(|s, _, _, cx| s.toggle_popover(Pop::BgColour, cx)),
                                ),
                            )
                            .child(
                                div()
                                    .ml_auto()
                                    .text_size(px(12.))
                                    .text_color(c(MUTED))
                                    .child(format!("Used by {follows} of 15 keys")),
                            )
                            .when(pop == Some(Pop::BgColour), |el| {
                                el.child(anchored_menu(colour_menu(
                                    ColorTarget::Background,
                                    Some(bg),
                                    bg,
                                    None,
                                    Some("Keys without their own colour use this."),
                                    cx,
                                )))
                            }),
                    )
                    .child(
                        h_flex()
                            .relative()
                            .gap(px(12.))
                            .child(row_label("While pressed"))
                            .child(
                                chip(
                                    "kd-colour",
                                    keydown.map_or_else(|| split_dot(key_color), dot),
                                    keydown.map_or("Opposite colour".to_string(), colour_name),
                                )
                                .on_click(
                                    cx.listener(|s, _, _, cx| s.toggle_popover(Pop::KdColour, cx)),
                                ),
                            )
                            .when(pop == Some(Pop::KdColour), |el| {
                                el.child(anchored_menu(colour_menu(
                                    ColorTarget::Keydown,
                                    keydown,
                                    keydown.unwrap_or(bg.inverse()),
                                    Some(kd_first),
                                    Some("A chosen colour lights keys that use the profile colour. Keys with their own colour always light their opposite."),
                                    cx,
                                )))
                            }),
                    )
                    .child(
                        Checkbox::new("dim-unused")
                            .label("Dim keys with no script")
                            .checked(dim)
                            .on_click(cx.listener(|s, on: &bool, _, cx| {
                                let _ = s.ws.set_dim_unused(*on);
                                cx.notify();
                            })),
                    ),
            )
        });

    // ---- the duckyPad ----
    let device_open = s.device_group_open;
    let settings = s.ws.card().and_then(|c| c.device_settings().ok().flatten());
    let layout = settings
        .as_ref()
        .and_then(|d| d.layout_name().map(str::to_string))
        .unwrap_or_else(|| "English (US)".to_string());
    let brightness = settings
        .as_ref()
        .and_then(dp_model::DeviceSettings::brightness_percent)
        .map(|p| format!("{p}%"));
    let sleep = settings.as_ref().map(|d| match d.sleep_after_seconds() {
        Some(sec) if sec >= 3600 => format!("{} h", sec / 3600),
        Some(sec) => format!("{} min", sec / 60),
        None => "never".to_string(),
    });
    let device_summary = match (&brightness, &sleep) {
        (Some(b), Some(sl)) => format!("{layout} · Brightness {b} · Sleep after {sl}"),
        _ => format!("{layout} · settings not on this card"),
    };
    let device_group = group("device")
        .child(
            heading(
                "device-group",
                device_open,
                "duckyPad".to_string(),
                Some(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(c(INK_2))
                        .child(device_summary)
                        .into_any_element(),
                ),
                "All profiles",
            )
            .on_click(cx.listener(|s, _, _, cx| {
                s.device_group_open = !s.device_group_open;
                cx.notify();
            })),
        )
        .when(device_open, |el| {
            let row = |k: &'static str, v: AnyElement| {
                h_flex()
                    .gap(px(12.))
                    .text_size(px(13.))
                    .child(row_label(k))
                    .child(v)
            };
            el.child(
                v_flex()
                    .gap(px(6.))
                    .pb(px(14.))
                    .child(row(
                        "Keyboard layout",
                        h_flex()
                            .gap(px(10.))
                            .child(layout.clone())
                            .child(
                                div()
                                    .id("add-layout")
                                    .text_size(px(12.))
                                    .text_color(c(BLUE))
                                    .child("Add a layout…")
                                    .on_click(cx.listener(|s, _, _, cx| s.show(Screen::Device, cx))),
                            )
                            .into_any_element(),
                    ))
                    .child(row(
                        "Brightness",
                        div()
                            .child(brightness.unwrap_or_else(|| "Not on this card".into()))
                            .into_any_element(),
                    ))
                    .child(row(
                        "Sleep after",
                        div()
                            .child(sleep.unwrap_or_else(|| "Not on this card".into()))
                            .into_any_element(),
                    ))
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .text_color(c(MUTED))
                            .child("Brightness and sleep are set on the duckyPad itself: hold + to open its settings."),
                    ),
            )
        });

    v_flex()
        .gap(px(12.))
        .pt(px(16.))
        .border_t_1()
        .border_color(c(BORDER_SOFT))
        .child(key_group)
        .child(profile_group)
        .child(device_group)
        .child(div().text_size(px(12.)).text_color(c(MUTED)).child(
            "Scripts are stored as plain text on the SD card. Don’t put passwords in macros.",
        ))
}

#[cfg(test)]
mod tests {
    use super::{Rgb, pressed_color, profile_summary};

    #[test]
    fn pressed_preview_follows_firmware() {
        let bg = Rgb(84, 22, 180);
        let kd = Some(Rgb(1, 2, 3));
        assert_eq!(
            pressed_color(Some(Rgb(255, 0, 0)), bg, kd),
            Rgb(0, 255, 255)
        );
        assert_eq!(pressed_color(None, bg, kd), Rgb(1, 2, 3));
        assert_eq!(pressed_color(None, bg, None), bg.inverse());
    }

    #[test]
    fn profile_summary_text() {
        assert_eq!(
            profile_summary(Rgb(0x54, 0x16, 0xB4), None, true),
            "Purple · opposite colour when pressed · unused keys dimmed"
        );
        assert_eq!(
            profile_summary(Rgb(1, 2, 3), Some(Rgb(0xF4, 0xF4, 0xF6)), false),
            "#010203 · White when pressed"
        );
    }
}
