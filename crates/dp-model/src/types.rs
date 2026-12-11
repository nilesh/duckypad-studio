use crate::ModelError;

/// A key on the 3x5 grid: 1 (top left) to 15 (bottom right).
///
/// `config.txt` and the key file names use these numbers. The `+` and `-`
/// buttons (16 and 17 in scripts) have no entries in `config.txt` on this model
/// (`MECH_OBSW_COUNT` limits `z<N>` and `SWCOLOR_<N>` in `parse_profile_config_line`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeyId(u8);

impl KeyId {
    pub const COUNT: u8 = 15;

    pub fn new(n: u8) -> Result<Self, ModelError> {
        if (1..=Self::COUNT).contains(&n) {
            Ok(KeyId(n))
        } else {
            Err(ModelError::KeyOutOfRange(n))
        }
    }

    pub fn get(self) -> u8 {
        self.0
    }

    pub fn all() -> impl Iterator<Item = KeyId> {
        (1..=Self::COUNT).map(KeyId)
    }
}

impl std::fmt::Display for KeyId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// An RGB colour, 0 to 255 per channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// Default profile background of a new profile in the official configurator
    /// (`dp_profile.__init__` in `duck_objs.py`).
    pub const DEFAULT_BG: Rgb = Rgb(84, 22, 180);

    /// The colour the firmware uses while a key is held when no `KEYDOWN_COLOR`
    /// is set: `255 - channel` (`parse_profile_config_line`).
    pub fn inverse(self) -> Rgb {
        Rgb(255 - self.0, 255 - self.1, 255 - self.2)
    }

    pub(crate) fn to_words(self) -> String {
        format!("{} {} {}", self.0, self.1, self.2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_range() {
        assert!(KeyId::new(0).is_err());
        assert!(KeyId::new(16).is_err());
        assert_eq!(KeyId::new(15).unwrap().get(), 15);
        assert_eq!(KeyId::all().count(), 15);
    }

    #[test]
    fn inverse() {
        assert_eq!(Rgb(128, 0, 255).inverse(), Rgb(127, 255, 0));
    }
}
