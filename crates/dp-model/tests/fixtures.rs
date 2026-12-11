//! Fixture tests over the vendored upstream sample profiles (DPS-031, DPS-033, DPS-035).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::path::PathBuf;

use dp_model::{Card, KeyId, Problem, ProfileConfig, ScriptKind};

fn samples() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vendor/upstream/duckyPad/sample_profiles")
}

#[test]
fn sample_profiles_round_trip() {
    let card = Card::from_dir(&samples()).unwrap();
    assert!(card.files().len() > 80, "expected the full sample set");

    // Re-serialise every config.txt and profile_info.txt through the typed model.
    let mut rebuilt = card.clone();
    for p in card.profiles().unwrap() {
        rebuilt
            .edit_config(&p.name, |_| Ok(()))
            .unwrap_or_else(|e| panic!("{}: {e}", p.name));
    }
    let info = card.profile_info().unwrap().unwrap();
    rebuilt.set_file("/profile_info.txt", info.to_text().as_bytes().to_vec());

    let diffs: Vec<&String> = card
        .files()
        .iter()
        .filter(|(path, bytes)| rebuilt.file(path) != Some(bytes.as_slice()))
        .map(|(p, _)| p)
        .collect();
    assert!(diffs.is_empty(), "changed on round trip: {diffs:?}");

    // And through the file system.
    let tmp = tempfile::tempdir().unwrap();
    rebuilt.write_dir(tmp.path()).unwrap();
    assert_eq!(Card::from_dir(tmp.path()).unwrap(), card);
}

#[test]
fn sample_profiles_read_as_the_firmware_does() {
    let card = Card::from_dir(&samples()).unwrap();
    let profiles = card.profiles().unwrap();
    let names: Vec<&str> = profiles.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Welcome",
            "Windows",
            "Browser",
            "Photoshop",
            "Twitch",
            "Numpad",
            "Autohotkey"
        ]
    );
    assert!(profiles.iter().all(|p| p.loaded_by_firmware));

    let welcome = card.config("Welcome").unwrap();
    let k = |n| KeyId::new(n).unwrap();
    assert_eq!(welcome.key_name(k(1)).as_deref(), Some("Start"));
    assert_eq!(welcome.key_name(k(12)).as_deref(), Some("Rand"));
    assert!(welcome.allow_abort(k(11)));
    assert!(welcome.allow_abort(k(12)));
    assert_eq!(welcome.bg_color(), Some(dp_model::Rgb(128, 0, 255)));
    assert_eq!(welcome.key_color(k(7)), Some(dp_model::Rgb(255, 128, 0)));
    assert!(
        card.script("Welcome", k(1), ScriptKind::Press)
            .unwrap()
            .is_some()
    );
}

#[test]
fn sample_configs_parse_every_line() {
    // Every line in the sample configs is one the model understands.
    let card = Card::from_dir(&samples()).unwrap();
    for p in card.profiles().unwrap() {
        let cfg = card.config(&p.name).unwrap();
        for (raw, line) in cfg.lines() {
            assert_ne!(
                line,
                dp_model::ConfigLine::Other,
                "{}: unrecognised line {raw:?}",
                p.name
            );
        }
    }
}

#[test]
fn sample_validation_only_reports_missing_bytecode() {
    // The samples ship sources without compiled .dsb files.
    let card = Card::from_dir(&samples()).unwrap();
    let problems = card.validate();
    let unexpected: Vec<&Problem> = problems
        .iter()
        .filter(|p| {
            !matches!(
                p,
                Problem::MissingBytecode { .. } | Problem::KeyNameTooLong { .. }
            )
        })
        .collect();
    assert!(unexpected.is_empty(), "{unexpected:?}");
}

#[test]
fn all_sample_keymaps_parse() {
    let card = Card::from_dir(&samples()).unwrap();
    let maps = card.keymaps();
    assert_eq!(maps.len(), 14, "14 layouts ship in sample_profiles/keymaps");
    for (path, parsed) in &maps {
        assert!(parsed.is_ok(), "{path}: {parsed:?}");
    }
    let german = maps
        .iter()
        .find(|(p, _)| p.ends_with("dpkm_German.txt"))
        .unwrap()
        .1
        .as_ref()
        .unwrap();
    assert_eq!(german.duckcode(0xfc), 0x002f);
    assert_eq!(
        german
            .dead_keys()
            .iter()
            .find(|d| d.name == "grave_accent")
            .unwrap()
            .duckcode,
        0x012e
    );
}

#[test]
fn config_edits_keep_other_bytes() {
    let card = Card::from_dir(&samples()).unwrap();
    let original = card.config("Photoshop").unwrap().to_text();
    let mut cfg = ProfileConfig::parse(&original);
    let k = KeyId::new(1).unwrap();
    let old = cfg.key_name(k).unwrap();
    cfg.set_key_name(k, Some("New")).unwrap();
    let edited = cfg.to_text();
    let expected = original.replacen(&format!("z1 {old}\n"), "z1 New\n", 1);
    assert_eq!(edited, expected);
}

/// Hardware-data check (DPS-074): round-trips a real dump.
/// Run: `DP_CARD_DIR=/path/to/dump cargo test -p dp-model -- --ignored real_card`
#[test]
#[ignore = "needs a dump of a real card in DP_CARD_DIR"]
fn real_card_round_trip() {
    let dir = std::env::var("DP_CARD_DIR").expect("set DP_CARD_DIR");
    let card = Card::from_dir(std::path::Path::new(&dir)).unwrap();
    let mut rebuilt = card.clone();
    let profiles = card.profiles().unwrap();
    assert!(!profiles.is_empty());
    let mut unknown = Vec::new();
    for p in &profiles {
        rebuilt.edit_config(&p.name, |_| Ok(())).unwrap();
        for (raw, line) in card.config(&p.name).unwrap().lines() {
            if line == dp_model::ConfigLine::Other {
                unknown.push(format!("{}: {raw:?}", p.name));
            }
        }
    }
    let diffs: Vec<&String> = card
        .files()
        .iter()
        .filter(|(path, bytes)| rebuilt.file(path) != Some(bytes.as_slice()))
        .map(|(p, _)| p)
        .collect();
    println!(
        "{} files, {} profiles, unrecognised config lines: {unknown:?}",
        card.files().len(),
        profiles.len()
    );
    assert!(diffs.is_empty(), "changed on round trip: {diffs:?}");
}
