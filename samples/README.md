# Samples
All invented, terrain included, over the real coordinates of western Georgia. Made by `python3 tools/make_samples.py` from the terrain file.

- `senaki.acmi`: fifteen minutes of traffic. At 300 s (09:42:18) it is the moment drawn in `docs/mockups`. EWR Gudauta is destroyed at 42 s,
  two aircraft land straight in at Kobuleti, `Colt 2-1` lands behind them by the overhead (initial point at 593 s, break at 650 s, on the
  runway at 755 s), `Red 61` follows a valley, `Red 62` hovers, `Red 27` flies across the beam of the AWACS.
- `senaki.exercise.ron`: what goes with it and is not in it: flight plans, commands already given, weather, radio (`crates/picture/src/exercise.rs`).
  Any recording may have one beside it, and a `.terrain`.
- `nellis.acmi`, `nellis.exercise.ron`: fifteen minutes over the real ranges of Nevada, traffic invented, by `python3 tools/make_nellis.py`. For several controllers:
  Blackjack has three flights on the ranges, one comes to it, and an aircraft without a plan goes where it should not (into R-64C, from about 400 s).
- `senaki.terrain`: `WCTERR01`, then little-endian `u32` columns, `u32` rows, `f64` west, `f64` south, `f64` cell, all in flat metres (Senaki is 0, 0), then
  `i16` heights in metres, row by row from the south, each from the west.
- `senaki.sight.csv`: once a minute, the lowest altitude three radars see above each aircraft. Terrain and the curve of the Earth only: no range,
  echo or speed. Steps of one cell along the ray, bilinear heights: `lowest_visible` in `tools/make_samples.py`.

The sample keeps this chart (`crates/app/data/georgia.ron`) and this terrain, invented sectors included. The program knows it by its flat map, which
counts from the origin of that chart: any other recording gets the real theatre it happens in (`crates/app/data/theatres`, made by
`tools/make_theatres.py`), without sectors, and its mountains unless a `.terrain` comes with it.

The airfield radars (Senaki and Kobuleti: 2D, with transponder, 60 NM, 4.8 s) are not objects of the recording: they are declared by the program. A real theatre
declares none: nothing says which airfields have one, and the user gives them in Approach.
