//! The main window's state and actions (DPS-080, DPS-081, DPS-087).
//! Rendering is in `panels`; all editing logic is in `dp-workspace`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dp_device::{ConnectionState, DeviceHandle, Timing};
use dp_model::{Card, KeyId, Rgb, ScriptKind};
use dp_sync::{
    Backup, BackupStore, DumpProgress, Journal, Op, ReadCard, SaveOutcome, SaveProgress, SyncError,
};
use dp_workspace::{Job, PreparedSave, Source, Workspace};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::highlighter::{Diagnostic as EditorDiagnostic, DiagnosticSeverity};
use gpui_kit::component::input::{EditorState, InputEvent, InputState, Position};
use gpui_kit::component::notification::Notification;
use gpui_kit::*;

use crate::status::{Status, status};

/// Which screen fills the main area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Editor,
    Backups,
    Device,
    Help,
}

pub struct Studio {
    pub ws: Workspace,
    pub handle: DeviceHandle,
    pub store: BackupStore,
    pub conn: ConnectionState,
    /// What a running read or save is doing; `None` when idle.
    pub busy: Option<String>,
    progress: Arc<Mutex<Option<String>>>,
    pub screen: Screen,
    pub tab: ScriptKind,
    /// An interrupted save found for the connected device.
    pub unfinished: Option<(Backup, Journal)>,
    /// Input Monitoring was denied (checked at start and on Retry, DPS-100).
    pub permission_denied: bool,
    /// Backups of the device shown on the Backups screen.
    pub backups: Vec<Backup>,
    pub name_input: Entity<InputState>,
    pub key_color_input: Entity<InputState>,
    pub bg_input: Entity<InputState>,
    pub keydown_input: Entity<InputState>,
    pub help_input: Entity<InputState>,
    pub editor: Entity<EditorState>,
    /// Set while inputs are filled from the workspace, so their change events
    /// are not taken as edits.
    syncing: bool,
    compile_task: Task<()>,
    _poll: Task<()>,
    _subscriptions: Vec<Subscription>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn parse_color(text: &str) -> Option<Rgb> {
    let t = text.trim();
    if let Some(hex) = t.strip_prefix('#') {
        if hex.len() != 6 {
            return None;
        }
        let v = u32::from_str_radix(hex, 16).ok()?;
        return Some(Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8));
    }
    let parts: Vec<u8> = t
        .split([' ', ','])
        .filter(|s| !s.is_empty())
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    match parts.as_slice() {
        [r, g, b] => Some(Rgb(*r, *g, *b)),
        _ => None,
    }
}

pub fn color_text(c: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", c.0, c.1, c.2)
}

fn describe_dump(p: &DumpProgress) -> String {
    match p {
        DumpProgress::Walking => "Listing files on the SD card…".into(),
        DumpProgress::Have { path, .. } => format!("Read {path}"),
        DumpProgress::Fetching { path, index, total } => {
            format!("Reading {path} ({} of {total})", index + 1)
        }
    }
}

fn describe_save(p: &SaveProgress) -> String {
    match p {
        SaveProgress::Dumping(d) => format!("Checking the card: {}", describe_dump(d)),
        SaveProgress::BackedUp { .. } => "Backup taken".into(),
        SaveProgress::Planned { ops, .. } => format!("{ops} changes to write"),
        SaveProgress::Applying { index, total, op } => {
            format!("Writing {} ({} of {total})", op.path(), index + 1)
        }
        SaveProgress::Resetting => "Restarting the duckyPad…".into(),
        SaveProgress::Verifying => "Checking the saved card…".into(),
    }
}

pub fn describe_op(op: &Op) -> (String, &'static str) {
    match op {
        Op::Write { .. } => (op.path().to_string(), "write"),
        Op::Delete { .. } => (op.path().to_string(), "delete"),
        Op::MkDir { .. } => (op.path().to_string(), "new folder"),
        Op::RmDir { .. } => (op.path().to_string(), "delete folder"),
    }
}

fn source_of(r: &ReadCard) -> Source {
    Source::Device {
        serial: r.serial.clone(),
        firmware: r.firmware.clone(),
        read_only: r.read_only,
        backup: r.backup.clone(),
    }
}

impl Studio {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = BackupStore::default_root()
            .map(BackupStore::new)
            .unwrap_or_else(|| BackupStore::new(std::env::temp_dir().join("duckyPad Studio")));
        let handle = DeviceHandle::spawn(connector(), Timing::default());
        Self::with_device(handle, store, window, cx)
    }

    /// Builds the window state over a given device and backup store (tests
    /// pass a fake device and a temporary store).
    pub fn with_device(
        handle: DeviceHandle,
        store: BackupStore,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("Key name"));
        let key_color_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Profile colour"));
        let bg_input = cx.new(|cx| InputState::new(window, cx).placeholder("#5416B4"));
        let keydown_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Inverse of background"));
        let help_input = cx.new(|cx| InputState::new(window, cx).placeholder("Search help"));
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .line_number(true)
                .soft_wrap(false)
                .placeholder("No script. Type duckyScript here, for example STRING hello")
        });

        let subs = vec![
            cx.subscribe_in(&name_input, window, Self::on_name),
            cx.subscribe_in(&key_color_input, window, Self::on_key_color),
            cx.subscribe_in(&bg_input, window, Self::on_bg),
            cx.subscribe_in(&keydown_input, window, Self::on_keydown),
            cx.subscribe(&help_input, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe_in(&editor, window, Self::on_script),
        ];

        let poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let alive = this.update(cx, |s, cx| s.poll(cx)).is_ok();
                if !alive {
                    break;
                }
            }
        });

        let conn = handle.state();
        let mut s = Studio {
            ws: Workspace::new(),
            handle,
            store,
            conn,
            busy: None,
            progress: Arc::new(Mutex::new(None)),
            screen: Screen::Editor,
            tab: ScriptKind::Press,
            unfinished: None,
            permission_denied: dp_macos::input_monitoring() == dp_macos::Access::Denied,
            backups: Vec::new(),
            name_input,
            key_color_input,
            bg_input,
            keydown_input,
            help_input,
            editor,
            syncing: false,
            compile_task: Task::ready(()),
            _poll: poll,
            _subscriptions: subs,
        };
        s.sync_inputs(window, cx);
        s
    }

    pub fn status(&self) -> Status {
        status(&self.conn)
    }

    /// Asks the device thread to connect now (after granting permission).
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        // Shows the system prompt if it was never answered; otherwise checks.
        if dp_macos::input_monitoring() != dp_macos::Access::Granted {
            dp_macos::request_input_monitoring();
        }
        self.permission_denied = dp_macos::input_monitoring() == dp_macos::Access::Denied;
        cx.notify();
        let handle = self.handle.clone();
        cx.background_spawn(async move {
            let _ = handle.run(|_| Ok(()));
        })
        .detach();
    }

    fn poll(&mut self, cx: &mut Context<Self>) {
        let state = self.handle.state();
        let mut changed = state != self.conn;
        self.conn = state;
        if self.busy.is_some()
            && let Some(p) = lock(&self.progress).take()
        {
            self.busy = Some(p);
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    fn notify_error(window: &mut Window, cx: &mut App, msg: impl Into<SharedString>) {
        window.push_notification(Notification::error(msg), cx);
    }

    // ---- inputs <-> workspace ----

    /// Fills the inputs from the workspace after the selection or card changes.
    pub fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.syncing = true;
        let key = self.ws.selected_key();
        let view = key.and_then(|k| self.ws.key_view(k).ok());
        let cfg = self.ws.config().ok();
        let name = view
            .as_ref()
            .and_then(|v| v.name.clone())
            .unwrap_or_default();
        let key_color = key
            .and_then(|k| cfg.as_ref().and_then(|c| c.key_color(k)))
            .map(color_text)
            .unwrap_or_default();
        let bg = cfg
            .as_ref()
            .and_then(|c| c.bg_color())
            .map(color_text)
            .unwrap_or_default();
        let keydown = cfg
            .as_ref()
            .and_then(|c| c.keydown_color())
            .map(color_text)
            .unwrap_or_default();
        let script = key
            .and_then(|k| self.ws.script(k, self.tab).ok())
            .unwrap_or_default();
        self.name_input
            .update(cx, |s, cx| s.set_value(name, window, cx));
        self.key_color_input
            .update(cx, |s, cx| s.set_value(key_color, window, cx));
        self.bg_input
            .update(cx, |s, cx| s.set_value(bg, window, cx));
        self.keydown_input
            .update(cx, |s, cx| s.set_value(keydown, window, cx));
        self.editor
            .update(cx, |s, cx| s.set_value(script, window, cx));
        self.syncing = false;
        self.show_diagnostic(cx);
        cx.notify();
    }

    /// Underlines the compile error line in the editor (DPS-084).
    fn show_diagnostic(&mut self, cx: &mut Context<Self>) {
        let diag = self
            .ws
            .selected_key()
            .and_then(|k| self.ws.diagnostic(k, self.tab))
            .cloned();
        let text = self.editor.read(cx).value().to_string();
        self.editor.update(cx, |s, cx| {
            let rope = s.text().clone();
            if let Some(set) = s.diagnostics_mut() {
                set.reset(&rope);
                if let Some(d) = &diag {
                    let mut marks: Vec<(usize, String, DiagnosticSeverity)> = d
                        .lints
                        .iter()
                        .filter(|l| l.line > 0)
                        .map(|l| {
                            let sev = match l.level {
                                dp_script::LintLevel::Error => DiagnosticSeverity::Error,
                                dp_script::LintLevel::Warning => DiagnosticSeverity::Warning,
                                dp_script::LintLevel::Hint => DiagnosticSeverity::Hint,
                            };
                            (l.line, l.message.clone(), sev)
                        })
                        .collect();
                    if let Some((line, msg)) = &d.error
                        && let Ok(line) = usize::try_from(*line)
                        && line > 0
                    {
                        marks.push((line, msg.clone(), DiagnosticSeverity::Error));
                    }
                    for (line, msg, sev) in marks {
                        let width = text
                            .lines()
                            .nth(line - 1)
                            .map_or(1, |l| l.chars().count().max(1));
                        let row = u32::try_from(line - 1).unwrap_or(u32::MAX);
                        let col = u32::try_from(width).unwrap_or(u32::MAX);
                        set.push(
                            EditorDiagnostic::new(
                                Position::new(row, 0)..Position::new(row, col),
                                msg,
                            )
                            .with_severity(sev),
                        );
                    }
                }
            }
            cx.notify();
        });
    }

    fn on_name(
        &mut self,
        input: &Entity<InputState>,
        e: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.syncing || !matches!(e, InputEvent::Change) {
            return;
        }
        let Some(key) = self.ws.selected_key() else {
            return;
        };
        let value = input.read(cx).value().to_string();
        match self.ws.set_key_name(key, &value) {
            Ok(()) => {
                if value.chars().count() > dp_workspace::OLED_NAME_CHARS {
                    let cut: String = value.chars().take(dp_workspace::OLED_NAME_CHARS).collect();
                    self.syncing = true;
                    input.update(cx, |s, cx| s.set_value(cut, window, cx));
                    self.syncing = false;
                }
            }
            Err(err) => Self::notify_error(window, cx, err.to_string()),
        }
        cx.notify();
    }

    fn color_from(input: &Entity<InputState>, cx: &App) -> Result<Option<Rgb>, ()> {
        let text = input.read(cx).value().to_string();
        if text.trim().is_empty() {
            return Ok(None);
        }
        parse_color(&text).map(Some).ok_or(())
    }

    fn on_key_color(
        &mut self,
        input: &Entity<InputState>,
        e: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.syncing || !matches!(e, InputEvent::Change) {
            return;
        }
        if let (Some(key), Ok(c)) = (self.ws.selected_key(), Self::color_from(input, cx))
            && self.ws.set_key_color(key, c).is_ok()
        {
            cx.notify();
        }
    }

    fn on_bg(
        &mut self,
        input: &Entity<InputState>,
        e: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.syncing || !matches!(e, InputEvent::Change) {
            return;
        }
        if let Ok(Some(c)) = Self::color_from(input, cx)
            && self.ws.set_bg_color(c).is_ok()
        {
            cx.notify();
        }
    }

    fn on_keydown(
        &mut self,
        input: &Entity<InputState>,
        e: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.syncing || !matches!(e, InputEvent::Change) {
            return;
        }
        if let Ok(c) = Self::color_from(input, cx)
            && self.ws.set_keydown_color(c).is_ok()
        {
            cx.notify();
        }
    }

    fn on_script(
        &mut self,
        editor: &Entity<EditorState>,
        e: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.syncing || !matches!(e, InputEvent::Change) {
            return;
        }
        let Some(key) = self.ws.selected_key() else {
            return;
        };
        let text = editor.read(cx).value().to_string();
        match self.ws.set_script(key, self.tab, &text) {
            Ok(Some(job)) => self.schedule_compile(vec![job], cx),
            Ok(None) => self.show_diagnostic(cx),
            Err(err) => Self::notify_error(window, cx, err.to_string()),
        }
        cx.notify();
    }

    /// Compiles 300 ms after the last edit, off the UI thread (DPS-084).
    pub fn schedule_compile(&mut self, jobs: Vec<Job>, cx: &mut Context<Self>) {
        self.compile_task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let results = cx
                .background_spawn(async move {
                    jobs.into_iter()
                        .map(|j| {
                            let d = j.run();
                            (j, d)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |s, cx| {
                for (job, d) in &results {
                    s.ws.finish_compile(job, d.clone());
                }
                s.show_diagnostic(cx);
                cx.notify();
            })
            .ok();
        });
    }

    // ---- selection ----

    pub fn select_key(&mut self, key: KeyId, window: &mut Window, cx: &mut Context<Self>) {
        self.ws.select_key(key);
        self.screen = Screen::Editor;
        self.sync_inputs(window, cx);
    }

    pub fn select_profile(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.ws.select_profile(name) {
            Self::notify_error(window, cx, e.to_string());
        }
        self.screen = Screen::Editor;
        self.sync_inputs(window, cx);
    }

    pub fn select_tab(&mut self, tab: ScriptKind, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        self.sync_inputs(window, cx);
    }

    pub fn show(&mut self, screen: Screen, cx: &mut Context<Self>) {
        self.screen = screen;
        if screen == Screen::Backups {
            self.refresh_backups();
        }
        cx.notify();
    }

    pub fn device_serial(&self) -> Option<String> {
        match (&self.conn, self.ws.source()) {
            (_, Some(Source::Device { serial, .. })) => Some(serial.clone()),
            (ConnectionState::Ready { info, .. }, _) => Some(info.serial()),
            _ => None,
        }
    }

    pub fn refresh_backups(&mut self) {
        self.backups = self
            .device_serial()
            .and_then(|s| self.store.list(&s).ok())
            .unwrap_or_default();
    }

    // ---- reading ----

    /// Read from duckyPad. Asks first when it would replace edits.
    pub fn read_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() || !self.status().can_use {
            return;
        }
        if self.ws.is_edited() {
            let this = cx.entity().downgrade();
            window.open_alert_dialog(cx, move |alert, _, _| {
                let this = this.clone();
                alert
                    .confirm()
                    .title("Replace your edits?")
                    .description(
                        "Reading the duckyPad replaces the edits you have not saved. They cannot be recovered.",
                    )
                    .ok_text("Read and replace")
                    .on_ok(move |_, window, cx| {
                        this.update(cx, |s, cx| s.start_read(window, cx)).ok();
                        true
                    })
            });
            return;
        }
        self.start_read(window, cx);
    }

    fn start_read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = Some("Reading the duckyPad. Its keys pause until it restarts.".into());
        cx.notify();
        let handle = self.handle.clone();
        let store = self.store.clone();
        let progress = self.progress.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let r = dp_sync::read_card(&handle, &store, "read", move |p| {
                        *lock(&progress) = Some(describe_dump(&p));
                    })?;
                    let unfinished = store.unfinished_save(&r.serial).ok().flatten();
                    let loaded = Workspace::prepare(r.card.clone(), source_of(&r));
                    Ok::<_, SyncError>((loaded, unfinished))
                })
                .await;
            this.update_in(cx, |s, window, cx| {
                s.busy = None;
                match result {
                    Ok((loaded, unfinished)) => {
                        s.ws.install(loaded);
                        s.unfinished = unfinished;
                        s.screen = Screen::Editor;
                        s.sync_inputs(window, cx);
                    }
                    Err(e) => {
                        Self::notify_error(window, cx, format!("Could not read the duckyPad: {e}"))
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Open folder: a copy of an SD card on disk.
    pub fn open_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open SD card copy".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(dir) = paths.into_iter().next() else {
                return;
            };
            let d2 = dir.clone();
            let result = cx
                .background_spawn(async move {
                    Card::from_dir(&d2).map(|c| Workspace::prepare(c, Source::Folder(d2.clone())))
                })
                .await;
            this.update_in(cx, |s, window, cx| {
                match result {
                    Ok(loaded) if loaded.has_profiles() => {
                        s.ws.install(loaded);
                        s.screen = Screen::Editor;
                        s.sync_inputs(window, cx);
                    }
                    Ok(_) => Self::notify_error(
                        window,
                        cx,
                        format!("{} has no profile_info.txt", dir.display()),
                    ),
                    Err(e) => Self::notify_error(window, cx, e.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn revert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let this = this.clone();
            alert
                .confirm()
                .title("Revert all edits?")
                .description("This puts every key and profile back as it was read.")
                .ok_text("Revert")
                .on_ok(move |_, window, cx| {
                    this.update(cx, |s, cx| {
                        s.ws.revert();
                        s.sync_inputs(window, cx);
                    })
                    .ok();
                    true
                })
        });
    }

    // ---- saving (DPS-087) ----

    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        if !self.status().can_write {
            Self::notify_error(
                window,
                cx,
                "Connect a duckyPad with supported firmware (3.0.0 to 3.10.0) to save.",
            );
            return;
        }
        match self.ws.prepare_save() {
            Err(problems) if problems.is_empty() => {}
            Err(problems) => {
                let lines: Vec<String> = problems.iter().map(ToString::to_string).collect();
                window.open_alert_dialog(cx, move |alert, _, _| {
                    alert
                        .title("Fix these scripts before saving")
                        .description(lines.join("\n"))
                });
            }
            Ok(p) if p.plan.is_empty() => {
                window.push_notification(
                    Notification::info("Nothing to save: the card already matches."),
                    cx,
                );
            }
            Ok(p) => crate::panels::save::open_review(self, p, window, cx),
        }
    }

    /// Runs the reviewed save. It only writes if the plan made after
    /// re-reading the device equals `prepared.plan`.
    pub fn run_save(
        &mut self,
        prepared: PreparedSave,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.busy = Some("Saving. The duckyPad's keys pause until it restarts.".into());
        cx.notify();
        let handle = self.handle.clone();
        let store = self.store.clone();
        let progress = self.progress.clone();
        // Taken now: after a failure the device may be gone.
        let serial = self.device_serial();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let reviewed = prepared.plan;
                    let p2 = progress.clone();
                    let outcome = dp_sync::save(
                        &handle,
                        &store,
                        &prepared.target,
                        &mut |fresh| *fresh == reviewed,
                        &mut |p| *lock(&p2) = Some(describe_save(&p)),
                    );
                    let unfinished = |store: &BackupStore| {
                        serial
                            .as_deref()
                            .and_then(|s| store.unfinished_save(s).ok().flatten())
                    };
                    let outcome = match outcome {
                        Ok(o) => o,
                        Err(e) => return Err((e, unfinished(&store))),
                    };
                    match dp_sync::read_card(&handle, &store, "read", move |p| {
                        *lock(&progress) = Some(describe_dump(&p));
                    }) {
                        Ok(r) => Ok((outcome, r)),
                        Err(e) => Err((e, unfinished(&store))),
                    }
                })
                .await;
            this.update_in(cx, |s, window, cx| {
                s.busy = None;
                s.finish_save(result, window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn finish_save(
        &mut self,
        result: Result<(SaveOutcome, ReadCard), SyncErrorOrResume>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok((SaveOutcome::Saved { ops, backup }, r)) => {
                self.ws.after_save(r.card.clone(), source_of(&r));
                self.unfinished = None;
                self.sync_inputs(window, cx);
                window.push_notification(
                    Notification::success(format!(
                        "Saved {ops} changes. Backup from before the save: {}",
                        backup.display()
                    )),
                    cx,
                );
            }
            Ok((SaveOutcome::NothingToDo { .. }, r)) => {
                self.ws.after_save(r.card.clone(), source_of(&r));
                self.sync_inputs(window, cx);
                window.push_notification(
                    Notification::info("The duckyPad already matched. Nothing was written."),
                    cx,
                );
            }
            Ok((SaveOutcome::Cancelled { .. }, r)) => {
                self.ws.rebase(r.card.clone(), source_of(&r));
                window.open_alert_dialog(cx, |alert, _, _| {
                    alert
                        .title("The duckyPad changed since it was read")
                        .description(
                            "Nothing was written. Your edits are kept. Choose Save again to review what they change on the card as it is now.",
                        )
                });
            }
            Err((e, unfinished)) => {
                let resumable = unfinished.is_some();
                self.unfinished = unfinished;
                let msg = format!("{e}");
                window.open_alert_dialog(cx, move |alert, _, _| {
                    alert.title("The save did not finish").description(if resumable {
                        format!("{msg}\n\nPlug the duckyPad back in and choose Resume save. The app finishes the save from where it stopped. A full backup was taken before writing.")
                    } else {
                        format!("{msg}\n\nNothing was changed on the card, or the backup holds the card as it was before.")
                    })
                });
            }
        }
    }

    /// Finishes an interrupted save from its journal (DPS-066).
    pub fn resume(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((backup, journal)) = self.unfinished.clone() else {
            return;
        };
        if self.busy.is_some() || !self.status().can_write {
            Self::notify_error(window, cx, "Connect the duckyPad to resume the save.");
            return;
        }
        self.busy = Some("Resuming the save…".into());
        cx.notify();
        let handle = self.handle.clone();
        let store = self.store.clone();
        let progress = self.progress.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let p2 = progress.clone();
                    let out = dp_sync::resume(&handle, &backup, journal, &mut |p| {
                        *lock(&p2) = Some(describe_save(&p));
                    })
                    .map_err(|e| (e, None))?;
                    let r = dp_sync::read_card(&handle, &store, "read", move |p| {
                        *lock(&progress) = Some(describe_dump(&p));
                    })
                    .map_err(|e| (e, None))?;
                    Ok::<_, SyncErrorOrResume>((out, r))
                })
                .await;
            this.update_in(cx, |s, window, cx| {
                s.busy = None;
                s.finish_save(result, window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Restore: loads a backup as edits (DPS-088).
    pub fn restore(&mut self, backup: &Backup, window: &mut Window, cx: &mut Context<Self>) {
        match backup.card() {
            Ok(card) => {
                self.ws.load_as_edit(card);
                self.screen = Screen::Editor;
                self.sync_inputs(window, cx);
                window.push_notification(
                    Notification::info(
                        "Backup loaded as edits. Review and save to write it to the duckyPad.",
                    ),
                    cx,
                );
            }
            Err(e) => Self::notify_error(window, cx, e.to_string()),
        }
    }

    pub fn source_label(&self) -> Option<String> {
        self.ws.source().map(Source::label)
    }

    pub fn backup_dir(&self) -> PathBuf {
        self.store.root().to_path_buf()
    }
}

type SyncErrorOrResume = (SyncError, Option<(Backup, Journal)>);

/// The real USB connector, or the fake device with the upstream sample
/// profiles when `DPS_FAKE_DEVICE=1` in a build with the `fake-device`
/// feature (for UI work without touching the duckyPad).
fn connector() -> Box<dyn dp_device::Connector> {
    #[cfg(feature = "fake-device")]
    if std::env::var_os("DPS_FAKE_DEVICE").is_some() {
        return Box::new(dp_device::FakeConnector::new(fake::sample_device()));
    }
    Box::new(dp_device::HidConnector::new())
}

#[cfg(feature = "fake-device")]
mod fake {
    use dp_proto::fake::FakeDuckyPad;

    pub fn sample_device() -> FakeDuckyPad {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../vendor/upstream/duckyPad/sample_profiles");
        let card = dp_model::Card::from_dir(&root).unwrap_or_default();
        FakeDuckyPad::with_files(card.into_files())
    }
}
