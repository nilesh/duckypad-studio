//! Comparing cards for the backups screen and the edited markers (DPS-088).

use dp_model::Card;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileChange {
    Added(String),
    Removed(String),
    Changed(String),
}

impl FileChange {
    pub fn path(&self) -> &str {
        match self {
            FileChange::Added(p) | FileChange::Removed(p) | FileChange::Changed(p) => p,
        }
    }
}

/// Files that differ between `from` and `to`, in path order.
pub fn compare(from: &Card, to: &Card) -> Vec<FileChange> {
    let a = from.files();
    let b = to.files();
    let mut out = Vec::new();
    for (p, bytes) in a {
        match b.get(p) {
            None => out.push(FileChange::Removed(p.clone())),
            Some(other) if other != bytes => out.push(FileChange::Changed(p.clone())),
            Some(_) => {}
        }
    }
    for p in b.keys() {
        if !a.contains_key(p) {
            out.push(FileChange::Added(p.clone()));
        }
    }
    out.sort_by(|x, y| x.path().cmp(y.path()));
    out
}
