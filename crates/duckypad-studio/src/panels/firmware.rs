//! The Firmware screen (Firmware.dc.html, DPS-134): the installed version, the
//! latest on GitHub, and the guided update in six steps. Health checks on the
//! same artboard belong to E12 and are not shown yet.

use dp_device::ConnectionState;
use dp_dfu::catalogue::{FOLDER_URL, UpdateStatus};
use dp_dfu::flow::{Event, Phase, Step};
use dp_dfu::image::thousands;
use dp_dfu::{Progress, Version};
use gpui_kit::component::{Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::design::*;
use crate::firmware::{Catalogue, FwSource};
use crate::studio::Studio;

const FLOW_BORDER: u32 = 0xBFD3F5;
const FLOW_BOX: u32 = 0xF3F7FE;

fn card() -> Div {
    div()
        .bg(c(0xFFFFFF))
        .border_1()
        .border_color(c(BORDER_SOFT))
        .rounded(px(12.))
}

fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    enabled: bool,
) -> Stateful<Div> {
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
        .when(!enabled, |el| el.opacity(0.45))
        .when(enabled, |el| el.cursor_pointer())
        .child(label.into())
}

fn small(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(c(MUTED))
        .child(text.into())
}

fn body(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.))
        .line_height(px(21.))
        .child(text.into())
}

fn tag(text: impl Into<SharedString>, fg: u32, bg: u32, check: bool) -> Div {
    h_flex()
        .gap(px(5.))
        .px(px(8.))
        .py(px(2.))
        .rounded(px(10.))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(fg))
        .bg(c(bg))
        .when(check, |el| {
            el.child(Icon::new(IconName::Check).size(px(11.)).text_color(c(fg)))
        })
        .child(text.into())
}

fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

/// The installed version, the latest on GitHub and the buttons that start
/// the flow.
fn installed(s: &Studio, cx: &mut Context<Studio>) -> Div {
    let running = s.fw_running();
    let ready = matches!(s.conn, ConnectionState::Ready { .. });
    let can_start = ready && s.busy.is_none() && s.sheet.is_none() && !s.fw.flow.is_running();
    let status = s.fw.status(running);
    let latest = s.fw.latest().cloned();

    let version_tag = match status {
        UpdateStatus::UpToDate => Some(tag("Up to date", GREEN_INK, GREEN_TINT, true)),
        UpdateStatus::UpdateAvailable(_) => {
            Some(tag("Update available", AMBER_INK, AMBER_TINT, false))
        }
        UpdateStatus::NewerThanPublished(_) => {
            Some(tag("Newer than GitHub", INK_2, SEGMENT_BG, false))
        }
        UpdateStatus::Unknown => None,
    };
    let line = match (&s.fw.catalogue, &latest) {
        (_, _) if running.is_none() => "Connect the duckyPad to see its firmware.".to_string(),
        (Catalogue::Checking, _) => "Checking GitHub…".into(),
        (Catalogue::Loaded(_), Some(r)) => {
            format!(
                "Latest on GitHub is {}. Checked when you open this screen.",
                r.version
            )
        }
        (Catalogue::Loaded(_), None) => "No firmware files were found on GitHub.".into(),
        (Catalogue::Failed(e), _) => format!("Couldn't check GitHub. {e}"),
        (Catalogue::NotChecked, _) => String::new(),
    };

    let primary = latest.map(|r| {
        let label = match status {
            UpdateStatus::UpdateAvailable(v) => format!("Update to {v}…"),
            UpdateStatus::UpToDate => "Re-flash…".to_string(),
            _ => format!("Install {}…", r.version),
        };
        button("fw-start", label, false, can_start).when(can_start, |el| {
            el.on_click(
                cx.listener(move |s, _, _, cx| s.fw_start(FwSource::Release(r.clone()), cx)),
            )
        })
    });

    card()
        .px(px(20.))
        .py(px(18.))
        .flex()
        .flex_wrap()
        .gap(px(16.))
        .items_center()
        .justify_between()
        .child(
            v_flex()
                .gap(px(4.))
                .child(
                    h_flex()
                        .gap(px(10.))
                        .items_center()
                        .child(
                            div()
                                .text_size(px(22.))
                                .font_weight(FontWeight::BOLD)
                                .child(
                                    running.map(|v| v.to_string()).unwrap_or_else(|| "—".into()),
                                ),
                        )
                        .children(version_tag),
                )
                .child(small(line)),
        )
        .child(
            h_flex()
                .gap(px(8.))
                .flex_wrap()
                .child(
                    button("fw-notes", "Release notes", false, true)
                        .on_click(|_, _, cx| cx.open_url(FOLDER_URL)),
                )
                .when(matches!(s.fw.catalogue, Catalogue::Failed(_)), |el| {
                    el.child(
                        button("fw-recheck", "Check again", false, true)
                            .on_click(cx.listener(|s, _, _, cx| s.fw_check_catalogue(cx))),
                    )
                })
                .children(primary)
                .child(
                    button("fw-file", "Choose file…", false, can_start).when(can_start, |el| {
                        el.on_click(cx.listener(|s, _, _, cx| s.fw_choose_file(cx)))
                    }),
                ),
        )
}

/// 0 to 1 over erase (30%) and write (70%).
fn fraction(p: Option<Progress>) -> f32 {
    match p {
        Some(Progress::Erasing { done, total }) => 0.3 * done as f32 / total.max(1) as f32,
        Some(Progress::Writing { done, total }) => 0.3 + 0.7 * done as f32 / total.max(1) as f32,
        Some(Progress::Leaving) => 1.0,
        Some(Progress::Preparing) | None => 0.0,
    }
}

fn progress_text(p: Option<Progress>) -> String {
    match p {
        None | Some(Progress::Preparing) => "Preparing the bootloader…".into(),
        Some(Progress::Erasing { done, total }) => format!("Erasing page {done} of {total}"),
        Some(Progress::Writing { done, total }) => {
            format!("Writing {} of {} bytes", thousands(done), thousands(total))
        }
        Some(Progress::Leaving) => "Starting the new firmware…".into(),
    }
}

fn step_title(step: Step) -> &'static str {
    match step {
        Step::CheckFile => "Checking the file",
        Step::Backup => "Backing up the card",
        Step::EnterDfu => "Waiting for DFU mode",
        Step::Flash => "Flashing",
        Step::Reconnect => "Reconnecting",
        Step::Recompile => "Recompiling profiles",
    }
}

fn info_box(color: u32) -> Div {
    v_flex()
        .bg(c(color))
        .rounded(px(10.))
        .px(px(16.))
        .py(px(14.))
        .gap(px(8.))
}

/// The flow card: header, step bar, Done line, the current step, Next line.
fn flow_card(s: &Studio, cx: &mut Context<Studio>) -> Option<Div> {
    let f = &s.fw.flow;
    if f.phase == Phase::Idle {
        return None;
    }
    let image = f.image.clone();
    let version: Option<Version> = image.as_ref().map(|i| i.version);
    let current = f.step().map(Step::number);
    let failed = matches!(f.phase, Phase::Failed { .. });
    let done_all = f.phase == Phase::Done;
    let title = match (current, done_all) {
        (_, true) => format!("{} · done", f.headline()),
        (Some(n), _) => format!("{} · step {n} of 6", f.headline()),
        (None, _) => f.headline(),
    };

    let bar = h_flex().gap(px(6.)).children((1..=6).map(|i| {
        let color = match current {
            _ if done_all => GREEN,
            Some(n) if i < n => GREEN,
            Some(n) if i == n && failed => RED,
            Some(n) if i == n => BLUE,
            _ => BORDER_SOFT,
        };
        div().flex_1().h(px(4.)).rounded(px(2.)).bg(c(color))
    }));

    let ver = version.map(|v| v.to_string()).unwrap_or_default();
    let step_body: Div = match &f.phase {
        Phase::Working(Step::CheckFile) => info_box(FLOW_BOX)
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child("Checking the firmware file"))
            .child(body("Downloading it if needed, then checking its checksum, format, USB ID, address range and start-up values.")),
        Phase::Working(Step::Backup) => info_box(FLOW_BOX)
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child("Backing up the card"))
            .child(body("The whole SD card is copied to a timestamped backup on this Mac first.")),
        Phase::Working(Step::EnterDfu) => info_box(FLOW_BOX)
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child("Put the duckyPad in DFU mode"))
            .child(
                v_flex()
                    .gap(px(2.))
                    .child(body("1. Unplug the duckyPad."))
                    .child(body("2. Hold the DFU button on the board."))
                    .child(body("3. Plug it back in, then release the button.")),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(BLUE_INK))
                    .child("Waiting for the bootloader (USB 0483:DF11)…"),
            )
            .child(small("The screen and lights stay off in DFU mode. That is expected.")),
        Phase::Confirm => info_box(FLOW_BOX)
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(format!("Flash firmware {ver}?")))
            .child(body(format!(
                "{} · {}",
                image.as_ref().map(|i| i.name.clone()).unwrap_or_default(),
                image.as_ref().map(|i| i.summary.clone()).unwrap_or_default()
            )))
            .child(body("The duckyPad is in DFU mode (STM32 bootloader, USB 0483:DF11)."))
            .child(small("Don't unplug it while it flashes. If it is interrupted, it stays in DFU mode and you can flash it again."))
            .child(
                h_flex().child(
                    button("fw-flash", "Flash", true, true)
                        .on_click(cx.listener(|s, _, _, cx| s.fw_event(Event::FlashPressed, cx))),
                ),
            ),
        Phase::Flashing(p) => info_box(FLOW_BOX)
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(format!("Flashing {ver}")))
            .child(body(progress_text(*p)))
            .child(
                div()
                    .w_full()
                    .h(px(6.))
                    .rounded(px(3.))
                    .bg(c(SEGMENT_BG))
                    .overflow_hidden()
                    .child(div().h_full().w(relative(fraction(*p).clamp(0.02, 1.0))).bg(c(BLUE))),
            )
            .child(small("Don't unplug the duckyPad.")),
        Phase::Working(Step::Reconnect) => info_box(FLOW_BOX)
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child("Waiting for the duckyPad to restart"))
            .child(body("It reconnects by itself and reports its firmware version.")),
        Phase::AskRecompile => info_box(FLOW_BOX)
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(format!("Firmware {ver} is running")))
            .child(body("The firmware version changed. Upstream advises loading and saving profiles after an update so the bytecode on the card matches. Recompile and save opens the save review; nothing is written until you confirm there."))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        button("fw-recompile", "Recompile and save…", true, true)
                            .on_click(cx.listener(|s, _, _, cx| s.fw_event(Event::RecompileChosen, cx))),
                    )
                    .child(
                        button("fw-skip", "Skip", false, true)
                            .on_click(cx.listener(|s, _, _, cx| s.fw_event(Event::RecompileSkipped, cx))),
                    ),
            ),
        Phase::Done => info_box(GREEN_TINT)
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(GREEN_INK))
                    .child(format!("Firmware {ver} is running on duckyPad {}.", f.serial)),
            )
            .child(
                h_flex().child(
                    button("fw-close", "Close", false, true)
                        .on_click(cx.listener(|s, _, _, cx| s.fw_event(Event::Close, cx))),
                ),
            ),
        Phase::Failed { at, reason } => info_box(RED_TINT)
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(RED))
                    .child(format!("{} failed", step_title(*at))),
            )
            .child(body(reason.clone()))
            .child(
                h_flex().child(
                    button("fw-retry", "Retry", true, true)
                        .on_click(cx.listener(|s, _, _, cx| s.fw_event(Event::Retry, cx))),
                ),
            ),
        Phase::Working(Step::Flash | Step::Recompile) | Phase::Idle => info_box(FLOW_BOX),
    };

    let next: Vec<&str> = f.next_steps().iter().map(|s| s.label()).collect();
    let show_next = !next.is_empty() && !failed && !done_all;

    Some(
        card()
            .border_color(c(FLOW_BORDER))
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap(px(12.))
                    .child(heading(title))
                    .when(f.can_cancel(), |el| {
                        el.child(
                            button("fw-cancel", "Cancel", false, true)
                                .text_size(px(12.))
                                .min_h(px(30.))
                                .on_click(cx.listener(|s, _, _, cx| s.fw_event(Event::Cancel, cx))),
                        )
                    }),
            )
            .child(bar)
            .when(!f.done.is_empty(), |el| {
                el.child(small(format!("Done: {}", f.done.join(" · "))))
            })
            .child(step_body)
            .when_some(f.hint.clone(), |el, h| {
                el.child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(AMBER_INK))
                        .child(h),
                )
            })
            .when(show_next, |el| {
                el.child(small(format!("Next: {}", next.join(" · "))))
            }),
    )
}

pub fn render(s: &Studio, cx: &mut Context<Studio>) -> AnyElement {
    div()
        .id("fw-scroll")
        .size_full()
        .overflow_y_scroll()
        .child(
            v_flex()
                .w_full()
                .max_w(px(920.))
                .mx_auto()
                .px(px(24.))
                .py(px(32.))
                .gap(px(20.))
                .child(
                    v_flex()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(24.))
                                .font_weight(FontWeight::BOLD)
                                .child("Firmware"),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(c(MUTED))
                                .child("Version and updates for this duckyPad."),
                        ),
                )
                .child(installed(s, cx))
                .children(flow_card(s, cx)),
        )
        .into_any_element()
}
