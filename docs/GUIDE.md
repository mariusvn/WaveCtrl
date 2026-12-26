# WaveCtrl guide

[En français](GUIDE.fr.md) · [File formats](FORMATS.md)

WaveCtrl is an air traffic control radar for DCS World. You do not need to know anything about air traffic control to read this page: ten minutes or so are enough.

One thing first. For now WaveCtrl shows **recordings**, and missions that Tacview sends while they are flown. The aircraft follow their own path: they do not obey you, unless a human pilot hears you. You train your eye, your decisions and your words, and Debrief then shows what you could not see.

## Start in two minutes

Take the installer of your system from the [releases](https://github.com/mariusvn/WaveCtrl/releases). The first time on macOS, open it from System Settings → Privacy & Security → Open Anyway.

To build it instead, install Rust from [rustup.rs](https://rustup.rs), then, in the folder of the project:

```bash
cargo run --release -p wavectrl
```

The first build is long, the next starts are not. On a bare Debian or Ubuntu, run `sh tools/setup-linux.sh` once before.

![The welcome card](progress/welcome.png)

### Practise without DCS

Click **Practise Without DCS** on the welcome card. Fifteen minutes of invented traffic around Senaki, in Georgia, start to play. You hold Senaki Approach. Space pauses, the line at the top moves in time.

Three moments worth a look:

| Time | What happens |
|---|---|
| 09:42 | `HAWG41` and `UZI31` are on final to Kobuleti: open **Approach** (F4) |
| 09:43 | a conflict between `DODGE11` and `HERKY51` |
| 09:48 | `COLT21` lands at Kobuleti by an overhead break |

### Open one of your own flights

Tacview records DCS missions in `.acmi` files. Open one with Ctrl+O, or drop it on the window; `.zip.acmi`, `.zip` and `.txt` work too. The radars of the **blue** side found in the recording (early warning radars, AWACS, search radars of missile sites, ships) become yours.

A DCS recording holds neither transponder codes nor flight plans. So:
- those of your side still answer in mode 4 to the radars that ask: a disc instead of a cross, and **Friend** in the Flight panel, without name nor type;
- aircraft are called `P4001`, `P4002`… instead of by their callsign;
- their altitude is known only when a radar that measures it sees them, such as an AWACS;
- you work them as any other flight, with the mouse or the command line: `P4001 C160 H090` takes the aircraft and gives it a level and a heading. When you know who it is, **Identify…** gives it a name or a flight plan.

What you do on a recording is saved, and the recording opens next time where you stopped, paused. **Session > Forget What I Did** starts again from nothing; the former file is put aside in the `sessions` folder, not deleted.

### Maps and mountains

![The Persian Gulf, with invented traffic](progress/persian-gulf.png)

The program holds twelve theatres of DCS: Caucasus, Persian Gulf, Nevada, Syria, Normandy with the Channel, Marianas, Sinai, Kola, Afghanistan, Iraq, South Atlantic and Germany. A recording opens over the right one by itself, around the airfield your side uses, with its coast, airfields, runways and mountains. The status bar says "Terrain: Copernicus, 500 m cells".

- **Mountains hide aircraft.** They are the real ones, one height every 500 to 800 m, not those of DCS: a ridge may hide a little more or a little less. A `.terrain` file beside the recording comes first ([format](FORMATS.md#terrain-file)). Outside these theatres, the status bar says "No terrain: relief hides nothing", and the radars see as over a flat sea.
- **Runway in use.** The longest one at first, then the one on which the radars see traffic land, or the one that faces the wind when an exercise gives it. Choose another in the information bar or in the settings of Approach: it then stays.
- **Radars of airfields.** A recording does not say which airfields have one, so none has. In the settings of Approach, **Radar** gives an approach radar of 60 NM to the airfield shown; the recording is opened again with it. Without any radar on your side, the scope stays empty.
- Real theatres come with their airspace (the **Sectors** panel), but without points nor airways: add those of your group from [a file](#the-procedures-of-your-group).

### Follow a mission while it is flown

<!-- live -->

Tacview can send a mission while it is flown (its *real-time telemetry*). Choose **File > Connect to a Server…**, type the address of the computer that sends it, the port (42674 unless it was changed) and the password if there is one, and choose your side. From a terminal: `wavectrl --connect 10.0.0.2`.

- What you see is one to five seconds old; the status bar says how much. You may go back in time; **Live** brings you back to the present.
- If the link is cut, the program tries again by itself.
- **Debrief** stays closed until the mission is over, or until you leave it: it would show you the enemy.
- What you do in a live mission is not saved.

It was tried with DCS and Tacview on the same computer. If the link fails, please tell us.

### Work with other controllers

<!-- together -->

Several controllers, each at home, on the same sky: the same aircraft, the same numbers, a voice line and messages. Only one of you is linked to DCS; the others need neither DCS nor Tacview.

**Open a session.** Join the mission (above), then **Session > Work Together…**, your name, **Open the Session**. You get one code for blue and one for red: paste them on Discord. The program opens the port of your router itself (UPnP) and says whether it worked. If not, open TCP port 10320 by hand, or use a private network such as Tailscale.

**Join one.** **Join a Session…** on the welcome card, paste the code, choose your positions.

**Positions.** Click several to hold them together, each on its own frequencies: the radio listens and speaks on all of them (the **Radio** panel silences some). A position that nobody holds is closed: nobody answers for it. A click on **Position**, at the top, changes what you hold at any time, and frequencies are corrected there for everybody. **Another One…** makes a new one.

**Several positions at once.** Nothing is "top down": each keeps its own frequencies, flights and areas, and the labels say which of yours has a flight.
- **Assume for …** names the position that takes a free flight: the one whose frequency the pilot is on, else your tower if the flight is low and close to its field, else whoever of you keeps the area where it flies, else your main one. The three dots give it to another one. A check-in goes to whoever of you keeps the area.
- When a flight goes on to another position of yours, **Move to …** comes before the neighbours.
- In **Controllers** your positions come first, with their number of flights. A click on one lets you speak on its frequencies alone, make it the main one, or close it.
- **Closing one** asks what becomes of its flights: they move to your main position, or stay with the one you close. Whoever opens it next finds them there; that is how you give a position to somebody who arrives. Its frequencies are not heard any more, and the others keep their switches.
- A message says as which position it is written: the one that has the flight, or the one that was written to.

| You want to | Do |
|---|---|
| Take a free flight | an order is enough, or F6 |
| Give it to a neighbour | **Transfer to…** in the Flight panel: they accept, refuse or pass it on |
| Give it to another position of yours | the three dots, then the position marked "yours too": it is done at once. The label says which one has it |
| Give an order to a neighbour's flight | the program says whose it is: **Ask**, or **Do It Anyway** |
| Show a flight without giving it | the three dots, **Point out to** |
| Speak to a controller | hold the microphone of their row, in **Controllers**; **T** answers whoever last spoke to you, else speaks to everybody. Pilots do not hear it |
| Write | the **Messages** panel (Ctrl+M); with a flight selected, the message is about it |
| Show a place, write a note, draw | right click on the map; **D** draws a line or a zone |
| Tell the runway, the wind, the pressure | click the airfield in the bar at the top |
| Undo | Ctrl+Z takes back your own last gesture, never somebody else's |

**Ranges (NTTR).** In Nevada the posts of Nellis, **Blackjack** and the 55 areas are ready. A flight comes to Blackjack: **Check In…** (F9), its areas, until when, **Cleared Tactical**; the area is hot for everybody. **Check Out**, then transfer it. An area is lent and asked for from its card (click its name, or the **Areas** panel). The program warns when an aircraft goes there without a clearance, or stays after its time. Elsewhere, draw a zone and choose **Make This Zone an Area…**.

**If the link is cut**, the traffic goes on by prediction, dashed, then goes away; everything comes back by itself, and your place waits three minutes, unless a colleague takes it over, with its flights. If the server begins another mission, everybody follows, with the same code.

**A permanent server**, without a window, beside DCS: its codes never change.

```bash
wavectrl --serve --connect 127.0.0.1 --name "My group"
```

It writes its codes, and keeps them in `server/codes.txt` among [your files](#files-on-your-computer). Add `--router` to have it open the port of the router, and `--port` or `--tacview-password` if you need them.

## What the scope shows, and what it does not

![The Control view](progress/control.png)

The rule of the program: **if a radar of your side detects an aircraft, you see it. If none does, you do not.**

An echo stays an echo. A radar gives a position; it does not say "Su-27, hostile". You only see what something or somebody really gave:

| Source | What you learn |
|---|---|
| Echo of a simple radar | a position, then a speed. `---` stands for the altitude |
| Echo of a 3D radar, such as an AWACS | the altitude too |
| Transponder | its code and its altitude |
| Code that matches a flight plan | callsign, type, route |
| Valid mode 4 answer | a friend, nothing more. No answer proves nothing |
| You | what you declare: hostile, neutral, a name, a number of aircraft |

**Why an aircraft disappears.** The program works out what each radar receives, at each turn of its antenna: the wave goes out, bends over the ridges, bounces off the aircraft and comes back among the echoes of the ground. So an aircraft is rarely seen or hidden for good:
- behind a ridge or below the horizon it fades first, and may come back for a turn or two;
- seen from the nose it is small, from the side it flashes;
- when it hovers, or flies across the beam of an AWACS, the radar takes it for the ground. An old radar may still see the blades of a helicopter;
- too far, right above the radar, or in the echoes of a mountain, it is lost;
- in close formation two aircraft may be a single echo.

A transponder is heard even from an aircraft that hovers, but not through a mountain, and it may fall silent for a turn or two while the aircraft banks hard: its antenna is under the belly. A radar can also be destroyed.

**A new echo waits.** An aircraft without a transponder appears at its second or third echo, a little after the first one: before that, it could be a rock.

When no radar sees it any more, its symbol becomes a dashed cross and moves on by guess. The label writes `CST` and the seconds. After one minute it is removed.

**Symbols.** A disc answers with a transponder. A cross is an echo only. An orange arrowhead was declared hostile. The dots are its former positions. The line ahead shows where it will be in one minute.

**The edges.** The numbers around the scope are magnetic bearings from the centre of the rings. A flight in line with 060 bears 060 from there.

**The status bar.** Under the mouse: latitude and longitude, bearing and distance from your airfield and from the bullseye. Then what you change most: range, speed vectors, history, levels. Click one to choose, or turn the wheel over the first three.

**The level filter** (L) thins out a busy scope. Aircraft outside the levels you chose keep their symbol, fainter, without label, vector or trail: a radar sees them, so they never disappear. Your flights, those that are announced or that you keep in view, conflicts, hostiles, suspects, emergencies and echoes without an altitude stay whole; so does the one under the mouse. The status bar is yellow as long as the filter is on, and it is off again at each start.

## Reading a label

```
COLT21 KB          callsign, next sector
096▼ OSTIR 34      level 9,600 ft, descending; going to OSTIR; 340 knots
060                cleared level: you told it 6,000 ft
H120               heading you gave; S250 would be a speed
```

Levels are in hundreds of feet, speeds in tens of knots. The cleared level is written only when it differs from the present one, and turns yellow after a minute if the aircraft is not on its way to it. A pink level is one that the next sector asks for: answer it in the **Coordination** panel.

The label under the mouse opens and shows more. `cfl`, `xfl`, `ahdg` and `asp` are empty places for a cleared level, an exit level, a heading and a speed: click them to give one.

| Colour | The flight |
|---|---|
| Grey | does not concern you, or is an unknown echo |
| Salmon | is announced: it will enter your sector |
| White | is **assumed**: it is yours, on your frequency |
| Ochre | still interests you: you transferred it, or you keep it in view |
| Orange | was declared hostile |
| Red | is in conflict |

Drag a label to move it: it stays there. **Traffic > Put Labels Back** undoes that. On a crowded scope, some labels shrink to one line or to nothing; zoom in, or put the mouse on the aircraft.

## Giving a clearance

Take the flight: click it, then F6 (**Assume**), or middle-click its callsign. An order from a menu or from the command line takes it by itself; the wheel and dragging do not, they are too easy to do by accident. When you have finished, F7 (**Transfer**) gives it to the next sector. Then choose the way you like.

**1. The label.** Click the level, the heading, the speed or the point: a menu opens. The level menu looks five minutes ahead and says what each level leads to: "Free", the distance to somebody in yellow, "Conflict with…" in red.

| Click on | Left | Middle | Right |
|---|---|---|---|
| Callsign | shows it in the Flight panel | assume | transfer, at once |
| Next sector | transfer, at once | | |
| Level, cleared level | level menu | clears it to the level it holds | exit level menu |
| Point | direct-to menu | | |
| Heading, speed | their menu | | |

**2. Dragging.** Drag the *symbol* of an assumed flight: the turn is drawn, and the heading is given when you release. Shift gives single degrees instead of fives. Release on a point or an airfield to send it direct there. Come back to the symbol, or press Escape, to give nothing.

**3. The wheel.** Over a level, a heading or a speed of an assumed flight, one notch is 10. Anywhere else the wheel zooms.

**4. The command line.** Press Enter, type, read what was understood, press Enter again. `ENFLD11 C160 S250` gives two orders. The beginning of a callsign is enough when only one flight fits, and none is needed for the selected flight. The up arrow brings back former lines.

| Word | Order |
|---|---|
| `A` | assume |
| `C160` | cleared to level 160 (16,000 ft) |
| `H090`, `H` | magnetic heading; alone: own navigation |
| `S250`, `S` | speed in knots; alone: free speed |
| `D VEKTA` | direct to a point or an airfield (`KBL`) |
| `D ILS07` | back to the ILS of its flight plan |
| `X180` | exit level, agreed with the next sector |
| `T`, `T KC` | transfer to the next sector, or to the one you name |
| `R` | release |
| `SI`, `BL`, `BR` | arrives straight in, break left, break right |
| `N text` | a note; it takes the rest of the line |
| `UNKNOWN` `NEUTRAL` `SUSPECT` `HOSTILE` `AFRIEND` `FRIEND` | what an echo is; `AFRIEND` is an assumed friend. `PENDING` takes it back |
| `COUNT 2`, `TYPE SU27` | how many aircraft in an echo, and which type, in your opinion |
| `?` | shows all these words |

The four `Level`, `Heading`, `Speed` and `Direct` boxes of the **Flight** panel do the same.

An order belongs to the moment when it was given. If you go back in time, it is not given yet; it comes back when the recording passes that moment again. Ctrl+Z takes your last order back, Ctrl+Y gives it again. Orders given in one line go together.

To say who an echo is, right-click its symbol. **Identify…** also gives it a name, a note or a flight plan. Declared hostile, `P4014` becomes `H4014`; the command line knows it by both names.

**Tools**, on the left: M measures a distance and a bearing (Shift keeps several), P shows how close two flights will pass (click both), H draws a 5 NM circle around the flight you click, S comes back to the arrow. Escape removes the measures.

**The radio** of a live mission is SRS (SimpleRadio Standalone). **File > Radio…** asks for the address of the SRS server, the password of its External AWACS Mode and your frequencies.
- **Several positions**: one line for each frequency, ten at most, with its name ("Incirlik Tower") and its volume. **Frequencies and Sound…**, at the bottom of the Radio panel, changes them without disconnecting. The six dots on the left of a line move it, with the mouse or the arrows.
- **Frequencies of airfields**: if DCS is installed on this computer, the list under your lines proposes those of the main airfield, then of all those of the map, the nearest first. A click adds them.
- **Microphone and loudspeakers**: choose the devices and their volume in the same place. **Hold to Hear Yourself** plays your voice back and sends nothing to the pilots.
- **RX**: listen to a frequency. **TX**: speak on it alone; Ctrl+click adds it to the others, or takes it out.
- To speak, hold the line of the microphone with the mouse. On Windows a key does the same: **right Ctrl** at first, while WaveCtrl's window is active. A box lets it work from DCS too.
- Who speaks is named if the server allows it and they are on your side; their aircraft lights up on the scope, if a radar sees it.
- The transponders of the pilots who are on SRS answer your radars: their code and altitude appear. Aircraft of the AI have none.
- To hear yourself, speak on 247.200: SRS servers send your voice back on this test frequency, unless they are set otherwise.

**The radio** of the practice is a fake: pilots light up when they read your orders back, but there is no sound, and your voice goes nowhere.

## The procedures of your group

A file can add to the map what your group agreed on: its points (FLEX, APEX…) with their altitude, its routes, its circuit and its radio channels. **File > Preferences… > Local procedures > Choose…**. The points also serve for directs and for the search, and the channels come first in **Radio…**. The format is in [FORMATS.md](FORMATS.md#local-procedures).

The **Sectors** panel, on the right, draws the airspace of the theatre: approaches and control regions everywhere, and over Nevada class B, restricted areas, minimum altitudes and, with DCS and its map on this computer, the ranges of the NTTR. **+** adds your own, from GeoJSON files ([format](FORMATS.md#maps)). The eye hides a layer, and the six dots move it: the first of the list is above the others. The Layers menu keeps one switch and one brightness for all.

## The ground of the airport

The **End** key shows from close the airport nearest to the middle of the scope; Home goes back. The wheel gets there too.

If DCS is installed on this computer, with the map, you see the real ground of DCS: aprons, axes of the taxiways, lines and numbers of the stands, marks of the runway. Without DCS, the runway in use remains.

**Missing Layers**, in yellow after the menus, says that something of the map is not there: DCS or its map was not found, or one of your own maps was moved. Click it to see what is missing and what to do. **Choose the Folder of DCS…** is for a DCS on another disk, or on a Mac or Linux computer that can open its folder. DCS does not have to be running. Everything else works without it.

The surface radar shows the aircraft at the airports of your side: a square, a line ahead, dots behind. The number is the speed in knots. The callsign or the code is written only if the transponder answers. An airport is yours if the first aircraft parked there were of your side. An aircraft on the ground cannot be selected yet.

**Runway occupied.** A yellow line surrounds the runway while an aircraft is on it. If another one is about to land there within 40 seconds, it turns red and a box says which. An aircraft that takes off, or rolls fast towards the other end, does not count.

**Radar > Airport Ground** hides all this, or changes its brightness.

## Conflicts and emergencies

![A conflict announced in 1 min 23 s](progress/conflict.png)

A red box warns when a flight you assumed will pass less than 5 NM and 1,000 ft from another in the next two minutes. Two flights on the same final are allowed 2.5 NM. **Acknowledge** (F8) closes the box; the two aircraft stay red as long as the danger lasts. There is no alert for an aircraft whose altitude is unknown. In the other views, a red sign beside their tabs says that there is one: click it to go and see.

The transponder codes 7500 (hijack), 7600 (radio failure) and 7700 (emergency) have a box too. The aircraft keeps its callsign. Click the title of a box, or use **View > Alerts**, for the list of all alerts, including codes used twice.

## Bringing an aircraft down

![HAWG41 on final](progress/approach.png)

**Approach** (F4) follows the selected flight, or the first to land. Above, the glide path seen from the side; below, the runway axis seen from above. The dashed lines are the limits. The wheel changes the distance shown.

**Sequence** says who lands after whom. **Spacing on final** warns when two aircraft get too close, and which speed to give. Everything in **Settings** can be changed, except the wind.

### The overhead break

![COLT21 downwind after its break](progress/overhead-break.png)

Military flights often arrive along the runway axis at 1,500 ft, turn hard over the runway (the break), fly back beside it (downwind), then turn to land. Announce it with `BL` or `BR`, with **Arrives** in the Flight panel, or in the Settings of Approach. A break that nobody announced is recognised too.

Approach then shows the pattern from above and the altitude to hold. When somebody else is on final, the band at the bottom says how to make room: hold at the initial, extend downwind, go around… On the scope of Control, the pattern is a dashed oval.

## What your radars cover

![Coverage at 3,000 ft](progress/coverage.png)

**Coverage** (F3) draws how far each radar sees at the altitude of the slider. Tick the radars you want. Click a place on the map: the program says from which altitude it is seen, by which radar, and draws the mountain that hides the rest. It is the way to know where somebody could come in unseen.

**Chance to be seen** replaces the edges by shades, for one radar and one size of aircraft, from a drone to an airliner: how often it is found in one turn of the antenna.

**Raw video** (R, or the **Radar** menu) puts under the traffic what the antenna hears before any computer has chosen: mountains, sea, noise, and the aircraft among them, drawn a little larger and brighter than they are. **Filtered** is the same after the radar has removed what does not move.

## Debrief

![Two helicopters that no radar saw](progress/debrief.png)

**Debrief** (F5) shows the truth: the aircraft that no radar saw, in purple, with the reason for each radar. Do not open it while you play, if you want to be surprised.

For the chosen aircraft, **Why** says what each radar lacked, in decibels (3 dB is a factor of two), and what happened in its last fifteen turns.

**Show** chooses between what you saw, what no radar saw, and both. **What you did** lists every order: click one to go back to it. The timeline at the bottom shows conflicts, radio, orders and lost radars.

**File > Save the Exercise As…** writes the flight plans and all your orders in a file. Beside a copy of the recording, under the same name, it can be given to somebody else.

## Inside a radar
**Inspector** (I, or the **Radar** menu) opens one radar and shows how it works, on the mission you are looking at. Esc goes back.
- **The wave along the beam**: a cut of the air, from the antenna to the end of its range. Bright is strong. The stripes come from the ground, which acts as a mirror; behind a ridge the wave bends down a little, then it is dark.
- **What comes back**: one turn of the antenna, raw or filtered.
- **Signal and threshold**: what the radar hears in one direction. What rises above the threshold is a detection.
- On the right, the radar, and the account of one echo: what was sent, what was lost on the way, what is left above the noise.

Drag the bearing in the round picture to look elsewhere. While a mission is live, only what your radars saw is there; the rest waits for Debrief. In a session with other controllers, neither the inspector nor the raw video is there: only the traffic is shared.

## Making it yours

**Labels** (F2) changes everything in a label: drag a field to move it, drag it out to remove it, click a name in the list to add it. On the right: when the field is shown, its colours, what each mouse button does. A built-in profile never changes: your first change makes a copy, which Ctrl+S saves. Four profiles are built in: Night, Eurocontrol, American terminal, Air defence.

**Air defence** says who an aircraft *is* instead of who controls it. The callsign of a flight you assumed is white.

![The Air defence profile](progress/air-defence.png)

| Shape above the symbol | Colour | Identity |
|---|---|---|
| nothing | light grey | pending: nobody has looked yet |
| square bracket, open downwards | pale yellow | unknown: somebody looked, and nothing says who it is |
| half circle, broken or whole | blue | assumed friend, friend |
| bar | green | neutral |
| arrowhead, broken or whole | orange | suspect, hostile. The Labels view has a red |

The program alone never says more than friend. Suspect and hostile are always your word.

**The rest.** The **Radar** menu switches the layers of the map and sets their brightness. **File > Preferences…** has the language, the size of the interface, the length of the speed vectors, magnetic north, colours for colour-blind eyes. Panels fold with a click on their title, move by dragging it, and can leave for another screen. **View > Panels** brings back one you closed; those that have nothing to say about your recording are grey there.

**Radar > Radars** marks where your radars stand. **Preferences > Scope > Tracks move** chooses between smooth tracks and tracks that jump at each turn of the antenna, as on a real scope. In Labels, the **…** of the Profile panel writes a profile in a file for somebody else, or adds one that you were given.

## Plugins

A plugin adds panels, tools, alerts, fields of labels or words of the command line to WaveCtrl. It is one `.wasm` file. **Tools > Plugins… > Add a Plugin…** takes it, then **Turn On** starts it: read first, in yellow, what it asks: to talk to a site, to raise alerts, to give orders in your name. Ctrl+Z takes its orders back as yours. A plugin sees what you see, never what your radars do not; it cannot touch your files, and if it fails, it is stopped and the radar goes on. Up to four of their panels are shown at once, in Control and Approach. They move, close and leave for another screen as the others do.

Its tools are in the strip on the left of the scope, its fields in the view Labels, its words in the list that `?` opens.

Four come with the source code. `closest-pairs` lists the aircraft that are the closest to each other. `intercept-line` is a tool: click a fighter, then its target, and read the heading, the distance and the time to meet it; right click to start again. `altitude-watch` warns when a flight leaves the level you cleared it to, and one click clears it to where it is; `BUST 400` in the command line warns at 400 feet. `tower-conditions` is the screen of an old military tower. On that one, a click on a wind, the altimeter, the ceiling or the visibility opens a dialog to set it; a click on a runway, a pattern, the departures or a piece of equipment switches it; the arrows change the letter of the ATIS, and **Runway** at the top follows the radar or chooses an end. How to build them, and to write yours: [WRITING_PLUGINS.md](WRITING_PLUGINS.md).

## Views and keys

A saved view keeps the place, the zoom, the rotation and the layers. Ctrl+1 to Ctrl+9 save one, 1 to 9 go to it, in Control and Debrief.

On a Mac, Ctrl is the Command key. Ctrl+F finds a flight, a point, a radar or any command by its name.

| Keys | |
|---|---|
| F1, F2, F3, F4, F5 | Control, Labels, Coverage, Approach, Debrief |
| Space | play or pause |
| `.` and `,` | faster, slower (up to 32 times) |
| Left and right arrows | 30 seconds back, forward |
| Enter | command line |
| Ctrl+F or Ctrl+Shift+P | search |
| F6, F7, F8 | assume, transfer, acknowledge |
| Ctrl+Z, Ctrl+Y | take the last order back, give it again |
| V, L | speed vectors, level filter |
| R, I | raw video, radar inspector |
| S, M, P, H | select, range and bearing, minimum separation, separation circle |
| `+` and `-`, Home | zoom, centre on your position |
| End | the airport from close |
| Ctrl+left, Ctrl+right, Ctrl+Home | turn the map, north up |
| Ctrl and `+`, `-`, `0` | size of the interface: larger, smaller, usual |
| F11 | hide the panels |
| Ctrl+O, Ctrl+S, Ctrl+Q | open a recording, save the label profile, quit |

**Help > Keyboard Shortcuts…** shows them all, and where the file that [changes them](FORMATS.md#keymaptxt) goes.

## Files on your computer

| | Windows | macOS | Linux |
|---|---|---|---|
| Your files | `%APPDATA%\wavectrl\data` | `~/Library/Application Support/wavectrl` | `~/.local/share/wavectrl` |
| `keymap.txt` | `%APPDATA%\wavectrl` | the same folder | `~/.config/wavectrl` |

In the first folder: `app.ron` (preferences, saved views, window), `profiles.ron` (your labels), `sessions` (what you did on each recording). Your recordings are never changed.

## Questions

**The scope is empty.** The recording has no blue radar that the program knows. In a recording you are always blue.

**Every aircraft is a `P` with a number.** Normal for a DCS recording: see [above](#open-one-of-your-own-flights).

**The altitude is `---`.** No radar that sees this aircraft measures altitude, and it has no transponder.

**A number changed.** The aircraft was lost for more than a minute, then found again. Nothing tells the radar that it is the same.

**My orders are gone.** You went back in time, before you gave them.

**Dragging an aircraft moves the map.** Assume it first (F6).

**A panel or a window is gone.** F11 shows the panels again, and **View > Panels** brings back one you closed. The windows over the scope (Sector Inbound, Final from the Side, Alerts) are in the **View** menu.

**The interface is in the wrong language.** It starts in that of your system, if it is English or French. **File > Preferences… > Language** changes it, the next time the program starts.

**Are the radars those of DCS?** No. They are closer to the real ones: DCS decides with simple rules, WaveCtrl works out the wave. Ranges, powers and beams were published for many of these radars and are assumed for others; the echoes of the aircraft are computed from simple shapes. Nothing was compared with DCS yet. [RADAR_ENGINE.md](RADAR_ENGINE.md) explains the calculation, and [radar/](radar) says where each number comes from.

**Something is wrong.** **Report a problem** on the welcome card (**Help > Welcome Card**). Add the recording if you can.

## Not built yet

These need DCS, and come later: joining DCS itself, detection asked of DCS itself, the comparison with DCS in Debrief.
