//! Device settings and keyboard layouts (DPS-089). Read-only settings; the
//! device changes them itself (hold +).

use dp_workspace::{KEYMAPS, layout_name};
use gpui_kit::component::button::Button;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::panels::section_title;
use crate::studio::Studio;

pub fn render(s: &Studio, cx: &mut Context<Studio>) -> impl IntoElement {
    let theme = cx.theme().clone();
    let card = s.ws.card();
    let settings = card.and_then(|c| c.device_settings().ok().flatten());
    let row = |label: &'static str, value: String| {
        h_flex()
            .gap_3()
            .child(
                div()
                    .w(px(140.))
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(label),
            )
            .child(div().text_sm().child(value))
    };
    let on_card: Vec<String> = card
        .map(|c| c.keymaps().into_iter().map(|(name, _)| name).collect())
        .unwrap_or_default();
    let missing: Vec<(&'static str, &'static str)> = KEYMAPS
        .iter()
        .filter(|(f, _)| !on_card.iter().any(|n| n.ends_with(f)))
        .copied()
        .collect();
    v_flex()
        .size_full()
        .p_4()
        .gap_4()
        .child(
            div()
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Device"),
        )
        .child(
            v_flex()
                .gap_1()
                .child(section_title("SETTINGS STORED ON THE CARD", cx))
                .child(match &settings {
                    None => div()
                        .text_sm()
                        .child("No dpp_config.txt on this card.")
                        .into_any_element(),
                    Some(d) => v_flex()
                        .gap_1()
                        .child(row(
                            "Keyboard layout",
                            d.layout_name()
                                .unwrap_or("English (US), built in")
                                .to_string(),
                        ))
                        .child(row(
                            "Sleep after",
                            match d.sleep_after_seconds() {
                                Some(sec) if sec >= 3600 => format!("{} h", sec / 3600),
                                Some(sec) => format!("{} min", sec / 60),
                                None => "Never".into(),
                            },
                        ))
                        .child(row(
                            "Brightness",
                            d.brightness_percent()
                                .map_or("Unknown".into(), |p| format!("{p} %")),
                        ))
                        .into_any_element(),
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("Change these on the duckyPad: hold + to open its settings."),
                ),
        )
        .child(
            v_flex()
                .gap_1()
                .child(section_title("KEYBOARD LAYOUTS ON THE CARD", cx))
                .children(on_card.iter().map(|n| div().text_sm().child(n.clone())))
                .when(on_card.is_empty(), |el| {
                    el.child(
                        div()
                            .text_sm()
                            .child("None. English (US) is built into the firmware."),
                    )
                }),
        )
        .child(
            v_flex()
                .id("add-layouts")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .gap_1()
                .child(section_title(
                    "ADD AN OFFICIAL LAYOUT (WRITTEN WITH YOUR NEXT SAVE)",
                    cx,
                ))
                .children(missing.into_iter().enumerate().map(|(i, (file, text))| {
                    h_flex()
                        .gap_3()
                        .child(
                            div()
                                .w(px(200.))
                                .text_sm()
                                .child(layout_name(file).to_string()),
                        )
                        .child(Button::new(("add-km", i)).xsmall().label("Add").on_click(
                            cx.listener(move |s, _, window, cx| {
                                match s.ws.add_keymap(file, text) {
                                    Ok(()) => window.push_notification(
                                        Notification::info(format!(
                                            "{} added. Save to write it to the card.",
                                            layout_name(file)
                                        )),
                                        cx,
                                    ),
                                    Err(e) => window
                                        .push_notification(Notification::error(e.to_string()), cx),
                                }
                                cx.notify();
                            }),
                        ))
                })),
        )
}
