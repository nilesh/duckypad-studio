//! Toolbar with source and connection status (DPS-080, DPS-081), and the
//! banners for progress, permissions (DPS-090) and interrupted saves.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::*;

use crate::status::{INPUT_MONITORING_URL, Tone};
use crate::studio::{Screen, Studio};

pub fn render(s: &Studio, cx: &mut Context<Studio>) -> impl IntoElement {
    let st = s.status();
    let theme = cx.theme();
    let dot = match st.tone {
        Tone::Good => theme.success,
        Tone::Busy => theme.info,
        Tone::Warn => theme.warning,
        Tone::Bad => theme.danger,
        Tone::Off => theme.muted_foreground,
    };
    let busy = s.busy.is_some();
    let loaded = s.ws.is_loaded();
    let edited = s.ws.is_edited();
    let screen_button = |id: &'static str, label: &'static str, screen: Screen| {
        Button::new(id)
            .ghost()
            .small()
            .label(label)
            .toggled(s.screen == screen)
            .on_click(cx.listener(move |s, _, _, cx| s.show(screen, cx)))
    };
    h_flex()
        .w_full()
        .px_3()
        .py_2()
        .gap_3()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.title_bar)
        .child(
            h_flex()
                .gap_2()
                .child(div().size(px(8.)).rounded_full().bg(dot))
                .child(div().text_sm().child(st.text.clone())),
        )
        .child(div().flex_1())
        .child(screen_button("tb-editor", "Editor", Screen::Editor))
        .child(screen_button("tb-backups", "Backups", Screen::Backups))
        .child(screen_button("tb-device", "Device", Screen::Device))
        .child(screen_button("tb-help", "Help", Screen::Help))
        .child(div().w(px(1.)).h(px(20.)).bg(theme.border))
        .child(
            Button::new("tb-read")
                .small()
                .label("Read from duckyPad")
                .disabled(!st.can_use || busy)
                .on_click(cx.listener(|s, _, window, cx| s.read_device(window, cx))),
        )
        .child(
            Button::new("tb-open")
                .small()
                .label("Open folder…")
                .disabled(busy)
                .on_click(cx.listener(|s, _, window, cx| s.open_folder(window, cx))),
        )
        .child(
            Button::new("tb-revert")
                .small()
                .label("Revert")
                .disabled(!edited || busy)
                .on_click(cx.listener(|s, _, window, cx| s.revert(window, cx))),
        )
        .child(
            Button::new("tb-save")
                .small()
                .primary()
                .label("Save to duckyPad…")
                .disabled(!loaded || busy || !st.can_write)
                .on_click(cx.listener(|s, _, window, cx| s.save(window, cx))),
        )
}

pub fn banners(s: &Studio, cx: &mut Context<Studio>) -> Vec<AnyElement> {
    let st = s.status();
    let mut out = Vec::new();
    let theme = cx.theme();
    if let Some(msg) = &s.busy {
        out.push(
            h_flex()
                .px_3()
                .py_1()
                .gap_2()
                .bg(theme.info.opacity(0.12))
                .child(div().text_sm().child(msg.clone()))
                .into_any_element(),
        );
    }
    if st.needs_permission || s.permission_denied {
        out.push(
            v_flex()
                .px_3()
                .py_2()
                .gap_1()
                .bg(theme.warning.opacity(0.15))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("macOS needs your permission to talk to the duckyPad"),
                )
                .child(div().text_sm().child(
                    "duckyPad Studio exchanges commands with the duckyPad over USB. macOS files this under Input Monitoring. The app does not read your keyboard. Open System Settings, turn on duckyPad Studio under Privacy & Security > Input Monitoring, then choose Retry. You can still open and edit a folder without it.",
                ))
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("perm-open")
                                .small()
                                .primary()
                                .label("Open System Settings")
                                .on_click(|_, _, cx| cx.open_url(INPUT_MONITORING_URL)),
                        )
                        .child(
                            Button::new("perm-retry")
                                .small()
                                .label("Retry")
                                .on_click(cx.listener(|s, _, _, cx| s.retry(cx))),
                        ),
                )
                .into_any_element(),
        );
    }
    if let Some((backup, journal)) = &s.unfinished {
        out.push(
            h_flex()
                .px_3()
                .py_2()
                .gap_3()
                .bg(theme.danger.opacity(0.12))
                .child(div().flex_1().text_sm().child(format!(
                    "A save to this duckyPad stopped after {} of {} changes. Backup: {}",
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
