//! Backups screen (DPS-088): list, compare with the card as read, restore
//! as edits.

use dp_workspace::{FileChange, compare};
use gpui_kit::component::button::Button;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;

use crate::panels::section_title;
use crate::studio::Studio;

pub fn render(s: &Studio, cx: &mut Context<Studio>) -> impl IntoElement {
    let theme = cx.theme().clone();
    let serial = s.device_serial();
    let list = s.backups.clone();
    v_flex()
        .size_full()
        .p_4()
        .gap_3()
        .child(
            div()
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Backups"),
        )
        .child(
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(format!(
                    "Every read and save keeps a full copy of the SD card in {}.",
                    s.backup_dir().display()
                )),
        )
        .child(match serial {
            None => div()
                .text_sm()
                .child("Connect or read a duckyPad to see its backups.")
                .into_any_element(),
            Some(serial) if list.is_empty() => div()
                .text_sm()
                .child(format!("No backups yet for duckyPad {serial}."))
                .into_any_element(),
            Some(serial) => v_flex()
                .id("backup-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .gap_1()
                .child(section_title(
                    format!("DUCKYPAD {serial}, NEWEST FIRST"),
                    cx,
                ))
                .children(list.into_iter().enumerate().map(|(i, b)| {
                    let when = b.manifest.created.replace('T', " ");
                    let when = when.get(..19).unwrap_or(&when).to_string();
                    let b_cmp = b.clone();
                    let b_res = b.clone();
                    h_flex()
                        .id(("backup", i))
                        .gap_3()
                        .px_2()
                        .py_1()
                        .rounded(px(6.))
                        .hover(|el| el.bg(theme.list_hover))
                        .child(div().w(px(170.)).text_sm().child(when))
                        .child(
                            div()
                                .w(px(90.))
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child(b.manifest.reason.clone()),
                        )
                        .child(
                            div()
                                .w(px(90.))
                                .text_sm()
                                .child(format!("{} files", b.manifest.files.len())),
                        )
                        .child(
                            div()
                                .w(px(110.))
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child(format!("fw {}", b.manifest.firmware)),
                        )
                        .child(div().flex_1())
                        .child(Button::new(("cmp", i)).small().label("Compare").on_click(
                            cx.listener(move |s, _, window, cx| {
                                show_compare(s, &b_cmp, window, cx);
                            }),
                        ))
                        .child(
                            Button::new(("restore", i))
                                .small()
                                .label("Restore…")
                                .on_click(cx.listener(move |_, _, window, cx| {
                                    confirm_restore(b_res.clone(), window, cx);
                                })),
                        )
                }))
                .into_any_element(),
        })
}

fn show_compare(
    s: &mut Studio,
    b: &dp_sync::Backup,
    window: &mut Window,
    cx: &mut Context<Studio>,
) {
    let (Some(base), Ok(card)) = (s.ws.base().cloned(), b.card()) else {
        window.push_notification(
            Notification::error("Read the duckyPad first, then compare."),
            cx,
        );
        return;
    };
    let changes = compare(&card, &base);
    let lines: Vec<String> = changes
        .iter()
        .map(|c| match c {
            FileChange::Added(p) => format!("added since: {p}"),
            FileChange::Removed(p) => format!("removed since: {p}"),
            FileChange::Changed(p) => format!("changed since: {p}"),
        })
        .collect();
    window.open_alert_dialog(cx, move |alert, _, _| {
        alert
            .title(if lines.is_empty() {
                "Same as the card as read".to_string()
            } else {
                format!("{} files differ from the card as read", lines.len())
            })
            .description(
                lines
                    .iter()
                    .take(40)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
    });
}

fn confirm_restore(b: dp_sync::Backup, window: &mut Window, cx: &mut Context<Studio>) {
    let this = cx.entity().downgrade();
    window.open_alert_dialog(cx, move |alert, _, _| {
        let this = this.clone();
        let b = b.clone();
        alert
            .confirm()
            .title("Restore this backup?")
            .description(
                "The backup replaces your current edits. Nothing is written to the duckyPad until you save and confirm the review, and that save takes a fresh backup first.",
            )
            .ok_text("Load as edits")
            .on_ok(move |_, window, cx| {
                this.update(cx, |s, cx| s.restore(&b, window, cx)).ok();
                true
            })
    });
}
