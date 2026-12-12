//! The official keyboard layouts (`duckyPad/sample_profiles/keymaps`, MIT),
//! offered by Add layout (DPS-089). English (US) is built into the firmware.

/// `(file name, contents)` for each vendored layout.
pub const KEYMAPS: &[(&str, &str)] = &[
    (
        "dpkm_Belgium.txt",
        include_str!("../../../vendor/upstream/duckyPad/sample_profiles/keymaps/dpkm_Belgium.txt"),
    ),
    (
        "dpkm_Colemak DH.txt",
        include_str!(
            "../../../vendor/upstream/duckyPad/sample_profiles/keymaps/dpkm_Colemak DH.txt"
        ),
    ),
    (
        "dpkm_Danish.txt",
        include_str!("../../../vendor/upstream/duckyPad/sample_profiles/keymaps/dpkm_Danish.txt"),
    ),
    (
        "dpkm_Dvorak (US).txt",
        include_str!(
            "../../../vendor/upstream/duckyPad/sample_profiles/keymaps/dpkm_Dvorak (US).txt"
        ),
    ),
    (
        "dpkm_English (UK).txt",
        include_str!(
            "../../../vendor/upstream/duckyPad/sample_profiles/keymaps/dpkm_English (UK).txt"
        ),
    ),
    (
        "dpkm_Finnish.txt",
        include_str!("../../../vendor/upstream/duckyPad/sample_profiles/keymaps/dpkm_Finnish.txt"),
    ),
    (
        "dpkm_French (CA).txt",
        include_str!(
            "../../../vendor/upstream/duckyPad/sample_profiles/keymaps/dpkm_French (CA).txt"
        ),
    ),
    (
        "dpkm_French.txt",
        include_str!("../../../vendor/upstream/duckyPad/sample_profiles/keymaps/dpkm_French.txt"),
    ),
    (
        "dpkm_German.txt",
        include_str!("../../../vendor/upstream/duckyPad/sample_profiles/keymaps/dpkm_German.txt"),
    ),
    (
        "dpkm_German_macOS.txt",
        include_str!(
            "../../../vendor/upstream/duckyPad/sample_profiles/keymaps/dpkm_German_macOS.txt"
        ),
    ),
    (
        "dpkm_Hungarian.txt",
        include_str!(
            "../../../vendor/upstream/duckyPad/sample_profiles/keymaps/dpkm_Hungarian.txt"
        ),
    ),
    (
        "dpkm_Italian.txt",
        include_str!("../../../vendor/upstream/duckyPad/sample_profiles/keymaps/dpkm_Italian.txt"),
    ),
    (
        "dpkm_Japan.txt",
        include_str!("../../../vendor/upstream/duckyPad/sample_profiles/keymaps/dpkm_Japan.txt"),
    ),
    (
        "dpkm_Spanish.txt",
        include_str!("../../../vendor/upstream/duckyPad/sample_profiles/keymaps/dpkm_Spanish.txt"),
    ),
];

/// Display name: `dpkm_French (CA).txt` becomes `French (CA)`.
pub fn layout_name(file_name: &str) -> &str {
    file_name
        .strip_prefix("dpkm_")
        .and_then(|s| s.strip_suffix(".txt"))
        .unwrap_or(file_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_vendored_layout_parses() {
        assert_eq!(KEYMAPS.len(), 14);
        for (name, text) in KEYMAPS {
            dp_model::Keymap::parse(name, text).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        assert_eq!(layout_name("dpkm_French (CA).txt"), "French (CA)");
    }
}
