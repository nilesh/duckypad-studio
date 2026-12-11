# E3 Understand the card

**Release:** 0.1.0-beta.1  
**Branch:** `epic/E3-dp-model`

## User context

**Who:** Nilesh, opening his card in the app. Expects to see the same profiles, names and colours as on the device.

**Why:** The app must read the card exactly as firmware 3.0.4 does and never lose lines it does not understand.

## Steps

1. The dump arrives as a map of SD path to bytes.
2. `profile_info.txt` gives the profile order; entries the firmware skips are flagged.
3. Each `config.txt` gives key names, colours and options; Pro lines are kept but hidden.
4. Device settings and keymaps are read for display.
5. Validation lists every problem against 2020 limits.
6. Edits change only the lines they touch; an unedited card writes back byte-identical.

## Touchpoints

- Profile list in the switcher
- Key names on the device drawing (7 characters)
- Validation messages in the save sheet

## Data flow

```mermaid
erDiagram
  CARD ||--|| PROFILE_INFO : "profile_info.txt"
  CARD ||--o{ PROFILE : "profile_<name>/"
  CARD ||--o| DEVICE_SETTINGS : "dpp_config.txt"
  CARD ||--o{ KEYMAP : "keymaps/dpkm_*.txt"
  PROFILE ||--|| CONFIG : "config.txt"
  PROFILE ||--o{ KEY_SCRIPT : "key<N>[-release].txt"
  PROFILE ||--o{ BYTECODE : "key<N>[-release].dsb"
  CONFIG ||--o{ CONFIG_LINE : "z, ab, dr, BG_COLOR, SWCOLOR_ ..."

```

## Stories

| Story | Title | Status |
| --- | --- | --- |
| DPS-030 | Parse and write profile_info.txt | Ready |
| DPS-031 | Parse and write config.txt, keeping unknown lines verbatim | Ready |
| DPS-032 | Parse and write dpp_config.txt | Ready |
| DPS-033 | Parse keymap files | Ready |
| DPS-034 | Validate against the duckyPad (2020) limits | Ready |
| DPS-035 | Round-trip fixtures from the upstream sample profiles | Ready |

Issue numbers are added when the issues are created (`planning/publish.sh`).
