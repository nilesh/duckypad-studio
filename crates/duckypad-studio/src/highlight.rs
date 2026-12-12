//! duckyScript colours for the script editor, using the token rules and
//! colours of Main.dc.html (`tok`): comment lines grey, `STRING` and friends
//! blue with their text green, numbers orange, other upper-case words blue.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::Rope;
use gpui_kit::component::input::{
    EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter,
    InputHighlighterFactory,
};
use gpui_kit::{Context, HighlightStyle, SharedString, Window};

use crate::design::{SYN_COMMENT, SYN_KEYWORD, SYN_NUMBER, SYN_STRING, c};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tok {
    Plain,
    Comment,
    Keyword,
    Text,
    Number,
}

const STRING_COMMANDS: [&str; 4] = ["STRINGLN ", "STRING ", "OLED_PRINT ", "OLED_CPRINT "];

/// Token runs for one line, as byte ranges within the line.
pub fn tokens(line: &str) -> Vec<(Range<usize>, Tok)> {
    let trimmed = line.trim_start();
    let lead = line.len() - trimmed.len();
    if trimmed.starts_with("//") || trimmed.starts_with("REM ") || trimmed == "REM" {
        return vec![(0..line.len(), Tok::Comment)];
    }
    if let Some(cmd) = STRING_COMMANDS.iter().find(|c| trimmed.starts_with(**c)) {
        let split = lead + cmd.len();
        return vec![(0..split, Tok::Keyword), (split..line.len(), Tok::Text)];
    }
    let mut out = Vec::new();
    let mut start = 0;
    for (i, ch) in line
        .char_indices()
        .chain(std::iter::once((line.len(), ' ')))
    {
        if ch == ' ' || ch == '\t' {
            if start < i {
                let w = &line[start..i];
                let tok = if w.chars().all(|c| c.is_ascii_digit()) {
                    Tok::Number
                } else if w.len() >= 2
                    && w.starts_with(|c: char| c.is_ascii_uppercase())
                    && w.chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
                {
                    Tok::Keyword
                } else {
                    Tok::Plain
                };
                out.push((start..i, tok));
            }
            if i < line.len() {
                out.push((i..i + ch.len_utf8(), Tok::Plain));
            }
            start = i + ch.len_utf8();
        }
    }
    out
}

#[derive(Default)]
struct DuckyHighlighter {
    text: String,
}

impl InputHighlighter for DuckyHighlighter {
    fn language(&self) -> SharedString {
        "duckyscript".into()
    }

    fn update(
        &mut self,
        _: Option<InputEdit>,
        text: &Rope,
        _: bool,
        _: &mut Window,
        _: &mut Context<EditorState>,
    ) {
        self.text = text.to_string();
    }

    fn styles(
        &self,
        range: &Range<usize>,
        _: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let mut runs = Vec::new();
        let mut offset = 0;
        for line in self.text.split_inclusive('\n') {
            let body = line.strip_suffix('\n').unwrap_or(line);
            let line_end = offset + line.len();
            if line_end > range.start && offset < range.end {
                for (r, tok) in tokens(body) {
                    let color = match tok {
                        Tok::Plain => None,
                        Tok::Comment => Some(c(SYN_COMMENT)),
                        Tok::Keyword => Some(c(SYN_KEYWORD)),
                        Tok::Text => Some(c(SYN_STRING)),
                        Tok::Number => Some(c(SYN_NUMBER)),
                    };
                    runs.push((
                        offset + r.start..offset + r.end,
                        HighlightStyle {
                            color,
                            ..Default::default()
                        },
                    ));
                }
                if body.len() < line.len() {
                    runs.push((offset + body.len()..line_end, HighlightStyle::default()));
                }
            }
            offset = line_end;
        }
        // Clip to the requested range and fill any gap so the runs cover it.
        let mut out: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        let mut at = range.start;
        for (r, style) in runs {
            let s = r.start.max(range.start);
            let e = r.end.min(range.end);
            if s >= e || e <= at {
                continue;
            }
            let s = s.max(at);
            if s > at {
                out.push((at..s, HighlightStyle::default()));
            }
            out.push((s..e, style));
            at = e;
        }
        if at < range.end {
            out.push((at..range.end, HighlightStyle::default()));
        }
        out
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

pub fn factory() -> InputHighlighterFactory {
    Rc::new(|_: &str| {
        let h: Box<dyn InputHighlighter> = Box::new(DuckyHighlighter::default());
        Some(h)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(line: &str) -> Vec<(&str, Tok)> {
        tokens(line)
            .into_iter()
            .filter(|(r, _)| !line[r.clone()].trim().is_empty())
            .map(|(r, t)| (&line[r], t))
            .collect()
    }

    #[test]
    fn colours_follow_the_mockup_rules() {
        assert_eq!(kinds("// note"), vec![("// note", Tok::Comment)]);
        assert_eq!(
            kinds("STRING Git: Push"),
            vec![("STRING ", Tok::Keyword), ("Git: Push", Tok::Text)]
        );
        assert_eq!(
            kinds("DELAY 200"),
            vec![("DELAY", Tok::Keyword), ("200", Tok::Number)]
        );
        assert_eq!(
            kinds("COMMAND SHIFT p"),
            vec![
                ("COMMAND", Tok::Keyword),
                ("SHIFT", Tok::Keyword),
                ("p", Tok::Plain)
            ]
        );
    }

    #[test]
    fn runs_cover_every_byte_of_a_line() {
        for line in ["", "  VAR $x = 10", "STRING hi", "// c", "IF $x > 3 THEN"] {
            let t = tokens(line);
            let mut at = 0;
            for (r, _) in &t {
                assert_eq!(r.start, at, "{line:?}");
                at = r.end;
            }
            assert_eq!(at, line.len(), "{line:?}");
        }
    }
}
