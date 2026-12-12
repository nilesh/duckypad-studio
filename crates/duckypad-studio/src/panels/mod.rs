//! Rendering. Each submodule draws one part of the window from `Studio`
//! state and calls `Studio` or `Workspace` methods on events.

pub mod backups;
pub mod device;
pub mod help;
pub mod key_panel;
pub mod pad;
pub mod profiles;
pub mod save;
pub mod toolbar;

use dp_model::Rgb;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::*;

use crate::studio::{Screen, Studio};

/// GPUI colour for a card colour.
pub fn rgb_of(c: Rgb) -> Rgba {
    rgb((u32::from(c.0) << 16) | (u32::from(c.1) << 8) | u32::from(c.2))
}

/// Black or white text, whichever reads better on `c`.
pub fn text_on(c: Rgb) -> Rgba {
    let lum = 0.299 * f32::from(c.0) + 0.587 * f32::from(c.1) + 0.114 * f32::from(c.2);
    if lum > 150.0 {
        rgb(0x111111)
    } else {
        rgb(0xFFFFFF)
    }
}

pub fn section_title(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().muted_foreground)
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
                Screen::Editor => h_flex()
                    .size_full()
                    .items_start()
                    .child(profiles::render(self, cx))
                    .child(pad::render(self, cx))
                    .child(key_panel::render(self, cx))
                    .into_any_element(),
                Screen::Backups => backups::render(self, cx).into_any_element(),
                Screen::Device => device::render(self, cx).into_any_element(),
                Screen::Help => help::render(self, cx).into_any_element(),
            }
        };

        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(toolbar::render(self, cx))
            .children(toolbar::banners(self, cx))
            .child(div().flex_1().min_h_0().overflow_hidden().child(body))
    }
}

fn empty_state(s: &Studio, cx: &mut Context<Studio>) -> impl IntoElement {
    let st = s.status();
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap_3()
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::SEMIBOLD)
                .child("No card loaded"),
        )
        .child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(if st.can_use {
                    "Read your duckyPad to see and edit its profiles."
                } else {
                    "Plug in your duckyPad, or open a copy of its SD card."
                }),
        )
        .child(
            h_flex()
                .gap_2()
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
