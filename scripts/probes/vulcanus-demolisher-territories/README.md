# vulcanus-demolisher-territories

Records which chunks of a real Vulcanus surface no demolisher holds, so the
rule in `src/noise/buildAreas/demolisherStart.ts` can be graded against the
game. The Map Tools build area finder (issue 304) uses that rule for its "Safe
from demolishers" list.

```bash
FMW_FACTORIO=/path/to/factorio node --experimental-strip-types scripts/probes/vulcanus-demolisher-territories/capture.ts
```

Run it from the repository root. It needs `factorio-oracle` and takes about 33
seconds. `FMW_FACTORIO` names the install, and `FMW_OUT` writes somewhere other
than `test/fixtures/oracle-vulcanus-demolisher-territories.seeds5.json`.

There are seven arms: five map seeds at default settings, one map made with "no
enemies", and one with "peaceful mode".

## What it showed at 2.1.28

- The rule calls 775 chunks safe over the five default maps. The game leaves 779
  free. No chunk the rule calls safe has a demolisher.
- The game drops a territory smaller than 10 chunks, which leaves those few extra
  chunks free. The finder lists them as demolisher land, the careful side.
- "No enemies" reaches Vulcanus: the territories are still there, but no
  demolisher is. Peaceful mode changes nothing: every territory has its
  demolisher.
