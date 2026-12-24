# gleba-tower-stone

Puts stone inside the planting cells of real agricultural towers and records
which cells they plant, so a change that made stone block a cell in the Map
Tools tower finder (#581) would fail a test (#607).

```bash
FMW_FACTORIO=/path/to/2.1.28/factorio \
  node --import ./scripts/probes/gleba-towers/ts-resolve.mjs scripts/probes/gleba-tower-stone/capture.ts
```

Run it from the repository root. It takes about 1 minute 45 seconds.
`FMW_FACTORIO` is the install's root folder, `FMW_VERSION` the version it must
be (2.1.28 by default), and `FMW_OUT` writes somewhere other than
`test/fixtures/oracle-gleba-tower-stone.json`.

**Why a script places the stone:** natural stone never comes near a planting
cell. On map seeds 123456 and 2026, no planting cell in the window -512..511
held a stone in a scan, not even with stone frequency and size both at 6.

The surface is Gleba at map seed 123456 with every control at default. The
towers are the finder's six best spots per fruit, and their 248 planting cells
are dealt the cases below in turn. Each tower runs for 30,000 ticks with its
own fruit's seed and full power, as in `gleba-towers`.

| case                 | what is in the cell                                        | planted  |
| -------------------- | ---------------------------------------------------------- | -------- |
| `untouched`          | nothing placed                                             | 25 of 25 |
| `stone-centre`       | one stone on the centre tile                               | 25 of 25 |
| `stone-corner`       | one stone on a corner tile                                 | 25 of 25 |
| `stone-edge`         | one stone asked for on the east edge                       | 25 of 25 |
| `stone-all`          | nine stones, one per tile                                  | 25 of 25 |
| `chest`              | a wooden chest at the centre                               | 0 of 25  |
| `stromatolite`       | an iron stromatolite at the centre                         | 0 of 25  |
| `nest`               | a small nest at the centre                                 | 0 of 25  |
| `stromatolite-graze` | a copper stromatolite 3/256 tile into the cell's square    | 0 of 24  |
| `stromatolite-clear` | a copper stromatolite 5/256 tile outside the cell's square | 24 of 24 |

The chest, stromatolite and nest rows are the control: they show that a
blocked cell would have been seen. The last two rows show the edge of the
cell's +-0.95-tile square.

The game keeps every stone on a tile centre, so a stone cannot straddle a
cell's edge: the `stone-edge` ones land on the first tile past the cell. The
script reads every object back before and after the run and stops if one moved
or went away, so the stone was still there when the cells were planted.

Factorio 2.1.23 gives the same file apart from its version lines.
