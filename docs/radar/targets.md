# Targets: what the recording gives, and what each aircraft sends back

Prototype: `proto-target/` (Rust `sig` = offline solver, Rust `rt` = run-time model, Python `src/` = full-wave check, extraction, statistics, plots).
Patterns: `study/targets-patterns.png`. Marks: **[V]** run or read by me; **[E]** read only as an excerpt returned by a web search, page not opened;
**[A]** assumed, no source found. Hosts that this session may not open: gitbook, DTIC, MIT LL, docs.rs, GlobalSecurity.

## 1. Recommendation
1. **Signature per type = 12 scattering centres** (nose cavity, wings, fin, tanks...), each with a position, an extent and a byte of strength per 5° x 10°
   cell and band (VHF, L, S). Summed coherently at run time: strength, scan-to-scan fading, pulse-to-pulse change and glint all come out of one sum.
2. **Strengths come from an offline tool**, run once by us, never in the program: 12 to 17 lines of geometry per type, physical optics + edges + cavities
   + double bounce in L and S, **full-wave wire grid in VHF** (physical optics is 10 to 15 dB too low there from the nose).
3. **Moving parts are separate**: rotor flashes, propeller and engine lines, chaff are formulas, not tables.
4. **The class model is the fallback**: the signature of the nearest computed type, scaled by length.
5. **Start with roll and pitch.** They are in every DCS recording for every aircraft and the reader throws them away. They can cost no memory (2.3).

| Question | Answer |
|---|---|
| Weight | 23 616 bytes a type, 2.4 MB for 100 types raw (about 1.6 MB with xz on the three made) [V] |
| Cost of one look | **165 ns** with AVX2+FMA, 494 ns on plain x86-64, glint included, machine shared with other jobs [V] |
| Fidelity of the 12 centres to the solver | median -0.2 dB, 80 % of cells within -1.8 / +1.1 dB [V] |
| Error of the solver against reality | **about ±5 dB on a local mean, ±10 dB in the rear quarters** (my estimate: no measured pattern of these types was found) [A] |
| Offline time | L+S+VHF optics: 2 to 6 CPU minutes a type; full-wave: 1 to 4 min. About 100 types: 4 to 8 h once on 4 cores (extrapolated from 3) |
| Geometry to describe | `echoes.ron` has 41 rows and 141 names: about 100 shapes, fewer if variants share one |

## 2. Part A: information available
### 2.1 Method
Property list: a mirror of Tacview's documentation ([pyacmi](https://github.com/jayscoder/pyacmi/blob/main/ACMI%20file%20documentation.md)) [V]; the
[official page](https://raia-software-inc.gitbook.io/tacview/technical-documentation/acmi-telemetry-file-format) could not be opened. What DCS writes was
**counted in four real DCS recordings** published as test files: F-14B 2020 (exporter 1.8.4), F/A-18C v Su-27 2023, 50 min (1.8.8), F-4E and A-10C 2026 (1.9.5):
[tacview-acmi-parser](https://github.com/kavinsky/tacview-acmi-parser), [acmi-parser](https://github.com/jfayot/acmi-parser),
[dcs-tools PR 2](https://github.com/nicelifeBS/dcs-tools/pull/2). Four files are few: "not seen" does not prove "never".

### 2.2 Properties
"Own" = only on the aircraft of the player who records (it alone has `Importance=1`). "All" = every object of that kind.

| Property | Written by DCS? [V] | Our reader today | Use for the radar |
|---|---|---|---|
| `T` longitude, latitude, altitude, U, V | all, every 0.13 s (own, missiles), 0.21-0.27 s (aircraft), 0.5 s (tanks, chaff), once if it stands | kept | position, Doppler |
| `T` roll, pitch | **all aircraft and missiles**, 0.1° steps | **dropped** (`Transform::parse` skips fields 3 and 4) | aspect: the greatest gain of all |
| `T` yaw, heading | all | kept as `heading_deg` (heading first, else yaw) | aspect |
| `AGL` | all aircraft in 1.9.5, none before | dropped | none, we have the terrain |
| `AOA`, `IAS`, `Throttle`, `FuelWeight`, `FuelFlowWeight` | own only | dropped | engine speed from `Throttle`; no value for the others |
| `LandingGear`, `Flaps`, `AirBrakes` | own only | dropped | gear +1 to +3 dB from the front [A]; infer it for the others from height and speed |
| `WindSpeed`, `WindDirection`, `WindPitch` | own only, 1.9.5, absent from the documentation mirror | dropped | drift of chaff and rain; reference of the angle to be checked |
| `QNH` (global) | yes, 1.9.5 (undocumented too) | dropped | altitude codes, refraction |
| `EngineRPM`, `RotorRPM` | not seen; the change log says rotor speed for DCS helicopters since 1.9.4 [E] | dropped | lines of engine and rotor; use the nominal speed |
| `RadarMode`, `RadarRange`, `RadarAzimuth`, `LockedTarget`... | **not seen**, own aircraft included; plausible for some modules | dropped | none: do not build on it |
| `EngagementRange`, `RadarMode` of ground units | not seen on 28 anti-aircraft units | dropped | radar on/off stays unknown |
| `Type=Misc+Decoy+Chaff` | **yes, one object per puff** | kept as an object, unused | chaff clouds |
| `Type=Weapon+Missile`, `Projectile+Shell` | yes, missiles with attitude | kept, unused | small echoes, blip of a launch |
| `Ground+...`, `Sea+...` | yes, moving ones about every 0.27-1 s | kept | moving clutter, ships |
| `Misc+Shrapnel`, `Parachutist`, `Misc+Container` | yes | kept | wreck falling, tanks dropped |
| `Length`, `Width`, `Height`, `Radius` | not seen; Tacview fills shapes from its database, which is **GPL v3** | dropped | do not copy that database nor its models |
| `Visible`, `Health`, `Disabled` | not seen | dropped | none |
| `Squawk`, `ICAO24` | not seen (as JOURNAL.md already says) | `Squawk` kept | transponder |

Chaff in the 2023 file: 83 puffs, **each lives 12.0 s**, a point every 0.51 s, moves 13-17 m sideways in the first 1.5 s, then only falls (1 m/s) [V].
Export depends on the server: clients see other units only with `advanced.allow_object_export` [E]
([forum](https://forum.dcs.world/topic/156017-how-does-exportlua-work/)). Live stream: same text, TCP 42674 ([wiki](https://tacview.fandom.com/wiki/Real-Time_Telemetry)) [E], already read by `live.rs`.

### 2.3 Memory, one hour of 100 aircraft
`Sample` is five `f64`, 40 bytes. Rates: 2/s = 0.72 M samples, 4/s (what DCS does) = 1.44 M, 10/s = 3.6 M.

| Choice | bytes a sample | 2/s | 4/s | 10/s |
|---|---|---|---|---|
| today | 40 | 29 MB | 58 MB | 144 MB |
| + roll and pitch as `f64` | 56 | 40 | 81 | 202 |
| **+ roll and pitch as `i16` (0.01°), altitude and heading as `f32`** | **36, padded to 40** | **29** | **58** | **144** |
| time and flat position also reduced (`f32` seconds in blocks, `i32` centimetres) | 24 | 17 | 35 | 86 |

`f32` altitude is exact to 1 mm at 16 km. Own-aircraft fields: one list of changes `(f32 time, f32 value)` per property, for one aircraft: 8 bytes a change, about 0.1 MB an hour each.
Wind and pressure: nothing. Chaff: 25 points x 40 B = 1 KB a puff. `Recording::thin` keeps one sample a second of the past: roll at 1 s is too coarse for a break turn, fine for a replay seen from afar.

## 3. Part B: published sizes
### 3.1 Per class (microwaves)
| Class | Published | Source, confidence |
|---|---|---|
| small single-engine aircraft / four-seat jet | 1 / 2 m² | Skolnik, *Introduction to Radar Systems*, table 2.1, through [an OCR copy](https://www.scribd.com/document/254439180/IntroductiontoRadarSystems-Merrill-I-Skolnik-III-EDITION) and [MIT LL slides](https://www.ll.mit.edu/sites/default/files/outreach/doc/2018-07/lecture%204.pdf) [E]: textbook example values |
| large fighter | 6 m² | same |
| helicopter | 3 m² | same |
| airliner to jumbo | 40 to 100 m² | same |
| broadside, medians over 10° | 3 dBsm (missiles) to 36 dBsm (bombers) | [declassified 1975 report, National Security Archive](https://nsarchive2.gwu.edu/NSAEBB/NSAEBB443/docs/area51_13.PDF) [E] |
| VHF against L band | about x5 on one propeller aircraft (AD-4B), measured | Skolnik [E] |

### 3.2 Per type of `echoes.ron`
Confidence: M measured in open literature, C computed in a publication, P popular figure without a traceable source. **No M was found for any of these types.**
GS = [GlobalSecurity table](https://www.globalsecurity.org/military/world/stealth-aircraft-rcs.htm), aspect and band not given; IT = [paper giving ranges](https://www.intechopen.com/journals/1/articles/1050);
SF = [SAAF forum](https://www.saairforce.co.za/forum/viewtopic.php?f=2&t=914), frontal; FF = [FlightGear forum](https://forum.flightgear.org/viewtopic.php?f=4&t=1563). All [E].

| Type | Published, m² | Conf. | `echoes.ron` nose / side / tail |
|---|---|---|---|
| F-16 | 5 (A), 1.2 (C) GS | P | 1.5 / 8 / 3 |
| F-16, 3D model, front ±30°, 10 GHz | 0.52 ([3D model from drawings](https://www.researchgate.net/publication/313361269_Constructing_a_3D_model_of_a_complex_object_from_2D_images_for_the_purpose_of_estimating_its_Radar_Cross_Section_RCS)) | C | |
| F/A-18 | 1 GS (reads as "F-18") | P | 2 / 12 / 5 |
| Mirage 2000 | 2 SF | P | 2 / 15 / 4 |
| MiG-29 | 3.5 GS, 3-5 IT | P | 4 / 15 / 5 |
| MiG-21 | 3 to 4 (articles, posts) | P | 3 / 12 / 4 |
| Su-27 | 15 GS, 10-15 IT | P | 10 / 30 / 12 |
| F-15 | 25 GS, 10-25 IT | P | 10 / 40 / 12 |
| F-14 | 25 FF | P | 8 / 40 / 12 |
| F-4 | 6 or 10 GS, 25 in forums | P | 8 / 35 / 12 |
| A-10 | 25 SF and FF | P | 15 / 40 / 15 |
| Tornado | 8 SF, 6-8 FF | P | 8 / 30 / 10 |
| Tu-160 | 15 (posts, articles) | P | 15 / 60 / 20 |
| B-52 | 100 GS and IT | P | 80 / 200 / 80 |
| C-130 | 80 GS | P | 40 / 100 / 40 |
| UH-60A | 10.4 to 12.7 dBsm front (11-19 m²); mean over azimuth 20 dBsm, geometric mean 13 dBsm, HH, band not read ([2025 paper](https://www.researchgate.net/publication/399244470_Analysis_of_the_Radar_Cross_Section_of_Major_Components_of_Next-generation_VTOL_Aircraft), garbled excerpt) | C | 5 / 15 / 5 |
| F-117 | 0.003 to 0.025, never official ([GS](https://www.globalsecurity.org/military/systems/aircraft/f-117-specs.htm)) | P | 0.03 / 0.3 / 0.05 |

Nothing found, in general searches and not one by one: Mirage F1, JF-17, MiG-15/19, F-5, MiG-23/25/31, AV-8B, AJS 37, Su-17/24/25, A-4, A-6, trainers, warbirds, light transports,
C-17, Il-76, tankers and AWACS, E-2, S-3, Tu-95, Tu-22M, B-1B (contradictory), all other helicopters, drones. For these the computation is the only basis.
**F-117**: shape does not give the answer (coatings, edges). Keep the published order of magnitude, 0.003 to 0.03 m², marked as such, flat in angle; in VHF no figure was found.

## 4. Part B: the solver
### 4.1 Method (`proto-target/sig`, about 250 lines)
Geometry: `tube` (sections of super-ellipse), `wing` (root, tip, chords, thickness: closed aerofoil), `cavity`, `rotor`. Radar direction u, k = 2π/λ.

| Part | Formula | Check against the textbook value [V] |
|---|---|---|
| surfaces | √σ = (√(4π)/λ) Σ (n·u) ∫ exp(2ik u·r) dS, exact on each flat facet (Gordon) | disc 19.95 for 20.03 dBsm; cylinder kaL² 17.75 for 18.78; 1 m sphere πa² 5.0 and 4.5 for 4.97 |
| hidden parts | ray from each facet to the radar, tree of boxes | |
| edges | √σ = L/√π · (part of E along the edge) · sinc(k L l·u), lit edge 1, far edge 0.2 [A], faded when the nose radius is not sharp | 1 m edge -5.02 for -4.97 dBsm (L²/π) |
| cavities (intake, nozzle, cockpit, radome) | σ = 4ρA cos²θ, diffuse disc; no return under the cut-off d < 0.586 λ. ρ = 1 intakes, 0.3-0.5 cockpit and radome **[A]** | |
| double bounce (fin and tail, wing and body) | rays bounced, aperture integral on the last surface | right-angle plates 33.97 for 34.01 dBsm at 45°, 31.06 for 31.00 at 30° |

Formulas: [Knott, Shaeffer, Tuley](https://digital-library.theiet.org/doi/book/10.1049/sbra026e); same family as [POFACETS, NPS thesis](https://archive.org/details/developmentofcod109451453). The book itself was not opened.
Left out: travelling and creeping waves, multiple bounces in real ducts, gaps, antennas, coatings, bending of the wings.

### 4.2 VHF: full wave
At 1.5 to 3 m of wavelength a fuselage is one wave across: optics fail. `src/mom.py` puts a wire grid (λ/8) on the same geometry and solves currents and charges with
retardation (dense matrix, `numpy`). Sphere against the Mie series, ka 1 to 5: errors +0.5, +2.1, +0.9, -1.6, -0.6 dB. Dipole 0.47 λ: 0.76 λ² (the textbook peak is about 0.85 λ²) [V].
Refining the F-16 grid from λ/8 to λ/11 moves the overall median by 2.4 dB and the nose by 5 dB: **trust it to ±3 dB, ±5 dB from the nose**.

| VHF, horizontal, median by sector, dBsm | nose | oblique | side | rear | tail |
|---|---|---|---|---|---|
| F-16C 200 MHz, full wave / optics | 14 / 0 | 6 / 4 | 20 / 21 | 12 / 0 | 9 / 3 |
| UH-60 200 MHz | 11 / 2 | 11 / 7 | 20 / 20 | 11 / 3 | 4 / 1 |
| C-130 100 MHz (optics shown at 200) | 22 / 7 | 19 / 13 | 26 / 26 | 15 / 7 | 17 / 3 |

Rule: optics are good only for the side. Fighters and helicopters are solved at 200 MHz in 1 to 4 minutes. A transport at 200 MHz needs about 25 000 unknowns: solve one half by symmetry
(not done), or at 100 MHz as here.

### 4.3 Three types, S band (3 GHz), mean / median over ±10° of elevation, dBsm
| | nose 0-30° | oblique 30-75° | side 75-105° | rear 105-150° | tail 150-180° | all round |
|---|---|---|---|---|---|---|
| **F-16C** computed | 7 / 4 | 4 / 1 | 23 / 17 | 1 / -1 | 10 / 4 | 16 / 3 |
| `echoes.ron` | 3 | 7 | 9 | 8 | 5 | 7 |
| published | 0.8 to 7 (P), -2.8 at 10 GHz (C) | | | | | |
| **C-130** computed | 15 / 10 | 16 / 14 | 30 / 22 | 7 / 0 | 9 / 1 | 23 / 10 |
| `echoes.ron` | 17 | 19 | 20 | 19 | 17 | 18 |
| published | 19 (P, aspect unknown) | | | | | |
| **UH-60** computed, rotor apart | 6 / 3 | 11 / 10 | 23 / 19 | 11 / 3 | 10 / 5 | 16 / 5 |
| `echoes.ron` | 8 | 10 | 12 | 10 | 8 | 10 |
| published | 10 to 13 (C) | | | | | 20 mean, 13 geometric mean (C) |

L band stays within 3 dB of S, sector by sector.
**Honest reading.**
- F-16: the mean from the nose is inside the popular bracket, 10 dB above the one published computation. It rests almost wholly on the intake term (ρ = 1) and the double bounce.
- C-130: nose 4 dB and all-round median 9 dB under the popular 80 m². **Its rear quarters (0 dBsm) are too low to be true**: propellers seen from behind, flap tracks, antennas and doors are not described.
- UH-60: 4 to 8 dB under the published computation from the nose and all round, partly for the same reason (no hub detail, no open doors). Its band is not known.
- Remedy: one more "details" centre, the same in every direction, set per type so that the median meets the class value of 3.1: about 0.5 m² fighter, 2 m² helicopter, 10 m² four-engine transport **[A]**. Not yet in the numbers above.
- Shape differs from `echoes.ron` more than size does: **the side is a flash 10 to 14 dB stronger but only ±10 to 15° wide**, and the oblique view is 3 to 6 dB weaker for the F-16. Range changes with the 4th root: +12 dB doubles it.

## 5. Run-time model (`proto-target/rt`)
Each centre i becomes two points at ± its extent, in quadrature: E = Σ a_i(az, el, band) exp(i(2k u·r_i + φ_i)); σ = |E|²; a_i read by bilinear interpolation of the bytes in dB; φ_i drawn from the object's identity.
Glint: apparent centre = Re(E* Σ E_i r_i) / |E|², from the same loop.

| Check [V] | F-16C | UH-60 | C-130 | Theory |
|---|---|---|---|---|
| S band: <σ²>/<σ>² | 1.45 | 1.66 | 1.72 | Swerling 1: 2; Swerling 3: 1.5 |
| S band: median / mean | 0.92 | 0.79 | 0.77 | 0.69; 0.84 |
| same, offline solver, median of the cells (S) | 1.89, 0.73 | 1.81, 0.76 | 1.88, 0.72 | |
| turn that changes the echo, S band | 0.12° | 0.16° | 0.08° | λ/2L = 0.19, 0.19, 0.10° |
| same, VHF | 1.6° | 1.4° | 0.8° | 2.9, 2.9, 1.4° |
| glint rms (median of the distance), S band | 5.1 (3.1) m | 4.8 (1.9) m | 9.0 (3.8) m | 0.15 to 0.35 of the size |

So: **between Swerling 1 and 3**; 3 to 20 % of the S-band cells of the solver have a sharper flash (ratio over 3) that the centres smooth out. Independent from scan to scan in L and S,
steady within a dwell, **but correlated over several scans in VHF** in straight flight. Do not add a Swerling draw on top: the sum already fluctuates. Frequency agility decorrelates at c/2L: 10 MHz for 15 m, 5 MHz for 30 m
([Nathanson, APL](https://secwww.jhuapl.edu/techdigest/content/techdigest/pdf/APL-V09-N06/APL-09-06-Nathanson.pdf)) [E]. Range glint of about 0.35 L: [patent citing Barton](https://image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/8334803) [E].

## 6. Moving parts and chaff
**Rotor flash** (blade square to the beam): σ = L² max(k r, 1/π), L = 0.75 R, r = nose radius of the blade; lasts λ / (2LΩ); N flashes a turn if N is even, 2N if odd; spectrum up to ±2ΩR/λ.

| [V] computed | one flash | lasts (S / L / VHF) | every | edge of the spectrum in S |
|---|---|---|---|---|
| UH-60, 4 blades, 258 rpm | 12 m² | 0.30 / 0.70 / 4.5 ms | 58 ms | ±4.4 kHz (221 m/s) |
| generic 5 blades, 240 rpm | 20 m² | 0.31 / 0.71 / 4.6 ms | 25 ms | ±4.35 kHz |
| C-130 propeller, 4 blades, 1020 rpm | 0.8 m² | 0.30 / 0.70 / 4.6 ms | 15 ms | ±4.4 kHz |

A [patent](https://image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/4275396) gives for a five-blade helicopter 36 m², 0.32 ms, every 30 ms [E]: same duration, 2.5 dB more.
**For a hovering helicopter**: the body is at zero Doppler and filtered out. With pulses 1 ms apart, a flash of 0.3 ms often falls between two pulses: hit or miss in S, much steadier in VHF. Its plots come and go: worth showing.

**Propellers and engines**: lines at multiples of (blades x turns per second) around the body's Doppler ([ARL](https://apps.dtic.mil/sti/tr/pdf/ADA351581.pdf), [UCL](https://discovery.ucl.ac.uk/19675/1/19675.pdf)) [E].
C-130: 68 Hz. Jets: first stage near 200 turns a second [E], 20 to 40 blades, so lines every 4 to 8 kHz, folded by the pulse rate. Only where the cavity is in view (about ±60° of nose or tail).
Level: 10 to 20 dB under the intake's own return **[A, no figure found]**.

**Chaff**: σ(t) = S(t) (1 - exp(-N σ₁ / S(t))), σ₁ = 0.15 to 0.18 λ² per tuned dipole, S(t) = projected area of the cloud. Excerpts give 0.17 and 0.18 ([model](https://www.researchgate.net/publication/251902512_A_comprehensive_model_for_chaff_characterization)) [E].
- Growth: radius R∞(1 - exp(-t/τ)), τ a few seconds ([Lund thesis](https://lup.lub.lu.se/student-papers/record/8977666/file/8981962.pdf)) [E]. Fall 0.3 m/s ([patent](https://image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/5212488)) to 1 m/s [E]. Drift with the wind; spread 0.5 to 1 m/s [A].
- Decay over minutes [E]; suggest a half-life of 60 s, 20 m² in S for a puff [A]. VHF: nothing, the dipoles are far too short. Full Swerling 2: it changes from pulse to pulse group.
- DCS removes the object after 12 s. The birth comes from DCS; whether our cloud lives on (real: minutes) or dies with it (what the missiles of the game see) is a **decision for the owner**.

## 7. Fallback by class
Signature of the reference type, positions scaled by L/L₀, strengths by (L/L₀)². L from a table of public lengths, else the class value.
| Class | Reference | L, m | Median target in S, m² |
|---|---|---|---|
| light | one wing, one body, one propeller, to describe | 8 | 1 |
| fighter / large fighter | F-16C / to describe (two intakes, two fins) | 15 / 20 | 2 / 6 |
| transport, tanker / airliner | C-130 / to describe | 30 / 45 | 30 / 60 |
| helicopter | UH-60 + rotor formula | 15 | 3 |
| drone / missile | body, wing / body, fins | 8 / 4 | 0.5 / 0.1 [A] |

## 8. Work left
1. Reader: roll, pitch, `QNH`, wind of the own aircraft (small). 2. Port `rt` to `crates/radar`. The VHF table of the C-130 comes from its 100 MHz solution.
3. Port the wire grid to Rust, or keep Python as a tool, with the symmetric half for large types.
4. "Details" centre and its calibration. 5. Describe about 100 shapes: 12 to 17 lines each from public dimensions and three-view proportions; share them between variants; a page that draws the shape is needed to catch mistakes.
Only the F-16's length, span, wing area and sweep were checked against a published sheet ([Shaw AFB](https://www.shaw.af.mil/About-Us/Fact-Sheets/Display/Article/663884/f-16c-fighting-falcon/) and others) [E]; the rest of the three shapes is from memory and proportion [A].

## 9. Traps
- **Attitude comes in steps of 0.1°, the S-band echo changes every 0.1 to 0.2°.** Interpolate between samples and add a slow jitter of 0.1 to 0.5°, or the echo freezes and jumps.
- Heading: field 9 of `T` is relative to the flat map, field 6 to true north; they differed by 2 to 8° in the files. Attitude and position must use the same one.
- A wing that bends moves by more than λ/4 in S: the exact phase means nothing, only its rate of change does. Never promise a reproducible single look against reality.
- An end plate where a cavity opens counts twice; a cavity behind a radome is hidden by its own skin. Both mistakes were made and fixed here.
- Two points with a fixed random phase at the same place give a permanent bias: hence the quadrature in 5.
- `mul_add` without FMA in the target becomes a library call: 3 times slower. Choose the version at run time or write `a * b + c`.
- Averages hide the flash: compare medians with medians, and say which.
- Rule 1: the class or type used for the echo is a truth. It must stay in `radar`, and nothing drawn may let the controller read it (the glint and fading may show; the type may not).
- The Tacview repository (shapes, database) is GPL v3: not used here, not to be used.

## 10. Proposed tests
1. Canonical shapes: sphere, disc, cylinder, dihedral, edge within 1.1 dB of the formula; sphere in VHF within 2.5 dB of Mie.
2. Each stored type: mean of 16 phase draws in each cell within 2 dB of the offline table (80 % of cells).
3. Statistics: <σ²>/<σ>² between 1.3 and 2.2 in level flight; decorrelation between 0.4 and 1.2 times λ/2L.
4. Symmetry: an echo from the left equals the one from the right with roll reversed. A bank of 60° must change the side view.
5. Order: C-130 > UH-60 > F-16 in median; F-117 the least; every median within 10 dB of its class.
6. Rotor: count and length of the flashes over one second against section 6. A helicopter that hovers is seen in some scans only.
7. Reader: roll and pitch kept when a line leaves them empty, or has 3 or 5 fields; `size_of::<Sample>() == 40`.
8. Chaff: monotonic growth then decay, drift equal to wind x time, no echo in VHF.
9. Speed: 100 aircraft x 10 radars x 30 looks under 10 ms (30 000 looks x 165 ns = 5 ms).
