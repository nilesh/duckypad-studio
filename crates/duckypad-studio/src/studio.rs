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

/// Popovers from the mockup (ProfileMenu, DevicePanel, the colour menus).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pop {
    Profiles,
    Device,
    /// Colour menus of the key settings (DPS-093).
    KeyColour,
    BgColour,
    KdColour,
    /// Undo, redo and revert all, next to Save (DPS-092).
    Undo,
    /// Auto-switch rule editor menus (DPS-113).
    RuleApp,
    RuleProfile,
    Fallback,
}

/// The import preview on the Auto-switch screen (DPS-114).
#[derive(Debug, Clone)]
pub struct AutoImport {
    pub path: std::path::PathBuf,
    pub result: Result<dp_autoswitch::import::Preview, String>,
}

/// The profile menu's inline modes (ProfileMenu.dc.html).
#[derive(Clone)]
pub enum MenuMode {
    List,
    Rename(Entity<InputState>),
    Delete,
}

/// What the system colour panel is choosing (DPS-101).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorTarget {
    Key(KeyId),
    Background,
    Keydown,
}

/// The save sheet (Save.dc.html): review, then progress.
#[derive(Clone)]
pub struct SaveSheet {
    pub prepared: PreparedSave,
    /// `None` while reviewing; the current step while saving.
    pub step: Option<usize>,
}

/// Steps shown while saving, in order.
pub const SAVE_STEPS: [&str; 5] = [
    "Read the card again and take a backup",
    "Write the changed files",
    "Reset the duckyPad and wait 5 seconds",
    "Reconnect and match the serial",
    "Read the card again and compare",
];

/// Which screen fills the main area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Editor,
    Device,
    Help,
    /// Auto-switch rules (DPS-113).
    AutoSwitch,
    /// Firmware version and updates (DPS-134).
    Firmware,
}

pub struct Studio {
    pub ws: Workspace,
    pub handle: DeviceHandle,
    pub store: BackupStore,
    pub conn: ConnectionState,
    /// What a running read or save is doing; `None` when idle.
    pub busy: Option<String>,
    progress: Arc<Mutex<Option<String>>>,
    /// Serial of the duckyPad last read on its own (DPS-081): once per
    /// connection, so a failed read is not retried until it reconnects.
    auto_read_for: Option<String>,
    /// Why the last read failed, shown under the Read button.
    pub read_error: Option<String>,
    /// How far a read has got, 0 to 1, when known.
    pub busy_fraction: Option<f32>,
    fraction: Arc<Mutex<Option<f32>>>,
    pub screen: Screen,
    pub tab: ScriptKind,
    /// An interrupted save found for the connected device.
    pub unfinished: Option<(Backup, Journal)>,
    /// Input Monitoring was denied (checked at start and on Retry, DPS-100).
    pub permission_denied: bool,
    poll_count: u32,
    /// Set once quitting is confirmed, so the close handler lets it through.
    quitting: bool,
    /// Backups of the device shown in the Backups window.
    pub backups: Vec<Backup>,
    /// Selected row of the Backups window and what it found for it.
    pub backup_pick: usize,
    pub backup_detail: Option<BackupDetail>,
    /// This window, for work started from the Save or Backups window.
    pub main_window: AnyWindowHandle,
    /// The Save window (a sheet on the main window) and the Backups window.
    save_window: Option<WindowHandle<gpui_kit::component::Root>>,
    /// The script editor window (DPS-094).
    script_window: Option<WindowHandle<gpui_kit::component::Root>>,
    backups_window: Option<WindowHandle<gpui_kit::component::Root>>,
    pub name_input: Entity<InputState>,
    pub key_color_input: Entity<InputState>,
    pub bg_input: Entity<InputState>,
    pub keydown_input: Entity<InputState>,
    pub help_input: Entity<InputState>,
    pub editor: Entity<EditorState>,
    pub popover: Option<Pop>,
    /// When a popover was last closed by a click outside it, so the click
    /// on its own toggle does not reopen it.
    popover_closed: Option<(Pop, std::time::Instant)>,
    pub menu_mode: MenuMode,
    pub color_target: Option<ColorTarget>,
    /// The Profile and duckyPad settings groups start collapsed (DPS-093).
    pub profile_group_open: bool,
    pub device_group_open: bool,
    pub sheet: Option<SaveSheet>,
    save_step: Arc<Mutex<Option<usize>>>,
    /// When the card as read was taken (local time, for the device panel).
    pub snapshot_at: Option<String>,
    /// The read last passed to the auto-switcher (by its time).
    autoswitch_key: Option<String>,
    /// Auto-switch screen state (DPS-113): selected rule, running apps for
    /// the app menu, import preview, and the two text fields.
    pub auto_sel: Option<dp_autoswitch::RuleId>,
    pub auto_running: Vec<dp_macos::frontmost::FrontApp>,
    pub auto_import: Option<AutoImport>,
    pub auto_name_input: Entity<InputState>,
    pub auto_target_input: Entity<InputState>,
    /// Set while inputs are filled from the workspace, so their change events
    /// are not taken as edits.
    syncing: bool,
    /// The Firmware screen and update flow (DPS-134).
    pub fw: crate::firmware::FirmwareUi,
    compile_task: Task<()>,
    _poll: Task<()>,
    _subscriptions: Vec<Subscription>,
}

/// Progress line and fraction shared with background work.
pub(crate) type ProgressLine = Arc<Mutex<Option<String>>>;
pub(crate) type ProgressFraction = Arc<Mutex<Option<f32>>>;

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

pub(crate) fn describe_dump(p: &DumpProgress) -> String {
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

/// Which of [`SAVE_STEPS`] a progress event belongs to.
fn save_step_of(p: &SaveProgress) -> usize {
    match p {
        SaveProgress::Dumping(_) | SaveProgress::BackedUp { .. } | SaveProgress::Planned { .. } => {
            0
        }
        SaveProgress::Applying { .. } => 1,
        SaveProgress::Resetting => 2,
        SaveProgress::Verifying => 4,
    }
}

/// Why a file is in the plan, for the save sheet's Why column.
pub fn why_op(op: &Op) -> String {
    let path = op.path();
    let file = path.rsplit('/').next().unwrap_or(path);
    match op {
        Op::MkDir { .. } => "New profile".into(),
        Op::RmDir { .. } => "Profile deleted".into(),
        Op::Delete { .. } if file == "state_dpp.sps" => "Clears profile state (automatic)".into(),
        Op::Delete { .. } => "Removed".into(),
        Op::Write { .. } => {
            if path == "/profile_info.txt" {
                "Profile list".into()
            } else if file == "config.txt" {
                "Key names, colours or options".into()
            } else if file.ends_with(".dsb") {
                "Recompiled bytecode".into()
            } else if file.ends_with(".txt") && path.starts_with("/profile_") {
                "Script edited".into()
            } else if path.starts_with("/keymaps/") {
                "Keyboard layout".into()
            } else {
                "Changed".into()
            }
        }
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
    /// The main window over the app's shared device handle (also used by
    /// the auto-switcher, which outlives the window).
    pub fn new(handle: DeviceHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = BackupStore::default_root()
            .map(BackupStore::new)
            .unwrap_or_else(|| BackupStore::new(std::env::temp_dir().join("duckyPad Studio")));
        Self::with_device(handle, store, window, cx)
    }

    /// Spawns the device thread for the app.
    pub fn spawn_device() -> DeviceHandle {
        DeviceHandle::spawn(connector(), Timing::default())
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
        let auto_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Part of the app's name"));
        let auto_target_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Profile name, exactly"));
        let keydown_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Inverse of background"));
        let help_input = cx.new(|cx| InputState::new(window, cx).placeholder("Search help"));
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("duckyscript")
                .line_number(true)
                .soft_wrap(false)
                .placeholder("No script yet. Type one to give this key an action.")
        });

        editor.update(cx, |e, cx| {
            e.set_highlighter_factory(crate::highlight::factory(), cx)
        });

        let mut subs = vec![
            cx.subscribe_in(&name_input, window, Self::on_name),
            cx.subscribe_in(&key_color_input, window, Self::on_key_color),
            cx.subscribe_in(&bg_input, window, Self::on_bg),
            cx.subscribe_in(&keydown_input, window, Self::on_keydown),
            cx.subscribe(&help_input, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe_in(&editor, window, Self::on_script),
            cx.subscribe_in(&auto_name_input, window, Self::on_auto_name),
            cx.subscribe_in(&auto_target_input, window, Self::on_auto_target),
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

        if let Some(auto) = cx
            .try_global::<crate::autoswitch::AutoSwitchGlobal>()
            .map(|g| g.0.clone())
        {
            subs.push(cx.observe(&auto, |_, _, cx| cx.notify()));
        }
        let conn = handle.state();
        let mut s = Studio {
            ws: Workspace::new(),
            handle,
            store,
            conn,
            busy: None,
            progress: Arc::new(Mutex::new(None)),
            busy_fraction: None,
            fraction: Arc::new(Mutex::new(None)),
            auto_read_for: None,
            read_error: None,
            screen: Screen::Editor,
            tab: ScriptKind::Press,
            unfinished: None,
            permission_denied: dp_macos::input_monitoring() == dp_macos::Access::Denied,
            poll_count: 0,
            quitting: false,
            backups: Vec::new(),
            backup_pick: 0,
            backup_detail: None,
            main_window: window.window_handle(),
            save_window: None,
            script_window: None,
            backups_window: None,
            name_input,
            key_color_input,
            bg_input,
            keydown_input,
            help_input,
            editor,
            popover: None,
            popover_closed: None,
            menu_mode: MenuMode::List,
            color_target: None,
            profile_group_open: false,
            device_group_open: false,
            sheet: None,
            save_step: Arc::new(Mutex::new(None)),
            snapshot_at: None,
            autoswitch_key: None,
            auto_sel: None,
            auto_running: Vec::new(),
            auto_import: None,
            auto_name_input,
            auto_target_input,
            syncing: false,
            fw: crate::firmware::FirmwareUi::new(Arc::new(crate::firmware::RealEnv)),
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
        // The permission can change in System Settings while the app runs.
        self.poll_count = self.poll_count.wrapping_add(1);
        if self.poll_count.is_multiple_of(8) {
            let denied = dp_macos::input_monitoring() == dp_macos::Access::Denied;
            if denied != self.permission_denied {
                self.permission_denied = denied;
                cx.notify();
            }
        }
        let state = self.handle.state();
        let mut changed = state != self.conn;
        self.conn = state;
        self.maybe_auto_read(cx);
        if self.busy.is_some()
            && let Some(p) = lock(&self.progress).take()
        {
            self.busy = Some(p);
            changed = true;
        }
        if self.busy.is_some()
            && let Some(f) = lock(&self.fraction).take()
        {
            self.busy_fraction = Some(f);
            changed = true;
        }
        if let Some(sheet) = &mut self.sheet
            && let Some(step) = *lock(&self.save_step)
            && sheet.step != Some(step)
        {
            sheet.step = Some(step);
            changed = true;
        }
        if let Some(target) = self.color_target {
            match dp_macos::color_panel::picked() {
                Some((r, g, b)) => changed |= self.apply_color(target, Rgb(r, g, b)),
                None => self.color_target = None,
            }
        }
        changed |= self.fw_poll(cx);
        self.feed_autoswitch(cx);
        if changed {
            cx.notify();
        }
    }

    /// Tells the auto-switcher whether a read or save is running and which
    /// profiles the last read found (DPS-112).
    fn feed_autoswitch(&mut self, cx: &mut Context<Self>) {
        let Some(auto) = cx
            .try_global::<crate::autoswitch::AutoSwitchGlobal>()
            .map(|g| g.0.clone())
        else {
            return;
        };
        // A firmware update holds the device from the first step to the last.
        let busy = self.busy.is_some() || self.fw.flow.is_running();
        let key = self.snapshot_at.clone();
        let profiles = if key != self.autoswitch_key {
            self.autoswitch_key = key;
            Some(
                self.ws
                    .base()
                    .and_then(|c| c.profiles().ok())
                    .map(|ps| {
                        ps.into_iter()
                            .map(|p| (p.number, p.name))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default(),
            )
        } else {
            None
        };
        auto.update(cx, |a, cx| {
            a.set_app_busy(busy);
            if let Some(p) = profiles {
                a.set_profiles(p, cx);
            }
        });
    }

    /// Reads a newly connected duckyPad when no card is loaded: at start,
    /// and when it is plugged in later. A failed read waits for the Read
    /// button or a reconnect.
    fn maybe_auto_read(&mut self, cx: &mut Context<Self>) {
        match &self.conn {
            ConnectionState::Disconnected | ConnectionState::Error(_) => {
                self.auto_read_for = None;
            }
            ConnectionState::Ready { info, .. } => {
                let serial = info.serial();
                if self.ws.is_loaded()
                    || self.busy.is_some()
                    || self.sheet.is_some()
                    || self.fw.flow.is_running()
                    || !self.status().can_use
                    || self.auto_read_for.as_deref() == Some(serial.as_str())
                {
                    return;
                }
                self.auto_read_for = Some(serial);
                let main = self.main_window;
                let this = cx.entity();
                cx.defer(move |cx| {
                    let _ = main.update(cx, |_, window, cx| {
                        this.update(cx, |s, cx| s.start_read(window, cx));
                    });
                });
            }
            ConnectionState::FileAccess { .. } | ConnectionState::Resetting => {}
        }
    }

    /// Applies a colour from a swatch or the colour panel. Returns true if
    /// it changed anything.
    pub fn apply_color(&mut self, target: ColorTarget, color: Rgb) -> bool {
        let cfg = self.ws.config().ok();
        let current = match target {
            ColorTarget::Key(k) => cfg.as_ref().and_then(|c| c.key_color(k)),
            ColorTarget::Background => cfg.as_ref().and_then(|c| c.bg_color()),
            ColorTarget::Keydown => cfg.as_ref().and_then(|c| c.keydown_color()),
        };
        if current == Some(color) {
            return false;
        }
        let r = match target {
            ColorTarget::Key(k) => self.ws.set_key_color(k, Some(color)),
            ColorTarget::Background => self.ws.set_bg_color(color),
            ColorTarget::Keydown => self.ws.set_keydown_color(Some(color)),
        };
        r.is_ok()
    }

    /// Other…: opens the system colour panel for `target` (DPS-101).
    /// A choice in a colour menu: a swatch, or `None` for Profile colour (a
    /// key) or Opposite of each key's colour (while pressed). Closes the menu.
    pub fn choose_color(
        &mut self,
        target: ColorTarget,
        color: Option<Rgb>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.color_target = None;
        let r = match (target, color) {
            (_, Some(c)) => {
                self.apply_color(target, c);
                Ok(())
            }
            (ColorTarget::Key(k), None) => self.ws.set_key_color(k, None),
            (ColorTarget::Keydown, None) => self.ws.set_keydown_color(None),
            (ColorTarget::Background, None) => Ok(()),
        };
        if let Err(e) = r {
            Self::notify_error(window, cx, e.to_string());
        }
        self.close_popover(cx);
        self.sync_inputs(window, cx);
        cx.notify();
    }

    pub fn pick_color(&mut self, target: ColorTarget, initial: Rgb, cx: &mut Context<Self>) {
        if dp_macos::color_panel::open((initial.0, initial.1, initial.2)) {
            self.color_target = Some(target);
        }
        cx.notify();
    }

    // ---- popovers ----

    pub fn toggle_popover(&mut self, pop: Pop, cx: &mut Context<Self>) {
        let just_closed = self
            .popover_closed
            .is_some_and(|(p, t)| p == pop && t.elapsed() < Duration::from_millis(300));
        self.popover = if self.popover == Some(pop) || just_closed {
            None
        } else {
            Some(pop)
        };
        self.menu_mode = MenuMode::List;
        cx.notify();
    }

    pub fn close_popover(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.popover.take() {
            self.popover_closed = Some((p, std::time::Instant::now()));
            self.menu_mode = MenuMode::List;
            cx.notify();
        }
    }

    /// Number of changed files against the card as read (the Save button).
    pub fn change_count(&self) -> usize {
        match (self.ws.base(), self.ws.card()) {
            (Some(b), Some(c)) => dp_workspace::compare(b, c).len(),
            _ => 0,
        }
    }

    /// The profile number the device shows now, if connected.
    pub fn device_profile(&self) -> Option<u32> {
        match &self.conn {
            ConnectionState::Ready { info, .. } | ConnectionState::FileAccess { info } => {
                Some(u32::from(info.current_profile))
            }
            _ => None,
        }
    }

    /// Show on the duckyPad: switches the device to a profile (no file access).
    pub fn show_on_device(&mut self, number: u32, cx: &mut Context<Self>) {
        let Ok(n) = u8::try_from(number) else {
            return;
        };
        let handle = self.handle.clone();
        cx.background_spawn(async move {
            let _ = handle.run(move |s| {
                s.goto_profile_number(n)?;
                s.refresh_info().map(|_| ())
            });
        })
        .detach();
    }

    /// The − and + buttons and the header arrows: previous or next profile.
    pub fn step_profile(&mut self, by: i32, window: &mut Window, cx: &mut Context<Self>) {
        let names: Vec<String> = self.ws.profiles().into_iter().map(|p| p.name).collect();
        if names.is_empty() {
            return;
        }
        let cur = self
            .ws
            .selected_profile()
            .and_then(|p| names.iter().position(|n| n == p))
            .unwrap_or(0);
        let len = i32::try_from(names.len()).unwrap_or(1);
        let next = (i32::try_from(cur).unwrap_or(0) + by).rem_euclid(len);
        if let Some(name) = names.get(usize::try_from(next).unwrap_or(0)).cloned() {
            self.select_profile(&name, window, cx);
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
        mark_diagnostics(&self.editor, diag.as_ref(), cx);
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
        self.backup_pick = self.backup_pick.min(self.backups.len().saturating_sub(1));
        self.backup_detail = None;
    }

    /// Compares the selected backup with the card as read, once per
    /// selection (it reads the backup from disk).
    pub fn ensure_backup_detail(&mut self) {
        let Some(b) = self.backups.get(self.backup_pick) else {
            self.backup_detail = None;
            return;
        };
        let key = (b.dir.clone(), self.snapshot_at.clone());
        if self.backup_detail.as_ref().is_some_and(|d| d.key == key) {
            return;
        }
        let (changes, profiles) = match b.card() {
            Ok(card) => {
                let profiles = card
                    .profiles()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|p| p.name)
                    .collect();
                let changes = self
                    .ws
                    .base()
                    .map(|base| dp_workspace::compare(&card, base));
                (Ok(changes), profiles)
            }
            Err(e) => (Err(e.to_string()), Vec::new()),
        };
        self.backup_detail = Some(BackupDetail {
            key,
            changes,
            profiles,
        });
    }

    pub fn pick_backup(&mut self, i: usize, cx: &mut Context<Self>) {
        self.backup_pick = i;
        cx.notify();
    }

    /// Brings the Save window forward (a click on the blocked main window).
    pub fn focus_save_window(&mut self, cx: &mut Context<Self>) {
        if let Some(h) = self.save_window {
            let _ = h.update(cx, |_, w, _| w.activate_window());
        }
    }

    /// Opens the Backups window, or brings it forward.
    pub fn open_backups_window(&mut self, cx: &mut Context<Self>) {
        tracing::info!(
            open = self.backups_window.is_some(),
            "Backups window requested"
        );
        self.close_popover(cx);
        self.refresh_backups();
        if let Some(h) = self.backups_window
            && h.update(cx, |_, w, _| w.activate_window()).is_ok()
        {
            return;
        }
        let studio = cx.entity();
        let bounds = self.child_bounds(size(px(920.), px(640.)), cx);
        let title = match self.device_serial() {
            Some(serial) => format!("Backups · duckyPad {serial}"),
            None => "Backups".to_string(),
        };
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(title.into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(760.), px(480.))),
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            let view = cx.new(|cx| crate::windows::BackupsWindow::new(studio.clone(), cx));
            cx.new(|cx| gpui_kit::component::Root::new(view, window, cx))
        });
        cx.spawn(async move |this, cx| match opened.await {
            Ok(h) => {
                let _ = this.update(cx, |s, _| s.backups_window = Some(h));
            }
            Err(e) => tracing::warn!(%e, "could not open the Backups window"),
        })
        .detach();
    }

    /// Opens the script editor window for the selected key, or brings it
    /// forward (DPS-094).
    pub fn open_script_window(&mut self, cx: &mut Context<Self>) {
        if self.ws.selected_key().is_none() || !self.can_edit() {
            return;
        }
        self.close_popover(cx);
        if let Some(h) = self.script_window
            && h.update(cx, |_, w, _| w.activate_window()).is_ok()
        {
            return;
        }
        let studio = cx.entity();
        let bounds = self.child_bounds(size(px(1440.), px(900.)), cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("Script editor".into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(980.), px(600.))),
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            let view = cx.new(|cx| {
                crate::panels::script_window::ScriptWindow::new(studio.clone(), window, cx)
            });
            cx.new(|cx| gpui_kit::component::Root::new(view, window, cx))
        });
        cx.spawn(async move |this, cx| match opened.await {
            Ok(h) => {
                let _ = this.update(cx, |s, _| s.script_window = Some(h));
            }
            Err(e) => tracing::warn!(%e, "could not open the script editor window"),
        })
        .detach();
    }

    /// Text typed in the script editor window, for the selected key.
    pub fn script_from_window(&mut self, kind: ScriptKind, text: &str, cx: &mut Context<Self>) {
        let Some(key) = self.ws.selected_key() else {
            return;
        };
        match self.ws.set_script(key, kind, text) {
            Ok(Some(job)) => self.schedule_compile(vec![job], cx),
            Ok(None) => {}
            Err(e) => tracing::warn!(%e, "script edit refused"),
        }
        // Show the same text in the key editor's script box.
        if kind == self.tab {
            let main = self.main_window;
            let me = cx.entity();
            cx.defer(move |cx| {
                let _ = main.update(cx, |_, window, cx| {
                    me.update(cx, |s, cx| s.sync_inputs(window, cx));
                });
            });
        }
        cx.notify();
    }

    /// Bounds of a window of `size`, centred over the main window.
    fn child_bounds(&self, size: Size<Pixels>, cx: &mut App) -> Bounds<Pixels> {
        self.main_window
            .update(cx, |_, w, _| w.bounds())
            .map(|b| Bounds::centered_at(b.center(), size))
            .unwrap_or_else(|_| Bounds::centered(None, size, cx))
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

    /// Marks a read as running, for the progress card.
    pub(crate) fn set_busy(&mut self, message: &str) {
        self.busy = Some(message.into());
        self.read_error = None;
        self.busy_fraction = None;
        *lock(&self.fraction) = None;
    }

    /// Where background work reports its progress line and fraction.
    pub(crate) fn progress_slots(&self) -> (ProgressLine, ProgressFraction) {
        (self.progress.clone(), self.fraction.clone())
    }

    /// Reads the card now, replacing what is loaded.
    pub(crate) fn read_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.start_read(window, cx);
    }

    fn start_read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_busy("Reading the duckyPad. Its keys pause until it restarts.");
        cx.notify();
        let handle = self.handle.clone();
        let store = self.store.clone();
        let progress = self.progress.clone();
        let fraction = self.fraction.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let r = dp_sync::read_card(&handle, &store, "read", move |p| {
                        if let DumpProgress::Fetching { index, total, .. } = &p {
                            *lock(&fraction) = Some((*index + 1) as f32 / (*total).max(1) as f32);
                        }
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
                        s.snapshot_at =
                            Some(chrono::Local::now().format("%-d %b %Y, %H:%M").to_string());
                        s.screen = Screen::Editor;
                        s.refresh_backups();
                        s.sync_inputs(window, cx);
                        if std::mem::take(&mut s.fw.recompile_after_read) {
                            s.save(window, cx);
                        }
                    }
                    Err(e) => {
                        if s.ws.is_loaded() {
                            Self::notify_error(
                                window,
                                cx,
                                format!("Could not read the duckyPad: {e}"),
                            );
                        } else {
                            s.read_error = Some(e.to_string());
                        }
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

    /// True while edits may change: nothing is being read or written.
    pub fn can_edit(&self) -> bool {
        self.busy.is_none() && self.sheet.is_none()
    }

    /// Undo the last edit (DPS-092). Text fields with focus undo their own
    /// typing first; this runs when they don't handle Cmd+Z.
    pub fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_edit() {
            return;
        }
        self.close_popover(cx);
        if let Some(what) = self.ws.undo() {
            tracing::info!(what, "undo");
            self.sync_inputs(window, cx);
            cx.notify();
        }
    }

    pub fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_edit() {
            return;
        }
        self.close_popover(cx);
        if let Some(what) = self.ws.redo() {
            tracing::info!(what, "redo");
            self.sync_inputs(window, cx);
            cx.notify();
        }
    }

    /// Revert all changes, after a confirmation. Undoable (DPS-092).
    pub fn revert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_popover(cx);
        if !self.can_edit() || !self.ws.is_edited() {
            return;
        }
        let n = self.change_count();
        let when = self
            .snapshot_at
            .clone()
            .map(|t| format!(" at {t}"))
            .unwrap_or_default();
        let what = match self.ws.source() {
            Some(dp_workspace::Source::Device { .. }) => {
                format!("what was read from the duckyPad{when}")
            }
            _ => "the card folder as opened".to_string(),
        };
        let this = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let this = this.clone();
            alert
                .confirm()
                .title("Revert all changes?")
                .description(format!(
                    "{n} changed {} go back to {what}. You can undo this with Cmd+Z.",
                    if n == 1 { "file" } else { "files" }
                ))
                .ok_text("Revert all")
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
            Ok(p) => {
                self.popover = None;
                self.sheet = Some(SaveSheet {
                    prepared: p,
                    step: None,
                });
                self.open_save_window(cx);
                cx.notify();
            }
        }
    }

    /// Opens the Save window: its own window with a title bar, centred over
    /// the main window, which stays visible and ignores clicks until it
    /// closes (DEC-013).
    fn open_save_window(&mut self, cx: &mut Context<Self>) {
        if self.save_window.is_some() {
            return;
        }
        let studio = cx.entity();
        let bounds = self.child_bounds(size(px(720.), px(660.)), cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("Save to duckyPad".into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            let weak = studio.downgrade();
            // The close button cancels, except while writing.
            window.on_window_should_close(cx, move |_, cx| {
                weak.update(cx, |s, cx| s.save_window_should_close(cx))
                    .unwrap_or(true)
            });
            let view = cx.new(|cx| crate::windows::SaveWindow::new(studio.clone(), cx));
            cx.new(|cx| gpui_kit::component::Root::new(view, window, cx))
        });
        cx.spawn(async move |this, cx| {
            let opened = opened.await;
            let _ = this.update(cx, |s, cx| match opened {
                Ok(h) if s.sheet.is_some() => s.save_window = Some(h),
                // Cancelled or finished before the window was up.
                Ok(h) => {
                    cx.defer(move |cx| {
                        let _ = h.update(cx, |_, w, _| w.remove_window());
                    });
                }
                Err(e) => {
                    tracing::warn!(%e, "could not open the Save window");
                    s.sheet = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn save_window_should_close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.busy.is_some() {
            return false;
        }
        self.sheet = None;
        self.save_window = None;
        cx.notify();
        true
    }

    /// Ends the review: Cancel, or a finished save.
    pub fn close_sheet(&mut self, cx: &mut Context<Self>) {
        self.sheet = None;
        if let Some(h) = self.save_window.take() {
            // Deferred: this often runs inside the Save window's own event.
            cx.defer(move |cx| {
                let _ = h.update(cx, |_, w, _| w.remove_window());
            });
        }
        cx.notify();
    }

    /// Runs the reviewed save. It only writes if the plan made after
    /// re-reading the device equals `prepared.plan`. Results are shown in
    /// the main window, since the Save window closes when it ends.
    pub fn run_save(&mut self, prepared: PreparedSave, cx: &mut Context<Self>) {
        self.busy = Some("Saving. The duckyPad's keys pause until it restarts.".into());
        *lock(&self.save_step) = Some(0);
        if let Some(sheet) = &mut self.sheet {
            sheet.step = Some(0);
        }
        cx.notify();
        let handle = self.handle.clone();
        let store = self.store.clone();
        let progress = self.progress.clone();
        let step = self.save_step.clone();
        // Taken now: after a failure the device may be gone.
        let serial = self.device_serial();
        let main = self.main_window;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let reviewed = prepared.plan;
                    let p2 = progress.clone();
                    let outcome = dp_sync::save(
                        &handle,
                        &store,
                        &prepared.target,
                        &mut |fresh| *fresh == reviewed,
                        &mut |p| {
                            *lock(&step) = Some(save_step_of(&p));
                            *lock(&p2) = Some(describe_save(&p));
                        },
                    );
                    *lock(&step) = Some(4);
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
            cx.update(|cx| {
                let _ = main.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |s, cx| {
                        s.busy = None;
                        s.finish_save(result, window, cx);
                        cx.notify();
                    });
                });
            });
        })
        .detach();
    }

    fn finish_save(
        &mut self,
        result: Result<(SaveOutcome, ReadCard), SyncErrorOrResume>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_sheet(cx);
        self.refresh_backups();
        *lock(&self.save_step) = None;
        if result.is_ok() {
            self.snapshot_at = Some(chrono::Local::now().format("%-d %b %Y, %H:%M").to_string());
        }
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
                window.activate_window();
                window.push_notification(
                    Notification::info(
                        "Backup loaded as edits. Review and save to write it to the duckyPad, or undo it with Cmd+Z.",
                    ),
                    cx,
                );
            }
            Err(e) => Self::notify_error(window, cx, e.to_string()),
        }
    }

    // ---- quitting ----

    /// Cmd+Q, the Quit menu item and the window's close button all come here.
    /// Returns true when the app may close now.
    pub fn request_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.quitting {
            return true;
        }
        if self.busy.is_some() {
            let saving = self.sheet.is_some() || self.unfinished.is_some();
            window.open_alert_dialog(cx, move |alert, _, _| {
                alert
                    .title(if saving {
                        "A save is running"
                    } else {
                        "duckyPad Studio is reading the duckyPad"
                    })
                    .description(
                        "Wait for it to finish before quitting, so the duckyPad restarts with its keys working and the card is not left half written.",
                    )
            });
            return false;
        }
        if self.ws.is_edited() {
            let n = self.change_count();
            let this = cx.entity().downgrade();
            window.open_alert_dialog(cx, move |alert, _, _| {
                let this = this.clone();
                alert
                    .confirm()
                    .title("Quit without saving?")
                    .description(format!(
                        "{n} changed {} not saved to the duckyPad. They are lost if you quit.",
                        if n == 1 { "file is" } else { "files are" }
                    ))
                    .ok_text("Quit without saving")
                    .on_ok(move |_, _, cx| {
                        this.update(cx, |s, cx| {
                            s.quitting = true;
                            cx.quit();
                        })
                        .ok();
                        true
                    })
            });
            return false;
        }
        self.quitting = true;
        true
    }

    pub fn source_label(&self) -> Option<String> {
        self.ws.source().map(Source::label)
    }

    pub fn backup_dir(&self) -> PathBuf {
        self.store.root().to_path_buf()
    }
}

type SyncErrorOrResume = (SyncError, Option<(Backup, Journal)>);

/// Underlines the compile error and lints of `diag` in `editor` (DPS-084),
/// for the key editor and the script editor window.
pub fn mark_diagnostics(
    editor: &Entity<EditorState>,
    diag: Option<&dp_workspace::Diagnostic>,
    cx: &mut App,
) {
    let marks = diag.map(problem_lines).unwrap_or_default();
    editor.update(cx, |s, cx| {
        let text = s.value().to_string();
        let rope = s.text().clone();
        if let Some(set) = s.diagnostics_mut() {
            set.reset(&rope);
            for p in marks {
                let width = text
                    .lines()
                    .nth(p.line - 1)
                    .map_or(1, |l| l.chars().count().max(1));
                let row = u32::try_from(p.line - 1).unwrap_or(u32::MAX);
                let col = u32::try_from(width).unwrap_or(u32::MAX);
                let sev = match p.level {
                    dp_script::LintLevel::Error => DiagnosticSeverity::Error,
                    dp_script::LintLevel::Warning => DiagnosticSeverity::Warning,
                    dp_script::LintLevel::Hint => DiagnosticSeverity::Hint,
                };
                set.push(
                    EditorDiagnostic::new(
                        Position::new(row, 0)..Position::new(row, col),
                        p.message,
                    )
                    .with_severity(sev),
                );
            }
        }
        cx.notify();
    });
}

/// One line of the problems list: 1-based line, level and message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub line: usize,
    pub level: dp_script::LintLevel,
    pub message: String,
}

/// The compile error first, then lints, each with a line (DPS-094).
pub fn problem_lines(d: &dp_workspace::Diagnostic) -> Vec<Problem> {
    let mut out = Vec::new();
    if let Some((line, msg)) = &d.error
        && let Ok(line) = usize::try_from(*line)
        && line > 0
    {
        out.push(Problem {
            line,
            level: dp_script::LintLevel::Error,
            message: msg.clone(),
        });
    }
    out.extend(d.lints.iter().filter(|l| l.line > 0).map(|l| Problem {
        line: l.line,
        level: l.level,
        message: l.message.clone(),
    }));
    out
}

/// What the Backups window shows for the selected backup.
pub struct BackupDetail {
    key: (PathBuf, Option<String>),
    /// Differences from the card as read (`None` before a read), or why the
    /// backup could not be opened.
    pub changes: Result<Option<Vec<dp_workspace::FileChange>>, String>,
    pub profiles: Vec<String>,
}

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
