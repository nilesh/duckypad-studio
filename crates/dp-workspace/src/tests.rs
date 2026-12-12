use std::path::PathBuf;

use super::*;

fn key(n: u8) -> KeyId {
    KeyId::new(n).unwrap()
}

fn sample_card() -> Card {
    Card::from_files([
        (
            "/profile_info.txt",
            b"1 Numpad\n2 Browser\n3 Slack\n".to_vec(),
        ),
        (
            "/profile_Numpad/config.txt",
            b"z1 Seven\nz2 Eight\nSWCOLOR_1 255 0 0\nBG_COLOR 10 20 30\n".to_vec(),
        ),
        ("/profile_Numpad/key1.txt", b"STRING 7\n".to_vec()),
        ("/profile_Numpad/key2.txt", b"STRING 8\n".to_vec()),
        ("/profile_Browser/config.txt", b"z1 Back\n".to_vec()),
        ("/profile_Browser/key1.txt", b"ALT LEFT\n".to_vec()),
        ("/profile_Slack/config.txt", b"".to_vec()),
    ])
}

fn loaded() -> Workspace {
    let mut w = Workspace::new();
    w.load(sample_card(), Source::Folder(PathBuf::from("/tmp/card")));
    w
}

#[test]
fn load_selects_first_profile_and_key_1() {
    let w = loaded();
    assert_eq!(w.selected_profile(), Some("Numpad"));
    assert_eq!(w.selected_key(), Some(key(1)));
    assert!(!w.is_edited());
    assert!(w.diagnostic(key(1), ScriptKind::Press).unwrap().is_ok());
}

#[test]
fn key_view_uses_config() {
    let w = loaded();
    let v = w.key_view(key(1)).unwrap();
    assert_eq!(v.name.as_deref(), Some("Seven"));
    assert_eq!(v.color, Rgb(255, 0, 0));
    assert!(v.used);
    let v3 = w.key_view(key(3)).unwrap();
    assert_eq!(v3.shown, "-");
    assert_eq!(v3.color, Rgb(10, 20, 30));
    assert!(!v3.used);
    assert!(v3.dimmed, "unused keys are dimmed by default");
}

#[test]
fn oled_lines_cut_to_7() {
    let mut w = loaded();
    w.set_key_name(key(4), "Long").unwrap();
    let card = w.card.as_mut().unwrap();
    card.edit_config("Numpad", |c| c.set_key_name(key(5), Some("Ninechars")))
        .unwrap();
    let lines = w.oled_lines().unwrap();
    assert_eq!(lines[0], "P1: Numpad");
    assert_eq!(lines[1], "Seven Eight -");
    assert_eq!(lines[2], "Long Ninecha -");
    assert_eq!(lines.len(), 6);
}

#[test]
fn name_is_cut_to_7() {
    let mut w = loaded();
    w.set_key_name(key(1), "Eightchr").unwrap();
    assert_eq!(
        w.config().unwrap().key_name(key(1)).as_deref(),
        Some("Eightch")
    );
    assert!(w.is_edited());
    assert!(w.key_view(key(1)).unwrap().edited);
    assert!(!w.key_view(key(2)).unwrap().edited);
}

#[test]
fn name_with_newline_is_refused() {
    let mut w = loaded();
    assert_eq!(
        w.set_key_name(key(1), "a\nb"),
        Err(EditError::NameHasLineBreak)
    );
    assert_eq!(w.set_key_name(key(1), "café"), Err(EditError::NameNotAscii));
    assert!(!w.is_edited());
}

#[test]
fn empty_name_removes_it() {
    let mut w = loaded();
    w.set_key_name(key(1), "   ").unwrap();
    assert_eq!(w.config().unwrap().key_name(key(1)), None);
}

#[test]
fn dim_unused_round_trip() {
    let mut w = loaded();
    w.set_dim_unused(false).unwrap();
    assert!(w.config().unwrap().to_text().contains("DIM_UNUSED_KEYS 0"));
    assert!(!w.key_view(key(3)).unwrap().dimmed);
    w.set_dim_unused(true).unwrap();
    assert!(!w.config().unwrap().to_text().contains("DIM_UNUSED_KEYS"));
    assert!(!w.is_edited(), "turning it back on restores the file");
}

#[test]
fn script_edit_compiles_through_a_job() {
    let mut w = loaded();
    let job = w.set_script(key(1), ScriptKind::Press, "FOO 1\n").unwrap();
    assert!(job.is_some());
    // The old diagnostic stays until the job finishes.
    assert!(w.diagnostic(key(1), ScriptKind::Press).unwrap().is_ok());
    w.compile_now(job);
    let d = w.diagnostic(key(1), ScriptKind::Press).unwrap();
    assert_eq!(d.error.as_ref().map(|e| e.0), Some(1));
    assert_eq!(w.problems().len(), 1);
    assert!(w.key_view(key(1)).unwrap().problem.is_some());
}

#[test]
fn stale_job_is_dropped() {
    let mut w = loaded();
    let old = w
        .set_script(key(1), ScriptKind::Press, "FOO\n")
        .unwrap()
        .unwrap();
    let new = w
        .set_script(key(1), ScriptKind::Press, "STRING ok\n")
        .unwrap()
        .unwrap();
    let old_result = old.run();
    assert!(!w.finish_compile(&old, old_result));
    let r = new.run();
    assert!(w.finish_compile(&new, r));
    assert!(w.diagnostic(key(1), ScriptKind::Press).unwrap().is_ok());
}

#[test]
fn unchanged_script_makes_no_job() {
    let mut w = loaded();
    assert_eq!(
        w.set_script(key(1), ScriptKind::Press, "STRING 7\n")
            .unwrap(),
        None
    );
}

#[test]
fn flag_change_recompiles_key() {
    let mut w = loaded();
    let before = w
        .diagnostic(key(1), ScriptKind::Press)
        .unwrap()
        .compiled
        .unwrap()
        .bytes;
    let jobs = w.set_allow_abort(key(1), true).unwrap();
    assert_eq!(jobs.len(), 1);
    for j in jobs {
        w.compile_now(Some(j));
    }
    let after = w
        .diagnostic(key(1), ScriptKind::Press)
        .unwrap()
        .compiled
        .unwrap()
        .bytes;
    assert_ne!(before, after, "allow-abort adds a prologue");
}

#[test]
fn rename_16_chars_refused() {
    let mut w = loaded();
    assert_eq!(
        w.rename_profile("Numpad", "Sixteen chars!!!"),
        Err(EditError::BadProfileName)
    );
    w.rename_profile("Numpad", "Numbers").unwrap();
    assert_eq!(w.selected_profile(), Some("Numbers"));
    assert!(w.diagnostic(key(1), ScriptKind::Press).is_some());
}

#[test]
fn delete_selects_neighbour() {
    let mut w = loaded();
    w.select_profile("Browser").unwrap();
    w.delete_profile("Browser").unwrap();
    assert_eq!(w.selected_profile(), Some("Slack"));
    w.delete_profile("Slack").unwrap();
    assert_eq!(w.selected_profile(), Some("Numpad"));
}

#[test]
fn move_profile_reorders() {
    let mut w = loaded();
    w.move_profile("Slack", -1).unwrap();
    let names: Vec<_> = w.profiles().into_iter().map(|p| p.name).collect();
    assert_eq!(names, ["Numpad", "Slack", "Browser"]);
    w.move_profile("Numpad", -5).unwrap();
    let names: Vec<_> = w.profiles().into_iter().map(|p| p.name).collect();
    assert_eq!(names, ["Numpad", "Slack", "Browser"]);
}

#[test]
fn add_profile_enforces_31() {
    let mut w = loaded();
    for i in 0..28 {
        w.add_profile(&format!("P{i}")).unwrap();
    }
    assert_eq!(w.add_profile("One more"), Err(EditError::TooManyProfiles));
}

#[test]
fn revert_drops_edits() {
    let mut w = loaded();
    w.set_key_name(key(1), "X").unwrap();
    w.select_profile("Browser").unwrap();
    w.revert();
    assert!(!w.is_edited());
    assert_eq!(w.selected_profile(), Some("Browser"));
}

#[test]
fn plan_lists_only_changed_files() {
    // A real card already holds compiled bytecode for every script.
    let mut card = sample_card();
    dp_sync::compile_card(&mut card).unwrap();
    let mut w = Workspace::new();
    w.load(card, Source::Folder(PathBuf::new()));
    w.set_key_name(key(1), "Sieben").unwrap();
    let p = w.prepare_save().unwrap();
    let paths: Vec<&str> = p.plan.ops.iter().map(|o| o.path()).collect();
    assert!(paths.contains(&"/profile_Numpad/config.txt"), "{paths:?}");
    assert!(
        paths
            .iter()
            .all(|p| p.starts_with("/profile_Numpad/") || *p == "/profile_info.txt"),
        "{paths:?}"
    );
}

#[test]
fn save_blocked_by_compile_error() {
    let mut w = loaded();
    let j = w.set_script(key(2), ScriptKind::Press, "IF 1\n").unwrap();
    w.compile_now(j);
    let problems = w.prepare_save().unwrap_err();
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].profile, "Numpad");
}

#[test]
fn restore_is_an_edit_not_a_write() {
    let mut w = loaded();
    let mut backup = sample_card();
    backup.set_file("/profile_Numpad/key3.txt", b"STRING 9\n".to_vec());
    w.load_as_edit(backup);
    assert!(w.is_edited());
    assert_eq!(w.base(), Some(&sample_card()));
    assert_eq!(
        compare(w.base().unwrap(), w.card().unwrap()),
        vec![FileChange::Added("/profile_Numpad/key3.txt".into())]
    );
    assert_eq!(w.edited_profiles(), vec![Some("Numpad".to_string())]);
}

#[test]
fn layout_from_card() {
    let mut card = sample_card();
    card.set_file(
        "/dpp_config.txt",
        b"sleep_index 2\nbrightness_index 0\nkb_layout dpkm_English (US).txt\n".to_vec(),
    );
    let mut w = Workspace::new();
    w.load(card, Source::Folder(PathBuf::new()));
    let s = w.card().unwrap().device_settings().unwrap().unwrap();
    assert_eq!(s.layout_name(), Some("English (US)"));
}

#[test]
fn save_refuses_changed_device() {
    use dp_device::{DeviceHandle, FakeConnector, Timing};
    use dp_proto::fake::FakeDuckyPad;

    let d = FakeDuckyPad::with_files(
        sample_card()
            .files()
            .iter()
            .map(|(p, b)| (p.clone(), b.clone()))
            .collect::<Vec<_>>(),
    );
    let handle = DeviceHandle::spawn(Box::new(FakeConnector::new(d.clone())), Timing::fast());
    let tmp = tempfile::tempdir().unwrap();
    let store = dp_sync::BackupStore::new(tmp.path());
    let r = dp_sync::read_card(&handle, &store, "read", |_| {}).unwrap();
    let mut w = Workspace::new();
    w.load(
        r.card,
        Source::Device {
            serial: r.serial,
            firmware: r.firmware,
            read_only: r.read_only,
            backup: r.backup,
        },
    );
    w.set_key_name(key(1), "Sieben").unwrap();
    let prepared = w.prepare_save().unwrap();

    // Someone changes the card after it was read.
    d.state()
        .files
        .insert("/profile_Browser/key1.txt".into(), b"ALT RIGHT\n".to_vec());

    let reviewed = prepared.plan.clone();
    let out = dp_sync::save(
        &handle,
        &store,
        &prepared.target,
        &mut |fresh| *fresh == reviewed,
        &mut |_| {},
    )
    .unwrap();
    assert!(
        matches!(out, dp_sync::SaveOutcome::Cancelled { .. }),
        "{out:?}"
    );
    assert_eq!(
        d.state()
            .files
            .get("/profile_Numpad/config.txt")
            .map(Vec::as_slice),
        sample_card().file("/profile_Numpad/config.txt")
    );

    // Unchanged device: the same flow saves.
    d.state()
        .files
        .insert("/profile_Browser/key1.txt".into(), b"ALT LEFT\n".to_vec());
    let reviewed = prepared.plan.clone();
    let out = dp_sync::save(
        &handle,
        &store,
        &prepared.target,
        &mut |fresh| *fresh == reviewed,
        &mut |_| {},
    )
    .unwrap();
    assert!(matches!(out, dp_sync::SaveOutcome::Saved { .. }), "{out:?}");
}

#[test]
fn rebase_keeps_edits() {
    let mut w = loaded();
    w.set_key_name(key(1), "Sieben").unwrap();
    let mut newer = sample_card();
    newer.set_file("/profile_Browser/key1.txt", b"ALT RIGHT\n".to_vec());
    w.rebase(newer.clone(), Source::Folder(PathBuf::new()));
    assert_eq!(w.base(), Some(&newer));
    assert_eq!(
        w.config().unwrap().key_name(key(1)).as_deref(),
        Some("Sieben")
    );
    let changes = compare(w.base().unwrap(), w.card().unwrap());
    assert!(changes.contains(&FileChange::Changed("/profile_Browser/key1.txt".into())));
}

#[test]
fn add_keymap_writes_to_keymaps_folder() {
    let mut w = loaded();
    let (name, text) = KEYMAPS[0];
    w.add_keymap(name, text).unwrap();
    assert!(
        w.card()
            .unwrap()
            .file(&format!("/keymaps/{name}"))
            .is_some()
    );
    assert!(w.add_keymap("dpkm_Bad.txt", "not a keymap").is_err());
}

// ---- undo and revert (DPS-092) ----

fn color(w: &Workspace, k: u8) -> Option<Rgb> {
    w.config().unwrap().key_color(key(k))
}

#[test]
fn undo_redo_key_color() {
    let mut w = loaded();
    let before = color(&w, 1);
    w.set_key_color(key(1), Some(Rgb(0, 0, 255))).unwrap();
    assert_eq!(w.undo_label(), Some("key 1 colour"));
    assert_eq!(w.undo().as_deref(), Some("key 1 colour"));
    assert_eq!(color(&w, 1), before);
    assert!(!w.is_edited());
    assert_eq!(w.redo_label(), Some("key 1 colour"));
    w.redo();
    assert_eq!(color(&w, 1), Some(Rgb(0, 0, 255)));
    assert_eq!(w.redo_label(), None);
}

#[test]
fn typing_in_one_field_is_one_step() {
    let mut w = loaded();
    for name in ["Z", "Zo", "Zoo", "Zoom"] {
        w.set_key_name(key(2), name).unwrap();
    }
    w.undo();
    assert_eq!(
        w.config().unwrap().key_name(key(2)).as_deref(),
        Some("Eight")
    );
    assert_eq!(w.undo_label(), None);
}

#[test]
fn another_edit_between_typing_makes_two_steps() {
    let mut w = loaded();
    w.set_key_name(key(2), "Ab").unwrap();
    w.set_key_color(key(2), Some(Rgb(1, 2, 3))).unwrap();
    w.set_key_name(key(2), "Abc").unwrap();
    w.undo();
    assert_eq!(w.config().unwrap().key_name(key(2)).as_deref(), Some("Ab"));
    w.undo();
    w.undo();
    assert_eq!(
        w.config().unwrap().key_name(key(2)).as_deref(),
        Some("Eight")
    );
}

#[test]
fn a_new_edit_clears_redo() {
    let mut w = loaded();
    w.set_dim_unused(false).unwrap();
    w.undo();
    w.set_key_name(key(1), "New").unwrap();
    assert_eq!(w.redo(), None);
}

#[test]
fn edit_that_changes_nothing_is_not_a_step() {
    let mut w = loaded();
    w.set_key_name(key(1), "Seven").unwrap();
    assert_eq!(w.undo_label(), None);
}

#[test]
fn revert_all_is_undoable() {
    let mut w = loaded();
    w.set_key_name(key(1), "One").unwrap();
    w.set_bg_color(Rgb(9, 9, 9)).unwrap();
    w.select_key(key(2));
    w.revert();
    assert!(!w.is_edited());
    assert_eq!(w.selected_key(), Some(key(2)));
    assert_eq!(w.undo().as_deref(), Some("revert all changes"));
    assert!(w.is_edited());
    assert_eq!(w.config().unwrap().key_name(key(1)).as_deref(), Some("One"));
}

#[test]
fn revert_with_no_edits_is_not_a_step() {
    let mut w = loaded();
    w.revert();
    assert_eq!(w.undo_label(), None);
}

#[test]
fn save_clears_history() {
    let mut w = loaded();
    w.set_key_name(key(1), "One").unwrap();
    let saved = w.card().unwrap().clone();
    w.after_save(saved, Source::Folder(PathBuf::from("/tmp/card")));
    assert_eq!(w.undo_label(), None);
    assert_eq!(w.undo(), None);
}

#[test]
fn undo_delete_profile_restores_it() {
    let mut w = loaded();
    w.delete_profile("Numpad").unwrap();
    assert_eq!(w.selected_profile(), Some("Browser"));
    w.undo();
    assert_eq!(w.selected_profile(), Some("Numpad"));
    assert!(w.diagnostic(key(1), ScriptKind::Press).unwrap().is_ok());
    assert!(!w.is_edited());
}

#[test]
fn failed_edit_leaves_no_step() {
    let mut w = loaded();
    assert!(w.rename_profile("Numpad", "Browser").is_err());
    assert_eq!(w.undo_label(), None);
    assert!(!w.is_edited());
}

#[test]
fn history_keeps_the_newest_steps() {
    let mut w = loaded();
    for i in 0..(MAX_UNDO_STEPS + 5) {
        w.set_bg_color(Rgb((i % 250) as u8, 1, (i / 250) as u8))
            .unwrap();
    }
    let mut n = 0;
    while w.undo().is_some() {
        n += 1;
    }
    assert_eq!(n, MAX_UNDO_STEPS);
    assert!(w.is_edited());
}
