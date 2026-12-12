# E9 Follow the app in front

**Release:** 1.1.0  
**Branch:** `epic/E9-autoswitch`

## User context

**Who:** Nilesh, moving between a terminal, a browser and other apps all day, with the duckyPad next to the keyboard.

**Why:** The duckyPad should show the keys for the app in front without pressing + or −. The official autoswitcher is a separate app that has to be started with sudo from a terminal on macOS.

## Steps

1. Open the Auto-switch tab. The app finds the official autoswitcher's rules and offers to import them.
2. Check the import preview ("Ghostty → Numpad", "Cra → Browser") and import. Rules whose profile is not on the duckyPad are tagged.
3. Add a rule: pick Safari from the running apps and Browser from the duckyPad's profiles.
4. Switch to Ghostty. The duckyPad changes to Numpad within half a second, waking up if it was asleep.
5. Press + on the duckyPad, then switch away and back. The switcher sees the device's real profile and switches again.
6. Start a save in the configurator. Switching pauses during the save and picks up the app in front when the device is ready again.
7. Leave "When no rule matches" on Stay on the current profile.

## Touchpoints

- Auto-switch tab with an On, Off or Paused tag in the title bar
- Rule list and rule editor
- Import preview
- The duckyPad's OLED and key lights
- Device panel line: Auto-switch on, last switch
- Pain point: profile names are matched exactly (case-sensitive) by the firmware
- Pain point: window-title rules come later (DPS-115); imported title conditions are kept but not used yet

## Data flow

```mermaid
flowchart LR
  ws[NSWorkspace: app activated] --> obs[dp-macos observer]
  obs --> pol[dp-autoswitch policy]
  rules[(autoswitch.json)] --> pol
  snap[Card snapshot: profile names] --> pol
  pol -->|goto profile by name 0x17| dev[dp-device]
  dev -->|get info 0x00: current profile| pol
  dev --> pad[(duckyPad)]
  imp[official config.txt] -->|import| rules
```

## Stories

| Story | Title | Status |
| --- | --- | --- |
| DPS-110 | Rule model, storage and matcher | Ready |
| DPS-111 | Frontmost-app observer | Ready |
| DPS-112 | Switch policy | Ready |
| DPS-113 | Auto-switch screen | Ready |
| DPS-114 | Import rules from the official autoswitcher | Ready |
| DPS-115 | Window-title rules via Accessibility | Draft |
| DPS-116 | Set the device clock on connect | Ready |

Issue numbers are added when the issues are created (`planning/publish.sh`).
