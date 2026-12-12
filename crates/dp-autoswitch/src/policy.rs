//! Switch policy (DPS-112).
//!
//! Pure logic driven by the caller's clock: the app reports the app in front,
//! the device's usability and the result of each attempt, calls [`Policy::tick`]
//! at [`Policy::next_deadline`], and runs the [`Action`]s it returns on the
//! device thread.
//!
//! Compared with the official autoswitcher (`t1_worker`, `switch_queue_add`
//! at 4908a1c), which queues every target and retries every 0.5 s: a newer
//! app replaces a waiting switch, retries back off to 4 s and stop at 30 s,
//! and the caller checks the device's real profile before sending, so a
//! profile changed with + or − on the device is noticed.

use std::time::{Duration, Instant};

use crate::rules::{ActiveApp, RuleId, RuleSet};

/// Timings from the design document (Switching; BUSY handling). To be tuned on hardware.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// Wait after an activation before deciding.
    pub debounce: Duration,
    /// First wait after BUSY.
    pub retry_first: Duration,
    /// Longest wait between retries.
    pub retry_max: Duration,
    /// Stop retrying once this much time has passed since the first attempt.
    pub give_up: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            debounce: Duration::from_millis(150),
            retry_first: Duration::from_millis(500),
            retry_max: Duration::from_secs(4),
            give_up: Duration::from_secs(30),
        }
    }
}

/// What the caller should do on the device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Get info, compare the current profile's name with `target` (if a card
    /// has been read), and send one goto-by-name if it differs.
    Switch { target: String },
}

/// The result of running an [`Action::Switch`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchResult {
    /// The goto was sent and accepted.
    Switched,
    /// The device was already on the target; nothing was sent.
    AlreadyOn,
    /// The device replied BUSY.
    Busy,
    /// No profile has that name (`INVALID_ARG`).
    NotFound,
    /// Any other error (unplugged, timeout). Not retried.
    Failed,
}

/// Something to show: the menu bar title, the status line, rule tags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The device is on `profile` now (`sent` is false when it already was).
    OnProfile {
        profile: String,
        rule: Option<RuleId>,
        sent: bool,
    },
    /// The target does not exist on the device.
    NotOnDevice {
        profile: String,
        rule: Option<RuleId>,
    },
    /// BUSY for too long; this switch was dropped.
    GaveUp { profile: String },
}

#[derive(Debug, Clone)]
struct Attempt {
    target: String,
    rule: Option<RuleId>,
    first: Instant,
    delay: Duration,
    /// When to send again; `None` while an attempt is out.
    retry_at: Option<Instant>,
}

/// The policy's state. See the module docs.
#[derive(Debug, Clone)]
pub struct Policy {
    timing: Timing,
    active: bool,
    device_usable: bool,
    last_app: Option<ActiveApp>,
    decide_at: Option<Instant>,
    attempt: Option<Attempt>,
}

impl Policy {
    /// Starts inactive, with the device not usable.
    pub fn new(timing: Timing) -> Self {
        Self {
            timing,
            active: false,
            device_usable: false,
            last_app: None,
            decide_at: None,
            attempt: None,
        }
    }

    /// Switching on and not paused. Turning it on decides for the app in front.
    pub fn set_active(&mut self, active: bool, now: Instant) {
        if active && !self.active {
            self.decide_at = self.last_app.as_ref().map(|_| now);
        }
        if !active {
            self.decide_at = None;
            self.attempt = None;
        }
        self.active = active;
    }

    /// The device can take a goto: Ready, writable firmware, no lease, not in
    /// File Access Mode, not resetting. Becoming usable decides for the app in
    /// front; becoming unusable drops what was waiting (dropped, not queued).
    pub fn set_device_usable(&mut self, usable: bool, now: Instant) {
        if usable && !self.device_usable {
            self.decide_at = self.last_app.as_ref().map(|_| now);
        }
        if !usable {
            self.decide_at = None;
            self.attempt = None;
        }
        self.device_usable = usable;
    }

    /// An app came to the front. A waiting switch is replaced.
    pub fn on_app(&mut self, app: ActiveApp, now: Instant) {
        self.last_app = Some(app);
        self.decide_at = Some(now + self.timing.debounce);
        self.attempt = None;
    }

    /// The app in front, as last reported.
    pub fn last_app(&self) -> Option<&ActiveApp> {
        self.last_app.as_ref()
    }

    /// When [`Policy::tick`] next has something to do.
    pub fn next_deadline(&self) -> Option<Instant> {
        let retry = self.attempt.as_ref().and_then(|a| a.retry_at);
        match (self.decide_at, retry) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Returns the next action, if one is due.
    pub fn tick(&mut self, now: Instant, rules: &RuleSet) -> Option<Action> {
        if !self.active || !self.device_usable {
            return None;
        }
        if self.decide_at.is_some_and(|t| now >= t) {
            self.decide_at = None;
            let app = self.last_app.as_ref()?;
            let decision = rules.decide(app);
            tracing::debug!(app = %app.name, rule = ?decision.rule, target = ?decision.target, "autoswitch.decide");
            let target = decision.target?;
            self.attempt = Some(Attempt {
                target: target.clone(),
                rule: decision.rule,
                first: now,
                delay: self.timing.retry_first,
                retry_at: None,
            });
            return Some(Action::Switch { target });
        }
        let attempt = self.attempt.as_mut()?;
        if attempt.retry_at.is_some_and(|t| now >= t) {
            attempt.retry_at = None;
            return Some(Action::Switch {
                target: attempt.target.clone(),
            });
        }
        None
    }

    /// Reports how an [`Action::Switch`] for `target` went.
    pub fn on_result(&mut self, target: &str, result: SwitchResult, now: Instant) -> Option<Event> {
        let current = self
            .attempt
            .as_ref()
            .filter(|a| a.target == target && a.retry_at.is_none());
        let Some(attempt) = current.cloned() else {
            // Replaced by a newer app while out. Still report where the device is.
            return match result {
                SwitchResult::Switched | SwitchResult::AlreadyOn => Some(Event::OnProfile {
                    profile: target.to_owned(),
                    rule: None,
                    sent: result == SwitchResult::Switched,
                }),
                _ => None,
            };
        };
        match result {
            SwitchResult::Switched | SwitchResult::AlreadyOn => {
                self.attempt = None;
                tracing::info!(
                    target,
                    sent = result == SwitchResult::Switched,
                    "autoswitch.switch"
                );
                Some(Event::OnProfile {
                    profile: attempt.target,
                    rule: attempt.rule,
                    sent: result == SwitchResult::Switched,
                })
            }
            SwitchResult::NotFound => {
                self.attempt = None;
                tracing::warn!(target, "autoswitch.not_on_device");
                Some(Event::NotOnDevice {
                    profile: attempt.target,
                    rule: attempt.rule,
                })
            }
            SwitchResult::Failed => {
                self.attempt = None;
                None
            }
            SwitchResult::Busy => {
                if now.saturating_duration_since(attempt.first) + attempt.delay
                    > self.timing.give_up
                {
                    self.attempt = None;
                    tracing::warn!(target, "autoswitch.gave_up");
                    return Some(Event::GaveUp {
                        profile: attempt.target,
                    });
                }
                if let Some(a) = self.attempt.as_mut() {
                    a.retry_at = Some(now + a.delay);
                    a.delay = (a.delay * 2).min(self.timing.retry_max);
                }
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::AppMatch;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn rules() -> RuleSet {
        let mut s = RuleSet {
            enabled: true,
            ..RuleSet::default()
        };
        s.add(AppMatch::BundleId("com.apple.Safari".into()), "Browser");
        s.add(AppMatch::NameContains("Ghostty".into()), "Numpad");
        s
    }

    fn ghostty() -> ActiveApp {
        ActiveApp::new(Some("com.mitchellh.ghostty"), "Ghostty")
    }

    fn safari() -> ActiveApp {
        ActiveApp::new(Some("com.apple.Safari"), "Safari")
    }

    fn ready(t0: Instant) -> Policy {
        let mut p = Policy::new(Timing::default());
        p.set_active(true, t0);
        p.set_device_usable(true, t0);
        p
    }

    fn switch(t: &str) -> Option<Action> {
        Some(Action::Switch { target: t.into() })
    }

    #[test]
    fn debounce_sends_last_app_once() {
        let t0 = Instant::now();
        let r = rules();
        let mut p = ready(t0);
        p.on_app(ghostty(), t0);
        p.on_app(safari(), t0 + ms(40));
        p.on_app(ghostty(), t0 + ms(90));
        assert_eq!(p.tick(t0 + ms(200), &r), None, "still settling");
        assert_eq!(p.next_deadline(), Some(t0 + ms(240)));
        assert_eq!(p.tick(t0 + ms(240), &r), switch("Numpad"));
        assert_eq!(p.tick(t0 + ms(300), &r), None, "sent once");
    }

    #[test]
    fn already_on_target_reports_without_sending() {
        let t0 = Instant::now();
        let r = rules();
        let mut p = ready(t0);
        p.on_app(ghostty(), t0);
        assert_eq!(p.tick(t0 + ms(150), &r), switch("Numpad"));
        let e = p.on_result("Numpad", SwitchResult::AlreadyOn, t0 + ms(160));
        assert_eq!(
            e,
            Some(Event::OnProfile {
                profile: "Numpad".into(),
                rule: Some(2),
                sent: false
            })
        );
        assert_eq!(p.next_deadline(), None);
    }

    #[test]
    fn busy_retry_schedule() {
        let t0 = Instant::now();
        let r = rules();
        let mut p = ready(t0);
        p.on_app(ghostty(), t0);
        let start = t0 + ms(150);
        assert_eq!(p.tick(start, &r), switch("Numpad"));
        assert_eq!(p.on_result("Numpad", SwitchResult::Busy, start), None);
        assert_eq!(p.tick(start + ms(499), &r), None);
        assert_eq!(p.tick(start + ms(500), &r), switch("Numpad"));
        assert_eq!(
            p.on_result("Numpad", SwitchResult::Busy, start + ms(500)),
            None
        );
        assert_eq!(p.next_deadline(), Some(start + ms(1500)));
        assert_eq!(p.tick(start + ms(1500), &r), switch("Numpad"));
        let e = p.on_result("Numpad", SwitchResult::Switched, start + ms(1510));
        assert_eq!(
            e,
            Some(Event::OnProfile {
                profile: "Numpad".into(),
                rule: Some(2),
                sent: true
            })
        );
    }

    #[test]
    fn newer_app_replaces_retry() {
        let t0 = Instant::now();
        let r = rules();
        let mut p = ready(t0);
        p.on_app(ghostty(), t0);
        assert_eq!(p.tick(t0 + ms(150), &r), switch("Numpad"));
        p.on_result("Numpad", SwitchResult::Busy, t0 + ms(160));
        p.on_app(safari(), t0 + ms(300));
        assert_eq!(
            p.tick(t0 + ms(449), &r),
            None,
            "Numpad retry dropped, Safari settling"
        );
        assert_eq!(p.tick(t0 + ms(450), &r), switch("Browser"));
        assert_eq!(p.tick(t0 + ms(660), &r), None, "no Numpad retry");
        // A late reply for the dropped Numpad attempt does not disturb Browser.
        assert_eq!(
            p.on_result("Numpad", SwitchResult::Busy, t0 + ms(670)),
            None
        );
        assert_eq!(p.next_deadline(), None);
    }

    #[test]
    fn lease_drops_then_ready_decides() {
        let t0 = Instant::now();
        let r = rules();
        let mut p = ready(t0);
        p.set_device_usable(false, t0);
        p.on_app(ghostty(), t0);
        assert_eq!(p.tick(t0 + ms(500), &r), None, "save holds the lease");
        assert_eq!(p.tick(t0 + ms(5000), &r), None);
        p.set_device_usable(true, t0 + ms(6000));
        assert_eq!(
            p.tick(t0 + ms(6000), &r),
            switch("Numpad"),
            "decided once when Ready"
        );
        assert_eq!(p.tick(t0 + ms(6100), &r), None);
    }

    #[test]
    fn not_found_is_not_retried() {
        let t0 = Instant::now();
        let mut r = rules();
        r.add(AppMatch::NameContains("Zoom".into()), "Numpd");
        let mut p = ready(t0);
        p.on_app(ActiveApp::new(Some("us.zoom.xos"), "zoom.us"), t0);
        assert_eq!(p.tick(t0 + ms(150), &r), switch("Numpd"));
        let e = p.on_result("Numpd", SwitchResult::NotFound, t0 + ms(160));
        assert_eq!(
            e,
            Some(Event::NotOnDevice {
                profile: "Numpd".into(),
                rule: Some(3)
            })
        );
        assert_eq!(p.next_deadline(), None);
    }

    #[test]
    fn pause_resume_unplug_and_give_up() {
        let t0 = Instant::now();
        let r = rules();
        let mut p = ready(t0);
        p.set_active(false, t0);
        p.on_app(ghostty(), t0);
        assert_eq!(p.tick(t0 + ms(200), &r), None, "paused");
        p.set_active(true, t0 + ms(1000));
        assert_eq!(
            p.tick(t0 + ms(1000), &r),
            switch("Numpad"),
            "resume decides for the app in front"
        );

        // Unplugged while waiting to retry: quietly dropped.
        p.on_result("Numpad", SwitchResult::Busy, t0 + ms(1000));
        p.set_device_usable(false, t0 + ms(1200));
        assert_eq!(p.next_deadline(), None);

        // 30 s of BUSY gives up once.
        let mut p = ready(t0);
        p.on_app(ghostty(), t0);
        let mut now = t0 + ms(150);
        let mut gave_up = 0;
        for _ in 0..40 {
            match p.tick(now, &r) {
                Some(Action::Switch { target }) => {
                    if let Some(Event::GaveUp { .. }) =
                        p.on_result(&target, SwitchResult::Busy, now)
                    {
                        gave_up += 1;
                    }
                }
                None => {}
            }
            match p.next_deadline() {
                Some(t) => now = t,
                None => break,
            }
        }
        assert_eq!(gave_up, 1);
        assert!(now.saturating_duration_since(t0) <= Duration::from_secs(31));
    }

    #[test]
    fn fallback_stay_sends_nothing() {
        let t0 = Instant::now();
        let r = rules();
        let mut p = ready(t0);
        p.on_app(ActiveApp::new(Some("com.apple.finder"), "Finder"), t0);
        assert_eq!(p.tick(t0 + ms(150), &r), None);
        assert_eq!(p.next_deadline(), None);
    }
}
