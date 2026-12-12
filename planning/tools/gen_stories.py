#!/usr/bin/env python3
"""Generate story issue bodies (User Story Template, Agentic, sections 0-21)
from planning/stories.py. Output: planning/issues/DPS-<nnn>.md.

Sections that do not apply to a single-user desktop app use the adaptations in
CLAUDE.md. Draft stories carry sections 0-3 and outline ACs; the remaining
sections are filled when their epic starts.
"""
import importlib.util
import pathlib

ROOT = pathlib.Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("stories", ROOT / "stories.py")
data = importlib.util.module_from_spec(spec)
spec.loader.exec_module(data)

TODO = "_To be filled when the epic starts (story is Draft)._"


def bullets(items, empty="N/A"):
    return "\n".join(f"- {i}" for i in items) if items else f"- {empty}"


def render(s, epic):
    ready = s.get("status", "Draft") != "Draft"
    sid = s["id"]
    hw = " (`needs-hardware`)" if s.get("hardware") else ""
    out = [f"# {sid}: {s['title']}{hw}", ""]
    out += ["## 0. Story Metadata", "", "| Field | Value |", "| --- | --- |",
            f"| Story ID | {sid} |", f"| Title | {s['title']} |",
            f"| Epic / Initiative | [{epic['id']} {epic['name']}](https://github.com/nilesh/duckypad-studio/wiki/{epic['page']}) |",
            "| Parent PRD | [Design document](https://github.com/nilesh/duckypad-studio/wiki/Design-Document) |",
            f"| Priority | {s.get('priority', 'P1')} |", f"| Size estimate | {s.get('size', 'M')} |",
            f"| Target release | {epic['release']} |", "| Author | Claude (for Nilesh Chaudhari) |",
            "| Reviewers | Nilesh Chaudhari |", "| Compliance controls touched | N/A (personal desktop tool) |",
            f"| Status | {s.get('status', 'Draft')} |", ""]
    out += ["## 1. User Story", "", f"**As a** {s['as']}  ", f"**I want to** {s['want']}  ",
            f"**So that** {s['so']}", ""]
    out += ["## 2. Problem Statement", "", s["problem"], ""]
    out += ["## 3. Scope", "", "### In Scope", "", bullets(s["in"]), "", "### Out of Scope", "",
            bullets(s.get("out", [])), ""]
    if not ready:
        for n, t in [(4, "Context & Codebase Anchors"), (5, "Tech Stack & Constraints"),
                     (6, "Functional Requirements"), (7, "Non-Functional Requirements"),
                     (8, "Data Contracts"), (9, "RBAC / Authorization Matrix"), (10, "UI / UX Spec")]:
            out += [f"## {n}. {t}", "", TODO, ""]
        out += ["## 11. Acceptance Criteria (outline)", "", bullets(s.get("ac_outline", s.get("ac", []))), ""]
        for n, t in [(12, "Test Matrix"), (13, "Error Handling"), (14, "Observability Contract"),
                     (15, "Security & Compliance"), (16, "Dependencies"), (17, "Risks & Assumptions"),
                     (18, "Rollout Plan"), (19, "Agent Briefing"), (20, "Definition of Ready"),
                     (21, "Definition of Done")]:
            out += [f"## {n}. {t}", "", TODO, ""]
        return "\n".join(out)

    out += ["## 4. Context & Codebase Anchors", "", "### Repo / service", "",
            "- **Repo:** nilesh/duckypad-studio", f"- **Workspace path:** {s['path']}",
            "- **Stack:** Rust 1.100.1 stable, Cargo workspace", "",
            f"- **Branch:** `epic/{epic['id']}-{epic['slug']}` (one PR per epic)", "",
            "### Read these first", "", bullets(s.get("read", [])), "",
            "### Expected change surface", "", bullets(s.get("change", [s['path']])), "",
            "### Patterns to follow", "", "- Typed errors (`thiserror`), no `unwrap`/`expect` outside tests.",
            "- Every byte offset or constant cites its upstream source in a comment.", "",
            "### Do NOT touch", "", bullets(s.get("dont", ["Other crates' public APIs without a story."])), "",
            "### Conventions", "", "- `cargo fmt`, `clippy -D warnings`, conventional commits with the story ID.", ""]
    out += ["## 5. Tech Stack & Constraints", "", bullets(s.get("stack", ["No new dependencies beyond those pinned in the workspace."])), ""]
    out += ["## 6. Functional Requirements", "", "\n".join(f"{i+1}. {r}" for i, r in enumerate(s["fr"])), ""]
    out += ["## 7. Non-Functional Requirements", "", bullets(s.get("nfr", ["No panics on malformed input.", "Unit tests run in under 1 s."])), ""]
    out += ["## 8. Data Contracts", "", "### 8.1 API contract (Rust public API / HID layout)", "", s.get("api", "N/A: no public API."), "",
            "### 8.2 Database changes (file formats)", "", s.get("files", "N/A: no file formats."), "",
            "### 8.3 Events", "", s.get("events", "N/A: no channel messages."), "",
            "### 8.4 State machine", "", s.get("state", "N/A: stateless."), ""]
    out += ["## 9. RBAC / Authorization Matrix", "", "N/A: single user. macOS permissions needed: " + s.get("perms", "none") + ".", ""]
    out += ["## 10. UI / UX Spec", "", s.get("ui", "N/A: library or tooling story, no UI."), ""]
    out += ["## 11. Acceptance Criteria (BDD with concrete data)", ""]
    for i, ac in enumerate(s["ac"]):
        out += [f"### AC-{i+1}", "", ac, ""]
    out += ["## 12. Test Matrix", "", "| AC | Test | Type |", "| --- | --- | --- |"]
    out += [f"| {t[0]} | `{t[1]}` | {t[2]} |" for t in s["tests"]] + [""]
    out += ["## 13. Error Handling", "", bullets(s.get("errors", ["Errors are typed and returned, never panics."])), ""]
    out += ["## 14. Observability Contract", "", "### Logs (structured)", "", bullets(s.get("logs", ["`tracing` debug events at public entry points."])), "",
            "### Metrics", "", "N/A: desktop app, `tracing` logs only.", "", "### Traces", "", "N/A: desktop app.", "",
            "### Alerts", "", "N/A: desktop app.", ""]
    out += ["## 15. Security & Compliance", "", "### Threat model (STRIDE summary)", "", bullets(s.get("stride", ["Tampering: malformed device or file input is rejected without panics."])), "",
            "### Data classification", "", "Personal configuration data (scripts may contain typed text). No secrets should be stored in macros.", "",
            "### Audit trail", "", "N/A: single user; device writes are covered by timestamped backups.", "",
            "### Compliance mapping", "", "N/A.", ""]
    out += ["## 16. Dependencies", "", bullets(s.get("deps", [])), ""]
    out += ["## 17. Risks & Assumptions", "", "### Risks", "", bullets(s.get("risks", [])), "", "### Assumptions", "", bullets(s.get("assume", [])), ""]
    out += ["## 18. Rollout Plan", "", f"Ships first in {epic['release']} from `dev`. " + s.get("rollout", "No runtime switch needed (library code). Rollback: revert the PR; device data is protected by backups."), ""]
    out += ["## 19. Agent Briefing", "", "- **Primary goal:** implement sections 6, 8 and 11 only.",
            "- **Work plan:** write the tests in section 12 first, then the code; run the CLAUDE.md checks.",
            "- **Do not:** invent offsets or limits, add unpinned crates, or write to the real device without a backup.",
            "- **If blocked:** comment on this issue with the open questions.", "",
            "### PR description template", "", "See `.github/pull_request_template.md`.", ""]
    out += ["## 20. Definition of Ready", "", "- [x] All sections filled or N/A with reason", "- [x] Contracts in section 8 final",
            "- [x] ACs use concrete data", "- [x] Test matrix covers every AC", "- [x] Size M or smaller", ""]
    out += ["## 21. Definition of Done", "", "- [ ] All ACs met, tests in section 12 passing",
            "- [ ] `cargo fmt`, `clippy -D warnings`, `cargo test --all` clean",
            "- [ ] Verified on Nilesh's Mac with the beta build" + (" and a hardware run" if s.get("hardware") else ""),
            "- [ ] Docs and `DECISIONS.md` updated where relevant", "- [ ] PR merged into `dev`", ""]
    return "\n".join(out)


def merge_ready(stories):
    """Apply planning/ready_details.py: Draft stories filled to Ready."""
    spec2 = importlib.util.spec_from_file_location("ready_details", ROOT / "ready_details.py")
    rd = importlib.util.module_from_spec(spec2)
    spec2.loader.exec_module(rd)
    for s in stories:
        extra = rd.READY.get(s["id"])
        if extra:
            s.update(extra)
            s["status"] = "Ready"
            s.setdefault("ac", s.get("ac_outline", []))


def main():
    merge_ready(data.STORIES)
    out_dir = ROOT / "issues"
    out_dir.mkdir(exist_ok=True)
    epics = {e["id"]: e for e in data.EPICS}
    n = 0
    for s in data.STORIES:
        (out_dir / f"{s['id']}.md").write_text(render(s, epics[s["epic"]]) + "\n")
        n += 1
    print(f"wrote {n} stories")


if __name__ == "__main__":
    main()
