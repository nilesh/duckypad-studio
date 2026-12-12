//! Help screen with search (DPS-091).

use dp_workspace::search_help;
use gpui_kit::component::input::Input;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::studio::Studio;

pub fn render(s: &Studio, cx: &mut Context<Studio>) -> impl IntoElement {
    let theme = cx.theme().clone();
    let query = s.help_input.read(cx).value().to_string();
    let topics = search_help(&query);
    v_flex()
        .size_full()
        .p_4()
        .gap_3()
        .child(
            div()
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Help"),
        )
        .child(div().w(px(360.)).child(Input::new(&s.help_input)))
        .child(
            v_flex()
                .id("help-topics")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .gap_4()
                .when(topics.is_empty(), |el| {
                    el.child(
                        div()
                            .text_sm()
                            .child(format!("No help topic mentions \"{query}\".")),
                    )
                })
                .children(topics.into_iter().map(|t| {
                    v_flex()
                        .max_w(px(720.))
                        .gap_1()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(t.title))
                        .children(t.body.split("\n\n").map(|p| {
                            div()
                                .text_sm()
                                .text_color(theme.foreground.opacity(0.85))
                                .child(p.to_string())
                        }))
                })),
        )
}
