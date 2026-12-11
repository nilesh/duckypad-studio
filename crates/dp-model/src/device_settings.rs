//! `/dpp_config.txt`, written by the firmware (`save_settings` in `profiles.c`):
//!
//! ```text
//! sleep_index <n>
//! brightness_index <n>
//! last_profile <n>
//! fw_ver <x.y.z>
//! kb_layout <file name>
//! ```

/// Sleep timeout for each index, in seconds; `None` means never
/// (`sleep_after_ms_index_to_time_lookup` in firmware `keypress_task.c`).
pub const SLEEP_SECONDS: [Option<u32>; 7] = [
    Some(120),
    Some(300),
    Some(900),
    Some(1800),
    Some(3600),
    Some(7200),
    None,
];
/// Brightness percent for each index (`brightness_index_to_percent_lookup` in
/// firmware `neopixel.c`).
pub const BRIGHTNESS_PERCENT: [u8; 5] = [100, 70, 50, 20, 0];

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeviceSettings {
    pub sleep_index: u32,
    pub brightness_index: u32,
    pub last_profile: u32,
    pub fw_ver: Option<String>,
    pub kb_layout: Option<String>,
}

impl DeviceSettings {
    /// Parses like `load_settings`: prefix match, `atoi` on the value, brightness
    /// clamped to the last level.
    pub fn parse(text: &str) -> Self {
        let mut s = DeviceSettings::default();
        for raw in text.lines() {
            let line = raw.trim_end_matches('\r');
            if let Some(v) = line.strip_prefix("sleep_index ") {
                s.sleep_index = atoi(v);
            } else if let Some(v) = line.strip_prefix("brightness_index ") {
                s.brightness_index = atoi(v);
            } else if let Some(v) = line.strip_prefix("last_profile ") {
                s.last_profile = atoi(v);
            } else if let Some(v) = line.strip_prefix("fw_ver ") {
                s.fw_ver = Some(v.trim().to_string());
            } else if let Some(v) = line.strip_prefix("kb_layout ") {
                s.kb_layout = Some(v.to_string());
            }
        }
        let max = u32::try_from(BRIGHTNESS_PERCENT.len()).unwrap_or(1) - 1;
        s.brightness_index = s.brightness_index.min(max);
        s
    }

    pub fn sleep_after_seconds(&self) -> Option<u32> {
        usize::try_from(self.sleep_index)
            .ok()
            .and_then(|i| SLEEP_SECONDS.get(i).copied())
            .flatten()
    }

    pub fn brightness_percent(&self) -> Option<u8> {
        usize::try_from(self.brightness_index)
            .ok()
            .and_then(|i| BRIGHTNESS_PERCENT.get(i).copied())
    }

    /// Layout name without the `dpkm_` prefix and `.txt` suffix.
    pub fn layout_name(&self) -> Option<&str> {
        self.kb_layout.as_deref().map(|f| {
            let f = f.strip_prefix("dpkm_").unwrap_or(f);
            f.strip_suffix(".txt").unwrap_or(f)
        })
    }
}

fn atoi(s: &str) -> u32 {
    let d: String = s
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    d.parse().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firmware_default() {
        // default_settings_file in profiles.c
        let s = DeviceSettings::parse(
            "sleep_index 0\nbrightness_index 0\nlast_profile 1\nfw_ver 0.0.0\nkb_layout dpkm_English (US).txt\n",
        );
        assert_eq!(s.sleep_index, 0);
        assert_eq!(s.brightness_index, 0);
        assert_eq!(s.last_profile, 1);
        assert_eq!(s.fw_ver.as_deref(), Some("0.0.0"));
        assert_eq!(s.kb_layout.as_deref(), Some("dpkm_English (US).txt"));
        assert_eq!(s.layout_name(), Some("English (US)"));
        assert_eq!(s.sleep_after_seconds(), Some(120));
        assert_eq!(s.brightness_percent(), Some(100));
    }

    #[test]
    fn brightness_clamped_and_never_sleep() {
        let s = DeviceSettings::parse("brightness_index 9\nsleep_index 6\n");
        assert_eq!(s.brightness_index, 4);
        assert_eq!(s.sleep_after_seconds(), None);
    }
}
