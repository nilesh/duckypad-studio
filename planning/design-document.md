# duckyPad Studio design document

Dec 11, 2026 · @Nilesh Chaudhari

## Summary

duckyPad Studio is a native macOS app, written in Rust with GPUI, that replaces the official Python/Tk configurator and autoswitcher for the duckyPad (2020). It ships in three phases: configurator, then profile auto-switcher, then firmware update and diagnostics. All device, file and compiler logic lives in UI-free library crates with a CLI over them, so most of phase 1 can be built and tested before any window exists.

Target device: duckyPad (2020), USB `0483:D11C`, firmware 3.0.4, bytecode VM (DSVM) version 2. Device facts come from `duckypad-project-context.md` (snapshot 11 Dec 2026). Items marked **\[verify\]** are not yet confirmed on hardware or against a second source.

This is a draft for review. The Proposed decisions section lists what it proposes; accepted ones move to `DECISIONS.md` in the repo.

## Goals, non-goals and constraints

Goals, in build order. A later goal does not start while an earlier one is unfinished.

1. **Configurator.** Read profiles over USB HID, edit profiles, keys and duckyScript, compile to bytecode, back up, write changes back.
2. **Profile auto-switcher.** Switch profile based on the frontmost macOS app, from the same app, with no window open.
3. **Firmware update and troubleshooting.** Check firmware version, guide and perform DFU updates, run guided diagnostics.

Non-goals:

- duckyPad Pro features: rotary encoders, expansion modules, mass-storage mode, Bluetooth. Model differences stay behind one small `Model` type so Pro support could be added later, but none is built.
- Windows and Linux.
- Building or modifying firmware.
- Cloud sync of profiles.

Constraints:

- Signed `.app` that runs without sudo.
- Every permission has a stated reason and a working fallback when declined.
- Compiled output is byte-identical to the reference Python compiler for DSVM version 2.
- Stable Rust, `cargo fmt`, `clippy -D warnings`, typed errors in libraries, no `unwrap` or `expect` on device I/O or file parsing paths.
- No write to the device without a timestamped backup first. No firmware flash, card wipe or bulk delete without an explicit confirmation step.

Success criteria for v1 (phase 1):

- Dump, parse and re-serialise Nilesh's card with zero byte differences on unchanged files.
- Every script in the test corpus compiles byte-identical to the reference compiler.
- An edit to one key writes only that key's files, and a re-dump after reset matches the local copy.

## Architecture overview

Ten crates in one workspace. The GPUI app and the CLI are front ends over the same libraries, and a single crate, `dp-device`, owns the connection to the duckyPad.

```mermaid
flowchart TB
  subgraph App["duckyPad Studio.app (GPUI)"]
    ui[duckypad-studio: views, Workspace model]
    mac[dp-macos: NSStatusItem, NSColorPanel, NSWorkspace, permissions]
  end
  subgraph Libs["UI-free library crates"]
    proto[dp-proto: HID packets]
    device[dp-device: actor, states, BUSY, leases]
    model[dp-model: card files]
    script[dp-script: compiler]
    sync[dp-sync: dump, backup, diff, apply]
    auto[dp-autoswitch: rules, policy]
    dfu[dp-dfu: firmware]
  end
  cli[dp-cli]
  ui --> device & model & script & sync & auto & dfu
  ui --> mac
  cli --> device & sync & script
  sync --> device & model & script
  device --> proto
  auto --> device
  proto -->|USB HID 0483:D11C| pad[(duckyPad 2020)]
  dfu -->|USB DFU 0483:DF11| boot[(STM32 ROM bootloader)]
  dfu -->|HTTPS| gh[(GitHub firmware folder)]
```

`dp-sync` and `dp-autoswitch` reach the device only through `dp-device`. `dp-model` and `dp-script` do no I/O, and nothing below the front ends depends on GPUI.

## Crate design

One Cargo workspace. Rule: no library crate depends on `gpui`, and `dp-model` and `dp-script` do no I/O at all, so they test with plain fixtures.

| Crate | Phase | Responsibility | Key types |
| --- | --- | --- | --- |
| `dp-proto` | 1 | 64-byte packet codec, command and status enums, HID discovery by VID/PID and usage, serial formatting. A `Transport` trait so tests can swap in a fake device. | `Command`, `Response`, `Status`, `DeviceInfo`, `Transport`, `HidTransport`, `ProtoError` |
| `dp-device` | 1 | Single actor thread that owns the HID handle. Command queue, connection state machine, BUSY backoff, reset and re-enumerate by serial, leases (see Device session). | `DeviceHandle`, `DeviceState`, `Lease`, `DeviceEvent` |
| `dp-model` | 1 | Parse and write `profile_info.txt`, `config.txt`, `dpp_config.txt`, keymaps. Validation against model limits. Keeps unknown lines verbatim so a round trip changes nothing it does not understand. | `Card`, `Profile`, `KeySlot`, `KeyConfig`, `Rgb`, `DeviceSettings`, `Keymap`, `Model`, `ModelLimits` |
| `dp-script` | 1 | duckyScript preprocessor, parser and code generator to `.dsb`. Diagnostics with line and column in the user's own script. Bundled, pinned standard library. | `CompileInput`, `CompileOutput`, `Diagnostic`, `Bytecode` |
| `dp-sync` | 1 | SD dump, backup store, MD5 diff, write plan, write journal, apply, post-write verify. | `Snapshot`, `BackupStore`, `SyncPlan`, `FileOp`, `Journal` |
| `dp-cli` | 1 | `info`, `dump`, `compile`, `diff`, `push`, `goto-profile`; later `rules`, `flash`. | none |
| `dp-autoswitch` | 2 | Rule model, matcher, import of official rules JSON, switch policy (debounce, dedupe, pause). Pure logic. | `Rule`, `RuleSet`, `ActiveApp`, `SwitchDecision` |
| `dp-macos` | 2 | Thin `objc2` shim: frontmost-app observer, focused window title (opt-in), menu bar status item, launch at login, Dock icon setting, system colour panel, permission checks. | `AppObserver`, `StatusItem`, `PermissionState` |
| `dp-dfu` | 3 | Firmware catalogue, DfuSe file validation, flash through `dfu-core` + `dfu-nusb`. | `FirmwareRelease`, `FirmwareImage`, `FlashProgress` |
| `duckypad-studio` | 1 to 3 | GPUI app: views and glue only. | `Workspace`, views |

`Model` is an enum with one variant, `Dp2020`. It supplies `ModelLimits` (31 profiles, 15 keys plus `+` and `-`, one key name of up to 7 characters, 55-character SD path, 60,911-byte compiled script) and the USB IDs. Nothing outside `dp-model` and `dp-proto` matches on it.

Key names: the 2020 OLED shows one name per key, in a grid of 5 rows by 3 under the profile name, and only the first 7 characters ([manual setup](https://www.github.com/dekuNukem/duckyPad/blob/master/manual_setup.md)). `config.txt` stores it as `z<N> <name>`. The `x<N>` second-line entry is most likely a duckyPad Pro feature that the official configurator shares; `dp-model` keeps any `x<N>` line verbatim and never shows or edits it. **\[verify\]** against the 2020 firmware source.

Crate versions are pinned exactly (`=x.y.z`) in the workspace `Cargo.toml`. Initial pins from the context file: `hidapi` 2.6.7, `nusb` 0.2.9, `dfu-core` 0.11.1, `dfu-nusb` 0.2.0, `objc2-app-kit` 0.3.2, `gpui` and `gpui_platform` 0.3.0. Re-check each at the start of the phase that adds it.

## Device session

`dp-device` runs one actor thread that owns the HID handle. The UI, the sync engine and the auto-switcher send it requests over a channel and never touch the handle themselves. This matters because any file command puts the duckyPad into File Access Mode, where keys and profile switching stop until a software reset.

```mermaid
stateDiagram-v2
  [*] --> Disconnected
  Disconnected --> Connecting: device found
  Connecting --> Ready: query-info OK
  Connecting --> Error: not permitted / unknown firmware
  Ready --> FileAccess: lease taken (dump or save)
  FileAccess --> Resetting: done, software reset
  Resetting --> Connecting: re-enumerate by serial
  Ready --> Disconnected: unplug
  FileAccess --> Disconnected: unplug (journal kept)
  Error --> Connecting: retry
```

Rules the actor enforces:

- **Leases.** A dump, save or firmware step takes an exclusive lease. While it is held, auto-switch requests are dropped (not queued), and the menu bar shows "paused".
- **Reset after file access.** Releasing an exclusive lease always ends with a reset (`0x14`), a wait of at least 5 s, and re-enumeration matched by serial. The device never stays in File Access Mode after an operation finishes.
- **Read-only flag.** Firmware outside the tested range connects with `writable = false`. Reads and profile switching work; file writes are refused.
- **Hot-plug.** The `hidapi` crate offers no device-arrival callback **\[verify\]**, so the actor enumerates once a second while disconnected. An I/O error or timeout on an open handle is treated as an unplug.
- **Packet timeout.** Each reply has a 1 s timeout, tuned on hardware. File Access Mode replies can be slower.
- **DFU mode** is outside this state machine. When `nusb` sees `0483:DF11`, `dp-dfu` takes over and `dp-device` stays disconnected.

## Configurator (goal 1)

The configurator works on a local copy of the card. The device is touched only to read a snapshot and to apply a computed list of file operations.

### Connect and read

1. Enumerate HID devices with VID `0483`, PID `D11C`. Pick the counted-buffer interface (usage page 1, usage `0x3A`) explicitly. **\[verify\]** how `hidapi` lists the four interfaces on macOS.
2. Send query info (`0x00`). Read firmware version, model byte (20), serial, current profile.
3. Check the firmware version. 3.0.x is the tested range. Anything else opens in read-only mode with a warning.
4. Set the RTC (`0x1A`) with local time and UTC offset.
5. Take the exclusive lease and run the SD dump (`0x20`), then fetch `/profile_info.txt`, `/user_header.txt` and every MD5-only file with `0x21` and `0x0B`. Skip a fetch when the MD5 matches a file in the five most recent backups.
6. Also fetch root files the dump skips: `/dpp_config.txt` and the active keymap named in it. Read persistent globals with `0x18`.
7. Store the result as a new timestamped snapshot and parse it into a `Card`.
8. Reset (`0x14`), wait at least 5 s, re-enumerate and match by serial, so the keys work again while the user edits.

### Edit

- Edits change an in-memory draft of the `Card`. The draft autosaves to the app's support folder, so a crash or quit loses nothing.
- Scripts compile on each edit, after a short pause in typing, and errors show inline. Compilation runs on a background thread.
- Limits are enforced as the user types: 31 profiles, profile names of 15 ASCII characters **\[verify\]**, one key name of 7 characters, compiled script under 60,911 bytes.
- Profile rename is modelled as create plus delete, because the folder name is the profile name. Reorder changes only `profile_info.txt`.
- The UI shows a pending-change count and a per-file diff against the last snapshot.

### Save to device

1. Compile every script on the card, not only edited ones. Any error blocks the save.
2. Build the target tree and diff it against the last snapshot by MD5.
3. Show the plan: files written, files deleted, folders created or removed. Removing a profile folder needs a separate confirmation.
4. Re-dump if the device was disconnected since the last snapshot, because another tool (for example the official app) may have changed the card. Unchanged files are skipped by MD5, so this is quick. The fresh snapshot is the pre-write backup.
5. Write a journal of the planned operations to disk, then apply them in order: `mkdir`, then for each changed file delete and write in 60-byte chunks, then `rmdir` for removed profiles. Mark each operation done in the journal.
6. Delete `state_dpp.sps` in every touched profile folder.
7. Reset, wait, re-enumerate by serial.
8. Re-dump and compare MD5s with the plan. A mismatch is reported with the affected files, and the backup stays available for restore.
9. Make the verified snapshot the new baseline and clear the journal.

If the device disappears mid-save, the journal survives. On next connect the app offers two choices: resume the remaining operations, or restore the touched files from the backup.

### Backup coverage gap

HID has no directory listing outside the profile walk. A backup over HID therefore covers the profile folders, the root files with known names, and keymaps whose names the app knows (the 14 shipped layouts plus the active one). A keymap the user added under another name is invisible. A complete card image needs the card in a reader. The UI says this once, plainly, on the first backup.

## duckyScript compiler

Recommendation: a full Rust port (option A), with an expression parser that follows Python's grammar and precedence. Phase 0 spike 3 confirms it on the upstream sample scripts before the rest of phase 1 depends on it.

Why not option B (port the pipeline, parse with a Rust Python parser): the Python-parser crates on crates.io are unofficial forks of Ruff's parser (`rustpython-ruff_python_parser`, `littrs-ruff-python-parser`), the littrs copy alone is about 38,000 lines. B would still need the line rewriter, the scoping rules from `symtable` and the code generator ported. The parser is the smaller part of the job, and the expression subset duckyScript uses is small. B stays the fallback if the spike shows the grammar is harder than expected.

Option C (bundle Python) is rejected. It ships a Python runtime and defeats the point of the project.

### Pipeline

1. **Key flags.** Prepend `$_ALLOW_ABORT = 1` and `$_DONT_REPEAT = 1` per the key's `ab` and `dr` settings, as the official configurator does.
2. **Preprocessor.** `DEFINE` substitution, built-in aliases, block checks, `REPEAT` and `LOOP` expansion, 256-character `STRING` splitting, combo parsing, `USE_STDLIB` and `USE_UH` imports. Every output line keeps a pointer back to its source line, so errors point at what the user typed.
3. **Parser.** Statements line by line; expressions with a Pratt parser using Python's precedence table. Examples that must match the reference: `!a == b` is `not (a == b)`, `**` is right associative.
4. **Scoping.** Globals, function locals and reserved variables, ported from how the reference uses `symtable`.
5. **Optimiser.** Constant folding with C-style division and modulo, dead-function removal.
6. **Code generation.** `VMVER 2` first, `HALT` last, zero-terminated deduplicated strings after the code, `0x1F` and `0x1E` markers for variables in strings.

Opcode numbers and memory addresses come from `dsvm_common.py`. A build-time test parses the upstream file at the pinned commit and fails if the Rust table differs. Nothing is retyped from the docs.

The reference to match is the DuckStack copy of the compiler (newer than the configurator's, includes the `_DT_*` reserved variables). It is pinned to one commit and bumped deliberately.

### Standard library

The app bundles a pinned copy of the DPDS standard library. Compilation always uses the bundled or explicitly refreshed copy, never a download made during a save, so the same input always gives the same bytes. A "Check for library update" action fetches the latest copy and shows its version. This differs from the official app, which refreshes silently every 12 hours.

### Differential testing

- Corpus: the 6 scripts in `ds_compiler/sample_scripts`, the 7 sample profiles, every script on Nilesh's card, and generated expressions that stress precedence, chained comparisons, unary operators, `**`, and division and modulo with negative numbers.
- Each input compiles with the pinned reference (`python3 dsvm_make_bytecode.py in.txt out.dsb`) and with `dp-script`. Bytes must be identical.
- A mismatch fails CI and prints both disassemblies side by side.
- Optional: run both outputs in the C VM (`ds_c_vm`) with hardware calls stubbed and compare traces.

Open point: how the reference handles chained comparisons such as `a < b < c`. Python reads that as `a < b and b < c`. **\[verify\]** in the spike.

## Profile auto-switcher (goal 2)

The switcher reacts to app activation events from `NSWorkspace`, which need no permission and no polling. Window-title rules are a later, opt-in addition behind the Accessibility permission.

### Rules

- Ordered list of rules. First enabled match from the top wins.
- Each rule: app match, optional window-title match, target profile name, enabled flag.
- App match is by bundle ID (exact) or app name (case-insensitive substring). Bundle ID is the default in the rule editor because app names change with localisation and updates.
- Window-title match is a case-insensitive substring, as in the official autoswitcher. Empty matches anything.
- One fallback setting for when nothing matches: stay on the current profile (default) or switch to a named profile.
- Rules are stored as JSON in the app's support folder with a schema version.
- Import from the official autoswitcher's `config.txt` maps `app_name`, `window_title`, `switch_to` and `enabled` directly.
- The editor flags rules whose target profile does not exist on the card, using the last snapshot.

### Switching

1. An activation event arrives with bundle ID and app name.
2. Debounce for 150 ms so fast Cmd-Tab cycles do not send a burst of commands.
3. Evaluate rules. No match and fallback is "stay": do nothing.
4. Skip if the switcher is paused, the device is not in the Ready state, or a lease is held by sync or firmware update.
5. Query info (`0x00`) to get the current profile number, map it to a name through the snapshot, and skip if it already matches. This handles the user changing profile with `+` or `-`, which the official app's "same as last switch" check misses.
6. Send goto profile by name (`0x17`). On BUSY, retry with backoff (see BUSY handling). Drop the request if a newer activation arrives first.

### Pause rules

Switching pauses automatically while the configurator holds the exclusive lease, while the device is in File Access Mode, during reset and re-enumeration, and during any firmware step. It also has a manual pause in the menu bar item.

### Running with no window

The switcher keeps running after the main window closes, from a menu bar item. GPUI 0.3.0 has no tray or status-item API, so `dp-macos` creates the `NSStatusItem` through `objc2-app-kit`. The item shows the active profile name next to its icon, or "Paused".

Its menu holds:

- A status line: device, connection, active profile, and whether switching is on, paused or off.
- **Auto-switch profiles** (on or off) and **Pause switching**, which becomes Resume switching while paused.
- **Hide Dock icon.** A user setting, off by default. On: the activation policy is accessory at all times, so the app has no Dock icon, no app menus at the top of the screen and no Cmd-Tab entry, even with the window open. Off: the Dock icon shows while the window is open, and the app drops to accessory when the last window closes.
- **Start at login.** Registers a launch agent shipped in the bundle (`Contents/Library/LaunchAgents`) with `SMAppService.agent(plistName:)` (macOS 13 or later). The agent starts the app's own executable with `--launched-at-login`, and that launch opens no window: menu bar only (DEC-015). The checkmark reads the real registration status, because the user can also turn it off in System Settings under Login Items.
- **Open duckyPad Studio** and **Quit**. Quit from this menu quits at once. Cmd-Q in the app, with auto-switch on, asks first: Keep Running (close the windows, keep switching) or Quit (DEC-016). The window's close button keeps the app running when auto-switch is on and quits when it is off.

With the Dock icon hidden, the menu bar item is the only way back to the window, so the app never removes it while that setting is on.

### Window-title rules

Off by default. Turning them on requests Accessibility and reads the focused window title through the AX API, listening for focus and title-change notifications. Screen Recording is not used: the prompt is more alarming and macOS re-asks for it periodically. If Accessibility is declined, title rules show as inactive with a one-line reason, and app-level rules keep working.

## Firmware update and diagnostics (goal 3)

Flashing runs in-process through `dfu-core` (which supports the STM32 DfuSe protocol) on the `dfu-nusb` backend, so the app does not depend on an installed `dfu-util`. The STM32 bootloader is in ROM, so a failed flash can be retried, but the flow still backs up and confirms first.

### Version check

- Current version comes from query info.
- Latest version comes from listing `firmware/` in `dekuNukem/duckyPad` through the GitHub contents API and parsing `duckypad_v<version>.dfu` names, as the official app does. The check runs when the firmware screen opens, at most once a day otherwise, and is cached. No network access happens without the user opening that screen or enabling the daily check.

### Flash flow

1. Show current and target versions and the release notes link.
2. Download the `.dfu` file. Validate the DfuSe prefix and suffix, the CRC, suffix VID `0483` and PID `DF11`, the version in the file name, and a plausible size. Known releases also get a SHA-256 recorded in the app.
3. Back up the card (same flow as a save's backup).
4. Guide the user into DFU mode: unplug, hold DFU, plug in, release. The screen and LEDs stay off. The app watches for `0483:DF11` with `nusb`.
5. Confirmation dialog naming the device and the target version.
6. Flash with a progress bar. The cancel button is disabled while erasing or writing.
7. Ask the user to press RESET or replug. Wait for `0483:D11C`.
8. Query info and confirm the new version.
9. After a VM-version change, recompile and save every profile so the bytecode matches the new VM.

Open points: the serial number in DFU mode is the bootloader's, not the duckyPad's, so the app cannot match the device across the flash by serial **\[verify\]**. With two duckyPads plugged in, the flow asks the user to unplug the other. Whether `nusb` needs any permission to open the bootloader on macOS is also **\[verify\]**.

### Diagnostics

A diagnostics screen runs these checks and shows a result and next step for each.

| Check | How | Guidance on failure |
| --- | --- | --- |
| Device enumerates | HID enumeration by VID/PID | Cable, port, hub, try another computer |
| All four interfaces present | Interface list | Replug; report firmware version |
| Command interface answers | Query info | Permission screen if open failed; otherwise replug |
| Firmware in tested range | Version from query info | Offer update |
| Clock set | `is_rtc_valid` from query info | Set RTC |
| Every key with source has bytecode | Snapshot: `.txt` without `.dsb` | Offer recompile and save |
| Bytecode matches VM version | First instruction `VMVER 2` in each `.dsb` | Offer recompile and save |
| Active keymap file present | `kb_layout` in `dpp_config.txt` against keymap reads | Offer to install the layout |
| Card within model limits | `dp-model` validation | Show the offending profile or key |
| Scripts likely to type too fast | Lint for long `STRING` runs with no delays | Suggest `DEFAULTCHARDELAY` |

Text-only guidance covers what the app cannot detect: AMD USB chipset issue, RGB flicker on weak ports, OLED ribbon cable, Num Lock. A key tester (a temporary profile that prints the pressed key ID on the OLED) needs a write to the device, so it comes last and uses the normal save and restore path.

## UI structure

One main window plus a menu bar item. The screens are drawn as a clickable mockup on the [duckyPad Studio screens canvas](https://claude.ai/artifact/JDa8G8En9h9EzXEtgqF7By). The GPUI layer holds a `Workspace` entity (current device state, the draft `Card`, rules, settings) and views that render it. Long operations (dump, compile, save, flash) run on GPUI's background executor and report progress through `DeviceEvent`s. Nothing blocks the UI thread.

### Title bar

Shared by every screen: Keys, Auto-switch (with an On or Off tag), Firmware and Help; a status button ("duckyPad ready") that opens the device panel; and "Save N changes", which counts unsaved edits.

The device panel shows the serial number, firmware version, connection, the profile active on the device, auto-switch state and the last snapshot time, with Reconnect and Backups buttons.

### Keys (main window)

The main window shows two things: the device and the selected key. Everything else sits one click away.

- **Device drawing.** The whole duckyPad (2020): frosted acrylic body, the 3 by 5 XDA keycaps lit in each key's colour, the USB-C plug, the OLED and the − and + buttons. The OLED preview shows what the device will show: `P<n>: <profile>` and the 15 key names in 5 rows of 3.
- **Profile switcher** above the device. ‹ › and the drawn − + buttons change the profile shown in the app. "Show on the duckyPad" sends goto-profile so the device matches.
- **Profile menu** (click the name). Numbered list with an "On device" tag, the count against the 31 limit, New, Rename (checked: 15 characters, plain ASCII, no slashes, unique), Duplicate, Move up and down, and Delete with a confirmation step.
- **Profile settings** (gear button). Profile colour (presets or the macOS colour picker), colour while pressed, dim unused keys, keys used. No orientation setting: the 2020 firmware has no landscape mode (DEC-003).
- **Key editor** on the right. One name field (7 characters, with a counter); the script with "When pressed" and "When released" tabs, syntax highlighting, compile status and size against 60,911 bytes; and Key options, always visible: colour (Profile, 8 presets, or any colour from `NSColorPanel`), "Stop the script if any key is pressed" and "Repeat while held".

### Other screens

- **Save to device.** A sheet showing the backup state and the list of file writes and deletes, then step-by-step progress.
- **Auto-switch.** Rule list (click a rule to edit it), warning tags for "Needs Accessibility" and "Not on the card", the "When no rule matches" setting, and import from the official autoswitcher.
- **Firmware.** Installed and latest version, the re-flash flow as a progress bar with the current step written out, and health checks with passed checks folded away.
- **Help.** See below.
- **Backups and Permissions** are reached from the device panel and still need screens.

### Help

A Help screen, reached from the title bar, with search across every topic and previous and next links.

- **Using duckyPad Studio** (9 topics): getting started, keys and scripts, profiles, saving, auto-switch, menu bar, firmware and health checks, permissions, troubleshooting.
- **duckyScript** (25 topics): the official reference rewritten in plain language with examples, plus a duckyPad (2020) limits page and an older-commands page. Where the reference mixes in the Pro, the help gives the 2020 values: screen 128 by 64, key lights 1 to 15, key IDs 1 to 17.
- Help ships inside the app as Markdown files, so it works offline and matches the app version. It links to the [official duckyScript reference](https://dekunukem.github.io/duckyPad-Pro/doc/duckyscript_info.html). Review the duckyScript pages whenever the pinned reference compiler is bumped, since both describe the same language.

### App icon

The icon is option C2 from the [app icon boards](https://claude.ai/artifact/JDa8G8En9h9EzXEtgqF7By): a light rounded tile with the black OLED (cyan key-name lines) above two rows of three milky keycaps lit from pink to blue. It is built from the device's own parts, so it can't be mistaken for a terminal or generic tool, and it does not use the duck from the original duckyPad project.

- **App bundle:** an `.icns` exported from the vector source at every size macOS asks for, 16 to 1024 px.
- **Menu bar:** a one-colour template image of the same shape (screen outline over six keys), so macOS tints it for light and dark menu bars.
- **In the app:** the icon sits next to the app name in the title bar.

### GPUI and component library

`gpui` and `gpui_platform` are pinned at `=0.3.0`. GPUI Kit (`gpui-component` 0.13.0, now `longbridge/gpui-kit`) is the obvious source of a code editor and form controls, but its 0.13.0 release pins `gpui-pre` 0.3.16, and the `gpui-pre` and `gpui` families cannot be mixed in one build. Kit's main branch has moved to `gpui = "=0.3.0"` but no release contains it yet (checked 11 Dec 2026).

Plan: phases 1a to 1c need no UI, so the choice waits until the UI spike. At that point, in order of preference: use a Kit release built on `gpui` 0.3.0; else pin Kit to a git commit on main; else build the editor on plain GPUI text input with our own highlighting from the TextMate keyword list. `gpui-pre` is not used. GPUI code is written against the current docs at gpui.rs and docs.rs, not from memory.

## macOS packaging, signing and permissions

The likely reason the official tools need sudo is that `hidapi` on macOS opens devices in exclusive (seize) mode by default, and seizing a keyboard-class device appears to need root. The Rust `hidapi` crate exposes `HidApi::set_open_exclusive(false)`. The app opens the command interface non-exclusively. Phase 0 spike 1 tests this from a signed bundle, with and without Input Monitoring granted. **\[verify\]**

Non-exclusive open also matters for normal use: a seized interface stops delivering its input to macOS while the app holds it.

### Bundle and signing

- Build a `.app` bundle with a fixed bundle identifier from the first spike onward. macOS ties permission grants to the code signature, so an ad-hoc signature that changes on every build loses the grants. **\[verify with the chosen setup\]**
- Developer builds: a self-signed code-signing certificate in the login keychain, used for every build.
- Release builds: Developer ID signature, hardened runtime, notarisation, if a Developer ID is available (open question).
- No App Sandbox in v1. It would add entitlements work for HID, USB and Accessibility with no benefit for a personal tool distributed outside the App Store.
- Minimum macOS 13, for `SMAppService`. **\[verify\]** against Nilesh's Mac.

### Permissions

| Permission | Why the app asks | When | If declined |
| --- | --- | --- | --- |
| Input Monitoring | macOS gates access to keyboard-class HID devices, and the duckyPad is one. Needed to talk to the device at all, if spike 1 shows it is required. | First connect, after a screen explaining why | The app works offline: browse backups, edit, compile. A banner links to the System Settings pane. |
| Accessibility | Read the focused window's title for window-title rules | Only when the user turns on title rules | Title rules stay inactive; app rules keep working |
| Screen Recording | Not requested | Never | Not applicable |
| Network | Firmware version check, firmware download, standard library refresh | Only on user action or the opt-in daily check | Those features show "offline"; nothing else changes |

Input Monitoring status is read with `IOHIDCheckAccess` and requested with `IOHIDRequestAccess`, so the app can show the real state instead of guessing from a failed open. **\[verify\]** that these report the right state for our device.

## Device safety and error handling

Every safety rule has one enforcing place in code, so the UI cannot bypass it.

| Rule | Enforced in |
| --- | --- |
| Timestamped backup before any write | `dp-sync::apply` refuses a plan without a backup ID from the current session |
| Write only changed files | `SyncPlan` is built from the MD5 diff, never from the full tree |
| Reset after writing, match by serial after reset | `dp-device` reset routine |
| No bulk delete without confirmation | `SyncPlan` marks `rmdir` and multi-file deletes as needing a confirmation token from the UI |
| No firmware flash without confirmation | `dp-dfu::flash` takes a confirmation token |
| BUSY means retry later, never force | `dp-device` backoff; no API to override |
| Unknown firmware is read-only | `dp-device` state carries a `writable` flag set from the version check |
| Warn about secrets in scripts | `dp-script` lint flags `STRING` lines that look like passwords or tokens; save shows the warning |

### BUSY handling

Status 2 means a script is running or a menu is open. Retry after 0.5 s, doubling to a 4 s cap. After 30 s of BUSY, stop and tell the user to finish the running macro or close the on-device menu. Starting values come from the official autoswitcher's 0.5 s retry; the cap and timeout are proposals to tune on hardware.

### Errors

- `ProtoError`: disconnected, timeout, BUSY, device status (error, no profile, invalid argument, unknown command), malformed reply.
- `ModelError`: parse error with file and line, limit exceeded.
- `CompileError`: list of diagnostics with source spans.
- `SyncError`: wraps the above plus journal and verification failures.

The UI turns each into one sentence of what happened and one action. Raw codes go to the log.

### Edge cases

- **Unplugged mid-write.** Journal survives; on reconnect offer resume or restore (see Save to device).
- **Unplugged mid-dump.** Discard the partial snapshot; the previous one stays the baseline.
- **Permission denied on open.** Go to the permissions screen; the app stays usable offline.
- **Corrupt or unexpected files on the card.** Parse leniently, show the file and line, keep unknown lines verbatim, and never rewrite a file the parser did not fully understand unless the user edits it.
- **Profile folder in `profile_info.txt` but missing on the card**, or the reverse. Show it as a warning with a fix offered, not an automatic repair.
- **Firmware outside the tested range.** Read-only mode, with the version shown.
- **Two duckyPads connected.** Device picker by serial; the auto-switcher targets one chosen device.
- **Device reset by the user during a session.** Treated as unplug and reconnect.

## Testing strategy

Most behaviour is tested without hardware. A fake device and the reference compiler carry most of the load; hardware tests are few and run by hand.

| Layer | What | Where it runs |
| --- | --- | --- |
| Packet codec | Golden encode and decode tests for every command, built from `HID_details.md` and the firmware source | CI |
| Model | Round-trip fixtures from upstream `sample_profiles`: parse then write gives identical bytes. Limit validation cases | CI |
| Compiler | Differential tests against the pinned reference compiler (see duckyScript compiler) | CI with Python 3 and the pinned DuckStack checkout |
| Sync | `FakeDuckyPad`: an in-memory card behind the `Transport` trait that implements the file commands, dump, BUSY injection, disconnect after N packets, and File Access Mode | CI |
| Auto-switch | Rule matching tables; switch policy with a fake clock and fake device | CI |
| DFU | File validation against the real 3.0.4 `.dfu` and corrupted copies | CI |
| Hardware | `dp-cli` scripts against the real device, using a scratch profile created and removed by the test. Marked `#[ignore]` | Manual, device attached |
| UI | Manual checklist per release | Manual |

CI runs on a GitHub Actions macOS runner: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`, the differential job.

## Phases and exit criteria

Each step ends at a check that can be demonstrated. A failed phase 0 spike means revising this design before phase 1, not working around it.

1. **Phase 0, spikes.**
   - Spike 1, HID without sudo: a signed bundle opens the command interface non-exclusively and gets a query-info reply. Record whether Input Monitoring is required.
   - Spike 2, GPUI: a window on `gpui` 0.3.0 with a multi-line text editor, built from the pinned crates.
   - Spike 3, compiler: the 6 upstream sample scripts compile byte-identical, including at least one with functions and one with string variables. Decide option A or B.
2. **Phase 1a, read-only CLI.** `dp-proto`, `dp-device`, `dp-model`, read side of `dp-sync`. Exit: `dp-cli dump` backs up Nilesh's card, parses every file, and re-serialises with zero byte differences.
3. **Phase 1b, compiler.** Full `dp-script`. Exit: whole corpus byte-identical; diagnostics point to the right source line.
4. **Phase 1c, write-back from the CLI.** Plan, journal, apply, reset, verify. Exit: a one-key edit pushed from the CLI writes only that key's files, and the re-dump matches; an unplug during push recovers through the journal.
5. **Phase 1d, GPUI app.** Read-only view first, then editing and save. Exit: the same one-key edit done from the app.
6. **Phase 1e, settings and keymaps.** Device settings, keymap install. Exit: change brightness and layout from the app and confirm on the device. The firmware writes dpp\_config.txt itself, so whether it honours an edited copy after reset is unverified; check this first.
7. **Phase 2, auto-switcher.** App-level rules, menu bar item, accessory mode, launch at login, rule import. Then window-title rules if still wanted. Exit: switching follows the frontmost app with the window closed, and pauses during a save.
8. **Phase 3, firmware and diagnostics.** Version check, guided DFU flash, post-flash recompile, diagnostics screen. Exit: re-flash 3.0.4 over itself end to end, and every diagnostic check runs against the real device.

## Proposed decisions

All proposed, none accepted. Accepted ones go to `DECISIONS.md` with date and reason.

| ID | Decision | Main trade-off |
| --- | --- | --- |
| D1 | Cargo workspace with the crates in Crate design; libraries never depend on `gpui` | More crates to maintain, in exchange for testing without UI |
| D2 | One actor thread owns the HID handle; others use leases | Every device call goes through a queue, adding a little latency |
| D3 | Open the HID interface non-exclusively on macOS (pending spike 1) | Another process could talk to the device at the same time; the app detects File Access Mode it did not cause |
| D4 | Compiler option A, full Rust port with Python-precedence expression parser (pending spike 3) | Most work of the three options; no Python and no unofficial parser fork |
| D5 | Pin `gpui` and `gpui_platform` `=0.3.0`; no `gpui-pre`; component library chosen at the UI spike | May have to build the editor ourselves if Kit is late |
| D6 | Menu bar item and accessory mode through our own `objc2-app-kit` shim | Small amount of unsafe AppKit code to own |
| D7 | App-level rules via `NSWorkspace` first; title rules via Accessibility, opt-in; never Screen Recording | No title rules for users who decline Accessibility |
| D8 | Flash in-process with `dfu-core` and `dfu-nusb`; no `dfu-util` dependency | DFU code paths to test ourselves |
| D9 | Compile with a pinned standard library; refresh only on request | Users get library updates later than with the official app |
| D10 | Enforce the 2020 firmware's 31-profile limit, not the official app's 64 | Cards made with the official app above 31 profiles show an error |
| D11 | Preserve unknown lines in card files verbatim | Parser carries raw lines alongside typed fields |
| D12 | Verify every save by re-dumping and comparing MD5s | A save takes a few seconds longer |
| D13 | No App Sandbox in v1; hardened runtime and notarisation when a Developer ID exists | Not eligible for the Mac App Store |
| D14 | Firmware outside the tested range opens read-only | A new firmware release needs an app update before editing works |
| D15 | "Hide Dock icon" is a user setting in the menu bar menu, off by default; on keeps the app in accessory mode at all times | While on, the app has no menus at the top of the screen and no Cmd-Tab entry, even with its window open |
| D16 | "Start at login" registers a bundled launch agent with SMAppService.agent; it starts the app with `--launched-at-login`, which opens no window (DEC-015) | Needs macOS 13 or later; listed under Allow in the Background in System Settings |
| D17 | The main window shows only the device drawing and the selected key; profile list, profile settings and device details open from buttons | Profile management is one click further away than in the official app |
| D18 | Any colour is picked with the system colour panel (NSColorPanel) next to a short preset row | A little AppKit glue in dp-macos, since GPUI has no colour picker |
| D19 | Help ships in the app as Markdown, written for the duckyPad (2020), and links to the official reference | The duckyScript pages must be kept in step with upstream by hand |
| D20 | App icon C2: the OLED over two rows of lit keycaps on a light tile, with a matching one-colour menu bar template image | Less detail than the full-device outline (C1), in exchange for clearer small sizes |

## Risks and open questions

The biggest risk is spike 1: if the command interface cannot be opened from a signed app without root, the no-sudo goal needs a privileged helper, which changes the architecture.

| Risk | Impact | Mitigation |
| --- | --- | --- |
| HID open needs root even non-exclusively | No-sudo goal fails | Spike 1 first. Fallback: a small privileged helper registered with `SMAppService` that owns the HID handle |
| Compiler differs from reference on edge cases | Keys behave differently from the official app | Differential tests in CI, generated expression corpus, block save on any compile error |
| GPUI 0.3.0 breaking changes, Kit not released on it | UI work slows | Libraries and CLI first; editor fallback without Kit |
| Interrupted save leaves card half-written | Profiles broken until fixed | Journal, resume or restore, post-write verification |
| Backup over HID misses unknown keymap files | A restore is incomplete | Tell the user once; recommend a card-reader copy before firmware updates |
| Official app and this app used on the same card | Stale baseline or stale `state.sps` files | Re-dump before every save; treat the snapshot as the only baseline |
| Upstream firmware changes protocol | Commands fail | Firmware range check, read-only mode for unknown versions |

Open questions:

1. Mac details: macOS version, Apple Silicon or Intel, and whether an Apple Developer ID is available.
2. Whether Input Monitoring is needed with a non-exclusive open (spike 1).
3. Compiler option A or B (spike 3), and how the reference handles chained comparisons.
4. Which component library the UI uses (UI spike).
5. Whether to import rules and backups from the official apps. This design assumes rules yes, backups no.
6. Whether window-title rules are needed at all.
7. The profile-name limit of 15 ASCII characters and the 31-profile limit, both from reading firmware source, need a hardware check.
8. How to match the device across a firmware flash, given the bootloader reports its own serial.

## Sources

- `duckypad-project-context.md` in this project (snapshot 11 Dec 2026)
- [hidapi crate, macOS module: `set_open_exclusive`](https://docs.rs/crate/hidapi/2.4.1/source/src/macos.rs)
- [hidapi C header: exclusive open is the macOS default](https://git.ardour.org/ardour/livetrax/src/branch/master/libs/hidapi/mac/hidapi_darwin.h)
- [GPUI 0.3.0 release and repository move](https://appdevelopermagazine.com/rust-ui-framework-gpui-goes-standalone/)
- [GPUI Kit 0.13.0 pins gpui-pre 0.3.16 (tracking issue, 10 Dec 2026)](https://github.com/zzwong/diffz/issues/252)
- [Example of an NSStatusItem added outside GPUI with objc2-app-kit](https://github.com/yangkx1024/cat-mail/pull/236)
- [dfu-core: DFU 1.1 and DfuSe protocol support](https://docs.rs/dfu-core)
- [dfufile: DfuSe container parsing](https://docs.rs/dfufile)
- [rustpython-ruff\_python\_parser (unofficial fork)](https://docs.rs/crate/rustpython-ruff_python_parser/latest)
