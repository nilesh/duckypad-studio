#!/usr/bin/env python3
"""DPS-049: generated and hand-written compiler cases that target the
reference compiler's quirks. Output is a --cases file for
gen_compiler_fixtures.py."""
import json
import random
import sys

rng = random.Random(20261212)
VARS = ["$a", "$b", "$c", "$_GV0", "$_TIME_MS"]
BIN = ["+", "-", "*", "/", "%", "**", "<<", ">>", "|", "^", "&", "==", "!=", "<", "<=", ">", ">=", "&&", "||", "//"]
CONSTS = ["0", "1", "2", "3", "7", "-1", "255", "256", "65535", "65536", "0x7fffffff", "0xffffffff", "0x1ffffffff", "100", "-128", "-129", "40", "0b101", "1_000"]


def expr(depth):
    r = rng.random()
    if depth <= 0 or r < 0.25:
        return rng.choice(CONSTS + VARS)
    if r < 0.35:
        return rng.choice(["!", "~", "-"]) + expr(depth - 1)
    if r < 0.45:
        return "(" + expr(depth - 1) + ")"
    op = rng.choice(BIN)
    sep = rng.choice([" ", ""])
    if op in ("**", "<<"):
        # Python computes huge powers and shifts in full; keep them small
        # (the port rejects results above 2^20 bits, see E4-port-notes.md).
        return expr(depth - 1) + sep + op + sep + rng.choice(["0", "1", "2", "3", "7", "31", "-1", "$a"])
    return expr(depth - 1) + sep + op + sep + expr(depth - 1)


cases = []
for i in range(1000):
    e = expr(rng.randint(1, 4))
    kind = i % 3
    head = "VAR a = 5\nVAR b = -3\nVAR c = 0\n"
    if kind == 0:
        src = head + f"VAR r = {e}\n"
    elif kind == 1:
        src = head + f"IF {e} THEN\n  STRING yes\nELSE\n  STRING no\nEND_IF\n"
    else:
        src = head + f"WHILE {e}\n  $c = $c + 1\n  BREAK\nEND_WHILE\n"
    cases.append({"name": f"expr/{i:04d}", "mode": "file", "source": src})

HAND = {
"nested_break": """VAR i = 0
VAR j = 0
WHILE $i < 3
  WHILE $j < 3
    $j = $j + 1
  END_WHILE
  BREAK
END_WHILE
""",
"if_chain": """VAR k = 2
IF $k == 1
  STRING one
ELSE IF $k == 2
  STRING two
ELSE IF $k == 3
ELSE
  STRING other
END_IF
IF $k
END_IF
IF $k == 5
  STRING five
END_IF
""",
"functions": """VAR g = 1
FUN add(x, y)
  VAR t = 0
  $t = $x + $y
  RETURN $t
END_FUN
FUN unused()
  STRING never
END_FUN
FUN noret(z)
  STRING $z
END_FUN
$g = add(1, 2)
noret(5)
add(3, 4)
""",
"recursion": """FUN fact(n)
  IF $n <= 1
    RETURN 1
  END_IF
  RETURN $n * fact($n - 1)
END_FUN
VAR r = fact(5)
STRING $r
""",
"string_vars": """VAR count = 42
VAR countdown = 7
STRING count=$count, cd=$countdown, hex=$count%04x, $_GV0 %d $nope $
STRINGLN end $count%5d done
OLED_PRINT t=$_TIME_S
OLED_CPRINT centered $count
""",
"string_local_vars": """FUN show(arg)
  VAR loc = 3
  STRING $arg and $loc and $argx
END_FUN
show(9)
""",
"loops": """LOOP0:
STRING zero
LOOP1:
STRING one
LOOP2:
STRING two
""",
"repeat": """STRING hi
REPEAT 3
CTRL c
REPEAT 2
VAR x = 0
$x = $x + 1
REPEAT 2
""",
"defines": """DEFINE NAME Nilesh
DEFINE GREETING Hello NAME
DEFINE NUM 10
STRING GREETING TRUE FALSE
VAR v = NUM + TRUE
IF v == FALSE
  STRING NUM
END_IF
""",
"recursive_define": """DEFINE A B
DEFINE B A
STRING A
""",
"combos": """CTRL ALT DELETE
GUI SPACE
SHIFT a
KEYDOWN SHIFT
KEYUP SHIFT
KEYDOWN a
KEYUP a
ENTER
""",
"bad_combo": "CTRL ALT foo\n",
"blocks": """REM_BLOCK
  anything $here
END_REM
STRING_BLOCK
  line one
line two
END_STRING
STRINGLN_BLOCK
  a
b
END_STRINGLN
// comment
REM old comment
STRING after // not a comment
""",
"long_string": "STRING " + "abcdefghij" * 30 + "\nSTRINGLN " + "x" * 600 + "\n",
"device_cmds": """GOTO_PROFILE Code
PREV_PROFILE
NEXT_PROFILE
OLED_CURSOR 10 20
OLED_CLEAR
OLED_UPDATE
OLED_RESTORE
OLED_LINE 0 0 127 63
OLED_RECT 0 0 10 10 1
OLED_CIRCLE 64 32 10 1
SWC_SET 1 255 0 0
SWC_FILL 0 0 255
SWC_RESET 1
SWCOLOR 255 255 255
BCLR
DP_SLEEP
""",
"timing": """DEFAULTDELAY 50
DEFAULTCHARDELAY 10
CHARJITTER 5
DELAY 100
VAR d = 20
DELAY $d+1
DELAY $d
""",
"bad_delay_spaces": "VAR d = 1\nDELAY $d + 1\n",
"mouse": """MOUSE_MOVE 10 -10
MOUSE_SCROLL 0 -1
MOUSE_WHEEL 3
LMOUSE
RMOUSE
""",
"augassign": """VAR a = 1
$a += 2
$a -= 1
$a *= 3
$a <<= 1
$a |= 0x10
""",
"floordiv_var": "VAR a = 7\nVAR b = $a // 2\n",
"chained_compare": "VAR a = 1\nVAR b = 2\nIF $a < $b < 3\nSTRING x\nEND_IF\n",
"unicode_string": "STRING héllo 🦆 ünïcode\n",
"hash_comment_expr": "VAR a = 1 # python comment\nVAR b = $a\n",
"multiline_parens": "VAR a = (1 +\n2)\nSTRING $a\n",
"semicolons": "VAR a = 0\n$a = 1; $a = 2\n",
"readkey_char": "VAR k = 0\n$k = _READKEY\nIF $k == 'a'\nSTRING a pressed\nEND_IF\n",
"random": "STRING RANDOM_NUMBER\nVAR r = RANDINT(1, 6)\nVAR u = RANDUINT(0, 10)\nRANDOM_LETTER\n",
"memory": "VAR p = PEEK8(0xF000)\nPOKE8(0xF000, 5)\nVAR q = ULT(1, 2) + UDIV(10, 3) + LSR(8, 1)\n",
"continue": "VAR i = 0\nWHILE $i < 10\n$i = $i + 1\nIF $i % 2\nCONTINUE\nEND_IF\nSTRING $i\nEND_WHILE\n",
"empty_func": "FUN f()\nEND_FUN\nf()\n",
"func_wrong_args": "FUN f(a)\nRETURN $a\nEND_FUN\nf(1, 2)\n",
"unknown_symbol": "STRING ok\n$zz = 1\n",
"unknown_func": "foo()\n",
"global_in_func": "VAR g = 0\nFUN set()\n$g = 5\nEND_FUN\nset()\n",
"arg_and_local": "FUN f(a)\nVAR a = 1\nEND_FUN\nf(1)\n",
"mod_zero": "VAR a = 5 % 0\n",
"div_zero": "VAR a = 5 / 0\n",
"neg_shift": "VAR a = 1 << -1\n",
"big_const": "VAR a = 0x123456789\nVAR b = 2 ** 40\nVAR c = -1\nVAR d = 99999999999999999999\n",
"float_const": "VAR a = 1.5\n",
"none_const": "VAR a = None\n",
"string_const_expr": "VAR a = 'ab'\n",
"else_extra": "VAR a = 1\nIF $a\nELSE junk\nEND_IF\n",
"orphans": "END_WHILE\n",
"missing_end_fun": "FUN f()\nSTRING x\n",
"missing_profile_name": "GOTO_PROFILE\n",
"halt": "STRING a\nHALT\nSTRING b\n",
"kp_media": "KP_1\nMK_VOLUP\nMK_PP\nF13\n",
"inject_mod": "INJECT_MOD SHIFT\n",
"var_dup": "VAR a = 1\nVAR a = 2\n",
"reserved_redeclare": "VAR _TIME_MS = 1\n",
"empty_var": "VAR a =\n",
"put_hid": "PUTS 5\nHIDTX 0xF000\n",
"while_pass_labels": "VAR a = 0\nWHILE $a\nEND_WHILE\nWHILE $a\nEND_WHILE\nIF $a\nEND_IF\nIF 1\nSTRING x\nEND_IF\n",
"return_no_value": "FUN f()\nRETURN\nEND_FUN\nf()\n",
"not_ops": "VAR a = 1\nIF !$a == 0\nSTRING x\nEND_IF\nIF $a != 0 && !($a > 5)\nSTRING y\nEND_IF\n",
"bool_fold": "VAR a = 1 && 0\nVAR b = 0 || 2\nVAR c = TRUE && FALSE\n",
"key_prologue_marker": "STRING k\n",
"tab_indent": "VAR a = 1\nIF $a\n\tSTRING tabbed\n\tEND_IF\n",
"trailing_spaces": "STRING keep trailing   \nDELAY 10   \n",
"crlf_like": "STRING a\r\nDELAY 1\r\n",
}

for name, src in HAND.items():
    cases.append({"name": f"hand/{name}", "mode": "file", "source": src})
    cases.append({"name": f"hand-key/{name}", "mode": "key", "source": src, "allow_abort": True, "dont_repeat": name.startswith("s")})

IMPORTS = [
    ("stdlib_max", "USE_STDLIB\nVAR m = MAX(3, 5)\nSTRING $m\n", None),
    ("stdlib_twice", "USE_STDLIB\nUSE_STDLIB\nWAITKEY(1)\nWAIT_NOKEY()\n", None),
    ("stdlib_unused", "USE_STDLIB\nSTRING hi\n", None),
    ("uh_func", "USE_UH\nhello()\n", "FUN hello()\nSTRING hi\nEND_FUN\n"),
    ("uh_missing", "USE_UH\nSTRING x\n", None),
    ("uh_define", "USE_UH\nSTRING WHO says hi\n", "DEFINE WHO Nilesh\nVAR shared = 3\n"),
    ("both", "USE_STDLIB\nUSE_UH\nVAR z = ABS(0 - 4)\nshout()\nMEMSET(0xF400, 0, 4)\n", "DEFINE WHO Nilesh\nFUN shout()\nSTRING WHO\nEND_FUN\n"),
    ("uh_crlf", "USE_UH\nhello()\n", "FUN hello()\r\nSTRING crlf\r\nEND_FUN\r\n"),
]
for name, src, uh in IMPORTS:
    cases.append({"name": f"imports/{name}", "mode": "key", "source": src, "imports": True, "user_header": uh})

json.dump(cases, open(sys.argv[1], "w"), indent=1, ensure_ascii=False)
print(len(cases), "cases")
