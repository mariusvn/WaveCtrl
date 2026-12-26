# <img src="assets/wavectrl-128.png" alt="" width="40" align="top"> WaveCtrl

**Control the traffic of your DCS missions, and see only what your radars see.** WaveCtrl is an air traffic control radar for
[DCS World](https://www.digitalcombatsimulator.com). Pilots fly, you hold the approach or the tower: you follow them on the scope, you talk
to them on the radio, and you bring them home.

It is one program, drawn by your graphics card, in English or French. It is the sibling of [rosm](https://github.com/mariusvn/ROSM) and
[landleft](https://github.com/mariusvn/Landleft).

![Traffic around Senaki: labels, the final seen from the side, the radio, and a neighbour who asks for a level](docs/control.webp)

The project is young: nothing has been released yet, and you have to [build it](#building). You do not need DCS to try it: fifteen minutes of
invented traffic come with it.

## If no radar sees it, neither do you
This is the rule everything else follows. An aircraft is on your scope when a radar of your side detects it: an early warning radar, an AWACS, a
ship. Behind a mountain, below the horizon, too low or too slow, it is not there.

- **An echo is only an echo.** It has no name, no type and no side until something gives them: a transponder, a flight plan, or you.
- **Mountains count.** The twelve theatres of DCS are in the program, with their relief. **Coverage** shows what each radar sees at any altitude, and
  which ridge hides the rest.
- **The wave itself is worked out.** At each turn of each antenna, WaveCtrl computes what comes back: relief, reflections, the shape of the aircraft and how it
  is banked, the echoes of the ground, the filters of that radar. The **inspector** (I) shows it.
- **You lose them for real.** A track that no radar sees any more goes on by guess for a minute, then leaves the scope.

## Follow a mission while it is flown
File → Connect to a Server, the address of the computer that runs the mission, and the traffic is there a second or two later. It comes through the
real-time telemetry of [Tacview](https://www.tacview.net). You can go back in time while the others go on flying, and **Live** brings you back.

Tacview recordings (`.acmi`) open too, and play as a radar would have seen them.

## Talk to your pilots
WaveCtrl speaks [SRS](http://dcssimpleradio.com) by itself, on up to ten frequencies: hold the tower and the approach at once, and speak on one or on
both. It proposes the frequencies of the airfields around you. When a pilot speaks, their aircraft lights up on the scope, if a radar sees it.

## Down to the parking stand
Press End, and you are above the airport. If DCS is on your computer, this is its own ground: the axes of the taxiways, the numbers of the stands, the
marks of the runway. When somebody is about to land on a runway that is not free, it turns red.

Without DCS, only the runway in use is drawn. **Missing Layers**, in yellow after the menus, says what else is not there, and lets you say where DCS is.

![Nellis from close: painted lines, numbered stands, aircraft on the parking](docs/ground.webp)

## The airspace is already there
Approaches and control regions come with every theatre. Over Nevada you also get class B, restricted areas, and the ranges of the NTTR if DCS is
installed. Hide what you do not need, change the order, or drop in your own areas as GeoJSON files.

![Nevada: the ranges in yellow, class B around Las Vegas in blue, and the list of layers on the right](docs/nevada.webp)

Your squadron has its own points, routes, circuit and channels? Write them once in [a file](docs/FORMATS.md#local-procedures), and everybody who opens it
has them on the map and in the radio.

## Give a clearance the way you like
Click a level in a label, drag the aircraft to where it should head, turn the wheel over a speed, or type `COLT21 C60 H120`. Menus look five minutes
ahead: a level says "Free", or who is in the way. If one of your
flights is about to pass too close to another, a red box says it, up to two minutes before.

**Approach** follows them down to the runway: the glide path from the side, the overhead pattern, who lands after whom, and how fast to ask them to fly.

Every label can be taken apart: drag a field to move it, choose its colours, when it shows and what each mouse button does.

![The label editor: the fields, when they show, and what the label becomes under the mouse or in conflict](docs/labels.webp)

## Find out what you missed
When the mission is over, **Debrief** shows the truth: the aircraft that nobody saw, and why each radar missed them. Go back to any order you gave, or to
the moment a conflict began.

![Debrief: a helicopter that hovered, too slow to be seen, and the list of what was done](docs/debrief.webp)

## Add what your squadron needs
A plugin is one file, written in Rust, that adds its own panels, tools, alerts or orders. It sees what you see and nothing more, tells you what it asks
before you turn it on, and if it crashes, the radar does not notice. [Write one](docs/WRITING_PLUGINS.md), or start with those of the `plugins` folder:
one draws the way to an intercept, one warns when a flight leaves its level, one brings back the screen of an old military tower.

![The screen of a tower as in the days of Windows XP: runways, winds, altimeter](docs/tower-conditions.webp)

## Light on your computer
DCS already takes most of it. WaveCtrl is made to run beside it:

| | |
|---|---|
| **500 aircraft with their labels** | 0.8 ms of processor for an image, at 2560 × 1440 |
| **Paused** | it draws nothing, and takes next to nothing |
| **An hour of recording** | read in half a second, then you can jump anywhere in it |
| **On the disk** | one file of about 65 MB, theatres included |

*The measures and how to take them again are in [JOURNAL.md](JOURNAL.md).*

## Trying it
1. [Build it](#building) and start it.
2. Click **Practise Without DCS**. You hold Senaki Approach, and Space pauses.
3. Around 09:43, two aircraft are going to pass too close. Do something about it.

The [guide](docs/GUIDE.md) explains the rest in some ten minutes, without any knowledge of air traffic control
([en français](docs/GUIDE.fr.md)).

For a real mission, install Tacview, turn on **Real-Time Telemetry** in DCS (Options → Special → Tacview), then File → Connect to a Server, or:

```
wavectrl --connect 127.0.0.1
```

### Known limits
- The aircraft of the AI do not obey you. You control human pilots, by voice.
- One controller at a time: several windows can follow the same mission, but they do not share anything yet.
- Tacview gives a computer the whole mission, both sides. WaveCtrl hides what you should not see, but it cannot stop somebody from looking elsewhere.
- The radars are ours, not those of DCS: they follow what is published of the real ones, and were not compared with the simulator. Weather and jamming
  do not act on them.
- At low altitude among mountains, the drawing of Coverage stops too early. A click on the map gives the right answer.
- It is made and used on Windows. It was tried on Linux, and never yet on a Mac.
- It is made for simulation. The airspace is simplified and may be out of date: never use it for a real flight.

## Building
It needs a recent stable Rust toolchain (edition 2024). On a bare Debian or Ubuntu, run `sh tools/setup-linux.sh` first.

```
cargo run --release -p wavectrl
```

`cargo test --workspace` runs the tests. Those of the plugins need `rustup target add wasm32-unknown-unknown` once.

| Crate | Role |
|---|---|
| `feed` | reads Tacview, recorded or live |
| `world` | the truth of the mission: aircraft, sides, terrain |
| `wave` | the physics: waves, echoes of aircraft and ground, receivers |
| `radar` | what the radars detect of the mission, and the tracks they make |
| `picture` | what a controller may know: tracks, plans, orders, charts |
| `scope` | the drawing of the scope |
| `srs` | the radio |
| `plugin` | runs the plugins, apart from everything else |
| `wavectrl-plugin` | what those who write one use |
| `app` | the `wavectrl` program: window, panels, views |

`scope` never depends on `world`: the code that draws has no way to reach what the radars did not see.

The look, the dialogs and the translations come from [Casing](https://github.com/mariusvn/Casing), shared with rosm and landleft. The design is in
[PLAN.md](PLAN.md), the steps in [ROADMAP.md](ROADMAP.md), the choices and the doubts in [JOURNAL.md](JOURNAL.md), and the files it reads in
[docs/FORMATS.md](docs/FORMATS.md).

## How it is made
WaveCtrl is a personal project. AI was used to help me make it.

## Contributing
Bug reports and suggestions are welcome in the [issues](https://github.com/mariusvn/WaveCtrl/issues). A recording that shows the problem helps a lot.

## Licence
[MIT](LICENSE), except the data and the font listed in [NOTICE](NOTICE): relief from Copernicus, airspace from VATSIM and the FAA. No file of DCS is in
this repository: what comes from it is read on your own computer.

WaveCtrl is not affiliated with Eagle Dynamics, Tacview, SRS or VATSIM.
