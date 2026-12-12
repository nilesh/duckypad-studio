//! App help topics and search (DPS-091). Topics describe this app; the
//! duckyScript language itself is documented upstream.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HelpTopic {
    pub id: &'static str,
    pub title: &'static str,
    /// Plain paragraphs separated by blank lines.
    pub body: &'static str,
}

pub const TOPICS: &[HelpTopic] = &[
    HelpTopic {
        id: "start",
        title: "Getting started",
        body: "Plug in your duckyPad and choose Read from duckyPad. The app copies every file from the SD card, keeps a backup of it, and shows the profiles.\n\nWhile it reads or saves, the duckyPad's keys pause and the device restarts at the end. That is normal.\n\nWithout a duckyPad you can choose Open folder and pick a copy of an SD card. You can edit it, but saving to a device needs the device.",
    },
    HelpTopic {
        id: "keys",
        title: "Editing keys",
        body: "Click a key on the drawing to select it. The key panel sets its name, colour and options.\n\nThe OLED shows the first 7 characters of a key name, so the name field stops at 7.\n\nPress any key to abort lets you stop a long script by pressing any key. Don't repeat stops the script from running again while you hold the key.\n\nClear key removes the key's scripts, name, colour and options.",
    },
    HelpTopic {
        id: "scripts",
        title: "Writing scripts",
        body: "Each key has an on-press script and an optional on-release script, written in duckyScript.\n\nThe app compiles a script shortly after you stop typing. Errors show the line number in the status line under the editor. The size counter shows the compiled size against the 57,344 bytes the duckyPad (2020) can run.\n\nScripts are stored as plain text on the SD card. Do not put passwords or other secrets in them.",
    },
    HelpTopic {
        id: "profiles",
        title: "Profiles",
        body: "The profile list shows profiles in the order the + and - buttons cycle through them. You can add, duplicate, rename, delete and reorder profiles.\n\nNames are 1 to 15 characters. The duckyPad (2020) loads at most 31 profiles; a profile marked Not loaded is on the card but the firmware skips it.\n\nProfile settings set the background colour, the colour while a key is pressed, and whether unused keys are dimmed.",
    },
    HelpTopic {
        id: "saving",
        title: "Saving to the duckyPad",
        body: "Save compiles every script first. If any script has an error, saving stops and lists the keys to fix.\n\nThe review lists every file that will be written or deleted. Deleting a profile folder needs a second confirmation.\n\nBefore writing, the app reads the card again and takes a full backup. If the card changed since you read it, the save stops and asks you to review again. Only changed files are written. The duckyPad then restarts and the app checks that the card matches.\n\nIf the duckyPad is unplugged during a save, plug it back in and choose Resume. The app finishes the save from where it stopped.",
    },
    HelpTopic {
        id: "backups",
        title: "Backups",
        body: "Every read and every save keeps a full copy of the SD card in ~/Library/Application Support/duckyPad Studio/backups, one folder per device and time.\n\nThe Backups screen lists them, compares one with the card as read, and restores one. Restoring loads the backup as edits; nothing is written until you save and confirm the review.",
    },
    HelpTopic {
        id: "settings",
        title: "Device settings and keyboard layouts",
        body: "Device settings show the sleep time, brightness, keyboard layout and firmware the duckyPad stored. Change them on the device: hold + to open its settings.\n\nKeyboard layouts live in the keymaps folder on the card. Add layout copies one of the official layouts to the card; it is written with your next save.",
    },
    HelpTopic {
        id: "permissions",
        title: "Permissions",
        body: "To talk to the duckyPad, macOS may ask to allow Input Monitoring for duckyPad Studio. The app only uses it to exchange commands with the duckyPad; it does not read your keyboard.\n\nIf you declined, open System Settings > Privacy & Security > Input Monitoring, turn on duckyPad Studio, then choose Retry. You can still open and edit a folder without it.",
    },
    HelpTopic {
        id: "trouble",
        title: "Troubleshooting",
        body: "Disconnected: check the USB cable and try another port. Hubs and adapters sometimes drop the duckyPad when it restarts. While its settings menu is open (hold +), the duckyPad was seen to disappear from USB; leave the menu and it comes back.\n\nBusy: a script is running or the duckyPad menu is open. Wait for the script or leave the menu; the app retries on its own.\n\nRead-only: the firmware is outside 3.0.0 to 3.10.0. You can read and edit, but saving is turned off.\n\nA key does nothing after editing the card by hand: the duckyPad runs compiled .dsb files. Read the card in the app and save it so every script is compiled.",
    },
];

/// Topics matching `query`, best first: title matches before body matches.
/// An empty query returns every topic.
pub fn search(query: &str) -> Vec<&'static HelpTopic> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return TOPICS.iter().collect();
    }
    let mut scored: Vec<(u32, usize, &HelpTopic)> = TOPICS
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            let title = t.title.to_lowercase();
            let body = t.body.to_lowercase();
            let mut score = 0;
            if title.contains(&q) {
                score += 10;
            }
            score += u32::try_from(body.matches(&q).count()).unwrap_or(u32::MAX);
            (score > 0).then_some((score, i, t))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, _, t)| t).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_save() {
        let r = search("save");
        assert_eq!(r.first().map(|t| t.id), Some("saving"));
    }

    #[test]
    fn empty_query_lists_all() {
        assert_eq!(search("  ").len(), TOPICS.len());
    }

    #[test]
    fn no_match_is_empty() {
        assert!(search("zzzz-no-such-thing").is_empty());
    }
}
