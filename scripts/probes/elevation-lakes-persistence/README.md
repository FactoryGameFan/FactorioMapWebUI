# Lakes and island persistence noise (#254)

The old f64 form and the game's f32 form of
`amplitude_corrected_multioctave_noise` agree at all 26 positions of the older
`elevation_lakes` and `elevation_island` fixtures. This probe captures 511
positions where they differ.

Measured 2026-12-21. The capture is the same on 2.1.25 and 2.1.28.

| field              | old form   | game form  |
| ------------------ | ---------- | ---------- |
| `elevation_lakes`  | 250 of 511 | 511 of 511 |
| `elevation_island` | 255 of 511 | 511 of 511 |

The old form matched none of the positions where the two forms differ (261 for
lakes, 256 for island).

It also captures four windows of 484 positions: the `checksum_nauvis` windows
whose frozen folds moved. The game form matches all of them. The old form
scored 468 to 473 (lakes) and 479 to 484 (island).

| window          | old lakes | old island |
| --------------- | --------- | ---------- |
| far field       | 473       | 484        |
| wide north-west | 469       | 483        |
| wide south      | 472       | 479        |
| moved spawn     | 468       | 484        |
