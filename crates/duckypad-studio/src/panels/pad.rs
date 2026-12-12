//! The duckyPad (2020) front: OLED preview, 15 keycaps in 5 rows of 3 and
//! the + and - buttons (DPS-082), with the profile settings under it
//! (DPS-086).

use dp_model::KeyId;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::panels::{rgb_of, section_title, text_on};
use crate::studio::Studio;

const KEY: f32 = 72.;
const GAP: f32 = 10.;

pub fn render(s: &Studio, cx: &mut Context<Studio>) -> impl IntoElement {
    let theme = cx.theme().clone();
    let mono = theme.mono_font_family.clone();
    let oled = s.ws.oled_lines().unwrap_or_default();
    let selected = s.ws.selected_key();

    let keys: Vec<AnyElement> = KeyId::all()
        .filter_map(|k| s.ws.key_view(k).ok())
        .map(|v| {
            let fill = v.color;
            let is_sel = selected == Some(v.key);
            let key = v.key;
            let label = v.name.clone().map(|n| dp_workspace::shown_name(&n));
            div()
                .id(("key", usize::from(v.key.get())))
                .relative()
                .size(px(KEY))
                .rounded(px(10.))
                .bg(rgb_of(fill))
                .when(v.dimmed, |el| el.opacity(0.35))
                .border_2()
                .border_color(if is_sel {
                    theme.ring
                } else {
                    hsla(0., 0., 0., 0.25)
                })
                .shadow_sm()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_xs()
                        .font_family(mono.clone())
                        .text_color(text_on(fill))
                        .child(label.unwrap_or_default()),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(4.))
                        .left(px(6.))
                        .text_size(px(9.))
                        .text_color(text_on(fill))
                        .opacity(0.7)
                        .child(format!("{}", v.key.get())),
                )
                .when(v.edited, |el| {
                    el.child(
                        div()
                            .absolute()
                            .top(px(5.))
                            .right(px(5.))
                            .size(px(7.))
                            .rounded_full()
                            .bg(theme.primary)
                            .border_1()
                            .border_color(rgb(0xFFFFFF)),
                    )
                })
                .when(v.problem.is_some(), |el| {
                    el.child(
                        div()
                            .absolute()
                            .bottom(px(5.))
                            .right(px(5.))
                            .size(px(9.))
                            .rounded_full()
                            .bg(theme.danger)
                            .border_1()
                            .border_color(rgb(0xFFFFFF)),
                    )
                })
                .on_click(cx.listener(move |s, _, window, cx| s.select_key(key, window, cx)))
                .into_any_element()
        })
        .collect();

    let mut rows = Vec::new();
    let mut it = keys.into_iter();
    for r in 0..5usize {
        let row: Vec<AnyElement> = it.by_ref().take(3).collect();
        rows.push(h_flex().id(("row", r)).gap(px(GAP)).children(row));
    }

    let cfg = s.ws.config().ok();
    let dim = cfg.as_ref().is_none_or(dp_model::ProfileConfig::dim_unused);
    let bg_swatch = cfg
        .as_ref()
        .map(|c| c.bg_color().unwrap_or(dp_model::Rgb::DEFAULT_BG));

    let side_button = |label: &'static str| {
        div()
            .size(px(26.))
            .rounded_full()
            .bg(rgb(0x2A2A2E))
            .border_1()
            .border_color(rgb(0x55555A))
            .flex()
            .items_center()
            .justify_center()
            .text_sm()
            .text_color(rgb(0xDDDDDD))
            .child(label)
    };

    v_flex()
        .w(px(KEY * 3. + GAP * 2. + 56.))
        .h_full()
        .flex_shrink_0()
        .items_center()
        .p_4()
        .gap_4()
        .border_r_1()
        .border_color(theme.border)
        .child(
            v_flex()
                .p_4()
                .gap(px(GAP))
                .rounded(px(18.))
                .bg(rgb(0x1C1C1F))
                .items_center()
                .child(
                    h_flex()
                        .gap_3()
                        .items_center()
                        .child(
                            v_flex()
                                .w(px(KEY * 2. + GAP))
                                .h(px((KEY * 2. + GAP) / 2.))
                                .px_2()
                                .py_1()
                                .bg(rgb(0x000000))
                                .border_1()
                                .border_color(rgb(0x333333))
                                .font_family(mono.clone())
                                .text_size(px(9.5))
                                .line_height(px(13.))
                                .text_color(rgb(0xE8F1FF))
                                .overflow_hidden()
                                .children(oled.into_iter().map(|l| div().child(l))),
                        )
                        .child(
                            v_flex()
                                .gap_2()
                                .child(side_button("+"))
                                .child(side_button("−")),
                        ),
                )
                .children(rows),
        )
        .child(
            v_flex()
                .w_full()
                .gap_2()
                .child(section_title("PROFILE SETTINGS", cx))
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(div().w(px(92.)).text_sm().child("Background"))
                        .child(div().flex_1().child(Input::new(&s.bg_input).small()))
                        .when_some(bg_swatch, |el, c| {
                            el.child(div().size(px(18.)).rounded(px(4.)).bg(rgb_of(c)))
                        }),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(div().w(px(92.)).text_sm().child("Key down"))
                        .child(div().flex_1().child(Input::new(&s.keydown_input).small())),
                )
                .child(
                    Checkbox::new("dim-unused")
                        .label("Dim unused keys")
                        .checked(dim)
                        .on_click(cx.listener(|s, on: &bool, _, cx| {
                            let _ = s.ws.set_dim_unused(*on);
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("Colours as #RRGGBB or 3 numbers. Leave Key down empty for the inverse of the background."),
                ),
        )
}
