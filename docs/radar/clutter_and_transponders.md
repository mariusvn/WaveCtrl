# Clutter, weather, false plots (A) and secondary radar (B)
**How far to trust each value.** [M] measured or computed here with the prototype. [D] read in the document itself. [S] seen in a search extract, document **not opened**. [L] read in a library file (`pydcs` 1.0.0, LGPL, facts only). [R] recalled from the literature, **not checked**. [A] our assumption.
Still blocked, so never opened: dtic.mil (Billingsley's reports, NRL), icao.int, eurocontrol.int, mathworks.com, hoggitworld.com. In `data/*.ron`, values marked [S], [R] or [A] must keep the word "assumed".
Prototype: `proto-clutter` (`src/main.rs`, `src/bin/ssr.rs`, `air.py`, `false_tracks.py`; picture `clutter_map.png`). 4 cores shared with other agents: timings move by about 40 %.

## 0. Recommendation
1. **One clutter map per fixed radar**, range x azimuth, built once from the heights and the sea polygons of the chart. 60 NM: 740 gates x 512 dwells, **28-40 ms on 4 threads, 49-60 ms on one, 379 KB** at half a dB per byte [M]. It raises the floor under aircraft and makes the false plots. Lincoln Laboratory built its synthetic maps the same way and found the match with a real radar "fairly good" ([ATC-340], appendix A) [D].
2. **Two layers, land and sea**: they do not get the same improvement factor (trap 2).
3. **False plots by a prefix sum of expected counts**: **3-10 µs a turn** [M], depending only on (seed, radar, turn, sector), so the same after any jump in time.
4. **Starting point: 45 dB on land, 30 dB on sea, sensitivity time control (STC) up to 15 NM, clutter map known to 3 dB.** It gives **9 to 22 false plots a turn** on four sites [M]; Eurocontrol's 1997 standard asks for fewer than 20 on average [S]. The 3 dB is a tuning value, see section 4.
5. **No false plots before the tracker changes.** `Tracker::start` opens a track on one plot and keeps it 60 s: about **120 to 270 false tracks on the scope at any time** [M: plots a turn x 12.5 turns]. A tentative state comes first.
6. Rain: only when a source declares it. At L and S band leave attenuation out (0.7 dB both ways over 30 NM at 25 mm/h) and keep the echo; at X band attenuation counts.
7. Refraction: keep 4/3. Ducts only if declared, never deduced. Birds and road traffic: no.
8. Secondary radar: the closed formula of section 5, **181 ns a look** [M]. Its main visible effect is a wrong or missing code, not a missing plot.

## 1. Ground clutter
### Formulas
- One pulse: `CNR = Pt τ G² λ² g(el)² σ / ((4π)³ R⁴ k T0 F L)`, `σ = σ0F⁴ · R Δθ ΔR / cos(depression) · seen part`.
- Radar: **ASR-9: 1,120 kW, 1 µs, 34 dB, 1.4° x 4.8°, beam at 2°, 11 cm, 75°/s (4.8 s a turn), about 1,100 Hz, filter 48 dB (60 after upgrade)** ([ATC-340] table 3-1) [D]. Noise 4 dB and losses 6 dB [A]. The prototype took 1,100 kW and 10.7 cm (0.3 dB apart). Check: 1 m² at 60 NM gives 8.2 dB per pulse [M].
- **Billingsley** (Lincoln, 42 sites, VHF to X): mean σ0F⁴ and Weibull spread a by terrain, relief, depression angle, frequency and cell area, table 4.2 of the 2002 book [D for the structure]. The propagation factor is **inside** the value. This is the model to use.
- **Constant gamma**, `σ0 = γ sin ψ`: mountains and towns -5 dB, wooded hills -10, farmland and desert -15, flat land -20 [S]. MathWorks gives it for 20-60° of grazing [S]; our angles are under 2°. **Do not use it.**

S band means:

| Terrain | dB | Trust |
|---|---|---|
| General rural, 36 sites, all angles | -18 to -44, most between -25 and -36 | [D] figure of the [lecture], read by eye |
| Mountains | -21 | [R] |
| Forest, high relief / low relief at > 1° / 0.4-1° / < 0.3° | -24 / -29 / -32 / -39 | [R] |
| Farmland, low relief | -31 to -33 | [R] |

- **Prototype** [A]: low relief -35 dB at 0° of depression, -34 at 0.3°, -31 at 1°, -29.5 at 2°, going to -21.5 dB as the slope goes from 1° to 10°. All inside the measured cloud above. One site differs from another by ±6 dB or so: never quote this to the dB.
- At VHF the same figure runs from -2 to -67 dB [D]: the metric early warning radars (55G6, 1L13) cannot share the S band values.
- **Statistics in space**: Weibull with shape 1/a and scale mean/Γ(1+a) [D, ATC-340 A-6, A-7], that is `mean · (-ln u)^a / Γ(1+a)`. a = 3.4 (flat, grazing) to 1.7 (relief), 1.2 (sea) [A]. Drawn per fine cell from a hash, capped at 10⁵ m². It is a map, not noise: strong points stay in place from turn to turn.
- **Spectrum**: a still part plus `β/2 · exp(-β|v|)`, β = 12 (1-7 mph), 8 (7-15), 5.7 (15-30, 5.2 at worst) [S], 4.3 in a gale [R].
- **Improvement factor**: a turning antenna alone limits a three-pulse canceller to `2 (PRF / 2πσf)⁴`, `σf = 0.265 PRF / hits` [R]: 44 dB for 18 hits. Lincoln takes the best value of the radar and **subtracts 15 dB for forest, 10 for general rural and towns, 5 elsewhere**, for things that move in the wind [D]. So 45 dB is one of the old 48 dB on good ground or the upgraded 60 dB on forest; 33-38 dB is possible.

### What can be told without land cover
| From | Tells | Does not tell |
|---|---|---|
| Sea polygons of the chart | land or sea, well | lakes, rivers, tide |
| Slope and relief of the grid (Lincoln: standard deviation of the height in the cell [D]) | mountain, hill, plain: the largest part of σ0 | forest or field (3-8 dB, and 5 dB of filter) |
| Airfields of the chart | a built area: +10 dB within 2 km [A], not in the prototype | towns |

- Cells of 500-800 m smooth the slopes: compute them at one fixed scale for every theatre.
- **Height 0 is not the sea.** Sample: 22.4 % of the 60 NM disc is land at height 0. Real Caucasus: 4.8 % of the theatre is land at or below 0, against 0.02 % of sea above 0 [M].

### How it is built
1024 fine rays, gate by gate: height, running skyline, slope class, σ0, texture, pattern. Then the neighbour rays are added with the two-way beam into 512 dwells.
**Partly hidden ground**: tops of 6 m on land and 0.5 m at sea [A] stand on a grid that ignores them; seen part = `exp(-2 hidden/tops)`, nothing past 5 tops: over flat land the echoes fade over 12 NM past the horizon, 3 to 10 dB over diffraction [M], where `1 - hidden/tops` ended them in 5. Lincoln also added the height of trees and buildings [D].
Against the ray walk of `sight.rs`: same answer for 99.8 % of 40,000 random cells on the sample, 99.0 and 99.5 % on real heights [M].

### Measured maps (S band, mast 25 m, 60 NM, sea state 3) [M]
| Site | Cells that see ground | Land CNR p50 / p90 / p99 | Land over 40 / 50 / 60 dB | Sea CNR p50 / p90 |
|---|---|---|---|---|
| Senaki, sample | 36.8 % | 41 / 61 / 80 dB | 30 / 13 / 5.9 % | none: horizon at 20.6 km |
| Kobuleti, sample | 28.8 % | 45 / 66 / 82 | 27 / 16 / 7.2 % | 13 / 21 dB |
| Senaki, real heights | 19.3 % | 44 / 69 / 83 | 20 / 12 / 6.2 % | none |
| Batumi, real heights | 16.0 % | 60 / 80 / 87 | 9 / 7.9 / 6.4 % | 15 / 40 (coast in the cells) |

Percentiles: over the cells above -20 dB; shares: over all land cells. Floor raised after 45/30 dB, no STC: more than 3 dB in **21 %** of the land cells at Senaki, 10 dB in 9 %, 20 dB in 4 %. That is what an aircraft over a mountain loses; the cost is one read of the map.
For 250 NM radars expect 2-4 times the time and size [estimate]. After gzip 73-161 KB: rebuild rather than store.

## 2. Sea clutter
**NRL model (Gregers-Hansen and Mital 2012)**, α grazing in degrees, f in GHz, S sea state, 0.1-60°, 0.5-35 GHz, about 2.5 dB of mean deviation. Coefficients [S], seen in the authors' code:
```
σ0 = c1 + c2 log10(sin α) + (27.5 + c3 α) log10 f / (1 + 0.95 α) + c4 (1+S)^(1/(2 + 0.085 α + 0.033 S)) + c5 α²
HH: -73.0, 20.781, 7.351, 25.65, 0.0054      VV: -50.796, 25.93, 0.7093, 21.588, 0.00211
```
| 2.8 GHz [M] | VV S=1 | VV S=3 | VV S=5 | HH S=3 |
|---|---|---|---|---|
| 0.1° | -80.7 | -69.4 | -61.8 | -69.3 |
| 0.3° | -70.1 | -58.8 | -51.4 | -60.8 |
| 1° | -60.0 | -49.2 | -42.0 | -53.1 |
| 3° | -51.3 | -41.7 | -35.3 | -47.6 |

- Preferred to **GIT**, not valid at sea state 0 and off Nathanson's data at low states [S]. Of GIT, seen: `σHH = 10 log(3.9e-6 λ ψ^0.4 Ai Au Aw)`, `h = 4.52e-3 V^2.5`, `Aw = (1.94 V / (1 + V/15.4))^(1.1/(λ+0.015)^0.4)` [S]. Ai and Au were **not** confirmed.
- NRL has no wind direction: add `+3 cos φ` dB, φ = 0 looking upwind [A].
- **Sea state from wind**, WMO table in the [lecture] [D]: 0-6 kt → 0-1, 7-10 → 2, 11-16 → 3, 17-21 → 4, 22-27 → 5, 28-47 → 6.
- The sea moves 1-3 m/s with a spread near 1 m/s: the filter gains less, 30 dB [A]. **From a 25 m mast the sea ends at 20.6 km**: nothing at Senaki, inside 11 NM at Batumi. It matters most for ships and airborne radars.

## 3. Weather and air
### Rain
- `γ = k R^a` dB/km, ITU-R P.838-3, coefficients **checked in the document** [D]. My code gives the table back: 1 GHz 2.59e-5, 0.9691; 10 GHz 0.01217, 1.2571.
- Echo: `Z = 200 R^1.6`, `η = π⁵ · 0.93 · Z · 1e-18 / λ⁴`, volume `0.567 R² θ φ cτ/2` (textbook).

| GHz [M] | kH | aH | Two ways over 30 NM of rain, 5 / 25 / 50 mm/h | Echo of a cell at 30 NM (1.4°, 150 m) |
|---|---|---|---|---|
| 1.3 | 3.45e-5 | 0.998 | 0.02 / 0.10 / 0.19 dB | -9 / 2 / 7 dBm² |
| 2.8 | 1.43e-4 | 1.177 | 0.11 / 0.70 / 1.6 dB | 4 / 15 / 20 dBm² |
| 9.4 | 9.25e-3 | 1.290 | 8 / 65 / 160 dB | 25 / 36 / 41 dBm² |

At S band the echo hides a fighter (2 m² = 3 dBm²) before filtering; circular polarisation takes away 15-20 dB [R]. The rain moves with the wind along the beam: above the filter's speed it passes.

### What DCS gives
| Source | Gives | Limits |
|---|---|---|
| `mission` file, `weather` table | `wind.atGround / at2000 / at8000` {speed, dir}, `season.temperature` °C, `qnh` in mmHg (760), `clouds` {preset, base, thickness, density, iprecptns}, `fog`, `groundTurbulence`, `atmosphere_type` (1 = dynamic), `cyclones` [L] | `iprecptns`: 0 none, 1 rain, 2 thunderstorm; presets `RainyPreset1..3`. **No rate in mm/h, no place of the rain** |
| `atmosphere.getWind`, `getTemperatureAndPressure(vec3)` | wind vector, kelvins, pascals at a point [S] | no humidity, cloud or rain |
| `env.mission.weather` | the same table while running [S] | with dynamic weather, nothing useful on clouds [S] |
| `Export.lua`: `LoGetWindAtPoint`, `LoGetBasicAtmospherePressure` (mmHg) | [S], community sources | the server may block export [R] |

- `dir` in the mission file is where the wind goes **to**, 180° from a METAR [R: check on one mission].
- WaveCtrl's `Weather` (exercise.rs) has wind and QNH per airfield: enough for sea state and rain drift, not for rain.
- Proposal: `rain_mm_h: Option<f64>`, declared; `RainyPreset*` → 5 mm/h, thunderstorm → 25 [A]; uniform.

### Refraction (ITU-R P.453-14)
`N = 77.6 Pd/T + 72 e/T + 3.75e5 e/T²` (hPa, K), checked in the document [D]; a duct is where `M = N + 157 h` (h in km) falls with height [D]; `k = 157 / (157 + dN/dh)`.
First kilometre, standard lapse, humidity falling with a scale of 2 km [M, on an assumed profile]:

| Surface | N0 | k | Surface | N0 | k |
|---|---|---|---|---|---|
| 0 °C, 60 % | 306 | 1.28 | 25 °C, 60 % | 344 | 1.51 |
| 15 °C, 60 % | 319 | 1.37 | 25 °C, 80 % | 371 | 1.67 |
| 15 °C, 80 % | 334 | 1.44 | 35 °C, 80 % | 433 | 2.25 |

- Humidity moves k as much as temperature, and **DCS gives no humidity**: k from T and P alone would be invented. Keep 4/3, which `senaki.sight.csv` also fixes; allow one declared k per mission. k = 1.6 takes the horizon of a 25 m mast from 20.6 to 22.6 km and lowers the hidden height at 60 NM by 120 m [M].
- **Ducts over the sea**: evaporation ducts are the usual state. Model climatology of the Black Sea: mean height 7.7 m (January) to 17.6 m (April) in the south-west, 8.7 to 18.1 m in the south-east [S]. S band needs about 15-20 m to go far past the horizon, X band about 10 m [R]. Their height needs the sea temperature and humidity, which DCS does not give. Offer a declared option, off by default.

## 4. False alarms
Residue `r = STC(R) · (CNR_land / I_land + CNR_sea / I_sea)`, `STC = min(1, (R/15 NM)⁴)`. Threshold T = 13.8 (11.4 dB) for 10⁻⁶ on noise. The radar's own map is off by z times s dB:
`p = E_z[ exp(-T (1 + r) / (1 + r · 10^(z s/10))) ]`, seven points of a Gauss law, within 5 % of the exact integral for s = 1 to 3 dB [M].
**What the ASR-9 does** ([ATC-236]) [D]: map = 7/8 of the old value + 1/8 of the new, threshold about 12 dB above it; moving filters compared with 14 gates on each side; STC of 0-63 dB; high beam inside 15 NM to receive less ground, low beam beyond; maps to flag roads and strong clutter. Averaging 15 turns leaves an error of 1.0 dB on a steady cell; wind, rain and refraction add the rest.

**Expected false cells a turn** [M], sample Senaki, no STC:

| Improvement land/sea | no map | map to 1 dB | 2 dB | 3 dB |
|---|---|---|---|---|
| 40/25 dB | 33,800 (2,470 plots once merged) | 1.4 | 24 | 175 |
| 45/30 dB | 22,350 (1,590) | 1.1 | 16 | 118 |
| 50/35 dB | 14,870 (1,015) | 0.9 | 11 | 78 |

So 40-50 dB alone leaves a thousand plots or more: the map and the STC make the scope usable.

**With 45/30 dB** [M], within 10 NM + beyond:

| Site | STC 0, 2 dB | STC 15 NM, 2 dB | **STC 15 NM, 3 dB** |
|---|---|---|---|
| Senaki, sample | 13.7 + 2.5 | 0.3 + 1.9 | **2.5 + 14.7** |
| Kobuleti, sample | 13.1 + 3.1 | 0.5 + 2.6 | **3.5 + 18.4** |
| Senaki, real | 11.8 + 2.5 | 0.5 + 2.1 | **3.6 + 14.4** |
| Batumi, real | 8.6 + 0.8 | 0.8 + 0.7 | **5.9 + 3.3** |

Without STC the false plots sit on the radar itself. With it they lie on the visible mountains and plains (`clutter_map.png`).

**How much it moves** (STC 15 NM, total a turn) [M]:

| Land / map error | 33 / 3 dB | 38 / 3 | **45 / 3** | 50 / 3 | 38 / 2 | 38 or 45 / 1.1 |
|---|---|---|---|---|---|---|
| Senaki, sample | 139 | 71 | **17** | 4.0 | 9.1 | 0.5-0.9 |
| Senaki, real | 77 | 46 | **18** | 7.4 | 6.2 | 0.5-0.8 |
| Batumi, real | 25 | 18 | **9** | 4.4 | 2.8 | 0.5 |

The map error decides: from 1 to 3 dB the count goes from one to twenty. Make it the single tuning value ("quality of the radar"), and check the result, not the inputs.

### Drawing them
- `E_i = -ln(1 - p_i)`, prefix sum per sector (32). For (seed, radar, turn, sector): exponential steps along the sum, binary search for each hit. Cells come out in order of bearing, as the engine's ticks need.
- Table 15-20 ms (one thread), 1.5 MB as `f32`. Only **9,600 to 54,300 cells of 378,880** hold a chance over 10⁻⁵ [M]: a sparse table is under 0.45 MB; give the remaining noise one uniform rate.
- Each plot: a place inside its cell, the error of the radar, `has_echo` only, an amplitude just over the threshold.

### What a tracker faces, 750 turns (one hour) of the starting setting [M]
| Site | Plots a turn (sd, max) | Tracks if one plot is enough | 2 of 3 turns, gate 600 kt | 3 of 4 in line within 600 m |
|---|---|---|---|---|
| Senaki, sample | 17.2 (4.4, 33) | ~215 at a time | 1,325 an hour | **13 an hour** |
| Kobuleti, sample | 21.7 (4.6, 36) | ~272 | 6,083 | **310** |
| Senaki, real | 18.2 (4.2, 31) | ~228 | 4,022 | **253** |
| Batumi, real | 9.4 (3.0, 19) | ~118 | 2,957 | **204** |

- 3 of 4 is not enough where the residue gathers. Make the start depend on the place: 3 of 4 in clear sky, 4 of 5 with a minimum displacement where the radar's own map expects many (it knows its map: no rule is broken). An answer from a transponder may start a track at once.
- **Birds: no.** 20-45 kt [R] against `slowest_kt` = 40; Lincoln's lecture also proposes to reject them by speed [D]. **Road traffic: no.** Real radars flag it by map [D], and we have no roads.
- Moving radars (AWACS, ships): no map. Mean σ0 at the grazing angle of the look, no texture, no false plots. Not prototyped.

## 5. Secondary radar
### Published values
| Item | Value | Trust |
|---|---|---|
| Transponder triggering level | -71 dBm nominal, -69 to -77, at 90 % of replies | [S] Annex 10 IV |
| Transponder power | 21 to 27 dBW (126-500 W); 18.5 dBW if only under 15,000 ft | [S] 3.1.1.7.11 |
| Delay after P3; suppression | 3 ± 0.5 µs; 35 ± 10 µs | [S] |
| Side lobes | must answer when P1 is over P2 by 9 dB, must not when P2 is over P1 | [D] radartutorial |
| Reply | F1-F2 20.3 ± 0.1 µs, step 1.45 µs, pulse 0.45 ± 0.1 µs, X empty | [D] radartutorial |
| Ground to air, ITU's example | 60 dBm, 24 dBi, 0 dBi on board, -77 dBm needed (Mode S): 2.2 dB left at 2,000 km | [D] M.2477 table A4.12 |
| Station (Thales RSM 970 S) | > 27 dBi, 2.4°, up to 15 rpm, 256 NM, 11,000 stray replies a second in the main lobe | [D] |
| Its detection and accuracy | Pd > 99 %, code valid > 99 %, false < 0.1 %, valid but false code < 0.1 %; < 0.07°, < 30 m | [D] |
| Its close pairs, Pd / code valid | 0.6-4.8° and < 2 NM: 98 / 98 %; < 0.6° and 0.05-2 NM: 98 / 90 %; < 0.6° and < 0.05 NM: 60 / 30 % | [D] |
| Asked by Eurocontrol 1997 | position > 97 %, Mode A > 98 %, Mode C > 96 % | [S] |
| Vertical antenna | cut-off 1 to 5 dB a degree [D, ATC-22], 1.5-2 usual; horizon 4-10 dB under the peak | [S] |
| Station power 2 kW; receiver -85 dBm; losses 3 dB | | [S]; [A]; [A] |

### Link budget
`margin = P + G_ground(el) + G_aircraft - losses - 20 log10(4πR/λ) + lobes - threshold`, 250 W on board, wings level, elevation 2° [M]:

| NM | 10 | 60 | 120 | 200 | 250 |
|---|---|---|---|---|---|
| Up, over -71 dBm | 34 | 18.5 | 12.5 | 8.1 | 6.1 dB |
| Down, over -85 dBm | 45 | 29.6 | 23.6 | 19.1 | 17.2 dB |

**The way up limits, and still holds past 250 NM**: the horizon decides, not power. The 120 NM of our table is an instrumented range: keep it as a cut.

### Effects, most visible first
1. **Garbling.** Trains overlap when the slant ranges differ by less than 20.3 µs = 3.04 km = **1.64 NM**, both in the beam. A foreign pulse in one of our places turns a 0 into a 1: `read = ours OR shifted(theirs)`. Without monopulse, random codes, window ±0.35 µs [M]:

| Range apart, NM | under 0.05 | 0.05-0.5 | 0.5-1 | 1-1.64 | over 1.65 |
|---|---|---|---|---|---|
| Ours read wrong / both | 55 / 53 % | 49 / 48 % | 43 / 40 % | 31 / 22 % | 0 |

   A place is 217 m of range: a formation stays garbled for many turns, while a pair closing at 50 kt (120 m a turn) goes in and out of it. So compute it from the ranges, never draw it. Monopulse then sorts pulses by direction, hence the Thales figures.
   *What the station puts out*: usually two plots at the right places, with the code of one or both marked not valid or missing; rarely one plot. The tracker must **keep the code it had**: a doubtful code never overwrites it and never starts a track (`integration.md`, finding 2).
2. **Bank.** Radar above the plane of the wings, antenna under the belly: `sin s = cos e · sin roll · sin b - sin e · cos roll` (roll positive with the belly away from the radar at b = 90°). Loss 0.6 dB a degree beyond 5°, 21 dB at most [A]; the effect is documented (SKYbrary [S]) but **I found no measured loss**.
   Chance of a plot [M]: at 20 NM always; at 60 NM 0.14 from 45°; at 120 NM 0.89 at 30°, 0 at 45°. With antennas above and below, take the better one: a flag per type.
3. **Lobes.** `F² = 1 + ρ² - 2ρ cos(4πh sin e/λ)`, ρ = reflection x roughness `exp(-½(4πs sin e/λ)²)` x ratio of the pattern at -e and +e. Mast 25 m: first hole at `λ/2h` = **0.33°**, then 0.67°.
   120 NM, water with 0.3 m waves [M]: margin 20 dB on a lobe, **2 dB in the first hole**, 5.5 in the second: still a plot. Only a hole together with bank or low power loses the aircraft. The prototype is 3 dB down at the horizon, kinder than the published 4-10 dB.
4. **Range bias.** ±0.5 µs of delay is ±75 m, constant for one aircraft, the same for every radar. Cheap and realistic.
5. **Occupied transponder**: 0.93 per question [A]; with 8 questions a pass and 3 answers needed, less than one plot missed in 10⁴ [M]. **Answers to other radars (FRUIT)**: removed by matching successive answers [D]. Do not show.
6. **Reflections** (second plot, same code, at the bearing of a building, farther away): under 0.1 % on a good station, leave out. **Side lobes**: suppressed by P2, no ring around near aircraft.

### Compact model, one look
```
up, down   = link budget (pattern, lobes, bank, distance)
p          = 0.93 · logistic(up) · logistic(down)          90 % at margin 0, 1.5 per dB
plot       = 1 - P(fewer than 3 answers of 8)              then one draw
code       = 0.99, or for a pair within 1.64 NM and 2.4°, when the pulses really fall on ours:
             0.99 · max(0.3, 1 - exp(-(Δθ / 0.35°)²))      else "code not valid"
bearing 0.07° rms, range 30 m rms + bias of the aircraft
```
**Mode 4**: same margins and p, answer yes or no, garbled by the same overlap. Silence means "no answer", never "enemy".
Cost: **181 ns a look** [M]. 100 aircraft, 6 radars, one hour, about 300,000 looks: 0.05 s against today's 2.60 s (+2 %, computed). Find neighbours by sorting the plots of a turn by bearing.

## 6. Traps
1. Height 0 taken for the sea. Use the polygons.
2. One improvement factor per cell: land leaking through the beam into a sea cell got only 30 dB. Kobuleti then gave 54 to 65 false sea cells a turn (no map) at sea states 1 to 5; with the layers apart 2.2 to 12, which follow the sea [M].
3. σ0F⁴ already contains propagation: never multiply it by F⁴ again. Same for the NRL fit.
4. The STC must also apply to aircraft, or tiny ones appear near the radar.
5. Draw the texture per fine cell before the beam sums it; after, neighbouring dwells would be independent.
6. No false plot may depend on a hidden aircraft, nor on float time: seed from the turn number (rule 1).
7. `State` has no roll. ACMI carries it in the 6- and 9-field forms only: 0 when absent, or from the turn rate (`tan roll = v·ω/g`).
8. Garbled codes may read 7500, 7600 or 7700: an alarm needs a valid code on two turns.

## 7. Proposed tests
| Test | Expected |
|---|---|
| NRL VV 2.8 GHz: 1°, S=3 / 0.3°, S=5; HH 1°, S=3 | -49.2 / -51.4; -53.1 dB, ± 0.1 |
| P.838 H at 10 GHz; at 1 GHz; 2.8 GHz, 25 mm/h, 55.6 km both ways | 0.01217, 1.2571; 2.59e-5, 0.9691; 0.70 dB ± 0.01 |
| P.453, 15 °C, 1013.25 hPa, 60 % | N = 319.1 ± 0.5 |
| Approach radar, 1 m², 60 NM | 8.2 dB per pulse ± 0.1 |
| Map against `lowest_visible`, random cells | same answer ≥ 99 % |
| Sea seen, mast 25 m | Senaki sample: no cell; Kobuleti: over 10,000 |
| Senaki sample, land CNR | p50 41 ± 2, p90 61 ± 2 dB |
| Expected false plots, starting setting | Senaki 17.2, Kobuleti 21.9, ± 10 % |
| Drawn against expected, 750 turns | mean within 3 %, sd near √mean (4.1; found 4.4) |
| Same turn asked twice, in any order; hidden aircraft moved | the same cells |
| `garbled(A, B, t)` for t = 0 / 0.7 / 21 µs | A OR B / A / A |
| Wrong codes, random pairs, 0.05-0.5 NM, no monopulse | 49 % ± 1 |
| First hole of the lobes, mast 25 m, 1030 MHz | 0.33° ± 0.01 |
| Margin from 60 to 120 NM; bank 45°, belly away, at 120 / 20 NM | -6.0 dB each way; no plot / plot |
| Tracker, one hour of false plots alone, Senaki sample | under 5 confirmed tracks (goal, not measured) |

## 8. Sources
Read: [ATC-340] https://www.ll.mit.edu/sites/default/files/publication/doc/2019-01/Cho_2008_ATC-340_WW-18718.pdf · [ATC-236] https://www.ll.mit.edu/sites/default/files/publication/doc/2018-12/Newell_1995_ATC-236_WW-15318.pdf · ATC-22 https://www.ll.mit.edu/sites/default/files/publication/doc/2018-12/Sureau_1974_ATC-22_WW-15318.pdf · [lecture] https://www.ll.mit.edu/sites/default/files/outreach/doc/2018-07/lecture%207.pdf · P.838-3 https://www.itu.int/dms_pubrec/itu-r/rec/p/R-REC-P.838-3-200503-I!!PDF-E.pdf · P.453-14 https://www.itu.int/dms_pubrec/itu-r/rec/p/R-REC-P.453-14-201908-I!!PDF-E.pdf · M.2477 https://www.itu.int/dms_pub/itu-r/opb/rep/R-REP-M.2477-2019-PDF-E.pdf · Thales https://www.radartutorial.eu/19.kartei/14.ssr/pubs/RSM970.pdf · https://www.radartutorial.eu/13.ssr/en/sr07.en.html , sr10, sr13, sr14 · https://pypi.org/project/pydcs/
Search extracts only: NRL https://apps.dtic.mil/sti/tr/pdf/ADA559494.pdf , code https://github.com/scivision/nrl-radar-sea-clutter · spectra https://apps.dtic.mil/sti/tr/pdf/ADA312399.pdf · β table https://ebe.uct.ac.za/sites/default/files/content_migration/ebe_uct_ac_za/904/files/jjstrydom_thesis.pdf · gamma https://www.mathworks.com/help/radar/ref/landreflectivity.html · Black Sea ducts https://www.frontiersin.org/journals/marine-science/articles/10.3389/fmars.2025.1615118/full · DCS https://wiki.hoggitworld.com/view/Miz_mission_structure , https://www.digitalcombatsimulator.com/en/support/faq/1257/ · Eurocontrol 1997 https://www.eurocontrol.int/sites/default/files/publication/files/surveillance-standard-document-for-radar-surveillance-in-en-route-airspace-and-major-terminal-areas199703.pdf (a 2024 edition exists) · Annex 10 IV https://www.bazl.admin.ch/dam/en/sd-web/SLpAhvMKSY6k/icao_annex_10_aeronauticaltelecommunicationsvolumeiv-surveillanc.pdf
