//! duckyPad Studio's editing state (DPS-080 to DPS-089), kept free of UI types
//! so it can be tested without a window (DEC-010).
//!
//! A [`Workspace`] holds the card as it was read (`base`), the edited card, the
//! selection and a compile [`Diagnostic`] for every script. The GPUI app reads
//! views from it and calls its edit methods; device work happens elsewhere
//! (`dp-sync`) and hands cards in and out.

mod backups;
mod diagnostics;
mod help;
mod history;
mod keymaps;
mod script_help;
mod view;

use std::collections::BTreeMap;
use std::path::PathBuf;

use dp_model::{Card, KeyId, ModelError, ProfileName, ProfileRef, Rgb, ScriptKind};
use dp_script::KeyFlags;
use dp_sync::{CompileProblem, Plan};

pub use backups::{FileChange, compare};
pub use diagnostics::{CODE_LIMIT, CompiledInfo, Diagnostic, diagnose};
pub use help::{HelpTopic, TOPICS, search as search_help};
pub use history::MAX_UNDO_STEPS;
use history::{Group, History, State};
pub use keymaps::{KEYMAPS, layout_name};
pub use script_help::{HELP_ENTRIES, HELP_TOPICS, HelpEntry, help_entries, suggestions};
pub use view::{KeyView, OLED_NAME_CHARS, shown_name};

/// Profiles the 2020 firmware loads (numbers 1 to 31).
pub const MAX_PROFILES: usize = dp_model::MAX_PROFILES;

/// Where the loaded card came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Device {
        serial: String,
        firmware: String,
        read_only: bool,
        /// Backup taken when it was read.
        backup: PathBuf,
    },
    Folder(PathBuf),
}

impl Source {
    pub fn label(&self) -> String {
        match self {
            Source::Device {
                serial, firmware, ..
            } => format!("duckyPad {serial} (firmware {firmware})"),
            Source::Folder(p) => p.display().to_string(),
        }
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EditError {
    #[error("nothing is loaded")]
    NothingLoaded,
    #[error("no profile is selected")]
    NoProfile,
    #[error("key names must be one line")]
    NameHasLineBreak,
    #[error("key names can only use printable ASCII characters")]
    NameNotAscii,
    #[error("the duckyPad (2020) loads at most {MAX_PROFILES} profiles")]
    TooManyProfiles,
    #[error("profile names are 1 to 15 printable ASCII characters")]
    BadProfileName,
    #[error(transparent)]
    Model(#[from] ModelError),
}

type ScriptId = (String, KeyId, ScriptKind);

/// A card plus its diagnostics, built off the UI thread by [`Workspace::prepare`].
#[derive(Debug, Clone)]
pub struct Loaded {
    card: Card,
    source: Source,
    diagnostics: BTreeMap<ScriptId, Diagnostic>,
}

impl Loaded {
    /// False for a folder without `profile_info.txt` (not an SD card copy).
    pub fn has_profiles(&self) -> bool {
        self.card.profiles().is_ok_and(|p| !p.is_empty())
    }
}

/// A script waiting for a background compile. Pass it to [`Job::run`] off
/// the UI thread, then hand the result to [`Workspace::finish_compile`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub id: (String, KeyId, ScriptKind),
    pub source: String,
    pub flags: KeyFlags,
    pub user_header: Option<String>,
    generation: u64,
}

impl Job {
    pub fn run(&self) -> Diagnostic {
        diagnose(&self.source, self.flags, self.user_header.as_deref())
    }
}

/// What a save will write, prepared from the edited card.
#[derive(Debug, Clone)]
pub struct PreparedSave {
    /// The edited card with every script compiled.
    pub target: Card,
    /// Plan against the card as read. The save itself re-reads the device and
    /// only goes ahead if its fresh plan equals this one.
    pub plan: Plan,
}

#[derive(Debug, Default)]
pub struct Workspace {
    source: Option<Source>,
    base: Option<Card>,
    card: Option<Card>,
    profile: Option<String>,
    key: Option<KeyId>,
    diagnostics: BTreeMap<ScriptId, Diagnostic>,
    /// Diagnostics of the card as read, so revert needs no recompile.
    base_diagnostics: BTreeMap<ScriptId, Diagnostic>,
    generation: u64,
    history: History,
}

impl Workspace {
    pub fn new() -> Self {
        Self::default()
    }

    /// Compiles every script of `card`. Pure; run it on a background thread.
    pub fn prepare(card: Card, source: Source) -> Loaded {
        let mut diagnostics = BTreeMap::new();
        let header = card.user_header().ok().flatten();
        for p in card.profiles().unwrap_or_default() {
            let Ok(cfg) = card.config(&p.name) else {
                continue;
            };
            for key in KeyId::all() {
                let flags = KeyFlags {
                    allow_abort: cfg.allow_abort(key),
                    dont_repeat: cfg.dont_repeat(key),
                };
                for kind in [ScriptKind::Press, ScriptKind::Release] {
                    if let Ok(Some(src)) = card.script(&p.name, key, kind) {
                        diagnostics.insert(
                            (p.name.clone(), key, kind),
                            diagnose(&src, flags, header.as_deref()),
                        );
                    }
                }
            }
        }
        Loaded {
            card,
            source,
            diagnostics,
        }
    }

    /// Installs a prepared card as both the base and the edit, selecting the
    /// first profile the firmware loads and key 1.
    pub fn install(&mut self, loaded: Loaded) {
        let first = loaded
            .card
            .profiles()
            .unwrap_or_default()
            .into_iter()
            .find(|p| p.loaded_by_firmware)
            .map(|p| p.name);
        self.base = Some(loaded.card.clone());
        self.card = Some(loaded.card);
        self.source = Some(loaded.source);
        self.base_diagnostics = loaded.diagnostics.clone();
        self.diagnostics = loaded.diagnostics;
        self.profile = first;
        self.key = KeyId::new(1).ok();
        self.generation += 1;
        self.history.clear();
    }

    /// `prepare` then `install`, for tests and small cards.
    pub fn load(&mut self, card: Card, source: Source) {
        self.install(Self::prepare(card, source));
    }

    pub fn is_loaded(&self) -> bool {
        self.card.is_some()
    }

    pub fn source(&self) -> Option<&Source> {
        self.source.as_ref()
    }

    pub fn base(&self) -> Option<&Card> {
        self.base.as_ref()
    }

    pub fn card(&self) -> Option<&Card> {
        self.card.as_ref()
    }

    /// True when the edited card differs from the card as read.
    pub fn is_edited(&self) -> bool {
        self.base != self.card
    }

    /// Profiles whose files differ from the card as read, plus `profile_info.txt`
    /// changes reported as `None`.
    pub fn edited_profiles(&self) -> Vec<Option<String>> {
        let (Some(base), Some(card)) = (&self.base, &self.card) else {
            return Vec::new();
        };
        let mut out: Vec<Option<String>> = Vec::new();
        for c in compare(base, card) {
            let folder = dp_sync::profile_folder(c.path())
                .and_then(|d| d.strip_prefix("/profile_"))
                .map(str::to_string);
            if !out.contains(&folder) {
                out.push(folder);
            }
        }
        out
    }

    /// Throws away every edit, as one undoable step. The selection stays when
    /// the selected profile exists on the card as read.
    pub fn revert(&mut self) {
        let Some(base) = self.base.clone() else {
            return;
        };
        let _ = self.record("revert all changes", None, |w| {
            w.card = Some(base);
            w.diagnostics = w.base_diagnostics.clone();
            w.generation += 1;
            if !w.profile.as_ref().is_some_and(|p| w.has_profile(p)) {
                w.profile = w
                    .profiles()
                    .into_iter()
                    .find(|p| p.loaded_by_firmware)
                    .map(|p| p.name);
            }
            Ok(())
        });
    }

    // ---- undo (DPS-092) ----

    fn snapshot(&self) -> Option<State> {
        Some(State {
            card: self.card.clone()?,
            diagnostics: self.diagnostics.clone(),
            profile: self.profile.clone(),
            key: self.key,
        })
    }

    fn restore(&mut self, s: State) {
        self.card = Some(s.card);
        self.diagnostics = s.diagnostics;
        self.profile = s.profile;
        self.key = s.key;
        // Compile results still in flight belong to the state left behind.
        self.generation += 1;
    }

    /// Runs one edit. If it changed the card, the state from before it
    /// becomes an undo step; if it failed, the state from before is put back.
    fn record<T>(
        &mut self,
        label: impl Into<String>,
        group: Option<Group>,
        edit: impl FnOnce(&mut Self) -> Result<T, EditError>,
    ) -> Result<T, EditError> {
        let before = self.snapshot();
        match edit(self) {
            Ok(out) => {
                if let Some(before) = before
                    && self.card.as_ref() != Some(&before.card)
                {
                    self.history.push(label.into(), group, before);
                }
                Ok(out)
            }
            Err(e) => {
                if let Some(before) = before
                    && self.card.as_ref() != Some(&before.card)
                {
                    self.restore(before);
                }
                Err(e)
            }
        }
    }

    /// Goes back one step. Returns what was undone, for example
    /// `key 3 colour`, or `None` when there is nothing to undo.
    pub fn undo(&mut self) -> Option<String> {
        let now = self.snapshot()?;
        let (label, state) = self.history.undo(now)?;
        self.restore(state);
        Some(label)
    }

    /// Replays the step last undone. Any new edit clears what can be redone.
    pub fn redo(&mut self) -> Option<String> {
        let now = self.snapshot()?;
        let (label, state) = self.history.redo(now)?;
        self.restore(state);
        Some(label)
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.history.undo_label()
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.history.redo_label()
    }

    fn key_label(key: KeyId, what: &str) -> String {
        format!("key {} {what}", key.get())
    }

    /// Replaces the card as read with a fresh read of the device and keeps the
    /// edits. Used when a save stopped because the device changed: the next
    /// review then shows what the edits would change on the current card.
    pub fn rebase(&mut self, new_base: Card, source: Source) {
        self.base = Some(new_base);
        self.source = Some(source);
    }

    /// Loads `card` (for example a backup) as edits on top of the card as read.
    /// Nothing is written until the normal save (DPS-088).
    pub fn load_as_edit(&mut self, card: Card) {
        let loaded = Self::prepare(card, Source::Folder(PathBuf::new()));
        let _ = self.record("restore backup", None, |w| {
            w.card = Some(loaded.card);
            w.diagnostics = loaded.diagnostics;
            w.generation += 1;
            if !w.profile.as_ref().is_some_and(|p| w.has_profile(p)) {
                w.profile = w.profiles().into_iter().next().map(|p| p.name);
            }
            Ok(())
        });
    }

    // ---- selection ----

    pub fn profiles(&self) -> Vec<ProfileRef> {
        self.card
            .as_ref()
            .and_then(|c| c.profiles().ok())
            .unwrap_or_default()
    }

    fn has_profile(&self, name: &str) -> bool {
        self.profiles().iter().any(|p| p.name == name)
    }

    pub fn selected_profile(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    pub fn select_profile(&mut self, name: &str) -> Result<(), EditError> {
        if !self.has_profile(name) {
            return Err(ModelError::NoSuchProfile(name.to_string()).into());
        }
        self.profile = Some(name.to_string());
        self.history.close_group();
        Ok(())
    }

    pub fn selected_key(&self) -> Option<KeyId> {
        self.key
    }

    pub fn select_key(&mut self, key: KeyId) {
        self.key = Some(key);
        self.history.close_group();
    }

    // ---- reading ----

    fn current(&self) -> Result<(&Card, &str), EditError> {
        let card = self.card.as_ref().ok_or(EditError::NothingLoaded)?;
        let profile = self.profile.as_deref().ok_or(EditError::NoProfile)?;
        Ok((card, profile))
    }

    pub fn config(&self) -> Result<dp_model::ProfileConfig, EditError> {
        let (card, profile) = self.current()?;
        Ok(card.config(profile)?)
    }

    pub fn script(&self, key: KeyId, kind: ScriptKind) -> Result<String, EditError> {
        let (card, profile) = self.current()?;
        Ok(card.script(profile, key, kind)?.unwrap_or_default())
    }

    pub fn diagnostic(&self, key: KeyId, kind: ScriptKind) -> Option<&Diagnostic> {
        let profile = self.profile.as_ref()?;
        self.diagnostics.get(&(profile.clone(), key, kind))
    }

    /// Every script that does not compile or breaks a 2020 limit.
    pub fn problems(&self) -> Vec<(String, KeyId, ScriptKind, String)> {
        self.diagnostics
            .iter()
            .filter(|(_, d)| !d.is_ok())
            .map(|((p, k, kind), d)| (p.clone(), *k, *kind, d.summary()))
            .collect()
    }

    // ---- editing ----

    fn edit_config(
        &mut self,
        f: impl FnOnce(&mut dp_model::ProfileConfig) -> Result<(), ModelError>,
    ) -> Result<(), EditError> {
        let profile = self.profile.clone().ok_or(EditError::NoProfile)?;
        let card = self.card.as_mut().ok_or(EditError::NothingLoaded)?;
        card.edit_config(&profile, f)?;
        Ok(())
    }

    /// Sets the key name, keeping the first 7 characters (what the OLED shows).
    /// An empty name removes it.
    pub fn set_key_name(&mut self, key: KeyId, name: &str) -> Result<(), EditError> {
        if name.contains(['\n', '\r']) {
            return Err(EditError::NameHasLineBreak);
        }
        if !name.chars().all(|c| c.is_ascii() && !c.is_ascii_control()) {
            return Err(EditError::NameNotAscii);
        }
        let trimmed: String = name.trim().chars().take(OLED_NAME_CHARS).collect();
        let trimmed = trimmed.trim_end().to_string();
        let value = (!trimmed.is_empty()).then_some(trimmed);
        let group = self.profile.clone().map(|p| Group::KeyName(p, key));
        self.record(Self::key_label(key, "name"), group, |w| {
            w.edit_config(|c| c.set_key_name(key, value.as_deref()))
        })
    }

    pub fn set_key_color(&mut self, key: KeyId, color: Option<Rgb>) -> Result<(), EditError> {
        self.record(Self::key_label(key, "colour"), None, |w| {
            w.edit_config(|c| {
                c.set_key_color(key, color);
                Ok(())
            })
        })
    }

    /// Changes a key flag and returns the jobs to recompile that key, since
    /// the flags become part of its bytecode.
    pub fn set_allow_abort(&mut self, key: KeyId, on: bool) -> Result<Vec<Job>, EditError> {
        self.record(Self::key_label(key, "stop option"), None, |w| {
            w.edit_config(|c| {
                c.set_allow_abort(key, on);
                Ok(())
            })?;
            w.key_jobs(key)
        })
    }

    pub fn set_dont_repeat(&mut self, key: KeyId, on: bool) -> Result<Vec<Job>, EditError> {
        self.record(Self::key_label(key, "repeat option"), None, |w| {
            w.edit_config(|c| {
                c.set_dont_repeat(key, on);
                Ok(())
            })?;
            w.key_jobs(key)
        })
    }

    pub fn set_bg_color(&mut self, color: Rgb) -> Result<(), EditError> {
        self.record("profile colour", None, |w| {
            w.edit_config(|c| {
                c.set_bg_color(color);
                Ok(())
            })
        })
    }

    pub fn set_keydown_color(&mut self, color: Option<Rgb>) -> Result<(), EditError> {
        self.record("key-down colour", None, |w| {
            w.edit_config(|c| {
                c.set_keydown_color(color);
                Ok(())
            })
        })
    }

    pub fn set_dim_unused(&mut self, dim: bool) -> Result<(), EditError> {
        self.record("dim unused keys", None, |w| {
            w.edit_config(|c| {
                c.set_dim_unused(dim);
                Ok(())
            })
        })
    }

    /// Removes the key's scripts, bytecode and settings.
    pub fn clear_key(&mut self, key: KeyId) -> Result<(), EditError> {
        self.record(format!("clear key {}", key.get()), None, |w| {
            let profile = w.profile.clone().ok_or(EditError::NoProfile)?;
            let card = w.card.as_mut().ok_or(EditError::NothingLoaded)?;
            card.clear_key(&profile, key)?;
            for kind in [ScriptKind::Press, ScriptKind::Release] {
                w.diagnostics.remove(&(profile.clone(), key, kind));
            }
            Ok(())
        })
    }

    /// Stores the script text and returns the compile job for it. The stored
    /// diagnostic stays until [`Workspace::finish_compile`] replaces it.
    pub fn set_script(
        &mut self,
        key: KeyId,
        kind: ScriptKind,
        text: &str,
    ) -> Result<Option<Job>, EditError> {
        let profile = self.profile.clone().ok_or(EditError::NoProfile)?;
        let label = Self::key_label(
            key,
            match kind {
                ScriptKind::Press => "script",
                ScriptKind::Release => "release script",
            },
        );
        let group = Group::Script(profile.clone(), key, kind);
        self.record(label, Some(group), |w| {
            let card = w.card.as_mut().ok_or(EditError::NothingLoaded)?;
            let before = card.script(&profile, key, kind)?.unwrap_or_default();
            if before == text {
                return Ok(None);
            }
            card.set_script(&profile, key, kind, text)?;
            if kind == ScriptKind::Release && text.is_empty() {
                w.diagnostics.remove(&(profile, key, kind));
                return Ok(None);
            }
            w.generation += 1;
            Ok(w.job(&profile, key, kind))
        })
    }

    fn job(&self, profile: &str, key: KeyId, kind: ScriptKind) -> Option<Job> {
        let card = self.card.as_ref()?;
        let cfg = card.config(profile).ok()?;
        let source = card.script(profile, key, kind).ok().flatten()?;
        Some(Job {
            id: (profile.to_string(), key, kind),
            source,
            flags: KeyFlags {
                allow_abort: cfg.allow_abort(key),
                dont_repeat: cfg.dont_repeat(key),
            },
            user_header: card.user_header().ok().flatten(),
            generation: self.generation,
        })
    }

    fn key_jobs(&mut self, key: KeyId) -> Result<Vec<Job>, EditError> {
        let profile = self.profile.clone().ok_or(EditError::NoProfile)?;
        self.generation += 1;
        Ok([ScriptKind::Press, ScriptKind::Release]
            .into_iter()
            .filter_map(|kind| self.job(&profile, key, kind))
            .collect())
    }

    /// Stores a background compile result unless the script changed since the
    /// job was made (a newer job is on its way).
    pub fn finish_compile(&mut self, job: &Job, diagnostic: Diagnostic) -> bool {
        let (profile, key, kind) = &job.id;
        let current = self
            .card
            .as_ref()
            .and_then(|c| c.script(profile, *key, *kind).ok().flatten());
        if current.as_deref() != Some(job.source.as_str()) || job.generation > self.generation {
            return false;
        }
        self.diagnostics.insert(job.id.clone(), diagnostic);
        true
    }

    /// Compiles a job now and stores it. For tests and the CLI.
    pub fn compile_now(&mut self, job: Option<Job>) {
        if let Some(job) = job {
            let d = job.run();
            self.finish_compile(&job, d);
        }
    }

    // ---- profiles (DPS-085) ----

    fn profile_name(name: &str) -> Result<ProfileName, EditError> {
        if !name.chars().all(|c| c.is_ascii_graphic() || c == ' ') {
            return Err(EditError::BadProfileName);
        }
        ProfileName::new(name).map_err(|_| EditError::BadProfileName)
    }

    fn loaded_count(&self) -> usize {
        self.profiles()
            .iter()
            .filter(|p| p.loaded_by_firmware)
            .count()
    }

    pub fn add_profile(&mut self, name: &str) -> Result<(), EditError> {
        let n = Self::profile_name(name)?;
        if self.loaded_count() >= MAX_PROFILES {
            return Err(EditError::TooManyProfiles);
        }
        self.record(format!("new profile {n}"), None, |w| {
            let card = w.card.as_mut().ok_or(EditError::NothingLoaded)?;
            card.add_profile(&n)?;
            w.profile = Some(n.to_string());
            w.key = KeyId::new(1).ok();
            Ok(())
        })
    }

    pub fn duplicate_profile(&mut self, from: &str, to: &str) -> Result<(), EditError> {
        let n = Self::profile_name(to)?;
        if self.loaded_count() >= MAX_PROFILES {
            return Err(EditError::TooManyProfiles);
        }
        self.record(format!("duplicate {from}"), None, |w| {
            let card = w.card.as_mut().ok_or(EditError::NothingLoaded)?;
            card.duplicate_profile(from, &n)?;
            w.copy_diagnostics(from, n.as_str());
            w.profile = Some(n.to_string());
            Ok(())
        })
    }

    pub fn rename_profile(&mut self, from: &str, to: &str) -> Result<(), EditError> {
        let n = Self::profile_name(to)?;
        self.record(format!("rename {from}"), None, |w| {
            let card = w.card.as_mut().ok_or(EditError::NothingLoaded)?;
            card.rename_profile(from, &n)?;
            w.copy_diagnostics(from, n.as_str());
            w.diagnostics.retain(|(p, _, _), _| p != from);
            if w.profile.as_deref() == Some(from) {
                w.profile = Some(n.to_string());
            }
            Ok(())
        })
    }

    fn copy_diagnostics(&mut self, from: &str, to: &str) {
        let copies: Vec<_> = self
            .diagnostics
            .iter()
            .filter(|((p, _, _), _)| p == from)
            .map(|((_, k, kind), d)| ((to.to_string(), *k, *kind), d.clone()))
            .collect();
        self.diagnostics.extend(copies);
    }

    /// Deletes a profile; selection moves to the profile after it, or the one
    /// before when it was last.
    pub fn delete_profile(&mut self, name: &str) -> Result<(), EditError> {
        let order: Vec<String> = self.profiles().into_iter().map(|p| p.name).collect();
        let idx = order.iter().position(|p| p == name);
        self.record(format!("delete {name}"), None, |w| {
            let card = w.card.as_mut().ok_or(EditError::NothingLoaded)?;
            card.delete_profile(name)?;
            w.diagnostics.retain(|(p, _, _), _| p != name);
            if w.profile.as_deref() == Some(name) {
                let rest: Vec<String> = order.into_iter().filter(|p| p != name).collect();
                w.profile = idx
                    .and_then(|i| rest.get(i).or_else(|| rest.last()))
                    .cloned();
            }
            Ok(())
        })
    }

    /// Moves a profile `by` places (negative is up). Clamped at the ends.
    pub fn move_profile(&mut self, name: &str, by: i32) -> Result<(), EditError> {
        let mut order: Vec<String> = self.profiles().into_iter().map(|p| p.name).collect();
        let Some(i) = order.iter().position(|p| p == name) else {
            return Err(ModelError::NoSuchProfile(name.to_string()).into());
        };
        let last = order.len().saturating_sub(1);
        let j = (i as i64 + i64::from(by)).clamp(0, last as i64) as usize;
        if i == j {
            return Ok(());
        }
        let item = order.remove(i);
        order.insert(j, item);
        let names = order
            .iter()
            .map(ProfileName::new)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| EditError::Model(e.into()))?;
        self.record("profile order", None, |w| {
            let card = w.card.as_mut().ok_or(EditError::NothingLoaded)?;
            card.reorder_profiles(&names)?;
            Ok(())
        })
    }

    // ---- keymaps (DPS-089) ----

    pub fn add_keymap(&mut self, file_name: &str, text: &str) -> Result<(), EditError> {
        dp_model::Keymap::parse(file_name, text)?;
        self.record(format!("add keymap {file_name}"), None, |w| {
            let card = w.card.as_mut().ok_or(EditError::NothingLoaded)?;
            card.set_file(
                &format!("{}/{file_name}", dp_model::KEYMAPS_DIR),
                text.as_bytes().to_vec(),
            );
            Ok(())
        })
    }

    // ---- saving (DPS-087) ----

    /// Compiles every script of the edited card and plans the save against
    /// the card as read.
    pub fn prepare_save(&self) -> Result<PreparedSave, Vec<CompileProblem>> {
        let (Some(base), Some(card)) = (&self.base, &self.card) else {
            return Err(Vec::new());
        };
        let mut target = card.clone();
        dp_sync::compile_card(&mut target)?;
        let plan = dp_sync::plan(base, &target);
        Ok(PreparedSave { target, plan })
    }

    /// After a successful save, the device now holds `saved`: it becomes the
    /// card as read, with no edits left.
    pub fn after_save(&mut self, saved: Card, source: Source) {
        let profile = self.profile.clone();
        let key = self.key;
        self.load(saved, source);
        if profile.as_ref().is_some_and(|p| self.has_profile(p)) {
            self.profile = profile;
        }
        self.key = key.or(self.key);
    }
}

#[cfg(test)]
mod tests;
