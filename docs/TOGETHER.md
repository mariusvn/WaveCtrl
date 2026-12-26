# Several controllers on one map

**Status: proposal, waiting for the owner's validation. Nothing of it is built.** Researched on 2026-12-26. Covers J1 to J10, K4, K6 to K9, L1, G9, H4 and E11
of `FEATURES.fr.md`.

Goal: a tower, an approach, a centre and a range control of the same group work the same sky, each at home, as if in the same room.
Easy: from the invitation to the first aircraft in under a minute, without reading anything. Complete: nothing sends them back to Discord.

## 1. Decisions
| Topic | Choice | Why |
|---|---|---|
| Mod in DCS | **None needed.** One small optional file for DCS's chat, last | TRACS and sneaker share one Tacview link between many controllers without one |
| Truth | One **host** reads Tacview, runs the radars once for each side, sends each side its own picture | Rule 1, and one number for each track: today two windows may call the same aircraft P4041 and P4038 |
| Who hosts | **Any window** (one click), or `wavectrl-server`, the same without a window, beside DCS or on any computer | The first is easy, the second is always on and is the one for a server where both sides are played |
| Joining | **An invitation**: one line to paste, with address, side and key. Address and password also work | Nothing to explain on Discord |
| Network | QUIC (`quinn`): one UDP port, encrypted, survives a change of network, carries voice beside the rest | K7; a lost packet of voice never delays an order |
| What holds a flight | **The position, never the person** | Relief, a drop, or two positions held by one person are then the same simple thing |
| Pilots' radio | SRS, as today | |
| Between controllers | **Our own voice line and text**, in the same link | SRS voices are not encrypted, and by default the other side may listen |
| One window alone | Unchanged, for recordings and live missions | Nobody pays for what they do not use |

## 2. What it is to use
**Opening.** *Session > Work Together…* on a live mission or on a recording: name of the session, password for each side if wanted, *Open*. The invitation is
copied at once. **Joining.** Paste the invitation in the welcome window. The dialog says what was found (mission, radio, who is there), then one chooses a position.

**Positions.** Proposed from the map's airfields and frequencies, so that real theatres, which have no sectors, work at the first try: Clearance, Ground, Tower,
Approach, Centre, Range Control, Air Defence, and Marshal, Approach and Final of a carrier. A host may keep their own list in a file.
- One person may hold several. A free position is **covered** by another by an order of precedence that the host can change: Tower free, Approach has it.
- Taken already: *Relieve*, *Observe*, or *Assist* (same position, two people).

**Flights.** Each has one holder at most. The colours of `PLAN.md` 5 are then worked out for each viewer: mine is white, offered to me pink-white and blinking
until seen, a neighbour's keeps grey with the code of who has it.

| Gesture | What happens |
|---|---|
| Give an order to a free flight | It becomes mine, and the menu says so |
| **Transfer** | One click to the controller proposed: next one of the plan, else whose area it flies into, else the last one used. The list is one click further |
| Offered to me | The label and the Coordination panel: *Accept*, *Refuse* (with a word), or *Pass on* to somebody else |
| Offered by me | *Take back* until it is accepted. Refused: my label says who and why |
| Accepted | The sender reads the frequency to say. Once the pilot **is heard** there, both see it: transferred is not yet on frequency |
| Not answered | Louder after 60 s, never accepted alone. A neighbour may be set to *accept without asking* |
| **Point out** | "Look at this one, it stays mine": *Seen*, *Unable*, or *Give it to me* |
| **Ask** | Level, point, heading or speed on a neighbour's flight: accept, counter, refuse (exists on one side only today; now a real person answers) |
| Take from somebody present | One asks. Only the host may take without |
| Identity, name, count, type, note | Anybody of the side; everybody sees it, with its author |

**Two at once**: the host decides who was first; the other reads "iris was first" and their screen is right again. **Undo** takes back one's own last gesture only,
and not once somebody else has built on it.

**Relief.** *Relieve* shows the position as its holder sees it, with a briefing written by the program: flights held, offers and asks open, runways, active areas,
notes. When both agree, everything passes at once. Leaving with flights in hand asks to whom they go.

## 3. Communications
| Means | How |
|---|---|
| **Direct line** | Hold a controller's row, or its key: they hear at once, as on a hotline. *Call* rings and opens a line both ways, with one or several. *All* speaks to the side |
| | It calls the **position**: whoever holds or covers it answers. A second push-to-talk key, own volume, and pilots in one ear, controllers in the other if wanted |
| | Priority for *urgent*; a pilot who speaks lowers the line, never the reverse |
| **Text** | The side, one position, or **about a flight**: a click on the message selects it. Ready-made sentences, one line to answer, never a window in front of the traffic |
| **On the map** | *Show here*: a ring that everybody sees for 10 s, with its author. Drawings shared or private: lines, zones, notes, with an end time |
| **Shared board** | For each airfield: runway in use, wind, altimeter, information letter, state (open, closed, breaks only). A change asks each concerned position to read it |
| **Areas** | Ranges, restricted areas, tanker tracks: cold or active, floor, ceiling, until when, who has them. The scope shows it, and an alert when a flight one holds is about to enter |
| **Who is there** | Panel *Controllers*: position, person, frequency, speaking or not, away, link lost, number of flights. A free position says who covers it |

Tactical calculations (targets, intercepts, threats) stay out, as in the journal. Air defence takes part as a position: it holds, transfers, declares and speaks.

## 4. Roles
| Role | May |
|---|---|
| Observer | See and hear the side; answer when spoken to in text. Holds nothing |
| Controller | All of section 2 |
| Student and instructor | Same position. The instructor sees the student's selection and mouse, speaks to them alone, takes the hand and gives it back |
| Host | Positions, order of precedence, areas, who may come, removing somebody, taking a flight |

Sides are kept apart: other picture, other list, other voices. The number of places for each side can be limited, and changing side takes a delay (30 min at first).

## 5. When something breaks
| Event | What one sees |
|---|---|
| Link cut for a few seconds | The traffic continues by prediction, dashed; a yellow line says for how long; orders wait greyed, then go |
| Cut for long | "No radar picture", never old traffic that looks alive. Orders are blocked. It tries again by itself |
| A controller drops | Position and flights are kept for 3 min, neighbours are told; then the covering position is **offered** them. Coming back finds everything |
| The host stops or crashes | Everything is written as it happens; started again, the session resumes with the same positions and orders |
| The host's window closes | It asks first, and says who is there |
| Another mission begins | Positions, people and drawings stay; flights and tracks go; everybody follows by themselves |
| Two versions | Said at the door, with which one to update |

## 6. How it is made
```mermaid
flowchart LR
  T[Tacview] --> H
  subgraph H[Host: a window or wavectrl-server]
    F[feed + radar] --> B[Room blue]
    F --> R[Room red]
  end
  B <-->|picture, orders, voice| B1[Tower]
  B <--> B2[Approach]
  R <--> R1[Red controller]
```

| Crate | Role | May depend on |
|---|---|---|
| `room` | The rules, without network nor clock: positions, holders, offers, asks, text, board, areas. An event goes in, a state comes out | `picture` |
| `link` | Messages, their format (`postcard`), the QUIC client and server, voices | `picture`, `room` |
| `host` | Joins `feed`, `radar`, `room`, `link`; library for the window, and the program `wavectrl-server` | all but `app` and `scope` |

- `Board` stays as it is: the sum of the orders. Each gets an author, a position and a number given by the host. Old files are read.
- A `Player` that follows a session hands over the same `Moment` as today: the scope, the labels, the alerts and the plugins do not change.
- The dependency test also covers `room` and `link`: neither knows `world`.
- A picture goes out each second, only what changed. Target: under 40 kB/s for each controller with 100 aircraft, an order seen by all within 100 ms plus the network.
- Tacview's password stays with the host. Going back in time replays what this window has received.
- Debrief of a shared session opens when the mission is over, not when one leaves (answers question 24 of the journal).
- Plugins stay on each one's computer and obey the same rules of holding as their user.

**Hosting from home** needs a UDP port opened on the router. The dialog says which, can ask the router (only if one ticks it), and names the other ways:
a private network such as Tailscale, or `wavectrl-server` on the computer of the DCS server.

## 7. Order of work
| Id | Block | Done when |
|---|---|---|
| **M0** | Mock-ups in HTML with the pieces of `docs/mockups/source`, at the exact size, then **the owner looks** | validated |
| **M1** | `room`, `link`, `host`: opening, invitation, joining, one picture for all, who is there, coming back after a cut | three windows show the same tracks with the same numbers; the cable is pulled and nothing is lost |
| **M2** | Positions, holding, transfer, point out, ask | HAWG41 goes from Centre to Approach to Tower between three windows |
| **M3** | Text, *show here*, drawings, shared board, areas | the same three windows work without another program, voice apart |
| **M4** | Direct line | two computers speak while SRS works, 200 ms at most on a local network |
| **M5** | Relief, assist, instructor, observer, limits by side | a position passes in the middle of an approach, nothing lost |
| **M6** | **Practising together**: one hosts a recording or the sample, the others join; the host alone has pause and speed | an exercise at three without DCS |
| **M7** | Optional: a file in `Scripts/Hooks` that writes in DCS's chat who opens and closes, and on which frequency | tried by the owner; without it, nothing else changes |

Mock-ups of M0: opening and invitation; joining and choosing a position; the Control window at three, with its panels; the eight states of a flight, side by side;
a call; text and ready-made sentences; shared board and areas; relief and its briefing; instructor and student; link cut, host lost; welcome window.

### Checks, after each block and at the end
| Pass | What |
|---|---|
| **Use** | Each journey is played by script in several windows and looked at; clicks and seconds counted; every empty, full, refused and late state drawn; keyboard alone; French, whose words are longer |
| **Design** | Side by side with the mock-up; 1600 × 960, 1280 × 720 and interface at 150 %; three themes; colour-blind eyes; nothing covers a label |
| **Solidity** | Twelve invented controllers, random orders, 5 % of packets lost, 200 ms of delay, cuts, host killed: **all must end with the same state**. Four hours without growing memory. Damaged messages never cause a panic |
| **Rule 1** | Everything sent to a side is recorded and searched for what its radars did not see: name, type, position, number of aircraft |
| **Fresh eyes** | Reviews of the code, of the safety of the link and of the use by agents who did not write it |

## 8. What the research gives
| From | Taken | Left |
|---|---|---|
| **Aurora** (IVAO) | list of controllers with call, text and transfer on the row; negotiation in one place with its states; accept without asking | choosing the next controller by hand each time; no relief found |
| **CRC, vStrips** (VATSIM USA) | covering free positions; pointing out, and turning it into a transfer; passing on; instructor marked everywhere | typed commands as the only way; a strip pushed to nobody is deleted |
| **EuroScope** | states by viewer; order of precedence; counter-offer; shift change as an observer first; flights given back after a drop | a sector taken without telling its holder |
| **vatSys, vacs** | hotline and ringing; calling the position, not the person | voice in a program apart |
| **OLDI, FAA** | transferred is not yet on frequency; the relief briefing | |
| **TRACS** | one relay, a password for each side, a frequency for each position | (GPL: facts only, no code) |
| **LotAtc** | shared and private drawings; places limited by side | needs its module in DCS; no transfer found |
| **DCS players** | "no way to know if there is a human controller": M7. Spying from the controller's seat: section 4 | |

### Not verified
- **The IVAO, VATSIM, FAA and LotAtc pages could not be opened from this machine**, whose network refuses them: they were read through search extracts. "Not found" does not mean absent.
- **Whether the DCS host needs Tacview Advanced**, a paid licence, for its real-time telemetry. Tacview's comparison table lists it for Advanced and Enterprise only.
  It worked with exporter 1.9.6 on the owner's computer: which edition was it?
- Several people through a real router, a real microphone, Windows and macOS: only the owner and their group can try them.

Main sources: [Aurora](https://wiki.ivao.aero/en/home/devops/manuals/aurora_manual) and its [advanced functions](https://wiki.ivao.aero/en/home/devops/manuals/advanced_aurora_functions),
[CRC](https://docs.virtualnas.net/crc/overview/), [STARS](https://docs.virtualnas.net/crc/stars/), [vStrips](https://docs.virtualnas.net/vstrips/),
[EuroScope](https://www.euroscope.hu/documents/EuroScopeUsersManual.3.2.14.0.pdf), [vatSys](https://virtualairtrafficsystem.com/docs/vscs/),
[FAA relief](https://www.faa.gov/air_traffic/publications/atpubs/atc_html/appendix_a.html), [OLDI](https://www.icao.int/MID/Documents/2023/AIDC-OLDI/ICAO%20MID%20workshop%20-OLDI%20message%20set.pdf),
[TRACS](https://github.com/denimchickensoft/TRACS), [LotAtc](https://www.lotatc.com/documentation/client/drawing.html), [SRS](https://github.com/ciribob/DCS-SimpleRadioStandalone/blob/master/PROTOCOL.md),
[Tacview editions](https://www.tacview.net/features/comparison/en/), [players](https://forum.dcs.world/topic/213356-live-atc-dcs-servers/).
