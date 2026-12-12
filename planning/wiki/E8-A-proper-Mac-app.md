# E8 A proper Mac app

**Release:** 0.2.0-beta.1  
**Branch:** `epic/E8-macos`

## User context

**Who:** Nilesh, installing and running the app on macOS 15.

**Why:** A signed app keeps permissions and feels native.

## Steps

1. Install the app bundle.
2. First launch explains Input Monitoring if needed.
3. Pick colours with the macOS colour panel.
4. See the C2 icon in Dock and menu bar.

## Touchpoints

- Permission onboarding
- NSColorPanel
- Gatekeeper

## Data flow

```mermaid
flowchart LR
  app[duckyPad Studio.app] --> macos[dp-macos] --> appkit[AppKit / IOKit]
```

## Stories

| Story | Title | Status |
| --- | --- | --- |
| DPS-100 | Input Monitoring check and request | Ready |
| DPS-101 | Bridge to the system colour panel | Ready |
| DPS-102 | App icon assets | Ready |
| DPS-103 | Hardened runtime and notarisation | Draft |

Issue numbers are added when the issues are created (`planning/publish.sh`).
