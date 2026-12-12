//! The script editor window (ScriptEditor artboard, DPS-094): a large editor
//! for the key selected in the main window, with When pressed / When
//! released tabs, find and replace, comment lines, go to line, text size,
//! wrap, suggestions, a problems list and the duckyScript help sidebar.
//!
//! Text goes through the main window's workspace, so edits are undoable and
//! compiled the same way, and show in the main window as you type.

use std::rc::Rc;

use dp_model::ScriptKind;
use dp_workspace::{HELP_TOPICS, HelpEntry, help_entries};
use gpui_kit::component::input::{
    CompletionProvider, Editor, EditorState, Input, InputEvent, InputState, Position, Rope,
    RopeExt as _,
};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use lsp_types::{CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse};

use crate::design::*;
use crate::panels::editor_card::thousands;
use crate::studio::{Studio, mark_diagnostics, problem_lines};

actions!(script_window, [ToggleComment, GoToLine]);

/// Cmd+/ comments lines and Cmd+L goes to a line, in the editor window only.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-/", ToggleComment, Some("ScriptWindow")),
        KeyBinding::new("cmd-l", GoToLine, Some("ScriptWindow")),
    ]);
}

/// Suggestions from the verified help entries (DPS-094).
struct DuckyCompletions;

impl CompletionProvider for DuckyCompletions {
    fn completions(
        &self,
        rope: &Rope,
        offset: usize,
        _: CompletionContext,
        _: &mut Window,
        _: &mut App,
    ) -> Task<anyhow::Result<CompletionResponse>> {
        let before = rope.slice(..offset.min(rope.len())).to_string();
        let word: String = before
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let start = offset.saturating_sub(word.len());
        let start_pos = rope.offset_to_position(start);
        let end_pos = rope.offset_to_position(offset);
        let items = dp_workspace::suggestions(&word)
            .into_iter()
            .map(|(k, e)| CompletionItem {
                label: k.to_string(),
                filter_text: Some(word.clone()),
                kind: Some(CompletionItemKind::KEYWORD),
                detail: Some(e.short.to_string()),
                text_edit: Some(lsp_types::CompletionTextEdit::Edit(lsp_types::TextEdit {
                    range: lsp_types::Range {
                        start: start_pos,
                        end: end_pos,
                    },
                    new_text: k.to_string(),
                })),
                ..Default::default()
            })
            .collect();
        Task::ready(Ok(CompletionResponse::Array(items)))
    }

    fn is_completion_trigger(&self, _: usize, new_text: &str, _: &mut App) -> bool {
        new_text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    }
}

pub struct ScriptWindow {
    studio: Entity<Studio>,
    editor: Entity<EditorState>,
    query: Entity<InputState>,
    goto: Entity<InputState>,
    tab: ScriptKind,
    /// The key and profile shown, to notice when the main window selects
    /// another key.
    shown: Option<(String, u8)>,
    font_size: f32,
    wrap: bool,
    help_open: bool,
    goto_open: bool,
    topic: &'static str,
    picked: &'static str,
    syncing: bool,
    _subscriptions: Vec<Subscription>,
}

impl ScriptWindow {
    pub fn new(studio: Entity<Studio>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("duckyscript")
                .line_number(true)
                .soft_wrap(false)
        });
        editor.update(cx, |e, cx| {
            e.set_highlighter_factory(crate::highlight::factory(), cx);
            e.lsp_mut().completion_provider = Some(Rc::new(DuckyCompletions));
        });
        let query = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search commands, e.g. delay, mouse")
        });
        let goto = cx.new(|cx| InputState::new(window, cx).placeholder("Line"));
        let tab = studio.read(cx).tab;
        let subs = vec![
            cx.observe_in(&studio, window, |this, _, window, cx| {
                this.follow(window, cx)
            }),
            cx.subscribe(&editor, Self::on_edit),
            cx.observe(&editor, |_, _, cx| cx.notify()),
            cx.subscribe(&query, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe_in(&goto, window, Self::on_goto),
        ];
        let mut this = Self {
            studio,
            editor,
            query,
            goto,
            tab,
            shown: None,
            font_size: 14.,
            wrap: false,
            help_open: true,
            goto_open: false,
            topic: "Timing",
            picked: "DELAY",
            syncing: false,
            _subscriptions: subs,
        };
        this.load(window, cx);
        this
    }

    /// Fills the editor from the workspace for the selected key and tab.
    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (text, shown) = {
            let s = self.studio.read(cx);
            let key = s.ws.selected_key();
            let text = key
                .and_then(|k| s.ws.script(k, self.tab).ok())
                .unwrap_or_default();
            let shown =
                s.ws.selected_profile()
                    .zip(key)
                    .map(|(p, k)| (p.to_string(), k.get()));
            (text, shown)
        };
        self.shown = shown;
        self.syncing = true;
        self.editor
            .update(cx, |e, cx| e.set_value(text, window, cx));
        self.syncing = false;
        self.refresh_diagnostics(cx);
    }

    fn refresh_diagnostics(&mut self, cx: &mut Context<Self>) {
        let diag = {
            let s = self.studio.read(cx);
            s.ws.selected_key()
                .and_then(|k| s.ws.diagnostic(k, self.tab))
                .cloned()
        };
        mark_diagnostics(&self.editor, diag.as_ref(), cx);
    }

    /// The main window changed: follow its selection, take outside edits
    /// (an undo there, say), or close when the card is gone.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (loaded, key, shown, text) = {
            let s = self.studio.read(cx);
            let key = s.ws.selected_key();
            let shown =
                s.ws.selected_profile()
                    .zip(key)
                    .map(|(p, k)| (p.to_string(), k.get()));
            let text = key.and_then(|k| s.ws.script(k, self.tab).ok());
            (s.ws.is_loaded(), key, shown, text)
        };
        if !loaded || key.is_none() {
            cx.defer_in(window, |_, window, _| window.remove_window());
            return;
        }
        let current = self.editor.read(cx).value().to_string();
        if shown != self.shown || text.as_deref().is_some_and(|t| t != current) {
            cx.defer_in(window, |this, window, cx| this.load(window, cx));
        } else {
            self.refresh_diagnostics(cx);
        }
        cx.notify();
    }

    fn on_edit(&mut self, editor: Entity<EditorState>, e: &InputEvent, cx: &mut Context<Self>) {
        if self.syncing || !matches!(e, InputEvent::Change) {
            return;
        }
        let text = editor.read(cx).value().to_string();
        let tab = self.tab;
        self.studio
            .update(cx, |s, cx| s.script_from_window(tab, &text, cx));
    }

    fn on_goto(
        &mut self,
        input: &Entity<InputState>,
        e: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(e, InputEvent::PressEnter { .. }) {
            return;
        }
        if let Ok(line) = input.read(cx).value().trim().parse::<u32>() {
            self.go_to_line(line.max(1) as usize, window, cx);
        }
        self.goto_open = false;
        cx.notify();
    }

    fn go_to_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let row = u32::try_from(line.saturating_sub(1)).unwrap_or(0);
        self.editor.update(cx, |e, cx| {
            e.set_cursor_position(Position::new(row, 0), window, cx);
            e.focus(window, cx);
        });
    }

    fn select_tab(&mut self, tab: ScriptKind, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        self.load(window, cx);
        cx.notify();
    }

    fn dispatch(&mut self, action: Box<dyn Action>, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |e, cx| e.focus(window, cx));
        window.dispatch_action(action, cx);
    }

    /// Adds `// ` to the selected lines, or takes it off when every one has it.
    fn toggle_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |e, cx| {
            let text = e.value().to_string();
            let sel = e.selected_range();
            let (start, end, replaced) = comment_lines(&text, sel.start, sel.end);
            e.set_selected_range(start..end, cx);
            e.replace(replaced, window, cx);
            e.focus(window, cx);
        });
    }

    /// Inserts a help example on its own line at the cursor.
    fn insert_example(&mut self, example: &str, window: &mut Window, cx: &mut Context<Self>) {
        let example = example.to_string();
        self.editor.update(cx, |e, cx| {
            let text = e.value().to_string();
            let pos = e.cursor_position();
            let line = text.lines().nth(pos.line as usize).unwrap_or_default();
            if line.trim().is_empty() {
                e.set_cursor_position(Position::new(pos.line, 0), window, cx);
                e.insert(example, window, cx);
            } else {
                let width = u32::try_from(line.encode_utf16().count()).unwrap_or(u32::MAX);
                e.set_cursor_position(Position::new(pos.line, width), window, cx);
                e.insert(format!("\n{example}"), window, cx);
            }
            e.focus(window, cx);
        });
    }
}

/// The lines touched by `start..end` with `// ` added, or removed when every
/// non-empty one already starts with it. Returns the byte range of those
/// lines and their new text.
pub fn comment_lines(text: &str, start: usize, end: usize) -> (usize, usize, String) {
    let start = start.min(text.len());
    let end = end.min(text.len()).max(start);
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[end..].find('\n').map_or(text.len(), |i| end + i);
    let block = &text[line_start..line_end];
    let lines: Vec<&str> = block.split('\n').collect();
    let all_commented = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .all(|l| l.trim_start().starts_with("//"));
    let new: Vec<String> = lines
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                (*l).to_string()
            } else if all_commented {
                let indent = l.len() - l.trim_start().len();
                let rest = &l[indent..];
                let rest = rest
                    .strip_prefix("// ")
                    .or_else(|| rest.strip_prefix("//"))
                    .unwrap_or(rest);
                format!("{}{rest}", &l[..indent])
            } else {
                format!("// {l}")
            }
        })
        .collect();
    (line_start, line_end, new.join("\n"))
}

fn tool(id: &'static str, icon: &'static str) -> Stateful<Div> {
    h_flex()
        .id(id)
        .size(px(30.))
        .justify_center()
        .rounded(px(6.))
        .text_color(c(INK))
        .hover(|el| el.bg(c(WINDOW_BG)))
        .child(lucide(icon).size(px(16.)).text_color(c(INK)))
}

fn sep() -> Div {
    div().w(px(1.)).h(px(22.)).mx(px(4.)).bg(c(BORDER_SOFT))
}

fn tab_button(id: &'static str, label: &'static str, on: bool, has: bool) -> Stateful<Div> {
    h_flex()
        .id(id)
        .gap(px(7.))
        .px(px(14.))
        .py(px(6.))
        .rounded(px(6.))
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .map(|el| {
            if on {
                el.bg(c(0xFFFFFF)).text_color(c(INK)).shadow(vec![shadow(
                    c(POPOVER_BORDER),
                    0.,
                    0.,
                    1.,
                )])
            } else {
                el.text_color(c(INK_2))
            }
        })
        .child(label)
        .child(
            div()
                .size(px(6.))
                .rounded_full()
                .when(has, |el| el.bg(c(BLUE))),
        )
}

fn pill(on: bool) -> (u32, u32) {
    if on {
        (BLUE_INK, BLUE_TINT)
    } else {
        (INK, 0xFFFFFF)
    }
}

impl Render for ScriptWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, press_has, release_has, diag) = {
            let s = self.studio.read(cx);
            let key = s.ws.selected_key();
            let name = key.and_then(|k| s.ws.key_view(k).ok()).and_then(|v| v.name);
            let profile = s.ws.selected_profile().unwrap_or_default().to_string();
            let title = match (key, name) {
                (Some(k), Some(n)) => format!("Key {} · {n} · {profile} profile", k.get()),
                (Some(k), None) => format!("Key {} · {profile} profile", k.get()),
                _ => "Script editor".to_string(),
            };
            let has = |kind| {
                key.and_then(|k| s.ws.script(k, kind).ok())
                    .is_some_and(|t| !t.trim().is_empty())
            };
            (
                title,
                has(ScriptKind::Press),
                has(ScriptKind::Release),
                key.and_then(|k| s.ws.diagnostic(k, self.tab)).cloned(),
            )
        };
        let problems = diag.as_ref().map(problem_lines).unwrap_or_default();
        let errors = problems
            .iter()
            .filter(|p| p.level == dp_script::LintLevel::Error)
            .count();
        let text = self.editor.read(cx).value().to_string();
        let empty = text.trim().is_empty();
        let pos = self.editor.read(cx).cursor_position();
        let size = if empty {
            0
        } else {
            diag.as_ref()
                .and_then(|d| d.compiled)
                .map_or(0, |c| c.bytes)
        };
        let search_open = self.editor.read(cx).search_session().open;

        // ---- toolbar ----
        let toolbar = h_flex()
            .h(px(52.))
            .flex_none()
            .px(px(14.))
            .gap(px(6.))
            .border_b_1()
            .border_color(c(BORDER_SOFT))
            .bg(c(0xFFFFFF))
            .child(
                h_flex()
                    .p(px(2.))
                    .mr(px(8.))
                    .rounded(px(8.))
                    .bg(c(SEGMENT_BG))
                    .child(
                        tab_button(
                            "sw-press",
                            "When pressed",
                            self.tab == ScriptKind::Press,
                            press_has,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.select_tab(ScriptKind::Press, window, cx)
                        })),
                    )
                    .child(
                        tab_button(
                            "sw-release",
                            "When released",
                            self.tab == ScriptKind::Release,
                            release_has,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.select_tab(ScriptKind::Release, window, cx)
                        })),
                    ),
            )
            .child(sep())
            .child(
                tool("sw-undo", "undo-2").on_click(cx.listener(|this, _, window, cx| {
                    this.dispatch(Box::new(gpui_kit::component::input::Undo), window, cx)
                })),
            )
            .child(
                tool("sw-redo", "redo-2").on_click(cx.listener(|this, _, window, cx| {
                    this.dispatch(Box::new(gpui_kit::component::input::Redo), window, cx)
                })),
            )
            .child(sep())
            .child(
                tool("sw-find", "search")
                    .when(search_open, |el| el.bg(c(BLUE_TINT)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        let open = this.editor.read(cx).search_session().open;
                        this.editor.update(cx, |e, cx| {
                            if open {
                                e.close_search(cx);
                            } else {
                                e.open_search(true, cx);
                            }
                        });
                        let _ = window;
                        cx.notify();
                    })),
            )
            .child(
                tool("sw-comment", "slash")
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_comment(window, cx))),
            )
            .child(
                tool("sw-indent", "list-indent-increase").on_click(cx.listener(
                    |this, _, window, cx| {
                        this.dispatch(Box::new(gpui_kit::component::input::Indent), window, cx)
                    },
                )),
            )
            .child(
                tool("sw-goto", "list-ordered")
                    .when(self.goto_open, |el| el.bg(c(BLUE_TINT)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.goto_open = !this.goto_open;
                        if this.goto_open {
                            this.goto.update(cx, |g, cx| {
                                g.set_value("", window, cx);
                                g.focus(window, cx);
                            });
                        }
                        cx.notify();
                    })),
            )
            .when(self.goto_open, |el| {
                el.child(div().w(px(80.)).child(Input::new(&self.goto)))
            })
            .child(sep())
            .child(
                tool("sw-smaller", "a-arrow-down").on_click(cx.listener(|this, _, _, cx| {
                    this.font_size = (this.font_size - 1.).max(11.);
                    cx.notify();
                })),
            )
            .child(
                tool("sw-larger", "a-arrow-up").on_click(cx.listener(|this, _, _, cx| {
                    this.font_size = (this.font_size + 1.).min(20.);
                    cx.notify();
                })),
            )
            .child(
                gpui_kit::component::checkbox::Checkbox::new("sw-wrap")
                    .label("Wrap long lines")
                    .checked(self.wrap)
                    .ml(px(6.))
                    .on_click(cx.listener(|this, on: &bool, window, cx| {
                        this.wrap = *on;
                        let wrap = *on;
                        this.editor
                            .update(cx, |e, cx| e.set_soft_wrap(wrap, window, cx));
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .child({
                let (fg, bg) = if errors > 0 {
                    (RED, RED_TINT)
                } else {
                    (GREEN_INK, GREEN_TINT)
                };
                div()
                    .mr(px(6.))
                    .px(px(9.))
                    .py(px(3.))
                    .rounded(px(10.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(fg))
                    .bg(c(bg))
                    .child(match errors {
                        0 => "No errors".to_string(),
                        1 => "1 error".to_string(),
                        n => format!("{n} errors"),
                    })
            })
            .child({
                let (fg, bg) = pill(self.help_open);
                h_flex()
                    .id("sw-help")
                    .h(px(30.))
                    .px(px(12.))
                    .gap(px(6.))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(c(if self.help_open { 0xB9CBEA } else { BORDER }))
                    .bg(c(bg))
                    .text_color(c(fg))
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(lucide("panel-right").size(px(14.)).text_color(c(fg)))
                    .child("Help")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.help_open = !this.help_open;
                        cx.notify();
                    }))
            })
            .child(
                h_flex()
                    .id("sw-done")
                    .h(px(30.))
                    .px(px(12.))
                    .rounded(px(7.))
                    .bg(c(BLUE))
                    .text_color(c(0xFFFFFF))
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .child("Done")
                    .on_click(|_, window, _| window.remove_window()),
            );

        // ---- code, problems ----
        let code = div().flex_1().min_h_0().bg(c(0xFFFFFF)).py(px(10.)).child(
            Editor::new(&self.editor)
                .h(relative(1.))
                .bordered(false)
                .font_family(MONO)
                .text_size(px(self.font_size)),
        );
        let empty_release = self.tab == ScriptKind::Release && empty;
        let problems_panel = v_flex()
            .flex_none()
            .border_t_1()
            .border_color(c(BORDER_SOFT))
            .bg(c(PANEL_BG))
            .child(
                h_flex()
                    .px(px(14.))
                    .py(px(8.))
                    .gap(px(8.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(INK_2))
                    .child("Problems")
                    .child({
                        let (fg, bg) = if problems.is_empty() {
                            (GREEN_INK, GREEN_TINT)
                        } else if errors > 0 {
                            (RED, RED_TINT)
                        } else {
                            (AMBER_INK, AMBER_TINT)
                        };
                        div()
                            .px(px(7.))
                            .py(px(1.))
                            .rounded(px(8.))
                            .text_color(c(fg))
                            .bg(c(bg))
                            .child(if problems.is_empty() {
                                "none".to_string()
                            } else {
                                problems.len().to_string()
                            })
                    }),
            )
            .map(|el| {
                if problems.is_empty() {
                    el.child(
                        div()
                            .px(px(14.))
                            .pb(px(10.))
                            .text_size(px(13.))
                            .text_color(c(MUTED))
                            .child(if empty {
                                "Nothing to check yet."
                            } else {
                                "No errors. The script compiles for the duckyPad."
                            }),
                    )
                } else {
                    el.child(v_flex().px(px(8.)).pb(px(10.)).gap(px(2.)).children(
                        problems.iter().take(6).enumerate().map(|(i, p)| {
                            let line = p.line;
                            let (fg, bg) = match p.level {
                                dp_script::LintLevel::Error => (0xFFFFFF, RED),
                                dp_script::LintLevel::Warning => (0xFFFFFF, AMBER_INK),
                                dp_script::LintLevel::Hint => (0xFFFFFF, MUTED),
                            };
                            h_flex()
                                .id(("problem", i))
                                .gap(px(10.))
                                .px(px(8.))
                                .py(px(6.))
                                .rounded(px(6.))
                                .text_size(px(13.))
                                .hover(|el| el.bg(c(0xFFFFFF)))
                                .child(
                                    div()
                                        .size(px(16.))
                                        .flex_none()
                                        .rounded_full()
                                        .bg(c(bg))
                                        .text_color(c(fg))
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::BOLD)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child("!"),
                                )
                                .child(
                                    div()
                                        .w(px(56.))
                                        .flex_none()
                                        .text_color(c(MUTED))
                                        .child(format!("Line {line}")),
                                )
                                .child(div().min_w_0().child(p.message.clone()))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.go_to_line(line, window, cx)
                                }))
                        }),
                    ))
                }
            });

        let editor_col = v_flex()
            .flex_1()
            .min_w_0()
            .child(code)
            .when(empty_release, |el| {
                el.child(
                    v_flex()
                        .px(px(28.))
                        .py(px(14.))
                        .gap(px(8.))
                        .border_t_1()
                        .border_color(c(BORDER_SOFT))
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Nothing happens when this key is let go"),
                        )
                        .child(
                            div()
                                .max_w(px(560.))
                                .text_size(px(13.))
                                .line_height(px(20.))
                                .text_color(c(INK_2))
                                .child("This script runs when the key is released. Leave it empty unless you need it, for example to let go of a key the pressed script held with KEYDOWN."),
                        ),
                )
            })
            .child(problems_panel);

        // ---- help ----
        let query = self.query.read(cx).value().to_string();
        let searching = !query.trim().is_empty();
        let shown: Vec<&'static HelpEntry> =
            help_entries((!searching).then_some(self.topic), &query);
        let picked = dp_workspace::HELP_ENTRIES
            .iter()
            .find(|e| e.title == self.picked)
            .or_else(|| shown.first().copied());
        let sidebar = v_flex()
            .w(px(380.))
            .flex_none()
            .h_full()
            .border_l_1()
            .border_color(c(BORDER_SOFT))
            .bg(c(WINDOW_BG))
            .child(
                v_flex()
                    .px(px(16.))
                    .pt(px(14.))
                    .pb(px(10.))
                    .gap(px(10.))
                    .border_b_1()
                    .border_color(c(BORDER_SOFT))
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("duckyScript help"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(c(MUTED))
                                    .child("duckyPad 2020 · DSVM 2"),
                            ),
                    )
                    .child(Input::new(&self.query))
                    .child(h_flex().flex_wrap().gap(px(6.)).children(
                        HELP_TOPICS.iter().map(|t| {
                            let t: &'static str = t;
                            let on = !searching && t == self.topic;
                            div()
                                .id(t)
                                .px(px(10.))
                                .py(px(4.))
                                .rounded(px(14.))
                                .border_1()
                                .text_size(px(12.))
                                .font_weight(FontWeight::MEDIUM)
                                .map(|el| {
                                    if on {
                                        el.bg(c(BLUE)).border_color(c(BLUE)).text_color(c(0xFFFFFF))
                                    } else {
                                        el.bg(c(0xFFFFFF))
                                            .border_color(c(BORDER))
                                            .text_color(c(INK))
                                    }
                                })
                                .child(t)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.topic = t;
                                    if let Some(first) = help_entries(Some(t), "").first() {
                                        this.picked = first.title;
                                    }
                                    this.query.update(cx, |q, cx| q.set_value("", window, cx));
                                    cx.notify();
                                }))
                        }),
                    )),
            )
            .child(
                v_flex()
                    .id("help-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(8.))
                    .gap(px(2.))
                    .when(shown.is_empty(), |el| {
                        el.child(
                            div()
                                .m(px(8.))
                                .text_size(px(13.))
                                .text_color(c(MUTED))
                                .child("Nothing matches. Try another word, or browse a topic."),
                        )
                    })
                    .children(shown.iter().map(|e| {
                        let title = e.title;
                        let on = picked.is_some_and(|p| p.title == title);
                        v_flex()
                            .id(title)
                            .w_full()
                            .px(px(10.))
                            .py(px(8.))
                            .gap(px(2.))
                            .rounded(px(8.))
                            .when(on, |el| {
                                el.bg(c(0xFFFFFF))
                                    .shadow(vec![shadow(c(0xB9CBEA), 0., 0., 1.)])
                            })
                            .child(
                                div()
                                    .font_family(MONO)
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(BLUE_INK))
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(c(MUTED))
                                    .child(e.short),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.picked = title;
                                cx.notify();
                            }))
                    })),
            )
            .when_some(picked, |el, d| {
                let example = d.example;
                el.child(
                    v_flex()
                        .flex_none()
                        .px(px(16.))
                        .py(px(14.))
                        .gap(px(10.))
                        .border_t_1()
                        .border_color(c(BORDER_SOFT))
                        .bg(c(0xFFFFFF))
                        .child(
                            h_flex()
                                .justify_between()
                                .child(
                                    div()
                                        .font_family(MONO)
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(BLUE_INK))
                                        .child(d.title),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(c(MUTED))
                                        .child(d.topic),
                                ),
                        )
                        .child(
                            div()
                                .px(px(8.))
                                .py(px(6.))
                                .rounded(px(6.))
                                .bg(c(0xF2F2F5))
                                .font_family(MONO)
                                .text_size(px(12.))
                                .child(d.syntax),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .line_height(px(19.))
                                .child(d.description),
                        )
                        .child(
                            v_flex()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(MUTED))
                                        .child("EXAMPLE"),
                                )
                                .child(
                                    div()
                                        .px(px(12.))
                                        .py(px(10.))
                                        .rounded(px(8.))
                                        .bg(c(0x1E1E22))
                                        .text_color(c(0xE8E8EC))
                                        .font_family(MONO)
                                        .text_size(px(12.))
                                        .line_height(px(18.))
                                        .children(d.example.lines().map(|l| {
                                            div().child(if l.is_empty() { " ".to_string() } else { l.to_string() })
                                        })),
                                ),
                        )
                        .child(
                            h_flex()
                                .justify_between()
                                .child(
                                    div()
                                        .id("full-reference")
                                        .text_size(px(12.))
                                        .text_color(c(BLUE))
                                        .child("Full duckyScript reference")
                                        .on_click(|_, _, cx| {
                                            cx.open_url(
                                                "https://dekunukem.github.io/duckyPad-Pro/doc/duckyscript_info.html",
                                            )
                                        }),
                                )
                                .child(
                                    h_flex()
                                        .id("insert-example")
                                        .h(px(30.))
                                        .px(px(12.))
                                        .rounded(px(7.))
                                        .bg(c(BLUE))
                                        .text_color(c(0xFFFFFF))
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .child("Insert at cursor")
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.insert_example(example, window, cx)
                                        })),
                                ),
                        ),
                )
            });

        // ---- status bar ----
        let status = h_flex()
            .h(px(28.))
            .flex_none()
            .px(px(14.))
            .gap(px(16.))
            .border_t_1()
            .border_color(c(BORDER_SOFT))
            .bg(c(WINDOW_BG))
            .text_size(px(12.))
            .text_color(c(MUTED))
            .child(format!("Ln {}, Col {}", pos.line + 1, pos.character + 1))
            .child(format!(
                "{} of {} bytes",
                thousands(size),
                thousands(dp_workspace::CODE_LIMIT)
            ))
            .child("Compiled for DSVM 2")
            .child(div().flex_1())
            .child(
                "Changes show in the main window as you type. Save writes them to the duckyPad.",
            );

        v_flex()
            .size_full()
            .key_context("ScriptWindow")
            .on_action(
                cx.listener(|this, _: &ToggleComment, window, cx| this.toggle_comment(window, cx)),
            )
            .on_action(cx.listener(|this, _: &GoToLine, window, cx| {
                this.goto_open = true;
                this.goto.update(cx, |g, cx| {
                    g.set_value("", window, cx);
                    g.focus(window, cx);
                });
                cx.notify();
            }))
            .bg(c(0xFFFFFF))
            .text_color(c(INK))
            .font_family(SANS)
            .child(
                h_flex()
                    .h(px(40.))
                    .flex_none()
                    .justify_center()
                    .border_b_1()
                    .border_color(c(BORDER_SOFT))
                    .bg(c(WINDOW_BG))
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            )
            .child(toolbar)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .child(editor_col.h_full())
                    .when(self.help_open, |el| el.child(sidebar)),
            )
            .child(status)
    }
}

#[cfg(test)]
mod tests {
    use super::comment_lines;

    #[test]
    fn comment_adds_and_removes() {
        let t = "DELAY 1\nSTRING a\nENTER";
        let (s, e, out) = comment_lines(t, 2, 12);
        assert_eq!((s, e), (0, 16));
        assert_eq!(out, "// DELAY 1\n// STRING a");
        let t2 = "// DELAY 1\n// STRING a";
        let (_, _, back) = comment_lines(t2, 0, t2.len());
        assert_eq!(back, "DELAY 1\nSTRING a");
    }

    #[test]
    fn comment_keeps_blank_lines() {
        let (_, _, out) = comment_lines("A\n\nB", 0, 4);
        assert_eq!(out, "// A\n\n// B");
    }
}
