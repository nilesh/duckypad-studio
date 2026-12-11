# duckyPad Studio development plan

Dec 12, 2026 · @Nilesh Chaudhari

## Summary

This plan turns the [design doc](https://claude.ai/artifact/7dpuZm1f4MKKFj6iMiBu7f) into 13 epics and 84 stories across 6 releases, with the GitHub setup and working rules around them. Nothing is created on GitHub until you approve.

Please approve or change:

1. **Ways of working:** where code is built and tested, the `main` / `dev` / epic-branch model, one PR per epic.
2. **GitHub layout:** design doc and epic pages in the wiki, stories as issues, labels and milestones.
3. **Release plan:** three betas from `dev`, then 1.0, 1.1 and 1.2 from `main`.
4. **Epics and stories:** the list in this doc.
5. **Template use:** epics as user journeys, stories in the agentic template with the changes listed for a desktop app.

Five things need you before work starts; they are listed next.

## Before work starts

The first two items block everything on GitHub. I checked both on 12 Dec 2026: the repo is readable, but pushes are refused and the wiki repository does not exist yet.

| Item | Why | Action |
| --- | --- | --- |
| GitHub write access | Pushes, issues and wiki edits are refused because the Claude GitHub App is not installed for `nilesh/duckypad-studio`. | Install the app at github.com/apps/claude/installations/select\_target, or reconnect GitHub in claude.ai settings. |
| Wiki initialised | GitHub creates the wiki's git repository only after the first page is saved in the web UI. | Create a one-line Home page once. I replace it. |
| Branch protection | `main` and `dev` should require a PR and green CI. | You set it, or I set it once the app has admin access. |
| Mac details | macOS version, Apple Silicon or Intel, and whether you have an Apple Developer ID decide the signing and notarisation stories. | Tell me. |
| Hardware runs | I work in a cloud Linux workspace. The shell on your computer is a Linux VM with no USB access, so I can't reach the duckyPad. | You run the `dp-cli` hardware scenarios on your Mac and paste the output on the story. |

CLAUDE.md with your six rules is already in your local repo folder (`~/projects/duckypad/duckypad-studio`), uncommitted. It goes into the first PR once pushes work.

## Ways of working

### Where code is built and tested

- **Libraries and CLI** (`dp-proto`, `dp-device`, `dp-model`, `dp-script`, `dp-sync`, `dp-autoswitch` logic, `dp-dfu` file handling, `dp-cli`): I write, build and test them in the cloud workspace on Linux. Most tests run against the fake duckyPad and fixtures, so no hardware is needed.
- **macOS-only code** (the GPUI app, `dp-macos`, signing): built and tested on GitHub Actions macOS runners. I can't run the GUI, so each UI PR includes CI-built artifacts, and you check them on your Mac.
- **Compiler:** differential tests run the pinned DuckStack Python compiler in CI next to ours.
- **Hardware:** stories labelled `needs-hardware` end with a `dp-cli` scenario you run on your Mac with the duckyPad attached.

### Branches and releases

1. `main` holds stable releases only, tagged `vX.Y.Z`. Protected.
2. `dev` is the default branch and carries betas, tagged `vX.Y.Z-beta.N`. Protected.
3. Each epic gets a branch `epic/E<n>-<slug>` from `dev`, one PR per epic into `dev`. Large epics (the compiler, the app UI) may split into two or three PRs, each still covering whole stories.
4. A release is a PR from `dev` to `main`, then a tag and a GitHub Release with notes built from the merged stories.
5. Hotfixes branch from `main` as `hotfix/DPS-<nnn>-<slug>`, merge to `main`, then `main` merges back into `dev`.

### Pull requests

- Title `E<n>: <epic name>` (or `E<n> part <k>`). Body uses the PR format from story template section 19, plus `Closes #<issue>` for every story it completes.
- Commits are conventional commits with the story ID, for example `feat(dp-proto): encode query-info packets (DPS-010)`.
- CI must be green: `cargo fmt`, `clippy -D warnings`, tests on Linux and macOS, and the compiler differential job.
- I open PRs; you review and merge. Epic PRs use a merge commit so story commits stay visible; `dev` to `main` also uses a merge commit.

### Ready and Done

- **Ready:** template section 20, applied when the epic starts. All 22 sections filled or `N/A` with a reason, acceptance criteria with real data, a test matrix row per criterion, size M or smaller.
- **Done:** template section 21 adapted: all acceptance criteria met; tests in the matrix pass in CI; hardware run done where labelled; wiki and CHANGELOG updated; PR merged to `dev`; checked by you in the next beta build.

## GitHub layout

### Wiki

The wiki becomes the master copy of the design doc. The Claude doc stays as a snapshot with a link to the wiki. Diagrams are redrawn in Mermaid, which GitHub renders.

- **Home:** what the app is, current release, links.
- **Design** (one page per design doc section): Overview and Goals, Architecture, Crate Design, Device Session, Configurator, duckyScript Compiler, Auto-switcher, Firmware and Diagnostics, UI Structure, macOS Packaging and Permissions, Device Safety, Testing Strategy, Decisions, Risks and Open Questions, Device Facts (from the project context file).
- **Epics:** an index page with a status table, then one page per epic, `Epic-E<n>-<slug>`, written in the User Journey template: user context, steps, touchpoints and pain points, data flows with a Mermaid flow or ER diagram, and the story issues.
- **Process:** Release Plan, Branching and Releases, Contributing (points to CLAUDE.md), Story Template.
- `_Sidebar.md` groups the pages under Design, Epics and Process.

### Issues

- One issue per story, titled `DPS-<nnn> <action-oriented title>`, body in the agentic template.
- Issues are created with sections 0 to 3 and outline acceptance criteria (status Draft). All 22 sections are filled in when their epic starts. Writing about 1,850 sections up front would go stale before it is used.
- Labels: `story`, `epic:E0` to `epic:E12`, `crate:<name>`, `phase:0` to `phase:3`, `P0` / `P1` / `P2`, `size:XS` to `size:M`, `needs-hardware`, `macos-only`.
- Milestones: one per release (next section).
- Optional: a GitHub Projects board with Backlog, Ready, In progress, In review and Done. Say if you want it.

## Release plan

Three betas from `dev` reach a stable 1.0 configurator, then each later goal ships as a minor release. Each row is a GitHub milestone.

| Release | Branch | Epics | What you can do | Exit check |
| --- | --- | --- | --- | --- |
| 0.1.0-beta | `dev` | E0, E1, E2, E3, E6 (read side) | Back up and inspect your card from the command line | `dp-cli dump` backs up your card and re-writes every file with zero byte differences |
| 0.2.0-beta | `dev` | E4, E7 (view and edit), E8 (icon) | Open the app, see the device, edit keys and scripts, compile | The whole compiler corpus is byte-identical to the reference |
| 0.3.0-beta | `dev` | E5, E6 (push), E7 (save, backups), E8 (signing) | Save changes to the duckyPad from the app | A one-key edit writes only that key's files and the re-dump matches; an unplugged save recovers |
| 1.0.0 | `main` | E7 (settings, keymaps, permissions, app help) | Daily use instead of the official configurator | You sign off after using the beta daily |
| 1.1.0 | `main` | E9, E10 | Profiles follow the app in front; menu bar, Dock and login settings | Switching follows apps with the window closed and pauses during saves |
| 1.2.0 | `main` | E11, E12 | Update firmware, run health checks, full duckyScript help | Re-flash 3.0.4 end to end; every health check runs on your device |

## Epics and stories

Epics follow the design doc's architecture: one per crate or feature area, each named for the user goal its journey describes. 84 stories in all.

| Epic | User journey | Crates | Release | Stories |
| --- | --- | --- | --- | --- |
| E0 Foundations and spikes | Nilesh sets up the project and proves the three risky parts work | workspace, CI | 0.1 | 8 |
| E1 Talk to the device | The app finds the duckyPad and exchanges commands with it | `dp-proto` | 0.1 | 6 |
| E2 One safe connection | The connection survives busy states, resets and unplugging | `dp-device` | 0.1 | 6 |
| E3 Understand the card | The app reads every card file and writes it back unchanged | `dp-model` | 0.1 | 6 |
| E4 Scripts to bytecode | A script compiles exactly as the official app would | `dp-script` | 0.2 | 11 |
| E5 Save safely | Changes reach the card with a backup, and survive an unplug | `dp-sync` | 0.3 | 7 |
| E6 Command line | Nilesh tests every device action without the UI | `dp-cli` | 0.1 to 0.3 | 5 |
| E7 Edit keys and profiles | Nilesh edits keys, scripts and profiles in the app and saves | app | 0.2 to 1.0 | 12 |
| E8 A proper Mac app | Icon, permissions, colour panel and signing feel native | `dp-macos`, bundle | 0.2 to 1.0 | 4 |
| E9 Follow the app in front | The profile changes as Nilesh switches apps | `dp-autoswitch`, `dp-macos` | 1.1 | 7 |
| E10 Live in the menu bar | Auto-switch keeps running with the window closed | `dp-macos`, app | 1.1 | 3 |
| E11 Update firmware | Nilesh updates or re-flashes firmware with a guided flow | `dp-dfu`, app | 1.2 | 5 |
| E12 Health and help | Nilesh finds and fixes problems, and learns duckyScript in the app | app | 1.0 to 1.2 | 4 |

### E0 Foundations and spikes

- DPS-001 Set up the Cargo workspace, crate skeletons and CLAUDE.md conventions
- DPS-002 Set up CI on Linux and macOS, with PR and issue templates
- DPS-003 Vendor upstream references at pinned commits (DuckStack compiler, sample profiles, standard library, grammar) with a NOTICE file
- DPS-004 Spike: open the command interface without sudo from a signed bundle (`needs-hardware`)
- DPS-005 Spike: GPUI 0.3.0 window with a multi-line editor; choose the component library
- DPS-006 Spike: compile the 6 sample scripts byte-identical; choose compiler option A or B
- DPS-007 Set up a stable code-signing identity and an `.app` bundling script
- DPS-008 Release workflow: betas from `dev`, stable from `main`, release notes from closed stories

### E1 Talk to the device (`dp-proto`)

- DPS-010 Encode and decode 64-byte packets and status codes
- DPS-011 Typed commands: query info, profile switching, sleep and wake, clock, persistent globals
- DPS-012 Typed file commands: open, read, write, close, delete, make and remove folders, SD dump steps
- DPS-013 Find the duckyPad and open the command interface non-exclusively
- DPS-014 Format the serial number the way the official apps do
- DPS-015 Fake duckyPad for tests: in-memory card with BUSY and disconnect injection

### E2 One safe connection (`dp-device`)

- DPS-020 Device actor that owns the HID handle, with a request queue
- DPS-021 Connection state machine with hot-plug polling
- DPS-022 BUSY backoff and reply timeouts
- DPS-023 Software reset, wait, and re-enumerate by serial
- DPS-024 Exclusive leases for file access; drop auto-switch requests while held
- DPS-025 Firmware range check and read-only mode

### E3 Understand the card (`dp-model`)

- DPS-030 Parse and write `profile_info.txt`
- DPS-031 Parse and write `config.txt`, keeping unknown lines (including `x<N>`) verbatim
- DPS-032 Parse and write `dpp_config.txt`
- DPS-033 Parse keymap files
- DPS-034 Validate against the 2020 limits
- DPS-035 Round-trip fixtures from the upstream sample profiles

### E4 Scripts to bytecode (`dp-script`)

- DPS-040 Generate the opcode table from `dsvm_common.py` and check it in CI
- DPS-041 Preprocessor: DEFINE, aliases, REPEAT, LOOP, STRING splitting, imports, key-flag prologue
- DPS-042 Line rewriter and statement parser
- DPS-043 Expression parser with Python precedence
- DPS-044 Scoping: globals, locals, reserved variables
- DPS-045 Optimiser: constant folding and dead-function removal
- DPS-046 Code generator: instructions, strings, print markers
- DPS-047 Diagnostics with line and column in the user's script
- DPS-048 Bundle a pinned standard library with an explicit update
- DPS-049 Differential test harness against the reference compiler, with generated expressions
- DPS-050 Lints: typing too fast, secrets in STRING lines

### E5 Save safely (`dp-sync`)

- DPS-060 Dump the card, skipping files whose MD5 is in a recent backup
- DPS-061 Fetch the root files the dump skips: device settings, active keymap, persistent globals
- DPS-062 Timestamped backup store
- DPS-063 Diff a draft card against the snapshot into a file plan
- DPS-064 Write the journal and apply the plan
- DPS-065 Reset, re-dump and verify after writing (`needs-hardware`)
- DPS-066 Resume or restore after an interrupted save

### E6 Command line (`dp-cli`)

- DPS-070 `info` and `goto-profile`
- DPS-071 `dump` and `diff`
- DPS-072 `compile`
- DPS-073 `push` with backup, plan preview and confirmation
- DPS-074 Hardware test scenarios for Nilesh to run (`needs-hardware`)

### E7 Edit keys and profiles (app)

- DPS-080 App shell: window, Workspace model, background tasks, shared title bar
- DPS-081 Device panel and connection status
- DPS-082 Device drawing with XDA keycaps and OLED preview
- DPS-083 Key editor: name, colour, options
- DPS-084 Script editor: highlighting, diagnostics, size counter
- DPS-085 Profile switcher and profile menu: new, rename, duplicate, reorder, delete
- DPS-086 Profile settings panel, including the landscape view
- DPS-087 Save sheet with file plan, progress and recovery
- DPS-088 Backups screen: list, compare, restore
- DPS-089 Device settings and keymaps
- DPS-090 Permissions onboarding screen
- DPS-091 Help screen with the app topics

### E8 A proper Mac app (`dp-macos`, bundle)

- DPS-100 Input Monitoring check and request
- DPS-101 Bridge to the system colour panel
- DPS-102 App icon assets: `.icns` and the menu bar template image
- DPS-103 Hardened runtime and notarisation, once a Developer ID is available

### E9 Follow the app in front (`dp-autoswitch`)

- DPS-110 Rule model, storage and matcher
- DPS-111 Frontmost-app observer
- DPS-112 Switch policy: debounce, check the current profile, BUSY, pause
- DPS-113 Auto-switch screen: rule list and editor
- DPS-114 Import rules from the official autoswitcher
- DPS-115 Window-title rules through Accessibility, opt-in
- DPS-116 Set the device clock on connect

### E10 Live in the menu bar

- DPS-120 Menu bar item and menu
- DPS-121 Hide Dock icon setting
- DPS-122 Start at login

### E11 Update firmware (`dp-dfu`)

- DPS-130 Firmware catalogue from GitHub
- DPS-131 Validate DfuSe files
- DPS-132 Detect DFU mode and flash with progress (`needs-hardware`)
- DPS-133 Post-flash version check and recompile
- DPS-134 Firmware screen and guided flow

### E12 Health and help

- DPS-140 Diagnostics engine
- DPS-141 Health checks screen
- DPS-142 duckyScript help topics
- DPS-143 Troubleshooting topics

## Templates

**Epics** use your User Journey template on their wiki page: who the user is and why, the steps in order, every touchpoint (screens, OLED, device lights, menu bar, alerts) with pain points, and the data flows between crates and files, drawn in Mermaid with an ER diagram where card files are involved. Then the list of story issues.

**Stories** use the User Story Template (Agentic), all 22 sections. Sections that assume a web service are adapted for a single-user desktop app:

| Section | Change |
| --- | --- |
| 0 Metadata | IDs `DPS-<nnn>`; reviewers: Nilesh; compliance controls: `N/A` |
| 4 Codebase anchors | Branch is the epic branch `epic/E<n>-<slug>`, since PRs are per epic |
| 8.1 API contract | Rust public API (signatures) and, for device stories, HID packet layouts |
| 8.2 Database | File formats on the SD card and in the app's support folder |
| 8.3 Events | `DeviceEvent` and other channel messages |
| 9 RBAC | `N/A`, single user; lists the macOS permissions the story needs instead |
| 10 UI spec | Links the design canvas frame instead of Figma |
| 14 Observability | `tracing` log events only; no metrics or alerts |
| 18 Rollout | Ships in a beta first; risky features behind a setting that defaults off; rollback is restore from backup |
| 21 Done | Staging, canary and UAT become "checked on your Mac in the beta build", plus a hardware run where labelled |

Both templates and these changes go on the wiki's Story Template page, and the rules are in CLAUDE.md.

## Order of work

Once you approve and GitHub access works:

1. **GitHub setup.** Create `dev` and make it the default branch; labels and milestones; the wiki (design pages, epic journey pages, process pages, sidebar); all 84 issues as Draft, linked to their epic pages.
2. **E0 first.** Fill E0's stories to Ready, then build: workspace and CI (DPS-001 to 003), the compiler spike (DPS-006) and GPUI spike (DPS-005) in parallel, then the hardware spike (DPS-004) as a small signed binary you run. The spikes decide the compiler option, the UI component library and whether a privileged helper is needed. I report each result on its issue and record accepted decisions in `DECISIONS.md`.
3. **Libraries in parallel.** E1 and E3 together (no dependencies), with E4 running alongside because it is the largest. Then E2 and E5 on top of E1.
4. **0.1.0-beta.** E6 read commands over E1 to E3, and your hardware run of `dp-cli dump` on your card.
5. **Then the app.** E7 and E8 for 0.2 and 0.3, then the remaining stories for 1.0.

Each epic starts with its stories brought to Ready. You can review them on the issues before I build.

## Risks to the plan

| Risk | Effect | Mitigation |
| --- | --- | --- |
| I can't reach the duckyPad or run the GUI | Slower feedback on device and UI work | Fake duckyPad in tests, `dp-cli` scenarios you run, CI-built app artifacts you check |
| The no-sudo HID spike fails | A privileged helper is needed, which changes `dp-device` | Spike first (DPS-004); re-plan E2 before building on it |
| GPUI 0.3.0 and GPUI Kit keep changing | UI stories slip | Libraries and CLI first; thin UI layer; versions pinned |
| The compiler is bigger than expected | 0.2 slips | Split into parts; differential tests from day one; option B as fallback |
| The full template on every story is heavy | Planning time crowds out building | Draft issues now, fill to Ready one epic at a time |
| GitHub access can't be granted to Claude | No issues, wiki or PRs from me | I write the wiki pages and issue bodies as files with a `gh` script you run locally, and send patches for you to push |
