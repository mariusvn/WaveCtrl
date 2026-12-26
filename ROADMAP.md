# WaveCtrl: order of work

Tick a block here when its "done when" holds. The order is the priority: a finished, beautiful block beats three started ones.

## Now: the client, without DCS

| Id | Block | Done when |
|---|---|---|
| ✓ **A0** | Workspace with the six crates, `tools/setup-linux.sh` for a bare machine, French test, window with title, menus and `--screenshot` | an empty window is captured without a screen. CI (Windows and Linux, as landleft's) is put off at the owner's request |
| ✓ **A1** | `world`, terrain reader, ACMI reader (plain and zip), clock: play, pause, 1 to 32×, jump | `samples/senaki.acmi` is read, damaged lines are reported and skipped, never a panic; jumping gives the same state as playing |
| ✓ **A2** | Line of sight, then the whole model of PLAN 4 with reasons | every line of `samples/senaki.sight.csv` within 1 m; at 300 s `Red 61` and `Red 62` are hidden from the airfield radars, each for its own reason |
| ✓ **A3** | Plots and tracks: sweeps, association, merging, coasting, loss, codes | the dependency test of PLAN 3 passes; no name, type or side leaks from the truth, checked by a test |
| ✓ **A4** | Scope: projection, zoom, pan, rotation, relief, coast, rings, runways, points, sectors | at 300 s, the map matches `control.png` |
| ✓ **A5** | Traffic on the scope: symbols by source, history, vectors, leaders, labels that do not overlap | 500 aircraft in the benchmark; a test plays the sample and bounds overlaps and jumps |
| ✓ **A6** | The window of `control.png`: information bar, docked panels, sector inbound, flight, radars, status bar | side by side with the mock-up |
| ✓ **A7** | Working: states, level, heading, speed and direct-to menus, command line, measuring, short-term conflict alert | an approach of the sample can be controlled from start to end |
| ✓ **B1** | Label editor (`labels.png`), profiles in one file, the three themes | a label is rebuilt with the mouse, saved, reloaded |
| ✓ **B2** | Debrief (`debrief.png`): what was seen, what was hidden and why | the three switches work on the sample |
| ✓ **B3** | Coverage (`coverage.png`) | coverage at an altitude, line of sight to a point |
| ✓ **B4** | Precision approach (`approach.png`) | HAWG41's approach of the sample can be talked down |

## The radar engine
Blocks R0 to R13 of [docs/RADAR_ENGINE.md](docs/RADAR_ENGINE.md), decided on 2026-12-26: waves, echoes and signals in place of the rules of PLAN 4. Done; what is missing is in `JOURNAL.md`.

## Later, with the owner: DCS and SRS
✓ Tacview live from a real DCS, ✓ SRS (speaking to a real pilot is still to be tried). Exporter inside DCS, detection asked of DCS, comparison of our picture with DCS's.

✓ **Several controllers on one map** (`docs/TOGETHER.md`): three people through a real router and real microphones are still to be tried.
