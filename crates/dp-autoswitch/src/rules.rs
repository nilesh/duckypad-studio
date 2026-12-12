//! Rules and matching (DPS-110).
//!
//! Matching follows the official autoswitcher where it overlaps
//! (`duckypad_autoprofile.py` at 4908a1c, `update_current_app_and_title`):
//! case-insensitive substring on the app name, empty means any app, first
//! enabled match from the top wins. Matching by bundle ID is added so a rule
//! survives an app being renamed or localised.

use serde::{Deserialize, Serialize};

/// Stable identifier of a rule within a rule set.
pub type RuleId = u32;

/// The app that has just come to the front.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveApp {
    /// `NSRunningApplication.bundleIdentifier`; some processes have none.
    pub bundle_id: Option<String>,
    /// Localised name, or the executable name when there is none.
    pub name: String,
}

impl ActiveApp {
    pub fn new(bundle_id: Option<&str>, name: &str) -> Self {
        Self {
            bundle_id: bundle_id.map(str::to_owned),
            name: name.to_owned(),
        }
    }
}

/// How a rule recognises an app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppMatch {
    /// Equal bundle ID, ignoring ASCII case.
    BundleId(String),
    /// The app's name contains this text, ignoring case. Empty matches any app.
    NameContains(String),
    /// Every app.
    Any,
}

impl AppMatch {
    pub fn matches(&self, app: &ActiveApp) -> bool {
        match self {
            AppMatch::BundleId(id) => app
                .bundle_id
                .as_deref()
                .is_some_and(|b| b.eq_ignore_ascii_case(id)),
            AppMatch::NameContains(text) => {
                // Python's `str.lower()` in the official switcher: Unicode lower case.
                text.is_empty() || app.name.to_lowercase().contains(&text.to_lowercase())
            }
            AppMatch::Any => true,
        }
    }

    /// True when the rule would match every app.
    pub fn is_any(&self) -> bool {
        match self {
            AppMatch::NameContains(text) => text.is_empty(),
            AppMatch::Any => true,
            AppMatch::BundleId(_) => false,
        }
    }
}

/// One rule: when `app` is in front, switch the duckyPad to `target`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub id: RuleId,
    pub enabled: bool,
    pub app: AppMatch,
    /// Window-title condition, kept for DPS-115. A rule with one never
    /// matches until window-title rules exist.
    #[serde(default)]
    pub window_title: Option<String>,
    /// Profile name, exactly as the firmware compares it (`strcmp`, firmware
    /// 3.0.4 `hid_task.c` `parse_hid_goto_profile_by_name`).
    pub target: String,
}

impl Rule {
    fn has_window_title(&self) -> bool {
        self.window_title.as_deref().is_some_and(|t| !t.is_empty())
    }

    /// Same condition and target, ignoring `id` and `enabled`.
    pub fn same_as(&self, other: &Rule) -> bool {
        self.app == other.app
            && self.window_title.as_deref().unwrap_or("")
                == other.window_title.as_deref().unwrap_or("")
            && self.target == other.target
    }
}

/// What to do when no rule matches.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fallback {
    /// Leave the duckyPad on its current profile.
    #[default]
    Stay,
    /// Switch to this profile.
    Switch(String),
}

/// The whole configuration: on/off, ordered rules and the fallback.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RuleSet {
    /// Auto-switch on or off. Off until the user turns it on.
    pub enabled: bool,
    #[serde(default)]
    pub fallback: Fallback,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

/// The result of deciding for one app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    /// Profile to switch to, or none to stay.
    pub target: Option<String>,
    /// The rule that matched; none when the fallback decided.
    pub rule: Option<RuleId>,
}

/// Something the screen should flag on a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleIssue {
    /// The target is not among the duckyPad's profile names.
    NotOnDevice,
    /// The rule has a window-title condition, which is not used yet (DPS-115).
    NeedsWindowTitles,
    /// The rule matches every app.
    MatchesEveryApp,
}

impl RuleSet {
    /// First enabled match from the top, else the fallback. Ignores `enabled`
    /// on the set: the caller decides whether switching is on.
    pub fn decide(&self, app: &ActiveApp) -> Decision {
        let hit = self
            .rules
            .iter()
            .filter(|r| r.enabled && !r.target.is_empty() && !r.has_window_title())
            .find(|r| r.app.matches(app));
        match hit {
            Some(rule) => Decision {
                target: Some(rule.target.clone()),
                rule: Some(rule.id),
            },
            None => Decision {
                target: match &self.fallback {
                    Fallback::Stay => None,
                    Fallback::Switch(name) => Some(name.clone()),
                },
                rule: None,
            },
        }
    }

    /// Issues per rule, given the duckyPad's profile names from the last read.
    /// With no read yet (`profiles` empty), targets are not checked.
    pub fn issues(&self, profiles: &[String]) -> Vec<(RuleId, RuleIssue)> {
        let mut out = Vec::new();
        for rule in &self.rules {
            if !profiles.is_empty() && !profiles.iter().any(|p| p == &rule.target) {
                out.push((rule.id, RuleIssue::NotOnDevice));
            }
            if rule.has_window_title() {
                out.push((rule.id, RuleIssue::NeedsWindowTitles));
            } else if rule.app.is_any() {
                out.push((rule.id, RuleIssue::MatchesEveryApp));
            }
        }
        out
    }

    /// The id for a new rule.
    pub fn next_id(&self) -> RuleId {
        self.rules
            .iter()
            .map(|r| r.id)
            .max()
            .map_or(1, |m| m.saturating_add(1))
    }

    /// Adds a rule at the end and returns its id.
    pub fn add(&mut self, app: AppMatch, target: &str) -> RuleId {
        let id = self.next_id();
        self.rules.push(Rule {
            id,
            enabled: true,
            app,
            window_title: None,
            target: target.to_owned(),
        });
        id
    }

    /// Moves a rule one place up (towards first). Returns false at the top or if missing.
    pub fn move_up(&mut self, id: RuleId) -> bool {
        match self.rules.iter().position(|r| r.id == id) {
            Some(i) if i > 0 => {
                self.rules.swap(i, i - 1);
                true
            }
            _ => false,
        }
    }

    /// Moves a rule one place down. Returns false at the bottom or if missing.
    pub fn move_down(&mut self, id: RuleId) -> bool {
        match self.rules.iter().position(|r| r.id == id) {
            Some(i) if i + 1 < self.rules.len() => {
                self.rules.swap(i, i + 1);
                true
            }
            _ => false,
        }
    }

    /// Removes a rule. Returns false if missing.
    pub fn remove(&mut self, id: RuleId) -> bool {
        let before = self.rules.len();
        self.rules.retain(|r| r.id != id);
        self.rules.len() != before
    }

    pub fn rule_mut(&mut self, id: RuleId) -> Option<&mut Rule> {
        self.rules.iter_mut().find(|r| r.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set() -> RuleSet {
        let mut s = RuleSet::default();
        s.add(AppMatch::BundleId("com.apple.Safari".into()), "Browser");
        s.add(AppMatch::NameContains("ghostty".into()), "Numpad");
        s
    }

    #[test]
    fn bundle_then_name() {
        let s = set();
        let d = s.decide(&ActiveApp::new(Some("com.mitchellh.ghostty"), "Ghostty"));
        assert_eq!(
            d,
            Decision {
                target: Some("Numpad".into()),
                rule: Some(2)
            }
        );
        let d = s.decide(&ActiveApp::new(Some("COM.APPLE.SAFARI"), "Safari"));
        assert_eq!(d.target.as_deref(), Some("Browser"));
        assert_eq!(d.rule, Some(1));
    }

    #[test]
    fn disabled_rules_are_skipped() {
        let mut s = set();
        if let Some(r) = s.rule_mut(1) {
            r.enabled = false;
        }
        let d = s.decide(&ActiveApp::new(Some("com.apple.Safari"), "Safari"));
        assert_eq!(
            d,
            Decision {
                target: None,
                rule: None
            }
        );
    }

    #[test]
    fn first_match_wins() {
        let mut s = set();
        s.add(AppMatch::NameContains("Ghost".into()), "MacOS");
        let d = s.decide(&ActiveApp::new(None, "Ghostty"));
        assert_eq!(d.rule, Some(2));
        assert!(s.move_down(2));
        let d = s.decide(&ActiveApp::new(None, "Ghostty"));
        assert_eq!(d.target.as_deref(), Some("MacOS"));
    }

    #[test]
    fn fallback_switch() {
        let mut s = set();
        s.fallback = Fallback::Switch("MacOS".into());
        let d = s.decide(&ActiveApp::new(Some("com.apple.dt.Xcode"), "Xcode"));
        assert_eq!(
            d,
            Decision {
                target: Some("MacOS".into()),
                rule: None
            }
        );
    }

    #[test]
    fn name_match_ignores_case_and_empty_matches_all() {
        let any = AppMatch::NameContains(String::new());
        assert!(any.matches(&ActiveApp::new(None, "Finder")));
        assert!(any.is_any());
        // Unicode lower case, as Python's str.lower().
        assert!(
            AppMatch::NameContains("ÉDITEUR".into()).matches(&ActiveApp::new(None, "Mon éditeur"))
        );
        assert!(
            !AppMatch::BundleId("com.apple.Safari".into()).matches(&ActiveApp::new(None, "Safari"))
        );
    }

    #[test]
    fn title_rules_wait_for_dps115() {
        let mut s = RuleSet::default();
        let id = s.add(AppMatch::NameContains("Chrome".into()), "Browser");
        if let Some(r) = s.rule_mut(id) {
            r.window_title = Some("Figma".into());
        }
        let d = s.decide(&ActiveApp::new(Some("com.google.Chrome"), "Google Chrome"));
        assert_eq!(d.target, None);
        assert_eq!(s.issues(&[]), vec![(id, RuleIssue::NeedsWindowTitles)]);
    }

    #[test]
    fn issues_flag_targets_not_on_the_device() {
        let mut s = set();
        s.add(AppMatch::NameContains("zoom".into()), "numpad");
        let profiles: Vec<String> = ["MacOS", "Numpad", "Browser"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        // Case matters: the firmware uses strcmp.
        assert_eq!(s.issues(&profiles), vec![(3, RuleIssue::NotOnDevice)]);
    }

    #[test]
    fn ids_moves_and_removal() {
        let mut s = set();
        assert_eq!(s.next_id(), 3);
        assert!(!s.move_up(1));
        assert!(s.move_up(2));
        assert_eq!(s.rules.first().map(|r| r.id), Some(2));
        assert!(!s.move_down(1));
        assert!(s.remove(2));
        assert!(!s.remove(2));
        assert_eq!(s.next_id(), 2);
    }
}
