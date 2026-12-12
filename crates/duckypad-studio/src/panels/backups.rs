//! The Backups window (Backups.dc.html, DPS-088): backups of this duckyPad
//! newest first on the left; the selected one compared with the card as
//! read, its details, and Restore on the right.

use chrono::{DateTime, Local};
use dp_workspace::FileChange;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::design::*;
use crate::studio::Studio;

fn when(created: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(created)
        .ok()
        .map(|t| t.with_timezone(&Local))
}

/// `Read`, `Before save`, `Before restore` and the colours of their badge.
fn kind(reason: &str) -> (&'static str, u32, u32) {
    match reason {
        "before-save" => ("Before save", BLUE_INK, BLUE_TINT),
        "before-restore" => ("Before restore", AMBER_INK, AMBER_TINT),
        _ => ("Read", INK_2, SEGMENT_BG),
    }
}

fn why(reason: &str) -> &'static str {
    match reason {
        "before-save" => "Taken before a save wrote to the duckyPad",
        "before-restore" => "Taken before a backup was restored",
        "dump" => "Taken by dp-cli dump",
        _ => "Taken when the app read the duckyPad",
    }
}

fn day_label(t: &DateTime<Local>) -> String {
    let today = Local::now().date_naive();
    let d = t.date_naive();
    if d == today {
        "TODAY".into()
    } else if today.pred_opt() == Some(d) {
        format!(
            "YESTERDAY, {}",
            t.format("%-d %b").to_string().to_uppercase()
        )
    } else {
        t.format("%-d %b %Y").to_string().to_uppercase()
    }
}

/// The path with the home folder shown as `~`.
fn tilde(p: &std::path::Path) -> String {
    let s = p.display().to_string();
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && s.starts_with(&home) => format!("~{}", &s[home.len()..]),
        _ => s,
    }
}

fn button(id: impl Into<ElementId>, primary: bool) -> Stateful<Div> {
    h_flex()
        .id(id)
        .min_h(px(32.))
        .px(px(12.))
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

fn card() -> Div {
    v_flex()
        .bg(c(0xFFFFFF))
        .border_1()
        .border_color(c(BORDER_SOFT))
        .rounded(px(12.))
        .p(px(16.))
        .gap(px(10.))
}

fn heading(t: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(t.into())
}

fn empty(text: String) -> Div {
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(12.))
        .child(img(app_icon()).size(px(56.)))
        .child(div().text_size(px(13.)).text_color(c(MUTED)).child(text))
}

pub fn render(s: &Studio, cx: &mut Context<Studio>) -> Div {
    let Some(serial) = s.device_serial() else {
        return empty("Connect or read a duckyPad to see its backups.".into());
    };
    if s.backups.is_empty() {
        return empty(format!(
            "No backups yet for duckyPad {serial}. One is taken every time the app reads or saves it."
        ));
    }
    h_flex()
        .size_full()
        .items_start()
        .child(list(s, cx))
        .child(detail(s, cx))
}

fn list(s: &Studio, cx: &mut Context<Studio>) -> Div {
    let mut last_day = String::new();
    let mut rows: Vec<AnyElement> = Vec::new();
    for (i, b) in s.backups.iter().enumerate() {
        let t = when(&b.manifest.created);
        let day = t.as_ref().map(day_label).unwrap_or_default();
        if day != last_day {
            rows.push(
                div()
                    .mx(px(8.))
                    .mt(px(10.))
                    .mb(px(4.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(MUTED))
                    .child(day.clone())
                    .into_any_element(),
            );
            last_day = day;
        }
        let (label, fg, bg) = kind(&b.manifest.reason);
        let on = i == s.backup_pick;
        rows.push(
            h_flex()
                .id(("backup-row", i))
                .w_full()
                .min_h(px(40.))
                .px(px(10.))
                .gap(px(10.))
                .rounded(px(8.))
                .border_1()
                .map(|el| {
                    if on {
                        el.bg(c(BLUE_TINT)).border_color(c(0xB9CBEA))
                    } else {
                        el.border_color(ca(0xFFFFFF, 0.))
                            .hover(|el| el.bg(c(WINDOW_BG)))
                    }
                })
                .child(
                    div()
                        .w(px(44.))
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t.map(|t| t.format("%H:%M").to_string()).unwrap_or_default()),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(fg))
                        .bg(c(bg))
                        .rounded(px(8.))
                        .px(px(7.))
                        .py(px(1.))
                        .child(label),
                )
                .child(
                    div()
                        .ml_auto()
                        .text_size(px(12.))
                        .text_color(c(MUTED))
                        .child(format!("{} files", b.manifest.files.len())),
                )
                .on_click(cx.listener(move |s, _, _, cx| s.pick_backup(i, cx)))
                .into_any_element(),
        );
    }
    let root = s.backup_dir();
    v_flex()
        .w(px(300.))
        .h_full()
        .flex_none()
        .bg(c(0xFFFFFF))
        .border_r_1()
        .border_color(c(BORDER_SOFT))
        .child(
            h_flex()
                .px(px(16.))
                .pt(px(14.))
                .pb(px(8.))
                .justify_between()
                .child(heading("Backups"))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c(MUTED))
                        .child(format!("{} kept", s.backups.len())),
                ),
        )
        .child(
            v_flex()
                .id("backup-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(8.))
                .pb(px(8.))
                .gap(px(2.))
                .children(rows),
        )
        .child(
            v_flex()
                .border_t_1()
                .border_color(c(BORDER_SOFT))
                .px(px(16.))
                .py(px(10.))
                .gap(px(2.))
                .text_size(px(12.))
                .line_height(px(17.))
                .text_color(c(MUTED))
                .child(format!("Kept in {}.", tilde(&root)))
                .child(
                    div()
                        .id("show-backups-folder")
                        .text_color(c(BLUE))
                        .child("Show in Finder")
                        .on_click(move |_, _, cx| cx.reveal_path(&root)),
                ),
        )
}

fn detail(s: &Studio, cx: &mut Context<Studio>) -> Stateful<Div> {
    let main = v_flex()
        .id("backup-detail")
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_y_scroll()
        .px(px(24.))
        .py(px(22.))
        .gap(px(18.));
    let Some(b) = s.backups.get(s.backup_pick).cloned() else {
        return main;
    };
    let t = when(&b.manifest.created);
    let (label, _, _) = kind(&b.manifest.reason);
    let files = b.manifest.files.len();
    let detail = s.backup_detail.as_ref();
    let changes = detail.map(|d| d.changes.clone());
    let (chip, chip_fg, chip_bg) = match &changes {
        Some(Ok(Some(c))) if c.is_empty() => {
            ("Same as duckyPad".to_string(), GREEN_INK, GREEN_TINT)
        }
        Some(Ok(Some(c))) => (
            match c.len() {
                1 => "1 file differs".to_string(),
                n => format!("{n} files differ"),
            },
            AMBER_INK,
            AMBER_TINT,
        ),
        Some(Err(_)) => ("Can't be opened".to_string(), RED, RED_TINT),
        _ => (String::new(), MUTED, SEGMENT_BG),
    };
    let read_at = s
        .snapshot_at
        .as_deref()
        .and_then(|t| t.rsplit(", ").next())
        .map(|t| format!(" at {t}"))
        .unwrap_or_default();

    let compare_body: AnyElement = match &changes {
        Some(Ok(None)) | None => div()
            .text_size(px(13.))
            .text_color(c(MUTED))
            .child("Read the duckyPad to compare it with this backup.")
            .into_any_element(),
        Some(Err(e)) => div()
            .text_size(px(13.))
            .text_color(c(RED))
            .child(format!("This backup could not be opened: {e}"))
            .into_any_element(),
        Some(Ok(Some(list))) if list.is_empty() => div()
            .text_size(px(13.))
            .text_color(c(MUTED))
            .child("Every file in this backup matches the duckyPad. Restoring it changes nothing.")
            .into_any_element(),
        Some(Ok(Some(list))) => {
            let head = |t: &'static str, w: f32| {
                div()
                    .w(relative(w))
                    .px(px(12.))
                    .py(px(8.))
                    .bg(c(WINDOW_BG))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(INK_2))
                    .child(t)
            };
            let n = list.len();
            v_flex()
                .border_1()
                .border_color(c(BORDER_SOFT))
                .rounded(px(10.))
                .overflow_hidden()
                .child(
                    h_flex()
                        .border_b_1()
                        .border_color(c(BORDER_SOFT))
                        .child(head("File", 0.62))
                        .child(head("In this backup", 0.38)),
                )
                .children(list.iter().enumerate().map(|(i, ch)| {
                    let (path, what, color) = match ch {
                        FileChange::Changed(p) => (p.clone(), "Different", BLUE_INK),
                        FileChange::Added(p) => (p.clone(), "Not in backup", AMBER_INK),
                        FileChange::Removed(p) => (p.clone(), "Only in backup", AMBER_INK),
                    };
                    h_flex()
                        .when(i + 1 < n, |el| el.border_b_1().border_color(c(BORDER_SOFT)))
                        .child(
                            div()
                                .w(relative(0.62))
                                .px(px(12.))
                                .py(px(8.))
                                .font_family(MONO)
                                .text_size(px(12.))
                                .child(path),
                        )
                        .child(
                            div()
                                .w(relative(0.38))
                                .px(px(12.))
                                .py(px(8.))
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(color))
                                .child(what),
                        )
                }))
                .into_any_element()
        }
    };

    let row = |k: &'static str, v: AnyElement| {
        h_flex()
            .items_start()
            .gap(px(12.))
            .text_size(px(13.))
            .child(div().w(px(140.)).flex_none().text_color(c(MUTED)).child(k))
            .child(div().flex_1().min_w_0().child(v))
    };
    let text = |t: String| div().child(t).into_any_element();
    let profiles = detail
        .map(|d| d.profiles.join(", "))
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "—".into());
    let dir = b.dir.clone();
    let can_restore = s.can_edit() && matches!(changes, Some(Ok(_)));
    let restore_b = b.clone();

    main.child(
        h_flex()
            .items_start()
            .justify_between()
            .gap(px(12.))
            .child(
                v_flex()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .child(
                                t.map(|t| t.format("%-d %b %Y, %H:%M").to_string())
                                    .unwrap_or_else(|| b.manifest.created.clone()),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(c(MUTED))
                            .child(format!("{label} · {files} files")),
                    ),
            )
            .when(!chip.is_empty(), |el| {
                el.child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(chip_fg))
                        .bg(c(chip_bg))
                        .rounded(px(10.))
                        .px(px(9.))
                        .py(px(3.))
                        .child(chip),
                )
            }),
    )
    .child(
        card()
            .child(heading(format!("Compared with the duckyPad as read{read_at}")))
            .child(compare_body),
    )
    .child(
        card()
            .gap(px(8.))
            .child(heading("About this backup"))
            .child(row(
                "Taken",
                text(
                    t.map(|t| t.format("%-d %b %Y at %H:%M").to_string())
                        .unwrap_or_default(),
                ),
            ))
            .child(row("Why", text(why(&b.manifest.reason).into())))
            .child(row("Firmware", text(b.manifest.firmware.clone())))
            .child(row("Profiles", text(profiles)))
            .child(row(
                "Folder",
                div()
                    .font_family(MONO)
                    .text_size(px(12.))
                    .child(tilde(&b.dir))
                    .into_any_element(),
            )),
    )
    .child(
        v_flex()
            .gap(px(10.))
            .mt_auto()
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .text_color(c(MUTED))
                    .child("Restore loads this backup into the main window as unsaved changes. Nothing is written to the duckyPad until you review and save, and that save takes a fresh backup first. You can undo a restore."),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap(px(10.))
                    .child(
                        button("backup-finder", false)
                            .child("Show in Finder")
                            .on_click(move |_, _, cx| cx.reveal_path(&dir)),
                    )
                    .child(
                        button("backup-restore", true)
                            .child("Restore…")
                            .when(!can_restore, |el| el.opacity(0.4))
                            .when(can_restore, |el| {
                                el.on_click(cx.listener(move |s, _, window, cx| {
                                    confirm_restore(s, restore_b.clone(), window, cx);
                                }))
                            }),
                    ),
            ),
    )
}

/// Asks in the Backups window, then restores in the main window.
fn confirm_restore(s: &Studio, b: dp_sync::Backup, window: &mut Window, cx: &mut Context<Studio>) {
    let studio = cx.entity();
    let main = s.main_window;
    let edited = s.ws.is_edited();
    window.open_alert_dialog(cx, move |alert, _, _| {
        let studio = studio.clone();
        let b = b.clone();
        alert
            .confirm()
            .title("Restore this backup?")
            .description(if edited {
                "It replaces your unsaved changes in the main window. You can undo the restore with Cmd+Z. Nothing is written to the duckyPad until you save."
            } else {
                "It loads into the main window as unsaved changes. Nothing is written to the duckyPad until you review and save, and that save takes a fresh backup first."
            })
            .ok_text("Restore")
            .on_ok(move |_, _, cx| {
                let _ = main.update(cx, |_, window, cx| {
                    studio.update(cx, |s, cx| s.restore(&b, window, cx));
                });
                true
            })
    });
}
