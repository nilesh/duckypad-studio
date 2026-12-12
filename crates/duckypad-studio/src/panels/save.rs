//! Save review (DPS-087): every file the save writes or deletes, with a
//! second confirmation when profile folders are deleted.

use dp_workspace::PreparedSave;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::studio::{Studio, describe_op};

pub fn open_review(
    _: &mut Studio,
    prepared: PreparedSave,
    window: &mut Window,
    cx: &mut Context<Studio>,
) {
    let this = cx.entity().downgrade();
    let rows: Vec<(String, &'static str)> = prepared.plan.ops.iter().map(describe_op).collect();
    let deletes_folders = prepared.plan.deletes_folders();
    let bytes = prepared.plan.bytes_to_write();
    let count = rows.len();
    window.open_dialog(cx, move |dialog, _, cx| {
        let theme = cx.theme().clone();
        let this = this.clone();
        let prepared = prepared.clone();
        dialog
            .title("Review the save")
            .w(px(620.))
            .child(
                v_flex()
                    .gap_2()
                    .child(div().text_sm().child(format!(
                        "{count} changes, {bytes} bytes to write. The app reads the card again and takes a full backup first; if the card changed since it was read, nothing is written."
                    )))
                    .child(
                        v_flex()
                            .id("review-list")
                            .max_h(px(320.))
                            .overflow_y_scroll()
                            .border_1()
                            .border_color(theme.border)
                            .rounded(px(6.))
                            .p_2()
                            .gap_0p5()
                            .children(rows.iter().map(|(path, what)| {
                                let danger = what.starts_with("delete");
                                h_flex()
                                    .gap_3()
                                    .text_sm()
                                    .child(
                                        div()
                                            .w(px(90.))
                                            .text_color(if danger {
                                                theme.danger
                                            } else {
                                                theme.muted_foreground
                                            })
                                            .child(*what),
                                    )
                                    .child(
                                        div()
                                            .font_family(theme.mono_font_family.clone())
                                            .child(path.clone()),
                                    )
                            })),
                    )
                    .when(deletes_folders, |el| {
                        el.child(div().text_sm().text_color(theme.danger).child(
                            "This save deletes profile folders from the card. You will be asked to confirm again.",
                        ))
                    })
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("The duckyPad's keys pause during the save and it restarts at the end."),
                    ),
            )
            .footer(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("review-cancel")
                            .label("Cancel")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("review-save")
                            .label(if deletes_folders {
                                "Delete folders and save…"
                            } else {
                                "Save"
                            })
                            .map(|b| if deletes_folders { b.danger() } else { b.primary() })
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                let this = this.clone();
                                let prepared = prepared.clone();
                                if deletes_folders {
                                    confirm_folder_delete(this, prepared, window, cx);
                                } else {
                                    this.update(cx, |s, cx| s.run_save(prepared, window, cx)).ok();
                                }
                            }),
                    ),
            )
    });
}

fn confirm_folder_delete(
    this: WeakEntity<Studio>,
    prepared: PreparedSave,
    window: &mut Window,
    cx: &mut App,
) {
    let folders: Vec<String> = prepared
        .plan
        .ops
        .iter()
        .filter(|o| matches!(o, dp_sync::Op::RmDir { .. }))
        .map(|o| o.path().to_string())
        .collect();
    window.open_alert_dialog(cx, move |alert, _, _| {
        let this = this.clone();
        let prepared = prepared.clone();
        alert
            .confirm()
            .title("Delete these folders from the SD card?")
            .description(format!(
                "{}\n\nA full backup is taken before anything is written.",
                folders.join("\n")
            ))
            .ok_text("Delete and save")
            .on_ok(move |_, window, cx| {
                let prepared = prepared.clone();
                this.update(cx, |s, cx| s.run_save(prepared, window, cx))
                    .ok();
                true
            })
    });
}
