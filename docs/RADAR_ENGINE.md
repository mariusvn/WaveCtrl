# The radar engine: from yes or no to the wave

Decided with the owner on 2026-12-26. Replaces the rules of `PLAN.md`, 4. Every number marked **[M]** was measured on a prototype on that day (4 cores at
2.1 GHz, no graphics card); the others are targets.

**What changes for the controller.** An aircraft is seen because its echo came out of the noise, not because a table says 60 NM. It fades behind a ridge instead
of vanishing at it, flashes when it shows its side, hides in the echoes of a mountain or at a blind speed, melts with its wingman, loses its code in a tight
turn. And one can look at it happen, in the inspector (section 7).

**What does not change.** Rule 1. The same recording gives the same picture, played or jumped to, on one core or eight. The seam for DCS's own detection.

## 1. The chain
For each fixed radar, once: its **ground**. For each passage of a beam over a group of aircraft, a **look**:

| Step | Module of `wave` | What it does | Cost |
|---|---|---|---|
| Path | `path` | strength of the wave at any place: relief, curve of the Earth, bent by the air, reflections, diffraction behind ridges, in one walk over the ground | 2 µs at 60 NM **[M]** |
| Body | `body` | 12 scattering centres for each type, computed offline from its shape; summed with their phases for the attitude of that moment (roll and pitch included). Fading and glint come out by themselves. Rotors flash, propellers and engines add lines | 0.17 µs **[M]** |
| Ground | `ground` | what land and sea send back, cell by cell, from slopes, height and coast | 50 ms once **[M]** |
| Signal | `receiver` | every pulse of the dwell, as complex samples, for 32 cells: echoes, ground, noise; then the true chain: canceller or filter bank, threshold that adapts to its surroundings, decision between intervals, centroid | 11 µs **[M]** |
| Transponder | `answer` | way up at 1030 MHz, way down at 1090, lobes, belly antenna hidden in a bank, replies that overlap | 0.18 µs **[M]** |

**The wave equation itself** (parabolic, over the relief) takes 31 ms for one bearing in S band and 131 in L **[M]**: too long to decide each look, and a table made of it
would freeze a radar that appears in a live mission. It is the reference that `path` is tested against, and the inspector solves it for the bearing one looks at.
Against it `path` is within 1.6 dB half of the time and 6 dB nine times in ten, at S band in clear or grazing view **[M]**.

A look ends at the same seam as today: a **plot**, with only what that radar measures. Outside the looks, false plots are drawn from the chance that each cell
of the ground has to pass the threshold.

## 2. Principles
1. **Everything is a pure function.** Noise depends on (radar, turn, pulse, cell), never on the order of the calculation. Hence: jumps, threads, and a patch that is bit
   for bit a window on the raw video **[M]**. Nothing is learnt from turn to turn.
2. **Plots never depend on tracks.** The front end is computed ahead, in parallel, by blocks of time; the tracker follows alone, in order.
3. **The ranges people know stay.** Each radar is set so that its reference echo is seen as published at its published range. Physics gives the shape, not the size.
4. **Each value says where it comes from**: published, derived, assumed. What DCS does not give (rain, humidity, jamming) is not invented.
5. **`wave` knows nothing of us**: numbers in, numbers out. It depends on no other crate, and nothing that draws depends on it.
6. A rough result is never replaced by a finer one when it is ready: the picture would depend on the speed of the machine.

## 3. Targets
| What | Today **[M]** | Target |
|---|---|---|
| The hour, 100 aircraft, 6 radars, whole replay | 2.6 s, one thread | 3 s on 4 cores, computed in the background |
| A jump | 19 ms | 100 ms at most |
| Opening a recording: first picture | | no worse than half a second more |
| Playing, live or not, 500 aircraft | | under 5 % of a core |
| A frame of the scope with raw video | 0.8 ms | 1.5 ms at most |
| Paused | 0 % | 0 % |
| Memory of one radar's tables | | 16 MB at most |

## 4. The tracker comes first
It opens a track at the first plot and splits a flight in two when one answer is missed: with real physics that would be the first thing seen. So, before the new detection:
- **Tentative tracks**, neither shown nor numbered, confirmed by a score that knows how many false plots each place gives. A valid answer confirms at once.
- **Silence is evidence, not proof**: one or two echoes without an answer move the track and leave its code alone.
- **A doubtful code** never replaces one, never starts a track, never raises an alarm.
- **Coasting** follows the chance to be seen: a weak echo may miss turns.
- **Slant range**: a 2D radar measures along the slant; the height that several of them reveal corrects the position, and is never told to the controller.
- Goals: under one false track an hour on the scope; one track for a flight through a break, masked or not.

## 5. Order of work
Several agents write at the same time, each in its own worktree; the orchestrator merges, builds, tests, looks at the window, commits.

| Id | Block | Done when |
|---|---|---|
| **R0** | Skeleton of `wave`, description of a radar, dependency test | the workspace builds; `scope` and `picture` cannot name `wave` |
| **R1** | Front end apart from the tracker, by blocks, on several threads; shared heights | same pictures as before, bit for bit, with 1 and 8 threads |
| **R2** | Tracker of section 4 | tests with injected false and missed plots; the sample keeps one track for each aircraft |
| **R3** | `path` | two-ray lobes, knife edge, round Earth against their formulas; `senaki.sight.csv` still explains the shadows |
| **R4** | `receiver` | false alarms, chance to detect, blind speeds, bearing error as theory; equal bits whatever the instructions of the processor |
| **R5** | `body`, roll and pitch from ACMI, signatures of the types of `echoes.ron` | canonical shapes within 1.1 dB; each type near its published size |
| **R6** | `ground` and false plots | share of ground seen, levels and false plots a turn as the prototype |
| **R7** | `answer` | link budget, garbling, bank, as published |
| **R8** | New `radars.ron`, each radar set on its reference | published range within 5 %; three radars on a carrier; fixed arrays |
| **R9** | `radar` answers from `wave`; reasons in decibels; Debrief and French | the sample at 300 s: hidden aircraft stay hidden for a true reason; targets of section 3 |
| **R10** | Mock-ups in HTML of each view that changes: inspector ✓, coverage, debrief, raw video on the scope | in `docs/mockups`, in the look of the application |
| **R11** | Inspector, coverage with the chance to be seen, debrief, raw video | side by side with the mock-ups; frame time measured |
| **R12** | Optimisation, live missions, long recordings, 500 aircraft | targets of section 3, measured |
| **R13** | Two critical reviews by agents who did not write the code; fixes; guides, journal | no finding of weight left |

R1 and R2 on one side, R3 to R8 on the other, do not wait for each other. R9 waits for all of them. R10 waits for nothing.

## 6. What must not break
Plugins 1.0 (no record grows; an inferred height is never given); saved sessions (numbers of tracks change once: `DETECTION_VERSION`); `Red 61` behind its ridge and
`Red 62` hovering unseen from Senaki at 300 s; COLT21 in one track through its break; the sample worked from start to end.

**What may leave `radar`** in a live mission: tracks, own radars, their coverage for a reference echo, raw video already mixed with its noise. In Debrief only:
strength of the echo of one aircraft, its type, its true place, its range-Doppler picture. Never: identifiers, inferred heights, tentative tracks as tracks.

## 7. The inspector
`docs/mockups/inspector.png`, from the Radar menu, absent from the row of views. The wave along the chosen beam over the relief; everything that comes back, raw or filtered,
with the sweep; distance against speed around one aircraft; signal and threshold along the beam; the budget of the echo; turn after turn. In a live mission: the first, second and
fourth only, without aircraft that no radar holds.

## 8. Choices made meanwhile, for the owner to change
1. False plots stay in the raw video and almost never become tracks.
2. No duct over the sea, no rain, unless declared. No jamming: DCS says nothing of it.
3. A cloud of chaff dies with its object, after 12 s, as for the missiles of the game.
4. Echoes of missiles are not shown: `radar` only looks at aircraft, as today.
5. A stealth aircraft keeps a published order of magnitude: its shape alone does not tell.

## 9. Sources
Studies of 2026-12-26, kept in `docs/radar/`: propagation, signal, targets, clutter and transponders, values of the radars. Each says what was read at the source, what was only seen quoted, and
what is assumed.
