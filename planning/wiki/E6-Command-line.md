# E6 Command line

**Release:** 0.1.0-beta.1  
**Branch:** `epic/E6-dp-cli`

## User context

**Who:** Nilesh or a developer at a terminal.

**Why:** Device behaviour must be testable without the UI.

## Steps

1. `dp-cli info` shows the device.
2. `dp-cli dump ./backup` copies the card.
3. `dp-cli compile` builds a script.
4. `dp-cli push ./card` shows a plan and asks before writing.

## Touchpoints

- Terminal prompts
- Exit codes for scripts

## Data flow

```mermaid
flowchart LR
  cli[dp-cli] --> device[dp-device] --> proto[dp-proto]
  cli --> sync[dp-sync] --> model[dp-model]
  cli --> script[dp-script]
```

## Stories

| Story | Title | Status |
| --- | --- | --- |
| DPS-070 | dp-cli info and goto-profile | Ready |
| DPS-071 | dp-cli dump and diff | Ready |
| DPS-072 | dp-cli compile | Ready |
| DPS-073 | dp-cli push with backup, plan and confirmation | Ready |
| DPS-074 | Hardware test scenarios | Ready |

Issue numbers are added when the issues are created (`planning/publish.sh`).
