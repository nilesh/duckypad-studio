//! Key editor: name, colour, options (DPS-083) and the script editor with
//! diagnostics and the size counter (DPS-084).

use dp_model::ScriptKind;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Editor, Input};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;

use crate::panels::{rgb_of, section_title};
use crate::studio::Studio;

pub fn render(s: &Studio, cx: &mut Context<Studio>) -> impl IntoElement {
    let theme = cx.theme().clone();
    let Some(key) = s.ws.selected_key() else {
        return div().into_any_element();
    };
    let Ok(view) = s.ws.key_view(key) else {
        return div().into_any_element();
    };
    let diag = s.ws.diagnostic(key, s.tab).cloned();
    let script_empty =
        s.ws.script(key, s.tab)
            .map(|t| t.trim().is_empty())
            .unwrap_or(true);
    let status_text = match (&diag, script_empty) {
        (_, true) if s.tab == ScriptKind::Release => {
            "No on-release script. The key does nothing when released.".to_string()
        }
        (_, true) => "No script. The key does nothing when pressed.".to_string(),
        (Some(d), false) => d.summary(),
        (None, false) => "Compiling…".to_string(),
    };
    let status_color = match &diag {
        Some(d) if !script_empty && !d.is_ok() => theme.danger,
        Some(d) if !script_empty && d.warnings().next().is_some() => theme.warning,
        _ => theme.muted_foreground,
    };
    let warnings: Vec<String> = diag
        .as_ref()
        .map(|d| {
            d.warnings()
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

    v_flex()
        .flex_1()
        .min_w_0()
        .h_full()
        .p_4()
        .gap_3()
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("Key {}", key.get())),
                )
                .child(div().size(px(14.)).rounded(px(3.)).bg(rgb_of(view.color)))
                .child(div().flex_1())
                .child(
                    Button::new("clear-key")
                        .small()
                        .danger()
                        .label("Clear key…")
                        .on_click(cx.listener(move |_, _, window, cx| confirm_clear(key, window, cx))),
                ),
        )
        .child(
            h_flex()
                .gap_4()
                .items_end()
                .child(
                    v_flex()
                        .gap_1()
                        .w(px(170.))
                        .child(section_title("NAME (7 SHOWN ON OLED)", cx))
                        .child(Input::new(&s.name_input).small()),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .w(px(170.))
                        .child(section_title("COLOUR", cx))
                        .child(Input::new(&s.key_color_input).small()),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            Checkbox::new("allow-abort")
                                .label("Press any key to abort")
                                .checked(view.allow_abort)
                                .on_click(cx.listener(move |s, on: &bool, window, cx| {
                                    match s.ws.set_allow_abort(key, *on) {
                                        Ok(jobs) => s.schedule_compile(jobs, cx),
                                        Err(e) => window
                                            .push_notification(Notification::error(e.to_string()), cx),
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(
                            Checkbox::new("dont-repeat")
                                .label("Don't repeat while held")
                                .checked(view.dont_repeat)
                                .on_click(cx.listener(move |s, on: &bool, window, cx| {
                                    match s.ws.set_dont_repeat(key, *on) {
                                        Ok(jobs) => s.schedule_compile(jobs, cx),
                                        Err(e) => window
                                            .push_notification(Notification::error(e.to_string()), cx),
                                    }
                                    cx.notify();
                                })),
                        ),
                ),
        )
        .child(
            TabBar::new("script-tabs")
                .underline()
                .selected_index(if s.tab == ScriptKind::Press { 0 } else { 1 })
                .child(Tab::new().label("On press"))
                .child(Tab::new().label(if view.has_release {
                    "On release ●"
                } else {
                    "On release"
                }))
                .on_click(cx.listener(|s, ix: &usize, window, cx| {
                    let tab = if *ix == 0 {
                        ScriptKind::Press
                    } else {
                        ScriptKind::Release
                    };
                    s.select_tab(tab, window, cx);
                })),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .border_1()
                .border_color(theme.border)
                .rounded(px(6.))
                .overflow_hidden()
                .child(
                    Editor::new(&s.editor)
                        .h(relative(1.))
                        .bordered(false)
                        .font_family(theme.mono_font_family.clone())
                        .text_size(theme.mono_font_size),
                ),
        )
        .child(
            v_flex()
                .gap_0p5()
                .child(div().text_sm().text_color(status_color).child(status_text))
                .children(
                    warnings
                        .into_iter()
                        .take(3)
                        .map(|w| div().text_xs().text_color(theme.warning).child(w)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("Scripts are stored as plain text on the SD card. Do not put passwords or other secrets in them."),
                ),
        )
        .into_any_element()
}

fn confirm_clear(key: dp_model::KeyId, window: &mut Window, cx: &mut Context<Studio>) {
    let this = cx.entity().downgrade();
    window.open_alert_dialog(cx, move |alert, _, _| {
        let this = this.clone();
        alert
            .confirm()
            .title(format!("Clear key {}?", key.get()))
            .description("Removes its scripts, name, colour and options from the edits. Revert brings them back until you save.")
            .ok_text("Clear")
            .on_ok(move |_, window, cx| {
                this.update(cx, |s, cx| {
                    if let Err(e) = s.ws.clear_key(key) {
                        window.push_notification(Notification::error(e.to_string()), cx);
                    }
                    s.sync_inputs(window, cx);
                })
                .ok();
                true
            })
    });
}
