//! Source lines with Python object identity.
//!
//! The reference compiler mutates `ds_line` objects in place and sometimes puts
//! the same object in a listing twice (REPEAT). An arena plus listings of
//! indices gives the same sharing.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DsLine {
    pub content: String,
    /// Original line number, from 1. Negative for imported lines; 0 when unknown.
    pub orig: i64,
    pub py_lnum: Option<usize>,
    pub indent: i64,
}

#[derive(Debug, Default, Clone)]
pub struct Arena {
    lines: Vec<DsLine>,
}

pub type LineId = usize;

impl Arena {
    pub fn add(&mut self, content: impl Into<String>, orig: i64) -> LineId {
        self.lines.push(DsLine {
            content: content.into(),
            orig,
            py_lnum: None,
            indent: 0,
        });
        self.lines.len() - 1
    }

    /// `copy.deepcopy(line_obj)`.
    pub fn deep_copy(&mut self, id: LineId) -> LineId {
        let copy = self.lines.get(id).cloned().unwrap_or(DsLine {
            content: String::new(),
            orig: 0,
            py_lnum: None,
            indent: 0,
        });
        self.lines.push(copy);
        self.lines.len() - 1
    }

    pub fn get(&self, id: LineId) -> &DsLine {
        static EMPTY: DsLine = DsLine {
            content: String::new(),
            orig: 0,
            py_lnum: None,
            indent: 0,
        };
        self.lines.get(id).unwrap_or(&EMPTY)
    }

    pub fn get_mut(&mut self, id: LineId) -> Option<&mut DsLine> {
        self.lines.get_mut(id)
    }

    pub fn set_content(&mut self, id: LineId, content: String) {
        if let Some(l) = self.lines.get_mut(id) {
            l.content = content;
        }
    }
}
