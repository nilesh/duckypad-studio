//! The key editor card of Main.dc.html: name on the screen, the script box
//! with its When pressed / When released switch, status and size footer, and
//! the key settings by scope (`key_settings`, DPS-093).

use dp_model::{Rgb, ScriptKind};
use gpui_kit::component::input::{Editor, Input};
use gpui_kit::component::{Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::design::*;
use crate::studio::Studio;

fn segment(id: &'static str, label: &'static str, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(12.))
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
        .child(label)
}

/// A selected swatch gets the mockup's 2px ring with a 2px gap.
pub fn ring(on: bool) -> Vec<BoxShadow> {
    if on {
        vec![shadow(c(INK), 0., 0., 4.), shadow(c(0xFFFFFF), 0., 0., 2.)]
    } else {
        Vec::new()
    }
}

pub fn swatch(id: (&'static str, usize), color: Rgb, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(26.))
        .rounded_full()
        .bg(of(color))
        .when(color == Rgb(0xF4, 0xF4, 0xF6), |el| {
            el.border_1().border_color(c(0xB8B8C0))
        })
        .shadow(ring(on))
}

pub fn render(s: &Studio, cx: &mut Context<Studio>) -> impl IntoElement {
    let Some(key) = s.ws.selected_key() else {
        return div().into_any_element();
    };
    let Ok(view) = s.ws.key_view(key) else {
        return div().into_any_element();
    };
    let name_len = view.name.as_deref().map_or(0, |n| n.chars().count().min(7));
    let diag = s.ws.diagnostic(key, s.tab).cloned();
    let empty =
        s.ws.script(key, s.tab)
            .map(|t| t.trim().is_empty())
            .unwrap_or(true);
    let size = if empty {
        0
    } else {
        diag.as_ref()
            .and_then(|d| d.compiled)
            .map_or(0, |c| c.bytes)
    };

    let status: AnyElement = match &diag {
        _ if empty => div().into_any_element(),
        None => div()
            .text_size(px(12.))
            .text_color(c(MUTED))
            .child("Compiling…")
            .into_any_element(),
        Some(d) if d.is_ok() => {
            let warnings = d.warnings().count();
            h_flex()
                .gap(px(5.))
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(if warnings > 0 { AMBER_INK } else { GREEN_INK }))
                .child(
                    Icon::new(if warnings > 0 {
                        IconName::TriangleAlert
                    } else {
                        IconName::Check
                    })
                    .size(px(13.)),
                )
                .child(match warnings {
                    0 => "No errors".to_string(),
                    1 => "1 warning".to_string(),
                    n => format!("{n} warnings"),
                })
                .into_any_element()
        }
        Some(d) => h_flex()
            .min_w_0()
            .gap(px(5.))
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(RED))
            .child(Icon::new(IconName::CircleX).size(px(13.)))
            .child(div().truncate().child(d.summary()))
            .into_any_element(),
    };
    let messages: Vec<String> = diag
        .as_ref()
        .filter(|_| !empty)
        .map(|d| {
            d.lints
                .iter()
                .filter(|l| l.level != dp_script::LintLevel::Hint)
                .map(|l| {
                    if l.line > 0 {
                        format!("Line {}: {}", l.line, l.message)
                    } else {
                        l.message.clone()
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let script_box = v_flex()
        .border_1()
        .border_color(c(BORDER_SOFT))
        .rounded(px(10.))
        .overflow_hidden()
        .child(
            h_flex()
                .gap(px(10.))
                .px(px(10.))
                .py(px(8.))
                .border_b_1()
                .border_color(c(BORDER_SOFT))
                .bg(c(PANEL_BG))
                .child(
                    h_flex()
                        .p(px(2.))
                        .rounded(px(7.))
                        .bg(c(SEGMENT_BG))
                        .child(
                            segment("when-pressed", "When pressed", s.tab == ScriptKind::Press)
                                .on_click(cx.listener(|s, _, window, cx| {
                                    s.select_tab(ScriptKind::Press, window, cx)
                                })),
                        )
                        .child(
                            segment(
                                "when-released",
                                "When released",
                                s.tab == ScriptKind::Release,
                            )
                            .on_click(cx.listener(
                                |s, _, window, cx| s.select_tab(ScriptKind::Release, window, cx),
                            )),
                        ),
                )
                .child(div().flex_1())
                .child(status)
                .child(
                    h_flex()
                        .id("open-script-window")
                        .size(px(28.))
                        .ml(px(4.))
                        .justify_center()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(c(BORDER))
                        .bg(c(0xFFFFFF))
                        .child(lucide("maximize-2").size(px(14.)).text_color(c(INK)))
                        .tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(
                                "Open in a large editor (Shift+Cmd+E)",
                            )
                            .build(window, cx)
                        })
                        .on_click(cx.listener(|s, _, _, cx| s.open_script_window(cx))),
                ),
        )
        .child(
            // 8 lines of 14 px code, then it scrolls (DPS-094).
            div().h(px(200.)).bg(c(0xFFFFFF)).py(px(8.)).child(
                Editor::new(&s.editor)
                    .h(relative(1.))
                    .bordered(false)
                    .font_family(MONO)
                    .text_size(px(14.)),
            ),
        )
        .children(messages.into_iter().take(3).map(|m| {
            div()
                .px(px(12.))
                .py(px(4.))
                .border_t_1()
                .border_color(c(BORDER_SOFT))
                .text_size(px(12.))
                .text_color(c(AMBER_INK))
                .child(m)
        }))
        .child(
            h_flex()
                .justify_between()
                .px(px(12.))
                .py(px(7.))
                .border_t_1()
                .border_color(c(BORDER_SOFT))
                .bg(c(PANEL_BG))
                .text_size(px(12.))
                .text_color(c(MUTED))
                .child(format!(
                    "{} of {} bytes",
                    thousands(size),
                    thousands(dp_workspace::CODE_LIMIT)
                ))
                .child("Compiled for DSVM 2"),
        );

    v_flex()
        .flex_1()
        .min_w(px(440.))
        .bg(c(0xFFFFFF))
        .border_1()
        .border_color(c(BORDER_SOFT))
        .rounded(px(14.))
        .p(px(24.))
        .gap(px(18.))
        .text_color(c(INK))
        .child(
            v_flex()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(MUTED))
                        .child(format!("KEY {} · NAME ON THE SCREEN", key.get())),
                )
                .child(
                    h_flex()
                        .gap(px(10.))
                        .child(div().w(px(140.)).child(Input::new(&s.name_input).large()))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(c(MUTED_2))
                                .child(format!("{name_len} of 7 characters")),
                        ),
                ),
        )
        .child(script_box)
        .child(crate::panels::key_settings::render(s, key, cx))
        .into_any_element()
}

/// 57344 -> "57,344".
pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}
