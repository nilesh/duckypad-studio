# E5 Save safely

**Release:** 0.3.0-beta.1  
**Branch:** `epic/E5-dp-sync`

## User context

**Who:** Nilesh, saving changes to the duckyPad.

**Why:** Saves touch the real card; they must be backed up, minimal, recoverable and verified.

## Steps

1. Dump the card (MD5 cache from recent backups).
2. Take a full timestamped backup.
3. Diff the edited card into a file plan.
4. Journal and apply the plan with BUSY backoff.
5. Reset, reconnect by serial, re-dump and verify.
6. If interrupted, resume or restore on next connect.

## Touchpoints

- Save sheet with the plan and progress
- Recovery prompt after an unplug
- Backups screen

## Data flow

```mermaid
flowchart LR
  dev[(Device)] -->|dump| snap[Snapshot]
  snap --> bk[(Backup store)]
  draft[Edited card] --> plan[Diff plan]
  snap --> plan
  plan --> jr[(Journal)] --> apply[Apply] --> dev
  apply --> verify[Reset + re-dump + compare]
```

## Stories

| Story | Title | Status |
| --- | --- | --- |
| DPS-060 | Dump the card with MD5 skip | Draft |
| DPS-061 | Fetch the root files the dump skips | Draft |
| DPS-062 | Timestamped backup store | Draft |
| DPS-063 | Diff a draft card into a file plan | Draft |
| DPS-064 | Journal and apply the plan | Draft |
| DPS-065 | Reset, re-dump and verify | Draft |
| DPS-066 | Resume or restore after an interrupted save | Draft |

Issue numbers are added when the issues are created (`planning/publish.sh`).
