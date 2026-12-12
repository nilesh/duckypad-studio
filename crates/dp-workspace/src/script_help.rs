//! The duckyScript reference in the script editor's help sidebar (DPS-094).
//!
//! Each entry was checked on 12 Dec 2026 against the duckyScript reference
//! (`duckyscript_info.html`) and the duckyPad (2020) firmware 3.0.4 VM
//! (`ds_vm.c`): every command here compiles to an opcode that VM runs, and
//! limits are the 2020 ones (15 keys, a 128 x 64 screen). Commands the 2020
//! model does not run are left out. Tests compile every example.

/// One help entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HelpEntry {
    pub topic: &'static str,
    /// Shown in the list, e.g. `KEYDOWN / KEYUP`.
    pub title: &'static str,
    pub syntax: &'static str,
    pub description: &'static str,
    /// One line for the list.
    pub short: &'static str,
    /// Inserted by Insert at cursor; compiles on its own.
    pub example: &'static str,
    /// Words offered as suggestions while typing.
    pub keywords: &'static [&'static str],
}

/// Topics in the order of the sidebar's chips.
pub const HELP_TOPICS: [&str; 8] = [
    "Typing", "Keys", "Timing", "Mouse", "Logic", "Screen", "Lights", "Profiles",
];

pub const HELP_ENTRIES: &[HelpEntry] = &[
    HelpEntry {
        topic: "Typing",
        title: "STRING",
        syntax: "STRING text",
        description: "Types the text after it as written, with no Enter at the end. It uses the keyboard layout set on the duckyPad.",
        short: "Type text",
        example: "STRING Hello, world",
        keywords: &["STRING"],
    },
    HelpEntry {
        topic: "Typing",
        title: "STRINGLN",
        syntax: "STRINGLN text",
        description: "Types the text, then presses Enter.",
        short: "Type text, then Enter",
        example: "STRINGLN git status",
        keywords: &["STRINGLN"],
    },
    HelpEntry {
        topic: "Keys",
        title: "Key combos",
        syntax: "CTRL SHIFT P",
        description: "Keys on one line are pressed together: pressed left to right, then released right to left. Modifiers include CTRL, SHIFT, ALT, OPTION, COMMAND and WINDOWS.",
        short: "Press keys together",
        example: "COMMAND SHIFT 4",
        keywords: &[
            "CTRL", "SHIFT", "ALT", "OPTION", "COMMAND", "WINDOWS", "GUI",
        ],
    },
    HelpEntry {
        topic: "Keys",
        title: "Named keys",
        syntax: "ENTER",
        description: "Single keys by name, for example ENTER, TAB, ESC, SPACE, BACKSPACE, DELETE, UP, DOWN, LEFT, RIGHT, HOME, END, PAGEUP, PAGEDOWN and F1 to F24.",
        short: "Enter, Tab, arrows, F keys",
        example: "TAB",
        keywords: &[
            "ENTER",
            "TAB",
            "ESC",
            "SPACE",
            "BACKSPACE",
            "DELETE",
            "UP",
            "DOWN",
            "LEFT",
            "RIGHT",
            "HOME",
            "END",
            "PAGEUP",
            "PAGEDOWN",
        ],
    },
    HelpEntry {
        topic: "Keys",
        title: "KEYDOWN / KEYUP",
        syntax: "KEYDOWN key",
        description: "KEYDOWN holds a key down until KEYUP lets it go. Put KEYUP in the When released script to hold a key for as long as you press the duckyPad key.",
        short: "Hold a key, let it go later",
        example: "KEYDOWN SHIFT",
        keywords: &["KEYDOWN", "KEYUP"],
    },
    HelpEntry {
        topic: "Keys",
        title: "REPEAT",
        syntax: "REPEAT n",
        description: "Runs the line before it n more times: after REPEAT 10 that line has run 11 times in all.",
        short: "Run the line before again",
        example: "TAB\nREPEAT 3",
        keywords: &["REPEAT"],
    },
    HelpEntry {
        topic: "Keys",
        title: "Media keys",
        syntax: "MK_VOLUP",
        description: "Media keys: MK_VOLUP, MK_VOLDOWN, MK_MUTE, MK_PREV, MK_NEXT, MK_PP (play or pause) and MK_STOP.",
        short: "Volume, play, next track",
        example: "MK_PP",
        keywords: &[
            "MK_VOLUP",
            "MK_VOLDOWN",
            "MK_MUTE",
            "MK_PREV",
            "MK_NEXT",
            "MK_PP",
            "MK_STOP",
        ],
    },
    HelpEntry {
        topic: "Timing",
        title: "DELAY",
        syntax: "DELAY ms",
        description: "Waits this many milliseconds before the next line. 1000 is one second.",
        short: "Wait, in milliseconds",
        example: "DELAY 200",
        keywords: &["DELAY"],
    },
    HelpEntry {
        topic: "Timing",
        title: "DEFAULTDELAY",
        syntax: "DEFAULTDELAY ms",
        description: "Sets the wait in milliseconds after key presses that are not typed text, from here on. It starts at 20. Raise it if the computer misses keys.",
        short: "Wait between key presses",
        example: "DEFAULTDELAY 30",
        keywords: &["DEFAULTDELAY"],
    },
    HelpEntry {
        topic: "Timing",
        title: "DEFAULTCHARDELAY",
        syntax: "DEFAULTCHARDELAY ms",
        description: "Sets the wait in milliseconds between typed characters, from here on. It starts at 20.",
        short: "Wait between typed characters",
        example: "DEFAULTCHARDELAY 10",
        keywords: &["DEFAULTCHARDELAY"],
    },
    HelpEntry {
        topic: "Mouse",
        title: "LMOUSE / RMOUSE / MMOUSE",
        syntax: "LMOUSE",
        description: "Clicks the left, right or middle mouse button. Use with KEYDOWN and KEYUP to hold a button.",
        short: "Click a mouse button",
        example: "LMOUSE",
        keywords: &["LMOUSE", "RMOUSE", "MMOUSE"],
    },
    HelpEntry {
        topic: "Mouse",
        title: "MOUSE_MOVE",
        syntax: "MOUSE_MOVE x y",
        description: "Moves the pointer x pixels right and y pixels up. Negative numbers move left and down. Turn off mouse acceleration for exact moves.",
        short: "Move the pointer",
        example: "MOUSE_MOVE 100 0",
        keywords: &["MOUSE_MOVE"],
    },
    HelpEntry {
        topic: "Mouse",
        title: "MOUSE_SCROLL",
        syntax: "MOUSE_SCROLL h v",
        description: "Scrolls h lines right and v lines up. Negative numbers scroll left and down.",
        short: "Scroll",
        example: "MOUSE_SCROLL 0 -3",
        keywords: &["MOUSE_SCROLL"],
    },
    HelpEntry {
        topic: "Logic",
        title: "VAR",
        syntax: "VAR $name = value",
        description: "Makes a variable. Variables hold whole numbers from −2,147,483,648 to 2,147,483,647.",
        short: "Make a variable",
        example: "VAR $count = 0",
        keywords: &["VAR"],
    },
    HelpEntry {
        topic: "Logic",
        title: "IF / END_IF",
        syntax: "IF condition THEN … END_IF",
        description: "Runs the lines inside when the condition is not zero. ELSE IF and ELSE can follow.",
        short: "Run lines only sometimes",
        example: "VAR $count = 4\nIF $count > 3 THEN\n    STRING many\nEND_IF",
        keywords: &["IF", "ELSE", "END_IF", "THEN"],
    },
    HelpEntry {
        topic: "Logic",
        title: "WHILE / END_WHILE",
        syntax: "WHILE condition … END_WHILE",
        description: "Runs the lines inside again and again while the condition is not zero.",
        short: "Repeat while true",
        example: "VAR $i = 0\nWHILE $i < 3\n    TAB\n    $i = $i + 1\nEND_WHILE",
        keywords: &["WHILE", "END_WHILE"],
    },
    HelpEntry {
        topic: "Logic",
        title: "Comments",
        syntax: "// text",
        description: "The rest of a line after // is a note for you. The duckyPad ignores it.",
        short: "A note the duckyPad ignores",
        example: "// Open the command palette",
        keywords: &[],
    },
    HelpEntry {
        topic: "Logic",
        title: "HALT",
        syntax: "HALT",
        description: "Stops the script at once.",
        short: "Stop the script",
        example: "HALT",
        keywords: &["HALT"],
    },
    HelpEntry {
        topic: "Screen",
        title: "OLED_PRINT",
        syntax: "OLED_PRINT text",
        description: "Writes text into the screen buffer at the cursor. OLED_CURSOR x y sets the cursor (x 0 to 127, y 0 to 63), OLED_CLEAR empties the buffer, and OLED_UPDATE shows it.",
        short: "Write on the screen",
        example: "OLED_CLEAR\nOLED_CURSOR 0 10\nOLED_PRINT Saving\nOLED_UPDATE",
        keywords: &["OLED_PRINT", "OLED_CURSOR", "OLED_CLEAR", "OLED_UPDATE"],
    },
    HelpEntry {
        topic: "Screen",
        title: "OLED_RESTORE",
        syntax: "OLED_RESTORE",
        description: "Puts back the normal screen with the profile and key names. No OLED_UPDATE is needed.",
        short: "Back to the key names",
        example: "OLED_RESTORE",
        keywords: &["OLED_RESTORE"],
    },
    HelpEntry {
        topic: "Lights",
        title: "SWC_SET",
        syntax: "SWC_SET n r g b",
        description: "Sets the light of key n to red, green and blue values from 0 to 255. n is 0 for the key running the script, or 1 to 15.",
        short: "Change a key's light",
        example: "SWC_SET 0 0 255 0",
        keywords: &["SWC_SET"],
    },
    HelpEntry {
        topic: "Lights",
        title: "SWC_RESET",
        syntax: "SWC_RESET n",
        description: "Puts key n back to its colour from the profile. n is 0 for this key, 1 to 15 for one key, or 99 for every key.",
        short: "Put a key's colour back",
        example: "SWC_RESET 0",
        keywords: &["SWC_RESET"],
    },
    HelpEntry {
        topic: "Profiles",
        title: "GOTO_PROFILE",
        syntax: "GOTO_PROFILE name",
        description: "Switches to the profile with this exact name (capitals count) and ends the script.",
        short: "Switch to a profile",
        example: "GOTO_PROFILE Numpad",
        keywords: &["GOTO_PROFILE"],
    },
    HelpEntry {
        topic: "Profiles",
        title: "PREV / NEXT_PROFILE",
        syntax: "NEXT_PROFILE",
        description: "Switches to the next profile (NEXT_PROFILE) or the one before (PREV_PROFILE).",
        short: "Step through profiles",
        example: "NEXT_PROFILE",
        keywords: &["NEXT_PROFILE", "PREV_PROFILE"],
    },
    HelpEntry {
        topic: "Profiles",
        title: "DP_SLEEP",
        syntax: "DP_SLEEP",
        description: "Turns off the duckyPad's lights and screen and ends the script. Any key wakes it.",
        short: "Put the duckyPad to sleep",
        example: "DP_SLEEP",
        keywords: &["DP_SLEEP"],
    },
];

/// Entries of a topic, or matching a search (title, words and description).
pub fn help_entries(topic: Option<&str>, query: &str) -> Vec<&'static HelpEntry> {
    let q = query.trim().to_lowercase();
    HELP_ENTRIES
        .iter()
        .filter(|e| {
            if q.is_empty() {
                topic.is_none_or(|t| e.topic == t)
            } else {
                e.title.to_lowercase().contains(&q)
                    || e.short.to_lowercase().contains(&q)
                    || e.description.to_lowercase().contains(&q)
                    || e.keywords.iter().any(|k| k.to_lowercase().contains(&q))
            }
        })
        .collect()
}

/// Suggestions for a word being typed: keywords that start with it, with the
/// entry that explains them. Empty for fewer than two letters.
pub fn suggestions(prefix: &str) -> Vec<(&'static str, &'static HelpEntry)> {
    let p = prefix.to_uppercase();
    if p.chars().count() < 2 {
        return Vec::new();
    }
    let mut out: Vec<(&'static str, &'static HelpEntry)> = HELP_ENTRIES
        .iter()
        .flat_map(|e| e.keywords.iter().map(move |k| (*k, e)))
        .filter(|(k, _)| k.starts_with(&p) && *k != p)
        .collect();
    out.sort_by_key(|(k, _)| (k.len(), *k));
    out.dedup_by_key(|(k, _)| *k);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use dp_script::KeyFlags;

    #[test]
    fn every_example_compiles_for_the_2020_vm() {
        for e in HELP_ENTRIES {
            let d = crate::diagnose(e.example, KeyFlags::default(), None);
            assert!(d.is_ok(), "{}: {:?}", e.title, d);
        }
    }

    #[test]
    fn every_keyword_is_a_compiler_keyword() {
        for e in HELP_ENTRIES {
            for k in e.keywords {
                assert!(
                    dp_script::tables::DS_KEYWORDS.contains(k),
                    "{} in {}",
                    k,
                    e.title
                );
            }
        }
    }

    #[test]
    fn every_entry_has_a_known_topic() {
        for e in HELP_ENTRIES {
            assert!(HELP_TOPICS.contains(&e.topic), "{}", e.title);
        }
    }

    #[test]
    fn insert_example() {
        let e = help_entries(None, "delay")
            .into_iter()
            .find(|e| e.title == "DELAY")
            .unwrap();
        assert_eq!(e.example, "DELAY 200");
    }

    #[test]
    fn suggestions_for_def() {
        let s: Vec<&str> = suggestions("def").into_iter().map(|(k, _)| k).collect();
        assert_eq!(s, vec!["DEFAULTDELAY", "DEFAULTCHARDELAY"]);
        assert!(suggestions("D").is_empty());
    }
}
