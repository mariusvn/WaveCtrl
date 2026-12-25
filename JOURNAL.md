# Journal

One entry for each block, the newest first: what works, how it was checked, what was chosen and why, what is missing.

## Pour Marius : par où commencer
Tout le « Now » de la ROADMAP est fait et marche sur l'enregistrement d'exemple. À lancer :

```bash
cargo run --release -p wavectrl -- samples/senaki.acmi --at 300
```

1. **Contrôle** (F1) : compare avec `docs/mockups/control.png`. Clique le « 180 » de l'étiquette ENFLD11, tire une étiquette, zoome à la molette, tape `HERKY51 C160` en bas, puis Espace pour jouer. À 09:43:58 l'alerte de conflit se déclenche.
2. **Débriefing** (F5) : le Mi-24P et le Ka-50 qu'aucun radar ne voit, et pourquoi.
3. **Couverture** (F3) : clique dans les montagnes. **Approche** (F4) : guide HAWG41 jusqu'au seuil. **Étiquettes** (F2) : tire un champ, `Ctrl+S`.

Images dans `docs/progress/`. Tes questions à trancher sont juste en dessous.

Vérifié ici sous Linux seulement (Vulkan logiciel) ; voir « Platforms » pour Windows et macOS. Pas de CI, comme demandé.

## Questions for the owner
Each has a choice made meanwhile.

**Radar**
1. *Su-27 `Red 27`*: the mock-up of Debrief says no radar sees it at 300 s. With plausible values EWR Zugdidi does (58 NM, 114 kt towards it), so it is shown. Nothing was forced. Turning its heading from 12° to 24° in `tools/make_samples.py` would hide it: do you want that?
2. Do you have real or DCS figures for the slowest speeds and the echo sizes? They are in `crates/radar/data/*.ron`, each marked *assumed*.
3. Tracks move once a second, by prediction between two sweeps. A real display jumps at each turn of the antenna. Keep it smooth, or offer the choice?
4. A code changed in flight is not followed: one code is kept for each object. Does DCS or SRS give changes?
5. Should airfields have a precision radar that measures height itself? Approach uses mode C, which comes by 100 ft.

**Working**
6. Which key speaks on the radio? The interface cannot tell the right Ctrl from the left one without a system hook. For now one holds the microphone line with the mouse.
7. "Point Out" of the mock-up is not there: should it be a real order, showing a flight to a neighbour without transferring it?
8. Conflict alert: 5 NM and 1000 ft, two minutes ahead; 2.5 NM for two aircraft on the same final. In the sample DODGE11 and HERKY51 pass at 4.2 NM, so the alert comes at 09:43, not at 09:42:18 as drawn.
9. Talkdown words are American ("at decision height"). ICAO words instead?

**Look**
10. On a crowded screen a label that finds no place becomes one line, then only its symbol; never for a flight in conflict, selected or assumed. Is it better than an overlap?
11. The window draws its own title bar, as in the mock-ups. On Windows 11 the snap menu of the maximize button is lost. Keep it?
12. A track seen by echo and transponder has the same disc as one seen by its transponder alone, as in the mock-up; `FEATURES.fr.md` C3 asks for distinct symbols.
13. Profiles are kept in eframe's folder, `keymap.txt` in Casing's: on Linux they are two folders.

## Platforms
The code has no path for one system without its equivalent, except three small ones: system fonts on Linux (`fonts.rs`), the title bar, which macOS keeps its own (`title_bar.rs`), and the icon and console of the Windows program.

## Speed, measured here
| What | Target (PLAN 2) | Measured |
|---|---|---|
| 500 aircraft with labels, 2560 × 1440, all on one screen, CPU of a frame | 144 images a second (6.9 ms) | 0.58 ms median, 1.1 ms worst (`cargo run --release -p scope --example bench_traffic`) |
| Paused recording | near 0 % CPU | 0 ms of CPU in 10 s |
| Reading 94 MB of ACMI | an hour in under 2 s | 0.54 s |
| An hour, 100 aircraft, 6 radars: whole replay | | 2.1 s, computed ahead in the background |
| A jump to any moment of that hour | under 100 ms | 19 ms |

The graphics card's own time was not measured: this machine has none.

## B1. Label editor
Works: every state and size, 22 fields, drag, insert, remove, rules, clicks, three previews with the real renderer, undo, three built-in profiles with their themes, the user's in one `profiles.ron`.
Checked: a script drags the callsign to line 3, saves, and a second run reloads it; tests of the edits, of the file, of a damaged file.
Choices: changing a built-in profile makes a copy. The theme and the letter size belong to the profile.
Missing: "Format" of a field, the order of colour rules.

## B2. Debrief
Works: the three switches, the hidden aircraft with its reason for each radar, the timeline (conflicts found by replaying the whole recording aside, radio, commands, lost radars), a click on what was done goes back to it.
Checked: side by side with the mock-up; the numbers of the Mi-24P are those drawn (4,400 ft, 4,300 ft, 4,400 ft, 3,000 ft; ridges at 31, 52, 20 and 54 NM).
Missing: the comparison with DCS says that DCS is not connected; exporting an exercise.

## B3. Coverage
Works: outline of each radar at any altitude, computed at once on one thread each; the line of sight to a chosen point with its terrain.
Checked: side by side with the mock-up; a test compares coverage, profile and line of sight.
Choice: the outline stops at the first shadow longer than a few cells.

## B4. Precision approach
Works: glide path and course, phrases at each mile and at each change, sequence, spacing with the speed to give, missed approach.
Checked: a simulated flight down Kobuleti 07 gets sensible phrases from 10 NM to the threshold; HAWG41's own approach in the window.
Choice: the sample's two landing flights aimed at the middle of the runway; they now end on the touchdown point (`tools/make_samples.py`, only after 300 s).

## A6, A7. The window, and working in it
Works: everything of `control.png`: information bar, panels, floating windows, menus of level, heading, speed and direct that say what each value leads to, wheel on a field, command line with its explanation, range and bearing, minimum separation, circles, conflict alert.
Checked: side by side with the mock-up; a test controls HAWG41 from its first call to the tower with the command line alone.
Choices: the state of a flight is the sum of the commands given until now (`picture::flight::Board`), so jumping back takes them back, and Debrief reads the same list. The radio is a fake behind `trait Radio`, and its panel says "practice". Playback sits in the free middle of the information bar.

## A5. Traffic and labels
Works: as the mock-up. Labels keep their place, avoid symbols, vectors, windows and the names of the map, in order of priority; moved by hand they stay.
Checked: a test plays the whole sample second by second: no overlap, 10 points of movement for each label and minute; others with 60 and 500 aircraft.

## A4. Scope
Works: one instanced pipeline with analytic antialiasing, letters from exact signed distances, relief lit from the top left of the screen whatever the rotation, map, three themes.
Checked: text and relief compared with the mock-up at three times their size.
Choice: the coast comes from the chart file: the invented terrain has plains at 0 m, which no height could tell from the sea.

## A2, A3. From the truth to the picture
Works: line of sight, the model of PLAN 4 with its reasons, sweeps, plots, tracks, merging, coasting, loss, codes, replay with a checkpoint every 30 s.
Checked: every line of `senaki.sight.csv` within 1 m; `Red 61` hidden by a ridge, `Red 62` too slow; identifiers, names, sides and order of the recording changed without changing the picture; playing and jumping give the same picture; never more tracks than aircraft.
Choice: `trait Detector` is where DCS's own detection will plug in.

## A1. Recordings
Works: plain and zipped ACMI, damaged lines counted and skipped, clock.
Checked: the sample, deterministic garbage, a zip against its plain file.

## A0. Workspace
Works: six crates, window, `--screenshot`, `--script`, French test, `tools/setup-linux.sh`.
Missing: CI, left out at the owner's request on 25 December.
Added beside the plan: `crates/app/data/georgia.ron` (the chart) and `samples/senaki.exercise.ron` (plans, commands, weather, radio of the sample).
Written here because Casing lacks it: tables with rows to choose (`widgets.rs`), system fonts on Linux, icons (`crates/app/assets/icons`), floating windows in the mock-ups' style.
