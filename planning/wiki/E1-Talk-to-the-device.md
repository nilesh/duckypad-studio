# E1 Talk to the device

**Release:** 0.1.0-beta.1  
**Branch:** `epic/E1-dp-proto`

## User context

**Who:** The app's device layer, acting for Nilesh. Needs typed, checked packets for every firmware 3.0.4 command.

**Why:** Every feature reads or writes the card through 64-byte HID packets. One wrong offset corrupts files.

## Steps

1. Find the duckyPad by VID 0483 / PID D11C and the command interface (usage 0x3A).
2. Open it non-exclusively.
3. Send query-info and decode firmware, serial, profile, sleep and clock.
4. Send file commands and SD dump steps, decoding each reply.
5. In tests, talk to the fake duckyPad instead, with BUSY, unplug and reset injected.

## Touchpoints

- OLED shows `File Access Mode` and LEDs turn grey after any file command (until reset)
- BUSY replies while a macro runs or the settings menu is open

## Data flow

```mermaid
flowchart LR
  req[Request] -->|encode| pkt[Packet 64 B, report 0x05]
  pkt --> tr{Transport}
  tr -->|hidapi| pad[(duckyPad)]
  tr -->|tests| fake[FakeDuckyPad]
  pad -->|report 0x04| rep[Reply]
  fake --> rep
  rep -->|decode| typed[DeviceInfo / DumpSdStep / chunk]
```

## Stories

| Story | Title | Status |
| --- | --- | --- |
| DPS-010 | Encode and decode 64-byte packets and status codes | Ready |
| DPS-011 | Typed commands: query info, profile switching, sleep, clock, persistent globals | Ready |
| DPS-012 | Typed file commands and SD dump steps | Ready |
| DPS-013 | Find the duckyPad and open the command interface non-exclusively | Ready |
| DPS-014 | Format the serial number the way the official apps do | Ready |
| DPS-015 | Fake duckyPad for tests | Ready |

Issue numbers are added when the issues are created (`planning/publish.sh`).
