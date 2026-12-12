//! Profile list and menu (DPS-085).

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::panels::section_title;
use crate::studio::Studio;

#[derive(Clone, Copy)]
enum NameAction {
    Add,
    Duplicate,
    Rename,
}

pub fn render(s: &Studio, cx: &mut Context<Studio>) -> impl IntoElement {
    let theme = cx.theme().clone();
    let selected = s.ws.selected_profile().map(str::to_string);
    let edited: Vec<Option<String>> = s.ws.edited_profiles();
    let rows = s.ws.profiles().into_iter().enumerate().map(|(i, p)| {
        let is_sel = selected.as_deref() == Some(p.name.as_str());
        let is_edited = edited.contains(&Some(p.name.clone()));
        let name = p.name.clone();
        h_flex()
            .id(("profile", i))
            .w_full()
            .px_2()
            .py_1()
            .gap_2()
            .rounded(px(6.))
            .when(is_sel, |el| el.bg(theme.list_active))
            .hover(|el| el.bg(theme.list_hover))
            .child(
                div()
                    .w(px(22.))
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("{}", p.number)),
            )
            .child(div().flex_1().text_sm().truncate().child(p.name.clone()))
            .when(is_edited, |el| {
                el.child(div().size(px(6.)).rounded_full().bg(theme.primary))
            })
            .when(!p.loaded_by_firmware, |el| {
                el.child(
                    div()
                        .text_xs()
                        .text_color(theme.warning)
                        .child("Not loaded"),
                )
            })
            .on_click(cx.listener(move |s, _, window, cx| s.select_profile(&name, window, cx)))
    });
    let has_sel = selected.is_some();
    let sel = selected.clone().unwrap_or_default();
    let sel_up = sel.clone();
    let sel_down = sel.clone();
    let sel_del = sel.clone();
    v_flex()
        .w(px(220.))
        .h_full()
        .flex_shrink_0()
        .p_2()
        .gap_2()
        .border_r_1()
        .border_color(theme.border)
        .bg(theme.sidebar)
        .child(section_title("PROFILES", cx))
        .child(
            v_flex()
                .id("profile-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .gap_0p5()
                .children(rows),
        )
        .child(
            h_flex()
                .gap_1()
                .flex_wrap()
                .child(
                    Button::new("p-add")
                        .xsmall()
                        .label("Add")
                        .on_click(cx.listener(|s, _, window, cx| {
                            open_name_dialog(s, NameAction::Add, window, cx);
                        })),
                )
                .child(
                    Button::new("p-dup")
                        .xsmall()
                        .label("Duplicate")
                        .disabled(!has_sel)
                        .on_click(cx.listener(|s, _, window, cx| {
                            open_name_dialog(s, NameAction::Duplicate, window, cx);
                        })),
                )
                .child(
                    Button::new("p-ren")
                        .xsmall()
                        .label("Rename")
                        .disabled(!has_sel)
                        .on_click(cx.listener(|s, _, window, cx| {
                            open_name_dialog(s, NameAction::Rename, window, cx);
                        })),
                )
                .child(
                    Button::new("p-up")
                        .xsmall()
                        .label("Up")
                        .disabled(!has_sel)
                        .on_click(cx.listener(move |s, _, window, cx| {
                            if let Err(e) = s.ws.move_profile(&sel_up, -1) {
                                window.push_notification(Notification::error(e.to_string()), cx);
                            }
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("p-down")
                        .xsmall()
                        .label("Down")
                        .disabled(!has_sel)
                        .on_click(cx.listener(move |s, _, window, cx| {
                            if let Err(e) = s.ws.move_profile(&sel_down, 1) {
                                window.push_notification(Notification::error(e.to_string()), cx);
                            }
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("p-del")
                        .xsmall()
                        .danger()
                        .label("Delete")
                        .disabled(!has_sel)
                        .on_click(cx.listener(move |_, _, window, cx| {
                            confirm_delete(sel_del.clone(), window, cx);
                        })),
                ),
        )
}

fn confirm_delete(name: String, window: &mut Window, cx: &mut Context<Studio>) {
    let this = cx.entity().downgrade();
    window.open_alert_dialog(cx, move |alert, _, _| {
        let this = this.clone();
        let name = name.clone();
        alert
            .confirm()
            .title(format!("Delete profile {name}?"))
            .description(
                "The profile is removed from the edits now. Its folder is deleted from the card only when you save and confirm the review.",
            )
            .ok_text("Delete")
            .on_ok(move |_, window, cx| {
                this.update(cx, |s, cx| {
                    if let Err(e) = s.ws.delete_profile(&name) {
                        window.push_notification(Notification::error(e.to_string()), cx);
                    }
                    s.sync_inputs(window, cx);
                })
                .ok();
                true
            })
    });
}

fn open_name_dialog(
    s: &mut Studio,
    action: NameAction,
    window: &mut Window,
    cx: &mut Context<Studio>,
) {
    let current = s.ws.selected_profile().unwrap_or_default().to_string();
    let initial = match action {
        NameAction::Add => String::new(),
        NameAction::Duplicate => format!("{current} copy").chars().take(15).collect(),
        NameAction::Rename => current.clone(),
    };
    let input = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("1 to 15 characters")
            .default_value(initial)
    });
    let title = match action {
        NameAction::Add => "New profile".to_string(),
        NameAction::Duplicate => format!("Duplicate {current}"),
        NameAction::Rename => format!("Rename {current}"),
    };
    let ok_label = match action {
        NameAction::Add => "Add",
        NameAction::Duplicate => "Duplicate",
        NameAction::Rename => "Rename",
    };
    let this = cx.entity().downgrade();
    let focus_once = std::cell::Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if focus_once.replace(false) {
            input.focus_handle(cx).focus(window, cx);
        }
        let input2 = input.clone();
        let this = this.clone();
        let current = current.clone();
        let error = cx.theme().danger;
        dialog
            .title(title.clone())
            .w(px(380.))
            .child(
                v_flex()
                    .gap_2()
                    .child(Input::new(&input))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Letters, digits, spaces and punctuation. The duckyPad (2020) loads up to 31 profiles."),
                    )
                    .child(div().text_xs().text_color(error)),
            )
            .footer(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("name-cancel")
                            .label("Cancel")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(Button::new("name-ok").primary().label(ok_label).on_click(
                        move |_, window, cx| {
                            let value = input2.read(cx).value().trim().to_string();
                            let result = this
                                .update(cx, |s, cx| {
                                    let r = match action {
                                        NameAction::Add => s.ws.add_profile(&value),
                                        NameAction::Duplicate => {
                                            s.ws.duplicate_profile(&current, &value)
                                        }
                                        NameAction::Rename => s.ws.rename_profile(&current, &value),
                                    };
                                    if r.is_ok() {
                                        s.sync_inputs(window, cx);
                                    }
                                    r
                                })
                                .ok();
                            match result {
                                Some(Ok(())) => window.close_dialog(cx),
                                Some(Err(e)) => {
                                    window.push_notification(Notification::error(e.to_string()), cx);
                                }
                                None => window.close_dialog(cx),
                            }
                        },
                    )),
            )
    });
}
