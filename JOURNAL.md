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

## Questions for the owner
Each has a choice made meanwhile.

**Radar**
1. *Su-27 `Red 27`*: the mock-up of Debrief says no radar sees it at 300 s. With plausible values EWR Zugdidi does (58 NM, 114 kt towards it), so it is shown. Nothing was forced. Turning its heading from 12° to 24° in `tools/make_samples.py` would hide it: do you want that?
2. Do you have real or DCS figures for the slowest speeds and the echo sizes? They are in `crates/radar/data/*.ron`, each marked *assumed*.
3. Tracks move once a second, by prediction between two sweeps. A real display jumps at each turn of the antenna. Both exist now (**Preferences > Scope > Tracks move**); smooth is the default. Is it the right one?
4. Distances are over the ground: a 2D radar's slant range is not modelled, because two radars would then disagree about one silent, high aircraft. Is it acceptable?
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

## Platforms
| System | What was checked |
|---|---|
| Linux x86-64 | built, 306 tests, every view looked at, with software Vulkan |
| Windows x86-64 | cross-compiled and linked into a complete `wavectrl.exe` (GNU toolchain); never run: Wine does not start on this machine. The icon was left out of that check |
| macOS ARM | everything compiles; the final link needs Apple's SDK, which only a Mac has |

The two cross-builds are older than the live missions and the undo: they were made at `f8d1271` and not again since. The code differs from one system to another in four small places only: system fonts on Linux (`fonts.rs`), the title bar, which macOS keeps its own (`title_bar.rs`), the language of the system at the first start (never run on Windows nor macOS), and the icon and console of the Windows program. `crates/app/Cargo.toml` holds what `cargo packager` needs for the installers; none was made.

## Speed, measured here
| What | Target (PLAN 2) | Measured |
|---|---|---|
| 500 aircraft with labels, 2560 × 1440, all on one screen, CPU of a frame | 144 images a second (6.9 ms) | 0.78 ms median, 1.0 ms worst (`cargo run --release -p scope --example bench_traffic`) |
| Paused recording | near 0 % CPU | 0 ms of CPU in 10 s |
| Reading 94 MB of ACMI | an hour in under 2 s | 0.54 s |
| An hour, 100 aircraft, 6 radars: whole replay | | 2.3 s, computed ahead in the background |
| A jump to any moment of that hour | under 100 ms | 22 ms |

The graphics card's own time was not measured: this machine has none.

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
Missing: CI, left out at the owner's request on 25 December.
Added beside the plan: `crates/app/data/georgia.ron` (the chart) and `samples/senaki.exercise.ron` (plans, commands, weather, radio of the sample).
Written here because Casing lacks it: tables with rows to choose (`widgets.rs`), system fonts on Linux, icons (`crates/app/assets/icons`), floating windows in the mock-ups' style.
