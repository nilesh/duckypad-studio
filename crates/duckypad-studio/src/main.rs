//! duckyPad Studio (DPS-005 spike): a GPUI window with a multi-line script
//! editor that compiles as you type.

extern crate gpui_kit as gpui;

use dp_script::{ImportSources, KeyFlags, compile_key_detailed};
use gpui_kit::component::input::{Editor, EditorState, InputEvent};
use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme, v_flex};
use gpui_kit::*;

const SAMPLE: &str =
    "// duckyPad Studio spike\nVAR count = 0\nSTRING Hello from duckyPad Studio $count\nENTER\n";

struct Spike {
    editor: Entity<EditorState>,
    status: SharedString,
    _subscriptions: Vec<Subscription>,
}

impl Spike {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .line_number(true)
                .soft_wrap(false)
                .default_value(SAMPLE)
        });
        let subs = vec![cx.subscribe(&editor, |this, _, _: &InputEvent, cx| {
            this.recompile(cx);
        })];
        let mut s = Spike {
            editor,
            status: SharedString::default(),
            _subscriptions: subs,
        };
        s.recompile(cx);
        s
    }

    fn recompile(&mut self, cx: &mut Context<Self>) {
        let text = self.editor.read(cx).text().to_string();
        let imports = ImportSources::configurator(None);
        self.status = match compile_key_detailed(&text, KeyFlags::default(), Some(&imports)) {
            Ok(c) => format!("Compiles: {} bytes", c.bytes.len()).into(),
            Err(e) => format!("Line {}: {}", e.line, e.message).into(),
        };
        cx.notify();
    }
}

impl Render for Spike {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .p_4()
            .gap_2()
            .child(Label::new("duckyPad Studio"))
            .child(
                div().flex_1().child(
                    Editor::new(&self.editor)
                        .h(relative(1.))
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_size(cx.theme().mono_font_size),
                ),
            )
            .child(Label::new(self.status.clone()))
    }
}

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            cx.activate(true);
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("duckyPad Studio".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| Spike::new(window, cx))
            })
            .detach_and_log_err(cx);
        });
}
