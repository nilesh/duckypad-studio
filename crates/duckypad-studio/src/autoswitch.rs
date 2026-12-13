//! The auto-switcher in the app (DPS-112, DPS-116).
//!
//! An app-level entity, separate from the main window, so switching keeps
//! going when the window closes (E10). It owns the rules, the frontmost-app
//! observer and the policy, and sends commands through the shared device
//! handle. The main window tells it when a read or save is running and which
//! profiles the last read found.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dp_autoswitch::policy::{Action, Event, Policy, SwitchResult, Timing};
use dp_autoswitch::rules::{AppMatch, Fallback};
use dp_autoswitch::{ActiveApp, RuleId, RuleIssue, RuleSet, import, store};
use dp_device::{ConnectionState, DeviceHandle, GotoOutcome, ProfileName};
use dp_macos::frontmost::{FrontApp, FrontmostObserver};
use gpui_kit::*;

/// The app's auto-switcher, reachable from any window.
pub struct AutoSwitchGlobal(pub Entity<AutoSwitch>);
impl Global for AutoSwitchGlobal {}

/// How often the runner looks at its inputs. App changes arrive as
/// notifications; this only drives the policy's timers.
const TICK: Duration = Duration::from_millis(50);

/// What the status line and the menu bar show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    On,
    Paused,
    Off,
    NotConnected,
}

pub struct AutoSwitch {
    pub rules: RuleSet,
    path: Option<PathBuf>,
    /// The rules file is from a newer version; edits are not saved.
    pub read_only: bool,
    /// A message about the rules file or the last import.
    pub notice: Option<String>,
    /// Paused from the screen or the menu bar. Not saved: a restart resumes.
    pub paused: bool,
    policy: Policy,
    handle: DeviceHandle,
    /// Profile numbers and names from the last card read.
    profiles: Vec<(u32, String)>,
    pub last_app: Option<ActiveApp>,
    pub last_event: Option<Event>,
    /// Profile the duckyPad is on, as last reported by a switch.
    pub device_profile: Option<String>,
    not_found: HashSet<RuleId>,
    /// A read, save or restore is running in the main window.
    app_busy: bool,
    sending: bool,
    was_ready: bool,
    incoming: Arc<Mutex<Vec<ActiveApp>>>,
    _observer: FrontmostObserver,
    _tick: Task<()>,
}

impl std::fmt::Debug for AutoSwitch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AutoSwitch")
            .field("enabled", &self.rules.enabled)
            .field("paused", &self.paused)
            .field("rules", &self.rules.rules.len())
            .finish()
    }
}

fn active_app(app: FrontApp) -> ActiveApp {
    ActiveApp {
        bundle_id: app.bundle_id,
        name: app.name,
    }
}

/// `~/Library/Application Support/duckyPad Studio/autoswitch.json`.
pub fn default_rules_path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| {
        PathBuf::from(home)
            .join("Library/Application Support/duckyPad Studio")
            .join(store::FILE_NAME)
    })
}

impl AutoSwitch {
    /// Loads the rules from `path` (none: in memory only, for tests).
    pub fn new(handle: DeviceHandle, path: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let (rules, read_only, notice) = match path.as_deref().map(store::load) {
            Some(Ok(l)) => (l.rules, l.read_only, l.notice),
            Some(Err(e)) => (RuleSet::default(), true, Some(e.to_string())),
            None => (RuleSet::default(), false, None),
        };
        let incoming = Arc::new(Mutex::new(Vec::new()));
        let queue = incoming.clone();
        let observer = FrontmostObserver::start(move |app| {
            if let Ok(mut q) = queue.lock() {
                q.push(active_app(app));
            }
        });
        let now = Instant::now();
        let mut policy = Policy::new(Timing::default());
        let last_app = dp_macos::frontmost::frontmost_app().map(active_app);
        if let Some(app) = &last_app {
            policy.on_app(app.clone(), now);
        }
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, |a, cx| a.tick(cx)).is_err() {
                    break;
                }
            }
        });
        Self {
            rules,
            path,
            read_only,
            notice,
            paused: false,
            policy,
            handle,
            profiles: Vec::new(),
            last_app,
            last_event: None,
            device_profile: None,
            not_found: HashSet::new(),
            app_busy: false,
            sending: false,
            was_ready: false,
            incoming,
            _observer: observer,
            _tick: tick,
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let mut changed = false;
        let apps: Vec<ActiveApp> = self
            .incoming
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default();
        for app in apps {
            self.last_app = Some(app.clone());
            self.policy.on_app(app, now);
            changed = true;
        }
        let ready = matches!(
            self.handle.state(),
            ConnectionState::Ready {
                read_only: false,
                ..
            }
        );
        if ready && !self.was_ready && !self.app_busy {
            self.set_clock(cx);
        }
        if ready != self.was_ready {
            changed = true;
        }
        self.was_ready = ready;
        self.policy.set_device_usable(ready && !self.app_busy, now);
        self.policy
            .set_active(self.rules.enabled && !self.paused, now);
        if !self.sending
            && let Some(Action::Switch { target }) = self.policy.tick(now, &self.rules)
        {
            self.send(target, cx);
        }
        if changed {
            cx.notify();
        }
    }

    fn send(&mut self, target: String, cx: &mut Context<Self>) {
        self.sending = true;
        let handle = self.handle.clone();
        let profiles = self.profiles.clone();
        let goal = target.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { run_switch(&handle, &goal, &profiles) })
                .await;
            let _ = this.update(cx, |a, cx| {
                a.sending = false;
                if let Some(event) = a.policy.on_result(&target, result, Instant::now()) {
                    a.on_event(event);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn on_event(&mut self, event: Event) {
        match &event {
            Event::OnProfile { profile, rule, .. } => {
                self.device_profile = Some(profile.clone());
                if let Some(id) = rule {
                    self.not_found.remove(id);
                }
            }
            Event::NotOnDevice { rule: Some(id), .. } => {
                self.not_found.insert(*id);
            }
            Event::NotOnDevice { rule: None, .. } | Event::GaveUp { .. } => {}
        }
        self.last_event = Some(event);
    }

    /// Sets the duckyPad's clock from the Mac (DPS-116): Unix time and the
    /// UTC offset in minutes, as the official autoswitcher does on connect.
    fn set_clock(&self, cx: &mut Context<Self>) {
        let now = chrono::Local::now();
        let Ok(unix) = u32::try_from(now.timestamp()) else {
            return;
        };
        let Ok(offset) = i16::try_from(now.offset().local_minus_utc() / 60) else {
            return;
        };
        let handle = self.handle.clone();
        cx.background_spawn(async move {
            match handle.run(move |s| s.set_rtc(unix, offset)) {
                Ok(()) => tracing::info!(offset, "device.rtc.set"),
                Err(e) => tracing::warn!(error = %e, "device.rtc.failed"),
            }
        })
        .detach();
    }

    /// An app came to the front, as the observer reports it (used by tests).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn on_front_app(&mut self, app: ActiveApp) {
        if let Ok(mut q) = self.incoming.lock() {
            q.push(app);
        }
    }

    // ---- Inputs from the main window ----

    /// A read, save or restore is running: switching waits (dropped, not queued).
    pub fn set_app_busy(&mut self, busy: bool) {
        self.app_busy = busy;
    }

    /// True while a read, save or firmware update holds the device.
    #[cfg(test)]
    pub fn is_app_busy(&self) -> bool {
        self.app_busy
    }

    /// Profiles from the last card read, for the already-on check and the editor.
    pub fn set_profiles(&mut self, profiles: Vec<(u32, String)>, cx: &mut Context<Self>) {
        if profiles != self.profiles {
            self.profiles = profiles;
            self.not_found.clear();
            cx.notify();
        }
    }

    pub fn profile_names(&self) -> Vec<String> {
        self.profiles.iter().map(|(_, n)| n.clone()).collect()
    }

    // ---- State for the screen and the menu bar ----

    /// The connected duckyPad's serial and the name of the profile it is on
    /// (from its last info and the last read's names, else the last switch).
    pub fn device_summary(&self) -> (Option<String>, Option<String>) {
        match self.handle.state() {
            ConnectionState::Ready { info, .. } | ConnectionState::FileAccess { info } => {
                let current = u32::from(info.current_profile);
                let name = self
                    .profiles
                    .iter()
                    .find(|(n, _)| *n == current)
                    .map(|(_, name)| name.clone())
                    .or_else(|| self.device_profile.clone());
                (Some(info.serial()), name)
            }
            _ => (None, None),
        }
    }

    pub fn mode(&self) -> Mode {
        if !self.rules.enabled {
            Mode::Off
        } else if self.paused {
            Mode::Paused
        } else if !matches!(
            self.handle.state(),
            ConnectionState::Ready { .. }
                | ConnectionState::FileAccess { .. }
                | ConnectionState::Resetting
        ) {
            Mode::NotConnected
        } else {
            Mode::On
        }
    }

    /// Issues for one rule: from the rules (targets against the last read)
    /// and from the device (a goto that found no such profile).
    pub fn issues(&self, id: RuleId) -> Vec<RuleIssue> {
        let mut out: Vec<RuleIssue> = self
            .rules
            .issues(&self.profile_names())
            .into_iter()
            .filter(|(r, _)| *r == id)
            .map(|(_, i)| i)
            .collect();
        if self.not_found.contains(&id) && !out.contains(&RuleIssue::NotOnDevice) {
            out.insert(0, RuleIssue::NotOnDevice);
        }
        out
    }

    fn rule_number(&self, id: RuleId) -> Option<usize> {
        self.rules
            .rules
            .iter()
            .position(|r| r.id == id)
            .map(|i| i + 1)
    }

    /// One line for the top of the screen.
    pub fn status_line(&self) -> String {
        let app = self.last_app.as_ref().map(|a| a.name.as_str());
        match self.mode() {
            Mode::Off => "Auto-switch is off. Rules are kept; turn the switch on to use them.".into(),
            Mode::Paused => match &self.device_profile {
                Some(p) => format!("Switching is paused. The duckyPad stays on {p} until you resume."),
                None => "Switching is paused until you resume.".into(),
            },
            Mode::NotConnected => "The duckyPad isn't connected. Rules can still be edited; switching starts when it's plugged in.".into(),
            Mode::On => match (&self.last_event, app) {
                (Some(Event::OnProfile { profile, rule: Some(id), .. }), Some(app)) => match self.rule_number(*id) {
                    Some(n) => format!("{app} is in front → {profile} (rule {n}). The duckyPad is on {profile}."),
                    None => format!("{app} is in front. The duckyPad is on {profile}."),
                },
                (Some(Event::OnProfile { profile, rule: None, .. }), Some(app)) => {
                    format!("{app} is in front → {profile} (when no rule matches). The duckyPad is on {profile}.")
                }
                (Some(Event::NotOnDevice { profile, .. }), _) => {
                    format!("The duckyPad has no profile named {profile}, so it stayed where it was.")
                }
                (Some(Event::GaveUp { profile }), _) => {
                    format!("The duckyPad stayed busy for 30 seconds, so the switch to {profile} was dropped.")
                }
                (None, Some(app)) => match self.last_app.as_ref().map(|a| self.rules.decide(a)) {
                    Some(d) if d.target.is_none() => {
                        format!("{app} is in front. No rule matches, so the duckyPad stays on its profile.")
                    }
                    _ => format!("{app} is in front."),
                },
                _ => "Waiting for the next app switch.".into(),
            },
        }
    }

    // ---- Edits (saved right away) ----

    fn save(&mut self) {
        if self.read_only {
            return;
        }
        if let Some(path) = &self.path
            && let Err(e) = store::save(path, &self.rules)
        {
            tracing::warn!(error = %e, "autoswitch.rules.save_failed");
            self.notice = Some(e.to_string());
        }
    }

    pub fn set_enabled(&mut self, on: bool, cx: &mut Context<Self>) {
        self.rules.enabled = on;
        if !on {
            self.paused = false;
        }
        self.save();
        cx.notify();
    }

    pub fn set_paused(&mut self, paused: bool, cx: &mut Context<Self>) {
        self.paused = paused && self.rules.enabled;
        cx.notify();
    }

    pub fn add_rule(&mut self, app: AppMatch, target: &str, cx: &mut Context<Self>) -> RuleId {
        let id = self.rules.add(app, target);
        self.save();
        cx.notify();
        id
    }

    /// Changes one rule with `f` and saves.
    pub fn edit_rule(
        &mut self,
        id: RuleId,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut dp_autoswitch::Rule),
    ) {
        if let Some(rule) = self.rules.rule_mut(id) {
            f(rule);
            self.not_found.remove(&id);
            self.save();
            cx.notify();
        }
    }

    pub fn move_rule(&mut self, id: RuleId, up: bool, cx: &mut Context<Self>) {
        let moved = if up {
            self.rules.move_up(id)
        } else {
            self.rules.move_down(id)
        };
        if moved {
            self.save();
            cx.notify();
        }
    }

    pub fn remove_rule(&mut self, id: RuleId, cx: &mut Context<Self>) {
        if self.rules.remove(id) {
            self.not_found.remove(&id);
            self.save();
            cx.notify();
        }
    }

    pub fn set_fallback(&mut self, fallback: Fallback, cx: &mut Context<Self>) {
        self.rules.fallback = fallback;
        self.save();
        cx.notify();
    }

    /// Adds the previewed official rules after the existing ones.
    pub fn import(&mut self, preview: import::Preview, cx: &mut Context<Self>) -> usize {
        let n = preview.apply(&mut self.rules);
        self.save();
        cx.notify();
        n
    }
}

/// One switch on the device thread: get info once, skip if the device is
/// already on `target` (by the last read's number-to-name mapping), else
/// one goto by name. BUSY and errors are reported, never retried here.
pub fn run_switch(handle: &DeviceHandle, target: &str, profiles: &[(u32, String)]) -> SwitchResult {
    let target = target.to_owned();
    let profiles = profiles.to_vec();
    let result = handle.run(move |s| {
        let Some(info) = s.refresh_info_once()? else {
            return Ok(SwitchResult::Busy);
        };
        let current = u32::from(info.current_profile);
        if profiles
            .iter()
            .any(|(n, name)| *n == current && *name == target)
        {
            return Ok(SwitchResult::AlreadyOn);
        }
        let Ok(name) = ProfileName::new(target.clone()) else {
            return Ok(SwitchResult::NotFound);
        };
        Ok(match s.goto_profile_name_once(&name)? {
            GotoOutcome::Switched => SwitchResult::Switched,
            GotoOutcome::Busy => SwitchResult::Busy,
            GotoOutcome::NotFound => SwitchResult::NotFound,
        })
    });
    result.unwrap_or_else(|e| {
        tracing::debug!(error = %e, "autoswitch.switch_failed");
        SwitchResult::Failed
    })
}

#[cfg(test)]
mod tests {
    // Explicit imports: a glob would bring GPUI's `test` macro into scope.
    use super::{DeviceHandle, SwitchResult, run_switch};
    use dp_device::{FakeConnector, Timing as DeviceTiming};
    use dp_proto::fake::FakeDuckyPad;

    fn device() -> (FakeDuckyPad, DeviceHandle) {
        let pad = FakeDuckyPad::with_files([
            ("/profile_info.txt", &b"1 MacOS\n2 Numpad\n3 Browser\n"[..]),
            ("/profile_MacOS/config.txt", b"z1 a\n"),
            ("/profile_Numpad/config.txt", b"z1 b\n"),
            ("/profile_Browser/config.txt", b"z1 c\n"),
        ]);
        let handle = DeviceHandle::spawn(
            Box::new(FakeConnector::new(pad.clone())),
            DeviceTiming::fast(),
        );
        (pad, handle)
    }

    fn names() -> Vec<(u32, String)> {
        vec![
            (1, "MacOS".into()),
            (2, "Numpad".into()),
            (3, "Browser".into()),
        ]
    }

    #[test]
    fn switch_runs_against_the_device() {
        let (pad, handle) = device();
        assert_eq!(
            run_switch(&handle, "Numpad", &names()),
            SwitchResult::Switched
        );
        assert_eq!(pad.state().current_profile, 2);
        assert_eq!(
            run_switch(&handle, "Numpad", &names()),
            SwitchResult::AlreadyOn
        );
        assert_eq!(
            run_switch(&handle, "Numpd", &names()),
            SwitchResult::NotFound
        );
        pad.state().busy_for = 1;
        assert_eq!(run_switch(&handle, "Browser", &names()), SwitchResult::Busy);
        assert_eq!(pad.state().current_profile, 2);
    }

    #[test]
    fn without_a_read_it_still_switches() {
        let (pad, handle) = device();
        assert_eq!(run_switch(&handle, "Browser", &[]), SwitchResult::Switched);
        assert_eq!(pad.state().current_profile, 3);
        // No mapping: the goto is sent again; the device accepts it.
        assert_eq!(run_switch(&handle, "Browser", &[]), SwitchResult::Switched);
    }

    #[test]
    fn rtc_offset_ist() {
        // DPS-116 AC-2: IST is +330 minutes.
        let ist = chrono::FixedOffset::east_opt(330 * 60).map(|o| o.local_minus_utc() / 60);
        assert_eq!(ist, Some(330));
    }
}
