//! Auto-switcher logic for duckyPad Studio (goal 2, epic E9).
//!
//! UI-free and device-free: the app feeds in the app in front and the
//! device's state, and sends the commands this crate decides on.
//!
//! - [`rules`]: rules, matching and the decision for an app (DPS-110).
//! - [`store`]: `autoswitch.json` in the app's support folder (DPS-110).
//! - [`import`]: rules from the official autoswitcher's `config.txt` (DPS-114).

pub mod import;
pub mod rules;
pub mod store;

pub use rules::{ActiveApp, AppMatch, Decision, Fallback, Rule, RuleId, RuleIssue, RuleSet};
