# Propagation: parabolic equation or a direct method, measured on a prototype

Prototype: `proto-propagation` (Rust, `rustfft` 6 for the PE only). Kept method: `src/fast.rs`; reference PE: `src/pe.rs`,
`src/dst4.rs`, `src/field.rs`. Machine: 4 shared cores, Xeon 2.1 GHz. Times are **CPU time of one thread, best of 5 to 9 runs**, built with
`target-cpu=native`. The kept method was not timed as a plain x86-64 build. All dB are one way, relative to free space: the echo loses twice that,
and the range of a radar is multiplied by 10^(dB/20) (-6 dB: half the range).

## 1. Recommendation
1. **In the program: the direct method, computed for each look, without any table.** One walk of the ground per look, exactly at the target: two rays with
   rough-ground reflection, refraction by the 4/3 Earth, ITU-R P.526 diffraction. It is a pure function of (ground, antenna, target, wavelength), the same code for
   fixed and airborne radars. Nothing to fill, so no freeze, no memory, and no picture that depends on the speed of the machine. It **replaces** today's walk:
   2.0-2.4 us against 1.6 at 60 NM; 7.5-8.6 us against 5.1-5.5 at 200 NM.
2. **The PE is only a reference for tests and for tuning.** It costs 4 to 190 ms per azimuth. Read back through a table of 22 MB it is wrong by 0.6 dB (median) and
   2.7 dB (90th percentile) at S band, so a table gives away a good part of what the PE adds.
3. **Not a hybrid in the program.** A PE for low angles beside rays above means two models, a seam between them, and a blind PE wherever a mountain stands higher than its band
   (12 % of the azimuths of our airfields have a mask above 3 degrees).
4. **One thing may be filled spoke by spoke: F along the ground, for clutter** (one height per range cell). 0.12-0.14 ms per azimuth at 60 NM, 1.4-1.9 ms at 200 NM: within the
   2 ms asked. A full table by the direct method is not (64 heights: 5.9 ms at S, 86-107 ms at 200 NM).
5. **PE at load time, live radars starting after a fixed simulated delay: rejected.** The delay hides the speed of the machine only if every machine finishes in time;
   if not, one must block, which is the freeze we wanted to avoid. One L band radar is 47 s of processor (360 azimuths x 131 ms, computed).
6. Budget of 1-2 us per look: **met only just at 60 NM (2.0-2.4), not at 200 NM (7.5-8.6)**. Two thirds of the time is reading the ground (1.35 us and 4.5 us).
   To try: heights in f32 read by increments, or the profile of each azimuth kept (240 to 800 numbers). Neither was measured.

Accuracy of the kept method, against the PE, on **sites never used for tuning** (Kabul, Jalalabad, Herat, Sochi, Tbilisi, Batumi, Maykop; mask under 2.1 degrees):
median / 90th / 99th percentile of the difference: clear **1.6 / 5.5 / 13 dB**, near grazing **1.6 / 5.9 / 12 dB**, shadow down to -45 dB **2.9 / 9.0 / 16 dB**. Bias, all bands together: 0.1 dB or less
in each zone. For scale, in the mountains the PE differs from itself by 1.1-1.3 dB (median) and 3.3-4.8 dB (90th) at S and L when its range step goes from 58 to 232 m.

## 2. The PE against exact solutions
Wide-angle split step, 4/3 Earth, range step 100-500 m, f32 unless said.
| Test | Result |
|---|---|
| Two rays over a flat perfect ground, 5-20 km, F > -6 dB | median 0.000-0.002 dB, 99 % under 0.2 dB (S, L, VHF) |
| Same with reflection 0 and 0.5 (rough ground) | median 0.003-0.026 dB, 99 % under 0.7 dB |
| Knife edge (20 km + 20 km) against the Fresnel integral | lit side under 0.02 dB; shadow, 0.02 median, 0.11 at most |
| Smooth sea beyond the horizon against the residue series (Airy, scipy) | 0.2 dB at most, down to -70 dB, 60 to 370 km |
| P.526-16 eq. 13-18 against the same series | 0.2-0.9 dB too much loss: fine as a check |
| Floor in f32 | near -90 to -100 dB: below it the PE is noise. f64: 10-20 dB lower, 1.0-1.6 times the time |

These validations ran before the band formula of section 5 was corrected (it then depended on the angle alone); solver and steps are otherwise the same.

## 3. The PE: resolution and cost
Angles are above the horizontal of the antenna. dz = half a wavelength / sine of the band (section 5). The top quarter of the domain absorbs. "Staged": the domain grows with range.
| Band, angle, ceiling | dz | heights | steps of 463 m | perfect ground | rough ground | rough, staged |
|---|---|---|---|---|---|---|
| S 1 deg, 2 km, 60 NM | 1.54 m | 2048 | 240 | **1.8-2.1 ms** | 4.7 | 3.7 |
| S 1.5 deg, 4.5 km | 1.02 | 6144 | 240 | 6.2 | 17 | 12 |
| S 3 deg, 7.6 km | 0.64 | 16384 | 240 | 21 | 47 | 31 |
| S 5 deg, 7.6 km | 0.44 | 24576 | 240 | 27 | 72 | 55 |
| L 1 deg, 5 km, 200 NM | 2.39 | 3072 | 800 | 12 | 28 | 25 |
| L 1.5 deg, 12 km | 1.55 | 12288 | 800 | 54 | 118 | 95 |
| L 3 deg, 15 km | 1.16 | 18432 | 800 | 91 | 189 | 131 |
| VHF 3 deg, 12 km | 8.58 | 2048 | 800 | 5.9 | 14 | 13 |
| VHF 5 deg, 15 km | 6.07 | 4096 | 800 | 13 | 30 | 24 |
| VHF 10 deg, 15 km | 3.49 | 6144 | 800 | 21 | 48 | 43 |

**2 ms per azimuth: met by one line only**, S band up to 1 degree and 2 km over a mirror-like ground, which is not a radar's volume. One step costs 19 us for 4096 heights, 73 us for 12288
(perfect ground); a rough ground costs 2 to 3 times that, because its recursion cannot be fully vectorised.

A whole radar, 4 threads, **computed** as azimuths x staged time / 4 (building whole tables on 4 threads was not measured):
| | S 3 deg | L 3 deg | VHF 5 deg |
|---|---|---|---|
| 360 azimuths | 2.8 s | 12 s | 2.2 s |
| 720 azimuths | 5.6 s | 24 s | 4.3 s |
| table, 720 x 128 heights, 1 byte | 22.5 MB (463 m cells) | 37 MB (926 m, computed) | 37 MB (926 m, computed) |

**Range step** (against 58 m in f64, F > -40 dB; median / 90th / 99th percentile; run with the band formula before correction):
| Step | Senaki S | Senaki VHF | Beslan S (real mountains) | Beslan L | Beslan VHF |
|---|---|---|---|---|---|
| 116 m | 0.01 / 0.14 / 1.1 | 0.01 / 0.37 / 2.3 | 0.5 / 1.7 / 3.9 | 0.7 / 2.6 / 8.0 | 0.2 / 1.5 / 7.8 |
| 232 m | 0.01 / 0.21 / 2.4 | 0.02 / 0.6 / 4.3 | 1.1 / 3.3 / 7.2 | 1.3 / 4.8 / 14 | 0.5 / 2.7 / 9.8 |
| 463 m | 0.03 / 0.3 / 4.6 | 0.02 / 0.9 / 5.3 | 1.8 / 6.1 / 11 | 2.2 / 7.6 / 24 | 1.0 / 3.5 / 12 |

So the times above, at 463 m, buy 6-8 dB of error (90th percentile) in real mountains. **As a reference, use 116 m or less** (4 times the time). f32 against f64 at the same step: 0.1 dB (90 %).

**Table** (u8 at 0.5 dB, heights warped as the square, linear in dB), against the PE on the exact azimuth of the look:
| Table | Senaki S | Kutaisi S | Table | Senaki VHF |
|---|---|---|---|---|
| 720 az, 463 m, 128 heights, 22 MB | 0.6 / 2.7 / 8.6 | 0.7 / 2.9 / 8.6 | 720, 926 m, 128, 30 MB (300 km) | 0.2 / 1.4 / 6.3 |
| 360 az, same, 11 MB | 0.6 / 2.9 / 11 | 0.7 / 4.8 / 16 | 360, same | 0.2 / 2.0 / 9.0 |
| 64 heights, 11 MB | 1.4 / 5.6 / 13 | not measured | 64 heights | 0.2 / 1.6 / 7.6 |
| 256 heights, 45 MB | 0.2 / 1.4 / 5.8 | not measured | 256 heights, 60 MB | 0.2 / 1.4 / 5.9 |

Reading it costs 41-63 ns per look: the only thing the table wins.

## 4. The direct method
### Cost, 2000 random looks around Senaki / Zugdidi
| | today's `lowest_visible` | kept method | of which reading the ground |
|---|---|---|---|
| S, 60 NM, any height / low | 1.59 / 1.59 us | 2.01 / 2.36 us | 1.35 us |
| L, 200 NM | 5.5 / 5.1 | 7.9 / 8.4 | 4.5 |
| VHF, 200 NM | 5.1 / 5.5 | 7.5 / 8.6 | 4.5-4.8 |

### Error against the PE (116 m steps, rough ground). Bias, then median / 90th / 99th percentile of |dB|
Zones by the Fresnel parameter nu of the worst ground: clear < -1.5, grazing to 0.5, shadow above with F > -45 dB. Masks under 2.1 degrees.
| Zone | Tuning sites (Senaki, Zugdidi, Kobuleti + 4 real) | Held-out sites | S / L / VHF, held out, median and 90th |
|---|---|---|---|
| clear | 0.0, 0.9 / 5.0 / 12.9 (43,049 looks) | 0.0, 1.6 / 5.5 / 13.2 (29,572) | 1.2, 3.9 / 1.7, 5.4 / 2.5, 7.0 |
| grazing | -0.2, 0.9 / 5.0 / 9.7 (13,734) | -0.1, 1.6 / 5.9 / 12.3 (10,715) | 1.8, 8.8 / 1.8, 5.7 / 1.5, 5.3 |
| shadow | -0.8, 2.9 / 8.2 / 12.5 (13,816) | 0.1, 2.9 / 9.0 / 16.4 (16,136) | 2.3, 9.6 / 2.5, 6.9 / 3.9, 9.9 |
| deeper than -45 dB | 0.7, 10 / 34 / 126 | 1.5, 11 / 52 / 182 | no radar sees there: clamp F at -50 dB |

**Hard case**, radars in valleys, PE opened to 12 degrees, 60 km (Fayzabad, Kabul, Gelendzhik, Batumi, masks up to 9 degrees): clear 1.2 / 5.1 / 15, grazing 2.1 / 9.0 / 21, shadow 2.7 / 8.1 / 18 dB.

Alternatives in the shadow, held out: Deygout three edges alone 3.8 / 10.9 / 18 with 2.5 dB too little loss. On the tuning sites: Bullington with its correction (eq. 57) alone 8.2 / 14.7 / 19, 6.6 dB too much loss.

**What it changes against yes or no** (all 14 sites): among aircraft called visible today, 8.5 % (S), 12 % (L), 18 % (VHF) have F under -6 dB, so half the range at most.
Among those called hidden, 10 %, 6 %, 11 % have F above -20 dB. For looks where the PE says F > -25 dB, today's model is wrong by more than 6 dB in 16 / 24 / 36 % of cases, the kept one in 4 / 7 / 14 %.

**Smooth sea, antenna 25 m**, beyond the horizon: within 0.8 dB of the exact series in all cells tried down to -90 dB. Just inside the horizon (0.87-0.99 of it): up to 2.2 dB at S, 4 dB at VHF. This is its weakest point over sea.

### Formulas
Heights flattened: y = height - x²/(2 ae), ae = 8,494,667 m. d: distance; h: ground above the ray. **All P.526 equations below were read in P.526-16 (11/2025), the version now published (it follows -15).**
1. Walk the cells: nu² = 2 h² d / (lambda x (d-x)) with the sign of h, keep the worst; note where slope in + slope out - 2 x slope of the ground changes sign (mirror points).
2. Worst nu under -sqrt(2/pi) = -0.798: rays. F = |1 - sum of rho D exp(i phase)|, phase = 2 k psi² x(d-x)/d, psi half the angle between the two rays,
   D² = psi (1/x + 1/(d-x)) / |derivative of the sum of step 1| (at most 2). A mirror point hidden from either end is dropped.
   rho = Fresnel (horizontal, permittivity 15 on land, 1000 at sea) x Miller-Brown exp(-g) I0(g), g = 2 (k sigma sin psi)² (**from memory, not checked in a paper**).
   Roughness sigma is **assumed**: 0.3 m at sea, 0.5 m + a tenth of the relief between cells on land.
3. Otherwise, near = half of the "effective plane Earth" (eq. 67, ground raised by the first Fresnel radius / sqrt(pi), blended by eq. 70) + half of Deygout.
   The switch of step 2 is where eq. 67 starts, so there is almost no jump. Deygout: J(worst) + (1 - exp(-J/6)) (J left + J right), J of eq. 31.
4. Behind a ridge (nu of Bullington's triangle, eq. 53-55): far = 0.8 Deygout + 0.2 Bullington corrected (eq. 57), blended with "near" for nu from 0 to 1.
5. **Rounded ground (our own idea, checked against the exact series)**: the two horizon points of the walk give the radius R = (distance between them) / (bend angle). If the ground follows that arc
   (smooth step from 0.3 to 0.8 of its height at three points), use the residue formula (eq. 13-18) with radius R and antenna heights (horizon distance)² / 2R.
   Over sea R comes out as ae, so horizon and hills need no separate case.
The 0.5, 0.8 and 0.2, and the limits of the smooth steps, were tuned on the seven tuning sites.

## 5. Traps
1. **The flattened Earth steepens rays**: slope at height H is sqrt(slope² + 2H/ae). A band chosen from the antenna's angle alone cut the field at long range (-70 dB in clear air at L, 160 km). Use sin(band) = sqrt(sin² angle + 2H/ae) / 0.8.
2. **Rough ground needs an absorbing top on every domain**, even small ones: without it the recursion grew by 4 dB per step (+54 dB). With it, energy never rose by more than 0.2 dB over 28 site and band pairs, 24 azimuths each.
3. Rough ground in one recursion: with the half-sample sine transform (DST-IV) and w = u' + a u taken between samples, only one root is left; go down from the top, with a hair of loss (-1e-4 relative). Correct a = i k sin psi (1+rho)/(1-rho) by tan(k sin psi dz/2). Without the correction: up to 3.5 dB.
4. Never interpolate the complex field with a cubic: dBs of error above 40 % of the band. Use the nearest sample, 16-point sinc, or the power.
5. The source is a sum over angles: 200 ms if recomputed for each azimuth. Once per radar.
6. Count heights from the local ground and shift the array: a mask over a fixed grid gives a reflection that depends on the range step.
7. A PE whose band is lower than the mountain sees nothing behind it, and says so without warning. Airfields with a mask above 3 degrees: 13 % of azimuths (Caucasus, 21 fields), 11 % (Afghanistan, 49); the worst, Fayzabad, all of them, up to 9 degrees.
8. P.526 delta-Bullington needs its real smooth-surface heights (eq. 61-66). Our shortcut with heights over the local ground was 11 dB too pessimistic: not a verdict on eq. 66.
9. `T(m,n)` (eq. 34) with one radius for the whole path explodes when a valley lies between the ridges (hundreds of dB): hence the arc test.

## 6. Proposed tests, with expected values
| Test | Expected |
|---|---|
| Flat perfect ground, S, antenna 25 m, 10 km: heights 23.6 / 117.9 / 235.8 m | \|F\| 0.630 / 1.999 / 0.108 |
| Knife edge J(nu), eq. 31, nu = 0 / 1 / 2.4 | 6.0 / 13.9 / 20.5 dB |
| Sea, 25 m, S: 80 km, 100 m / 100 km, 300 m | -36.3 / -23.1 dB (kept method within 0.5) |
| Sea, L: 100 km, 100 m / 370 km, 6000 m | -51.5 / -43.1 dB (within 1) |
| Sea, VHF: 80 km, 100 m / 200 km, 1000 m | -30.0 / -42.5 dB (within 1) |
| Sea, S, inside the horizon: 60 km, 100 m / 80 km, 300 m | -11.9 / -0.8 dB (within 2.5) |
| F when a target climbs 1 m at a time through grazing | no jump above a bound still to be measured |
| Fixed set of looks over `senaki.terrain`, PE values stored in a file | clear median < 1 dB, shadow < 3.5; bias < 1 |
| Same look twice, or in another order | the same bits |

## 7. Not measured, or only read
- **Airborne antennas: not validated.** The run failed (the source, at 3 and 9 km, was above the first small domain, so the PE was empty). The method and its cost do not depend on it, but its error with an antenna in the air is unknown. **First thing to check before relying on it for the E-3A.**
- No measured radar data at all: the PE is itself a model in one vertical plane, with assumed roughness, bare ground, horizontal polarisation and a standard atmosphere. Ducts are possible in the PE, not in the kept method.
- Wall-clock time of tables on 4 threads; continuity at the switches between regimes; the speed-ups of point 6 of section 1.
- Published hybrid models (APM: PE with ray optics; Hitney's RPO, 1992, and US patent 5301127) are known here **from search abstracts only**: DTIC did not serve the reports. The rough-ground transform follows the idea of Dockery and Kuttler (1996), from memory; ours was derived and tested here.
- Licences: PETOOL v2.0 is listed as GPL 3 (search summary). No PE code was opened. `rustfft` is MIT or Apache and would be a dependency of tests only.
