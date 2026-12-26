# <img src="assets/wavectrl-128.png" alt="" width="40" align="top"> WaveCtrl

**An air traffic control radar for [DCS World](https://www.digitalcombatsimulator.com) that shows you what your radars see, and nothing else.**

Pilots fly the mission. You hold the approach, the tower or the ranges: you follow them on the scope, talk to them on the radio, and bring them home.
Alone or with other controllers, in English or in French.

![Traffic around Senaki: labels, the final seen from the side, the radio, and a neighbour who asks for a level](docs/control.webp)

[Try it without DCS](#try-it-without-dcs) · [Guide](docs/GUIDE.md) · [Guide en français](docs/GUIDE.fr.md) · [Write a plugin](docs/WRITING_PLUGINS.md)

[**Download it**](https://github.com/mariusvn/WaveCtrl/releases) for Windows, macOS (Apple Silicon) or Linux, or [build it yourself](#building).

## If no radar sees it, neither do you
Most tools draw every aircraft of the mission, then hide a few. WaveCtrl starts from the antenna. At each turn of each radar, it works out what comes back:

- **The wave** goes out over the real relief, reflects on the ground, bends over the ridges.
- **The aircraft** sends back an echo that depends on its shape and on how it is banked: small from the nose, bright from the side. 141 types of DCS have theirs.
- **The radar** has to find that echo among those of the mountains, with its own filters and its own threshold. 35 radars are described, from the airfield's to the AWACS.

So an aircraft fades behind a ridge, flashes in a turn, melts with its wingman, and can vanish when it hovers. When nobody sees it any more, its track goes on by
guess for a minute, then leaves the scope.

An echo is only an echo: no name, no type, no side, until a transponder, a flight plan or you say so.

### Look inside the radar
Press **I**. The inspector opens any of your radars on the mission you are looking at: the wave along the beam, everything the antenna hears, the signal against its
threshold, and the account of one echo, decibel by decibel.

![The inspector: the wave over the mountains with the shadow of the ridges, the raw picture of the antenna, and what is left of one echo](docs/inspector.webp)

**Raw video** (R) puts the same thing under the traffic, and **Coverage** (F3) draws where your radars are blind at any altitude. How it is computed, and what it was
checked against, is in [docs/RADAR_ENGINE.md](docs/RADAR_ENGINE.md).

## Find out what you missed
When the mission is over, **Debrief** shows the truth: the aircraft that nobody saw, and for each radar, why. "Ridge at 31 NM, 74 dB missing." Every order you gave is in
the list; click one to go back to it.

![Debrief: two helicopters that no radar saw, one in a valley and one hovering, with what each radar lacked](docs/debrief.webp)

## Control with your friends
A tower, an approach and a range control on the same sky, each at home. One of you is linked to the mission and sends a code; the others paste it, and need neither DCS nor
Tacview.

- **Hand flights over**: offer, accept, refuse, point out, ask a neighbour for a level.
- **Talk without Discord**: a voice line between controllers, messages, drawings on the map.
- **Hold several positions** at once, each with its own frequencies and flights.
- **Run the ranges of Nellis**: Blackjack and the 55 areas of the NTTR are ready, with check-in, and a warning when somebody enters without a clearance.

Blue and red can be controlled in the same session: each side only receives its own picture. A server without a window can stay up beside DCS (`wavectrl --serve`).

![Blackjack over the Nellis ranges: three hot areas, a flight offered by Nellis Control, a message and a colleague who speaks](docs/together.webp)

## Made for working traffic
- **Live missions**, a few seconds behind DCS, through the real-time telemetry of [Tacview](https://www.tacview.net). Go back in time while the others go on flying. Tacview
  recordings (`.acmi`) open too, and play as a radar would have seen them.
- **The radio is inside.** WaveCtrl speaks [SRS](http://dcssimpleradio.com) by itself, on up to ten frequencies. When a pilot speaks, their aircraft lights up, if a radar sees it.
- **Clearances the way you like**: click a level in the label, drag the aircraft to its heading, turn the wheel, or type `COLT21 C60 H120`. Menus look five minutes ahead and say
  who is in the way.
- **Conflicts** are announced up to two minutes before.
- **Approach** follows them to the runway: glide path, sequence, spacing, and the overhead break.
- **The twelve theatres** come with their relief, airfields and airspace. Add the points, routes and channels of your squadron from [a file](docs/FORMATS.md#local-procedures).

| | |
|---|---|
| ![Nellis from close: painted lines, numbered stands, aircraft on the parking](docs/ground.webp) | ![Nevada: the ranges in yellow, class B around Las Vegas in blue, and the list of layers](docs/nevada.webp) |
| **Down to the parking stand.** With DCS on your computer, its own taxiways, stands and paint. An occupied runway turns red when somebody is about to land on it. | **Airspace from the start.** Approaches and control regions everywhere, class B and restricted areas over Nevada, and your own GeoJSON files. |
| ![The label editor: the fields, when they show, and what the label becomes under the mouse or in conflict](docs/labels.webp) | ![The screen of an old military tower, made by a plugin: runways, winds, altimeter](docs/tower-conditions.webp) |
| **Labels you can take apart.** Drag a field to move it, choose when it shows, its colours, and what each mouse button does. | **Plugins in Rust.** Panels, tools, alerts, or a whole tower screen like this one. A plugin sees what you see and nothing more, and if it crashes, the radar goes on. |

## Light beside DCS
DCS already takes most of your computer. WaveCtrl is drawn by the graphics card and stays out of the way:

| | |
|---|---|
| **500 aircraft with their labels**, at 2560 × 1440 | 0.5 to 0.8 ms of processor for an image |
| **Paused** | no processor at all |
| **An hour of mission**, 100 aircraft and 6 radars, down to the wave | worked out in 2.7 s, in the background |
| **A jump** anywhere in that hour | 40 ms at worst |

<sub>Measured on 4 cores at 2.1 GHz, and on a desktop computer for the 0.5 ms. Details in [JOURNAL.md](JOURNAL.md).</sub>

## Try it without DCS
Fifteen minutes of invented traffic come with the program.

1. [Install it](https://github.com/mariusvn/WaveCtrl/releases), start it, and click **Practise Without DCS**. You hold Senaki Approach; Space plays and pauses.
2. Around 09:43, two aircraft are going to pass too close. Do something about it.
3. Then press **F5**. A helicopter was there all along.

The [guide](docs/GUIDE.md) explains the rest in some ten minutes, without any knowledge of air traffic control.

**For a real mission**, install Tacview, turn on **Real-Time Telemetry** in DCS (Options → Special → Tacview), then choose File → Connect to a Server, or:

```
wavectrl --connect 127.0.0.1
```

## Good to know
- **The radars are ours, not those of DCS.** They follow what is published of the real ones and were not compared with the simulator. There is no weather nor jamming.
- **The aircraft of the AI do not obey you.** You control human pilots, by voice.
- **Some of it is young.** The radio was tried on a real SRS server, but not yet in conversation with a pilot, and shared sessions not yet between several homes.
- **Shared sessions are not encrypted.** Open them to people you trust. The inspector and the raw video are not available in them.
- **Tacview gives a computer the whole mission, both sides.** WaveCtrl hides what you should not see, but cannot stop somebody from looking elsewhere.
- **Coverage is cautious at low altitude.** Among mountains its outline stops too early; a click on the map gives the right answer.
- **Windows first.** It was tried on Linux, and never yet on a Mac.
- **For simulation only.** The airspace is simplified and may be out of date: never use it for a real flight.

## Building
You need Rust 1.98 or later. On a bare Debian or Ubuntu, run `sh tools/setup-linux.sh` first.

```
cargo run --release -p wavectrl
```

`cargo test --workspace` runs the tests; those of the plugins need `rustup target add wasm32-unknown-unknown` once.

## Under the hood
The rule of the scope is also a rule of the code. The mission is known to `world` and `radar`; what a controller may know is in `picture`; and `scope`, which draws, does not
depend on the first two. It cannot leak an aircraft that it has no way to name, and a test keeps it so.

| Crate | Role |
|---|---|
| `feed` | reads Tacview, recorded or live |
| `world` | the truth of the mission: aircraft, sides, terrain |
| `wave` | the physics: waves, echoes of aircraft and ground, receivers |
| `radar` | what the radars detect of the mission, and the tracks they make |
| `picture` | what a controller may know: tracks, plans, orders, charts |
| `scope` | the drawing of the scope, with wgpu |
| `together` | sessions with several controllers: host, guests, voice |
| `srs` | the radio |
| `plugin`, `wavectrl-plugin` | runs the plugins as WebAssembly, apart from everything else; what their authors use |
| `app` | the `wavectrl` program: window, panels, views |

More in [PLAN.md](PLAN.md) (design), [ROADMAP.md](ROADMAP.md) (steps), [JOURNAL.md](JOURNAL.md) (choices, measures, doubts) and [docs/FORMATS.md](docs/FORMATS.md) (files it
reads). The look, the dialogs and the translations come from [Casing](https://github.com/mariusvn/Casing), shared with its siblings
[rosm](https://github.com/mariusvn/ROSM) and [landleft](https://github.com/mariusvn/Landleft).

## Contributing
Bug reports and suggestions are welcome in the [issues](https://github.com/mariusvn/WaveCtrl/issues). A recording that shows the problem helps a lot.

WaveCtrl is a personal project. AI was used to help me make it.

## Licence
[MIT](LICENSE), except the data and the font listed in [NOTICE](NOTICE): relief from Copernicus, airspace from VATSIM and the FAA. No file of DCS is in this repository: what
comes from it is read on your own computer.

WaveCtrl is not affiliated with Eagle Dynamics, Tacview, SRS or VATSIM.
