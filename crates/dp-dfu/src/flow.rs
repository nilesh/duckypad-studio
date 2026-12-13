//! The guided firmware update as a state machine (DPS-134). The app feeds it
//! events (results of work it started, the user's choices, what it sees on
//! USB) and carries out the effects it returns. Nothing here does I/O.
//!
//! Steps, as on the Firmware artboard: 1 check the file, 2 back up the card,
//! 3 put the duckyPad in DFU mode, 4 confirm and flash, 5 reset and reconnect,
//! 6 recompile profiles if the version changed.

use crate::flash::{Outcome, Progress};
use crate::post::{self, Recompile};
use crate::version::Version;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    CheckFile,
    Backup,
    EnterDfu,
    Flash,
    Reconnect,
    Recompile,
}

impl Step {
    pub const ALL: [Step; 6] = [
        Step::CheckFile,
        Step::Backup,
        Step::EnterDfu,
        Step::Flash,
        Step::Reconnect,
        Step::Recompile,
    ];

    /// 1 to 6.
    pub fn number(self) -> usize {
        Step::ALL.iter().position(|s| *s == self).unwrap_or(0) + 1
    }

    /// Short label for the "Next:" line.
    pub fn label(self) -> &'static str {
        match self {
            Step::CheckFile => "check the file",
            Step::Backup => "back up the card",
            Step::EnterDfu => "put the duckyPad in DFU mode",
            Step::Flash => "confirm and flash",
            Step::Reconnect => "reset and reconnect",
            Step::Recompile => "recompile profiles if the version changed",
        }
    }
}

/// What the flow knows about the checked file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageInfo {
    pub version: Version,
    pub name: String,
    /// `62,797 bytes, DfuSe, CRC OK`.
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Idle,
    /// Work for this step is under way (or, for EnterDfu and Reconnect,
    /// waiting for the device).
    Working(Step),
    /// The bootloader is connected; waiting for the user to press Flash.
    Confirm,
    Flashing(Option<Progress>),
    /// The new firmware runs; offering Recompile and save.
    AskRecompile,
    Done,
    Failed {
        at: Step,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Start with the duckyPad's serial and running version.
    Start {
        serial: String,
        running: Version,
    },
    FileChecked(Result<ImageInfo, String>),
    BackedUp(Result<(), String>),
    /// Result of a USB scan: STM32 bootloaders seen, and whether the duckyPad
    /// is still connected as a keyboard.
    Bootloaders {
        count: usize,
        duckypad_on_hid: bool,
    },
    FlashPressed,
    FlashProgress(Progress),
    Flashed(Result<Outcome, String>),
    /// A duckyPad seen on HID after the flash: serial and version.
    DeviceSeen {
        serial: String,
        version: Version,
    },
    ReconnectTimedOut,
    RecompileChosen,
    RecompileSkipped,
    Cancel,
    Retry,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Load or download the file and run the image checks.
    CheckFile,
    /// Read the card and keep a backup (`read_card`, reason `before-firmware`).
    BackUp,
    /// Pause auto-switch for the duration of the flow.
    PauseAutoSwitch,
    ResumeAutoSwitch,
    /// Scan USB for bootloaders every 500 ms.
    WatchBootloader,
    StopWatching,
    /// Open the bootloader and flash the checked image.
    Flash,
    /// Watch for the duckyPad on HID and start the reconnect timer.
    WaitForDevice,
    /// Read the card, recompile every key and open the Save review.
    OpenRecompile,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flow {
    pub phase: Phase,
    pub serial: String,
    pub before: Option<Version>,
    pub image: Option<ImageInfo>,
    /// Lines for "Done: …".
    pub done: Vec<String>,
    /// A hint under the current step (two bootloaders, still on HID, press RESET…).
    pub hint: Option<String>,
}

impl Default for Flow {
    fn default() -> Self {
        Flow::new()
    }
}

impl Flow {
    pub fn new() -> Flow {
        Flow {
            phase: Phase::Idle,
            serial: String::new(),
            before: None,
            image: None,
            done: Vec::new(),
            hint: None,
        }
    }

    /// The step shown as current, if the flow is running.
    pub fn step(&self) -> Option<Step> {
        match &self.phase {
            Phase::Idle | Phase::Done => None,
            Phase::Working(s) => Some(*s),
            Phase::Confirm | Phase::Flashing(_) => Some(Step::Flash),
            Phase::AskRecompile => Some(Step::Recompile),
            Phase::Failed { at, .. } => Some(*at),
        }
    }

    pub fn is_running(&self) -> bool {
        !matches!(self.phase, Phase::Idle | Phase::Done)
    }

    /// Cancel is offered until Flash is pressed, and after failures that left
    /// the duckyPad's firmware untouched or already running.
    pub fn can_cancel(&self) -> bool {
        match &self.phase {
            Phase::Working(s) => matches!(s, Step::CheckFile | Step::Backup | Step::EnterDfu),
            Phase::Confirm => true,
            Phase::Failed { at, .. } => *at != Step::Flash,
            _ => false,
        }
    }

    pub fn can_retry(&self) -> bool {
        matches!(self.phase, Phase::Failed { .. })
    }

    /// `Re-flashing 3.0.4` or `Updating to 3.0.5`.
    pub fn headline(&self) -> String {
        match (&self.image, self.before) {
            (Some(i), Some(b)) if i.version == b => format!("Re-flashing {}", i.version),
            (Some(i), _) => format!("Updating to {}", i.version),
            (None, _) => "Updating firmware".into(),
        }
    }

    /// Steps after the current one, for "Next: …".
    pub fn next_steps(&self) -> Vec<Step> {
        match self.step() {
            Some(s) => Step::ALL
                .iter()
                .copied()
                .filter(|x| x.number() > s.number())
                .collect(),
            None => Vec::new(),
        }
    }

    fn fail(&mut self, at: Step, reason: String) -> Vec<Effect> {
        tracing::info!(target: "dfu.flow.step", step = ?at, failed = %reason);
        self.phase = Phase::Failed { at, reason };
        self.hint = None;
        vec![]
    }

    fn go(&mut self, phase: Phase) {
        tracing::info!(target: "dfu.flow.step", phase = ?phase);
        self.phase = phase;
        self.hint = None;
    }

    /// Feeds one event; returns what the app must do. Events that do not fit
    /// the current phase are ignored.
    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        use Effect as E;
        match (self.phase.clone(), event) {
            (Phase::Idle | Phase::Done, Event::Start { serial, running }) => {
                *self = Flow {
                    serial,
                    before: Some(running),
                    ..Flow::new()
                };
                self.go(Phase::Working(Step::CheckFile));
                vec![E::PauseAutoSwitch, E::CheckFile]
            }
            (Phase::Working(Step::CheckFile), Event::FileChecked(r)) => match r {
                Ok(info) => {
                    self.done.push(format!("file checked ({})", info.summary));
                    self.image = Some(info);
                    self.go(Phase::Working(Step::Backup));
                    vec![E::BackUp]
                }
                Err(reason) => self.fail(Step::CheckFile, reason),
            },
            (Phase::Working(Step::Backup), Event::BackedUp(r)) => match r {
                Ok(()) => {
                    self.done.push("card backed up".into());
                    self.go(Phase::Working(Step::EnterDfu));
                    vec![E::WatchBootloader]
                }
                Err(reason) => self.fail(Step::Backup, reason),
            },
            (
                Phase::Working(Step::EnterDfu),
                Event::Bootloaders {
                    count,
                    duckypad_on_hid,
                },
            ) => {
                match (count, duckypad_on_hid) {
                    (1, false) => {
                        self.go(Phase::Confirm);
                    }
                    (n, _) if n > 1 => {
                        self.hint = Some(format!(
                            "{n} devices in DFU mode are connected. Unplug all but the duckyPad."
                        ));
                    }
                    (_, true) => {
                        self.hint = Some(
                            "The duckyPad is still connected normally. Unplug it, hold the DFU button, plug it back in, then release the button."
                                .into(),
                        );
                    }
                    _ => self.hint = None,
                }
                vec![]
            }
            (Phase::Confirm, Event::Bootloaders { count, .. }) => {
                if count != 1 {
                    self.go(Phase::Working(Step::EnterDfu));
                    self.hint = Some(if count == 0 {
                        "The duckyPad left DFU mode. Put it in DFU mode again.".into()
                    } else {
                        format!(
                            "{count} devices in DFU mode are connected. Unplug all but the duckyPad."
                        )
                    });
                }
                vec![]
            }
            (Phase::Confirm, Event::FlashPressed) => {
                self.go(Phase::Flashing(None));
                vec![E::StopWatching, E::Flash]
            }
            (Phase::Flashing(_), Event::FlashProgress(p)) => {
                self.phase = Phase::Flashing(Some(p));
                vec![]
            }
            (Phase::Flashing(_), Event::Flashed(r)) => match r {
                Ok(outcome) => {
                    self.done.push("firmware written".into());
                    self.go(Phase::Working(Step::Reconnect));
                    if outcome == Outcome::StayedInBootloader {
                        self.hint = Some(reset_hint());
                    }
                    vec![E::WaitForDevice]
                }
                Err(reason) => self.fail(Step::Flash, reason),
            },
            (Phase::Working(Step::Reconnect), Event::ReconnectTimedOut) => {
                self.hint = Some(reset_hint());
                vec![]
            }
            (Phase::Working(Step::Reconnect), Event::DeviceSeen { serial, version }) => {
                let Some(image) = self.image.clone() else {
                    return vec![];
                };
                if serial != self.serial {
                    self.hint = Some(format!(
                        "Another duckyPad ({serial}) is connected. Connect the one being updated ({}).",
                        self.serial
                    ));
                    return vec![];
                }
                if version != image.version {
                    return self.fail(
                        Step::Reconnect,
                        format!(
                            "The duckyPad reports firmware {version}, not {}. Flash it again.",
                            image.version
                        ),
                    );
                }
                self.done.push(format!("firmware {version} is running"));
                match post::recompile_advice(self.before, version) {
                    Recompile::Recommended => {
                        self.go(Phase::AskRecompile);
                        vec![]
                    }
                    Recompile::NotNeeded => {
                        self.go(Phase::Done);
                        vec![E::ResumeAutoSwitch]
                    }
                }
            }
            (Phase::AskRecompile, Event::RecompileChosen) => {
                self.go(Phase::Done);
                vec![E::ResumeAutoSwitch, E::OpenRecompile]
            }
            (Phase::AskRecompile, Event::RecompileSkipped) => {
                self.go(Phase::Done);
                vec![E::ResumeAutoSwitch]
            }
            (_, Event::Cancel) if self.can_cancel() => {
                self.go(Phase::Idle);
                vec![E::StopWatching, E::ResumeAutoSwitch]
            }
            (Phase::Failed { at, .. }, Event::Retry) => match at {
                Step::CheckFile => {
                    self.go(Phase::Working(Step::CheckFile));
                    vec![E::CheckFile]
                }
                Step::Backup => {
                    self.go(Phase::Working(Step::Backup));
                    vec![E::BackUp]
                }
                // The bootloader is in ROM: after a failed flash the duckyPad
                // is still in, or can re-enter, DFU mode.
                Step::EnterDfu | Step::Flash | Step::Reconnect | Step::Recompile => {
                    self.go(Phase::Working(Step::EnterDfu));
                    vec![E::WatchBootloader]
                }
            },
            (Phase::Done, Event::Close) => {
                self.go(Phase::Idle);
                vec![]
            }
            _ => vec![],
        }
    }
}

fn reset_hint() -> String {
    "If the duckyPad's screen stays off, press RESET on the board, or unplug it and plug it back in.".into()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn v(major: u8, minor: u8, patch: u8) -> Version {
        Version {
            major,
            minor,
            patch,
        }
    }

    fn info(version: Version) -> ImageInfo {
        ImageInfo {
            version,
            name: format!("duckypad_v{version}.dfu"),
            summary: "62,797 bytes, DfuSe, CRC OK".into(),
        }
    }

    /// A flow at step 3 (waiting for DFU mode) re-flashing 3.0.4.
    fn at_enter_dfu() -> Flow {
        let mut f = Flow::new();
        f.handle(Event::Start {
            serial: "16604A78".into(),
            running: v(3, 0, 4),
        });
        f.handle(Event::FileChecked(Ok(info(v(3, 0, 4)))));
        f.handle(Event::BackedUp(Ok(())));
        f
    }

    fn at_confirm() -> Flow {
        let mut f = at_enter_dfu();
        f.handle(Event::Bootloaders {
            count: 1,
            duckypad_on_hid: false,
        });
        f
    }

    #[test]
    fn happy_path_to_dfu_wait() {
        let mut f = Flow::new();
        assert_eq!(
            f.handle(Event::Start {
                serial: "16604A78".into(),
                running: v(3, 0, 4)
            }),
            vec![Effect::PauseAutoSwitch, Effect::CheckFile]
        );
        assert_eq!(f.step(), Some(Step::CheckFile));
        assert_eq!(
            f.handle(Event::FileChecked(Ok(info(v(3, 0, 4))))),
            vec![Effect::BackUp]
        );
        assert_eq!(
            f.handle(Event::BackedUp(Ok(()))),
            vec![Effect::WatchBootloader]
        );
        assert_eq!(f.step(), Some(Step::EnterDfu));
        assert_eq!(f.step().unwrap().number(), 3);
        assert_eq!(f.headline(), "Re-flashing 3.0.4");
        assert_eq!(
            f.done,
            vec![
                "file checked (62,797 bytes, DfuSe, CRC OK)",
                "card backed up"
            ]
        );
        let next: Vec<&str> = f.next_steps().iter().map(|s| s.label()).collect();
        assert_eq!(
            next,
            vec![
                "confirm and flash",
                "reset and reconnect",
                "recompile profiles if the version changed"
            ]
        );
        // Nothing seen yet: keep waiting.
        assert!(
            f.handle(Event::Bootloaders {
                count: 0,
                duckypad_on_hid: false
            })
            .is_empty()
        );
        assert_eq!(f.phase, Phase::Working(Step::EnterDfu));
    }

    #[test]
    fn full_reflash_ends_without_recompile() {
        let mut f = at_confirm();
        assert_eq!(
            f.handle(Event::FlashPressed),
            vec![Effect::StopWatching, Effect::Flash]
        );
        f.handle(Event::FlashProgress(Progress::Writing {
            done: 2048,
            total: 62_488,
        }));
        assert_eq!(
            f.phase,
            Phase::Flashing(Some(Progress::Writing {
                done: 2048,
                total: 62_488
            }))
        );
        assert_eq!(
            f.handle(Event::Flashed(Ok(Outcome::Left))),
            vec![Effect::WaitForDevice]
        );
        assert_eq!(f.step(), Some(Step::Reconnect));
        assert_eq!(f.hint, None);
        assert_eq!(
            f.handle(Event::DeviceSeen {
                serial: "16604A78".into(),
                version: v(3, 0, 4)
            }),
            vec![Effect::ResumeAutoSwitch]
        );
        assert_eq!(f.phase, Phase::Done);
        assert_eq!(f.done.last().unwrap(), "firmware 3.0.4 is running");
        assert!(f.handle(Event::Close).is_empty());
        assert_eq!(f.phase, Phase::Idle);
    }

    #[test]
    fn update_offers_recompile() {
        let mut f = Flow::new();
        f.handle(Event::Start {
            serial: "16604A78".into(),
            running: v(3, 0, 3),
        });
        f.handle(Event::FileChecked(Ok(info(v(3, 0, 4)))));
        assert_eq!(f.headline(), "Updating to 3.0.4");
        f.handle(Event::BackedUp(Ok(())));
        f.handle(Event::Bootloaders {
            count: 1,
            duckypad_on_hid: false,
        });
        f.handle(Event::FlashPressed);
        f.handle(Event::Flashed(Ok(Outcome::Left)));
        assert!(
            f.handle(Event::DeviceSeen {
                serial: "16604A78".into(),
                version: v(3, 0, 4)
            })
            .is_empty()
        );
        assert_eq!(f.phase, Phase::AskRecompile);
        assert_eq!(f.step().unwrap().number(), 6);
        assert_eq!(
            f.handle(Event::RecompileChosen),
            vec![Effect::ResumeAutoSwitch, Effect::OpenRecompile]
        );
        assert_eq!(f.phase, Phase::Done);

        let mut g = f.clone();
        g.phase = Phase::AskRecompile;
        assert_eq!(
            g.handle(Event::RecompileSkipped),
            vec![Effect::ResumeAutoSwitch]
        );
    }

    #[test]
    fn nothing_flashes_before_confirm() {
        let mut f = Flow::new();
        // FlashPressed in every phase before Confirm does nothing.
        let check = |f: &mut Flow| {
            let before = f.clone();
            assert!(f.handle(Event::FlashPressed).is_empty(), "{:?}", f.phase);
            assert_eq!(*f, before);
        };
        check(&mut f);
        f.handle(Event::Start {
            serial: "S".into(),
            running: v(3, 0, 4),
        });
        check(&mut f);
        f.handle(Event::FileChecked(Ok(info(v(3, 0, 4)))));
        check(&mut f);
        f.handle(Event::BackedUp(Ok(())));
        check(&mut f);
        // A flash result that arrives out of turn is ignored too.
        assert!(f.handle(Event::Flashed(Ok(Outcome::Left))).is_empty());
        assert_eq!(f.phase, Phase::Working(Step::EnterDfu));
        // Only Confirm + FlashPressed flashes, and only once.
        f.handle(Event::Bootloaders {
            count: 1,
            duckypad_on_hid: false,
        });
        assert_eq!(
            f.handle(Event::FlashPressed),
            vec![Effect::StopWatching, Effect::Flash]
        );
        assert!(f.handle(Event::FlashPressed).is_empty());
    }

    #[test]
    fn failure_offers_retry_not_cancel() {
        let mut f = at_confirm();
        f.handle(Event::FlashPressed);
        assert!(!f.can_cancel(), "no cancel while flashing");
        assert!(f.handle(Event::Cancel).is_empty());
        f.handle(Event::Flashed(Err(
            "The duckyPad disconnected after 20,480 bytes.".into(),
        )));
        assert!(matches!(
            f.phase,
            Phase::Failed {
                at: Step::Flash,
                ..
            }
        ));
        assert!(f.can_retry());
        assert!(!f.can_cancel());
        assert!(f.handle(Event::Cancel).is_empty());
        // Retry goes back to waiting for DFU mode; the bootloader is in ROM.
        assert_eq!(f.handle(Event::Retry), vec![Effect::WatchBootloader]);
        assert_eq!(f.phase, Phase::Working(Step::EnterDfu));
        f.handle(Event::Bootloaders {
            count: 1,
            duckypad_on_hid: false,
        });
        assert_eq!(f.phase, Phase::Confirm);
    }

    #[test]
    fn cancel_and_retry_before_flashing() {
        {
            let mut f = Flow::new();
            f.handle(Event::Start {
                serial: "S".into(),
                running: v(3, 0, 4),
            });
            f.handle(Event::FileChecked(Err("damaged".into())));
            assert_eq!(
                f.phase,
                Phase::Failed {
                    at: Step::CheckFile,
                    reason: "damaged".into()
                }
            );
            assert!(f.can_cancel() && f.can_retry());
            assert_eq!(f.handle(Event::Retry), vec![Effect::CheckFile]);
            assert_eq!(
                f.handle(Event::Cancel),
                vec![Effect::StopWatching, Effect::ResumeAutoSwitch]
            );
            assert_eq!(f.phase, Phase::Idle);
        }
        let mut f = Flow::new();
        f.handle(Event::Start {
            serial: "S".into(),
            running: v(3, 0, 4),
        });
        f.handle(Event::FileChecked(Ok(info(v(3, 0, 4)))));
        f.handle(Event::BackedUp(Err("The duckyPad is busy.".into())));
        assert_eq!(f.step(), Some(Step::Backup));
        assert_eq!(f.handle(Event::Retry), vec![Effect::BackUp]);
        // Cancel while waiting for DFU mode and at Confirm.
        let mut f = at_enter_dfu();
        assert_eq!(
            f.handle(Event::Cancel),
            vec![Effect::StopWatching, Effect::ResumeAutoSwitch]
        );
        let mut f = at_confirm();
        assert!(f.can_cancel());
        assert_eq!(
            f.handle(Event::Cancel),
            vec![Effect::StopWatching, Effect::ResumeAutoSwitch]
        );
    }

    #[test]
    fn edge_cases() {
        // Two bootloaders: stay with a hint.
        let mut f = at_enter_dfu();
        f.handle(Event::Bootloaders {
            count: 2,
            duckypad_on_hid: false,
        });
        assert_eq!(f.phase, Phase::Working(Step::EnterDfu));
        assert!(
            f.hint
                .as_deref()
                .unwrap()
                .starts_with("2 devices in DFU mode")
        );
        // Still on HID: hint to unplug and hold DFU.
        f.handle(Event::Bootloaders {
            count: 0,
            duckypad_on_hid: true,
        });
        assert!(f.hint.as_deref().unwrap().contains("hold the DFU button"));
        // A bootloader while the duckyPad is also on HID is not trusted.
        f.handle(Event::Bootloaders {
            count: 1,
            duckypad_on_hid: true,
        });
        assert_eq!(f.phase, Phase::Working(Step::EnterDfu));
        // Unplugged at Confirm: back to waiting.
        let mut f = at_confirm();
        f.handle(Event::Bootloaders {
            count: 0,
            duckypad_on_hid: false,
        });
        assert_eq!(f.phase, Phase::Working(Step::EnterDfu));
        assert!(f.hint.as_deref().unwrap().contains("left DFU mode"));
    }

    #[test]
    fn reconnect_cases() {
        let flashed = |outcome| {
            let mut f = at_confirm();
            f.handle(Event::FlashPressed);
            f.handle(Event::Flashed(Ok(outcome)));
            f
        };
        // Stayed in the bootloader: RESET hint at once.
        let f = flashed(Outcome::StayedInBootloader);
        assert!(f.hint.as_deref().unwrap().contains("press RESET"));
        // Timed out: RESET hint, still waiting.
        let mut f = flashed(Outcome::Left);
        f.handle(Event::ReconnectTimedOut);
        assert_eq!(f.phase, Phase::Working(Step::Reconnect));
        assert!(f.hint.is_some());
        // Another duckyPad: ignored with a hint.
        assert!(
            f.handle(Event::DeviceSeen {
                serial: "OTHER".into(),
                version: v(3, 0, 4)
            })
            .is_empty()
        );
        assert_eq!(f.phase, Phase::Working(Step::Reconnect));
        assert!(f.hint.as_deref().unwrap().contains("OTHER"));
        // Wrong version: failed, retry re-flashes, cancel allowed.
        f.handle(Event::DeviceSeen {
            serial: "16604A78".into(),
            version: v(3, 0, 3),
        });
        assert!(
            matches!(&f.phase, Phase::Failed { at: Step::Reconnect, reason } if reason.contains("3.0.3"))
        );
        assert!(f.can_cancel());
        assert_eq!(f.handle(Event::Retry), vec![Effect::WatchBootloader]);
    }

    #[test]
    fn start_only_when_idle_or_done() {
        let mut f = at_confirm();
        let before = f.clone();
        assert!(
            f.handle(Event::Start {
                serial: "X".into(),
                running: v(3, 0, 0)
            })
            .is_empty()
        );
        assert_eq!(f, before);
        let mut f = Flow {
            phase: Phase::Done,
            ..Flow::new()
        };
        assert_eq!(
            f.handle(Event::Start {
                serial: "X".into(),
                running: v(3, 0, 0)
            })
            .len(),
            2
        );
        assert!(f.done.is_empty(), "a new run starts clean");
    }
}
