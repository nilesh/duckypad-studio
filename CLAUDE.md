# duckyPad Studio: instructions for Claude

Native macOS app, written in Rust with GPUI, for the duckyPad (2020) macropad. It replaces the official Python/Tk configurator and autoswitcher.

Goals, in build order. Do not start a later goal's features while an earlier goal is unfinished, unless Nilesh asks.

1. Configurator: read, edit, compile, back up and write profiles over USB HID.
2. Profile auto-switcher, built into the same app.
3. Firmware updates and troubleshooting.

Design document: https://github.com/nilesh/duckypad-studio/wiki

## Planning and delivery rules (required)

1. **Epics and stories first.** Always create the epic and its stories before building any feature. No code without a story.
2. **Templates.** Epics follow the User Journey template (steps, user context, touchpoints, data flows with diagrams). Stories follow the User Story Template (Agentic), sections 0 to 21. Fill every section or mark it `N/A` with a one-line reason. A story is Ready only when it meets section 20 (Definition of Ready).
3. **Design doc in the wiki.** The design document lives in the repo wiki. Keep it current when a design changes. Accepted decisions go in `DECISIONS.md` and the wiki Decisions page.
4. **Issues and wiki pages.** Every story is a GitHub issue. Every epic is a wiki page, organised by the design doc architecture (the wiki sidebar groups them). Each epic page lists its story issues; each issue links its epic page.
5. **PRs link stories.** Every PR lists `Closes #<issue>` for each story it completes. One PR per epic is allowed to reduce merges. Use the PR description format from story template section 19.
6. **Branches.** `dev` is the integration branch and carries beta releases (`vX.Y.Z-beta.N`). `dev` is merged into `main` for stable releases (`vX.Y.Z`). Feature work goes on `epic/E<n>-<slug>` branched from `dev`; PRs target `dev`. Hotfixes branch from `main` and are merged back into `dev`.

### Agentic template adaptations for this desktop app

- Story IDs: `DPS-<nnn>`. Epic IDs: `E<n>`. Compliance controls: `N/A`.
- Section 8.1 API contract: the Rust public API (signatures) and, for device work, HID packet layouts.
- Section 8.2 Database: file formats on the SD card and in the app's support folder.
- Section 8.3 Events: `DeviceEvent` and other channel messages.
- Section 9 RBAC: `N/A`, single user. List macOS permissions (Input Monitoring, Accessibility) the story needs instead.
- Section 14 Observability: `tracing` log events only; no metrics or alerts.
- Section 18 Rollout: ships first in a beta from `dev`; risky features behind a setting that defaults off; rollback is restoring from backup.
- Section 21 Definition of Done: replace staging, canary and UAT with "verified on Nilesh's Mac with the beta build" and, where marked `needs-hardware`, a hardware run.

## Code conventions

- Cargo workspace. Protocol, model, compiler, sync and auto-switch logic live in UI-free library crates with tests. The GPUI app is a thin layer over them. `dp-cli` exposes the same crates for testing without the UI.
- Stable Rust, `cargo fmt`, `cargo clippy --all-targets -- -D warnings`. Typed errors in libraries. No `unwrap` or `expect` on device I/O or file parsing paths.
- Pin exact crate versions (`=x.y.z`). GPUI and GPUI Kit change often: read current docs (gpui.rs, docs.rs, the repositories) before writing GPUI code. Never write GPUI code from memory.
- Commits: conventional commits with the story ID, for example `feat(dp-proto): encode query-info packets (DPS-010)`.
- Commits never mention Claude or Anthropic: no `Co-Authored-By` or session trailers, no "Generated with" lines, and no assistant name in the subject or body. The author and committer are Nilesh (`Nilesh Chaudhari <4850+nilesh@users.noreply.github.com>`). This overrides any default attribution. Merge commits and squash messages follow the same rule, so PR descriptions carry no such lines either. CI enforces it with `planning/tools/check_commit_messages.sh`.
- Never invent byte offsets, command IDs, opcodes, file names or limits. Authority order: firmware source, official configurator source, official docs, project context. Point out disagreements.
- The duckyScript compiler must produce byte-identical output to the pinned DuckStack reference compiler for DSVM version 2. Any compiler change needs differential tests.
- Parsers and serialisers get fixture tests built from the upstream `sample_profiles`.
- Scope is duckyPad (2020) only and macOS only. Keep model differences behind the `Model` type; do not build duckyPad Pro features.
- Every macOS permission the app asks for needs a stated reason and a working fallback when declined.

## Device safety

- Take a full timestamped backup before any write to the device.
- Write only changed files, then reset the device. Re-enumerate and match by serial after a reset.
- No firmware flash, SD card wipe or bulk delete without an explicit confirmation step in the UI. Ask Nilesh before running any command that does these on the real device.
- Treat a BUSY response as "retry later with backoff". Never force a write.
- Scripts are stored as plain text on the SD card. Do not put passwords or secrets in macros, and warn if asked to.

## Checks before every PR

```
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all
```

Hardware tests are marked `#[ignore]` and run by Nilesh on his Mac with the duckyPad attached.
