# Journal

One entry for each block, the newest first: what works, how it was checked, what was chosen and why, what is missing.

## Pour Marius : par où commencer
Tout le « Now » de la ROADMAP est fait, plus ce que tu as demandé en route (breaks militaires, affichages militaires) et une partie de la v1 de `FEATURES.fr.md`. À lancer :

```bash
cargo run --release -p wavectrl
```

L'accueil s'ouvre : **S'entraîner sans DCS** joue l'échantillon, inclus dans le programme. Pour tomber sur l'instant des maquettes :

```bash
cargo run --release -p wavectrl -- samples/senaki.acmi --at 300
```

1. **Contrôle** (F1) : clique le « 180 » de l'étiquette ENFLD11, tire le *symbole* d'un avion blanc pour lui donner un cap, tape `HERKY51 C160` en bas, Ctrl+F pour chercher, Espace pour jouer. L'alerte de conflit vient vers 09:43.
2. **Approche** (F4) : guide HAWG41 jusqu'au seuil. Vers 09:48, COLT21 fait un **break** à gauche à Kobuleti : circuit vu de dessus, branches, phrases.
3. **Profil militaire** : F2, « Défense aérienne », puis F1.
4. **Débriefing** (F5) : le Mi-24P et le Ka-50 qu'aucun radar ne voit, et pourquoi. **Couverture** (F3) : clique dans les montagnes. **Étiquettes** (F2) : tire un champ, `Ctrl+S`.
5. Puis ouvre un **vrai enregistrement Tacview de DCS** au Caucase : la carte, les côtes, le relief et les aérodromes viennent tout seuls (vérifié avec des coordonnées calculées, pas avec un vrai fichier). Les onze autres théâtres DCS sont là aussi. C'est ce que j'aimerais le plus que tu essaies. Il n'a ni plan de vol ni code : les avions s'appellent `P4001`…, et tout marche quand même sur eux (F6, menus, glisser, ligne de commande). Ctrl+Z annule.
6. **Une mission en direct** : Fichier > Se connecter à un serveur… reçoit la télémétrie temps réel de Tacview. Sans Tacview, dans deux terminaux : `cargo run -p feed --example fake_tacview -- samples/senaki.acmi`, puis `cargo run --release -p wavectrl -- --connect 127.0.0.1`.

Le mode d'emploi est dans `docs/GUIDE.fr.md`.

Images dans `docs/progress/`, recherche sur les radars militaires dans `docs/MILITARY.md`. Tes questions à trancher sont juste en dessous.

**Une partie n'est pas faite, exprès.** Pour le profil militaire, le calcul tactique (BRAA, groupes, « picture », menaces, interception) a été arrêté par un filtre de sécurité pendant son écriture. Je ne l'ai pas contourné. Si tu le veux, ce sera à toi d'en décider et de l'écrire autrement.

**Pas vérifié :** le programme sur un vrai Windows ou un vrai Mac (il y compile, voir « Platforms »), une vraie carte graphique, un vrai fichier DCS, un vrai serveur Tacview. Pas de CI, comme demandé.

## Pour Marius : contrôler à plusieurs
Tout est là : hôte, code, positions, transferts, zones du NTTR, messages, dessins, ligne vocale. Pour l'essayer **seul**, trois terminaux :

```bash
cargo run --release -p wavectrl -- samples/nellis.acmi --at 300 --serve
```

Il écrit un code « Blue WC-… ». Dans les deux autres, avec ce code :

```bash
cargo run --release -p wavectrl -- --join WC-… --name marius --position BJ,CR
```

```bash
cargo run --release -p wavectrl -- --join WC-… --name iris --position KE
```

Chez iris : clique VIPER21, puis **Transfer to Blackjack**. Chez marius : **Accept**, puis **Check In…**. Avec DCS : relie-toi à la mission, puis **Session > Travailler à plusieurs…**. Le mode d'emploi est dans `docs/GUIDE.fr.md`, « Contrôler à plusieurs ».

**Testé sous Windows et approuvé par Marius le 26 décembre 2026.** Dans mon environnement, box, micro et SRS étaient simulés, et cela marchait.

**À trancher :**
1. Nellis Tower, Ground, Clearance et Approach n'ont pas de fréquence dans le manuel public. Celle de la tour vient de DCS s'il est installé ; les autres se tapent une fois, ou se mettent dans le fichier de ton groupe (`docs/FORMATS.md`, `positions`). Tu me les donnes ?
2. En tenant plusieurs positions, on parle sur toutes les fréquences à la fois, comme à la FAA ; un clic sur **TX** ne garde que celle-là, Ctrl+clic en ajoute ou en enlève une. Préférerais-tu n'avoir que la principale au départ ?
3. Un voisin peut donner un ordre à ton vol par « Le faire quand même » (tout le monde le voit). Trop permissif ?

## Questions for the owner
Each has a choice made meanwhile.

**Radar**
1. *Su-27 `Red 27`*: the mock-up of Debrief says no radar sees it at 300 s. With plausible values EWR Zugdidi does (58 NM, 114 kt towards it), so it is shown. Nothing was forced. Turning its heading from 12° to 24° in `tools/make_samples.py` would hide it: do you want that?
2. Do you have real or DCS figures for the slowest speeds and the echo sizes? They are in `crates/wave/data/radars.ron`, each with its source or marked *assumed*, and in the shapes of `crates/wave/data/bodies.bin`.
3. Tracks move once a second, by prediction between two sweeps. A real display jumps at each turn of the antenna. Both exist now (**Preferences > Scope > Tracks move**); smooth is the default. Is it the right one?
4. ~~Distances are over the ground.~~ Settled by the radar engine: a 2D radar measures along the slant, and the tracker finds the height that makes two radars agree, without telling it.
5. Should airfields have a precision radar that measures height itself? Approach uses mode C, which comes by 100 ft.

**Working**
6. Which key speaks on the radio? The interface cannot tell the right Ctrl from the left one without a system hook. For now one holds the microphone line with the mouse.
7. "Point Out" of the mock-up is not there: should it be a real order, showing a flight to a neighbour without transferring it?
8. Conflict alert: 5 NM and 1000 ft, two minutes ahead; 2.5 NM for two aircraft on the same final. In the sample DODGE11 and HERKY51 pass at 4.2 NM, so the alert comes at 09:43, not at 09:42:18 as drawn.
9. Talkdown words are American; ICAO words can be chosen in Settings of Approach. They were read in the UK CAA's text, not in ICAO's own documents.

**Look**
10. On a crowded screen a label that finds no place becomes one line, then only its symbol; never for a flight in conflict, selected or assumed. Is it better than an overlap?
11. The window draws its own title bar, as in the mock-ups. On Windows 11 the snap menu of the maximize button is lost. Keep it?
12. A track seen by echo and transponder has the same disc as one seen by its transponder alone, as in the mock-up; `FEATURES.fr.md` C3 asks for distinct symbols.
13. Profiles are kept in eframe's folder, `keymap.txt` in Casing's: on Linux they are two folders.

**Overhead breaks**
14. Two miles are kept between a flight in the pattern and one on the final. Is it right?
15. The side of the break is a guess at Senaki, Batumi, Kutaisi and Sukhumi (right); Kobuleti breaks left, towards the sea. In `crates/app/data/georgia.ron`.
16. When two aircraft break five seconds apart, the second one has no code of its own: it is an echo. Approach now calls it "COLT21, second aircraft" when the plan gives several aircraft. No flight of the sample shows it.

**Real DCS files**
17. The magnetic variation of the chart is 6.5° east, assumed. The sample overrides it with 0, as the mock-ups count from true north.
18. A recording has no flight plan: its flights are tracks. A plan can be given by hand (right click, Identify). Would you rather have plans made from the group names of the mission, once the exporter exists?
19. An aircraft that changes to 7700 loses its callsign on the scope, since plans are matched by code. Answered meanwhile: the plan is kept, from the code answered just before.
20. In a recording the controller's side is always blue; in a live mission it is chosen. Choose it for recordings too?
21. A session taken back opens paused where one stopped. Play at once instead?

**Military profile**
22. A hostile is orange, as `PLAN.md` says, red being kept for alerts. DCS players expect red: it is a choice in the label editor. Which one by default?
23. The tactical calculations (see the top): do you want them, and how?

**Live missions**
24. One can disconnect, read Debrief, then join again and know where the enemy is. Should Debrief stay closed for a while after leaving?
25. Should a mission received live be kept in a file, always or on request? Today nothing of it is kept, orders included.
26. When the host starts another mission, the program asks to connect again. Should it follow by itself?

**Theatres**
27. Should the airfields of one's own side have an approach radar from the start? DCS says nothing of it. Today none has.
28. Normandy shows today's airfields. Do you want those of 1944?
29. Is a program 21 MB larger acceptable? The theatres could be downloaded instead.

**Level filter**
30. The bands proposed are 000 to 100, 000 to 245 and 245 to 600, any other being typed. Does your group cut its airspace elsewhere?

## Releases (0.1.0)
Works: `.github/workflows/release.yml`. Pushing the tag `v` + `VERSION` runs the tests on Windows, Linux and macOS ARM, then puts the installers in a draft release, published by hand. Nothing else starts it, at the owner's request.
Chosen:
- Tests and installers share one release build: after `cargo test --workspace --release`, one unit out of some 550 is left to compile, the program itself (counted with `--unit-graph` for the three systems). GitHub keeps the cache of a tag for that tag, so it only helps a job that is run again.
- GitHub's macOS runners may be missing for hours. Each system adds its installers on its own, and the variable `MAC_RUNNER` of the repository, set to `self-hosted`, sends macOS to our own Mac, as for landleft.
- macOS: always signed with the same certificate, made by us, so that the permissions given to one version hold for the next. It is the secret `MACOS_SIGNING_PEM`; the owner keeps the only other copy, in `local/`. Losing it only means giving the permissions once more. Not notarised: that needs a paid Apple account.
- No hardened runtime on macOS: it would forbid the plugins, compiled as they are loaded, and the microphone.

## Several controllers on one map (J1 to J8)
Done: `crates/together` (room, rules, host, guests, code, router), `crates/app/src/shared*`, `--serve`, `--join`, the posts and the 55 areas of the NTTR.

**How it was checked**
- Rule 1: a host with the sample and one guest on each side; all that each receives is searched for the names, types and radars of the other side, and for the helicopter
  that no radar sees. Codes are found on both sides, rightly: a transponder answers whoever asks.
- Twelve random controllers over slow links that are cut end with the same room. A slow guest gets the newest picture. A host that stopped badly is found again with the same codes.
- Live, with `fake_tacview`: the server begins another mission, on the same map and on another one; blue and red guests follow.
- Several positions in the same hands (the owner: their group does so all the time, and never "top down"). What still fell back on the main position does not any more:
  who takes a free flight, a check-in, the next position, the author of a message, the areas asked for, the field and its runway. One of them can be closed with its
  flights left to it, for whoever opens it next. Tried in the window, and with the invented SRS server: closing Creech silences its two frequencies and leaves the switches of Blackjack.
  It showed that a click on a lit **TX** among several turned all of them off, so that one spoke to nobody: it now keeps that one alone. The protocol is version 2.
- Four hours of eleven robots that write, speak and give orders without a pause: no panic, all eleven there to the end, 28 threads throughout.
  The host goes from 173 to 191 MB and from 2 to 3 % of a core, with 12 600 orders given: orders are never forgotten, which probably explains it (not measured).
  Whoever joins at the end is in within two seconds. An earlier hour had shown that a cut link kept its position from everybody for three minutes:
  anybody may take it over now.
- The three themes of the scope: the states of the areas faded on Eurocontrol's grey; they are now written on a dark plate, and a test holds their contrast.
- Against an invented router (UPnP): port opened, refused, address shared by several homes, router that only opens for ever.
- With virtual sound devices, two windows and a key that is really held: the voice of one comes out of the other, 205 ms later, and nothing of its beginning is lost.
- Against an invented SRS server: Blackjack and Creech Tower held together tune their four frequencies by themselves, and one word goes out on all four.
- It compiles for Windows (`x86_64-pc-windows-gnu`). Wine does not start in this container; the owner tried it on Windows and approved it.
- By eye, in French and in English, at 1600 × 960 and 1280 × 720, with invented controllers (`cargo run -p together --example robot`).
- A review by an agent who had not written it found eleven faults, all corrected. The worst: the second side stayed frozen after a mission restart.

**Chosen**
- TCP for everything, voice included, as the plan says: one port to open. A cut of one second is heard as a cut of one second.
- The owner, late in the work: their group holds several positions with several frequencies, and does not work top down. Covering was removed; a flight belongs to one
  of the positions one holds, moves between them at once, and goes to the one on whose frequency its pilot was heard.
- Shared sessions have no playback and, as in any live mission, Debrief stays closed.
- `igd-next` (MIT) speaks to the router; `postcard` (MIT or Apache 2.0) writes the frames.
- A request holds no other request: read from the network, a million of them in each other would have exhausted the stack.

**Missing in Casing**: nothing.

## Platforms
| System | What was checked |
|---|---|
| Linux x86-64 | built, 314 tests, every view looked at, with software Vulkan |
| Windows x86-64 | cross-compiled and linked into a complete `wavectrl.exe` (GNU toolchain); never run: Wine does not start on this machine. The icon was left out of that check |
| macOS ARM | everything compiles; the final link needs Apple's SDK, which only a Mac has |

The two cross-builds were made again with the live missions and the twelve theatres. The code differs from one system to another in four small places only: system fonts on Linux (`fonts.rs`), the title bar, which macOS keeps its own (`title_bar.rs`), the language of the system at the first start (never run on Windows nor macOS), and the icon and console of the Windows program. `crates/app/Cargo.toml` holds what `cargo packager` needs for the installers; none was made.

## The radar engine (R0 to R13)
Asked by the owner: a radar worked out down to the wave, realistic and fast, and a page to look inside it. Plan and principles: `docs/RADAR_ENGINE.md`; sources of the values: `docs/radar/`.
Works: a new crate, `wave`, that knows nothing of the rest. For each passage of each beam: the way of the wave over the relief, the echo of that type in that attitude (53 shapes for 141 types, computed by `tools/signatures`), the ground around, every pulse through the filters and the threshold of that radar, the transponder and its antenna under the belly, false plots. 35 radars, each set on its published range. A new tracker: an echo waits to be confirmed, a silence is evidence, a slant range is not a distance. Four views: the inspector (I), raw video (R), the chance to be seen in Coverage, what each radar lacked in Debrief.
Checked: 619 tests, those of the tracker over several starts of the beams. The direct calculation of the wave against the parabolic equation: 1.2 to 1.9 dB of median gap in clear view, 3.7 to 6 dB nine times in ten. The told chance against what happens: 0.00 to 0.07, up to 0.17 for old radars over strong ground. Same picture played, jumped to, live, on 1 or 8 threads. Two reviews by agents who had not written it: 21 findings on the engine, 20 on the views; the grave ones were a panic beside an antenna, false echoes that told where a hidden aircraft was, and AWACS blind below them. A real DCS recording (50 min, four against four), with two radars added by hand.

| What, on 4 cores at 2.1 GHz | Target | Measured |
|---|---|---|
| The hour, 100 aircraft, 6 radars | 3 s | 2.69 s, 10.4 s of processor (2.6 s before, with rules) |
| A jump in that hour, once computed | 100 ms | 40 ms at worst |
| 500 aircraft, 30 radars, playing | 5 % of a core | 6 % (62 ms of processor a second), on a loaded machine |
| Interface code of a frame in the new views | 1.5 ms | about 0.7 ms |

Chosen: everything is a pure function, so nothing is learnt from turn to turn; published ranges stay and physics gives the shape; a stealth aircraft keeps a published order of magnitude; no rain nor jamming, which DCS does not tell; in the raw video, cells that the radar found are drawn larger and brighter than the ground, so that an echo can be seen on a screen.
Missing or doubtful:
- Silent aircraft in a tight dogfight still leave ghosts: 12 % of what is shown then is over a mile from any aircraft (45 % at first), 3.6 % over that whole recording. The price is more numbers: 79 for eight aircraft in 50 minutes, because a track whose speed cannot be told ends.
- A silent aircraft that crosses a flight whose answers fail left with its name in 1 of 6000 simulated crossings.
- The median size of each type is a popular or assumed figure; only the shape of its pattern is computed. In VHF from the nose it may be 5 dB wrong.
- A jump far ahead in a recording just opened must first be played until there: the status bar says how far it is.
- Not modelled: rain, ducts, sidelobes, towns, echoes from beyond the range of a pulse. Nothing was compared with DCS, nor drawn by a real graphics card.

## Speed, measured here
| What | Target (PLAN 2) | Measured |
|---|---|---|
| 500 aircraft with labels, 2560 × 1440, all on one screen, CPU of a frame | 144 images a second (6.9 ms) | 0.78 ms median, 1.0 ms worst (`cargo run --release -p scope --example bench_traffic`) |
| Paused recording | near 0 % CPU | 0 ms of CPU in 10 s |
| Reading 94 MB of ACMI | an hour in under 2 s | 0.54 s |
| An hour, 100 aircraft, 6 radars: whole replay | | 2.69 s on 4 cores, computed ahead in the background |
| A jump to any moment of that hour | under 100 ms | 40 ms at worst |

The graphics card's own time was not measured: this machine has none.

## A more sober scope
Asked by the owner, with the photograph of a real terminal radar: serious and professional, neither cartoon nor game, advanced without being heavy.
Taken away: relief that looked like plastic (about half as strong, in the three themes; the Radar menu gives it back, up to 150 %), shadows under windows and menus, thick violet boxes in Debrief, the time of a frame (now in Help > About), what the status bar repeated from elsewhere (name of the recording, number of controllers), and five panels that said "No recording is open": the scope says it once.
Put back at the owner's request, who likes them: the second ring around who speaks, and the bars that move beside a voice.
Added, from what the photograph shows: the scale of the bearings on the edges, magnetic, from the centre of the rings, finer when that centre is off the scope; its numbers give way to the names of the map and to labels. The level filter (L). Range, vectors, history and levels in the status bar, by a click or the wheel, so without one more bar.
Choices: outside the levels an aircraft keeps a faint symbol and is never hidden, or the filter would break rule 1 from the other side; what is worked, announced, hostile, in conflict, in distress or without an altitude stays whole. The filter is off at each start, yellow while it is on. A saved view keeps it, as every layer. On a small window the lists over the scope are folded until one opens them.
Checked: the pictures of every view before and after, the four profiles, 1100 × 700, French, a map turned and far from its centre, the wheel and the menus by script; tests of the scale against the bearings that are written, of who stays whole, of the wheel. 500 aircraft: 0.58 ms a frame in the benchmark, which draws neither the map nor the scale.
Not checked: a real mission, a real graphics card, a trackpad.
Left as it was: the filled label under the mouse and the white on red of conflicts (`PLAN.md`, 5).

## Plugins, steps 2 to 4 (P3, P4)
Works: drawings and tools on the scope; orders, alerts, fields of labels, words of the command line and minima of the conflict alert; messages between plugins, asked by the owner on the way; a guide for authors, a template, and a contract frozen as 1.0.0. Two more examples: `intercept-line` and `altitude-watch`.
Chosen: what `docs/PLUGINS.md` proposed for the questions left open. Orders need a permission, the status bar names the plugin, Undo takes them back; minima only grow, and the level menu and the separation circle follow them. An end of a drawing is attached to a contact, so that a line does not lag behind the traffic between two events. A field of a label keeps its place in the profile when its plugin is away. `picture-changed` also comes after orders: in pause, a plugin did not see its own.
Checked: in the window, an intercept followed while time ran, a level bust with its box, its label, its order and its undo. Tests: what was not asked for is refused, limits hold, a plugin built with 1.0.0 is kept and must still run, the contract is compared with the one of 1.0.0.
Missing: the crate is ready and not published (it needs the account of the owner); nobody else wrote a plugin with the guide yet; Linux and macOS were not tried. Plugins built before 1.0.0 are refused: build them again.

## Plugins, step 1 (P3, P4)
Works: `docs/PLUGINS.md`, step 1: one `.wasm` file each, on a thread of its own, that reads the picture and the chart, docks up to four panels and keeps its settings; the list of plugins; `--plugin` for who writes one. Two more things than planned. The network, allowed by the owner: the plugin names its hosts, the user reads them, all others are refused, redirections included. Screens that a plugin draws itself, with its colours, the fonts of the computer and fields to type in: the group wants the screen of the conditions of its tower as it is, in the look of Windows XP, in place of the shared sheet that did it until now. Its first version let every text be typed over, as a sheet does: the owner wanted an interface, so texts are fixed, switches switch, and only numbers are typed, in a dialog. Its layout follows a blurred photograph; what could not be read there (the equipment, "Dep Roll", the three blue boxes) was chosen.
Checked: a plugin made for it panics, loops for ever, takes all the memory, forgets what it draws, talks abroad: each time it is stopped or refused, and another one goes on. No contact is given that the picture does not have, and the dependency test covers both crates. The network was also tried with a public page of Google.
Cost: the program grows from 49 to 65 MB; the first build is some minutes longer.
Missing: Linux and macOS were not tried. `tower-conditions` is one for each controller: sharing it between them waits for the server.

## Without DCS
Asked by the owner, whose group will often control from a computer that does not have it.
Works: "Missing Layers" in yellow after the menus when the map of DCS was not found, or when a file of the user could not be read; a click says what is missing and what to do, and the folder of DCS can be chosen, which also serves on macOS and Linux. `--dcs nowhere` shows the program as it is without DCS.
Choice: nothing of DCS is copied, not even in a file to be shared: its licence (3.1) is for personal use, and what one learns of the program to work with it is not to be passed on without need. OpenStreetMap could give the ground to everybody; it is not done.
To do: the names of the ranges of the NTTR were placed after the F10 map of DCS; a public source should replace it.

## No more phrases in the Approach view
Asked by the owner: the panel that wrote what to say on a precision approach is gone, and the choice of its words. The group flies overheads by day and the ILS by night; nobody is talked down. The code of the phrases stays for now, unused by the window: the tower view to come takes it or deletes it.

## The maps of the user (B7, GeoJSON only)
Asked by the owner, who had sectors on the scope of their group and none here: only the invented chart had some, and nothing could load others.
Works: the airspace of the theatre and GeoJSON files as layers of a Sectors panel on the right: shown or hidden, moved by a grip, taken out, each with its names and colour; kept from one start to the next.
Checked: ranges of the NTTR, class B and minimum altitudes over Nellis (some 3,800 corners, 1 ms a frame), beside the F10 map and the scope of the group.
Choices: one place for them, the panel, and not the Layers menu and the preferences too. GeoJSON rather than sector files: the FAA publishes in it and every map editor writes it. The ranges come from the vectors of DCS's own F10 map, read when a recording is opened and never copied: that data is not ours to publish.
Then, asked by the owner: each theatre has its airspace from the start (`tools/make_airspace.py`, 0.4 MB). Approaches and regions are those of VATSIM, under CC BY-SA 4.0 (`NOTICE`); class B, restricted areas and minimum altitudes those of the FAA. Of the three maps of DCS installed here, only Nevada draws airspace. Looked at over Nevada, Syria and Caucasus; a test reads every layer of the twelve.
Missing: KML, EuroScope sector files, the inner limits of the control positions of the group, which nobody publishes; the minimum altitudes are those of Las Vegas Approach, not of Nellis.

## The procedures of a group
Asked by the owner, with the knowledge base of the group they fly with at Nellis. The repository is public and that document is not ours to publish: the program reads a file of the user's (`picture::procedures`, `docs/FORMATS.md`), and that of the group stays in `/local/`, which git ignores.
Works: points by radial and distance with their altitudes, routes, circuit (altitude above the sea, breaks always to one side of the field), channels proposed first in the radio. In American words, a runway has no first zero, the wind has no "knots", and the altitude of the pattern is above the sea.
Checked: two courses that the document gives apart from the positions of its points: 200 degrees computed for 201, 167 for 167. Pictures of Nellis, on a small recording made for it.
Missing: the points whose place the document does not give, clearances by stereo route, the states of a flight in the circuit, formations.
Added once the Nevada map was installed: its painted lines are called otherwise (`RunwayOnlay5.0`) and each mesh lists its own textures, by which the dirt of the concrete is told from the signs. Nellis looked at from far and from close: 17,496 lines, aircraft on their stands; Syria and Caucasus give the same counts as before. The other airports of Nevada were not looked at.

## The ground of the airports
Works: End shows the airport as DCS draws it: aprons, axes, stands with their numbers, marks of the runway (`docs/progress/ground.png`). A surface radar shows the aircraft there, with their vector and trail. A busy runway is outlined, and it is an alert when somebody lands on it within 40 s. The runways of the chart move to where DCS has them: 43 m in the middle case on Syria, more than 230 m at worst; finals and talkdowns follow.
Where it comes from: files of the maps installed on this computer, in clear, read while the program runs and never copied into it. `AirfieldsTaxiways/*.rn5` has the network of taxiways, the stands and the thresholds (`dcs_ground.rs`); `surface/*.surface5` has the pavement and the paint (`dcs_pavement.rs`). Both formats were worked out by looking at them: a new version of DCS may change them, and there is then less to see, never a failure.
A trap: in `surface5` the names of a mesh come after its columns. Read as if they came before, everything was off by one: Incirlik looked right, but the wear of the concrete passed for paint at Al-Dumayr, which the owner saw, and the first pavement of each airport was lost. Oil stains and tyre tracks share the meshes of the paint (Ben Gurion, seen by the owner too): the name of their texture tells them apart (`afb_oil_stains`, `afb_tire_tracks_taxiway`), not their size.
Checked: the network of every airport of Syria (225 files) and of the Caucasus (21) is read; the 100 that have a runway were drawn and looked at one by one, and only T3, a strip without pavement, shows its network alone; Incirlik beside the F10 map; two F-16 of a real flight taxi on the axis; the owner's own F-16 on stand 01, live. Over 30 minutes of that flight, one situation was alerted: an F-16 on final while a UH-60 was on the runway. It was true. The pavement of Syria opens in 0.7 s and an airport in about 10 ms, off the interface's thread; a frame takes 1 to 1.4 ms, 2.4 at Ben Gurion and its 180,000 lines.
Choices: not sector files (EuroScope), as the owner had supposed: they follow the real world, and DCS's airports are elsewhere by up to 200 m; importing them stays a separate idea (B7). First drawn with filled shapes and pictures of aircraft: the owner found that it looked like a game.
Missing: buildings are not drawn, taxiways have no letters (DCS gives none), an aircraft in a shelter is seen, one on the ground cannot be selected. Other maps than Syria and the Caucasus were not tried.

## The radio, by SRS
- **Works** against a real server: joining a side, who is there, who speaks and on which frequency, hearing them. The voice was that of SRS's own test
  program; a pilot in DCS was there with their frequencies and transponder, but parked. Their code then answers the radars: only tests saw that yet. `File > Radio…`, where positions, devices, volumes and the key are
  set; `docs/SRS.md` says what goes over the wire and how it was written without the GPL's code.
- **Rule 1**: the server gives everything of everybody. The other side is heard but never named, its aircraft never lights up, and a track lights up only
  while a radar sees it, as with a direction finder. An aircraft on the ground answers no radar, or every parked one would be on the scope.
- **Choices**: `opus-pure` (Rust, no C compiler) and `cpal`. The right Ctrl key (question 6) needs no system hook on Windows. It only works while the
  window has the keyboard, unless one asks otherwise: in DCS it does other things. The microphone is only on while one speaks.
- **Frequencies of airfields** are read in the maps of the DCS installed here (`Mods/terrains/*/Radio.lua`), UHF and VHF, and never copied into the program:
  they are DCS's, and right for its version. Which map it is: that whose airfields the chart knows. In Syria 27 of 81 are spelt otherwise than ours, and come
  last in the list. Without DCS on the computer nothing is proposed.
- **Found by the owner**: a pilot who spoke from their parking lit up the aircraft landing beside them. The light now goes only to the track of an aircraft
  that the radars see themselves.
- **Not checked**: speaking with a real microphone, a pilot's voice and the light on their aircraft, other systems, a server with many players, how an identifier of SRS answers to one of Tacview (seen once).

## First real DCS mission, on Windows
On the owner's PC, with their graphics card: DCS 2.9.34, Tacview's exporter 1.9.6, a mission over Syria with two FPS-117, an E-3A and 15 AI aircraft.
- **Works**: `--connect 127.0.0.1` at the first try, 1.2 s behind; theatre, runway in use and radars found; the ground of DCS under the aircraft agrees with
  ours (median 0 m, 95 % within 225 m, worst 705 m). A real recording over Nevada opens too.
- **Friends**: DCS exports no transponder code, so friends were echoes like any other. An aircraft whose source says nothing of its transponder now answers in
  mode 4 to the radars of its side (disc, "Friend") once it flies: no name, type nor altitude come with it. An echo that was asked and did not answer never goes on with
  the track of a friend, nor the reverse (rule 1).
- **Speeds in turns**: a tanker in its half turn was shown at 730 kt. The filter of the tracks only knew straight lines, and took a change of direction
  for a change of speed. It now knows turns, which keep the speed. Measured second by second against half an hour of that mission, for aircraft that
  turn alone, the error of 9 seconds in 10 is under 40 kt instead of 80, of 99 in 100 under 82 instead of 230. In straight flight the speed is as good
  as before, the course a little less steady (2 degrees half of the time, instead of 1). A pair that turns within what a radar can part stays bad: 100 kt.
- **Also mended**: the menu of a label opened over the aircraft; the status bar of a live Debrief said that hidden aircraft were shown; a test failed on
  Windows, where Git writes other line ends.

## The twelve theatres
Caucasus, Persian Gulf, Nevada, Syria, Normandy, Marianas, Sinai, Kola, Afghanistan, Iraq, South Atlantic, Germany: coast, relief, airfields and runways of each (21 MB in the program), made by `tools/make_theatres.py` from Copernicus DEM GLO-90 and OurAirports (`NOTICE`). A recording opens on its own theatre, around the airfield its side uses.
- **Checked**: invented recordings in the coordinates of the Caucasus, Syria and the Gulf, and a live mission over the Caucasus, looked at in Control, Coverage and Approach (`docs/progress/persian-gulf.png`). The other nine were only read by the tests. The runway headings of Kutaisi and Kobuleti agree with the published ends.
- **The mountains are the real ones, not those of DCS**, one height every 500 to 800 m. In narrow valleys the lowest altitude at which an aircraft is seen can be wrong by hundreds of feet, sometimes thousands.
- **The sample keeps its invented chart**, sectors included; its headings are not the real ones. The real theatres have no sector.
- **Runway in use**: the wind if known, else the traffic seen landing, else the longest; or the user's choice.
- **Airfield radars**: none unless the user gives one in Approach. This was tried: the recording opens again at the same moment, with one more radar. The choice is forgotten when the recording is closed, and does not exist in a live mission.
- **Missing**: lakes and the Caspian are not drawn as water; a few airfields have no known runway and are left out; seen from very far, the land stops at a straight edge.

## Live missions, undo, and what the reviews found
- **Live Tacview.** `feed::live` speaks the real-time telemetry protocol; the recording grows while it is played. Checked against `fake_tacview`, a server of ours: the pictures of a mission received live equal those of the same file, second by second; wrong passwords, cut links, damaged data and a change of mission are tested. *Never tried with a real Tacview.* The password check follows the public page of the protocol, and falls back to an older form that I only know second-hand. While live, the window never receives the truth: Debrief is closed.
- **Tracks without a plan** accept every way of giving an order. The user guide showed that a real DCS recording could barely be worked with the mouse.
- **Undo** (Ctrl+Z, Ctrl+Y) of a whole gesture.
- **Sessions cannot be lost**: a second review found five ways to lose an evening (two windows, a file unreadable for a moment, Practise, forgetting twice, reopening). The file is now merged under a lock, never replaced, and put aside under a new number. What was said of echoes is tied to what numbers them: with another terrain it is set aside rather than given to the wrong aircraft.
- **Also from that review**: a friend that lost its code became a friend again for good; one damaged point of a recording could move the chart by kilometres; a declared hostile lost that word when its code was recognised; north up was off by 6° on a DCS map.
- **Missing**: exercise files name tracks by number without that protection; preferences and saved views of two windows still overwrite each other.

## After the roadmap
**Military overhead breaks** (asked on the way). A flight can come "by the overhead": along the axis at pattern altitude, a hard turn over the runway, downwind, base, final. `picture::pattern` finds the leg from the track alone, and recognises a break nobody announced. Approach shows the pattern from above and its altitude, says the words, and puts straight-ins and breaks in one sequence. Orders: `BL`, `BR`, `SI` in the command line, or the Flight panel. Checked: COLT21 breaks left at Kobuleti at 650 s of the sample, which now lasts 15 minutes; one track is kept through a 3.5 g break, with or without a transponder. Missing: `break_interval_s` is not used yet.

**Military displays** (asked on the way): `docs/MILITARY.md`, with sources and what could not be verified. Built from it: identity apart from control (pending, unknown, assumed friend, friend, neutral, suspect, hostile), always with who said it; and "Air defence", a fourth label profile with its own symbols, told apart without colour (`docs/progress/air-defence.png`, choose it in F2). The machine alone never says more than pending, friend (a valid mode 4 answer) or assumed friend (a plan of our side matched by its code). The Night profile did not change.
Not built: sections 6.4 and 6.5 of that document, the tactical calculations. A safety filter stopped the agent that was writing them; nothing was written in their place.

**Two critical reviews** by agents who had not written the code: 48 findings, nearly all fixed. The gravest, that no test saw: a silent echo could take the name of a flight just lost; the last code of a recording was shown from its first second; the wheel could give a clearance by accident; a panel once closed could not be opened again; the talkdown went on for an aircraft no radar saw; a real DCS file opened 700 km from the map.

**Features of v1 added**: welcome card and practice without any file; what you do on a recording is kept and given back; saved views (Ctrl+1…9); brightness of each layer, length of vectors and history; size of the interface; colours for colour-blind eyes; heading given by dragging the aircraft, direct by dropping it on a point; global search; identification and flight plan by hand; alerts 7500, 7600, 7700 and duplicate codes, with their history; several measures.

**How the work was done**: `docs/progress/plan.md`.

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
Missing: CI, left out at the owner's request on 25 December (it came with 0.1.0).
Added beside the plan: `crates/app/data/georgia.ron` (the chart) and `samples/senaki.exercise.ron` (plans, commands, weather, radio of the sample).
Written here because Casing lacks it: tables with rows to choose (`widgets.rs`), system fonts on Linux, icons (`crates/app/assets/icons`), floating windows in the mock-ups' style.
