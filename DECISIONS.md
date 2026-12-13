# Decisions

Accepted decisions for duckyPad Studio. The design document's proposed decisions (D1 to D20) stay in the wiki until Nilesh accepts them; accepted ones are copied here. Each entry says what was decided, why, and the evidence.

| ID | Date | Decision | Status |
| --- | --- | --- | --- |
| DEC-001 | 2026-12-12 | Open the command interface non-exclusively; no privileged helper | Accepted (spike evidence) |
| DEC-002 | 2026-12-12 | Enforce duckyPad (2020) VM limits, not the shared compiler's | Accepted (firmware source) |
| DEC-003 | 2026-12-12 | No landscape option for the 2020 model | Proposed, needs Nilesh |
| DEC-004 | 2026-12-12 | Keep Pro-only `config.txt` lines verbatim, never edit them | Accepted (firmware source) |
| DEC-005 | 2026-12-12 | Line-preserving `config.txt` model | Accepted |
| DEC-006 | 2026-12-12 | Fetch `user_header.txt` during a dump | Accepted (configurator bug) |
| DEC-007 | 2026-12-12 | Stack epic branches while GitHub write access is blocked | Accepted, temporary |
| DEC-008 | 2026-12-12 | Match the reference compiler where it fails, including its `%` folding bug | Accepted |

## DEC-001: Non-exclusive HID open, no privileged helper

hidapi opens macOS devices exclusively (seize) by default. The official tools therefore run as root. Spike DPS-004 on Nilesh's MacBook Pro (macOS 15.8, Apple Silicon, firmware 3.0.4, serial 16604A78), 12 Dec 2026:

- Non-exclusive open without sudo: query-info succeeded 7 times out of 8. The first run of a new binary failed on write with `IOHIDDeviceSetReport ... (0xE00002E2) not permitted`; every later run succeeded.
- Exclusive open without sudo: `hid_open_path ... (0xE00002C1) privilege violation`.
- Input Monitoring and Accessibility were already granted to the responsible process (Claude helper) during the test.

Decision: build hidapi with `macos-shared-device`, call `set_open_exclusive(false)`, run unprivileged. `dp-device` treats `not permitted` as a permission problem: show guidance, then retry. Still to confirm in DPS-007: the same behaviour from the signed `.app` bundle, and whether the first-run refusal repeats there.

## DEC-002: duckyPad (2020) VM limits

The reference compiler targets both models. Its `MAX_BIN_SIZE` is 60,911 bytes and it allows 256 user variables (`0xF000` to `0xF3FF`). Firmware 3.0.4 for the 2020 model (`firmware/evo/Inc/ds_vm.h`) fetches code only from `0x0000` to `0xDFFF` and maps user variables only from `0xF000` to `0xF0FF`.

Decision: the app rejects compiled scripts over 57,344 bytes and scripts using more than 64 user variables, with a message that names the 2020 limit. The compiler itself stays byte-identical to the reference.

## DEC-003: No landscape option for the 2020 model

Firmware 3.0.4 has no `IS_LANDSCAPE` handling (`parse_profile_config_line` reads only `z`, `BG_COLOR`, `SWCOLOR_`, `KEYDOWN_COLOR`, `DIM_UNUSED_KEYS`). Landscape is a duckyPad Pro feature that the official configurator shares.

Decision (accepted by Nilesh, 12 Dec 2026): no orientation setting in the app and no landscape view in the design. An existing `IS_LANDSCAPE 1` line is kept verbatim (DEC-004).

## DEC-004: Pro-only config lines

`x<N>` (second name line), `IS_LANDSCAPE`, `UPPER_HS` and `LOWER_HS` are ignored by the 2020 firmware. They are kept in place and never edited. The app shows a note when a profile has them. Closes open question 7 in the project context file.

## DEC-005: Line-preserving config model

`ProfileConfig` keeps every line as written and edits only the lines it changes. New lines go where the official configurator writes them. Result: an unedited card writes back byte-identical (fixture test over all 7 sample profiles), and edits cannot drop lines the app does not understand.

## DEC-006: Fetch user_header.txt

The official dump appends `('', 'profile_info.txt', 'user_header.txt')` as one tuple and reads only the first two fields, so `user_header.txt` is never fetched (`dp20_dumpsd.py`). We fetch it and treat "file not found" as absent.

## DEC-007: Stacked epic branches

GitHub writes from this environment are refused until the Claude GitHub App is installed. Until then each epic branch is cut from the previous epic branch (E0, then E1, then E3, and so on) and delivered to Nilesh's Mac as a git bundle. When access works, the branches are pushed and the PRs are opened in order against `dev`.

E0 alone has no crate, and an empty Cargo workspace does not build, so E0 has no PR of its own: the first PR is `epic/E1-dp-proto` (E0 and E1 commits, closing DPS-001 to DPS-015). Later epics get one PR each.

## DEC-008: Match the reference compiler where it fails

The compiler must be byte-identical to DuckStack `ddcad20`. Where the reference fails, ours fails too, with a clearer message where we can. Two cases found by the differential tests:

- `constant % constant` (for example `VAR a = 5 % 3`): the reference folds `%` with `math.fmod`, but `dsvm_optimizer.py` never imports `math`, so the compile fails with `name 'math' is not defined`. The official configurator ships the same file, so it fails there too. We reject it with "constant % constant is not supported by the duckyScript compiler; write the result instead". `%` with a variable works. Worth reporting upstream; when DuckStack fixes it, re-vendor and update the fixtures.
- Errors raised as exceptions inside the reference (for example "Recursive DEFINE") report a stale line number left over from the previous compile. We report the real line; the differential tests skip the line check for these.

Accepted divergences, never seen in real scripts: integer `/` folding with operands above 2^53 uses exact truncation rather than float rounding, and folded constants above 2^20 bits are rejected instead of computed.

## DEC-009: GPUI Kit 0.13.0 from crates.io (on gpui-pre 0.3.16) for now

- Date: 2026-12-12. Status: accepted (spike DPS-005).
- Context: GPUI 0.3.0 (official, `zed-industries/gpui`) was published on 9 Dec 2026. GPUI Kit `main` moved to it at commit `5e6fdb4`, but that commit cannot be used as a git dependency: `crates/component-macros` sets `default-features = false` on a workspace dependency that keeps default features, which edition 2024 rejects, so Cargo skips the crate and resolution fails. The published `gpui-kit 0.13.0` builds on `gpui-pre 0.3.16` (the Kit team's packaging of GPUI before the move).
- Decision: depend on `gpui-kit = "=0.13.0"` from crates.io. It enables GPUI's `runtime_shaders` on macOS, so the app builds with the Command Line Tools alone (no Xcode `metal` compiler).
- Consequences: we are one step behind official GPUI. Move to the first GPUI Kit release that targets official `gpui` 0.3.x; the app crate is a thin layer, so the change is limited to `crates/duckypad-studio`. Report the manifest bug upstream.

## DEC-010: Editing state in a UI-free `dp-workspace` crate

- Date: 2026-12-12. Status: accepted (DPS-080).
- Context: CLAUDE.md keeps logic out of the GPUI layer so it can be tested without a window. The app needs selection, edit tracking, per-script diagnostics, profile operations and save preparation.
- Decision: `dp-workspace::Workspace` owns the card as read (`base`), the edited card, the selection and diagnostics. Compiles are `Job`s the app runs on a background executor and hands back with `finish_compile`, which drops stale results. Saving uses the plan from `prepare_save` as the reviewed plan: `dp_sync::save` only writes if the plan it makes after re-reading the device equals it, so a card changed since reading stops the save before any write.
- Consequences: the GPUI crate only renders views and forwards events. 26 unit and fake-device tests cover the state.

## DEC-011: `unsafe` only in `dp-macos`, for macOS framework calls

- Date: 2026-12-12. Status: accepted (DPS-100).
- Context: the workspace forbids `unsafe`. Checking and requesting Input Monitoring needs `IOHIDCheckAccess` and `IOHIDRequestAccess` from IOKit, which have no safe Rust binding in our pinned dependencies.
- Decision: a small `dp-macos` crate sets its own lints: `unsafe_code = "deny"` with `#[allow]` only on the FFI module, and `clippy::undocumented_unsafe_blocks = "deny"`. Constants come from the macOS SDK header (`hidsystem/IOHIDLib.h`), quoted in comments. Every other crate keeps `unsafe_code = "forbid"`.
- Consequences: one reviewed place for platform calls. The NSColorPanel bridge (DPS-101), if chosen, goes here too.

## DEC-012: Ad-hoc signing until a Developer ID is available

- Date: 2026-12-12. Status: accepted (DPS-007).
- Context: Nilesh does not have an Apple Developer ID yet and will get one. Notarisation (DPS-103) needs it.
- Decision: `scripts/bundle-app.sh` signs the bundle ad-hoc with the hardened runtime. `SIGN_IDENTITY="Developer ID Application: …"` switches it to a real identity without other changes. DPS-103 stays Draft until the ID exists.
- Consequences: macOS ties permissions such as Input Monitoring to the code signature, and an ad-hoc signature changes with every build, so the grant was lost after a rebuild (seen 12 Dec 2026: `0xE00002E2 not permitted` with the toggle on).
- Update (12 Dec 2026, accepted by Nilesh): a self-signed code-signing certificate "duckyPad Studio Development" was created in Nilesh's login keychain, with key access limited to `/usr/bin/codesign`. `bundle-app.sh` uses it when present, so the designated requirement (identifier plus certificate) stays the same across builds. Replace it with the Developer ID when available.

## DEC-013: Save review as a sheet window; Backups in its own window

- Date: 2026-12-12. Status: accepted (Nilesh asked for both).
- Context: the save review was an overlay inside the main window and Backups was a full screen in it. Nilesh wants the Save review to pop up as a separate window, with the main window visible behind it and blocked, and Backups as a separate window too. The design canvas shows Backups only as the device panel's "Backups…" button.
- Decision: the Save review opens as its own window with a title bar ("Save to duckyPad"), centred over the main window. While it is open the main window stays visible behind a light veil that takes clicks and brings the Save window forward. Closing the Save window cancels, except while writing. (A `WindowKind::Dialog` sheet was tried first; Nilesh wants a separate window like the Backups window, 12 Dec 2026.) The save's result is shown in the main window. Backups opens a normal, non-modal window (Backups.dc.html) from the device panel and the app menu; the Backups tab is removed from the title bar, as on the TitleBar artboard. Restore asks in the Backups window and loads into the main window as an undoable edit. Both windows render from the main window's `Studio`, so there is one copy of the state.
- Consequences: the save no longer runs in a window-bound task; it reports back through the main window's handle. A new read or save refreshes the Backups window.

## DEC-014: Keep the official config.txt line order for the pressed colour

- Date: 2026-12-12. Status: accepted (Nilesh).
- Context: firmware 3.0.4 (`profiles.c`, `parse_profile_config_line`) reads config.txt in order. `BG_COLOR` sets every key's colour and its pressed colour to the opposite; `SWCOLOR_<N>` sets key N's colour and resets its pressed colour to the opposite; `KEYDOWN_COLOR` sets the pressed colour of every key. The firmware comment says the order should be BG, SW, KD, but the official configurator writes `KEYDOWN_COLOR` before the `SWCOLOR_` lines, so a custom pressed colour only reaches keys that use the profile colour.
- Decision: keep the official order, so files match what the official app writes. The UI says what happens: a chosen pressed colour lights keys that use the profile colour; keys with their own colour light their opposite.
- Consequences: the Pressed preview for a key with its own colour shows its opposite even when a pressed colour is set.

## DEC-015: Start at login through a bundled launch agent with an argument

- Date: 2026-12-12. Status: accepted (Nilesh's approach).
- Context: the design named `SMAppService.mainApp`, which registers the app as a login item but cannot pass a launch argument, so a login launch could not be told from a normal one. A login launch should open no window.
- Decision: ship a launchd property list in `Contents/Library/LaunchAgents` (`BundleProgram` = `Contents/MacOS/duckypad-studio`, `ProgramArguments` adding `--launched-at-login`, `RunAtLoad`, no `KeepAlive`) and register it with `SMAppService.agent(plistName:)`. Started with the flag, the app shows only its menu bar item (DPS-122).
- Consequences: System Settings lists it under Allow in the Background rather than Open at Login. Quitting the login copy is final until the next login. `bundle-app.sh` copies the plist; debug bundles use their own label so they never clash with a release install.

## DEC-016: Closing and quitting while auto-switch is on

- Date: 2026-12-12. Status: accepted (Nilesh).
- Context: on 11 Dec Nilesh asked that the red button and Cmd+Q exit cleanly. With the auto-switcher, the app should keep switching after its window closes.
- Decision: with auto-switch on, the red button closes the window and the app keeps running in the menu bar; Cmd+Q asks Keep Running or Quit (Escape cancels). With auto-switch off, both quit as before. Quit in the menu bar item's menu always quits without asking (DPS-120).
- Consequences: the app needs a quit prompt window (artboard QuitPrompt) and must not quit when its last window closes while auto-switch is on.

## DEC-017: Flash firmware in Rust with dfu-core and nusb, not dfu-util

- Date: 2026-12-13. Status: accepted (Nilesh asked for dfu-util's function in the app and agreed the approach).
- Context: the official macOS method runs `dfu-util --device ,0483:df11 -a 0 -D <file>.dfu`. Bundling dfu-util means shipping a GPL-2.0 binary and libusb inside the signed app and parsing its text output. dfu-core 0.11.1 implements the DFU and DfuSe download state machine but does not read `.dfu` files; dfu-nusb 0.2.0 wraps it for nusb but requires tokio and an async open.
- Decision: a new UI-free crate `dp-dfu`. It parses DfuSe files itself (following dfu-util's `dfuse.c` and `dfu_file.c`), runs dfu-core's synchronous downloader over its own small nusb transport, and is tested against a simulated STM32 DfuSe bootloader with fault injection. Only files with one target (alt 0) and one element at 0x08000000 that fit the 64 KB flash are accepted. The flash ends with the zero-length download that makes DfuSe bootloaders leave; if the device stays in the bootloader, the app asks for RESET.
- Consequences: no read-back verification (dfu-core has no upload); success is confirmed by the version the duckyPad reports after restarting. The first real flash is a hardware test with Nilesh present.

## DEC-018: Fetch the firmware catalogue with the system curl

- Date: 2026-12-13. Status: accepted.
- Context: the catalogue needs two HTTPS requests (the GitHub contents listing and one download). Rust HTTP clients bring a TLS stack: ureq's default pulls in aws-lc-rs (CMake and a C build), and native-tls needs OpenSSL on the Linux CI.
- Decision: `dp-dfu` runs `/usr/bin/curl` (always present on macOS; also on the CI runners) with a 20 s timeout, behind a `Fetch` trait so tests need no network. Downloads are checked against GitHub's size and git blob SHA-1, then the DfuSe CRC and image checks.
- Consequences: no new TLS dependency. The system proxy and certificate settings apply as for any curl call.
