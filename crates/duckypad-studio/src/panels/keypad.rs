//! The keypad section of Main.dc.html: profile header with the profile menu
//! and settings popovers, the duckyPad (2020) illustration with its keycaps
//! and OLED, and the caption under it.

use dp_model::{KeyId, Rgb};
use gpui_kit::component::{Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::design::*;
use crate::panels::popovers;
use crate::studio::{Pop, Studio};

/// Device body: 480 wide, padding 16, gap 16, keys grid 282 wide.
const BODY_W: f32 = 480.;
const GRID_W: f32 = 282.;
const GAP: f32 = 10.;
const KEY: f32 = (GRID_W - 2. * GAP) / 3.;
const SIDE_W: f32 = BODY_W - 2. - 32. - 16. - GRID_W;

fn icon_button(id: &'static str, icon: IconName) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .border_1()
        .border_color(c(BORDER))
        .bg(c(0xFFFFFF))
        .child(Icon::new(icon).size(px(14.)).text_color(c(INK)))
}

fn screw() -> Div {
    div()
        .size(px(12.))
        .rounded_full()
        .bg(c(0x6E6E76))
        .border_2()
        .border_color(c(0xB8B8C0))
}

/// One keycap (Main.dc.html `capStyle` and `topStyle`).
fn keycap(s: &Studio, key: KeyId, cx: &mut Context<Studio>) -> AnyElement {
    let Ok(v) = s.ws.key_view(key) else {
        return div().size(px(KEY)).into_any_element();
    };
    let selected = s.ws.selected_key() == Some(key);
    let label = v
        .name
        .as_deref()
        .map(dp_workspace::shown_name)
        .unwrap_or_default();
    let dim = v.dimmed;
    let k: Rgb = v.color;
    let mut shadows = Vec::new();
    if selected {
        // outline: 3px solid #4C8DF6, offset 3px
        shadows.push(shadow(c(SELECT_RING), 0., 0., 6.));
        shadows.push(shadow(c(0xF0F0F4), 0., 0., 3.));
    }
    if !dim {
        shadows.push(shadow(with_alpha(k, 0.6), 0., 22., 0.));
    }
    let (border, top_a, bottom_a, inner_a, inner_b, inner_border) = if dim {
        (
            c(0xB9B9BF),
            c(0xE4E4E8),
            c(0xCFCFD4),
            c(0xF2F2F4),
            c(0xE6E6EA),
            ca(0xFFFFFF, 0.6),
        )
    } else {
        (
            mix(k, 0.75, 120.),
            mix(k, 0.5, 245.),
            mix(k, 0.72, 200.),
            mix(k, 0.22, 255.),
            mix(k, 0.38, 250.),
            ca(0xFFFFFF, 0.55),
        )
    };
    div()
        .id(("key", usize::from(key.get())))
        .size(px(KEY))
        .rounded(px(7.))
        .border_1()
        .border_color(border)
        .bg(linear_gradient(
            180.,
            linear_color_stop(top_a, 0.),
            linear_color_stop(bottom_a, 1.),
        ))
        .shadow(shadows)
        .p(px(KEY * 0.11))
        .flex()
        .child(
            div()
                .flex_1()
                .rounded(px((KEY * 0.78) * 0.28))
                .border_1()
                .border_color(inner_border)
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(inner_a, 0.),
                    linear_color_stop(inner_b, 1.),
                ))
                .shadow(vec![shadow(
                    ca(0x000000, if dim { 0.12 } else { 0.15 }),
                    1.,
                    2.,
                    0.,
                )])
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .font_family(SANS)
                .text_color(c(if dim { MUTED } else { INK }))
                .child(label),
        )
        .on_click(cx.listener(move |s, _, window, cx| s.select_key(key, window, cx)))
        .into_any_element()
}

fn side_button(
    id: &'static str,
    sign: &'static str,
    by: i32,
    cx: &mut Context<Studio>,
) -> Stateful<Div> {
    v_flex()
        .id(id)
        .items_center()
        .gap(px(4.))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(INK_2))
        .child(
            div()
                .size(px(30.))
                .rounded(px(4.))
                .border_1()
                .border_color(c(0xA8A8B0))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(c(0xE2E2E6), 0.),
                    linear_color_stop(c(0xBDBDC4), 1.),
                ))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .size(px(16.))
                        .rounded_full()
                        .bg(c(0xF7F7F9))
                        .shadow(vec![shadow(ca(0x000000, 0.25), 1., 2., 0.)]),
                ),
        )
        .child(sign)
        .on_click(cx.listener(move |s, _, window, cx| s.step_profile(by, window, cx)))
}

fn oled(s: &Studio) -> impl IntoElement {
    let lines = s.ws.oled_lines().unwrap_or_default();
    let title = lines.first().cloned().unwrap_or_default();
    let names: Vec<String> =
        s.ws.config()
            .map(|cfg| {
                KeyId::all()
                    .map(|k| {
                        cfg.key_name(k)
                            .map_or_else(|| "-".to_string(), |n| dp_workspace::shown_name(&n))
                    })
                    .collect()
            })
            .unwrap_or_default();
    let rows = names.chunks(3).map(|row| {
        h_flex().w_full().children(row.iter().map(|n| {
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .flex()
                .justify_center()
                .child(n.clone())
        }))
    });
    // In the mockup the 2:1 box grows to fit its six lines (CSS aspect-ratio
    // with automatic minimum height), so this is a minimum, not a fixed height.
    v_flex()
        .w_full()
        .min_h(px(SIDE_W / 2.))
        .flex_none()
        .bg(c(0x000000))
        .border(px(3.))
        .border_color(c(0x1E1E22))
        .rounded(px(3.))
        .px(px(5.))
        .py(px(6.))
        .justify_between()
        .font_family(MONO)
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(9.5))
        .line_height(px(10.45))
        .text_color(c(OLED_TEXT))
        .child(
            div()
                .w_full()
                .overflow_hidden()
                .flex()
                .justify_center()
                .child(title),
        )
        .children(rows)
}

pub fn render(s: &Studio, cx: &mut Context<Studio>) -> impl IntoElement {
    let profiles = s.ws.profiles();
    let current = s.ws.selected_profile().unwrap_or_default().to_string();
    let number = profiles
        .iter()
        .find(|p| p.name == current)
        .map_or(0, |p| p.number);
    let index = profiles
        .iter()
        .position(|p| p.name == current)
        .map_or(0, |i| i + 1);
    let used = KeyId::all()
        .filter(|k| s.ws.key_view(*k).is_ok_and(|v| v.used))
        .count();
    let on_device = s.device_profile();
    let menu_open = s.popover == Some(Pop::Profiles);
    let settings_open = s.popover == Some(Pop::Settings);

    let header = h_flex()
        .relative()
        .gap(px(8.))
        .items_center()
        .child(
            icon_button("prev-profile", IconName::ChevronLeft)
                .on_click(cx.listener(|s, _, window, cx| s.step_profile(-1, window, cx))),
        )
        .child(
            h_flex()
                .id("profile-name")
                .gap(px(6.))
                .px(px(8.))
                .py(px(4.))
                .rounded(px(7.))
                .max_w(px(260.))
                .text_size(px(20.))
                .font_weight(FontWeight::BOLD)
                .text_color(c(INK))
                .child(div().truncate().child(current.clone()))
                .child(
                    Icon::new(IconName::ChevronDown)
                        .size(px(14.))
                        .text_color(c(MUTED)),
                )
                .on_click(cx.listener(|s, _, _, cx| s.toggle_popover(Pop::Profiles, cx))),
        )
        .child(
            icon_button("next-profile", IconName::ChevronRight)
                .on_click(cx.listener(|s, _, window, cx| s.step_profile(1, window, cx))),
        )
        .child(
            icon_button("profile-settings", IconName::Settings)
                .ml(px(6.))
                .on_click(cx.listener(|s, _, _, cx| s.toggle_popover(Pop::Settings, cx))),
        )
        .when(menu_open, |el| {
            el.child(
                div()
                    .absolute()
                    .top(px(44.))
                    .left(relative(0.5))
                    .ml(px(-160.))
                    .child(deferred(anchored().child(popovers::profile_menu(s, cx)))),
            )
        })
        .when(settings_open, |el| {
            el.child(
                div()
                    .absolute()
                    .top(px(44.))
                    .right(px(-40.))
                    .child(deferred(
                        anchored().child(popovers::profile_settings(s, cx)),
                    )),
            )
        });

    let subline = h_flex()
        .gap(px(8.))
        .mt(px(-8.))
        .text_size(px(12.))
        .text_color(c(MUTED))
        .child(format!(
            "Profile {index} of {} · {used} of 15 keys",
            profiles.len()
        ))
        .map(|el| match on_device {
            Some(n) if n == number => el.child(
                div()
                    .text_color(c(GREEN_INK))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("· on the device now"),
            ),
            Some(_) if s.busy.is_none() && s.status().can_use => el.child(
                div()
                    .id("show-on-device")
                    .text_color(c(BLUE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("· Show on the duckyPad")
                    .on_click(cx.listener(move |s, _, _, cx| s.show_on_device(number, cx))),
            ),
            _ => el,
        });

    let mut keys = KeyId::all()
        .map(|k| keycap(s, k, cx))
        .collect::<Vec<_>>()
        .into_iter();
    let grid = v_flex()
        .w(px(GRID_W))
        .flex_none()
        .gap(px(GAP))
        .children((0..5usize).map(|r| {
            h_flex()
                .id(("key-row", r))
                .gap(px(GAP))
                .children(keys.by_ref().take(3).collect::<Vec<_>>())
        }));

    let side = v_flex()
        .relative()
        .flex_1()
        .min_w_0()
        .items_center()
        .justify_end()
        .gap(px(12.))
        .pt(px(40.))
        .child(div().absolute().top(px(2.)).right(px(2.)).child(screw()))
        .child(
            div()
                .absolute()
                .top(relative(0.44))
                .right(px(2.))
                .child(screw()),
        )
        .child(oled(s))
        .child(
            div()
                .w(relative(0.56))
                .h(px(18.))
                .mt(px(-12.))
                .bg(c(0x202024))
                .rounded_b(px(2.)),
        )
        .child(
            div()
                .w(relative(0.66))
                .h(px(6.))
                .border_1()
                .border_color(c(0xC4C4CB))
                .rounded(px(3.)),
        )
        .child(screw())
        .child(
            h_flex()
                .w_full()
                .justify_around()
                .child(side_button("minus", "−", -1, cx))
                .child(side_button("plus", "+", 1, cx)),
        );

    let plug = v_flex()
        .absolute()
        .top(px(-30.))
        .right(px(62.))
        .w(px(34.))
        .h(px(30.))
        .items_center()
        .child(
            div()
                .w(px(26.))
                .h(px(20.))
                .bg(c(0xF4F4F6))
                .border_1()
                .border_color(c(BORDER))
                .rounded_t(px(4.))
                .rounded_b(px(2.)),
        )
        .child(
            div()
                .w(px(22.))
                .h(px(10.))
                .bg(c(0x3A3A40))
                .rounded_b(px(3.)),
        );

    // A plain flex row: align-items stays at stretch, so the side column is
    // as tall as the keys and its content sits at the bottom, as in the mockup.
    let device = div()
        .flex()
        .flex_row()
        .relative()
        .w(px(BODY_W))
        .p(px(16.))
        .gap(px(16.))
        .rounded(px(12.))
        .bg(linear_gradient(
            160.,
            linear_color_stop(c(0xFBFBFD), 0.),
            linear_color_stop(c(0xE7E7ED), 1.),
        ))
        .border_1()
        .border_color(c(BORDER))
        .shadow(vec![shadow(ca(0x000000, 0.16), 12., 30., 0.)])
        .child(plug)
        .child(grid)
        .child(side);

    v_flex()
        .flex_1()
        .min_w(px(480.))
        .items_center()
        .gap(px(16.))
        .child(header)
        .child(subline)
        .child(div().pt(px(30.)).child(device))
        .child(
            div()
                .max_w(px(340.))
                .text_size(px(12.))
                .text_color(c(MUTED))
                .text_center()
                .child("Names show on the OLED. They are drawn on the keycaps here only to make editing easier. The − and + buttons switch profiles, as on the device."),
        )
}
