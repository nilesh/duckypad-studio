# E4 port notes: DuckStack reference compiler to Rust

Reference: `vendor/upstream/DuckStack/ds_compiler` at `ddcad20` (DSVM 2). Run it with
`python3 vendor/upstream/DuckStack/ds_compiler/dsvm_make_bytecode.py in.txt out.dsb`
(not with `-I`: it imports its sibling modules).

Goal: byte-identical output, and failure wherever the reference fails (messages may differ;
line numbers should match).

## Pipeline

1. Configurator prologue (`shared.py make_final_script`): `$_ALLOW_ABORT = 1`, `$_DONT_REPEAT = 1`
   prepended for `ab`/`dr` keys. Script text is `.lstrip(" \t").split('\n')` (keeps `\r`).
2. `dsvm_preprocessor.run_all`: single_pass (checks, indent levels, DEFINE replacement), block
   expansion (STRING_BLOCK, STRINGLN_BLOCK, REM_BLOCK), STRING split at 256 chars, comment
   removal, `replace_operators`, PREV/NEXT_PROFILE to SKIP_PROFILE, second pass (REPEAT, LOOP),
   combo expansion (KEYDOWN.../KEYUP... reversed), final single_pass for indent levels.
3. `dsvm_ds2py.run_all`: rewrite lines to Python text; prefix `_DSVM_DUMMY = ` to lines that
   parse alone as an expression statement; insert `pass` into empty blocks.
4. Join with 4-space indents, `ast.parse`, `optimize_ast` (dead functions, constant folding).
5. `symtable` of the UNOPTIMISED source gives function parameters (all functions, even removed).
6. Post-order walk emits instructions; `replace_dummy_with_drop`; `optimize_pass`; append HALT.
7. `compile_to_bin`: layout root then functions (insertion order), labels, strings, encode.

## Quirks that change bytes (all must be reproduced)

- Python object identity: REPEAT appends the same line object again; ds2py mutates objects in
  place for unchanged lines and deep-copies transformed ones. Model lines as an arena with
  listings of indices.
- DEFINE replacement: keys sorted by length, longest first, ties by dict insertion order;
  replace only the first key that matches, loop until stable (max(512, 2*len) iterations,
  else "Recursive DEFINE"). TRUE/FALSE are popped for lines starting `STRING `/`STRINGLN ` and
  re-added (at the end of the order) otherwise. Matching is `\b` + key + `\b`, where `\b`
  depends on the key's own first and last characters (`FUNCTION ` has a trailing space).
- `replace_operators`: skip lines starting with DEFINE; protect `!=`; remove `$`; `||`→` or `,
  `&&`→` and `, `!`→` not `.
- ds2py builtin args: `DELAY a + 1` becomes `DELAY(a, +, 1)`, a syntax error. Keep the text.
- Line numbers: ast lineno is the line in the joined source (after `pass` insertion); the map
  back to the ds line finds the FIRST listing entry whose py_lnum equals it. Pass lines copy
  their parent's py_lnum, so labels after a pass use a shifted line. Missing maps print `None`.
- Labels `If_skip@N`, `If_end@N`, `While_start@N`, `While_end@N`, `func_<name>`; duplicates:
  the LAST instruction with that label wins. Label lookup is tried before variable resolution.
- Mutable walk state: `caller_func_name`, `if_destination_label`, `while_start_label`,
  `while_end_label` are global; a BREAK after a nested WHILE jumps to the inner loop's end.
- Calls: reserved funcs emit opcode then PUSH0 unless they return a value; user funcs emit
  CALL. Arg count checked against reserved table or symtable params.
- Constants: str in STRING-like call → PUSHSTR; str in KEYDOWN/KEYUP → PUSHC16 of
  `((type % 0xff) << 8) | (code % 0xff)`; int (incl. bool) → PUSHC8/16/32 of `value & 0xFFFFFFFF`;
  1-char str with ord <= 0xFF → push ord; else error.
- Unary minus is never folded: `-5` = PUSHC8 5, USUB.
- Folding uses Python big ints: + - * ** << >> | ^ & fold; `/` and `//` fold as `int(a / b)`
  (float true division); `%` folds as `int(math.fmod(a, b))`. ZeroDivisionError/OverflowError
  stop folding; `fmod(x, 0)` and negative shift counts raise and FAIL the compile. Negative
  exponent gives a float, truncated by `int()`. Compares fold to 0/1. BoolOp folds only if all
  values are constants (truthiness, so strings count).
- FloorDiv, MatMult, UAdd, In, Is... are not in the opcode lookup: error unless folded away.
- Strings: `$name` followed by the longest prefix that resolves (reserved, then the function's
  args/locals, then visited globals) becomes `0x1F`/`0x1E` + 2-byte addr + printf spec + marker.
  UTF-8. Zero terminated. Deduplicated by final bytes, in first-use order after the code.
- Globals: sorted names of visited GLOBAL vars, 4 bytes each from 0xF000 (max 256).
  Locals: sorted per function, `-(i+1)*4`; args: `(i+1)*4` in parameter order.
- optimize_pass (one pass): PUSH0+DROP removed; POPx a + PUSHx a → DUP, POPx a; PUSHC 0/1 →
  PUSH0/PUSH1; ALLOC removed when the function has no locals.
- `MAX_BIN_SIZE` 60,911 check (reference). The 2020 limit (57,344) is checked separately (DEC-002).

## Reference bugs we match

- `%` folding calls `math.fmod` without importing math: every constant % constant fails (DEC-008).
- Exception errors report a stale line from the previous compile; fixtures reset it to 0.

## Known divergences we accept (document in DECISIONS)

- Integer `/` folding with operands above 2^53 uses exact truncation, not float rounding.
- Exponents so large that Python would take minutes are rejected.
