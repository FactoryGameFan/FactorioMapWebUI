"""Whether cliff explosives remove a crater ring, by throwing some (#666).

    python3 scripts/probes/vulcanus-build-tiles/explosives.py <factorio root folder>

`factorio-oracle` stops at tick 0 and an explosion needs ticks, so this makes a
save and runs it with `--benchmark`. It throws one `cliff-explosives` projectile
at a crater-cliff segment and one at a cliff-vulcanus, and leaves one of each alone.
"""

import json
import pathlib
import subprocess
import sys
import tempfile

LUA = """
script.on_init(function()
  local s = game.planets["vulcanus"].create_surface()
  s.request_to_generate_chunks({0, 0}, 12)
  s.force_generate_chunk_requests()
  storage.marks = {}
  for _, name in ipairs({"crater-cliff", "cliff-vulcanus"}) do
    local all = s.find_entities_filtered({name = name})
    local hit = all[1]
    local far = nil
    for _, e in ipairs(all) do
      if math.abs(e.position.x - hit.position.x) > 40 then far = e break end
    end
    storage.marks[#storage.marks + 1] = {name = name, thrown = true, e = hit}
    storage.marks[#storage.marks + 1] = {name = name, thrown = false, e = far}
    s.create_entity({name = "cliff-explosives", position = {hit.position.x, hit.position.y - 3},
      target = hit.position, speed = 0.2, force = "player"})
  end
end)
script.on_nth_tick(200, function(ev)
  if ev.tick == 0 then return end
  local out = {tick = ev.tick, version = script.active_mods.base}
  for i, m in ipairs(storage.marks) do out[i .. ""] = {name = m.name, thrown = m.thrown, standing = m.e.valid} end
  helpers.write_file("explosives.json", helpers.table_to_json(out))
end)
"""

root = pathlib.Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory() as tmp:
    d = pathlib.Path(tmp)
    mod = d / "mods" / "boom_0.0.1"
    mod.mkdir(parents=True)
    info = {"name": "boom", "version": "0.0.1", "title": "boom", "author": "probe",
            "factorio_version": "2.1", "dependencies": ["base", "space-age"]}
    (mod / "info.json").write_text(json.dumps(info))
    (mod / "control.lua").write_text(LUA)
    names = ["base", "boom", "elevated-rails", "quality", "space-age"]
    mods = {"mods": [{"name": n, "enabled": True} for n in names]}
    (d / "mods" / "mod-list.json").write_text(json.dumps(mods))
    (d / "config.ini").write_text(f"[path]\nread-data={root}/data\nwrite-data={d}/write\n")
    base = [str(root / "bin/x64/factorio"), "--config", str(d / "config.ini"),
            "--mod-directory", str(d / "mods")]
    save = str(d / "s.zip")
    for args in (["--create", save, "--map-gen-seed", "123456"],
                 ["--benchmark", save, "--benchmark-ticks", "400"]):
        r = subprocess.run(base + args, capture_output=True, text=True, timeout=300, check=False)
        if r.returncode:
            sys.exit(r.stdout[-3000:])
    print((d / "write/script-output/explosives.json").read_text())
