# duckyPad Studio

A native macOS app for the [duckyPad (2020)](https://github.com/dekuNukem/duckyPad), the original 15-key macropad by dekuNukem. It reads your profiles over USB, lets you edit keys, colours and duckyScript, compiles the scripts to bytecode and writes the changes back. It is written in Rust with [GPUI](https://www.gpui.rs) and runs without `sudo`.

It replaces the official Python/Tk configurator, which on macOS has to be started with `sudo` from a terminal.

![duckyPad Studio main window](docs/images/main-window.png)

> **Release status:** no signed download yet. A signed and notarised release of the app will be available in the near future. Until then you can build it from source (below).

## What it does

**Editing**
- Reads the duckyPad's SD card over USB as soon as the device is plugged in.
- Shows the device as you see it on your desk: keycaps in their colours and an OLED preview. The – and + buttons switch profiles, as they do on the device.
- Edits key names, with a live count of how many of the 7 characters you have used.
- Edits the "when pressed" and "when released" scripts. Highlighting and error checking run as you type, and a counter shows the compiled size.
- Opens a large script editor window (⇧⌘E) with find, comment, indent, go to line and font size. A help sidebar covers every duckyScript command the duckyPad (2020) firmware supports, with examples you can insert.
- Groups colour settings by what they apply to: one key, the whole profile, or the whole device. They follow the firmware's own rules for the pressed colour.
- Lets you add, duplicate, rename, delete and reorder profiles, and set the device's keyboard layouts.
- Undo and redo for every edit (⌘Z, ⇧⌘Z), and Revert All Changes back to what is on the device.

**Saving safely**
- Before anything is written, the app takes a full timestamped backup of the card.
- The Save window lists each file that will change, then writes only those files.
- It compiles the scripts with a Rust port of the official DuckStack compiler. On every test case, including all 85 scripts on a real card, the output is byte-identical to the reference compiler (DSVM version 2).
- After writing, it resets the device, finds it again by serial number and checks the result.
- If the device is busy it waits and retries. A save interrupted by unplugging the device can be finished later.
- The Backups window lists every backup. You can compare one with the device and restore it, and a restore can be undone.

**Command line:** `dp-cli` does the same things from a terminal (see below).

### What it does not do (yet)

- Profile auto-switching based on the frontmost app is the next goal, after the configurator.
- Firmware updates and troubleshooting come after that.
- duckyPad Pro, Windows and Linux are out of scope.

## Requirements

- A Mac running macOS 13 (Ventura) or later.
- A duckyPad (2020) running firmware 3.x. Tested with 3.0.4.
- To build: [rustup](https://rustup.rs) and the Xcode Command Line Tools (`xcode-select --install`). rustup installs the pinned toolchain (Rust 1.100.1) from `rust-toolchain.toml` on first build.

## Build and run

```sh
git clone https://github.com/nilesh/duckypad-studio.git
cd duckypad-studio

cargo build --release -p duckypad-studio
scripts/bundle-app.sh release
open "target/release/duckyPad Studio.app"
```

`scripts/bundle-app.sh` wraps the binary in a `.app` bundle with its icon and signs it. A debug build (`cargo build -p duckypad-studio`, then `scripts/bundle-app.sh`) produces `duckyPad Studio Dev.app` with its own bundle ID, so it never clashes with a release build.

### Signing (recommended for local builds)

macOS links the Input Monitoring permission to the app's code signature. Without a fixed signing identity, every build gets a new ad-hoc signature, and you have to grant the permission again after each rebuild. To avoid that, create a self-signed code-signing certificate once:

1. Open **Keychain Access** and choose **Keychain Access › Certificate Assistant › Create a Certificate…**
2. Name: `duckyPad Studio Development`. Identity type: **Self-Signed Root**. Certificate type: **Code Signing**.
3. Create it in your login keychain.

`bundle-app.sh` uses this certificate automatically when it finds it. To sign with another identity, such as a Developer ID, set `SIGN_IDENTITY`:

```sh
SIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)" scripts/bundle-app.sh release
```

## Using the app

1. **Plug in the duckyPad and open the app.** On first launch, macOS asks for **Input Monitoring**. The duckyPad includes a keyboard, so macOS puts access to it under this permission. The app only exchanges commands with the duckyPad and does not read your keyboard. If the permission is off, the app says where to turn it on (System Settings › Privacy & Security › Input Monitoring) and offers Retry.
2. **The app reads the card on its own.** Progress shows under the device. If the read fails, a **Read from duckyPad** button appears.
3. **Pick a profile** with the profile menu or the – and + buttons.
4. **Click a key** to edit its name, script, colour and options. Use the expand button on the script box, or ⇧⌘E, for the large editor.
5. **Save.** The button at the top right shows how many changes you have. The Save window lists the files that will be written and where the backup goes. Confirm, and the app backs up, writes, resets the device and verifies the result.
6. **Undo or revert** with the button next to Save, or from the Edit menu.
7. **Backups** are under **duckyPad Studio › Backups…** and in the device menu.

Backups are stored in `~/Library/Application Support/duckyPad Studio/backups/<serial>/`.

> Scripts are stored as plain text on the duckyPad's SD card. Don't put passwords or other secrets in macros.

### Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| ⌘Z / ⇧⌘Z | Undo / Redo |
| ⇧⌘E | Open the script editor window |
| ⌘F | Find (script editor) |
| ⌘/ | Comment or uncomment lines (script editor window) |
| ⌘L | Go to line (script editor window) |
| ⌘W | Close the current window |
| ⌘Q | Quit |

## Command line: `dp-cli`

```sh
cargo build --release -p dp-cli
target/release/dp-cli --help
```

| Command | What it does |
| --- | --- |
| `info` | Firmware version, serial number and current profile |
| `goto <profile>`, `next`, `prev` | Switch profile by number or name |
| `dump [--out DIR]` | Copy the whole card into a new backup (read-only) |
| `diff A B` | Show what writing card folder B over folder A would change |
| `validate DIR` | Check a card folder against the duckyPad (2020) limits |
| `compile FILE` | Compile a duckyScript file to bytecode, offline |
| `push DIR` | Back up, show the plan, ask, write changed files, reset and verify |
| `backups` | List the backups of the connected device |
| `resume` | Finish a save that was interrupted |

`push` asks before writing. It only deletes whole profile folders when you pass `--allow-folder-delete`.

## Project layout

A Cargo workspace. All device, file-format and compiler logic lives in library crates with no UI, so it can be tested without the app.

| Crate | Purpose |
| --- | --- |
| `dp-proto` | HID command packets for firmware 3.x, the HID transport, and a fake duckyPad for tests |
| `dp-device` | One thread that owns the USB connection: retries when busy, file transfer, reset and reconnect |
| `dp-model` | SD card model: profiles, keys, `config.txt`, keymaps, and the 2020 limits |
| `dp-script` | duckyScript to DSVM 2 bytecode compiler, byte-identical to DuckStack |
| `dp-sync` | Card dump, backups, the plan of changed files, and the journaled save with verification |
| `dp-workspace` | Editing state, undo history and script help for the app |
| `dp-macos` | macOS-only pieces: Input Monitoring and the system colour panel |
| `dp-cli` | The command line tool |
| `duckypad-studio` | The GPUI app |

## Development

Every pull request runs these checks in CI on macOS and Linux:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all
```

Tests that need a real device or local data are marked `#[ignore]`. For example, to round-trip a dump of your own card:

```sh
DP_CARD_DIR=/path/to/dump cargo test -p dp-model -- --ignored real_card
```

How the project is run:
- The [wiki](https://github.com/nilesh/duckypad-studio/wiki) holds the design document, the epics and the development plan. Every feature starts as a story, tracked as a [GitHub issue](https://github.com/nilesh/duckypad-studio/issues).
- Feature work goes on `epic/E<n>-<slug>` branches and merges into `dev`, which carries beta releases. `dev` merges into `main` for stable releases.
- Accepted design decisions are recorded in [`DECISIONS.md`](DECISIONS.md).

## Roadmap

1. **Configurator.** Read, edit, compile, back up and write profiles. Built. A signed release is coming soon.
2. **Profile auto-switcher.** Switch the duckyPad's profile to match the frontmost app. Planned.
3. **Firmware updates and troubleshooting.** Guided firmware updates and health checks. Planned.

## Credits

duckyPad, its firmware, the DuckStack compiler and the official configurator are by [dekuNukem](https://github.com/dekuNukem). This project uses them as references and is not affiliated with dekuNukem.

## License

[MIT](LICENSE)
