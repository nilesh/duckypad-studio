//! The Auto-switch screen (Autoswitch.dc.html, DPS-113) and import of the
//! official rules (DPS-114). Rules are saved on the Mac as they change; they
//! are not device edits, so they do not count towards Save or undo.

use dp_autoswitch::rules::{AppMatch, Fallback};
use dp_autoswitch::{Rule, RuleId, RuleIssue, import};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::radio::Radio;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Icon, IconName, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::autoswitch::{AutoSwitch, AutoSwitchGlobal, Mode};
use crate::design::*;
use crate::studio::{AutoImport, Pop, Studio};

fn auto(cx: &App) -> Option<Entity<AutoSwitch>> {
    cx.try_global::<AutoSwitchGlobal>().map(|g| g.0.clone())
}

// ---------------- actions ----------------

impl Studio {
    /// Selects a rule and fills the text fields from it.
    pub fn auto_select(&mut self, id: RuleId, window: &mut Window, cx: &mut Context<Self>) {
        self.auto_sel = Some(id);
        self.popover = None;
        let Some(a) = auto(cx) else { return };
        let rule = a.read(cx).rules.rules.iter().find(|r| r.id == id).cloned();
        if let Some(rule) = rule {
            let name = match &rule.app {
                AppMatch::NameContains(t) => t.clone(),
                _ => String::new(),
            };
            self.auto_name_input
                .update(cx, |i, cx| i.set_value(name, window, cx));
            self.auto_target_input
                .update(cx, |i, cx| i.set_value(rule.target.clone(), window, cx));
        }
        cx.notify();
    }

    /// Adds a rule for the app that was last in front, targeting the
    /// duckyPad's first profile, and selects it.
    pub fn auto_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(a) = auto(cx) else { return };
        let id = a.update(cx, |a, cx| {
            let app = match &a.last_app {
                Some(app) => match &app.bundle_id {
                    Some(b) => AppMatch::BundleId(b.clone()),
                    None => AppMatch::NameContains(app.name.clone()),
                },
                None => AppMatch::NameContains(String::new()),
            };
            let target = a.profile_names().first().cloned().unwrap_or_default();
            a.add_rule(app, &target, cx)
        });
        self.auto_select(id, window, cx);
    }

    pub(crate) fn on_auto_name(
        &mut self,
        input: &Entity<InputState>,
        e: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(e, InputEvent::Change) {
            return;
        }
        let (Some(id), Some(a)) = (self.auto_sel, auto(cx)) else {
            return;
        };
        let value = input.read(cx).value().to_string();
        a.update(cx, |a, cx| {
            a.edit_rule(id, cx, |r| {
                if matches!(r.app, AppMatch::NameContains(_)) {
                    r.app = AppMatch::NameContains(value.trim().to_owned());
                }
            })
        });
    }

    pub(crate) fn on_auto_target(
        &mut self,
        input: &Entity<InputState>,
        e: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(e, InputEvent::Change) {
            return;
        }
        let (Some(id), Some(a)) = (self.auto_sel, auto(cx)) else {
            return;
        };
        let value = input.read(cx).value().to_string();
        a.update(cx, |a, cx| {
            a.edit_rule(id, cx, |r| r.target = value.trim().to_owned())
        });
    }

    /// Opens the app menu with the apps running now.
    pub fn auto_open_app_menu(&mut self, cx: &mut Context<Self>) {
        self.auto_running = dp_macos::frontmost::running_apps();
        self.toggle_popover(Pop::RuleApp, cx);
    }

    /// Reads the official autoswitcher's file (or `path`) and shows the preview.
    pub fn auto_open_import(&mut self, path: Option<std::path::PathBuf>, cx: &mut Context<Self>) {
        let Some(a) = auto(cx) else { return };
        let Some(path) = path.or_else(import::default_official_path) else {
            return;
        };
        let rules = a.read(cx).rules.clone();
        let result = import::read_official(&path)
            .map(|cfg| cfg.preview(&rules))
            .map_err(|e| e.to_string());
        self.auto_import = Some(AutoImport { path, result });
        cx.notify();
    }

    fn auto_choose_import_file(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut picked))) = paths.await
                && let Some(path) = picked.pop()
            {
                let _ = this.update(cx, |s, cx| s.auto_open_import(Some(path), cx));
            }
        })
        .detach();
    }

    fn auto_do_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(AutoImport {
            result: Ok(preview),
            ..
        }) = self.auto_import.take()
        else {
            self.auto_import = None;
            cx.notify();
            return;
        };
        let Some(a) = auto(cx) else { return };
        let first = a.read(cx).rules.next_id();
        let n = a.update(cx, |a, cx| a.import(preview, cx));
        if n > 0 {
            self.auto_select(first, window, cx);
        }
        cx.notify();
    }

    fn auto_confirm_delete(&mut self, id: RuleId, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let this = this.clone();
            alert
                .confirm()
                .title("Delete this rule?")
                .description(
                    "The duckyPad will no longer switch for this app. This can't be undone.",
                )
                .ok_text("Delete rule")
                .on_ok(move |_, _, cx| {
                    this.update(cx, |s, cx| {
                        if let Some(a) = auto(cx) {
                            a.update(cx, |a, cx| a.remove_rule(id, cx));
                        }
                        s.auto_sel = None;
                        cx.notify();
                    })
                    .ok();
                    true
                })
        });
    }
}

// ---------------- pieces ----------------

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

fn tag(text: &'static str, fg: u32, bg: u32) -> Div {
    div()
        .flex_none()
        .px(px(7.))
        .py(px(2.))
        .rounded(px(9.))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(fg))
        .bg(c(bg))
        .child(text)
}

fn issue_tag(issue: RuleIssue) -> Div {
    match issue {
        RuleIssue::NotOnDevice => tag("Not on the duckyPad", RED, RED_TINT),
        RuleIssue::NeedsWindowTitles => {
            tag("Needs window titles · not used yet", AMBER_INK, AMBER_TINT)
        }
        RuleIssue::MatchesEveryApp => tag("Matches every app", AMBER_INK, AMBER_TINT),
    }
}

fn app_label(rule: &Rule) -> (String, String) {
    match &rule.app {
        AppMatch::BundleId(id) => (short_name(id), id.clone()),
        AppMatch::NameContains(t) if t.is_empty() => ("Any app".into(), "every app".into()),
        AppMatch::NameContains(t) => (t.clone(), format!("name contains “{t}”")),
        AppMatch::Any => ("Any app".into(), "every app".into()),
    }
}

/// A readable name from a bundle ID: the last part, or a running app's name.
fn short_name(bundle: &str) -> String {
    dp_macos::frontmost::running_apps()
        .into_iter()
        .find(|a| a.bundle_id.as_deref() == Some(bundle))
        .map(|a| a.name)
        .unwrap_or_else(|| bundle.rsplit('.').next().unwrap_or(bundle).to_owned())
}

fn initial(name: &str) -> String {
    name.chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default()
}

fn menu_row(id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    h_flex()
        .id(id)
        .w_full()
        .px(px(10.))
        .py(px(7.))
        .gap(px(10.))
        .rounded(px(6.))
        .text_size(px(13.))
        .text_color(c(INK))
        .map(|el| {
            if on {
                el.bg(c(BLUE_TINT))
            } else {
                el.hover(|el| el.bg(c(WINDOW_BG)))
            }
        })
}

fn menu(cx: &mut Context<Studio>) -> Div {
    popover()
        .w(px(320.))
        .max_h(px(360.))
        .rounded(px(10.))
        .p(px(6.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .occlude()
        .on_mouse_down_out(cx.listener(|s, _, _, cx| s.close_popover(cx)))
}

fn chip(id: &'static str, text: String) -> Stateful<Div> {
    h_flex()
        .id(id)
        .w_full()
        .h(px(34.))
        .px(px(10.))
        .gap(px(8.))
        .rounded(px(7.))
        .border_1()
        .border_color(c(BORDER))
        .bg(c(0xFFFFFF))
        .text_size(px(13.))
        .child(div().flex_1().min_w_0().overflow_hidden().child(text))
        .child(
            Icon::new(IconName::ChevronDown)
                .size(px(12.))
                .text_color(c(MUTED)),
        )
}

fn field_label(t: &'static str) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(MUTED))
        .child(t)
}

fn help_text(t: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(c(MUTED))
        .child(t.into())
}

// ---------------- screen ----------------

pub fn render(s: &Studio, cx: &mut Context<Studio>) -> AnyElement {
    let Some(a) = auto(cx) else {
        return div()
            .p(px(32.))
            .child("Auto-switch is not available.")
            .into_any_element();
    };
    let a = a.read(cx);
    let mode = a.mode();
    let enabled = a.rules.enabled;
    let rules = a.rules.rules.clone();
    let issues: Vec<(RuleId, Vec<RuleIssue>)> =
        rules.iter().map(|r| (r.id, a.issues(r.id))).collect();
    let selected = s
        .auto_sel
        .and_then(|id| rules.iter().find(|r| r.id == id).cloned());
    let notice = a.notice.clone();
    let fallback_now = a.rules.fallback.clone();
    let profiles = a.profile_names();
    let status_text = a.status_line();
    let selected_issues = selected
        .as_ref()
        .map(|r| a.issues(r.id))
        .unwrap_or_default();
    let has_official = import::default_official_path().is_some_and(|p| p.exists());

    let (dot, fg, bg) = match mode {
        Mode::On => (GREEN, 0x1F4D2C, GREEN_TINT),
        Mode::Paused => (0xB26B00, 0x6B3E00, 0xFDF0E1),
        Mode::Off | Mode::NotConnected => (0x8A8A92, INK_2, SEGMENT_BG),
    };

    let header = h_flex()
        .w_full()
        .flex_wrap()
        .gap(px(16.))
        .items_center()
        .justify_between()
        .child(
            h_flex()
                .gap(px(16.))
                .items_center()
                .child(
                    div()
                        .text_size(px(24.))
                        .font_weight(FontWeight::BOLD)
                        .child("Auto-switch"),
                )
                .child(
                    Switch::new("auto-on")
                        .checked(enabled)
                        .label("Switch profiles to match the app in front")
                        .on_click(|on, _, cx| {
                            if let Some(a) = auto(cx) {
                                a.update(cx, |a, cx| a.set_enabled(*on, cx));
                            }
                        }),
                ),
        )
        .child(
            h_flex()
                .gap(px(8.))
                .child({
                    let paused = mode == Mode::Paused;
                    let can = matches!(mode, Mode::On | Mode::Paused);
                    button("auto-pause", false)
                        .when(!can, |el| el.text_color(c(0xA0A0A8)))
                        .child(lucide(if paused { "play" } else { "pause" }).size(px(14.)))
                        .child(if paused { "Resume" } else { "Pause" })
                        .when(can, |el| {
                            el.on_click(move |_, _, cx| {
                                if let Some(a) = auto(cx) {
                                    a.update(cx, |a, cx| a.set_paused(!paused, cx));
                                }
                            })
                        })
                })
                .child(
                    button("auto-import", false)
                        .child(lucide("download").size(px(14.)))
                        .child("Import…")
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if has_official {
                                s.auto_open_import(None, cx);
                            } else {
                                s.auto_choose_import_file(cx);
                            }
                        })),
                )
                .child(
                    button("auto-add", true)
                        .child(lucide("plus").size(px(14.)))
                        .child("Add rule")
                        .on_click(cx.listener(|s, _, window, cx| s.auto_add(window, cx))),
                ),
        );

    let status = h_flex()
        .id("auto-status")
        .w_full()
        .gap(px(10.))
        .px(px(14.))
        .py(px(10.))
        .rounded(px(10.))
        .bg(c(bg))
        .text_color(c(fg))
        .text_size(px(13.))
        .child(div().size(px(8.)).flex_none().rounded_full().bg(c(dot)))
        .child(status_text);

    let table = rule_table(&rules, &issues, s.auto_sel, cx);
    let fallback = fallback_box(s, fallback_now, profiles.clone(), cx);
    let editor = match selected {
        Some(rule) => {
            let number = rules
                .iter()
                .position(|r| r.id == rule.id)
                .map_or(1, |i| i + 1);
            rule_editor(s, &rule, selected_issues, profiles, number, cx).into_any_element()
        }
        None => v_flex()
            .bg(c(0xFFFFFF))
            .border_1()
            .border_color(c(BORDER_SOFT))
            .rounded(px(12.))
            .p(px(18.))
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("No rule selected"),
            )
            .child(help_text(if rules.is_empty() {
                "Add a rule, or import your rules from the official autoswitcher."
            } else {
                "Click a rule to edit it."
            }))
            .into_any_element(),
    };

    let body = v_flex()
        .w_full()
        .max_w(px(1200.))
        .mx_auto()
        .px(px(24.))
        .pt(px(28.))
        .pb(px(32.))
        .gap(px(18.))
        .child(header)
        .child(status)
        .when_some(notice, |el, n| {
            el.child(help_text(n).text_color(c(AMBER_INK)))
        })
        .child(
            h_flex()
                .w_full()
                .items_start()
                .gap(px(20.))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(14.))
                        .when(matches!(mode, Mode::Off), |el| el.opacity(0.55))
                        .child(table)
                        .child(fallback),
                )
                .child(div().w(px(360.)).flex_none().child(editor)),
        );

    div()
        .id("auto-scroll")
        .relative()
        .size_full()
        .overflow_y_scroll()
        .child(body)
        .when_some(s.auto_import.clone(), |el, imp| {
            el.child(import_dialog(imp, cx))
        })
        .into_any_element()
}

fn rule_table(
    rules: &[Rule],
    issues: &[(RuleId, Vec<RuleIssue>)],
    sel: Option<RuleId>,
    cx: &mut Context<Studio>,
) -> Div {
    let head = |t: &'static str| {
        div()
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(MUTED))
            .child(t)
    };
    let mut table = v_flex()
        .w_full()
        .bg(c(0xFFFFFF))
        .border_1()
        .border_color(c(BORDER_SOFT))
        .rounded(px(12.))
        .overflow_hidden()
        .child(
            h_flex()
                .px(px(12.))
                .py(px(10.))
                .gap(px(12.))
                .border_b_1()
                .border_color(c(0xECECF0))
                .child(div().w(px(24.)).child(head("#")))
                .child(div().flex_1().child(head("When this app is in front")))
                .child(div().w(px(190.)).child(head("Switch the duckyPad to")))
                .child(div().w(px(60.)).child(head("Enabled"))),
        );
    if rules.is_empty() {
        table = table.child(
            div()
                .px(px(14.))
                .py(px(18.))
                .text_size(px(13.))
                .text_color(c(MUTED))
                .child("No rules yet."),
        );
    }
    for (i, rule) in rules.iter().enumerate() {
        let id = rule.id;
        let (name, how) = app_label(rule);
        let tags = issues
            .iter()
            .find(|(r, _)| *r == id)
            .map(|(_, t)| t.clone())
            .unwrap_or_default();
        let on_device_issue = tags.contains(&RuleIssue::NotOnDevice);
        let app_tags: Vec<RuleIssue> = tags
            .iter()
            .copied()
            .filter(|t| *t != RuleIssue::NotOnDevice)
            .collect();
        let picked = sel == Some(id);
        table = table.child(
            h_flex()
                .id(("rule-row", id))
                .px(px(12.))
                .py(px(10.))
                .gap(px(12.))
                .items_center()
                .when(i + 1 < rules.len(), |el| {
                    el.border_b_1().border_color(c(0xECECF0))
                })
                .when(picked, |el| el.bg(c(0xF3F7FE)))
                .when(!picked, |el| el.hover(|el| el.bg(c(PANEL_BG))))
                .on_click(cx.listener(move |s, _, window, cx| s.auto_select(id, window, cx)))
                .child(
                    div()
                        .w(px(24.))
                        .text_size(px(13.))
                        .text_color(c(MUTED_2))
                        .child((i + 1).to_string()),
                )
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(10.))
                        .child(
                            div()
                                .size(px(28.))
                                .flex_none()
                                .rounded(px(7.))
                                .bg(c(SEGMENT_BG))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(INK_2))
                                .child(initial(&name)),
                        )
                        .child(
                            v_flex()
                                .min_w_0()
                                .gap(px(3.))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(name),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_family(MONO)
                                        .text_color(c(MUTED))
                                        .child(how),
                                )
                                .children(app_tags.into_iter().map(issue_tag)),
                        ),
                )
                .child(
                    v_flex()
                        .w(px(190.))
                        .gap(px(4.))
                        .items_start()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(if rule.target.is_empty() {
                                    "Choose a profile".to_owned()
                                } else {
                                    rule.target.clone()
                                }),
                        )
                        .when(on_device_issue, |el| {
                            el.child(issue_tag(RuleIssue::NotOnDevice))
                        }),
                )
                .child(
                    div().w(px(60.)).child(
                        Checkbox::new(("rule-enabled", id))
                            .checked(rule.enabled)
                            .on_click(move |on, _, cx| {
                                if let Some(a) = auto(cx) {
                                    let on = *on;
                                    a.update(cx, |a, cx| a.edit_rule(id, cx, |r| r.enabled = on));
                                }
                            }),
                    ),
                ),
        );
    }
    table
}

fn fallback_box(
    s: &Studio,
    fallback: Fallback,
    profiles: Vec<String>,
    cx: &mut Context<Studio>,
) -> Div {
    let label = match &fallback {
        Fallback::Stay => "Stay on the current profile".to_owned(),
        Fallback::Switch(p) => format!("Switch to {p}"),
    };
    let open = s.popover == Some(Pop::Fallback);
    h_flex()
        .w_full()
        .flex_wrap()
        .gap(px(12.))
        .items_center()
        .justify_between()
        .bg(c(0xFFFFFF))
        .border_1()
        .border_color(c(BORDER_SOFT))
        .rounded(px(12.))
        .px(px(14.))
        .py(px(12.))
        .child(
            h_flex()
                .gap(px(10.))
                .items_center()
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .child("When no rule matches"),
                )
                .child(
                    div()
                        .relative()
                        .w(px(250.))
                        .child(chip("fallback-chip", label).on_click(
                            cx.listener(|s, _, _, cx| s.toggle_popover(Pop::Fallback, cx)),
                        ))
                        .when(open, |el| {
                            let mut m = menu(cx).child(
                                menu_row("fallback-stay", fallback == Fallback::Stay)
                                    .child("Stay on the current profile")
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.close_popover(cx);
                                        if let Some(a) = auto(cx) {
                                            a.update(cx, |a, cx| {
                                                a.set_fallback(Fallback::Stay, cx)
                                            });
                                        }
                                    })),
                            );
                            for (i, p) in profiles.into_iter().enumerate() {
                                let on = fallback == Fallback::Switch(p.clone());
                                m = m.child(
                                    menu_row(("fallback-p", i), on)
                                        .child(format!("Switch to {p}"))
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            s.close_popover(cx);
                                            if let Some(a) = auto(cx) {
                                                let p = p.clone();
                                                a.update(cx, |a, cx| {
                                                    a.set_fallback(Fallback::Switch(p), cx)
                                                });
                                            }
                                        })),
                                );
                            }
                            el.child(
                                div()
                                    .absolute()
                                    .top(px(38.))
                                    .left_0()
                                    .child(deferred(anchored().child(m))),
                            )
                        }),
                ),
        )
        .child(help_text(
            "Rules are checked from the top. The first enabled match wins.",
        ))
}

fn rule_editor(
    s: &Studio,
    rule: &Rule,
    issues: Vec<RuleIssue>,
    profiles: Vec<String>,
    number: usize,
    cx: &mut Context<Studio>,
) -> Div {
    let id = rule.id;
    let by_app = matches!(rule.app, AppMatch::BundleId(_));
    let (name, how) = app_label(rule);
    let app_text = if by_app {
        format!("{name} ({how})")
    } else {
        "Choose an app…".to_owned()
    };
    let app_menu_open = s.popover == Some(Pop::RuleApp);
    let prof_menu_open = s.popover == Some(Pop::RuleProfile);

    let move_btn = |eid: &'static str, icon: &'static str, up: bool, cx: &mut Context<Studio>| {
        button(eid, false)
            .px(px(8.))
            .child(lucide(icon).size(px(14.)))
            .on_click(cx.listener(move |_, _, _, cx| {
                if let Some(a) = auto(cx) {
                    a.update(cx, |a, cx| a.move_rule(id, up, cx));
                }
            }))
    };

    let app_section = v_flex()
        .gap(px(8.))
        .child(field_label("When this app is in front"))
        .child(
            Radio::new("by-app")
                .label("This app")
                .checked(by_app)
                .on_click(move |_, _, cx| {
                    if let Some(a) = auto(cx) {
                        a.update(cx, |a, cx| {
                            let bundle = a.last_app.as_ref().and_then(|x| x.bundle_id.clone());
                            a.edit_rule(id, cx, |r| {
                                if let (AppMatch::NameContains(_) | AppMatch::Any, Some(b)) =
                                    (&r.app, bundle)
                                {
                                    r.app = AppMatch::BundleId(b);
                                }
                            })
                        });
                    }
                }),
        )
        .when(by_app, |el| {
            el.child(
                div()
                    .relative()
                    .pl(px(24.))
                    .child(
                        chip("rule-app-chip", app_text)
                            .on_click(cx.listener(|s, _, _, cx| s.auto_open_app_menu(cx))),
                    )
                    .when(app_menu_open, |el| {
                        let mut m = menu(cx).child(help_text("Running now").px(px(10.)).py(px(4.)));
                        for (i, app) in s.auto_running.iter().enumerate() {
                            let Some(bundle) = app.bundle_id.clone() else {
                                continue;
                            };
                            let on = rule.app == AppMatch::BundleId(bundle.clone());
                            m = m.child(
                                menu_row(("running-app", i), on)
                                    .child(div().flex_1().child(app.name.clone()))
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .font_family(MONO)
                                            .text_color(c(MUTED))
                                            .child(bundle.clone()),
                                    )
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.close_popover(cx);
                                        if let Some(a) = auto(cx) {
                                            let b = bundle.clone();
                                            a.update(cx, |a, cx| {
                                                a.edit_rule(id, cx, |r| {
                                                    r.app = AppMatch::BundleId(b)
                                                })
                                            });
                                        }
                                    })),
                            );
                        }
                        el.child(
                            div()
                                .absolute()
                                .top(px(38.))
                                .left(px(24.))
                                .child(deferred(anchored().child(m))),
                        )
                    }),
            )
        })
        .child(
            Radio::new("by-name")
                .label("App name contains")
                .checked(!by_app)
                .on_click(cx.listener(move |s, _, window, cx| {
                    if let Some(a) = auto(cx) {
                        let name = match a
                            .read(cx)
                            .rules
                            .rules
                            .iter()
                            .find(|r| r.id == id)
                            .map(app_label)
                        {
                            Some((n, _)) => n,
                            None => String::new(),
                        };
                        a.update(cx, |a, cx| {
                            a.edit_rule(id, cx, |r| {
                                if matches!(r.app, AppMatch::BundleId(_)) {
                                    r.app = AppMatch::NameContains(name.clone());
                                }
                            })
                        });
                        s.auto_name_input
                            .update(cx, |i, cx| i.set_value(name, window, cx));
                    }
                })),
        )
        .when(!by_app, |el| {
            el.child(div().pl(px(24.)).child(Input::new(&s.auto_name_input)))
        })
        .child(help_text(if by_app {
            "Matched by bundle ID, so it keeps working if the app is renamed or updated."
        } else {
            "Any app whose name contains this text, ignoring case. Imported rules use this."
        }));

    let profile_section = v_flex()
        .gap(px(6.))
        .child(field_label("Switch the duckyPad to"))
        .map(|el| {
            if profiles.is_empty() {
                el.child(Input::new(&s.auto_target_input)).child(help_text(
                    "Read the duckyPad to pick from its profiles. Names must match exactly.",
                ))
            } else {
                let current = if rule.target.is_empty() {
                    "Choose a profile".to_owned()
                } else {
                    rule.target.clone()
                };
                el.child(
                    div()
                        .relative()
                        .child(chip("rule-profile-chip", current).on_click(
                            cx.listener(|s, _, _, cx| s.toggle_popover(Pop::RuleProfile, cx)),
                        ))
                        .when(prof_menu_open, |el| {
                            let mut m = menu(cx);
                            for (i, p) in profiles.iter().enumerate() {
                                let p = p.clone();
                                let on = rule.target == p;
                                m = m.child(
                                    menu_row(("rule-profile", i), on).child(p.clone()).on_click(
                                        cx.listener(move |s, _, window, cx| {
                                            s.close_popover(cx);
                                            if let Some(a) = auto(cx) {
                                                let p2 = p.clone();
                                                a.update(cx, |a, cx| {
                                                    a.edit_rule(id, cx, |r| r.target = p2)
                                                });
                                            }
                                            let p3 = p.clone();
                                            s.auto_target_input
                                                .update(cx, |i, cx| i.set_value(p3, window, cx));
                                        }),
                                    ),
                                );
                            }
                            el.child(
                                div()
                                    .absolute()
                                    .top(px(38.))
                                    .left_0()
                                    .child(deferred(anchored().child(m))),
                            )
                        }),
                )
                .child(help_text(
                    "Profiles on the duckyPad, as last read. Names must match exactly.",
                ))
            }
        });

    v_flex()
        .bg(c(0xFFFFFF))
        .border_1()
        .border_color(c(BORDER_SOFT))
        .rounded(px(12.))
        .p(px(18.))
        .gap(px(16.))
        .child(
            h_flex()
                .justify_between()
                .items_center()
                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(format!("Rule {number}")))
                .child(
                    h_flex()
                        .gap(px(6.))
                        .child(move_btn("rule-up", "arrow-up", true, cx))
                        .child(move_btn("rule-down", "arrow-down", false, cx)),
                ),
        )
        .child(app_section)
        .child(profile_section)
        .when_some(rule.window_title.clone().filter(|_| issues.contains(&RuleIssue::NeedsWindowTitles)), |el, t| {
            el.child(
                help_text(format!(
                    "Imported with window title “{t}”. Window-title rules come in a later update, so this rule doesn't match yet."
                ))
                .text_color(c(AMBER_INK))
                .bg(c(AMBER_TINT))
                .rounded(px(8.))
                .px(px(10.))
                .py(px(8.)),
            )
        })
        .child(Checkbox::new("rule-enabled-editor").label("Enabled").checked(rule.enabled).on_click(move |on, _, cx| {
            if let Some(a) = auto(cx) {
                let on = *on;
                a.update(cx, |a, cx| a.edit_rule(id, cx, |r| r.enabled = on));
            }
        }))
        .child(
            h_flex()
                .justify_between()
                .items_center()
                .gap(px(8.))
                .pt(px(12.))
                .border_t_1()
                .border_color(c(0xECECF0))
                .child(help_text("Saved as you edit. Rules live on this Mac, not on the duckyPad.").max_w(px(200.)))
                .child(
                    button("rule-delete", false)
                        .text_color(c(RED))
                        .text_size(px(12.))
                        .child("Delete rule…")
                        .on_click(cx.listener(move |s, _, window, cx| s.auto_confirm_delete(id, window, cx))),
                ),
        )
}

fn import_dialog(imp: AutoImport, cx: &mut Context<Studio>) -> Div {
    let path = imp.path.display().to_string();
    let path = std::env::var("HOME")
        .map(|h| path.replacen(&h, "~", 1))
        .unwrap_or(path);
    let mut dialog = v_flex()
        .id("import-dialog")
        .occlude()
        .w(px(560.))
        .bg(c(0xFFFFFF))
        .rounded(px(12.))
        .shadow_lg()
        .p(px(22.))
        .gap(px(14.))
        .child(
            div()
                .text_size(px(17.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Import from the official autoswitcher"),
        )
        .child(
            div()
                .text_size(px(12.))
                .font_family(MONO)
                .text_color(c(MUTED))
                .child(path),
        );
    let mut count = 0;
    match &imp.result {
        Err(e) => {
            dialog = dialog.child(help_text(e.clone()).text_color(c(RED)));
        }
        Ok(p) => {
            count = p.to_add.len();
            let mut list = v_flex()
                .border_1()
                .border_color(c(BORDER_SOFT))
                .rounded(px(10.))
                .overflow_hidden();
            if p.to_add.is_empty() {
                list = list.child(
                    div()
                        .px(px(12.))
                        .py(px(10.))
                        .text_size(px(13.))
                        .text_color(c(MUTED))
                        .child("Nothing new to import."),
                );
            }
            for r in &p.to_add {
                let (name, _) = app_label(r);
                list = list.child(
                    h_flex()
                        .px(px(12.))
                        .py(px(10.))
                        .gap(px(12.))
                        .justify_between()
                        .border_b_1()
                        .border_color(c(0xECECF0))
                        .text_size(px(13.))
                        .child(
                            h_flex()
                                .gap(px(4.))
                                .child(div().text_color(c(MUTED)).child("App name contains"))
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(name)),
                        )
                        .child(
                            h_flex()
                                .gap(px(8.))
                                .child("→")
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(r.target.clone()),
                                )
                                .when(r.window_title.is_some(), |el| {
                                    el.child(issue_tag(RuleIssue::NeedsWindowTitles))
                                })
                                .when(!r.enabled, |el| {
                                    el.child(tag("Disabled", INK_2, SEGMENT_BG))
                                }),
                        ),
                );
            }
            let mut text = format!(
                "{count} {} will be added after your current rules.",
                if count == 1 { "rule" } else { "rules" }
            );
            if p.duplicates > 0 {
                text.push_str(&format!(
                    " {} already here {} skipped.",
                    p.duplicates,
                    if p.duplicates == 1 { "is" } else { "are" }
                ));
            }
            text.push_str(if p.official_enabled {
                " Auto-switch is on in the official app; this doesn't change the switch here."
            } else {
                " Auto-switch is off in the official app; this doesn't change the switch here."
            });
            dialog = dialog
                .child(list)
                .child(help_text(text).text_color(c(INK_2)))
                .child(
                    help_text("Quit the official autoswitcher afterwards, so the two apps don't both switch the duckyPad.")
                        .text_color(c(AMBER_INK))
                        .bg(c(AMBER_TINT))
                        .rounded(px(8.))
                        .px(px(10.))
                        .py(px(8.)),
                );
        }
    }
    dialog = dialog.child(
        h_flex()
            .justify_between()
            .items_center()
            .child(
                div()
                    .id("import-choose")
                    .text_size(px(13.))
                    .text_color(c(BLUE))
                    .child("Choose another file…")
                    .on_click(cx.listener(|s, _, _, cx| s.auto_choose_import_file(cx))),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        button("import-cancel", false)
                            .child("Cancel")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.auto_import = None;
                                cx.notify();
                            })),
                    )
                    .when(count > 0, |el| {
                        el.child(
                            button("import-ok", true)
                                .child(format!(
                                    "Import {count} {}",
                                    if count == 1 { "rule" } else { "rules" }
                                ))
                                .on_click(
                                    cx.listener(|s, _, window, cx| s.auto_do_import(window, cx)),
                                ),
                        )
                    }),
            ),
    );
    div()
        .absolute()
        .inset_0()
        .bg(hsla(0., 0., 0.12, 0.28))
        .flex()
        .justify_center()
        .pt(px(120.))
        .child(dialog)
}
