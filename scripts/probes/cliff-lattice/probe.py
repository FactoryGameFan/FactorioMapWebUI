"""gdb script: the cliff generator's own corner values, chunk by chunk (#535).

Loaded by capture.ts as `gdb -batch -x probe.py --args factorio --create ...`.

`EntityMapGenerationTask::computeInternal` runs the cliff program on a cache
of its own: a 9x9 grid from the chunk's origin at step 4. Then it asks that
cache for two registers, `cliff_elevation` and `cliffiness`. They are the third
and fourth calls to `NoiseCache::getFloatRegister` in the function; the first
two fill in x and y. This script stops after each of the two and reads the
registers. No Lua API reaches them.

The return address of each call is found by disassembling the function, so the
script holds no address. The cache is the first argument of those calls
(2.1.28: `lea -0x170(%rbp),%rdi`). Its layout, read off 2.1.28:

    +0x28 non-zero for a grid    +0x2c, +0x30 origin (f32)
    +0x34, +0x38 w, h (u32)      +0x3c step (f32)

Environment:
    PROBE_OUT   the JSONL file to write: one line a chunk, f32 bits
"""

import json
import os
import re
import struct

import gdb

OUT = open(os.environ["PROBE_OUT"], "w")
FUNCTION = "EntityMapGenerationTask::computeInternal()"
CALLEE = "getFloatRegister"

hits = {"chunks": 0}
elevation = {}


def reg(name):
    return int(gdb.parse_and_eval(f"(unsigned long)${name}"))


def memory(addr, fmt):
    raw = gdb.selected_inferior().read_memory(addr, struct.calcsize(fmt))
    return struct.unpack(fmt, bytes(raw))


class Elevation(gdb.Breakpoint):
    def stop(self):
        elevation[gdb.selected_thread().ptid] = reg("rax")
        return False


class Cliffiness(gdb.Breakpoint):
    def stop(self):
        cache = reg("rbp") + CACHE_OFFSET
        (grid,) = memory(cache + 0x28, "<B")
        x0, y0, w, h, step = memory(cache + 0x2C, "<ffIIf")
        n = w * h
        OUT.write(
            json.dumps(
                {
                    "grid": grid,
                    "x0": x0,
                    "y0": y0,
                    "w": w,
                    "h": h,
                    "step": step,
                    "elevation": list(memory(elevation[gdb.selected_thread().ptid], f"<{n}I")),
                    "cliffiness": list(memory(reg("rax"), f"<{n}I")),
                }
            )
            + "\n"
        )
        hits["chunks"] += 1
        return False


gdb.execute("set pagination off")
gdb.execute("set confirm off")
# The binary is position independent, so its addresses are known only once it runs.
gdb.execute("starti", to_string=True)
lines = gdb.execute(f"disassemble '{FUNCTION}'", to_string=True).splitlines()
after = []
CACHE_OFFSET = None
for i, line in enumerate(lines):
    if "call" in line and CALLEE in line:
        after.append(int(re.search(r"0x[0-9a-f]+", lines[i + 1]).group(0), 16))
        if len(after) == 3:
            CACHE_OFFSET = int(re.search(r"lea\s+(-0x[0-9a-f]+)\(%rbp\),%rdi", lines[i - 1]).group(1), 16)
if len(after) < 4 or CACHE_OFFSET is None:
    raise RuntimeError(f"{len(after)} calls to {CALLEE}, cache at {CACHE_OFFSET}")
Elevation(f"*{after[2]:#x}").silent = True
Cliffiness(f"*{after[3]:#x}").silent = True
gdb.execute("continue")
OUT.write(json.dumps({"summary": hits}) + "\n")
OUT.close()
print(f"probe: wrote {hits}")
