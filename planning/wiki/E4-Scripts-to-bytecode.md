# E4 Scripts to bytecode

**Release:** 0.2.0-beta.1  
**Branch:** `epic/E4-dp-script`

## User context

**Who:** Nilesh, writing duckyScript in the app.

**Why:** The firmware runs bytecode compiled on the Mac; it must match the official compiler byte for byte.

## Steps

1. Type a script; errors appear with line numbers.
2. Save; each changed key is compiled.
3. Bytecode is checked against the 2020 size and variable limits.

## Touchpoints

- Diagnostics in the editor
- Size counter
- Lints for fast typing and secrets

## Data flow

```mermaid
flowchart LR
  src[key.txt] --> pre[Preprocessor] --> rw[Line rewriter] --> parse[Parser, Python precedence]
  parse --> scope[Scoping] --> opt[Optimiser] --> gen[Codegen] --> dsb[key.dsb]
  ref[(Reference Python compiler)] -.differential tests.-> dsb
```

## Stories

| Story | Title | Status |
| --- | --- | --- |
| DPS-040 | Generate the opcode table from dsvm_common.py and check it in CI | Draft |
| DPS-041 | Preprocessor | Draft |
| DPS-042 | Line rewriter and statement parser | Draft |
| DPS-043 | Expression parser with Python precedence | Draft |
| DPS-044 | Scoping: globals, locals, reserved variables | Draft |
| DPS-045 | Optimiser: constant folding and dead-function removal | Draft |
| DPS-046 | Code generator | Draft |
| DPS-047 | Diagnostics with line and column | Draft |
| DPS-048 | Bundle a pinned standard library | Draft |
| DPS-049 | Differential test harness with generated expressions | Draft |
| DPS-050 | Lints: typing too fast, secrets in STRING lines | Draft |

Issue numbers are added when the issues are created (`planning/publish.sh`).
