# WaveCtrl: plan

Goal: **the radar a DCS player looking for good ATC software sees and wants.** Beautiful, exact, fast, entirely adjustable, free.
Decided with the owner on 2026-12-25.

## 1. Decisions
| Topic | Decision |
|---|---|
| Simulators | DCS first. Everything enters by an open, documented format, so that any simulator can be plugged in. No VATSIM or IVAO connection |
| What is shown | What a real controller would see (section 4). This comes before every other feature |
| Detection | The server chooses: **as DCS does** (asks DCS, radar by radar; default) or **our model**. Airfield radars, recordings and other simulators always use our model. Every controller sees the choice |
| Voice | Through SRS (SimpleRadio Standalone): listen and speak on several frequencies, the speaking aircraft lights up |
| Drawing | Our own wgpu renderer for the scope, inside egui. egui only for panels, menus and dialogs |
| Looks | Casing around the scope. The scope has its own themes, all adjustable: Night (default), Eurocontrol, American |
| Several controllers | One server holds the only truth; a window alone is also a client of a session |
| Licence | MIT |

**Not possible without DCS or SRS, so not to be attempted now:** the DCS exporter, DCS's own detection, the real SRS client, comparisons with DCS.
Write the interfaces they will plug into, and test with fakes.

## 2. Targets
- 500 aircraft with labels at 144 images a second on an ordinary graphics card; the benchmark reports the CPU time of a frame.
- Nothing is redrawn when nothing changes: near 0 % CPU on a paused recording.
- A recording of an hour opens in under 2 s and jumps to any moment in under 100 ms.

## 3. Architecture
| Crate | Role | May depend on |
|---|---|---|
| `world` | the truth: aircraft, radars, terrain, time | nothing of ours |
| `feed` | readers that fill `world`: ACMI file, then Tacview live, then others | `world` |
| `picture` | what a controller may know: plots, tracks, identity, states, clearances | nothing of ours |
| `radar` | the only bridge: turns `world` into `picture` (section 4) | `world`, `picture`, `wave` |
| `wave` | the physics: waves, echoes, ground, receivers, transponders (`docs/RADAR_ENGINE.md`) | nothing of ours |
| `scope` | projection, layers, labels, renderer | `picture`, never `world` |
| `srs` | the radio: SRS's network and sound (`docs/SRS.md`), and the sound of the line between controllers | nothing of ours |
| `together` | several controllers: the shared room, its rules, host and guests, code, router (`docs/TOGETHER.md`) | `picture` |
| `app` | the `wavectrl` program: window, panels, session | all; `world` only to run `radar` and in Debrief |

A test reads the manifests and fails if `scope`, `picture` or the plugins name `world`, `feed`, `radar` or `wave`.

Threads: feed and radar work off the interface's thread and hand over immutable pictures. The interface never waits.

**Coordinates.** Positions are flat metres (east, north) of the simulator's own map: `U` and `V` in ACMI. Bearings and distances are computed there,
because that is what the cockpit shows. Latitude and longitude are only for display and for sources without flat coordinates. Magnetic headings use one
variation per theatre and date. Known trap: LotAtc and SkyEye both had bearings that disagreed with DCS by treating its flat map as a sphere.
The scope is centred on any point, can rotate, and zooms around the cursor.

## 4. Detection: our model
What a radar receives is worked out, not decided by rules: `docs/RADAR_ENGINE.md` says how, `docs/radar/` where the values come from. For each radar, each time its beam
sweeps past aircraft that are neighbours:
1. **The radar** exists, is alive and is on; the aircraft is inside its instrumented range, its ceiling and the elevations of its beam.
2. **The way of the wave**: relief, curve of the Earth with 4/3 of its radius (the drop at distance d is d² / (2 × 8,494,667 m)), reflections, diffraction behind ridges.
3. **The echo** of that type of aircraft in that attitude, at that wavelength. It fades and flashes as the aircraft turns.
4. **The signal**: every pulse of the passage, with the ground around and the noise, goes through the filters and the threshold of that radar. What comes out is a detection,
   with the errors that its strength allows. Two aircraft too close are one. What stays in one place becomes ground: a hovering helicopter disappears.
5. **The transponder**, if the site has a secondary radar: its own way up and down, its antenna under the belly, and answers that mix.
6. **False plots** where the ground is strong; they almost never become tracks.

Same recording, same result: chance comes from generators keyed by the radar, its turn and the place, never from an identifier of the simulator, nor from the order of the calculation.

A detection makes a **plot**: position with the radar's own error, time, radar, and only what that radar measures. A 2D radar measures along the slant.

| Source | Altitude | Identity | Type | Side |
|---|---|---|---|---|
| Echo, 2D radar | no | no | no | no |
| Echo, 3D radar | yes | no | no | no |
| Mode 3/A, then C | with C | code only | no | no |
| Valid mode 4 | as the radar | no | no | friend |
| Flight plan matched to a code | as the radar | callsign | yes | from the plan |
| Declared by a controller | unchanged | as declared | as declared | as declared |

**Plots become tracks without help from the truth**: association by predicted position, speed and code, never by the simulator's identifier. An echo alone is only a track once
others confirm it; a valid answer is one at once. A code that is doubtful names nobody. A track nobody refreshes coasts, dashed, then is lost. The tracker's numbers (`P4041`) say
nothing, and the height that it guesses to place an echo is never told.

**On the ground**, only surface radars see an aircraft: one at each airport the side holds (where its aircraft were the first to stand), within 2.5 NM
and 60 m of the height of the airport. They give a shape, where it points, its speed, and the code if there is one; never a type or a side.

Every hidden aircraft has a **reason** (which radar, which ridge, how many feet too low, how many decibels its echo lacked): Debrief shows it, and tests check it.

## 5. Renderer
One wgpu pass in egui's paint callback: relief shading from the terrain, then map, sectors, history, vectors, leaders, symbols, labels, tools.
- Lines and symbols as instanced shapes with analytic antialiasing, sharp at any zoom and scale factor.
- Text from an atlas of signed distances. Font of the labels: B612 Mono (OFL, from github.com/polarsys/b612, licence kept beside it).
  Its characters are 0.65 em wide.
- Labels never overlap and never jump: a label keeps its place until it must move, moves as little as possible, and avoids symbols, leaders and vectors,
  in order of priority (conflict, assumed, announced, others). This is the hardest part and the one users judge first. Moved by hand, it stays.
- Colours of alerts follow FAA-HF-STD-010A: red for what needs action now, yellow for caution, never colour alone, contrast of 3:1 at least.

The scope is an instrument: no shadow, a relief that stays close to the plains, and colour only where it says something.
Who speaks is shown by two rings on the scope and moving bars in the radio panel: the owner wants both.
Bearings are read on its edges. A filter never hides what a radar sees, it only takes its label away.

Track states and colours (Night): not concerned `#8a979d`, announced `#f2aea6`, assumed `#f4f7f8`, concerned `#d8b14e`, in negotiation `#ff6999`,
declared hostile `#ff9a55`, conflict white on `#c1121c`. Sea `#0b1115`. The other values are in the mock-ups' sources.

Label, from Eurocontrol's EEC report 292: callsign and next sector / level, exit point, speed / cleared level, exit level / assigned heading and speed.
The label under the mouse is filled with the colour of its state and shows every field; each field answers to left, middle and right clicks.

## 6. ACMI, as documented by Tacview
UTF-8, BOM optional, `\n` or `\r\n`. First `FileType=text/acmi/tacview`, `FileVersion=2.x`. `#seconds` starts a frame, frames may come out of order.
`id,Key=Value,…` with a hexadecimal 64-bit id; `\,` is a comma; properties last until changed. `-id` removes. `//` is a comment. `0` is the recording:
`ReferenceTime`, and `ReferenceLongitude`/`ReferenceLatitude` to add to every position. `T` has 3, 5, 6 or 9 fields: longitude, latitude, altitude (m)
| + U, V | + roll, pitch, yaw | + roll, pitch, yaw, U, V, heading; an empty field is unchanged. Events: `0,Event=Destroyed|id|`, `LeftArea`, `Landed`,
`TakenOff`, `Message`, `Bookmark`, `Timeout`. Also distributed in a zip. Source: raia-software-inc.gitbook.io/tacview, "ACMI telemetry file format".
Live telemetry: TCP 42674, a text handshake, then the same stream.
