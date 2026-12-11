//! The whole SD card as a map of absolute path to bytes.

use std::collections::BTreeMap;
use std::path::Path;

use dp_proto::ProfileName;

use crate::limits::{KEY_NAME_SHOWN, MAX_BYTECODE_LEN, MAX_PROFILES};
use crate::{
    DEVICE_SETTINGS_PATH, DeviceSettings, KEYMAPS_DIR, KeyId, Keymap, ModelError,
    PROFILE_INFO_PATH, Problem, ProfileConfig, ProfileInfo, USER_HEADER_PATH, profile_dir,
};

/// On-press or on-release script.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ScriptKind {
    Press,
    Release,
}

impl ScriptKind {
    fn suffix(self) -> &'static str {
        match self {
            ScriptKind::Press => "",
            ScriptKind::Release => "-release",
        }
    }
}

impl std::fmt::Display for ScriptKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ScriptKind::Press => "on press",
            ScriptKind::Release => "on release",
        })
    }
}

/// A profile as listed in `profile_info.txt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileRef {
    pub number: u32,
    pub name: String,
    /// `/profile_<name>`
    pub dir: String,
    /// True if firmware 3.0.4 loads it: number below 32 and `config.txt` present.
    pub loaded_by_firmware: bool,
}

/// The SD card contents. Paths are absolute with `/` separators.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Card {
    files: BTreeMap<String, Vec<u8>>,
}

impl Card {
    pub fn from_files<I, P>(files: I) -> Self
    where
        I: IntoIterator<Item = (P, Vec<u8>)>,
        P: AsRef<str>,
    {
        Card {
            files: files
                .into_iter()
                .map(|(p, b)| (normalise(p.as_ref()), b))
                .collect(),
        }
    }

    /// Loads a dump or backup folder. Skips macOS metadata (`.DS_Store`, `._*`).
    pub fn from_dir(root: &Path) -> Result<Self, ModelError> {
        let mut files = BTreeMap::new();
        walk(root, root, &mut files)?;
        Ok(Card { files })
    }

    /// Writes every file under `root`, creating folders. Does not delete files
    /// that are not in the card.
    pub fn write_dir(&self, root: &Path) -> Result<(), ModelError> {
        for (path, bytes) in &self.files {
            let dest = root.join(path.trim_start_matches('/'));
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(|e| io(parent, &e))?;
            }
            std::fs::write(&dest, bytes).map_err(|e| io(&dest, &e))?;
        }
        Ok(())
    }

    pub fn files(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.files
    }

    pub fn into_files(self) -> BTreeMap<String, Vec<u8>> {
        self.files
    }

    pub fn file(&self, path: &str) -> Option<&[u8]> {
        self.files.get(&normalise(path)).map(Vec::as_slice)
    }

    pub fn set_file(&mut self, path: &str, bytes: Vec<u8>) {
        self.files.insert(normalise(path), bytes);
    }

    pub fn remove_file(&mut self, path: &str) -> Option<Vec<u8>> {
        self.files.remove(&normalise(path))
    }

    fn text(&self, path: &str) -> Result<Option<String>, ModelError> {
        match self.file(path) {
            None => Ok(None),
            Some(b) => String::from_utf8(b.to_vec())
                .map(Some)
                .map_err(|_| ModelError::NotUtf8 {
                    path: path.to_string(),
                }),
        }
    }

    pub fn profile_info(&self) -> Result<Option<ProfileInfo>, ModelError> {
        Ok(self
            .text(PROFILE_INFO_PATH)?
            .map(|t| ProfileInfo::parse(&t)))
    }

    /// Profiles in slot order, as the device cycles through them. For a number
    /// used twice, the later line wins (firmware overwrites the slot).
    pub fn profiles(&self) -> Result<Vec<ProfileRef>, ModelError> {
        let Some(info) = self.profile_info()? else {
            return Ok(Vec::new());
        };
        let mut by_number: BTreeMap<u32, ProfileRef> = BTreeMap::new();
        for e in info.entries() {
            let name = e.firmware_name().to_string();
            let dir = profile_dir(&name);
            let has_config = self.files.contains_key(&format!("{dir}/config.txt"));
            by_number.insert(
                e.number,
                ProfileRef {
                    number: e.number,
                    loaded_by_firmware: e.in_firmware_range() && has_config,
                    name,
                    dir,
                },
            );
        }
        Ok(by_number.into_values().collect())
    }

    fn require_profile(&self, profile: &str) -> Result<String, ModelError> {
        let dir = profile_dir(profile);
        if self.files.contains_key(&format!("{dir}/config.txt")) {
            Ok(dir)
        } else {
            Err(ModelError::NoSuchProfile(profile.to_string()))
        }
    }

    pub fn config(&self, profile: &str) -> Result<ProfileConfig, ModelError> {
        let dir = self.require_profile(profile)?;
        let text = self.text(&format!("{dir}/config.txt"))?.unwrap_or_default();
        Ok(ProfileConfig::parse(&text))
    }

    /// Edits a profile's `config.txt` in place.
    pub fn edit_config<F>(&mut self, profile: &str, edit: F) -> Result<(), ModelError>
    where
        F: FnOnce(&mut ProfileConfig) -> Result<(), ModelError>,
    {
        let mut cfg = self.config(profile)?;
        edit(&mut cfg)?;
        self.set_file(
            &format!("{}/config.txt", profile_dir(profile)),
            cfg.to_text().into_bytes(),
        );
        Ok(())
    }

    pub fn script_path(profile: &str, key: KeyId, kind: ScriptKind) -> String {
        format!(
            "{}/key{}{}.txt",
            profile_dir(profile),
            key.get(),
            kind.suffix()
        )
    }

    pub fn bytecode_path(profile: &str, key: KeyId, kind: ScriptKind) -> String {
        format!(
            "{}/key{}{}.dsb",
            profile_dir(profile),
            key.get(),
            kind.suffix()
        )
    }

    pub fn script(
        &self,
        profile: &str,
        key: KeyId,
        kind: ScriptKind,
    ) -> Result<Option<String>, ModelError> {
        self.require_profile(profile)?;
        self.text(&Self::script_path(profile, key, kind))
    }

    /// Sets a script's source. An empty on-release script removes the file, as
    /// the configurator only writes `-release.txt` when it has content. Compiled
    /// bytecode is not touched here; the sync layer recompiles.
    pub fn set_script(
        &mut self,
        profile: &str,
        key: KeyId,
        kind: ScriptKind,
        text: &str,
    ) -> Result<(), ModelError> {
        self.require_profile(profile)?;
        let path = Self::script_path(profile, key, kind);
        if kind == ScriptKind::Release && text.is_empty() {
            self.files.remove(&path);
            self.files
                .remove(&Self::bytecode_path(profile, key, ScriptKind::Release));
        } else {
            self.files.insert(path, text.as_bytes().to_vec());
        }
        Ok(())
    }

    pub fn bytecode(&self, profile: &str, key: KeyId, kind: ScriptKind) -> Option<&[u8]> {
        self.file(&Self::bytecode_path(profile, key, kind))
    }

    pub fn set_bytecode(&mut self, profile: &str, key: KeyId, kind: ScriptKind, bytes: Vec<u8>) {
        self.files
            .insert(Self::bytecode_path(profile, key, kind), bytes);
    }

    /// Removes a key's scripts, bytecode and `config.txt` lines.
    pub fn clear_key(&mut self, profile: &str, key: KeyId) -> Result<(), ModelError> {
        self.edit_config(profile, |c| {
            c.clear_key(key);
            Ok(())
        })?;
        for kind in [ScriptKind::Press, ScriptKind::Release] {
            self.files.remove(&Self::script_path(profile, key, kind));
            self.files.remove(&Self::bytecode_path(profile, key, kind));
        }
        Ok(())
    }

    fn loaded_names(&self) -> Result<Vec<ProfileName>, ModelError> {
        self.profiles()?
            .into_iter()
            .filter(|p| p.loaded_by_firmware)
            .map(|p| ProfileName::new(p.name).map_err(ModelError::from))
            .collect()
    }

    fn write_profile_info(&mut self, names: &[ProfileName]) {
        self.set_file(
            PROFILE_INFO_PATH,
            ProfileInfo::from_names(names).to_text().as_bytes().to_vec(),
        );
    }

    /// Adds an empty profile at the end. Rewrites `profile_info.txt` numbered
    /// from 1, as the official configurator does on every save.
    pub fn add_profile(&mut self, name: &ProfileName) -> Result<(), ModelError> {
        let mut names = self.loaded_names()?;
        if names.iter().any(|n| n == name) {
            return Err(ModelError::ProfileExists(name.to_string()));
        }
        self.set_file(
            &format!("{}/config.txt", profile_dir(name.as_str())),
            ProfileConfig::default().to_text().into_bytes(),
        );
        names.push(name.clone());
        self.write_profile_info(&names);
        Ok(())
    }

    /// Copies a profile under a new name, placed right after the original.
    pub fn duplicate_profile(&mut self, from: &str, to: &ProfileName) -> Result<(), ModelError> {
        let src = self.require_profile(from)?;
        let mut names = self.loaded_names()?;
        if names.iter().any(|n| n == to) {
            return Err(ModelError::ProfileExists(to.to_string()));
        }
        let dst = profile_dir(to.as_str());
        let copies: Vec<(String, Vec<u8>)> = self
            .files
            .iter()
            .filter_map(|(p, b)| {
                p.strip_prefix(&format!("{src}/"))
                    .filter(|rest| !rest.ends_with(".sps"))
                    .map(|rest| (format!("{dst}/{rest}"), b.clone()))
            })
            .collect();
        self.files.extend(copies);
        let pos = names
            .iter()
            .position(|n| n.as_str() == from)
            .map_or(names.len(), |i| i + 1);
        names.insert(pos, to.clone());
        self.write_profile_info(&names);
        Ok(())
    }

    /// Renames a profile: moves its folder and updates `profile_info.txt`.
    /// The per-profile state file is dropped, as the configurator does for an
    /// edited profile.
    pub fn rename_profile(&mut self, from: &str, to: &ProfileName) -> Result<(), ModelError> {
        let src = self.require_profile(from)?;
        let mut names = self.loaded_names()?;
        if names.iter().any(|n| n == to) {
            return Err(ModelError::ProfileExists(to.to_string()));
        }
        let dst = profile_dir(to.as_str());
        let moved: Vec<String> = self
            .files
            .keys()
            .filter(|p| p.starts_with(&format!("{src}/")))
            .cloned()
            .collect();
        for old in moved {
            if let Some(bytes) = self.files.remove(&old) {
                if old.ends_with(".sps") {
                    continue;
                }
                let rest = old.get(src.len()..).unwrap_or_default();
                self.files.insert(format!("{dst}{rest}"), bytes);
            }
        }
        for n in &mut names {
            if n.as_str() == from {
                *n = to.clone();
            }
        }
        self.write_profile_info(&names);
        Ok(())
    }

    pub fn delete_profile(&mut self, name: &str) -> Result<(), ModelError> {
        let dir = self.require_profile(name)?;
        let names: Vec<ProfileName> = self
            .loaded_names()?
            .into_iter()
            .filter(|n| n.as_str() != name)
            .collect();
        self.files.retain(|p, _| !p.starts_with(&format!("{dir}/")));
        self.write_profile_info(&names);
        Ok(())
    }

    /// Sets the profile order. `order` must contain exactly the loaded profiles.
    pub fn reorder_profiles(&mut self, order: &[ProfileName]) -> Result<(), ModelError> {
        let mut current = self.loaded_names()?;
        let mut wanted = order.to_vec();
        current.sort();
        wanted.sort();
        if current != wanted {
            let missing = current
                .iter()
                .chain(wanted.iter())
                .find(|n| !(current.contains(n) && wanted.contains(n)))
                .map(ToString::to_string)
                .unwrap_or_default();
            return Err(ModelError::NoSuchProfile(missing));
        }
        self.write_profile_info(order);
        Ok(())
    }

    pub fn user_header(&self) -> Result<Option<String>, ModelError> {
        self.text(USER_HEADER_PATH)
    }

    pub fn device_settings(&self) -> Result<Option<DeviceSettings>, ModelError> {
        Ok(self
            .text(DEVICE_SETTINGS_PATH)?
            .map(|t| DeviceSettings::parse(&t)))
    }

    /// Keymap files under `/keymaps`, parsed. Each entry is the file path and
    /// the parse result.
    pub fn keymaps(&self) -> Vec<(String, Result<Keymap, ModelError>)> {
        let prefix = format!("{KEYMAPS_DIR}/");
        self.files
            .iter()
            .filter_map(|(p, b)| {
                let name = p.strip_prefix(&prefix)?;
                if !(name.starts_with("dpkm_") && name.ends_with(".txt")) {
                    return None;
                }
                let parsed = String::from_utf8(b.clone())
                    .map_err(|_| ModelError::NotUtf8 { path: p.clone() })
                    .and_then(|t| Keymap::parse(name, &t));
                Some((p.clone(), parsed))
            })
            .collect()
    }

    /// Every problem the duckyPad (2020) would have with this card.
    pub fn validate(&self) -> Vec<Problem> {
        let mut out = Vec::new();
        let info = match self.profile_info() {
            Ok(Some(i)) => i,
            Ok(None) => {
                out.push(Problem::NoProfileInfo);
                return out;
            }
            Err(_) => {
                out.push(Problem::FileNotUtf8 {
                    path: PROFILE_INFO_PATH.into(),
                });
                return out;
            }
        };
        let mut seen = BTreeMap::new();
        for e in info.entries() {
            *seen.entry(e.number).or_insert(0u32) += 1;
            if let Err(err) = ProfileName::new(e.name.clone()) {
                out.push(Problem::InvalidProfileName {
                    name: e.name.clone(),
                    reason: err.to_string(),
                });
            }
            if !e.in_firmware_range() {
                out.push(Problem::ProfileNumberOutOfRange {
                    number: e.number,
                    name: e.name.clone(),
                });
            }
        }
        for (number, count) in seen {
            if count > 1 {
                out.push(Problem::DuplicateProfileNumber { number });
            }
        }
        let profiles = self.profiles().unwrap_or_default();
        let loaded: Vec<&ProfileRef> = profiles.iter().filter(|p| p.loaded_by_firmware).collect();
        if loaded.len() > MAX_PROFILES {
            out.push(Problem::TooManyProfiles {
                count: loaded.len(),
                max: MAX_PROFILES,
            });
        }
        for p in &profiles {
            if p.number < 32 && !p.loaded_by_firmware {
                out.push(Problem::ProfileFolderMissing {
                    name: p.name.clone(),
                });
            }
        }
        // Folders on the card that profile_info.txt does not list.
        let listed: Vec<&str> = profiles.iter().map(|p| p.dir.as_str()).collect();
        let mut dirs: Vec<String> = self
            .files
            .keys()
            .filter_map(|p| {
                let first = p.trim_start_matches('/').split('/').next()?;
                (first.starts_with("profile_") && p.matches('/').count() >= 2)
                    .then(|| format!("/{first}"))
            })
            .collect();
        dirs.dedup();
        for d in dirs {
            if !listed.contains(&d.as_str()) {
                out.push(Problem::UnlistedProfileFolder { dir: d });
            }
        }
        for p in loaded {
            self.validate_profile(&p.name, &mut out);
        }
        out
    }

    fn validate_profile(&self, profile: &str, out: &mut Vec<Problem>) {
        let cfg = match self.config(profile) {
            Ok(c) => c,
            Err(_) => {
                out.push(Problem::FileNotUtf8 {
                    path: format!("{}/config.txt", profile_dir(profile)),
                });
                return;
            }
        };
        if cfg.has_pro_lines() {
            out.push(Problem::ProLines {
                profile: profile.into(),
            });
        }
        for key in KeyId::all() {
            if let Some(name) = cfg.key_name(key)
                && name.chars().count() > KEY_NAME_SHOWN
            {
                out.push(Problem::KeyNameTooLong {
                    profile: profile.into(),
                    key,
                    name,
                });
            }
            for kind in [ScriptKind::Press, ScriptKind::Release] {
                let has_source = self
                    .files
                    .contains_key(&Self::script_path(profile, key, kind));
                match self.bytecode(profile, key, kind) {
                    Some(b) if b.len() > MAX_BYTECODE_LEN => out.push(Problem::ScriptTooLarge {
                        profile: profile.into(),
                        key,
                        kind,
                        len: b.len(),
                    }),
                    None if has_source => out.push(Problem::MissingBytecode {
                        profile: profile.into(),
                        key,
                        kind,
                    }),
                    _ => {}
                }
            }
        }
    }
}

fn normalise(p: &str) -> String {
    let p = p.replace('\\', "/");
    if p.starts_with('/') {
        p
    } else {
        format!("/{p}")
    }
}

fn io(path: &Path, e: &std::io::Error) -> ModelError {
    ModelError::Io {
        path: path.display().to_string(),
        msg: e.to_string(),
    }
}

fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) -> Result<(), ModelError> {
    let entries = std::fs::read_dir(dir).map_err(|e| io(dir, &e))?;
    for entry in entries {
        let entry = entry.map_err(|e| io(dir, &e))?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ".DS_Store" || name.starts_with("._") {
            continue;
        }
        let ft = entry.file_type().map_err(|e| io(&path, &e))?;
        if ft.is_dir() {
            walk(root, &path, out)?;
        } else if ft.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|_| ModelError::Io {
                    path: path.display().to_string(),
                    msg: "outside root".into(),
                })?
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            let bytes = std::fs::read(&path).map_err(|e| io(&path, &e))?;
            out.insert(format!("/{rel}"), bytes);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(n: u8) -> KeyId {
        KeyId::new(n).unwrap()
    }

    fn card() -> Card {
        Card::from_files([
            ("/profile_info.txt", b"1 Welcome\n2 Media\n".to_vec()),
            (
                "/profile_Welcome/config.txt",
                b"z1 Hi\nBG_COLOR 1 2 3\n".to_vec(),
            ),
            ("/profile_Welcome/key1.txt", b"STRING hi\n".to_vec()),
            ("/profile_Welcome/key1.dsb", vec![1, 2, 3]),
            ("/profile_Welcome/state_dpp.sps", vec![9]),
            ("/profile_Media/config.txt", b"BG_COLOR 1 2 3\n".to_vec()),
        ])
    }

    fn names(c: &Card) -> Vec<String> {
        c.profiles().unwrap().into_iter().map(|p| p.name).collect()
    }

    #[test]
    fn profiles_and_scripts() {
        let c = card();
        assert_eq!(names(&c), ["Welcome", "Media"]);
        assert_eq!(
            c.script("Welcome", k(1), ScriptKind::Press)
                .unwrap()
                .as_deref(),
            Some("STRING hi\n")
        );
        assert_eq!(
            c.script("Welcome", k(1), ScriptKind::Release).unwrap(),
            None
        );
        assert_eq!(
            c.script("Nope", k(1), ScriptKind::Press),
            Err(ModelError::NoSuchProfile("Nope".into()))
        );
    }

    #[test]
    fn edit_config_changes_only_that_file() {
        let mut c = card();
        let before = c.clone();
        c.edit_config("Welcome", |cfg| cfg.set_key_name(k(2), Some("Copy")))
            .unwrap();
        let changed: Vec<&String> = c
            .files()
            .iter()
            .filter(|(p, b)| before.file(p) != Some(b.as_slice()))
            .map(|(p, _)| p)
            .collect();
        assert_eq!(changed, ["/profile_Welcome/config.txt"]);
    }

    #[test]
    fn add_rename_duplicate_reorder_delete() {
        let mut c = card();
        let n = |s: &str| ProfileName::new(s).unwrap();
        c.add_profile(&n("Code")).unwrap();
        assert_eq!(names(&c), ["Welcome", "Media", "Code"]);
        assert!(c.add_profile(&n("Code")).is_err());
        c.rename_profile("Welcome", &n("Start")).unwrap();
        assert_eq!(names(&c), ["Start", "Media", "Code"]);
        assert!(c.file("/profile_Start/key1.dsb").is_some());
        assert!(
            c.file("/profile_Start/state_dpp.sps").is_none(),
            "state dropped"
        );
        assert!(c.file("/profile_Welcome/config.txt").is_none());
        c.duplicate_profile("Start", &n("Start2")).unwrap();
        assert_eq!(names(&c), ["Start", "Start2", "Media", "Code"]);
        c.reorder_profiles(&[n("Code"), n("Media"), n("Start"), n("Start2")])
            .unwrap();
        assert_eq!(
            c.file("/profile_info.txt").unwrap(),
            b"1 Code\n2 Media\n3 Start\n4 Start2\n"
        );
        assert!(c.reorder_profiles(&[n("Code")]).is_err());
        c.delete_profile("Media").unwrap();
        assert_eq!(names(&c), ["Code", "Start", "Start2"]);
        assert!(!c.files().keys().any(|p| p.starts_with("/profile_Media/")));
    }

    #[test]
    fn release_script_removed_when_empty() {
        let mut c = card();
        c.set_script("Welcome", k(1), ScriptKind::Release, "KEYUP A")
            .unwrap();
        c.set_bytecode("Welcome", k(1), ScriptKind::Release, vec![1]);
        c.set_script("Welcome", k(1), ScriptKind::Release, "")
            .unwrap();
        assert!(c.file("/profile_Welcome/key1-release.txt").is_none());
        assert!(c.file("/profile_Welcome/key1-release.dsb").is_none());
    }

    #[test]
    fn validate_reports_firmware_view() {
        let c = Card::from_files([
            (
                "/profile_info.txt",
                b"1 Welcome\n2 Gone\n40 Big\n1 Dup\n".to_vec(),
            ),
            ("/profile_Welcome/config.txt", b"z1 Photoshop\n".to_vec()),
            ("/profile_Welcome/key1.txt", b"STRING x".to_vec()),
            ("/profile_Big/config.txt", b"".to_vec()),
            ("/profile_Dup/config.txt", b"".to_vec()),
            ("/profile_Orphan/config.txt", b"".to_vec()),
        ]);
        let p = c.validate();
        assert!(p.contains(&Problem::ProfileFolderMissing {
            name: "Gone".into()
        }));
        assert!(p.contains(&Problem::ProfileNumberOutOfRange {
            number: 40,
            name: "Big".into()
        }));
        assert!(p.contains(&Problem::DuplicateProfileNumber { number: 1 }));
        assert!(p.contains(&Problem::UnlistedProfileFolder {
            dir: "/profile_Orphan".into()
        }));
        // Number 1 is taken by "Dup" (last line wins), so Welcome is not loaded
        // and its key name is not checked.
        assert!(
            !p.iter()
                .any(|x| matches!(x, Problem::KeyNameTooLong { .. }))
        );
    }

    #[test]
    fn validate_key_names_and_bytecode() {
        let mut c = card();
        c.edit_config("Welcome", |cfg| cfg.set_key_name(k(1), Some("Photoshop")))
            .unwrap();
        c.set_script("Welcome", k(2), ScriptKind::Press, "STRING a")
            .unwrap();
        c.set_bytecode(
            "Welcome",
            k(1),
            ScriptKind::Press,
            vec![0; MAX_BYTECODE_LEN + 1],
        );
        let p = c.validate();
        let msgs: Vec<String> = p.iter().map(ToString::to_string).collect();
        assert!(
            msgs.iter()
                .any(|m| m.contains("the screen shows \"Photosh\"")),
            "{msgs:?}"
        );
        assert!(
            p.iter()
                .any(|x| matches!(x, Problem::MissingBytecode { key, .. } if key.get() == 2))
        );
        assert!(
            p.iter()
                .any(|x| matches!(x, Problem::ScriptTooLarge { len, .. } if *len == 57_345))
        );
    }

    #[test]
    fn too_many_profiles() {
        let mut files = vec![];
        let mut info = String::new();
        for i in 1..=31u32 {
            info.push_str(&format!("{i} P{i}\n"));
            files.push((format!("/profile_P{i}/config.txt"), vec![]));
        }
        info.push_str("0 Zero\n");
        files.push(("/profile_Zero/config.txt".into(), vec![]));
        files.push(("/profile_info.txt".into(), info.into_bytes()));
        let c = Card::from_files(files);
        assert!(
            c.validate()
                .contains(&Problem::TooManyProfiles { count: 32, max: 31 })
        );
    }

    #[test]
    fn dir_round_trip() {
        let c = card();
        let tmp = tempfile::tempdir().unwrap();
        c.write_dir(tmp.path()).unwrap();
        std::fs::write(tmp.path().join(".DS_Store"), b"x").unwrap();
        assert_eq!(Card::from_dir(tmp.path()).unwrap(), c);
    }
}
