# E0 Foundations and spikes

**Release:** 0.1.0-beta.1  
**Branch:** `epic/E0-foundations`

## User context

**Who:** Nilesh, building duckyPad Studio with Claude. Wants proof early that the three risky parts work before investing in screens.

**Why:** If HID access needs root, if GPUI cannot host an editor, or if the compiler cannot match the reference, the plan changes. Spikes answer these first.

## Steps

1. Clone the repo and run the three checks; they pass.
2. Run `spike_query_info` with the duckyPad plugged in; it prints the firmware version and serial without sudo.
3. Run the compiler spike; the 6 sample scripts compile byte-identical.
4. Open the GPUI spike window and type in the editor.
5. Read DECISIONS.md for the outcome of each spike.

## Touchpoints

- Terminal output of the spikes
- CI status on each push
- DECISIONS.md
- Pain point: macOS may refuse the first HID write of a new binary (seen once in DPS-004)

## Data flow

```mermaid
flowchart LR
  dev[Developer] --> ws[Cargo workspace]
  ws --> ci[CI Linux + macOS]
  ws --> vendor[vendor/upstream at pinned commits]
  vendor --> diff[Differential compiler harness]
  ws --> spike[spike_query_info] -->|HID 64-byte packets| pad[(duckyPad 2020)]
```

## Stories

| Story | Title | Status |
| --- | --- | --- |
| DPS-001 | Set up the Cargo workspace, crate skeletons and conventions | Ready |
| DPS-002 | Set up CI on Linux and macOS, with PR and issue templates | Ready |
| DPS-003 | Vendor upstream references at pinned commits | Ready |
| DPS-004 | Spike: open the command interface without sudo | Ready |
| DPS-005 | Spike: GPUI 0.3.0 window with a multi-line editor; choose the component library | Ready |
| DPS-006 | Spike: compile the 6 sample scripts byte-identical; choose compiler option A or B | Ready |
| DPS-007 | Set up a stable code-signing identity and an .app bundling script | Ready |
| DPS-008 | Release workflow: betas from dev, stable from main | Ready |

Issue numbers are added when the issues are created (`planning/publish.sh`).
