# Published parameters of the radars of `radars.ron` — second pass, read at source

**Corrected since, in `crates/wave/data/radars.ron`, which is right where they differ:** the Roland radar of DCS is a separate one against low flights, not that of the launcher: it keeps 19 NM and turns in 2.4 s.
**What changed.** radartutorial.eu, ausairpower.net, itu.int, ll.mit.edu and lockheedmartin.com could now be opened; their pages were fetched and read. Other hosts (Wikipedia, GlobalSecurity, FAA, FAS...) still were not: their values keep the mark "extract", read only in a search engine's extract. Public pages only.

Status: **read** = seen on the page itself. **corrected** = old value, new value. **not on page** = the page does not say it. **extract** = search extract only.
**ITU** = read in an ITU recommendation, whose tables never name a radar: the identification is my deduction, from power, pulses, antenna and platform. "nf" = not found anywhere public that I read.
Rules for derived values: gain = 26000 / (azimuth x elevation), or 4 pi A eff / lambda^2; beam = 65 lambda / D.
## 1. Corrections to the first report
| # | Radar | Before | Now | Source |
|---|---|---|---|---|
| 1 | 40B6MD | "0.02 m2 at 90-120 km" as one claim; I called the 1 m2 of radars.ron 50 times too big | The maker's table lists range and echo as **separate limits**. The budget gives 46 km on 0.02 m2 and **122 km on 1 m2**: radars.ron (65 nmi on 1 m2) is right. Contradiction withdrawn | [APA-C] |
| 2 | 40B6MD | turn 5 s, noise 5 dB (assumed) | **3 s (20 rpm)**; noise "no more than 12", as a ratio: 10.8 dB; Pfa 1e-8 to 1e-9, Pd > 0.5; error 2 km rms, 10-20 minutes | [APA-C] |
| 3 | 1L13 | error 200 m, 0.5 deg; 60/270/360 km; "380 km on 1 m2, absurd" | those were the **Nebo-SVU's**. 1L13-3: **400 m, 0.67 deg; 50 km at 500 m, 250 km at 10 km, 330 km at 27 km**, fighter; up to 30 deg | [APA-S] |
| 4 | 19J6 | 2.5 MW peak; beam 0.45 deg | **350 kW, 3.2 kW average** (the 2.5 MW stands in one APA table, "0.35 for ST-68UM"); 0.45 deg is the accuracy, **the beam is 6.5 deg**, which can only be elevation: 4 x 6.5 fills the 28 deg | [RT-19], [RT-36] |
| 5 | 19J6 | range at altitude: 150 km instrumented | **175 km (94.5 nmi)** at medium and high altitude, 0.1 m2 at 46 km at 300 ft. The 100 nmi of radars.ron is fine: withdrawn | [APA-A] |
| 6 | 64H6 | "Kopp quotes also 70 m, 12-15 min", "peak power undisclosed" | both are said of **another radar**, 9S19 High Screen. 64N6E: 200 m, 30 min, 35 min. Its power is simply not given | [APA-A] |
| 7 | 64H6 | elevation cover unknown | 0-13.4 deg in regular search, 55 in track, 75 in special sector | [APA-A] |
| 8 | 1S91 | beam over 15 deg; "25 kW" doubtful | lifted through **20 deg**, stacked feeds; 25 kW belongs to 1S31, the tracker | [APA-E], [RT-1S] |
| 9 | FPS-117 | gain 34.5 dB (derived), noise 3 dB; "too good to be true" | ITU system 5: **38.5 dBi, 2.2 x 2.0 deg, 2.6 dB**, horizontal, 2 x 51.2 + 2 x 409.6 us, 240-748 Hz. The budget now closes at 7.9 to 11.3 dB | [I1463] |
| 10 | E-3 | power, gain, noise: nf | ITU airborne system at 3.1-3.7 GHz: slotted array above the airframe, 9000 m, 10 s: **1 MW peak, 1.25 us, 40 dBi, 1.2 x 6.0 deg, 3 dB**, horizontal | [I1465] |
| 11 | SPN-43 | 850 kW / 860 W; gain, beam, pulse nf | **1 MW / 1 kW, 0.95 us, 1.5 deg, 15 rpm**; ITU: 32 dBi, 4.4 deg then cosec2 to 30, 4.8 dB, 46 m | [RT-43], [I1465] |
| 12 | SPS-48E | elevation energy unknown, gain 40 dB (derived) | ITU radar 2: nine 3 us pulses = nine beams over 5 deg; **2200 kW up to 5 deg, 600 kW to 21, 60 kW above**; 38.5 dBi, horizontal | [I1460] |
| 13 | SPY-1 | noise 4.4 dB (an estimate) | ITU: 5.0 dB, vertical, up to 6.4 MW, 152-6000 Hz, 20 m above the sea | [I1465] |
| 14 | ITU "radar C" | an extract called it a magnetron | solid state; the magnetron is radar D | [I1464] |
| 15 | ASR-9 | polarisation nf; resolution 150 m | vertical, right-hand circular in rain; 450 ft (137 m); high beam received under ~15 nmi, low beam beyond | [LL1], [RT-9] |
| 16 | MPQ-64 | 30 rpm | the antenna turns at **15 rpm**, back-to-back scan makes it 30: one look every 2 s | [RT-64], [TR] |
| 17 | E-2D | 10 s contradicted | 6 rpm: 10 s is right for the E-2D (12 s for the E-2C) | [RT-A9] |
| 18 | HQ-7 | Pd and accuracy nf | Pd 0.9 per turn at 18.5 km on 1 m2; bearing within 4 mrad (0.23 deg) | [APA-H] |

## 2. What was read, radar by radar
| Radar | Read at source | Extract only | Still not found |
|---|---|---|---|
| **ASR-9** | 2.7-2.9 GHz, 1.1 MW, 1.0 us (one report: 1.2), 1250/972 Hz, 8 + 10 pulses, 4.1 dB max, 34 dB (34.1 low, 33.6 high), 1.4 x 4.8 deg, 12.5 rpm [LL2], [LL1]; 60 nmi, 0-25 000 ft, Pd 0.9 on a small aircraft, 200 ft and 0.16 deg rms [LL3]; 1.3 MW, 325-1200 Hz [RT-9]: I keep Lincoln's | tower 17-77 ft; the 1 m2 Swerling 1 definition | |
| **ASR-11** | 25 kW, 2.1 kW average, 1 and 80 us, 1.41 deg, 12 rpm, 60 nmi, resolution 0.5 nmi [RT-11]; ITU C: 32.8 dBi, 1.45 x 4.8 deg, 2.7 dB, 1 and 89 us, chirp 2 MHz, 8 m [I1464] | | accuracy |
| **STAR 2000** | 15 or 28 kW, 1 and 75 us, 10 000 and 850-1150 Hz, 700 ft, 2.3 deg (doubtful: ASR-12, same class, 1.4) [RT-S]; 60/80/100 nmi, 15/12/10 rpm, linear/circular [ST] | | gain, noise, reference echo: not on page |
| **RSM 970 S** | > 27 dBi, 2.4 deg, 256 nmi, < 0.07 deg, < 30 m (Mode S 15 m), up to 2 kW [RS9] | | |
| **55G6** (55Zh6U) | VHF, 500 kW / 5 kW, 700 km, 500 m and 0.4 deg, 6 rpm; height antenna of 12 channels, digital beams [RT-55] | 300 km at 10 km, 400 km at 20 km; height 850 m at 200 km; 0-16 deg | pulse, PRF, beam: blank on page |
| **1L13** | 180-220 MHz, 140 kW, 300 Hz, 6 deg, 3 or 6 rpm [RT-1L]; row 3 above, 72 Yagis in 4 rows, Barker code, tilt 0 / 9 / 13 deg, digital MTI, 45-50 dB, horizontal (another APA caption says vertical) [APA-S] | | pulse length, height of antenna |
| **FPS-117** | 1215-1400 MHz, 20 kW, 100/800 us, 1100/250 Hz, 3.4 x 2.7 deg, 10-12 s, 463 km [RT-117]; row 9 [I1463] | 24.6 / 4.5 kW, **180 nmi on 1 m2 at Pd 0.8**, 50 m, 0.18 deg, 762 m: the fact sheet is no longer at its address (404), so not confirmed | |
| **E-3** | S band, 6 rpm, 400 km instrumented, 556 km after RSIP [RT-E3]; phase scan of the beam in elevation for height [APA-W]; row 10 | "more than 250 miles", FFT, brochure | accuracy; a range with an echo |
| **A-50** | S, 1 MW, klystron, coherent, 10 x 1.7 m, frequency scan, 400 km [RT-A50] | 230-300 km on fighters | average, PRF, turn, accuracy: blank |
| **KJ-2000** | 1200-1400 MHz, 470 km, three fixed arrays of 120 deg, pulse Doppler [RT-KJ]. Class values: ITU airborne L band with several panels (30 dBi, 2 x 20 deg, 14 us, 7 kHz, 158 kW, 3 dB), probably another aircraft [I1463] | 470 km "on fighters" | all else |
| **E-2C** | 400-450 MHz, 1 MW, 13 us, 300 Hz triple, 7 deg, 5 rpm, 350 nmi [RT-E2]; APS-125: 12.8 us, 298-303.5 Hz, **3.84 kW average**, 6.6 deg, 6 rpm [RT-125]; ITU 1: 22 dBi, 6 x 6-20 deg, 5 dB, horizontal [I1462] | | accuracy |
| **E-2D** | UHF, 6 rpm, 350 nmi, horizontal Yagis [RT-A9]; solid state, electronic scan on any 90 deg sector [LM9]; ITU 2: 2.5 MW, 30-100 us, 19 dBi, 7 deg, 3 dB [I1462] | | average power, accuracy |
| **64H6** | 2.9-3.3 GHz, 200 m, 0.5 deg, 6 or 12 rpm [RT-64N]; 12 s, 260 km on a MiG-21 (Kopp: 140-150 nmi on small fighters), rows 6-7, two faces of 2700 elements (3400 in another APA page), MTI on stored clutter [APA-A] | | peak and average power, pulse, PRF, beam |
| **40B6MD** | 1.4 kW, 1 or 6 deg, reflectors 2.8 m, bearing 1 deg, range cell 4 km, horizon-limited, sidelobes 25 dB, antenna 24 or 40 m up [APA-C], [APA-M] | | carrier frequency |
| **9S18M1** | (9S18M) F band, 2.5-4.5 kW, 160 km, 400 m, 130 m, 0.3 deg, 3-4.5 deg, 3-14 rpm, plain and chirped pulses in turn [RT-9S] | 85 km maximum, 35 km at 100 m | peak, pulse, PRF |
| **19J6** | 2.85-3.2 GHz, rows 4-5, 750/1500 Hz, 6/12 us, 600 m (UM 250 m), 80 m, 0.45 deg, 6/12 rpm, 3 hits [RT-19], [RT-36]; -20 to +30 deg, 48 dB [APA-A] | height 400 m | gain, azimuth beam |
| **P-19** | 830-882 MHz, > 300 kW, 2.1 us, 500/600 Hz, 4.5 deg, 350 m, 160 km, horizontal, 20 deg in antiphase [RT-19P]; its forerunner P-15: 270 W average, 200 km, 8 deg [RT-15] | 5 or 10 s | accuracy, noise |
| **1S91** | two channels of 600 kW, 2 kHz, 0.5 us, 1 deg, 15 then 20 rpm, sensitivity 1e-13 W, MTI [APA-E] | 75 km; 50 km on an F-4 | accuracy, gain |
| **Dog Ear** | C band, 75 km instrumented, analogue, reflector and horn [RT-80] | 5 s; 35 km tracking, 40 km | power, beam, PRF, accuracy: blank |
| **MPQ-50** | (its forerunner MPQ-35) 1250-1350 MHz, 450 kW, **1 kW average**, 3 us, 667/800 Hz, 100 km, 20 rpm, 6.7 x 1.4 m [RT-35]; the MPQ-50 card says "C band, 1 kW peak" [RT-50]: C is NATO's 0.5-1 GHz and 1 kW the average, I keep the MPQ-35's | 104 / 79 km on 3 / 1 m2 | gain, accuracy, noise |
| **MPQ-55** | 400 W, 70 km, J band, 20 rpm, in step with the PAR [RT-C] | 69 / 63 km on 3 m2 | antenna, accuracy |
| **MPQ-53** | 0.4-50 us, 10 kW peak, 3-170 km, 90 / 120 deg, 2.44 m, 5161 elements, beams and rates by task [RT-53]; MPQ-65: 100 km, a second tube [RT-65] | | average power, noise |
| **MPQ-64** | X, 75 km (first version 40, "+80 %"), -10 to 55 deg, search sector 22 deg, IFF AN/TPX-56 [TR], [RT-64] | 120 km for F1 | power, beam, accuracy. ITU G3 (X band on a trailer: 31 kW, 1 us, 42 dBi) looks alike, weak |
| **Roland** | card of the vehicle: 10 kW, 0.4 us, 5 kHz, 16 km, "J band" [RT-R]. J is the band of the tracker, so these may not be the search radar's; yet they close its budget exactly | 1-2 GHz, 1 s, 1.5-16.5 km, 2 x 1 m | which radar the card means |
| **HQ-7** | 1 m2, 35-440 m/s, 0-3000 m, 18.5 km, 1 s, two stacked beams, 60 dB, S band; FM-90: planar, 11 rows x 26 columns, scan in elevation [APA-H], [RT-CR] | FM-90 25 km | power, beam, PRF |
| **SPS-48E** | 2.9-3.1 GHz, 2.2 MW / 35 kW, 9 or 27 us, 330-2250 Hz, 1.5 x 1.6 deg, 475 m, 400 km, 15 rpm [RT-48]; row 12, 0-45 deg, 4 or 8 s [I1460] | up to 65 deg; 1/6 deg, 210 m | noise |
| **SPS-49** | 850-942 MHz, 280 or 360 kW, 12 or 13 kW, 3.3-3.4 deg, 0.16 nmi, 0.03 nmi, 0.5 deg, 6/12 rpm [RT-49] | 28.5 dB, 11 deg, cosec2 to 30 | noise |
| **SPY-1** | 4-6 MW, 58 kW, 1.7 deg, 320 km instrumented, 3.65 m faces [RT-SP]; row 13: 42 dBi, 1.7 x 1.7 | "golf ball" at 165 km | accuracy |

## 3. Conflicts of band and beam
- **1S91: take C band, 6 GHz.** radartutorial (C) and GlobalSecurity (G/H, which is 4-8 GHz) agree; APA alone says "lower X" for both radars of the vehicle. The budget closes either way (13.5 or 10.5 dB).
- **9S18M1: take S band, 3.3 GHz.** Both radartutorial cards say F band. The X of the game databases does not fit: an antenna of 3.6 x 1.8 m (extract) gives 1.6 x 3.3 deg at 3.3 GHz but 0.5 x 1.1 deg at 10 GHz, and 3-4.5 deg is published. The S-band figure is itself narrower in azimuth than published.
- **40B6MD: not settled; take X, 9 GHz.** The maker's table prints one Cyrillic and one Latin letter ("С / S"), readable as C or S; Kopp's text says "unspecified"; radartutorial says I / X. Physics: a 2.8 m reflector gives 2.3 deg at 3 GHz, 1.3 at 5.5, 0.8 at 9; the 1 deg published excludes S. C near 6-8 GHz is as possible as X.
- **40B6MD beam: both 1 and 6 deg exist**, selectable. The same table limits elevation to "up to 1 deg" in vertical and "up to 2 deg" in horizontal polarisation. Use 1 deg for search on the horizon: with 6 deg the budget gives 50 km at most on 1 m2 at 12 dB of loss. No height, nothing above ~6 deg.

## 4. Data table
Marks: **p** published, read at source; **u** ITU table, radar identified by deduction; **s** published, search extract only; **d** derived; **a** assumed; **?** the source may mean another radar. Also as `radars_data.tsv` beside this file. SNR losses: section 5.
**Transmitter and antenna**
| radar | freq GHz | peak kW | average W | pulse us | compression | PRF Hz | gain dBi | beam az deg | beam el deg | vertical shape | polarisation |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Approach (ASR-9) | 2.8 p | 1100 p | 1180 d | 1.0 p | none p | 1250/972, 10+8 pulses p | 34 p | 1.4 p | 4.8 p | cosec2 to 30 u; low beam sends, high beam receives under 15 nmi p | V, circular in rain p |
| Approach, secondary (RSM 970 S) | 1.03/1.09 p | 2 p | - | by mode p | - | a: 150 | 27 p | 2.4 p | cosec, large vertical aperture a | sharp foot a | V a |
| 55G6 | 0.2 a | 500 p | 5000 p | 50 a | 30 a | 200 a | 26 d | 4 d | 16 s | fan with ground lobes; separate height array of 12 rows p | H a |
| 1L13 | 0.2 p | 140 p | 840 d | 20 a | 13, Barker p (length a) | 300 p | 25 d | 6 p | 14 d | fan with ground lobes, tilt 0, 9 or 13 p | H p (one caption says V) |
| FPS-117 | 1.3 p | 25 u | 4500 s | 51.2 and 409.6 u | 64 and 256 u | 240-748 u | 38.5 u | 2.2 u (3.4 p) | 2.0 u (2.7 p) | pencil | H u |
| E-3A | 3.3 u | 1000 u | 2500 d | 1.25 u | under 10 u | 2000 u | 40 u | 1.2 u | 6.0 u | pencil, sidelobes low | H u |
| A-50 | 3.0 a | 1000 p | 3000 d | a: 5 | a: 10 | a: 20000 | 40 d | 0.75 d | 4 d | pencil, frequency scan p | H a |
| KJ-2000 | 1.3 p | 150 u | 10000 a | 14 u | 28 u | 7000 u | 30 u | 2 u | 20 u | fan in elevation u | V u |
| E-2C | 0.43 p | 1000 p | 3900 d | 13 p | a: 5 | 300, triple p | 22 u | 7 p | 6-20 u | fan | H u |
| E-2D | 0.43 p | 2500 u | 7500 a | 30-100 u | linear FM u | up to 3000 u | 19 u | 7 u | up to 60 u | fan | H p |
| 64H6 | 3.1 p | nf | 3000 d | nf; 50 a | a: 50 | a: 500 | 40 d | 1.6 d | 1.6 d | pencil | nf; a: V |
| 40B6MD | 9 a | 1.4 p | 1400 p | continuous p | FM p | - | 44 d | 1 p | 1 or 6 p | pencil just above the horizon | V or H p |
| 9S18M1 | 3.3 a | nf | 3500 p | nf; 10 a | linear FM and plain pulse, alternating p | a: 1000 | 33 d | 3 p | 4.5 p | pencil | nf; a: H |
| 19J6 | 3.0 p | 350 p | 3200 p | 6 or 12 p | a: 10 | 750 or 1500 p | 35 d | 1.2 a | 6.5 p | 4 overlapped beams by frequency p, 28 in all | nf; a: H |
| P-19 | 0.856 p | 300 p | 350 d | 2.1 p | none a | 500 or 600 p | 28 d | 4.5 p | 10 d | fan; in phase = low, antiphase up to 20 p | H p |
| 1S91 | 6 a | 600 p | 600 d per channel | 0.5 p | none a | 2000 p | 31 d | 1 p | 20 p | stacked feeds p | nf; a: H |
| Dog Ear | 5 a | nf | 400 d | nf; 1 a | a: none | a: 3000 | 25 d | 4 d | 20 d | fan, reflector and horn p | nf; a: H |
| Hawk sr (MPQ-50) | 1.3 p | 450 p | 1000 p | 3 p | none a | 667/800 p | 29 d | 2.2 d | 10 d | cosec2 s | nf; a: H |
| Hawk cwar (MPQ-55) | 10 s | 0.4 p | 400 p | continuous p | FM s | - | 36 a | 1.5 a | 4 a | narrow fan, low | nf; a: H |
| Patriot (MPQ-53) | 5.5 a | 10 p, not credible; 100 a | 10000 a | 0.4, 1.3, 2, 2.7, 50 p | a: 50 | a: 2000 | 40 d | 1.45 d | 1.45 d | pencil | nf; a: V |
| NASAMS (MPQ-64F1) | 9.5 a | 31 u? | 465 u? | 1 u? | none u? | 7690-14700 u? | 40 a | 1.7 u? | 1.7 a | pencil | linear u? |
| Roland (MPDR-16) | 1.4 a | 10 p? | 20 p? | 0.4 p? | none p? | 5000 p? | 25 d | 7 d | 14 d | fan | nf; a: H |
| HQ-7 (Mirador IV) | 3 p (band) | nf | 300 d | nf; 1 a | a: none | a: 7000 | 29 d | 3 d | 10 d each | two stacked beams p | nf; a: H |
| Carrier 3D (SPS-48E) | 3.0 p | 2200 p | 35000 p | 27 = 9 x 3 u | none, 9 in chirp mode u | 330-2250 p | 38.5 u | 1.5 p | 1.6 p | pencils: 9 at once cover 5 deg u | H u |
| Carrier 2D (SPS-49) | 0.9 p | 360 p | 13000 p | 125 s, 2 p | a: 80 | 280/800/1000 p | 28.5 s | 3.4 p | 11 s | cosec2 to 30 s | H a |
| Carrier approach (SPN-43) | 3.6 p | 1000 p | 1000 p | 0.95 p | none p | 1000 p | 32 u | 1.5 p | 4.4 u | cosec2 to 30 u p | H or circular p |
| SPY-1 | 3.3 u | 4000-6400 u p | 58000 p | 6.4, 12.7, 25, 51 u s | 64-512 u | 152-6000 u | 42 u | 1.7 p | 1.7 p | pencil | V u |

**Scan, receiver, performance**
| radar | turn s | scan and elevation cover | processing | noise dB | reference: m2, Pd, km | loss dB | error range m | error az deg | error height | resolution m; deg | antenna m |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Approach (ASR-9) | 4.8 p | fan, turning; -2 a to 30 u | MTD, clutter map p | 4.1 p | 1, 0.9, 111 p | 6.0 d (9.3 at Pd 0.8) | 61 p | 0.16 p | none | 137 p; 1.4 p | 8 u |
| Approach, secondary (RSM 970 S) | 4.8 a | fan, monopulse | Mode S p | - | 256 nmi p | - | 30 p | 0.07 p | Mode C | 15 p; 2.4 p | with the primary |
| 55G6 | 10 p | fan 0-16 s (UE); height by digital beams p | digital, compression p | 5 a | 2.5 a, 0.5 a, 400 s | 16.3 d | 500 p | 0.4 p | 850 m at 200 km s | 500 a; 4 d | 15 a |
| 1L13 | 10 or 20 p | fan, up to 30 p | digital MTI, 45 dB p | 5 a | 2.5 a, 0.5 a, 250 at 10 km p | 16.1 d | 400 p | 0.67 p | none p | 600 a; 6 p | 10 a |
| FPS-117 | 12 p | mechanical, pencil in elevation -6 to 20 u | MTD type a | 2.6 u | 1 s, 0.8 s, 333 s | 11.3 d, half of the energy in 3 low beams | 50 s | 0.18 s | 762 m at 250 km s | 190 d; 2.2 u | 20 a |
| E-3A | 10 p | mechanical, phase scan in elevation +-60 u p | pulse Doppler a, high PRF s | 3 u | 5 a, 0.5 a, 400 a | 16.5 d | 150 a | 0.15 a | 400 ft a | 300 a; 1.2 u | flies at 9000 u |
| A-50 | 10 a | mechanical, frequency scan in elevation p | coherent, klystron p; pulse Doppler a | 4 a | 3 a, 0.5 a, 230 s | 17.1 d | 200 a | 0.2 a | 700 ft a | 400 a; 0.75 d | flies |
| KJ-2000 | 10 a (frame) | 3 fixed faces of 120 deg p | pulse Doppler p | 3 u | 5 a, 0.5 a, 400 s | 12.8 d | 150 a | 0.18 a | 500 ft a | 300 a; 2 u | flies |
| E-2C | 12 p | mechanical fan, monopulse in azimuth s | AMTI p | 5 u | 5 a, 0.5 a, 300 a | 11.7 d | 200 a | 0.7 a | 1000 ft a | 400 a; 7 p | flies |
| E-2D | 10 p | mechanical, or electronic on 90 deg p | space-time adaptive a | 3 u | 5 a, 0.5 a, 350 a | a: 12 | 100 a | 0.5 a | 1000 ft a | 300 a; 7 u | flies |
| 64H6 | 12 p | turning, two faces, scan 0-13.4 in search, 55 in track, 75 in sector p | MTI on clutter map p | 4 a | 3 a, 0.5 a, 260 p | 18.3 d | 200 p | 0.5 p | 35 min p | 200 a; 1.6 d | 5 a |
| 40B6MD | 3 p | turning, no scan in elevation p | Doppler, FMCW, 100 dB of chaff p | 10.8 p (12 as a ratio) | 1 d, 0.5 p, 120 p | 12.3 d (Pfa 1e-8 p) | 2000 p | 0.25 p | none | 4000 p; 1 p | 24 or 40 p |
| 9S18M1 | 6 a (4.3-20 p) | turning, electronic in elevation 0-40 a | coherent MTI a | 5 a | 2 a, 0.5 a, 85 s | 16.9 d | 130 p | 0.3 p | 800 ft a | 400 p; 3 p | 5 a |
| 19J6 | 10 or 5 p | turning, 4 beams, -20 to 30 p | digital MTI p, 48 dB p | 5 a | 2 a, 0.5 a, 175 p | 11.2 d | 80 p | 0.45 p | 400 m s | 600 p (UM: 250); 1.2 a | 6 a, 23 on mast p |
| P-19 | 10 or 5 s | fan | pseudo-coherent MTI, magnetron p | 6 a | 2.5 a, 0.5 a, 160 p | 10.5 d | 250 a | 0.7 a | none | 350 p; 4.5 p | 5 a |
| 1S91 | 4 or 3 p | turning, stacked, up to 20 p | coherent, two MTI channels p | 9 a | 6 a, 0.5 a, 50 s | 13.5 d | 120 a | 0.25 a | rough p | 75 d; 1 p | 3 a |
| Dog Ear | 5 s | fan, up to 30 s | analogue MTI p a | 7 a | 2 a, 0.5 a, 35 s | 11.7 d | 150 a | 0.5 a | none | 150 d; 4 d | 4 a |
| Hawk sr (MPQ-50) | 3 p | fan | digital MTI s | 5 a | 3 s, 0.5 a, 104 s | 15.6 d | 120 a | 0.3 a | none | 450 d; 2.2 d | 4 a |
| Hawk cwar (MPQ-55) | 3 p | turns with the PAR p | Doppler p | 9 a | 3 s, 0.5 a, 69 s | 9.7 d | 300 a | 0.25 a | none | nf; 1.5 a | 4 a |
| Patriot (MPQ-53) | no turn; 4 s frame a | fixed face: search 90, track 120 p; 0-82 a | pulse Doppler a | 4 a | 1 a, 0.5 a, 160 a | 15.2 d | 60 a | 0.1 a | 300 ft a | 100 a; 1.45 d | 4 a |
| NASAMS (MPQ-64F1) | 2 p (15 rpm and back scan p) | turning, phase and frequency scan; 22 deg sector in -10 to 55 p | range-gated pulse Doppler p | 5 a | 2 a, 0.5 a, 40 p | 18.1 d | 60 a | 0.2 a | 400 ft a | 150 d; 1.7 u? | 4 a |
| Roland (MPDR-16) | 1 s | fan | pulse Doppler s | 5 a | 1 a, 0.8 a, 16.5 s | 11.6 d | 60 a | 0.7 a | none | 60 d; 7 d | 3 a |
| HQ-7 (Mirador IV) | 1 p | turning, two beams | coherent pulse Doppler, 60 dB, 35-440 m/s p | 5 a | 1 p, 0.9 p, 18.5 p | 16.9 d | 60 a | 0.23 p | rough a | 150 a; 3 d | 3 a |
| Carrier 3D (SPS-48E) | 4 p | turning, frequency scan 0-45 u (65 s); peak 2200 kW to 5 deg, 600 to 21, 60 above u | MTI of 3-4 pulses u; Doppler a | 4 a | 3 a, 0.5 a, 370 a | 6.6 d; 18.6 in burn-through | 120 a | 0.17 s | 210 m s | 475 p; 1.5 p | 45 a |
| Carrier 2D (SPS-49) | 10 or 5 p | fan | digital MTI, then Doppler p | 4 a | 3 a, 0.5 a, 463 a | 10.6 d | 55 p | 0.5 p | none | 300 p; 3.4 p | 45 a |
| Carrier approach (SPN-43) | 4 p | fan, up to 30 000 ft p | coherent on receive MTI p u | 4.8 u | 1 a, 0.5 a, 93 p | 10.1 d | 100 a | 0.3 a | none | 142 d; 1.5 p | 46 u |
| SPY-1 | no turn; 10 s hemisphere a, 4 s horizon a | 4 fixed faces p; to 90 u | MTI and pulse Doppler a | 5 u | 1 a, 0.5 a, 315 a | 15.6 d | 60 a | 0.1 a | 300 ft a | 30 a; 1.7 p | 20 u |

Reading it: the loss is the one that makes the radar equation true at the reference, for the average power given. Where the power is d, only the sum (power - loss) means something: use 12 dB and scale the power down by the same amount. The E-3's 2500 W is 1 MW x 1.25 us x 2 kHz; the same ITU table also prints a duty cycle of 5 % (50 kW), which does not fit its own pulse and rate unless the rate is 40 kHz, a true high-PRF mode.
## 5. Budget check, corrected values
Script `budget2.py`. Swerling 1, pulses summed coherently, Pfa 1e-6. Losses of 8 to 16 dB are normal, under 6 too good, over 20 set by something else than power.
| Radar, case | Loss dB | Range at 12 dB | Verdict |
|---|---|---|---|
| ASR-9, 1 m2, 111 km, Pd 0.9 / 0.8 | 6.0 / 9.3 | 78 / 95 km | sound. Cross-check: Lincoln says that 0.5 dB costs "roughly 2 nmi" on 1 m2, so the range is ~68 nmi; at Pd 0.5 that needs 12.0 dB |
| ASR-11 / STAR 2000, 1 m2, 111 km, Pd 0.8 | 11.0 / 12.4 | 105 / 113 km | sound |
| 55G6, 2.5 m2, 400 km | 16.3 | 511 km | sound |
| 1L13, 2.5 m2, 250 km, pulse of 6 / 20 / 40 us | 10.9 / 16.1 / 19.1 | 234 / 316 / 376 km | sound: a coded pulse of 6 to 20 us |
| FPS-117, 1 m2, 333 km, Pd 0.8, even / low beams favoured | 7.9 / 11.3 | 264 / 320 km | sound (was 2.8) |
| E-3, 5 m2, 400 km, 2.5 / 10 / 50 kW | 16.5 / 22.5 / 29.5 | 519 / 733 / 1097 km | sound at 2.5 kW; range is the horizon (391 km to the sea from 9000 m) |
| A-50, 3 m2, 230 km, 3 kW | 17.1 | 308 km | power derived |
| E-2C, 5 m2, 300 km | 11.7 | 295 km | sound, reference assumed |
| 64H6, 3 m2, 260 km, 3 kW, 13.4 deg | 18.3 | 374 km | 0.7 to 1.5 kW is enough |
| 40B6MD, 1 deg: 0.02 m2 at 90 km / 1 m2 at 120 km | **0.3** / 12.3 | 46 / 122 km | the first is **not credible** as one claim; the second is sound |
| 40B6MD, 6 deg: same | **-15** / **-3** | 19 / 50 km | impossible |
| 9S18M1, 2 m2, 85 km | 16.9 | 112 km | sound |
| 19J6, 0.1 m2 at 46 km / 2 m2 at 175 km | 21.4 / 11.2 | 79 / 167 km | low one set by horizon and clutter; high one sound |
| P-19, 2.5 m2, 160 km | 10.5 | 147 km | sound |
| 1S91, 6 m2, 50 km | 13.5 | 55 km | sound |
| MPQ-50, 3 m2, 104 km | 15.6 | 128 km | sound |
| MPQ-55, 3 m2, 69 km, beam 1.5 x 10 / 1.5 x 4 deg | **1.7** / 9.7 | 38 / 60 km | needs a narrow vertical beam, unpublished |
| MPQ-53, 1 m2: 1 kW at 100 km / 10 kW at 160 km | 13.3 / 15.2 | 108 / 192 km | 10 kW peak at 10 % duty (assumed) means 1 kW average: right for the 100 km published for the MPQ-65, **too weak for 160 km** |
| MPQ-64, class power 465 W, 2 m2, 40 / 75 km | 18.1 / 7.2 | 57 km | sound for 40, tight for 75 |
| Roland, 20 W, 1 m2, 16.5 km, Pd 0.8 | 11.6 | 16 km | sound with the card's values |
| HQ-7, 300 W, 1 m2, 18.5 km, Pd 0.9 | 16.9 | 25 km | power derived |
| SPS-48E, 3 m2, 370 km, normal / burn-through | 6.6 / 18.6 | 271 / 540 km | sound, the beam group shares 27 us |
| SPS-49, 3 m2, 463 km | 10.6 | 427 km | sound |
| SPN-43, 1 m2, 93 km, Pd 0.5 | 10.1 | 83 km | sound |
| SPY-1, 1 m2, 315 km, hemisphere in 10 s | 15.6 | 387 km | sound; elevation gain of 42 dBi is 2.5 dB above what 1.7 deg gives |

For the model: put the energy of 3D radars low (SPS-48E's 2200 / 600 / 60 kW is a published example); VHF needs ground reflection (up to 12 dB at a lobe peak, and nulls); check low-altitude ranges against the horizon, not against power.
## 6. radars.ron against published values, updated
| Radar | radars.ron | Published | Weight |
|---|---|---|---|
| Approach | 50 m, 0.08 deg; mast 25 m | primary 61 m, 0.16 deg; right only for the secondary radar (30 m, 0.07 deg). Mast 5-23 m | clear for a primary-only echo |
| Approach | 60 nmi on 2 m2 | 60 nmi on ~1 m2, so 71 nmi on 2 m2 | clear |
| 55G6 | no altitude; 150 m, 0.2 deg; up to 30 deg | 3D radar; 500 m, 0.4 deg; 16 deg | **strong** |
| 1L13 | 200 m, 0.25 deg; resolution 3 deg | 400 m, 0.67 deg; beam 6 deg | **strong** (2.7 times) |
| 1L13 | 160 nmi (296 km) on 5 m2 | 250 km at 10 km, 330 km at 27 km | fair, depends on altitude |
| FPS-117 | resolution 1.8 deg; 100 m, 1500 ft | 2.2 or 3.4 deg; 50 m, 2500 ft at 250 km | slight |
| E-3A | resolution 1.0 deg | beam 1.2 deg | agrees |
| A-50 | 398 km on 4 m2 | 230-300 km on fighters; 400 km is instrumented | clear |
| KJ-2000 | turns | three fixed arrays | **strong** |
| E-2C / E-2D | 10 s; 1.5 deg | 12 s / 10 s; beam 7 deg | **strong** for the beam |
| 64H6 | 296 km on 2 m2; 100 m, 0.15 deg; up to 27 deg | 260 km on a MiG-21; 200 m, 0.5 deg; 13.4 deg in search | clear |
| 40B6MD | up to 30 deg; 250 m; 100 m, 0.15 deg; 5 s | beam 1 or 6 deg; 4 km; 2 km, 0.17-0.33 deg; 3 s | **strong**; the range agrees |
| 9S18M1 | 1.5 deg, 300 m; 0.2 deg; 102 km | 3-4.5 deg, 400 m; 0.3 deg; 85 km | clear |
| 19J6 | 350 m; 0.2 deg | 600 m (UM 250); 0.45 deg; range agrees | clear |
| P-19 | 6 s; 30 deg; 500 m, 3 deg | 5 or 10 s; 20 deg; 350 m, 4.5 deg | clear |
| 1S91 | 70 km on 2 m2; up to 40 deg | 50 km on an F-4; 20 deg | clear |
| Dog Ear | 4 s | 5 s | slight |
| Hawk cwar | 38 nmi on 2 m2 | 34 nmi scaled | slight |
| MPQ-53 | turns in 4 s | fixed, 90 deg in search | **strong** |
| MPQ-64 | 2.4 s; from -2 deg | 2 s; from -10 deg | slight |
| Roland | 35 km; 2.4 s; 2 deg; no transponder | 16.5 km; 1 s; ~7 deg (derived); Mk XII interrogator | **strong** |
| HQ-7 | 30 km on 2 m2; 2.4 s; 40 kt; 0.25 deg | 22 km scaled; 1 s; 68 kt; 0.23 deg (agrees). FM-90: 25 km | **strong** for range and turn |
| Carriers | one radar, 4.8 s | three: 4 s, 5 or 10 s, 4 s | clear |

The test of `model.rs` asks for `turn_s > 4 x TICK_S` = 1.6 s: Roland and HQ-7, at 1 s, cannot be entered as they are.
## 7. Still not found
E-3 accuracy and any range with a stated echo; A-50 average power, PRF, turn, accuracy; KJ-2000 nearly all; 64H6 power, pulse, PRF; MPQ-53 average power; MPQ-64, Dog Ear, HQ-7 power and beam; which radar the Roland card describes; 40B6MD carrier; noise figures outside the ITU, ASR-9 and 76N6. Which DCS ship carries which radar was not studied. The FPS-117 fact sheet has left Lockheed's site: 180 nmi on 1 m2, the best reference point of all, rests on a search extract.
## 8. Sources (https:// unless said)
- LL1 ll.mit.edu/sites/default/files/publication/doc/2018-12/Saia_1997_ATC-259_WW-15318.pdf · LL2 archive.ll.mit.edu/publications/journal/pdf/vol02_no3/2.3.11.windshearASR.pdf, and ATC-140, ATC-165, ATC-328 on the same site (which report gives which figure: check)
- LL3 ll.mit.edu/sites/default/files/publication/doc/advances-primary-radar-technology-stone-ja-6398.pdf · DT1 1 m2 Swerling 1 study: among apps.dtic.mil ADA072691, ADA061798, AD0830876, ADA142417 (extract did not say which)
- FAA faa.gov/air_traffic/technology/asr-11 · I1464 itu.int/dms_pubrec/itu-r/rec/m/R-REC-M.1464-1-200306-S!!PDF-E.pdf
- W9 en.wikipedia.org/wiki/ASR-9 · W11 .../ASR-11 · W117 .../AN/FPS-117 · WE3 .../Boeing_E-3_Sentry · WA50 .../Beriev_A-50 · WKJ .../KJ-2000 · W9D .../AN/APY-9 · WBK .../Buk_missile_system · WKU .../2K12_Kub · WPP .../PPRU-1 · WH .../MIM-23_Hawk · WHQ .../HQ-7 · W48 .../AN/SPS-48 · W49 .../AN/SPS-49 · W1 .../AN/SPY-1 · WP19 .../P-19_radar · WRU .../Russian_air_surveillance_radars · WDE de.wikipedia.org/wiki/ST-68U · WPL pl.wikipedia.org/wiki/36D6 · WSR sr.wikipedia.org (P-19)
- radartutorial.eu/19.kartei/ + RT-9 03.atc/karte003.de.html · RT-S 03.atc/en/karte014.en.html · ST 03.atc/pubs/1._star_2000_datasheet.pdf (Thales) · RT-55 02.surv/karte039.de.html · RT-1L 11.ancient3/karte071.en.html · RT-117 02.surv/karte007.en.html · RT-E3 08.airborne/karte094.en.html · RT-A50 08.airborne2/karte021.en.html · RT-KJ 08.airborne2/karte003.en.html · RT-E2 08.airborne/karte086.en.html · RT-9S 02.surv/karte093.en.html · RT-19 11.ancient/karte059.en.html · RT-19P 11.ancient/en/karte050.en.html · RT-1S 06.missile/karte011.en.html · RT-80 11.ancient9/en/karte029.en.html · RT-53 06.missile/karte003.en.html · TR 04.battle/pubs/mpq_64.pdf (maker's brochure)
- LM sustainability.lockheedmartin.com/content/dam/lockheed-martin/rms/documents/ground-based-air-surveillance-radars/FPS-117-fact-sheet.pdf · KO kongsberg.com/what-we-do/defence-and-security/integrated-air-and-missile-defence/raytheon-sentinel-radar/ · AF af.mil/About-Us/Fact-Sheets/Display/Article/104504/e-3-sentry/
- ausairpower.net/ + APA-L APA-Rus-Low-Band-Radars.html · APA-S APA-Nebo-SVU-Analysis.html · APA-A APA-Acquisition-GCI.html · APA-C clamshell.html · APA-M APA-40V6M-Mast-System.html · APA-K APA-2K12-Kvadrat.html · APA-H APA-HQ-7-Crotale.html
- globalsecurity.org/military/ + GS-55 world/russia/nebo.htm · GS-1L world/russia/nebo-svu.htm · GS-C world/russia/clam-shell.htm · GS-R world/russia/radar-rus.htm · GS-KJ world/china/kj-2000.htm · GS-CR world/europe/crotale-specs.htm · GS-S systems/ground/an-mpq-64.htm · GS49 systems/ship/systems/an-sps-49.htm · NT library/policy/navy/nrtc/14099_ch2.pdf · GS-P globalsecurity.org/space/systems/patriot-comp.htm
- RS redstar.gr/en/other/others-systems/nebo-ue-3-d-vhf-surveillance-radar.html · ML mostlymissiledefense.com/2012/08/03/ballistic-missile-defense-the-aegis-spy-1-radar-august-3-2012/ and /2012/10/23/438/ · CS missilethreat.csis.org/defsys/an-spy-1-radar/ · UN news.usni.org/2014/06/09/u-s-navys-secret-counter-stealth-weapon-hiding-plain-sight
- MP militaryperiscope.com (Dog Ear, overview) · MP2 same (MPDR-16) · AY armyrecognition.com (Crotale) · AT army-technology.com/projects/patriot/ · AW aviationweek.com/defense/program-dossier-e-3-sentry · BR scribd.com/doc/203858083/Awacs (copy of a brochure) · SM globalspec.com/reference/65952/203279 (Stimson) · JN janes.com (KJ-3000 article) · KA key.aero (A-50) · SP sputniknews.com 2016-06-27
- TB radiosets.tpub.com/TB-43-0133/TB-43-01330134.htm · FAS43 man.fas.org/dod-101/sys/ship/weaps/an-spn-43.htm · SE group.sener (ATC catalogue, 2022) · EA everythingrf.com (Easat M10S) · RFE rfessentials.com (airport surveillance radar) · WT forum.warthunder.com (Roland)
- CM cmano-db.com/facility/39 · CM2 /1298 · CM3 /21 (game database) · AR armsnet.duckdns.org (anonymous database, much of it like radartutorial): weakest, replace first
- Added in this pass, radartutorial.eu/19.kartei/ + RT-11 03.atc/en/karte008.en.html · RS9 14.ssr/pubs/RSM970.pdf · RT-36 11.ancient/karte060.en.html · RT-15 11.ancient/en/karte048.en.html · RT-35 11.ancient3/karte078.en.html · RT-50 11.ancient/en/karte039.en.html · RT-C 11.ancient/en/karte036.en.html · RT-65 06.missile/en/karte007.en.html · RT-64 04.battle/en/karte011.en.html · RT-R 11.ancient/en/karte035.en.html · RT-CR 06.missile/en/karte008.en.html · RT-64N 06.missile/en/karte014.en.html · RT-48 07.naval/en/karte010.en.html · RT-49 07.naval/en/karte002.en.html · RT-43 07.naval/en/karte041.en.html · RT-SP 07.naval/en/karte003.en.html · RT-A9 08.airborne/en/karte083.en.html · RT-125 11.ancient6/en/karte023.en.html
- APA-E ausairpower.net/APA-Engagement-Fire-Control.html · APA-W ausairpower.net/aew-aesa.html · LM9 lockheedmartin.com/en-us/products/an-apy-9-radar.html
- itu.int/dms_pubrec/itu-r/rec/m/ + I1460 R-REC-M.1460-2-201502-I!!PDF-E.pdf (radar 2) · I1462 R-REC-M.1462-1-201901-I!!PDF-E.pdf (table 3) · I1463 R-REC-M.1463-3-201502-I!!PDF-E.pdf (systems 5 and 9) · I1465 R-REC-M.1465-4-202202-I!!PDF-E.pdf (ships S-A, S-B, airborne; heights in M.1465-0) · X band class M.1796-2 (G3)
