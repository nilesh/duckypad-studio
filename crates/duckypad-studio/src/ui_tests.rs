//! Headless UI tests: the real `Studio` view in a GPUI test window, over a
//! fake duckyPad holding the upstream sample profiles. They drive the same
//! entry points the buttons call and type through the real inputs.

use std::time::Duration;

use dp_device::{DeviceHandle, FakeConnector, Timing};
use dp_model::{Card, KeyId, ScriptKind};
use dp_proto::fake::FakeDuckyPad;
use dp_sync::BackupStore;
use gpui_kit::component::Root;
use gpui_kit::{AppContext as _, Entity, TestAppContext, VisualTestContext};

use crate::autoswitch::{AutoSwitch, AutoSwitchGlobal, Mode};
use crate::studio::Studio;
use dp_autoswitch::rules::AppMatch;
use dp_autoswitch::{ActiveApp, RuleIssue};

fn sample_card() -> Card {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../vendor/upstream/duckyPad/sample_profiles");
    let mut card = Card::from_dir(&root).unwrap();
    // A card saved by the configurator holds bytecode for every script.
    dp_sync::compile_card(&mut card).unwrap();
    card
}

struct Rig {
    studio: Entity<Studio>,
    device: FakeDuckyPad,
    _tmp: tempfile::TempDir,
}

fn open(cx: &mut TestAppContext) -> (Rig, &mut VisualTestContext) {
    open_with(cx, false)
}

/// With `auto`, the app-level auto-switcher is installed first, as `main`
/// does, with its rules file in the test's temporary folder.
fn open_with(cx: &mut TestAppContext, auto: bool) -> (Rig, &mut VisualTestContext) {
    cx.update(gpui_kit::init);
    let device = FakeDuckyPad::with_files(sample_card().into_files());
    let handle = DeviceHandle::spawn(Box::new(FakeConnector::new(device.clone())), Timing::fast());
    let tmp = tempfile::tempdir().unwrap();
    if auto {
        let path = tmp.path().join("autoswitch.json");
        let h = handle.clone();
        cx.update(|cx| {
            let a = cx.new(|cx| AutoSwitch::new(h, Some(path), cx));
            cx.set_global(AutoSwitchGlobal(a));
        });
    }
    let store = BackupStore::new(tmp.path());
    let mut studio = None;
    let (_root, vcx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Studio::with_device(handle, store, window, cx));
        studio = Some(view.clone());
        Root::new(view, window, cx)
    });
    let studio = studio.unwrap();
    (
        Rig {
            studio,
            device,
            _tmp: tmp,
        },
        vcx,
    )
}

/// Lets background work (device thread, compiles) finish.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..50 {
        cx.executor().advance_clock(Duration::from_millis(400));
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Waits for the read the app starts on its own when the duckyPad connects.
fn read(rig: &Rig, cx: &mut VisualTestContext) {
    settle(cx);
    for _ in 0..200 {
        settle(cx);
        if rig
            .studio
            .read_with(cx, |s, _| s.ws.is_loaded() && s.busy.is_none())
        {
            return;
        }
    }
    panic!("the card was not read");
}

#[gpui_kit::test]
fn reads_on_its_own_once_per_connection(cx: &mut TestAppContext) {
    let (rig, cx) = open(cx);
    read(&rig, cx);
    settle(cx);
    rig.studio.update(cx, |s, _| s.refresh_backups());
    rig.studio.read_with(cx, |s, _| {
        assert_eq!(s.backups.len(), 1, "one automatic read")
    });
}

#[gpui_kit::test]
fn reads_the_device_and_shows_the_first_profile(cx: &mut TestAppContext) {
    let (rig, cx) = open(cx);
    read(&rig, cx);
    rig.studio.read_with(cx, |s, _| {
        assert_eq!(s.ws.selected_profile(), Some("Welcome"));
        assert_eq!(s.ws.selected_key(), KeyId::new(1).ok());
        assert!(!s.ws.is_edited());
        assert!(s.status().can_write, "{:?}", s.status());
    });
}

#[gpui_kit::test]
fn typing_a_key_name_edits_and_keeps_seven_characters(cx: &mut TestAppContext) {
    let (rig, cx) = open(cx);
    read(&rig, cx);
    let key = KeyId::new(2).unwrap();
    rig.studio.update_in(cx, |s, window, cx| {
        s.select_key(key, window, cx);
        let input = s.name_input.clone();
        input.update(cx, |i, cx| {
            i.set_value("", window, cx);
            i.focus(window, cx);
        });
    });
    cx.simulate_input("Eightchr");
    settle(cx);
    rig.studio.read_with(cx, |s, cx| {
        assert!(s.ws.is_edited());
        assert_eq!(
            s.ws.config().unwrap().key_name(key).as_deref(),
            Some("Eightch")
        );
        assert_eq!(s.name_input.read(cx).value().as_ref(), "Eightch");
        assert!(s.ws.key_view(key).unwrap().edited);
    });
}

#[gpui_kit::test]
fn script_errors_show_after_the_compile_delay(cx: &mut TestAppContext) {
    let (rig, cx) = open(cx);
    read(&rig, cx);
    let key = KeyId::new(1).unwrap();
    rig.studio.update_in(cx, |s, window, cx| {
        s.select_key(key, window, cx);
        let ed = s.editor.clone();
        ed.update(cx, |e, cx| {
            e.set_value("", window, cx);
            e.focus(window, cx);
        });
    });
    cx.simulate_input("FOO 1");
    settle(cx);
    rig.studio.read_with(cx, |s, cx| {
        assert_eq!(s.ws.script(key, ScriptKind::Press).unwrap(), "FOO 1");
        let d = s.ws.diagnostic(key, ScriptKind::Press).unwrap();
        assert_eq!(d.error.as_ref().map(|e| e.0), Some(1), "{d:?}");
        let marks = s.editor.read(cx).diagnostics().map_or(0, |set| set.len());
        assert_eq!(marks, 1, "the error line is underlined");
    });
}

#[gpui_kit::test]
fn save_writes_only_the_edited_files(cx: &mut TestAppContext) {
    let (rig, cx) = open(cx);
    read(&rig, cx);
    let before = rig.device.state().files.clone();
    let key = KeyId::new(3).unwrap();
    rig.studio.update(cx, |s, cx| {
        s.ws.set_key_name(key, "Saved").unwrap();
        let prepared = s.ws.prepare_save().unwrap();
        let paths: Vec<String> = prepared
            .plan
            .ops
            .iter()
            .map(|o| o.path().to_string())
            .collect();
        assert_eq!(
            paths,
            vec!["/profile_Welcome/config.txt".to_string()],
            "{paths:?}"
        );
        s.run_save(prepared, cx);
    });
    for _ in 0..200 {
        settle(cx);
        if rig.studio.read_with(cx, |s, _| s.busy.is_none()) {
            break;
        }
    }
    let after = rig.device.state().files.clone();
    let changed: Vec<&String> = after
        .iter()
        .filter(|(p, b)| before.get(*p) != Some(*b))
        .map(|(p, _)| p)
        .collect();
    assert_eq!(changed, vec!["/profile_Welcome/config.txt"]);
    rig.studio.read_with(cx, |s, _| {
        assert!(
            !s.ws.is_edited(),
            "after a save the card as read is the saved card"
        );
        assert_eq!(
            s.ws.config().unwrap().key_name(key).as_deref(),
            Some("Saved")
        );
    });
}

#[gpui_kit::test]
fn save_stops_when_the_device_changed(cx: &mut TestAppContext) {
    let (rig, cx) = open(cx);
    read(&rig, cx);
    rig.studio.update(cx, |s, cx| {
        s.ws.set_key_name(KeyId::new(3).unwrap(), "Mine").unwrap();
        let prepared = s.ws.prepare_save().unwrap();
        // Someone edits the card after it was read.
        rig.device.state().files.insert(
            "/profile_Welcome/key5.txt".into(),
            b"STRING other\n".to_vec(),
        );
        s.run_save(prepared, cx);
    });
    for _ in 0..200 {
        settle(cx);
        if rig.studio.read_with(cx, |s, _| s.busy.is_none()) {
            break;
        }
    }
    let cfg = rig
        .device
        .state()
        .files
        .get("/profile_Welcome/config.txt")
        .cloned()
        .unwrap();
    assert!(
        !String::from_utf8_lossy(&cfg).contains("Mine"),
        "nothing was written"
    );
    rig.studio.read_with(cx, |s, _| {
        assert!(s.ws.is_edited(), "edits are kept for a second review");
        let base_key5 = s.ws.base().unwrap().file("/profile_Welcome/key5.txt");
        assert_eq!(
            base_key5,
            Some(b"STRING other\n".as_slice()),
            "rebased on the fresh read"
        );
    });
}

#[gpui_kit::test]
fn undo_puts_back_the_name_and_the_field(cx: &mut TestAppContext) {
    let (rig, cx) = open(cx);
    read(&rig, cx);
    let key = KeyId::new(2).unwrap();
    let before = rig
        .studio
        .read_with(cx, |s, _| s.ws.config().unwrap().key_name(key));
    rig.studio.update_in(cx, |s, window, cx| {
        s.select_key(key, window, cx);
        let input = s.name_input.clone();
        input.update(cx, |i, cx| {
            i.set_value("", window, cx);
            i.focus(window, cx);
        });
    });
    cx.simulate_input("Zoom");
    settle(cx);
    rig.studio.update_in(cx, |s, window, cx| s.undo(window, cx));
    settle(cx);
    rig.studio.read_with(cx, |s, cx| {
        assert!(!s.ws.is_edited());
        assert_eq!(s.ws.config().unwrap().key_name(key), before);
        assert_eq!(
            s.name_input.read(cx).value().as_ref(),
            before.as_deref().unwrap_or_default()
        );
        assert_eq!(s.ws.redo_label(), Some("key 2 name"));
    });
}

fn window_count(cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| cx.windows().len())
}

#[gpui_kit::test]
fn save_review_opens_its_own_window_and_cancel_closes_it(cx: &mut TestAppContext) {
    let (rig, cx) = open(cx);
    read(&rig, cx);
    assert_eq!(window_count(cx), 1);
    rig.studio.update_in(cx, |s, window, cx| {
        s.ws.set_key_name(KeyId::new(2).unwrap(), "Win").unwrap();
        s.save(window, cx);
    });
    settle(cx);
    assert_eq!(window_count(cx), 2);
    rig.studio.read_with(cx, |s, _| assert!(s.sheet.is_some()));
    rig.studio.update(cx, |s, cx| s.close_sheet(cx));
    settle(cx);
    assert_eq!(window_count(cx), 1);
    rig.studio.read_with(cx, |s, _| {
        assert!(s.sheet.is_none());
        assert!(s.ws.is_edited(), "cancel keeps the edits");
    });
}

#[gpui_kit::test]
fn backups_open_in_their_own_window_once(cx: &mut TestAppContext) {
    let (rig, cx) = open(cx);
    read(&rig, cx);
    rig.studio.update(cx, |s, cx| s.open_backups_window(cx));
    settle(cx);
    rig.studio.update(cx, |s, cx| s.open_backups_window(cx));
    settle(cx);
    assert_eq!(window_count(cx), 2);
    rig.studio.read_with(cx, |s, _| {
        assert_eq!(s.backups.len(), 1, "the read took one backup");
        let d = s
            .backup_detail
            .as_ref()
            .expect("the window computed the comparison");
        assert_eq!(d.changes.as_ref().unwrap().as_ref().unwrap().len(), 0);
    });
}

#[gpui_kit::test]
fn key_colour_menu_profile_colour_is_undoable(cx: &mut TestAppContext) {
    use crate::studio::{ColorTarget, Pop};
    let (rig, cx) = open(cx);
    read(&rig, cx);
    let key = KeyId::new(1).unwrap();
    rig.studio.update_in(cx, |s, window, cx| {
        s.select_key(key, window, cx);
        s.choose_color(
            ColorTarget::Key(key),
            Some(dp_model::Rgb(255, 0, 0)),
            window,
            cx,
        );
        s.toggle_popover(Pop::KeyColour, cx);
        s.choose_color(ColorTarget::Key(key), None, window, cx);
    });
    rig.studio.read_with(cx, |s, _| {
        assert_eq!(s.popover, None, "choosing closes the menu");
        assert_eq!(s.ws.config().unwrap().key_color(key), None);
        assert_eq!(s.ws.undo_label(), Some("key 1 colour"));
    });
    rig.studio.update_in(cx, |s, window, cx| s.undo(window, cx));
    rig.studio.read_with(cx, |s, _| {
        assert_eq!(
            s.ws.config().unwrap().key_color(key),
            Some(dp_model::Rgb(255, 0, 0))
        );
    });
}

#[gpui_kit::test]
fn editor_window_edits_reach_the_workspace(cx: &mut TestAppContext) {
    let (rig, cx) = open(cx);
    read(&rig, cx);
    let key = KeyId::new(1).unwrap();
    rig.studio.update_in(cx, |s, window, cx| {
        s.select_key(key, window, cx);
        s.open_script_window(cx);
    });
    settle(cx);
    assert_eq!(window_count(cx), 2);
    rig.studio.update(cx, |s, cx| {
        s.script_from_window(ScriptKind::Press, "STRING hi", cx)
    });
    settle(cx);
    rig.studio.read_with(cx, |s, cx| {
        assert_eq!(s.ws.script(key, ScriptKind::Press).unwrap(), "STRING hi");
        assert_eq!(s.ws.undo_label(), Some("key 1 script"));
        assert_eq!(s.editor.read(cx).value().as_ref(), "STRING hi");
    });
}

#[gpui_kit::test]
fn editor_window_closes_when_the_card_is_gone(cx: &mut TestAppContext) {
    let (rig, cx) = open(cx);
    read(&rig, cx);
    rig.studio.update(cx, |s, cx| s.open_script_window(cx));
    settle(cx);
    assert_eq!(window_count(cx), 2);
    rig.studio.update(cx, |s, cx| {
        s.ws = dp_workspace::Workspace::new();
        cx.notify();
    });
    settle(cx);
    assert_eq!(window_count(cx), 1);
}

// ---------------- Auto-switch (DPS-112, DPS-113) ----------------

fn auto(cx: &mut VisualTestContext) -> Entity<AutoSwitch> {
    cx.update(|_, cx| cx.global::<AutoSwitchGlobal>().0.clone())
}

fn rules_file(rig: &Rig) -> String {
    std::fs::read_to_string(rig._tmp.path().join("autoswitch.json")).unwrap_or_default()
}

#[gpui_kit::test]
fn add_rule_saves_it(cx: &mut TestAppContext) {
    let (rig, cx) = open_with(cx, true);
    read(&rig, cx);
    let a = auto(cx);
    assert_eq!(
        a.read_with(cx, |a, _| a.profile_names().len()),
        7,
        "profiles from the read"
    );
    rig.studio
        .update_in(cx, |s, window, cx| s.auto_add(window, cx));
    let (n, target) = a.read_with(cx, |a, _| {
        (a.rules.rules.len(), a.rules.rules[0].target.clone())
    });
    assert_eq!(
        (n, target.as_str()),
        (1, "Welcome"),
        "first profile by default"
    );
    assert!(
        rules_file(&rig).contains("\"target\": \"Welcome\""),
        "{}",
        rules_file(&rig)
    );
    assert!(
        rig.studio.read_with(cx, |s, _| s.auto_sel.is_some()),
        "new rule is selected"
    );
}

#[gpui_kit::test]
fn reorder_rules(cx: &mut TestAppContext) {
    let (rig, cx) = open_with(cx, true);
    let a = auto(cx);
    cx.update(|_, cx| {
        a.update(cx, |a, cx| {
            a.add_rule(AppMatch::NameContains("Ghostty".into()), "Numpad", cx);
            a.add_rule(AppMatch::BundleId("com.apple.Safari".into()), "Browser", cx);
            a.move_rule(2, true, cx);
        })
    });
    let order: Vec<u32> = a.read_with(cx, |a, _| a.rules.rules.iter().map(|r| r.id).collect());
    assert_eq!(order, vec![2, 1]);
    let file = rules_file(&rig);
    assert!(
        file.find("com.apple.Safari") < file.find("Ghostty"),
        "{file}"
    );
}

#[gpui_kit::test]
fn target_not_on_device_tag(cx: &mut TestAppContext) {
    let (rig, cx) = open_with(cx, true);
    read(&rig, cx);
    let a = auto(cx);
    let id = cx.update(|_, cx| {
        a.update(cx, |a, cx| {
            a.add_rule(AppMatch::NameContains("Steam".into()), "Games", cx)
        })
    });
    assert_eq!(
        a.read_with(cx, |a, _| a.issues(id)),
        vec![RuleIssue::NotOnDevice]
    );
    // Names are compared exactly, as the firmware does.
    cx.update(|_, cx| {
        a.update(cx, |a, cx| {
            a.edit_rule(id, cx, |r| r.target = "numpad".into())
        })
    });
    assert_eq!(
        a.read_with(cx, |a, _| a.issues(id)),
        vec![RuleIssue::NotOnDevice]
    );
    cx.update(|_, cx| {
        a.update(cx, |a, cx| {
            a.edit_rule(id, cx, |r| r.target = "Numpad".into())
        })
    });
    assert!(a.read_with(cx, |a, _| a.issues(id)).is_empty());
}

#[gpui_kit::test]
fn switch_off_sets_tag(cx: &mut TestAppContext) {
    let (rig, cx) = open_with(cx, true);
    read(&rig, cx);
    let a = auto(cx);
    assert_eq!(
        a.read_with(cx, |a, _| a.mode()),
        Mode::Off,
        "off until turned on"
    );
    cx.update(|_, cx| a.update(cx, |a, cx| a.set_enabled(true, cx)));
    assert_eq!(a.read_with(cx, |a, _| a.mode()), Mode::On);
    cx.update(|_, cx| a.update(cx, |a, cx| a.set_paused(true, cx)));
    assert_eq!(a.read_with(cx, |a, _| a.mode()), Mode::Paused);
    cx.update(|_, cx| a.update(cx, |a, cx| a.set_enabled(false, cx)));
    assert_eq!(a.read_with(cx, |a, _| a.mode()), Mode::Off);
    assert!(rules_file(&rig).contains("\"enabled\": false"));
}

#[gpui_kit::test]
fn switches_the_device_for_the_app_in_front(cx: &mut TestAppContext) {
    let (rig, cx) = open_with(cx, true);
    read(&rig, cx);
    let a = auto(cx);
    cx.update(|_, cx| {
        a.update(cx, |a, cx| {
            a.add_rule(AppMatch::NameContains("Ghostty".into()), "Numpad", cx);
            a.set_enabled(true, cx);
            a.on_front_app(ActiveApp::new(Some("com.mitchellh.ghostty"), "Ghostty"));
        })
    });
    for _ in 0..40 {
        settle(cx);
        if rig.device.state().current_profile == 6 {
            break;
        }
    }
    assert_eq!(
        rig.device.state().current_profile,
        6,
        "Numpad is profile 6 on the sample card"
    );
    assert_eq!(
        a.read_with(cx, |a, _| a.device_profile.clone()),
        Some("Numpad".into())
    );
}
