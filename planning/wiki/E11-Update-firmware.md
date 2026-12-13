# E11 Update firmware

**Release:** 1.2.0  
**Branch:** `epic/E11-dp-dfu`

## User context

**Who:** Nilesh, with the duckyPad on his desk and the board's DFU and RESET buttons within reach.

**Why:** Firmware updates today mean a web page, Homebrew dfu-util and a terminal command. The app should check the file, back up the card, guide DFU mode, flash with progress and confirm the result.

## Steps

1. Open the Firmware tab. It shows the running version (3.0.4) and the latest on GitHub, with Re-flash… or Update to X….
2. Start the flow. The app downloads the file, checks its size and GitHub SHA, then its DfuSe structure, CRC, USB ID, address range and vector table.
3. The app reads and backs up the card, as before a save.
4. Unplug the duckyPad, hold DFU, plug in, release. The app waits for the bootloader (0483:DF11); the screen and lights stay off.
5. Confirm: version, file, size and bootloader are named. Press Flash. Erase and write progress follow; Cancel is gone from here on.
6. The duckyPad leaves DFU mode, or the app asks for RESET. It reconnects by serial and reports the new version.
7. After a version change, Recompile and save opens the normal Save review.

## Touchpoints

- Firmware tab and title bar tag
- Flow card with step bar
- Confirm dialog
- Board DFU and RESET buttons
- OLED and lights (off in DFU mode)
- Pain point: entering DFU mode is manual on the 2020 model
- Pain point: whether the bootloader restarts the firmware by itself is unverified; RESET is the fallback

## Data flow

```mermaid
flowchart LR
  gh[(GitHub contents API)] -->|curl| cat[dp-dfu catalogue]
  cat --> img[DfuSe parse + image checks]
  file[Local .dfu] --> img
  dev[dp-device] -->|read_card| bk[(Backup store)]
  img --> fl[dp-dfu flash]
  fl --> core[dfu-core state machine] --> tr[nusb transport] --> rom[(STM32 ROM bootloader 0483:DF11)]
  rom -->|restart| pad[(duckyPad 0483:D11C)]
  pad -->|query info: version| post[post-flash check]
  post -->|version changed| save[dp-sync compile_card + Save review]
```

## Stories

| Story | Title | Status |
| --- | --- | --- |
| DPS-130 | Firmware catalogue | Ready |
| DPS-131 | Validate DfuSe files | Ready |
| DPS-132 | Detect DFU mode and flash | Ready |
| DPS-133 | Post-flash check and recompile | Ready |
| DPS-134 | Firmware screen and guided flow | Ready |

Issue numbers are added when the issues are created (`planning/publish.sh`).
