//! Undo and redo for workspace edits (DPS-092).
//!
//! Each step keeps the whole editing state from before an edit: the edited
//! card, its diagnostics and the selection. A card is a few hundred small
//! files, so copies are cheap next to the 200-step limit.

use std::collections::{BTreeMap, VecDeque};

use dp_model::{Card, KeyId, ScriptKind};

use crate::{Diagnostic, ScriptId};

/// Most undo steps kept; the oldest is dropped first.
pub const MAX_UNDO_STEPS: usize = 200;

/// The editing state an undo step goes back to.
#[derive(Debug, Clone)]
pub(crate) struct State {
    pub card: Card,
    pub diagnostics: BTreeMap<ScriptId, Diagnostic>,
    pub profile: Option<String>,
    pub key: Option<KeyId>,
}

/// Edits to the same text field in a row make one undo step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Group {
    KeyName(String, KeyId),
    Script(String, KeyId, ScriptKind),
}

#[derive(Debug, Clone)]
struct Step {
    label: String,
    state: State,
}

#[derive(Debug, Default)]
pub(crate) struct History {
    undo: VecDeque<Step>,
    redo: Vec<Step>,
    open: Option<Group>,
}

impl History {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Ends the current typing group, so the next keystroke starts a new step.
    pub fn close_group(&mut self) {
        self.open = None;
    }

    /// Records the state from before an edit that changed the card.
    pub fn push(&mut self, label: String, group: Option<Group>, before: State) {
        self.redo.clear();
        if group.is_some() && group == self.open {
            return;
        }
        self.open = group;
        self.undo.push_back(Step {
            label,
            state: before,
        });
        while self.undo.len() > MAX_UNDO_STEPS {
            self.undo.pop_front();
        }
    }

    /// Takes the newest undo step, leaving `now` for redo.
    pub fn undo(&mut self, now: State) -> Option<(String, State)> {
        let step = self.undo.pop_back()?;
        self.open = None;
        self.redo.push(Step {
            label: step.label.clone(),
            state: now,
        });
        Some((step.label, step.state))
    }

    /// Takes the newest redo step, leaving `now` for undo.
    pub fn redo(&mut self, now: State) -> Option<(String, State)> {
        let step = self.redo.pop()?;
        self.open = None;
        self.undo.push_back(Step {
            label: step.label.clone(),
            state: now,
        });
        Some((step.label, step.state))
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo.back().map(|s| s.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|s| s.label.as_str())
    }
}
