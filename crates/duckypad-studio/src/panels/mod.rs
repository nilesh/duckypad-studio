//! Rendering, laid out as the design canvas's Main window: title bar, then
//! the keypad section and the key editor card side by side on #F6F6F8.

pub mod backups;
pub mod device;
pub mod editor_card;
pub mod help;
pub mod keypad;
pub mod popovers;
pub mod sheet;
pub mod titlebar;

use dp_model::KeyId;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Disableable as _, WindowExt as _, h_flex, v_flex};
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

        let body: AnyElement = if !self.ws.is_loaded() && self.screen != Screen::Help {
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
                Screen::Backups => padded(backups::render(self, cx)),
                Screen::Device => padded(device::render(self, cx)),
                Screen::Help => padded(help::render(self, cx)),
            }
        };

        v_flex()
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
                    .children(sheet::render(self, cx)),
            )
    }
}

fn padded(el: impl IntoElement) -> AnyElement {
    div().size_full().p(px(16.)).child(el).into_any_element()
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
                .child(if st.can_use {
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
