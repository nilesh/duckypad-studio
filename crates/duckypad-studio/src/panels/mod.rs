//! Rendering, laid out as the design canvas's Main window: title bar, then
//! the keypad section and the key editor card side by side on #F6F6F8.

pub mod autoswitch;
pub mod backups;
pub mod device;
pub mod editor_card;
pub mod firmware;
pub mod help;
pub mod key_settings;
pub mod keypad;
pub mod popovers;
pub mod script_window;
pub mod sheet;
pub mod titlebar;

use dp_model::KeyId;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Disableable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::design::*;
use crate::studio::{Screen, Studio};

pub fn section_title(text: impl Into<SharedString>, _cx: &App) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(MUTED))
        .child(text.into())
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = match (self.source_label(), self.ws.is_edited()) {
            (Some(src), true) => format!("duckyPad Studio · {src} · edited"),
            (Some(src), false) => format!("duckyPad Studio · {src}"),
            (None, _) => "duckyPad Studio".to_string(),
        };
        window.set_window_title(&title);

        let body: AnyElement = if !self.ws.is_loaded()
            && !matches!(
                self.screen,
                Screen::Help | Screen::AutoSwitch | Screen::Firmware
            ) {
            empty_state(self, cx).into_any_element()
        } else {
            match self.screen {
                Screen::Editor => div()
                    .id("main-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_start()
                            .gap(px(32.))
                            .p(px(32.))
                            .child(keypad::render(self, cx))
                            .child(editor_card::render(self, cx)),
                    )
                    .into_any_element(),
                Screen::Device => padded(device::render(self, cx)),
                Screen::Help => padded(help::render(self, cx)),
                Screen::AutoSwitch => autoswitch::render(self, cx),
                Screen::Firmware => firmware::render(self, cx),
            }
        };

        v_flex()
            .relative()
            .size_full()
            .bg(c(WINDOW_BG))
            .text_color(c(INK))
            .font_family(SANS)
            .child(titlebar::render(self, cx))
            .children(titlebar::banners(self, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(body)
                    .children(busy_overlay(self)),
            )
            // While the Save window is open the main window stays visible
            // but ignores clicks; a click brings the Save window forward.
            .when(self.sheet.is_some(), |el| {
                el.child(
                    div()
                        .id("save-blocker")
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .bg(ca(0x1D1D1F, 0.12))
                        .occlude()
                        .on_click(cx.listener(|s, _, _, cx| s.focus_save_window(cx))),
                )
            })
    }
}

fn padded(el: impl IntoElement) -> AnyElement {
    div().size_full().p(px(16.)).child(el).into_any_element()
}

/// What a running read is doing, with a progress bar when the total is
/// known. Shown under the Read button, or over the card when one is loaded.
fn busy_status(s: &Studio) -> Option<Div> {
    let msg = s.busy.clone()?;
    Some(
        v_flex()
            .w(px(420.))
            .gap(px(10.))
            .items_center()
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(gpui_kit::component::spinner::Spinner::new().color(c(BLUE)))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c(BLUE_INK))
                            .child(msg),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .h(px(6.))
                    .rounded(px(3.))
                    .bg(c(SEGMENT_BG))
                    .overflow_hidden()
                    .when_some(s.busy_fraction, |el, f| {
                        el.child(div().h_full().w(relative(f.clamp(0.02, 1.0))).bg(c(BLUE)))
                    }),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(c(MUTED))
                    .child("The duckyPad's keys pause until it restarts."),
            ),
    )
}

/// Over a loaded card while it is read again or a save resumes; the Save
/// window shows its own progress.
/// Read progress in a card over the window: on start (no card yet) and on
/// later reads, so every read looks the same (Nilesh, 12 Dec 2026).
fn busy_overlay(s: &Studio) -> Option<AnyElement> {
    if s.sheet.is_some() {
        return None;
    }
    let status = busy_status(s)?;
    Some(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(ca(0xF6F6F8, 0.7))
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .bg(c(0xFFFFFF))
                    .border_1()
                    .border_color(c(BORDER))
                    .rounded(px(12.))
                    .p(px(20.))
                    .shadow(vec![shadow(ca(0x000000, 0.12), 8., 24., 0.)])
                    .child(status),
            )
            .into_any_element(),
    )
}

fn empty_state(s: &Studio, cx: &mut Context<Studio>) -> impl IntoElement {
    let st = s.status();
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(12.))
        .child(img(app_icon()).size(px(72.)))
        .child(
            div()
                .text_size(px(20.))
                .font_weight(FontWeight::BOLD)
                .child("No card loaded"),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(c(MUTED))
                .child(if s.busy.is_some() {
                    "Reading your duckyPad. Its profiles appear here when it is done."
                } else if st.can_use {
                    "Read your duckyPad to see and edit its profiles. Its keys pause while it is read."
                } else {
                    "Plug in your duckyPad, or open a copy of its SD card."
                }),
        )
        .child(
            h_flex()
                .gap(px(8.))
                .child(
                    Button::new("empty-read")
                        .primary()
                        .label("Read from duckyPad")
                        .disabled(!st.can_use || s.busy.is_some())
                        .on_click(cx.listener(|s, _, window, cx| s.read_device(window, cx))),
                )
                .child(
                    Button::new("empty-open")
                        .label("Open folder…")
                        .disabled(s.busy.is_some())
                        .on_click(cx.listener(|s, _, window, cx| s.open_folder(window, cx))),
                ),
        )
        .when_some(
            s.read_error.clone().filter(|_| s.busy.is_none()),
            |el, e| {
                el.child(
                    v_flex()
                        .mt(px(12.))
                        .w(px(460.))
                        .p(px(12.))
                        .gap(px(4.))
                        .rounded(px(10.))
                        .bg(c(RED_TINT))
                        .text_size(px(13.))
                        .text_color(c(INK))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("The duckyPad could not be read"),
                        )
                        .child(div().text_color(c(MUTED)).child(format!(
                            "{e}. Check the cable, leave the duckyPad's settings menu if it is open, then choose Read from duckyPad."
                        ))),
                )
            },
        )
}

pub fn confirm_clear(key: KeyId, window: &mut Window, cx: &mut Context<Studio>) {
    let this = cx.entity().downgrade();
    window.open_alert_dialog(cx, move |alert, _, _| {
        let this = this.clone();
        alert
            .confirm()
            .title(format!("Clear key {}?", key.get()))
            .description("Removes its scripts, name, colour and options from the edits. Nothing changes on the duckyPad until you save.")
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
