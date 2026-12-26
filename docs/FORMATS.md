# File formats

For those who want to plug something into WaveCtrl: another simulator, a terrain, an exercise. What is described here is what the program reads today; when this page and the code disagree, the code is right, and the page has a bug to report. To use the program, read the [guide](GUIDE.md).

| File | What it is | Read from |
|---|---|---|
| `name.acmi` | the recording: aircraft, radars, time | wherever you open it |
| `name.terrain` | heights of the ground, optional | beside the recording |
| `name.exercise.ron` | flight plans, weather, radio, orders already given, optional | beside the recording |
| chart | airfields, sectors, points | inside the program |
| `name.geojson` | lines and names of the user over the chart, optional | wherever you choose it |
| `profiles.ron`, `keymap.txt` | labels and keys of the user | the user's folders |

For `name.zip.acmi` and `name.txt.acmi` too, the files beside are called `name.terrain` and `name.exercise.ron`. One that exists and cannot be read stops the opening, with its reason: without its terrain, a recording would show what the mountains hide.

**Units.** Every name says its unit: `_m` metres, `_ft` feet, `_nm` nautical miles, `_kt` knots, `_s` seconds, `_deg` degrees. Levels are in hundreds of feet. Flat positions are metres east, then north, on the simulator's own map.

**`.ron` files** are text in [RON](https://github.com/ron-rs/ron): `(field: value, …)`, lists in `[…]`, `Some(…)` or `None` for what may be absent, `//` for comments. A field that the program does not know is ignored in silence: check the spelling.

## ACMI recording

This is [Tacview's format](https://raia-software-inc.gitbook.io/tacview), version 2.x, plain or in a zip. A program that writes this can already send its traffic to WaveCtrl.

```
FileType=text/acmi/tacview
FileVersion=2.2
0,ReferenceTime=2026-12-24T09:00:00Z
0,ReferenceLongitude=41
0,ReferenceLatitude=42
0,Title=Morning
#0
301,T=0.87|0.51|0|0|0|0|-14807.9|30002.4|0,Type=Ground+Static+AntiAircraft,Name=55G6 EWR,Pilot=EWR Zugdidi,Color=Blue
101,T=0.05|0.52|5486|0|0|96|-82000|31000|96,Type=Air+FixedWing,Name=F-16C_50,Color=Blue,Squawk=4201
#1.5
101,T=0.0539|0.5196|||||-81670|30965|
-101
```

**Lines**

| Line | Meaning |
|---|---|
| `FileType=…`, `FileVersion=2.…` | the first line is required exactly; another major version is refused |
| `#12.5` | what follows happens 12.5 s after `ReferenceTime`. Frames may be out of order. Second 0 of the recording is the first frame, rounded down to the second |
| `id,Key=Value,…` | an object, `id` in hexadecimal. A property lasts until it changes |
| `0,Key=Value,…` | the recording itself |
| `-id` | the object is gone. The same identifier may come back as another object |
| `// …` | comment |

`\,` is a comma inside a value, and a `\` at the end of a line continues it on the next one. UTF-8, with or without a byte order mark, `\n` or `\r\n`. A line that makes no sense is skipped and counted; the status bar says how many. A file over 2 GB is refused. In a zip, the first file that ends in `.acmi` or `.txt` is read.

**Properties of the recording**: `ReferenceTime`, `ReferenceLongitude` and `ReferenceLatitude` (added to every position), `Title`, `Event`. Events are `Kind|id|…|text`, with `Destroyed`, `LeftArea`, `Landed`, `TakenOff`, `Message`, `Bookmark`, `Timeout`. Only `Destroyed` changes something: a destroyed radar goes silent.

**`T`**, the position, has 3, 5, 6 or 9 fields. An empty one means unchanged.

| Fields | Content |
|---|---|
| 3 | longitude, latitude, altitude |
| 5 | longitude, latitude, altitude, U, V |
| 6 | longitude, latitude, altitude, roll, pitch, yaw |
| 9 | longitude, latitude, altitude, roll, pitch, yaw, U, V, heading |

Longitude and latitude are in degrees, altitude in metres above the sea, U and V in metres east and north on the simulator's flat map. **Write U and V if you have them**: bearings and distances are then those of the cockpit. **Write longitude and latitude as well**: they place the chart under the traffic. Without U and V, positions are projected on a plane around the reference point. Without a heading, it is worked out from the movement.

**Properties of an object**

| Key | Used for |
|---|---|
| `Type` | tags joined by `+`. `Air` makes an aircraft, `Rotorcraft`, `Drone`, `Heavy`, `Light` choose the size of the echo of an unknown type, `Parachutist` is left out, `Bullseye` marks the bullseye |
| `Name` | the DCS type. It chooses the shape that gives the echo (`docs/radar/targets.md`), or makes the object a radar (`crates/wave/data/radars.ron`) |
| `Pilot` | the name of a radar. Never shown for an aircraft |
| `Color` | the side, `Blue` or `Red`. It wins over `Coalition` |
| `Coalition` | the side when there is no colour: `Allies` or `Blue`, `Enemies` or `Red`, `Neutrals` or `Neutral` |
| `Squawk` | mode 3/A code, up to four octal digits. Empty: the transponder is off. Without this property the aircraft has neither code nor mode C altitude, but still answers in mode 4 to the radars of its side that ask, which shows a friend and nothing more |
| `Group` | read, not used yet |

Names, types, pilots and sides of aircraft never reach the controller's screen. Debrief alone shows the types of those that no radar saw.

The controller is always on the blue side. **A recording without a blue radar shows an empty scope**, unless an airfield is given a radar in the settings of Approach. The `Name` of a radar must be one of the `kinds` of `radars.ron`: `55G6 EWR`, `1L13 EWR`, `FPS-117`, `E-3A`, `A-50`, `E-2C`, `Hawk sr`, `Patriot str`, `Stennis`…

## Terrain file

Binary, little-endian, 40 bytes then the heights:

| Bytes | Type | Content |
|---|---|---|
| 0 to 7 | text | `WCTERR01` |
| 8 to 11 | `u32` | columns, 2 to 32,768 |
| 12 to 15 | `u32` | rows, 2 to 32,768 |
| 16 to 23 | `f64` | west edge, metres |
| 24 to 31 | `f64` | south edge, metres |
| 32 to 39 | `f64` | size of a cell, metres |
| 40 to the end | `i16` each | heights in metres, row by row from the south, each row from the west |

The edges are in the same flat metres as the U and V of the recording. The first height is that of the south-west corner itself, and heights between points are interpolated. The size of the file must be exactly 40 + 2 × columns × rows bytes. Beyond the edges, the ground keeps the height of the edge.

```python
import struct

def write_terrain(path, west_m, south_m, cell_m, rows):
    """rows: lists of whole metres, the southern row first."""
    with open(path, "wb") as file:
        file.write(struct.pack("<8sIIddd", b"WCTERR01", len(rows[0]), len(rows), west_m, south_m, cell_m))
        for row in rows:
            file.write(struct.pack(f"<{len(row)}h", *row))
```

The sample has cells of 463 m, a quarter of a nautical mile. Its line of sight can be checked against `samples/senaki.sight.csv`.

## Exercise file

What goes with a recording and is not in it. **File > Save the Exercise As…** writes one with every order given so far. The types are in `crates/picture/src/exercise.rs` and `flight.rs`; a full example is `samples/senaki.exercise.ron`.

```ron
(
    title: "First exercise",
    position: "SA",
    variation_deg: Some(0.0),
    weather: [
        (airfield: "Senaki", wind_from_deg: 110, wind_kt: 8, qnh_hpa: 1015, is_new: false),
    ],
    plans: [
        (
            callsign: "ENFLD11", spoken: "Enfield 1-1",
            short_type: "F16C", aircraft_type: "F-16C", aircraft_count: 2, wake: "L",
            code: Some(4201), is_friend: true,
            from: "Batumi", to: "Kutaisi",
            entry_point: "OSTIR", entry_time_s: Some(34560), entry_level: Some(180), previous_sector: "BT",
            exit_point: "KTS", exit_level: Some(220), next_sector: "KC",
        ),
        (callsign: "COLT21", spoken: "Colt 2-1", code: Some(4256), to: "Kobuleti", next_sector: "TW", exit_point: "KBL", approach: Break(Left)),
    ],
    commands: [
        (time_s: 0.0, subject: Callsign("ENFLD11"), order: Assume),
        (time_s: 30.0, subject: Callsign("ENFLD11"), order: Level(160)),
        (time_s: 45.0, subject: Callsign("ENFLD11"), order: Ask(sector: "KC", level: 110)),
        (time_s: 60.0, subject: Track(4014), order: Declare(identity: Hostile, by: "SA")),
    ],
    channels: [
        (frequency: "132.000", name: "Senaki Approach", is_listening: true, is_speaking: true),
    ],
    controllers: [
        (position: "Senaki Approach", frequency: "132.000", person: "you"),
    ],
    messages: [
        (time_s: 20.0, from: "iris", text: "ENFLD11 is yours at the boundary"),
    ],
)
```

Every field of the file may be left out, and so may every field of a plan. In `weather`, `commands`, `channels`, `controllers` and `messages`, all the fields of an entry are required. Times are seconds since the start of the recording, except `entry_time_s`.

| Field | Content |
|---|---|
| `title` | shown in the title bar, instead of the one of the recording |
| `position` | code of the sector you hold. By default the first sector of the chart |
| `variation_deg` | magnetic variation, positive to the east, instead of the one of the chart |
| `weather` | for each airfield, by its name in the chart: wind (magnetic) and pressure. `is_new` shows it in amber until it is clicked |
| `plans` | the flight plans, below |
| `commands` | orders already given, below |
| `channels` | rows of the radio panel. `frequency` is text, as the chart writes it; `is_listening` is RX, `is_speaking` TX |
| `controllers` | who is there. `person: "you"` is the reader |
| `messages` | what the others write, shown from its time on |

**A plan**

| Field | Content |
|---|---|
| `callsign` | in the label, `ENFLD11`. One word, unique |
| `spoken` | in the phrases of Approach: `Enfield 1-1` |
| `short_type`, `aircraft_type` | `F16C` in a label, `F-16C` in the panels |
| `aircraft_count` | of the formation |
| `wake` | `L`, `M` or `H` |
| `code` | `Some(4201)`, written without zeros in front: 0123 is `Some(123)`. **This is what joins the plan to an aircraft**: a code used by two plans or by two aircraft joins nothing |
| `is_friend` | a plan of your side: Air defence then shows an assumed friend |
| `from`, `to` | airfields. `to`, by its name or code in the chart, puts the flight in the sequence of Approach |
| `entry_point`, `entry_level` | where and at which level it enters your sector |
| `entry_time_s` | seconds of the **day**: 34560 is 09:36 |
| `previous_sector`, `next_sector` | codes of sectors |
| `exit_point`, `exit_level` | where it leaves. `ILS07` stands for the final of runway 07 |
| `approach` | `Straight`, `Break(Left)` or `Break(Right)` |

A plan alone puts nothing on the scope. `Announce` in the commands puts the flight in the "Sector inbound" list.

**A command** is `(time_s, subject, order)`. The subject is `Callsign("ENFLD11")` for a flight with a plan, or `Track(4014)` for an echo, by the number that the scope shows after its `P`.

| Order | |
|---|---|
| `Announce`, `Assume`, `Concern`, `Release` | who works on the flight. `Concern` is "Keep in View" |
| `Transfer("KC")` | to a sector |
| `Level(160)`, `ExitLevel(180)` | cleared level, exit level |
| `Heading(Some(90))`, `Heading(None)` | magnetic heading, own navigation |
| `Speed(Some(250))`, `Speed(None)` | knots, free speed |
| `Direct("VEKTA")` | to a point or an airfield of the chart |
| `Approach(Straight)`, `Approach(Break(Left))` | how it arrives |
| `Ask(sector: "KC", level: 110)`, `AcceptAsk`, `RefuseAsk` | a neighbour asks for an exit level, and the answer |
| `Declare(identity: Hostile, by: "SA")` | `Pending`, `Unknown`, `AssumedFriend`, `Friend`, `Neutral`, `Suspect` or `Hostile`; `by` is the position that says it |
| `DeclareCount(2)`, `DeclareType("SU27")` | in the opinion of a controller; `0` and `""` take it back |
| `MatchPlan("ENFLD11")`, `UnmatchPlan` | gives a plan to an echo by hand |
| `Name("Bandit")`, `Note("late")` | `""` takes it back |

`DeclareHostile`, `DeclareFriend`, `DeclareNeutral` and `DeclareUnknown` are read from older files. Do not write them.

What you do on a recording is kept in `sessions/<name>-<size>-<hash>.ron`, in the user's folder, as `(title, time_s, commands)` with the same commands.

## Chart

The charts are inside the program: changing one means building it again. `crates/app/data/georgia.ron` is that of the sample, sectors included. `crates/app/data/theatres/*.ron` are the real theatres, each with a picture of its heights, made by `tools/make_theatres.py`. The types are in `crates/picture/src/chart.rs`. Positions are **nautical miles** east and north of the origin, at one minute of latitude for a mile. When it opens a recording, the program places the chart on the flat map by means of the places that the recording gives both ways.

| Field | Content |
|---|---|
| `name` | of the theatre |
| `origin_latitude`, `origin_longitude` | of the origin, in degrees |
| `variation_deg` | magnetic variation, positive to the east |
| `bullseye`, `bullseye_name` | used when the recording has no blue bullseye |
| `sea`, `coast` | closed polygons without islands inside, and the parts of them drawn as lines |
| `airfields` | name, code, position, elevation, the runway in use (name, true heading, length, glide path, decision altitude), `other_runways` (the middle and the same for each other end; optional) and its overhead pattern (height above the field, side, distance of the initial point, seconds between two breaks) |
| `points`, `beacons`, `airways` | named points, beacons without a name, pairs of names of points |
| `sectors` | name, code of two letters, frequency, limits, place of the name. The first one is the default position. A neighbour has empty limits; one whose name is at `(0.0, 0.0)` is not drawn |
| `minimum_areas` | lowest level, limits, place of the number |
| `airfield_radars` | name, position, height of the mast. They exist in no recording: the chart declares them |

## Local procedures

What a group agreed on for the airports it flies from. **File > Preferences… > Local procedures** takes the file, and `--procedures file.ron` for one run. It is read when a map has one of its stations. Keep it out of a public repository: `/local/` is ignored by git here.

```text
(
    name: "My squadron",
    variation_deg: 11.0,
    stations: [(name: "HOM", latitude: 36.0, longitude: -115.0)],
    points: [(name: "NORTH", from: "HOM", radial_deg: 350, distance_nm: 12, altitude: "9500+"), (name: "SOUTH", from: "HOM", radial_deg: 170, distance_nm: 9)],
    routes: [["NORTH", "SOUTH"]],
    circuits: [(airfield: "KHOM", altitude_ft: 3500, initial_nm: 5, break_towards_deg: 270)],
    channels: [(number: 4, name: "Tower", frequencies: ["327.000", "132.550"])],
    positions: [
        (code: "HT", name: "Home Tower", airfield: "Home", kind: Airfield, frequency: "327.000, 132.550"),
        (code: "RC", name: "Range Control", kind: Range, frequency: "377.800"),
    ],
    areas: [(name: "RANGE 1", holder: "RC", frequency: "341.925", limits: [(-115.5, 37.2), (-115.4, 37.2), (-115.4, 37.0)])],
)
```

| Field | Content |
|---|---|
| `variation_deg` | of the radials, east is positive |
| `stations` | where radials are counted from: TACAN, VOR |
| `points` | a magnetic radial and a distance from a station; `altitude` is written under the name, as you type it |
| `routes` | names of points, joined by lines |
| `circuits` | overhead pattern: code of the airfield, altitude above the sea, distance of the initial point, and where the breaks go whatever the runway (270: the west) |
| `channels` | proposed first in **Radio…**, with their number |
| `positions` | what controllers hold when they [work together](GUIDE.md#work-with-other-controllers), in place of those the program proposes: a code of two or three letters for the labels, a name, one or several frequencies. `kind`: `Airfield`, `Radar` or `Range` (which gets **Check In…** first) |
| `areas` | kept by a position, `holder`: corners as (longitude, latitude), and optionally `floor_ft`, `ceiling_ft`, `note`. The host's file counts, for everybody |

## Maps

Lines and names over the chart: airspace, ranges, minimum altitudes. The **+** of the **Sectors** panel takes [GeoJSON](https://geojson.org) files, which geojson.io, QGIS and several aviation authorities write; `--map file.geojson` too, as many times as there are files. Each file is a layer, named like the file.

```json
{"type": "FeatureCollection", "features": [
  {"type": "Feature", "properties": {"name": "ELGIN", "stroke": "#9a9348"},
   "geometry": {"type": "Polygon", "coordinates": [[[-114.7, 37.0], [-114.2, 37.0], [-114.2, 37.5], [-114.7, 37.0]]]}}
]}
```

| Property | Content |
|---|---|
| `name` | written in the area, or at the point. A line has none, and an area too small on the screen for its name hides it |
| `stroke` | colour of the line and of the name, `#rrggbb`. Without it, that of the theme |

Places are longitude, then latitude, in degrees (WGS 84). Everything else in the file is ignored.

## profiles.ron

The label profiles made in the Labels view, in the [user's folder](GUIDE.md#files-on-your-computer). The program writes it; it can be copied to another computer. A damaged file is kept beside as `.bak`.

```ron
(
    profiles: [
        (
            name: "Mine",
            theme: Night,          // Night, Eurocontrol or American
            label_size: 12.5,      // points, 8 to 30
            symbols: Control,      // Control, or Identity as in Air defence
            is_hostile_red: false,
            styles: [
                (
                    kind: Assumed,
                    at_rest: Normal,
                    reduced: [[(shows: Callsign)]],
                    normal: [
                        [(shows: Callsign, is_bold: true, clicks: (left: OpenFlight, middle: Assume)), (shows: NextSector)],
                        [(shows: Level, clicks: (left: LevelMenu, wheel: UpOrDown10)), (shows: GroundSpeed)],
                    ],
                    extended: [[(shows: Callsign), (shows: Squawk)]],
                ),
            ],
        ),
    ],
)
```

A label is a list of lines, a line a list of fields. A kind of flight that is not in the file is as in the built-in profile. A field written without `clicks` answers to no click. The names of fields, conditions, colours and actions are in `crates/scope/src/label.rs`.

## keymap.txt

One action a line, read at the start of the program. **Help > Keyboard Shortcuts…** says where the file goes; it does not exist until you write it.

```
# my keys
Assume = A
Transfer = T, F7
PlayPause = Space
Practise = Ctrl+Shift+N
DeclareHostile =
```

A line replaces all the keys of its action; nothing after `=` leaves it without any. Several keys are separated by commas. A key given here is taken away from the action that had it. The modifiers are `Ctrl` (Command on a Mac), `Shift` and `Alt`. Keys that are not letters, digits or `F1`… have names: `Space`, `Enter`, `Home`, `Plus`, `Minus`, `Equals`, `Comma`, `Period`, `ArrowLeft`, `ArrowRight`, `ArrowUp`, `ArrowDown`. The digits 1 to 9 belong to the saved views. A mistake is told in the status bar, with its line.

The actions:
- **Files**: `OpenRecording` `Practise` `CloseRecording` `SaveExercise` `SaveProfile` `Preferences` `Exit`
- **Views**: `ShowControl` `ShowLabels` `ShowCoverage` `ShowApproach` `ShowDebrief` `ZoomIn` `ZoomOut` `CentreOnPosition` `ShowAirport` `NorthUp` `RotateLeft` `RotateRight` `SaveView` `HidePanels` `LargerInterface` `SmallerInterface` `UsualInterfaceSize`
- **Windows over the scope**: `ToggleSectorInbound` `ToggleFinal` `ToggleAlerts`
- **Layers**: `ToggleRelief` `ToggleRings` `ToggleSectors` `TogglePoints` `ToggleRadars` `ToggleGround` `ToggleHistory` `ToggleVectors` `ReplaceLabels`
- **Tools**: `ToolSelect` `ToolMeasure` `ToolSeparation` `ToolCircle` `CommandLine` `CommandPalette`
- **Traffic**: `Assume` `Transfer` `DeclareHostile` `DeclareUnknown` `AcknowledgeConflict`
- **Playing**: `PlayPause` `Faster` `Slower` `JumpBack` `JumpForward` `ForgetOrders`
- **Help**: `ShowWelcome` `Shortcuts` `About`

## Starting it from another program

```
wavectrl [recording.acmi] [--at seconds] [--lang en|fr] [--size WxH]
```

`--at` opens the recording at that second, paused. `--screenshot out.png` saves a picture of the window and quits; it neither reads nor writes anything of the user's.
