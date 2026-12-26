# Sparse I/Q: feasibility, measured on a prototype

Prototype: `proto-signal` (Rust, no dependency, f32, 2000 lines; `cargo run --release -- rng|pfa|pool|pd|doppler|clear|single|b|bearing|two|cost|shortcut|hour|full`).
Machine: 4 cores, Xeon 2.1 GHz, shared (load 14-18 during the runs): times are the best of several runs, and still pessimistic.

## 1. Recommendation
1. **Do it, with I/Q for every look.** A whole look (54 or 75 pulses x 32 cells, noise, clutter, filters, CFAR) costs 6-8 us without clutter and
   11-14 us with, AVX2, one thread. 360,000 looks: **3.7-4.2 s of processor** in all, so about 1 s on 4 free threads (computed); 2.85 s wall was measured with the
   machine overloaded. SSE2 alone doubles it and still fits. 30 s of replay (3000 looks): **31-34 ms on one thread**.
2. **Do not build the analytic shortcut as a speed measure.** It saves a third of the processor time (4.2 -> 2.7 s) and adds a second model to keep true.
   Keep only the cheap "surely no" cut (Pd < 1e-3: 42-45 % of the looks of our scene), and the formula itself as a **test oracle** and to
   explain a miss ("8 dB too weak", "in the blind speed").
3. **Noise and clutter are pure functions of (radar, turn, pulse, absolute cell)**, not of the look. Then order and threads do not matter, two overlapping patches
   agree, and the patch is *bit for bit* a window on the full raw video (checked: 2400 cells of 2400). This is the best property of the design: keep it.
4. **Raw video of one radar is cheap**: every cell of every pulse, 960 cells, noise + clutter + filters + CFAR: 49 ms per 4.8 s turn, 98 times real time on one thread.
5. Detection rule: **not "2 of 3" alone** (section 5): with two repetition rates and one beam per pair it is blind at the blind speeds of each. Add "1 interval far above".
6. CFAR of the modern radar: **censored** (forget the 3 greatest of 16), or two aircraft in trail 350-600 m apart hide each other. +1.5 to 2.9 us.
7. Two sets of filters per radar, chosen by the clutter map (clear ground / clutter): one set made for 40 dB of clutter loses 14 to 42 points of Pd over clear ground, except from 10 to 40 m/s.

## 2. What was simulated
| | A, modern approach | B, old early warning |
|---|---|---|
| wave, beam, turn | 0.107 m, 1.3 deg, 4.8 s | 1.5 m, 3 deg, 10 s |
| pulses | pairs of 10 at 1172 Hz and 8 at 912 Hz (ratio 9:7), 277 pairs per turn | 300 Hz, 25 per beam, fixed or 5-step stagger |
| cell | 115.75 m, pulse 150 m (noise of neighbours correlated 0.23) | 500 m |
| patch | 3 pairs = 54 pulses x 32 cells, 12 tested | 75 pulses x 32 cells, 12 tested |
| chain | 10 / 8 filters of best signal to clutter, clutter map for the zero filter, CFAR 16 cells + 2 guards a side, 2 of 3 | 3-pulse canceller, square law, sliding sum of 25, CFAR 16 |

All these radar values are plausible assumptions, not data of a real type. The 8/10 filters, the 16-cell CFAR window of about 1 NM and the clutter map are those of the ASR-9 (read in
a search summary of Lincoln Laboratory papers, the papers themselves were unreachable from here).

Clutter: scatterers every third of a beam, *the same at each turn* (hash of radar, azimuth, cell) plus 5 % that changes each turn, multiplied by the beam as it passes. The scan
modulation comes out by itself. The clutter map needs no memory: its average is computed from the same scatterers, so a jump gives what continuous play gives.
Target: phase and Doppler per pulse, beam shape, triangular pulse response. The draw of the fluctuation (Swerling 1) is one number per look.

## 3. Statistics against theory
**Generator** (2.5e8 complex samples): power 1.00002, power squared 1.99992 (2), P(power > 10) / theory 0.991 +- 0.010, correlations between pulses and between cells < 6e-5.

**False alarms, A**, per filter 1e-3 or 1e-4; "2 of 3" is per cell and patch of 6 intervals.
| CFAR | clutter | interval of 10, measured / 1-(1-p)^10 | 2 of 3, measured / if intervals were independent |
|---|---|---|---|
| mean 1e-3 | none | 1.061e-2 / 0.996e-2 | 8.06e-4 / 8.00e-4 |
| mean 1e-4 | none | 1.136e-3 / 1.000e-3 | 8.75e-6 / 9.28e-6 |
| censored 1e-4 | none | 1.105e-3 / 1.000e-3 | 8.0e-6 / 8.8e-6 |
| mean 1e-3 | 40 dB, even | 0.959e-2 / 0.996e-2 | 6.8e-4 / 6.5e-4 |
| mean 1e-3 | 50 dB, even | 0.917e-2 / 0.996e-2 | 9.1e-4 / 6.0e-4 |
| mean 1e-3 | 40 dB, very uneven from cell to cell | 2.02e-2 / 0.996e-2 | **1.26e-2** / 3.2e-3 |

The 6-14 % excess without clutter comes from neighbour cells being correlated. A whole turn of noise at 1e-4 gives **0.88 false crossing** (40 turns, 960 cells): the number to draw elsewhere.

**Detection, one interval of A**, flat beam, 1e-4 (50,000 looks, standard error up to 0.002):
| after the filter | 7 dB | 9 | 10 | 11 | 12 | 13 | 14 | 16 | 20 |
|---|---|---|---|---|---|---|---|---|---|
| steady, measured | .085 | .242 | .382 | .560 | .746 | .889 | .969 | 1.000 | 1.000 |
| steady, CFAR theory | .080 | .236 | .378 | .558 | .745 | .891 | .970 | 1.000 | 1.000 |
| Marcum, noise known | .161 | .427 | .616 | .798 | .925 | .983 | .998 | 1.000 | 1.000 |
| Swerling 1, measured | .147 | .270 | .341 | .415 | .490 | .562 | .629 | .740 | .885 |
| Swerling 1, theory | .143 | .263 | .335 | .410 | .486 | .558 | .625 | .739 | .884 |

**Detection, B without canceller**, 25 pulses summed, false alarms 1.03e-4 +- 0.04e-4 for 1e-4:
| per pulse | -6 dB | -4 | -3 | -2 | -1 | 0 | 2 | 6 |
|---|---|---|---|---|---|---|---|---|
| steady, measured / theory | .006/.007 | .028/.029 | .063/.063 | .137/.138 | .281/.282 | .507/.507 | .933/.933 | 1/1 |
| Swerling 1, measured / theory | .042/.041 | .113/.112 | .167/.166 | .233/.232 | .308/.306 | .387/.385 | .540/.540 | .778/.778 |

Formulas against the exact sum, n = 25, 1e-6: Pd 0.5: exact 1.04 dB, Albersheim 1.00, Shnidman 1.07; Pd 0.9: exact 2.52, Albersheim 2.34, Shnidman 2.54.

**MTI, B**: improvement limited by the scan, measured 26.5 dB (2 pulses) and 50.1 dB (3 pulses) for a theory of n^2/1.388 = 26.5 and n^4/3.853 = 50.1.
Blind speed at 225 m/s (437 kt): Pd at 5 dB per pulse 1.000 at 112 m/s, 0.122 at 56, 0.000 at 195-250, 1.000 at 337. With the stagger tried: 0.003 around 225, 0.29 at 450. That
stagger is too timid; its choice is a design task, to be judged with this curve.

**Filters, A** (computed from the weights, 40 dB of clutter): improvement 8 dB at 2 m/s, 35 dB at 5, 46 dB at 10, 48-50 dB from 12 m/s, 0 dB at the multiples of 48.8 and 62.7 m/s.
Pd at 10 dB per pulse under 40 dB of clutter: 0.27 at 8 m/s (16 kt), 0.72 at 10, 0.88 at 12. So the "40 kt" of `radars.ron` is replaced by a result.

**Bearing**, rms in hundredths of a beam (1 = 0.013 deg for A, 0.03 deg for B), among detected:
| per pulse | A bound | A centroid | A beam fit | A beam fit, one gain per rate | B bound | B middle of the crossings | B centroid |
|---|---|---|---|---|---|---|---|
| 5 dB | 8.0 | 14.2 | 11.6 | 13.1 | 6.8 | 10.9 | 9.2 |
| 10 dB | 4.5 | 10.1 | 8.6 | 7.7 | 3.8 | 8.4 | 6.4 |
| 15 dB | 2.5 | 6.8 | 7.4 | 4.4 | 2.1 | 10.1 | 5.0 |
| 20 dB | 1.4 | 4.2 | 6.4 | **2.6** | 1.2 | 14.3 | 3.0 |
| 30 dB | 0.45 | 2.1 | 6.0 | 1.2 | 0.4 | 24.3 | 1.1 |

The assumed error of `radars.ron` (0.08 deg) is what a target at 10-13 dB gives. Range rms of A: 20 m at 10 dB, 7 m at 20 dB. The two filter speeds are both right for 91 % of plots.

## 4. Cost of a look
Median of 200 batches of 64 looks, best of 7 runs, one thread, in microseconds (best over sessions):
| | SSE2 | AVX2 | AVX-512 |
|---|---|---|---|
| A, noise only / with clutter | 11.1 / 19.1 | 6.4 / 10.7 | 4.2 / 7.5 |
| B, noise only / with clutter | 12.2 / 20.8 | 6.4 / 10.7 | 4.3 / 7.8 |

Where it goes, in cycles of the 2.1 GHz clock, AVX2:
| | noise | clutter + pulse shape | target | filters / canceller | CFAR + decision |
|---|---|---|---|---|---|
| A, noise only | 6750 | 780 | 990 | 3020 | 1790 |
| A, with clutter | 6800 | 9040 | 1000 | 3050 | 2540 |
| B, with clutter | 9170 | 8750 | 1180 | 1300 | 1900 |

Extra: extraction of a plot with two beam fits 3.3 us, scalar, only when detected (one fit and a table would do); censored CFAR 1.5-2.9 us.

What works: `[[f32; 32]; pulses]`, real and imaginary apart, loops over the 32 cells that LLVM vectorises; body `#[inline(always)]` called from three
`#[target_feature]` functions; accumulate in local arrays, not through `&mut` (the clutter of the full turn went from about 1,090,000 to 160,000 cycles per pair once done by blocks of 32); conjugate
filters computed together; no FFT (8 and 10 points with free weights: a product is enough).
- **Same bits on SSE2, AVX2, AVX-512** (hash of 2000 looks of each chain): true as long as there is no `mul_add` and no libm function in the kernel. Logarithm, sine, exponential are short polynomials.
- Noise: 32-bit hash of (key of the pulse, absolute cell), then exact Box-Muller: **2.0-2.2 ns per complex sample**.
- Noise from a table of 16,384 samples at a hashed offset: 5.6 us instead of 6.4-8 for a look. False alarms are also right (1.10e-3 for 1.14e-3; 2 of 3: 8.6e-6 for 7.8e-6 +- 0.8e-6). Safe but
  a gain of 1 us only: not worth it for the looks, maybe for the raw video.

Raw video, one turn of 4.8 s, one thread: noise only 28.5 ms (168 times real time), with clutter everywhere 49 ms (98 times); SSE2 86 ms (56 times).

## 5. Shortcuts
**Oracle without I/Q** (0.26-0.29 us in its first form, 0.42-0.46 in the one below, on a more loaded machine): signal after filter, beam and straddling for each interval, probability of crossing from a table, 2 of 3 by recurrence, two nearest cells taken as independent.
600,000 looks, aircraft even over a disc of 1.5 times the range, 0.5-20 m2, Swerling 1 drawn first:
| undecided if Pd in | looks that need I/Q | bias of the share detected (0.321) | wrong yes / wrong no |
|---|---|---|---|
| 1e-4 .. | 52 % | -0.00004 | 0 / 0.00004 |
| 1e-3 .. | 41 % | -0.00015 | 0.00001 / 0.00016 |
| 1e-2 .. | 29 % | -0.0009 | 0.0001 / 0.0010 |
| 5e-2 .. | 20 % | -0.0038 | 0.0005 / 0.0043 |

- Safe: "surely no" and "surely yes" at 1e-3. But a "surely yes" still needs an amplitude, a bearing error and a merge test, which I/Q gives for the same price. With 40 dB of clutter under
  3 looks in 10: same figures (39 % at 1e-3).
- Not safe: drawing the answer from the oracle alone: detected share 0.304 instead of 0.321, that is **5 % of the detections lost**; an oracle of 0.25 is 0.35 in truth.
- The oracle knows nothing of a second aircraft: never use it when two are within 13 cells and 2.5 beams.

**2 of 3 or 1 alone** (13 dB per pulse; "1 alone" = 1e-7 per filter). False alarms 8.2e-6 -> 1.5e-5, so the comparison is not at equal false alarms:
| speed | 48.8 m/s | 62.7 | 97.6 | 125.4 | 195.2 | 250.8 | mean 30-300 |
|---|---|---|---|---|---|---|---|
| 40 dB clutter, 2 of 3 | .31 | .23 | .26 | .21 | .02 | .02 | .65 |
| 40 dB clutter, or 1 alone | .97 | .90 | .92 | .84 | .22 | .09 | .90 |

**Filters by the ground** (clear ground, 10 dB per pulse): set for clutter / set for clear ground: 0-5 m/s .68/.91, 5-10 .45/.86, 10-40 .87/.86, 40-75 .64/.88, 75-150 .73/.87, 150-300 .70/.87.

## 6. Two aircraft (A, equal, 15 dB per pulse)
Yes, merging is natural: phases add, and peaks split when there is a valley (3 dB in range; amplitude under 0.7 of the lower peak in azimuth). Share of looks with 2 plots:
| range apart, cells of 116 m | 1 | 1.5 | 2 | 2.5 | 3 | 3.5 | 5 |
|---|---|---|---|---|---|---|---|
| same speed, mean CFAR | .06 | .18 | .65 | .80 | **.34** | **.14** | **.22** |
| same speed, censored CFAR | .06 | .18 | .67 | .93 | .93 | .92 | .92 |
| 20 m/s apart, mean CFAR | 0 | .14 | .64 | .92 | .92 | .91 | .91 |

| azimuth apart, beams | 1.25 | 1.5 | 1.75 | 2 | 2.5 |
|---|---|---|---|---|---|
| same speed | 0 | .04 | .48 | .89 | .94 |

- Split from 2 cells (230 m, the value of `radars.ron`) or 1.75-2 beams (2.3-2.6 deg; the file says 1.5). Real radars that use the Doppler or monopulse do better: an extractor that
  also splits by filter would; not tried.
- With a second aircraft 10 dB weaker the 2nd plot appears in 2-8 % of looks only: mostly it is under the threshold there (5 dB per pulse).
- Chain B: merging not measured; its extractor keeps the strongest only.
- Azimuth pairs need a patch of 6 pairs instead of 3: group aircraft first, one patch per group.

## 7. Formulas
From memory of the usual textbooks (Skolnik, Richards, Marcum, Gandhi and Kassam 1988, Shnidman 2002); the pages could not be opened here. All but the Swerling 1 form of Shnidman were confirmed by the measurements above.
- One interval, steady: P = Q1(sqrt(2S), sqrt(2T)); n pulses summed: P = sum over k of Poisson(k; nS) x Q(n+k, T), Q(m,T) = e^-T sum_{j<m} T^j/j!.
- CFAR by the mean of N cells: threshold = N(p^(-1/N) - 1) x mean; Swerling 1: P = (1 + T'/(1+S))^-N, T' = p^(-1/N) - 1; steady: the line above averaged over a Gamma(nN) reference.
- Censored, k smallest of M: p = product over j=1..k of 1/(1 + T(k-j+1)/(M-j+1)), T multiplies the *sum* of the k.
- Scan modulation: improvement n^2/1.388 (2 pulses), n^4/3.853 (3 pulses), n = pulses in the one-way half-power beam. Two-way amplitude exp(-4 ln2 (x/beam)^2).
- Blind speeds: k x wavelength x rate / 2. Filters: w = R^-1 s, R = clutter x covariance + identity.
- Noise after the canceller is correlated: effective pulses n / (1 + 2 sum rho_k^2 (1-k/n)): 16.9 (2 pulses) and 13.1 (3 pulses) of 25. With it false alarms are 1.36e-4 and 1.44e-4 for 1e-4; without, 1.2e-3 and 3.6e-3.
- Bearing bound: sigma^2 = 1 / (2 S sum_p (dg/dx)^2), minus the coupling with the amplitude.

## 8. Traps
1. A sliding window gives many chances: B's false alarms per cell are 11 times those per window. Fix the threshold per plot, by simulation, at build time, and keep it in the data file.
2. libm (`exp`, `sin`, `powf`, `ln`) may differ between Windows and Linux by one bit: also in the tables made at start-up (filters, beam). Use our polynomials or ship the tables. Not checked on Windows.
3. No `mul_add`, no fused instructions, or tests with exact values break from one machine to another.
4. Never seed with the aircraft: two aircraft in one patch would get two noises. Only the fluctuation belongs to an aircraft; derive it from its measured cell and turn (`plot.rs` has the rule).
5. Snap the turn to a whole number of pairs: static clutter then falls in the same place at each turn. For a radar on the move the cells must follow the ground: not studied.
6. Uneven clutter breaks CFAR (x16 false alarms): realistic near ridges, but the tracker will see it. Feed the clutter map from the terrain, and cap it.
7. The gains of the two rates differ with speed: a beam fit that ignores it stops at 6 % of a beam (0.08 deg) however strong the echo.
8. Pulse instability, 1 mrad: +9 % false alarms at 50 dB of clutter. Real old radars are limited by it at 25-35 dB rather than by the scan (from memory, not measured): give it to B, or it is too good.
9. The clutter map here is the exact average; a real one, built over some 10-20 turns, is noisier (about 1 dB of loss, from memory, not simulated).
10. Not simulated: antenna sidelobes, limiter and converter, second-time echoes, rain, multipath, jamming, wind that widens the clutter spectrum.
11. Looks are pure, so compute them ahead, in parallel, by slices of time, and feed the tracker in order. Today's replay (2.6 s for the hour, one thread) adds to these costs.
12. Dispatching to AVX2 needs `unsafe` at one call (none in `crates/radar` today). Without it: SSE2, twice slower, acceptable.

## 9. Proposed tests
| test | expected |
|---|---|
| generator, 1e7 samples | power 1 +- 0.002, power^2 2 +- 0.01, P(>10) = 4.54e-5 +- 15 % |
| mean CFAR 1e-3, noise only, 200,000 looks | 1.06e-2 +- 3 % per interval of 10 |
| 12 dB after the filter, steady / Swerling 1, 20,000 looks | 0.745 / 0.486 +- 0.015 |
| 25 pulses summed, 0 dB, steady / Swerling 1 | 0.507 / 0.385 +- 0.015 |
| improvement, 2 and 3 pulses, 80 dB of clutter | 26.5 and 50.1 +- 0.5 dB |
| B at 225 m/s, fixed rate, 5 dB; at 112 m/s | < 0.01; > 0.99 |
| bearing of A at 20 dB, one gain per rate | 2.6 % of a beam +- 10 % |
| two equal in trail, 3 cells, censored / 1 cell | 2 plots > 0.88 / < 0.12 |
| patch against the full turn; looks forwards, backwards, 1 or 4 threads; SSE2 and AVX2 | equal bits |
| speed, release, ignored by default | look with clutter < 25 us; hour < 8 s of processor |
