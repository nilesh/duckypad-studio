#!/usr/bin/env python3
"""Generate wiki pages: Home, _Sidebar, Story-Template, and one User Journey page
per epic, from planning/stories.py and the journeys below.
Output: planning/wiki/*.md (pushed to the GitHub wiki by planning/publish.sh).
"""
import importlib.util
import pathlib

ROOT = pathlib.Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("stories", ROOT / "stories.py")
data = importlib.util.module_from_spec(spec)
spec.loader.exec_module(data)
_rd_spec = importlib.util.spec_from_file_location("ready_details", ROOT / "ready_details.py")
_rd = importlib.util.module_from_spec(_rd_spec)
_rd_spec.loader.exec_module(_rd)
for _s in data.STORIES:
    if _s["id"] in _rd.READY:
        _s["status"] = "Ready"

# Architecture groups used by the sidebar, following the design doc's layers.
GROUPS = [
    ("Foundations", ["E0"]),
    ("Device layer", ["E1", "E2"]),
    ("Card and compiler", ["E3", "E4", "E5"]),
    ("Tools and app", ["E6", "E7", "E8"]),
    ("Auto-switcher", ["E9", "E10"]),
    ("Later goals", ["E11", "E12"]),
]

J = {}
J["E0"] = dict(
    who="Nilesh, building duckyPad Studio with Claude. Wants proof early that the three risky parts work before investing in screens.",
    why="If HID access needs root, if GPUI cannot host an editor, or if the compiler cannot match the reference, the plan changes. Spikes answer these first.",
    steps=["Clone the repo and run the three checks; they pass.",
           "Run `spike_query_info` with the duckyPad plugged in; it prints the firmware version and serial without sudo.",
           "Run the compiler spike; the 6 sample scripts compile byte-identical.",
           "Open the GPUI spike window and type in the editor.",
           "Read DECISIONS.md for the outcome of each spike."],
    touch=["Terminal output of the spikes", "CI status on each push", "DECISIONS.md",
           "Pain point: macOS may refuse the first HID write of a new binary (seen once in DPS-004)"],
    flow="""flowchart LR
  dev[Developer] --> ws[Cargo workspace]
  ws --> ci[CI Linux + macOS]
  ws --> vendor[vendor/upstream at pinned commits]
  vendor --> diff[Differential compiler harness]
  ws --> spike[spike_query_info] -->|HID 64-byte packets| pad[(duckyPad 2020)]""")
J["E1"] = dict(
    who="The app's device layer, acting for Nilesh. Needs typed, checked packets for every firmware 3.0.4 command.",
    why="Every feature reads or writes the card through 64-byte HID packets. One wrong offset corrupts files.",
    steps=["Find the duckyPad by VID 0483 / PID D11C and the command interface (usage 0x3A).",
           "Open it non-exclusively.", "Send query-info and decode firmware, serial, profile, sleep and clock.",
           "Send file commands and SD dump steps, decoding each reply.",
           "In tests, talk to the fake duckyPad instead, with BUSY, unplug and reset injected."],
    touch=["OLED shows `File Access Mode` and LEDs turn grey after any file command (until reset)",
           "BUSY replies while a macro runs or the settings menu is open"],
    flow="""flowchart LR
  req[Request] -->|encode| pkt[Packet 64 B, report 0x05]
  pkt --> tr{Transport}
  tr -->|hidapi| pad[(duckyPad)]
  tr -->|tests| fake[FakeDuckyPad]
  pad -->|report 0x04| rep[Reply]
  fake --> rep
  rep -->|decode| typed[DeviceInfo / DumpSdStep / chunk]""")
J["E2"] = dict(
    who="Every part of the app that needs the device: configurator, auto-switcher, CLI.",
    why="Only one owner may hold the HID handle; File Access Mode and BUSY make shared access unsafe.",
    steps=["App starts; the device actor polls for the duckyPad.", "Device found; state moves to Ready after query-info.",
           "A save takes a file lease; auto-switch requests are dropped meanwhile.", "BUSY replies are retried with backoff.",
           "After writing, the device is reset and found again by serial.", "Unplug moves to Disconnected and the UI says so."],
    touch=["Connection badge in the title bar", "Permission guidance on `not permitted`", "Read-only banner for unknown firmware"],
    flow="""stateDiagram-v2
  [*] --> Disconnected
  Disconnected --> Connecting: device found
  Connecting --> Ready: query-info OK
  Connecting --> Error: not permitted
  Ready --> FileAccess: lease taken
  FileAccess --> Resetting: save done
  Resetting --> Connecting: re-enumerate by serial
  Ready --> Disconnected: unplug
  FileAccess --> Disconnected: unplug""")
J["E3"] = dict(
    who="Nilesh, opening his card in the app. Expects to see the same profiles, names and colours as on the device.",
    why="The app must read the card exactly as firmware 3.0.4 does and never lose lines it does not understand.",
    steps=["The dump arrives as a map of SD path to bytes.", "`profile_info.txt` gives the profile order; entries the firmware skips are flagged.",
           "Each `config.txt` gives key names, colours and options; Pro lines are kept but hidden.",
           "Device settings and keymaps are read for display.", "Validation lists every problem against 2020 limits.",
           "Edits change only the lines they touch; an unedited card writes back byte-identical."],
    touch=["Profile list in the switcher", "Key names on the device drawing (7 characters)", "Validation messages in the save sheet"],
    flow="""erDiagram
  CARD ||--|| PROFILE_INFO : "profile_info.txt"
  CARD ||--o{ PROFILE : "profile_<name>/"
  CARD ||--o| DEVICE_SETTINGS : "dpp_config.txt"
  CARD ||--o{ KEYMAP : "keymaps/dpkm_*.txt"
  PROFILE ||--|| CONFIG : "config.txt"
  PROFILE ||--o{ KEY_SCRIPT : "key<N>[-release].txt"
  PROFILE ||--o{ BYTECODE : "key<N>[-release].dsb"
  CONFIG ||--o{ CONFIG_LINE : "z, ab, dr, BG_COLOR, SWCOLOR_ ..."
""")
J["E4"] = dict(
    who="Nilesh, writing duckyScript in the app.", why="The firmware runs bytecode compiled on the Mac; it must match the official compiler byte for byte.",
    steps=["Type a script; errors appear with line numbers.", "Save; each changed key is compiled.", "Bytecode is checked against the 2020 size and variable limits."],
    touch=["Diagnostics in the editor", "Size counter", "Lints for fast typing and secrets"],
    flow="""flowchart LR
  src[key.txt] --> pre[Preprocessor] --> rw[Line rewriter] --> parse[Parser, Python precedence]
  parse --> scope[Scoping] --> opt[Optimiser] --> gen[Codegen] --> dsb[key.dsb]
  ref[(Reference Python compiler)] -.differential tests.-> dsb""")
J["E5"] = dict(
    who="Nilesh, saving changes to the duckyPad.", why="Saves touch the real card; they must be backed up, minimal, recoverable and verified.",
    steps=["Dump the card (MD5 cache from recent backups).", "Take a full timestamped backup.", "Diff the edited card into a file plan.",
           "Journal and apply the plan with BUSY backoff.", "Reset, reconnect by serial, re-dump and verify.", "If interrupted, resume or restore on next connect."],
    touch=["Save sheet with the plan and progress", "Recovery prompt after an unplug", "Backups screen"],
    flow="""flowchart LR
  dev[(Device)] -->|dump| snap[Snapshot]
  snap --> bk[(Backup store)]
  draft[Edited card] --> plan[Diff plan]
  snap --> plan
  plan --> jr[(Journal)] --> apply[Apply] --> dev
  apply --> verify[Reset + re-dump + compare]""")
J["E6"] = dict(
    who="Nilesh or a developer at a terminal.", why="Device behaviour must be testable without the UI.",
    steps=["`dp-cli info` shows the device.", "`dp-cli dump ./backup` copies the card.", "`dp-cli compile` builds a script.", "`dp-cli push ./card` shows a plan and asks before writing."],
    touch=["Terminal prompts", "Exit codes for scripts"],
    flow="""flowchart LR
  cli[dp-cli] --> device[dp-device] --> proto[dp-proto]
  cli --> sync[dp-sync] --> model[dp-model]
  cli --> script[dp-script]""")
J["E7"] = dict(
    who="Nilesh, editing keys and profiles daily.", why="The app replaces the official configurator.",
    steps=["Open the app; the device drawing shows the current profile.", "Click a key; edit name, colour, options and script.",
           "Switch or manage profiles from the switcher.", "Save; review the plan and watch progress.", "Restore an older backup if needed."],
    touch=["Title bar", "Device drawing and OLED preview", "Key editor", "Save sheet", "Backups screen", "Help"],
    flow="""flowchart LR
  ui[GPUI views] --> ws[Workspace model] --> model[dp-model]
  ws --> device[dp-device] --> pad[(duckyPad)]
  ws --> sync[dp-sync]""")
J["E8"] = dict(
    who="Nilesh, installing and running the app on macOS 15.", why="A signed app keeps permissions and feels native.",
    steps=["Install the app bundle.", "First launch explains Input Monitoring if needed.", "Pick colours with the macOS colour panel.", "See the C2 icon in Dock and menu bar."],
    touch=["Permission onboarding", "NSColorPanel", "Gatekeeper"],
    flow="""flowchart LR
  app[duckyPad Studio.app] --> macos[dp-macos] --> appkit[AppKit / IOKit]""")
J["E9"] = dict(
    who="Nilesh, moving between a terminal, a browser and other apps all day, with the duckyPad next to the keyboard.",
    why="The duckyPad should show the keys for the app in front without pressing + or −. The official autoswitcher is a separate app that has to be started with sudo from a terminal on macOS.",
    steps=["Open the Auto-switch tab. The app finds the official autoswitcher's rules and offers to import them.",
           "Check the import preview (\"Ghostty → Numpad\", \"Cra → Browser\") and import. Rules whose profile is not on the duckyPad are tagged.",
           "Add a rule: pick Safari from the running apps and Browser from the duckyPad's profiles.",
           "Switch to Ghostty. The duckyPad changes to Numpad within half a second, waking up if it was asleep.",
           "Press + on the duckyPad, then switch away and back. The switcher sees the device's real profile and switches again.",
           "Start a save in the configurator. Switching pauses during the save and picks up the app in front when the device is ready again.",
           "Leave \"When no rule matches\" on Stay on the current profile."],
    touch=["Auto-switch tab with an On, Off or Paused tag in the title bar", "Rule list and rule editor", "Import preview",
           "The duckyPad's OLED and key lights", "Device panel line: Auto-switch on, last switch",
           "Pain point: profile names are matched exactly (case-sensitive) by the firmware",
           "Pain point: window-title rules come later (DPS-115); imported title conditions are kept but not used yet"],
    flow="""flowchart LR
  ws[NSWorkspace: app activated] --> obs[dp-macos observer]
  obs --> pol[dp-autoswitch policy]
  rules[(autoswitch.json)] --> pol
  snap[Card snapshot: profile names] --> pol
  pol -->|goto profile by name 0x17| dev[dp-device]
  dev -->|get info 0x00: current profile| pol
  dev --> pad[(duckyPad)]
  imp[official config.txt] -->|import| rules""")
J["E10"] = dict(
    who="Nilesh, with the main window closed most of the day.",
    why="Switching has to keep going without the window, start with the Mac, and stay out of the Dock if he wants.",
    steps=["With auto-switch on, close the main window. The app keeps running in the menu bar, showing the duckyPad's profile (\"Numpad\").",
           "Click the menu bar item: status line, Pause switching, Open duckyPad Studio, settings and Quit.",
           "Pause switching for a demo. The item shows Paused until Resume switching.",
           "Turn on Start at login. After a restart the switcher runs in the menu bar with no window.",
           "Turn on Hide Dock icon. The app leaves the Dock and the app switcher.",
           "Quit from the menu, or with Cmd+Q."],
    touch=["Menu bar item and its menu", "Dock icon", "System Settings › General › Login Items",
           "Pain point: on a crowded menu bar macOS can hide the item; opening the app again from Finder shows the window"],
    flow="""flowchart LR
  item[NSStatusItem menu] --> app[duckypad-studio]
  app --> sw[Auto-switcher E9]
  sw -->|profile name or Paused| item
  app --> login[SMAppService.mainApp]
  app --> dock[NSApplication activation policy]""")
J["E11"] = dict(
    who="Nilesh, with the duckyPad on his desk and the board's DFU and RESET buttons within reach.",
    why="Firmware updates today mean a web page, Homebrew dfu-util and a terminal command. The app should check the file, back up the card, guide DFU mode, flash with progress and confirm the result.",
    steps=["Open the Firmware tab. It shows the running version (3.0.4) and the latest on GitHub, with Re-flash… or Update to X….",
           "Start the flow. The app downloads the file, checks its size and GitHub SHA, then its DfuSe structure, CRC, USB ID, address range and vector table.",
           "The app reads and backs up the card, as before a save.",
           "Unplug the duckyPad, hold DFU, plug in, release. The app waits for the bootloader (0483:DF11); the screen and lights stay off.",
           "Confirm: version, file, size and bootloader are named. Press Flash. Erase and write progress follow; Cancel is gone from here on.",
           "The duckyPad leaves DFU mode, or the app asks for RESET. It reconnects by serial and reports the new version.",
           "After a version change, Recompile and save opens the normal Save review."],
    touch=["Firmware tab and title bar tag", "Flow card with step bar", "Confirm dialog", "Board DFU and RESET buttons", "OLED and lights (off in DFU mode)",
           "Pain point: entering DFU mode is manual on the 2020 model",
           "Pain point: whether the bootloader restarts the firmware by itself is unverified; RESET is the fallback"],
    flow="""flowchart LR
  gh[(GitHub contents API)] -->|curl| cat[dp-dfu catalogue]
  cat --> img[DfuSe parse + image checks]
  file[Local .dfu] --> img
  dev[dp-device] -->|read_card| bk[(Backup store)]
  img --> fl[dp-dfu flash]
  fl --> core[dfu-core state machine] --> tr[nusb transport] --> rom[(STM32 ROM bootloader 0483:DF11)]
  rom -->|restart| pad[(duckyPad 0483:D11C)]
  pad -->|query info: version| post[post-flash check]
  post -->|version changed| save[dp-sync compile_card + Save review]""")
for e in ["E12"]:
    J[e] = dict(who="Nilesh.", why="Later goal; journey detailed when the epic starts.", steps=["To be detailed when the epic starts."],
                touch=["To be detailed."], flow="flowchart LR\n  later[To be detailed]")


def epic_page(e):
    j = J[e["id"]]
    stories = [s for s in data.STORIES if s["epic"] == e["id"]]
    out = [f"# {e['id']} {e['name']}", "", f"**Release:** {e['release']}  ", f"**Branch:** `epic/{e['id']}-{e['slug']}`", "",
           "## User context", "", f"**Who:** {j['who']}", "", f"**Why:** {j['why']}", "",
           "## Steps", ""] + [f"{i+1}. {s}" for i, s in enumerate(j["steps"])] + ["",
           "## Touchpoints", ""] + [f"- {t}" for t in j["touch"]] + ["",
           "## Data flow", "", "```mermaid", j["flow"], "```", "",
           "## Stories", "", "| Story | Title | Status |", "| --- | --- | --- |"]
    out += [f"| {s['id']} | {s['title']} | {s.get('status', 'Draft')} |" for s in stories]
    out += ["", "Issue numbers are added when the issues are created (`planning/publish.sh`)."]
    return "\n".join(out) + "\n"


def main():
    wiki = ROOT / "wiki"
    wiki.mkdir(exist_ok=True)
    epics = {e["id"]: e for e in data.EPICS}
    for e in data.EPICS:
        (wiki / f"{e['page']}.md").write_text(epic_page(e))
    side = ["**[Home](Home)**", "", "**Design**", "", "- [Design Document](Design-Document)", "- [Decisions](Decisions)", "",
            "**Process**", "", "- [Story Template](Story-Template)", "- [Development Plan](Development-Plan)", ""]
    for g, ids in GROUPS:
        side += [f"**{g}**", ""] + [f"- [{i} {epics[i]['name']}]({epics[i]['page']})" for i in ids] + [""]
    (wiki / "_Sidebar.md").write_text("\n".join(side))
    (wiki / "Home.md").write_text(
        "# duckyPad Studio\n\nNative macOS app for the duckyPad (2020): configurator, profile auto-switcher, "
        "firmware updates and troubleshooting.\n\n- [Design Document](Design-Document)\n- [Development Plan](Development-Plan)\n"
        "- [Decisions](Decisions)\n\nEpics are listed in the sidebar, grouped by architecture layer. Each epic page lists its story issues.\n")
    tmpl = (ROOT.parent / "planning" / "story-template-adaptations.md")
    (wiki / "Story-Template.md").write_text(tmpl.read_text() if tmpl.exists() else "See CLAUDE.md.\n")
    print(f"wrote {len(data.EPICS) + 3} wiki pages")


if __name__ == "__main__":
    main()
