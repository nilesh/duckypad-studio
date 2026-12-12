#!/usr/bin/env python3
"""DPS-049: run the vendored reference compiler over a corpus and record the
expected output for the Rust differential tests.

Usage:
  gen_compiler_fixtures.py                      # vendored corpus -> crates/dp-script/tests/fixtures/reference.json
  gen_compiler_fixtures.py --card DIR --out F   # a card dump (e.g. Nilesh's), kept out of git
  gen_compiler_fixtures.py --cases F.json --out F2   # extra generated cases: [{"name", "source", "mode", ...}]
"""
import contextlib
import io
import json
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
REF = ROOT / "vendor/upstream/DuckStack/ds_compiler"
sys.path.insert(0, str(REF))
import dsvm_common  # noqa: E402
import dsvm_make_bytecode  # noqa: E402


import dsvm_preprocessor  # noqa: E402

STDLIB = (ROOT / "vendor/upstream/DPDS-Standard-Library/releases/duckypad_stdlib_latest.txt").read_text(encoding="utf-8").splitlines()


def imports_for(user_header):
    """What duckypad_config.py passes: {USE_UH: header lines, USE_STDLIB: stdlib lines}."""
    uh = [l.rstrip("\r\n") for l in user_header.splitlines(keepends=True)] if user_header else []
    return dsvm_preprocessor.preprocess_import_str_dict({"USE_UH": uh, "USE_STDLIB": STDLIB})


def compile_lines(lines, imports=None):
    objs = [dsvm_common.ds_line(l, i + 1) for i, l in enumerate(lines)]
    # Exceptions report global_context_dict['latest_orig_ds_lnum_sf1'], which
    # survives from the previous compile. Reset it so those cases record 0.
    dsvm_make_bytecode.global_context_dict = {}
    with contextlib.redirect_stdout(io.StringIO()):
        r = dsvm_make_bytecode.make_dsb_no_exception(objs, import_name_to_line_obj_dict=imports)
    if r.is_success:
        return {"ok": r.bin_array.hex()}
    return {"error_line": r.error_line_number_starting_from_1 or 0, "error": r.error_comment}


def file_case(name, text):
    lines = [l.rstrip("\r\n") for l in text.splitlines(keepends=True)]
    return {"name": name, "mode": "file", "source": text, **compile_lines(lines)}


def key_case(name, text, ab, dr, imports=False, user_header=None):
    lines = []
    if ab:
        lines.append("$_ALLOW_ABORT = 1")
    if dr:
        lines.append("$_DONT_REPEAT = 1")
    lines += text.lstrip(" \t").split("\n")
    imp = None
    if imports:
        with contextlib.redirect_stdout(io.StringIO()):
            imp = imports_for(user_header)
    case = {"name": name, "mode": "key", "allow_abort": ab, "dont_repeat": dr, "source": text, **compile_lines(lines, imp)}
    if imports:
        case["imports"] = True
        case["user_header"] = user_header
    return case


def card_cases(root, rel_base):
    cases = []
    for cfg in sorted(root.glob("profile_*/config.txt")):
        prof = cfg.parent
        flags = {"ab": set(), "dr": set()}
        for line in cfg.read_text(encoding="utf8").splitlines():
            parts = line.split()
            if len(parts) == 2 and parts[0] in flags:
                flags[parts[0]].add(parts[1])
        for key in sorted(prof.glob("key*.txt")):
            num = key.stem.replace("key", "").replace("-release", "")
            text = key.read_text(encoding="utf8")
            if key.stem.endswith("-release") and len(text.lstrip(" \t")) == 0:
                continue
            name = f"{rel_base}/{prof.name}/{key.name}"
            cases.append(key_case(name, text, num in flags["ab"], num in flags["dr"]))
    return cases


def main():
    args = sys.argv[1:]
    out = ROOT / "crates/dp-script/tests/fixtures/reference.json"
    cases = []
    if "--out" in args:
        out = pathlib.Path(args[args.index("--out") + 1])
    if "--card" in args:
        d = pathlib.Path(args[args.index("--card") + 1])
        cases += card_cases(d, d.name)
    elif "--cases" in args:
        for c in json.loads(pathlib.Path(args[args.index("--cases") + 1]).read_text()):
            if c.get("mode") == "key":
                cases.append(key_case(c["name"], c["source"], c.get("allow_abort", False), c.get("dont_repeat", False),
                                      c.get("imports", False), c.get("user_header")))
            else:
                cases.append(file_case(c["name"], c["source"]))
    else:
        for f in sorted((REF / "sample_scripts").glob("*.txt")):
            cases.append(file_case(f"sample_scripts/{f.name}", f.read_text(encoding="utf8")))
        cases += card_cases(ROOT / "vendor/upstream/duckyPad/sample_profiles", "sample_profiles")
    out.write_text(json.dumps(cases, indent=1, ensure_ascii=False))
    ok = sum(1 for c in cases if "ok" in c)
    print(f"{len(cases)} cases ({ok} compile, {len(cases) - ok} expected errors) -> {out}")


if __name__ == "__main__":
    main()
