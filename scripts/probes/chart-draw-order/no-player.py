"""gdb script: let the game chart a map that has no player on it (#535).

Loaded by capture.ts as `gdb -batch -x no-player.py --args factorio --benchmark ...`.

`Map::runUpdateTick` works through a force's chart requests only while the
force has a connected player, and a headless run has none. So this turns that
one test off in the running process, before it starts. Nothing on disk changes.

The test is the `cmp`, `je` pair on the force's list of connected players, just
before the loop over the force's charts. 2.1.28:

    mov 0x888(%rcx),%rax
    cmp 0x890(%rcx),%rax
    je  <next force>
"""

import re

import gdb

FUNCTION = "Map::runUpdateTick(LuaContext*)"

gdb.execute("set pagination off")
gdb.execute("set confirm off")
gdb.execute("starti", to_string=True)
lines = gdb.execute(f"disassemble '{FUNCTION}'", to_string=True).splitlines()
found = [
    i
    for i in range(2, len(lines))
    if re.search(r"\sje\s", lines[i])
    and "cmp    0x890(%rcx),%rax" in lines[i - 1]
    and "mov    0x888(%rcx),%rax" in lines[i - 2]
]
if len(found) != 1:
    raise RuntimeError(f"{len(found)} places test for a connected player")
address = int(re.search(r"0x[0-9a-f]+", lines[found[0]]).group(0), 16)
memory = gdb.selected_inferior()
if bytes(memory.read_memory(address, 1)) != b"\x74":
    raise RuntimeError("not a two-byte je")
memory.write_memory(address, b"\x90\x90")
print("probe: charting without a player")
gdb.execute("continue")
