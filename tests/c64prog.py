"""A made-up C64 game behind a made-up crack intro, built for the tests as a .prg.

Real cracked games can't be shared, and no freely licensed C64 game opens on a
crack intro, so the tests build one of their own (2026-12-16), as
tests/diskimages.py builds DOS disks. Everything in it is written here:

- the intro: "THE TESTERS PROUDLY PRESENTS", "CRACKED BY NOBODY", "GREETINGS TO
  ALL TESTERS" and PRESS SPACE on black, a scroller on its last rows, and raster
  bars rolling through the border; Space leaves it;
- the title (left out with `title=False`, as crackers sometimes cut a game's own
  title): a big HOP in coloured blocks, BLOCK above it, PRESS FIRE TO PLAY;
  fire on port 2 leaves it;
- play: a ball the joystick moves left and right under blocks falling down the
  screen, and a score that counts up by itself.

`prg()` gives the file's bytes: a BASIC line, 10 SYS2061, then the program, which
a small two-pass 6502 assembler (`assemble`) puts together from the text below.
"""

from __future__ import annotations

import re

LOAD = 0x0801
CODE = 0x080D   # 2061, after the BASIC line

# (mnemonic, mode) -> opcode, for the modes the program uses.
OPCODES = {
    ("ADC", "imm"): 0x69, ("ADC", "abs"): 0x6D, ("AND", "imm"): 0x29, ("ASL", "acc"): 0x0A, ("BCC", "rel"): 0x90,
    ("BCS", "rel"): 0xB0, ("BEQ", "rel"): 0xF0, ("BMI", "rel"): 0x30, ("BNE", "rel"): 0xD0,
    ("BPL", "rel"): 0x10, ("CLC", "imp"): 0x18, ("CMP", "imm"): 0xC9, ("CMP", "abs"): 0xCD,
    ("CPX", "imm"): 0xE0, ("CPY", "imm"): 0xC0, ("DEC", "abs"): 0xCE, ("DEC", "absx"): 0xDE,
    ("DEX", "imp"): 0xCA, ("DEY", "imp"): 0x88, ("INC", "abs"): 0xEE, ("INC", "absx"): 0xFE,
    ("INX", "imp"): 0xE8, ("INY", "imp"): 0xC8, ("JMP", "abs"): 0x4C, ("JSR", "abs"): 0x20,
    ("LDA", "imm"): 0xA9, ("LDA", "abs"): 0xAD, ("LDA", "absx"): 0xBD, ("LDA", "absy"): 0xB9,
    ("LDA", "indy"): 0xB1, ("LDX", "imm"): 0xA2, ("LDX", "abs"): 0xAE, ("LDY", "imm"): 0xA0,
    ("LDY", "abs"): 0xAC, ("LDY", "absx"): 0xBC, ("LSR", "acc"): 0x4A, ("ORA", "imm"): 0x09,
    ("PLA", "imp"): 0x68, ("RTS", "imp"): 0x60, ("SEC", "imp"): 0x38, ("SEI", "imp"): 0x78,
    ("STA", "zp"): 0x85, ("STA", "abs"): 0x8D, ("STA", "absx"): 0x9D, ("STA", "absy"): 0x99,
    ("STA", "indy"): 0x91, ("STX", "abs"): 0x8E, ("STY", "abs"): 0x8C, ("TAX", "imp"): 0xAA,
    ("TAY", "imp"): 0xA8, ("TXA", "imp"): 0x8A, ("TXS", "imp"): 0x9A, ("TYA", "imp"): 0x98,
}
SIZES = {"imp": 1, "acc": 1, "imm": 2, "zp": 2, "indy": 2, "rel": 2, "abs": 3, "absx": 3, "absy": 3}


def assemble(source: str, origin: int, data: dict[str, bytes]) -> bytes:
    """The program's bytes at `origin`, `data` (label -> bytes) placed after the code.
    One instruction or `label:` a line; `;` starts a comment. Operands: #value, value,
    value,X, value,Y, (zp),Y and a label for a branch; a value is $hex, a number, a
    label, label+n, or <label and >label for its low and high byte."""
    lines = []
    for raw in source.splitlines():
        line = raw.split(";")[0].strip()
        if not line:
            continue
        m = re.fullmatch(r"(\w+):", line)
        if m:
            lines.append(("label", m.group(1)))
            continue
        op, _, arg = line.partition(" ")
        op, arg = op.upper(), arg.replace(" ", "")
        if not arg:
            mode = "imp" if (op, "imp") in OPCODES else "acc"
        elif arg.startswith("#"):
            mode, arg = "imm", arg[1:]
        elif (op, "rel") in OPCODES:
            mode = "rel"
        elif m := re.fullmatch(r"\((.+)\),Y", arg, re.I):
            mode, arg = "indy", m.group(1)
        elif arg.upper().endswith(",X"):
            mode, arg = "absx", arg[:-2]
        elif arg.upper().endswith(",Y"):
            mode, arg = "absy", arg[:-2]
        else:
            mode = "zp" if re.fullmatch(r"\$[0-9A-Fa-f]{2}", arg) and (op, "zp") in OPCODES else "abs"
        if (op, mode) not in OPCODES:
            raise ValueError(f"no {op} {mode}: {raw!r}")
        lines.append((op, mode, arg))

    def value(arg: str, labels: dict[str, int]) -> int:
        part = arg[1:] if arg[:1] in "<>" else arg
        base, _, plus = part.partition("+")
        n = int(base[1:], 16) if base.startswith("$") else int(base) if base.isdigit() else labels[base]
        n += int(plus) if plus else 0
        return n & 0xFF if arg[:1] == "<" else n >> 8 if arg[:1] == ">" else n

    labels: dict[str, int] = {}
    at = origin
    for line in lines:
        if line[0] == "label":
            labels[line[1]] = at
        else:
            at += SIZES[line[1]]
    for name, blob in data.items():
        labels[name] = at
        at += len(blob)
    out = bytearray()
    for line in lines:
        if line[0] == "label":
            continue
        op, mode, arg = line
        out.append(OPCODES[(op, mode)])
        if mode in ("imp", "acc"):
            continue
        n = value(arg, labels)
        if mode == "rel":
            off = n - (origin + len(out) + 1)
            if not -128 <= off <= 127:
                raise ValueError(f"branch too far: {op} {arg}")
            out.append(off & 0xFF)
        elif SIZES[mode] == 2:
            out.append(n & 0xFF)
        else:
            out += bytes([n & 0xFF, n >> 8])
    for blob in data.values():
        out += blob
    return bytes(out)


def codes(text: str) -> bytes:
    """Text as the C64's screen codes (upper case set): A-Z are 1-26, the rest as ASCII."""
    return bytes(ord(c) - 64 if "A" <= c <= "Z" else ord(c) for c in text.upper())


BLOCK = 160   # a reversed space: a solid 8 by 8 cell in its colour
BLACK, WHITE, RED, CYAN, PURPLE, GREEN, BLUE, YELLOW = 0, 1, 2, 3, 4, 5, 6, 7
ORANGE, BROWN, PINK, DGREY, GREY, LGREEN, LBLUE, LGREY = 8, 9, 10, 11, 12, 13, 14, 15


def screen(rows: dict[int, tuple[str, int]], blocks=()) -> tuple[bytes, bytes]:
    """A screen and its colours, 1024 bytes each (the copy runs whole pages): lines of
    text centred on their rows ({row: (text, colour)}) and solid blocks ((row, col, colour))."""
    chars, colours = bytearray(b" " * 1024), bytearray([WHITE] * 1024)
    for row, (text, colour) in rows.items():
        col = (40 - len(text)) // 2
        chars[row * 40 + col:row * 40 + col + len(text)] = codes(text)
        colours[row * 40 + col:row * 40 + col + len(text)] = bytes([colour]) * len(text)
    for row, col, colour in blocks:
        chars[row * 40 + col], colours[row * 40 + col] = BLOCK, colour
    return bytes(chars), bytes(colours)


# HOP in 5 by 5 blocks, a letter's columns from the left
LETTERS = {"H": ["X...X", "X...X", "XXXXX", "X...X", "X...X"],
           "O": [".XXX.", "X...X", "X...X", "X...X", ".XXX."],
           "P": ["XXXX.", "X...X", "XXXX.", "X....", "X...."]}
SCROLL = ("    HELLO TO EVERYONE WHO STILL READS SCROLLERS... THIS INTRO IS MADE UP FOR "
          "PICTURE DISC'S TESTS... PRESS SPACE FOR THE GAME...    ")
BARS = (BLUE, LBLUE, CYAN, WHITE, CYAN, LBLUE, BLUE, BLACK, RED, ORANGE, YELLOW, WHITE, YELLOW,
        ORANGE, RED, BLACK)
FALLING = ((3, 2), (9, 7), (15, 12), (24, 4), (30, 9), (36, 14))   # (column, first row)


def copier(name: str) -> str:
    """Code that copies screen `name` and its colours onto the C64's screen."""
    pages = "\n".join(f"LDA {name}_chars+{p * 256},X\nSTA ${0x04 + p:02X}00,X\n"
                      f"LDA {name}_colours+{p * 256},X\nSTA ${0xD8 + p:02X}00,X" for p in range(4))
    return f"LDX #0\n{name}_copy:\n{pages}\nINX\nBNE {name}_copy"


def prg(title: bool = True) -> bytes:
    """The game as a .prg: the crack intro, its title (unless `title` is False), its play."""
    intro = screen({2: ("THE TESTERS", CYAN), 4: ("PROUDLY PRESENTS", WHITE), 7: ("BLOCK HOP", YELLOW),
                    10: ("CRACKED BY NOBODY IN 2026", LGREEN), 13: ("GREETINGS TO ALL TESTERS", LBLUE),
                    17: ("PRESS SPACE", WHITE)})
    logo = []
    for n, letter in enumerate("HOP"):
        for r, line in enumerate(LETTERS[letter]):
            logo += [(8 + r, 11 + n * 6 + c, (RED, YELLOW, GREEN)[n]) for c, x in enumerate(line) if x == "X"]
    titled = screen({4: ("BLOCK", WHITE), 17: ("PRESS FIRE TO PLAY", LGREY), 21: ("(C) 2026 NOBODY", DGREY)},
                    logo)
    ground = [(21, c, BROWN) for c in range(40)]
    play = screen({0: ("SCORE 0000", WHITE)}, ground)
    rows = [0x0400 + 40 * r for r in range(25)]
    data = {
        "intro_chars": intro[0], "intro_colours": intro[1],
        "title_chars": titled[0], "title_colours": titled[1],
        "play_chars": play[0], "play_colours": play[1],
        "scroll": codes(SCROLL) + b"\xff", "bars": bytes(BARS),
        "row_lo": bytes(a & 0xFF for a in rows), "row_hi": bytes(a >> 8 for a in rows),
        "fall_col": bytes(c for c, _ in FALLING), "fall_row": bytes(r for _, r in FALLING),
    }
    source = f"""
        SEI
        LDA #0
        STA $D020
        STA $D021
        STA phase
        STA tick
        STA spos
        {copier("intro")}
    intro_loop:                ; raster bars in the border, a line of colour every 8 lines
        LDA $D012
        CMP #$FB
        BEQ intro_frame
        LSR
        LSR
        LSR
        CLC
        ADC phase
        AND #$0F
        TAX
        LDA bars,X
        STA $D020
        JMP intro_loop
    intro_frame:               ; once a frame, at line 251: roll the bars, scroll, look at Space
        LDA #0
        STA $D020
        INC phase
        INC tick
        LDA tick
        AND #1
        BNE intro_key
        LDX #0
    scroll_row:
        LDA $0799,X            ; row 23, one column on
        STA $0798,X
        INX
        CPX #39
        BNE scroll_row
        LDY spos
        LDA scroll,Y
        CMP #$FF
        BNE scroll_put
        LDY #0
        STY spos
        LDA scroll
    scroll_put:
        STA $07BF
        LDA #{WHITE}
        STA $DBBF
        INC spos
    intro_key:
        LDA #$7F               ; the keyboard's row with Space
        STA $DC00
        LDA $DC01
        AND #$10
        BEQ intro_done
    intro_wait:
        LDA $D012
        CMP #$FB
        BEQ intro_wait
        JMP intro_loop
    intro_done:
        LDA #$FF
        STA $DC00
        LDX #$FF
        TXS
        {"JMP title" if title else "JMP play"}
    title:
        LDA #{BLUE}
        STA $D020
        LDA #0
        STA $D021
        {copier("title")}
    title_loop:                ; fire on port 2 starts the game
        LDA $DC00
        AND #$10
        BNE title_loop
    play:
        LDA #{LBLUE}
        STA $D020
        LDA #0
        STA $D021
        {copier("play")}
        LDA #20
        STA px
        LDX #5
    fall_init:
        LDA fall_row,X
        STA fy,X
        DEX
        BPL fall_init
    play_loop:
        LDA $D012
        CMP #$FB
        BNE play_loop
        INC tick
        LDA tick
        AND #1
        BNE falls
        LDA #32                ; the ball: off its old place, moved by the joystick, drawn again
        LDY px
        STA $0720,Y            ; row 20
        LDA $DC00
        AND #$04
        BNE not_left
        LDA px
        BEQ not_left
        DEC px
    not_left:
        LDA $DC00
        AND #$08
        BNE not_right
        LDA px
        CMP #39
        BEQ not_right
        INC px
    not_right:
        LDY px
        LDA #81
        STA $0720,Y
        LDA #{YELLOW}
        STA $DB20,Y
    falls:                     ; a block falls a row every 4 frames, each on its own frame
        LDA tick
        AND #3
        CMP #3
        BNE score
        LDX #5
    fall_each:
        LDY fy,X
        LDA row_lo,Y
        STA $FB
        LDA row_hi,Y
        STA $FC
        LDY fall_col,X
        LDA #32
        STA ($FB),Y
        INC fy,X
        LDY fy,X
        CPY #20
        BNE fall_draw
        LDY #2
        TYA
        STA fy,X
    fall_draw:
        LDA row_lo,Y
        STA $FB
        LDA row_hi,Y
        STA $FC
        CLC
        LDY fall_col,X
        LDA #{BLOCK}
        STA ($FB),Y
        LDA $FC                ; its colour, at the same place in colour RAM
        CLC
        ADC #$D4
        STA $FC
        TXA
        ORA #2
        STA ($FB),Y
        DEX
        BPL fall_each
    score:                     ; the score counts up by itself, a point every 8 frames
        LDA tick
        AND #7
        BNE play_wait
        LDX #3
    score_digit:
        INC $0406,X            ; SCORE's digits, in row 0
        LDA $0406,X
        CMP #58
        BNE play_wait
        LDA #48
        STA $0406,X
        DEX
        BPL score_digit
    play_wait:
        LDA $D012
        CMP #$FB
        BEQ play_wait
        JMP play_loop
    """
    variables = {"phase": 0xC000, "tick": 0xC001, "spos": 0xC002, "px": 0xC003, "fy": 0xC010}
    for name, addr in variables.items():
        source = re.sub(rf"\b{name}\b", f"${addr:04X}", source)
    score_col = 0x0400 + (40 - len("SCORE 0000")) // 2 + 6
    source = source.replace("$0406", f"${score_col:04X}")
    code = assemble(source, CODE, data)
    basic = bytes([0x0B, 0x08, 0x0A, 0x00, 0x9E]) + b"2061" + bytes([0, 0, 0])
    return LOAD.to_bytes(2, "little") + basic + code
