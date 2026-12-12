//! The save sheet (Save.dc.html): review of the planned file operations,
//! then the steps while saving (DPS-087).

use dp_sync::Op;
use gpui_kit::component::{Icon, IconName, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::design::*;
use crate::studio::{SAVE_STEPS, SaveSheet, Studio, why_op};

fn button(id: &'static str, primary: bool) -> Stateful<Div> {
    h_flex()
        .id(id)
        .min_h(px(34.))
        .px(px(14.))
        .gap(px(6.))
        .rounded(px(7.))
        .border_1()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .map(|el| {
            if primary {
                el.bg(c(BLUE)).border_color(c(BLUE)).text_color(c(0xFFFFFF))
            } else {
                el.bg(c(0xFFFFFF))
                    .border_color(c(BORDER))
                    .text_color(c(INK))
            }
        })
}

fn op_cell(op: &Op) -> (&'static str, u32) {
    match op {
        Op::Write { .. } => ("Write", BLUE_INK),
        Op::Delete { .. } => ("Delete", AMBER_INK),
        Op::MkDir { .. } => ("New folder", BLUE_INK),
        Op::RmDir { .. } => ("Delete folder", RED),
    }
}

fn review(s: &Studio, sheet: &SaveSheet, cx: &mut Context<Studio>) -> Div {
    let plan = &sheet.prepared.plan;
    let files = plan
        .ops
        .iter()
        .filter(|o| matches!(o, Op::Write { .. } | Op::Delete { .. }))
        .count();
    let deletes_folders = plan.deletes_folders();
    let profiles: Vec<String> = s.ws.edited_profiles().into_iter().flatten().collect();
    let serial = s
        .device_serial()
        .unwrap_or_else(|| "of this duckyPad".into());
    let head = |t: &'static str, w: f32| {
        div()
            .w(relative(w))
            .px(px(12.))
            .py(px(9.))
            .bg(c(WINDOW_BG))
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(INK_2))
            .child(t)
    };
    let rows = plan.ops.iter().map(|op| {
        let (label, color) = op_cell(op);
        h_flex()
            .border_t_1()
            .border_color(c(BORDER_SOFT))
            .text_size(px(13.))
            .child(
                div()
                    .w(relative(0.16))
                    .px(px(12.))
                    .py(px(9.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(color))
                    .child(label),
            )
            .child(
                div()
                    .w(relative(0.52))
                    .px(px(12.))
                    .py(px(9.))
                    .font_family(MONO)
                    .text_size(px(12.))
                    .truncate()
                    .child(op.path().to_string()),
            )
            .child(
                div()
                    .w(relative(0.32))
                    .px(px(12.))
                    .py(px(9.))
                    .text_color(c(MUTED))
                    .child(why_op(op)),
            )
    });
    v_flex()
        .gap(px(20.))
        .child(
            v_flex()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(20.))
                        .font_weight(FontWeight::BOLD)
                        .child(match files {
                            1 => "Save 1 changed file to duckyPad".to_string(),
                            n => format!("Save {n} changed files to duckyPad"),
                        }),
                )
                .child(div().text_size(px(13.)).text_color(c(MUTED)).child(format!(
                    "{}. Only files that differ from the card as read are written.",
                    match profiles.len() {
                        0 => "Card settings".to_string(),
                        1 => format!("Profile {}", profiles.join("")),
                        _ => format!("Profiles {}", profiles.join(", ")),
                    }
                ))),
        )
        .child(
            h_flex()
                .items_start()
                .gap(px(12.))
                .px(px(14.))
                .py(px(12.))
                .rounded(px(10.))
                .border_1()
                .border_color(c(0xCDE7D4))
                .bg(c(0xF1F9F3))
                .child(Icon::new(IconName::Check).size(px(18.)).text_color(c(GREEN_INK)))
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .child("Backup first. Before writing, the app reads the card again and keeps a full copy. If the card changed since you read it, nothing is written and your edits are kept."),
                ),
        )
        .child(
            v_flex()
                .gap(px(8.))
                .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child("Planned file operations"))
                .child(
                    v_flex()
                        .id("ops")
                        .max_h(px(260.))
                        .overflow_y_scroll()
                        .border_1()
                        .border_color(c(BORDER_SOFT))
                        .rounded(px(10.))
                        .overflow_hidden()
                        .child(
                            h_flex()
                                .child(head("Operation", 0.16))
                                .child(head("File", 0.52))
                                .child(head("Why", 0.32)),
                        )
                        .children(rows),
                ),
        )
        .child(
            v_flex()
                .gap(px(6.))
                .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child("After writing"))
                .child(
                    v_flex()
                        .pl(px(6.))
                        .text_size(px(13.))
                        .line_height(px(22.))
                        .child("1.  Reset the duckyPad and wait 5 seconds.")
                        .child(format!("2.  Reconnect and match serial {serial}."))
                        .child("3.  Read the card again and compare it with this plan."),
                ),
        )
        .when(deletes_folders, |el| {
            el.child(
                div()
                    .text_size(px(13.))
                    .text_color(c(RED))
                    .child("This save deletes profile folders from the card. You will be asked to confirm."),
            )
        })
        .child(
            v_flex()
                .gap(px(6.))
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(c(MUTED))
                .child("Keys pause until the reset finishes.")
                .child("Scripts are stored as plain text on the SD card. Don't put passwords in macros."),
        )
        .child(
            h_flex()
                .justify_end()
                .gap(px(10.))
                .child(button("sheet-cancel", false).child("Cancel").on_click(cx.listener(|s, _, _, cx| {
                    s.sheet = None;
                    cx.notify();
                })))
                .child(
                    button("sheet-write", true)
                        .child(match files {
                            1 => "Write 1 file".to_string(),
                            n => format!("Write {n} files"),
                        })
                        .on_click(cx.listener(move |s, _, window, cx| {
                            let Some(sheet) = s.sheet.clone() else {
                                return;
                            };
                            if sheet.prepared.plan.deletes_folders() {
                                confirm_folder_delete(sheet, window, cx);
                            } else {
                                s.run_save(sheet.prepared, window, cx);
                            }
                        })),
                ),
        )
}

fn confirm_folder_delete(sheet: SaveSheet, window: &mut Window, cx: &mut Context<Studio>) {
    let folders: Vec<String> = sheet
        .prepared
        .plan
        .ops
        .iter()
        .filter(|o| matches!(o, Op::RmDir { .. }))
        .map(|o| o.path().to_string())
        .collect();
    let this = cx.entity().downgrade();
    window.open_alert_dialog(cx, move |alert, _, _| {
        let this = this.clone();
        let prepared = sheet.prepared.clone();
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

fn progress(s: &Studio, step: usize) -> Div {
    let files = s.sheet.as_ref().map_or(0, |sh| {
        sh.prepared
            .plan
            .ops
            .iter()
            .filter(|o| matches!(o, Op::Write { .. } | Op::Delete { .. }))
            .count()
    });
    let steps = SAVE_STEPS.iter().enumerate().map(|(i, label)| {
        let done = i < step;
        let run = i == step;
        let label = if i == 1 {
            format!("Write {files} files")
        } else {
            (*label).to_string()
        };
        h_flex()
            .gap(px(12.))
            .px(px(4.))
            .py(px(9.))
            .border_b_1()
            .border_color(c(0xEFEFF2))
            .text_size(px(13.))
            .child(
                div()
                    .size(px(20.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .map(|el| {
                        if done {
                            el.bg(c(GREEN)).text_color(c(0xFFFFFF)).child("✓")
                        } else if run {
                            el.bg(c(BLUE)).text_color(c(0xFFFFFF)).child("•")
                        } else {
                            el.border_1().border_color(c(0xB8B8C0))
                        }
                    }),
            )
            .child(div().flex_1().child(label))
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(if done {
                        GREEN_INK
                    } else if run {
                        BLUE_INK
                    } else {
                        MUTED_2
                    }))
                    .child(if done {
                        "Done"
                    } else if run {
                        "In progress"
                    } else {
                        "Waiting"
                    }),
            )
    });
    let fraction = (step as f32 + 0.5) / SAVE_STEPS.len() as f32;
    v_flex()
        .gap(px(18.))
        .child(
            v_flex()
                .gap(px(6.))
                .child(div().text_size(px(20.)).font_weight(FontWeight::BOLD).child("Saving to duckyPad"))
                .child(div().text_size(px(13.)).text_color(c(MUTED)).child(
                    "Don't unplug the device. If it disconnects, the journal lets you resume when it is back.",
                )),
        )
        .child(v_flex().gap(px(2.)).children(steps))
        .child(
            div()
                .h(px(6.))
                .rounded(px(3.))
                .bg(c(SEGMENT_BG))
                .overflow_hidden()
                .child(div().h_full().w(relative(fraction.min(1.0))).bg(c(BLUE))),
        )
        .when_some(s.busy.clone(), |el, msg| {
            el.child(div().text_size(px(12.)).text_color(c(MUTED)).child(msg))
        })
}

pub fn render(s: &Studio, cx: &mut Context<Studio>) -> Option<AnyElement> {
    let sheet = s.sheet.clone()?;
    let content = match sheet.step {
        None => review(s, &sheet, cx),
        Some(step) => progress(s, step),
    };
    Some(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(c(SHEET_BACKDROP))
            .occlude()
            .flex()
            .justify_center()
            .pt(px(40.))
            .px(px(16.))
            .child(
                v_flex()
                    .id("save-sheet")
                    .w_full()
                    .max_w(px(680.))
                    .max_h(relative(0.92))
                    .overflow_y_scroll()
                    .bg(c(0xFFFFFF))
                    .border_1()
                    .border_color(c(BORDER))
                    .rounded(px(14.))
                    .p(px(28.))
                    .text_color(c(INK))
                    .font_family(SANS)
                    .child(content),
            )
            .into_any_element(),
    )
}
