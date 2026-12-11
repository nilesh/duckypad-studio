# E2 One safe connection

**Release:** 0.1.0-beta.1  
**Branch:** `epic/E2-dp-device`

## User context

**Who:** Every part of the app that needs the device: configurator, auto-switcher, CLI.

**Why:** Only one owner may hold the HID handle; File Access Mode and BUSY make shared access unsafe.

## Steps

1. App starts; the device actor polls for the duckyPad.
2. Device found; state moves to Ready after query-info.
3. A save takes a file lease; auto-switch requests are dropped meanwhile.
4. BUSY replies are retried with backoff.
5. After writing, the device is reset and found again by serial.
6. Unplug moves to Disconnected and the UI says so.

## Touchpoints

- Connection badge in the title bar
- Permission guidance on `not permitted`
- Read-only banner for unknown firmware

## Data flow

```mermaid
stateDiagram-v2
  [*] --> Disconnected
  Disconnected --> Connecting: device found
  Connecting --> Ready: query-info OK
  Connecting --> Error: not permitted
  Ready --> FileAccess: lease taken
  FileAccess --> Resetting: save done
  Resetting --> Connecting: re-enumerate by serial
  Ready --> Disconnected: unplug
  FileAccess --> Disconnected: unplug
```

## Stories

| Story | Title | Status |
| --- | --- | --- |
| DPS-020 | Device actor that owns the HID handle | Ready |
| DPS-021 | Connection state machine with hot-plug polling | Ready |
| DPS-022 | BUSY backoff and reply timeouts | Ready |
| DPS-023 | Software reset, wait, and re-enumerate by serial | Ready |
| DPS-024 | Exclusive leases for file access | Ready |
| DPS-025 | Firmware range check and read-only mode | Ready |

Issue numbers are added when the issues are created (`planning/publish.sh`).
