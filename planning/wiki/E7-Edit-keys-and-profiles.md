# E7 Edit keys and profiles

**Release:** 0.2.0-beta.1  
**Branch:** `epic/E7-app`

## User context

**Who:** Nilesh, editing keys and profiles daily.

**Why:** The app replaces the official configurator.

## Steps

1. Open the app; the device drawing shows the current profile.
2. Click a key; edit name, colour, options and script.
3. Switch or manage profiles from the switcher.
4. Save; review the plan and watch progress.
5. Restore an older backup if needed.

## Touchpoints

- Title bar
- Device drawing and OLED preview
- Key editor
- Save sheet
- Backups screen
- Help

## Data flow

```mermaid
flowchart LR
  ui[GPUI views] --> ws[Workspace model] --> model[dp-model]
  ws --> device[dp-device] --> pad[(duckyPad)]
  ws --> sync[dp-sync]
```

## Stories

| Story | Title | Status |
| --- | --- | --- |
| DPS-080 | App shell: window, Workspace model, background tasks, title bar | Draft |
| DPS-081 | Device panel and connection status | Draft |
| DPS-082 | Device drawing with XDA keycaps and OLED preview | Draft |
| DPS-083 | Key editor: name, colour, options | Draft |
| DPS-084 | Script editor with highlighting, diagnostics and size counter | Draft |
| DPS-085 | Profile switcher and menu | Draft |
| DPS-086 | Profile settings panel | Draft |
| DPS-087 | Save sheet with plan, progress and recovery | Draft |
| DPS-088 | Backups screen: list, compare, restore | Draft |
| DPS-089 | Device settings and keymaps | Draft |
| DPS-090 | Permissions onboarding | Draft |
| DPS-091 | Help screen with app topics | Draft |

Issue numbers are added when the issues are created (`planning/publish.sh`).
