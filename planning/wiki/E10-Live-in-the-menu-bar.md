# E10 Live in the menu bar

**Release:** 1.1.0  
**Branch:** `epic/E10-menu-bar`

## User context

**Who:** Nilesh, with the main window closed most of the day.

**Why:** Switching has to keep going without the window, start with the Mac, and stay out of the Dock if he wants.

## Steps

1. With auto-switch on, close the main window. The app keeps running in the menu bar, showing the duckyPad's profile ("Numpad").
2. Click the menu bar item: status line, Pause switching, Open duckyPad Studio, settings and Quit.
3. Pause switching for a demo. The item shows Paused until Resume switching.
4. Turn on Start at login. After a restart the switcher runs in the menu bar with no window.
5. Turn on Hide Dock icon. The app leaves the Dock and the app switcher.
6. Quit from the menu, or with Cmd+Q.

## Touchpoints

- Menu bar item and its menu
- Dock icon
- System Settings › General › Login Items
- Pain point: on a crowded menu bar macOS can hide the item; opening the app again from Finder shows the window

## Data flow

```mermaid
flowchart LR
  item[NSStatusItem menu] --> app[duckypad-studio]
  app --> sw[Auto-switcher E9]
  sw -->|profile name or Paused| item
  app --> login[SMAppService.mainApp]
  app --> dock[NSApplication activation policy]
```

## Stories

| Story | Title | Status |
| --- | --- | --- |
| DPS-120 | Menu bar item and menu | Ready |
| DPS-121 | Hide Dock icon setting | Ready |
| DPS-122 | Start at login | Ready |

Issue numbers are added when the issues are created (`planning/publish.sh`).
