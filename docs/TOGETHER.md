# Several controllers on one map

**Status: built, tried on Windows and approved by the owner**, M1 to M5 (section 7), but for what "Not built" lists there. How to use it: `GUIDE.md`. Researched on 2026-12-26. Covers J1 to J8, K4, K7, G9, H4, B10 and E11
of `FEATURES.fr.md`.

Goal: a tower, an approach, a centre and a range control of the same group work the same sky, each at home, as if in the same room.
Easy: from the invitation to the first aircraft in under a minute, without reading anything. Complete: nothing sends them back to Discord.

## 1. Decisions
| Topic | Choice | Why |
|---|---|---|
| Mod in DCS | **None** | TRACS and sneaker share one Tacview link between many controllers without one |
| Truth | One **host** reads Tacview, runs the radars once for each side, sends each side its own picture | Rule 1, and one number for each track: today two windows may call the same aircraft P4041 and P4038 |
| Who hosts | **Any window** (one click), or `wavectrl --serve`, the same without a window, beside DCS or on any computer | The first is easy, the second is always on and is the one for a server where both sides are played |
| Joining | **A short code** to paste or read aloud, `WC-7K3F-9QXM-…`, 24 characters: where the host is, and which side. Address and password also work | The owner's idea; nothing to explain on Discord |
| Port of the router | **Opened by the program itself, with UPnP**, and closed at the end | The owner's idea: nobody has to look into their router |
| Network | One TCP port, with frames of `postcard`; voice goes through it too | The simplest that works, without an asynchronous runtime. No encryption: the owner wants no heavy safety |
| What holds a flight | **The position, never the person** | A drop, a change of person, or two positions held by one are then the same simple thing |
| Pilots' radio | SRS, as today | |
| Between controllers | **Our own voice line and text**, in the same link | SRS voices are not encrypted, and by default the other side may listen |
| One window alone | Unchanged, for recordings and live missions | Nobody pays for what they do not use |

## 2. What it is to use
**Opening.** *Session > Work Together…* on a live mission: name of the session, *Open*. Each code has its button to copy it.
**Joining.** Paste the code in the welcome window. The dialog says what was found (mission, radio, who is there), then one chooses a position.

**Positions.** Three kinds, by what they hold:

| Kind | Holds | Examples |
|---|---|---|
| Airfield | the ground and the circuit of one field | Clearance, Ground, Tower |
| Radar | flights in an airspace | Approach, Control, Centre, air defence |
| **Range** | **areas**, and the flights that are in them | Blackjack at Nellis (section 3) |

They are proposed from the map's airfields and frequencies, so that every theatre works at the first try; Nevada has its real ones; a group may bring its own list in a file.
One person often holds several, each on its own frequencies, as in the FAA's facilities: a flight belongs to one of them, and moves from one to the other without asking.
**Which of them a gesture is for** is guessed and shown before (`shared/several.rs`): the pilot's frequency, the field, the area, then the main one.
Closing one of them, one chooses whether its flights follow or stay with it: they are then free, and there for whoever opens it next.
**Nobody answers for a position that is not held** (the owner: their group does not work "top down"): it is closed. Without a position, one watches and listens.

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
| Take from somebody present | One asks, they give or refuse. Only the host may take without, and everybody reads it |
| Give an order to a neighbour's flight | Refused with "HAWG41 is with iris": *Ask*, or *Do it anyway*, which both of them then see |
| Several flights | Selected together, then taken, transferred or released in one gesture. Departures of one's own field may become one's own by themselves |
| Identity, name, count, type, note | Anybody of the side; everybody sees it, with its author |

**Two at once**: the host decides who was first; the other reads "iris was first" and their screen is right again. **Undo** takes back one's own last gesture only,
and not once somebody else has built on it. The panel *Controllers* lists the last changes made by others, by name.

Leaving with flights in hand asks to whom they go.

## 3. Ranges: the NTTR first
From the public manual of the range (AFMAN 13-212 vol. 1, NTTR addendum A, 24 July 2020). Positions ready in the program for Nevada:

| Position | MHz | Has |
|---|---|---|
| Nellis Clearance, Ground, Tower, Approach | from DCS or the group's file | the base and around it |
| **Nellis Control East**, "Sally" | 317.525, 126.65 | the eastern side: Coyote, Caliente, Elgin, the Sally corridor |
| **Nellis Control West**, "Lee" | 254.4, 119.35 | the western side |
| **Blackjack**, range monitoring | 377.8, 123.55 | all the ranges: who is in, what is active |
| Creech Tower | 360.625, 118.3 | its field, and R-64D to G, which it lends |
| Silverbow Tower (Tonopah) | 257.95, 124.75 | its field and the airspace around it |
| Dreamland Approach | 261.1, 126.15 | R-4808 |
| Air defence (the "GCI" of the manual) | chosen by the group | advice to those who work in the ranges |

**Blackjack does not separate aircraft.** On a range, military flights separate themselves (MARSA). The window follows that: its holder sees ranges first, flights second.

| Step | On the radio, by the manual | In WaveCtrl |
|---|---|---|
| 1 | Nellis Control: "Cleared scheduled, contact BLACKJACK, range altimeter…" | One click: *Transfer to Blackjack*, with the sentence and the altimeter to say |
| 2 | The leader checks in: callsign, number, ranges and times, working frequency, ranges shared or not, remarks | A **check-in card**: what the plan says is filled in, the rest is typed or clicked |
| 3 | Blackjack gives the state of the ranges, then "Cleared Tactical" | The card shows what is active and who is there; *Cleared tactical* puts the flight on its range and on that range's frequency |
| 4 | Leaving, the leader checks out, then calls Nellis Control | *Check out*, then the transfer back is proposed |

- **Panel *Ranges***: each area with cold, asked, **hot**, or closed; from and to which altitude and time; who is in; working frequency (R-61 on 341.925, R-74 on 228.0…); people on the
  ground; a note. The scope draws the same thing, by outline and word as well as by colour.
- **Lending an area**: Blackjack asks Creech Tower for R-64D and E, Creech releases them, Blackjack says they are hot, and Creech may ask them back for a recovery. The same
  gestures as for a flight: ask, accept, refuse, give back.
- **Alerts**: a flight about to enter an active area where it is not expected; one that leaves its range; one still there when its time is over. The conflict alert is silent
  between two flights that are both *cleared tactical* in the same area, and only then.
- Ordnance, targets and scoring are left to the free note.
- Other theatres: any area of the chart, drawn or read from a file, can be held in the same way.
- The outlines DCS draws are read by each window from its own DCS and never sent: the host only says "R-64C is hot".

## 4. Communications
| Means | How |
|---|---|
| **Direct line** | Hold a controller's microphone: they hear at once. Hold **T** to answer who just spoke, else to speak to everybody. No ringing, nothing to pick up |
| | It calls the **position**: whoever holds it answers |
| **Text** | The side, one position, or **about a flight**: a click on the message selects it. Ready-made sentences, one line to answer, never a window in front of the traffic |
| **On the map** | *Show here*: a ring that everybody sees for 10 s, with its author. Drawings shared or private: lines, zones, notes, with an end time |
| **Shared board** | For each airfield: runway in use, wind, altimeter, information letter, state (open, closed, breaks only). A change asks each concerned position to read it |
| **Areas** | Section 3: everybody sees their state, their holder alone changes it |
| **Who is there** | Panel *Controllers*: position, person, frequency, speaking or not, away, link lost |

Tactical calculations (targets, intercepts, threats) stay out, as in the journal. Air defence takes part as a position: it holds, transfers, declares and speaks.

The two sides are kept apart: other picture, other list, other voices.

## 5. When something breaks
| Event | What one sees |
|---|---|
| Link cut for a few seconds | The traffic continues by prediction, dashed; a yellow line says for how long; orders wait greyed, then go |
| Cut for long | "No radar picture", never old traffic that looks alive. Orders are blocked. It tries again by itself |
| A controller drops | Position, flights and areas are kept for 3 min, and everybody reads it; meanwhile anybody may take the position over, with its flights; then they are free. Coming back finds everything |
| The host stops or crashes | Everything is written as it happens; started again, the session resumes with the same positions and orders |
| The host's window closes | It asks first, and says who is there |
| Another mission begins | Positions, people and drawings stay; flights and tracks go; everybody follows by themselves |
| Two versions | Said at the door, with which one to update |

## 6. How it is made
```mermaid
flowchart LR
  T[Tacview] --> H
  subgraph H[Host: a window, or --serve]
    F[feed + radar] --> B[Room blue]
    F --> R[Room red]
  end
  B <-->|picture, orders, voice| B1[Tower]
  B <--> B2[Approach]
  R <--> R1[Red controller]
```

| Crate | Role | May depend on |
|---|---|---|
| `picture` | `handover`: who holds a flight, offers, point outs, requests, check-in; `positions`: the posts and the areas | nothing of ours |
| `together` | `room` and `rules`, without network nor clock: what changes, and whether one may. `host`, `guest`, `router`, `code` | `picture`, never `world` |
| `app` | The host's pictures, the dialogs and the panels; without a window, the same program with `--serve` | all |

The window of the host is a guest of its own session, through this computer: there is one way for everything, and it is the one that is tested.

- `Board` stays as it is: the sum of the orders. Each gets an author, a position and a number given by the host. Old files are read.
- A `Player` that follows a session hands over the same `Moment` as today: the scope, the labels, the alerts and the plugins do not change.
- The dependency test also covers `together`: it does not know `world`.
- A picture goes out each second, about 20 kB for 100 aircraft: 15 controllers need 2.5 Mbit/s of upload. Who speaks on the radio goes apart, in a few bytes. Over a link that
  is too slow the newest picture takes the place of those that wait: what is shown is never old.
- Tacview's password stays with the host. In a shared session one is always in the present.
- Debrief of a shared session opens when the mission is over, not when one leaves (answers question 24 of the journal).
- Plugins stay on each one's computer and obey the same rules of holding as their user.

**Hosting from home.** *Open* asks the router by UPnP (`igd-next`, MIT) for a TCP port and for the public address, so no outside service is needed. The port is lent for an
hour and renewed: a crash leaves nothing open. The dialog says what happened, in words: "Port 10320 is open", or why not.

**The code** is 15 bytes: version, public address and port, address on the local network, a small number drawn for each side at each session, check. They are
scrambled with a fixed key and written in 24 letters and digits, without those that look alike (0 and O, 1 and I). No heavier safety, as decided by the owner: controllers in DCS
are friends.
- Nobody reads an address in it at a glance. It is not a secret: the program is open, so whoever wants to can undo it.
- Blue and red have different codes, so that nobody lands on the other side by mistake or out of curiosity (rule 1).
- The check tells a mistyped code at once, before any connection. A code holds for one session.
- The local address is there for two people in the same house, since many routers do not lead back inside. The window tries both and keeps the first that answers.

| When UPnP cannot do it | What the dialog offers |
|---|---|
| Turned off in the router | How to turn it on, or which port to open by hand |
| Several homes behind one address (4G, 5G, some fibre), or two routers in a row: seen when the router's own address is not a public one | A private network such as Tailscale, or another host |
| Nothing works | `wavectrl --serve` on the computer of the DCS server, whose code is the same for everybody |

## 7. Order of work
| Id | Block | Done when |
|---|---|---|
| **M0** | Mock-ups in HTML with the pieces of `docs/mockups/source`, at the exact size, then **the owner looks** | validated |
| **M1** | `room`, `link`, `host`: opening, router, code, joining, one picture for all, who is there, coming back after a cut | three windows show the same tracks with the same numbers; the cable is pulled and nothing is lost |
| **M2** | Positions, holding, transfer, point out, ask | HAWG41 goes from Centre to Approach to Tower between three windows |
| **M3** | **Ranges**: areas, their panel, check-in and check-out, lending; the positions of Nevada | a flight goes Nellis Control, Blackjack, R-64 lent by Creech, and back, between three windows |
| **M4** | Text, *show here*, drawings, shared board | the same three windows work without another program, voice apart |
| **M5** | Direct line | two computers speak while SRS works, 200 ms at most on a local network |

Mock-ups of M0: opening and its code; joining and choosing a position; the Control window at three, with its panels; the eight states of a flight, side by side; **Blackjack's
window over the NTTR**, with the ranges and a check-in; lending an area; a call, text and ready-made sentences; shared board; link cut and host lost.

**Not built**, to keep it simple; to be asked for if they are missed: several flights in one gesture, accepting without being asked, an offer that gets louder
after a minute, departures of one's own field that become one's own, the list of what others changed, a volume and a key of one's own for the direct line, drawings that are
private or end by themselves.

**Left out**: relief of a position and training (instructor and student, exercises together), at the owner's request; and in the same spirit, assisting, carriers, limits by side, a file in
DCS that writes in its chat. A recording can still be hosted, but only for our own tests.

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
| **DKS ATC** (DCS, in the browser): the closest to this plan | names who was first; an order on another's flight is refused, with a way to force it; asking for a release; a pointed out flight one can ask for; several flights at once; undo that spares the others' work | an invitation shares the words but not the picture, each brings their own feed; no voice between controllers in its manual; an offer lapses after 2 min |
| **Aurora** (IVAO) | call, text and transfer on the row of a controller; negotiation in one place, with accept, counter and deny; free text that follows the flight; radio key that mutes the call; accept without asking | the next controller is chosen by hand |
| **CRC, vStrips** (VATSIM USA) | covering free positions; pointing out, and turning it into a transfer; passing on; changing position without reconnecting | typed commands as the main way; a strip pushed to nobody is deleted |
| **EuroScope** | states by viewer; order of precedence; counter-offer; flights given back after a drop | **its voice between controllers is gone** since VATSIM changed its voice system |
| **vatSys** | hotline that opens at once, and ringing | |
| **OLDI** | transferred is not yet on frequency | |
| **NTTR manual** | the whole of section 3 | weapons, targets, lasers |
| **LotAtc** | key of the server remembered at the first visit; reconnection by itself, with the time left; private and shared drawings | needs its module in DCS; its list of controllers and its text, but no transfer found |
| **TRACS** | one relay, a password for each side, a frequency for each position | (GPL: facts only, no code) |

What none of them has all at once, and WaveCtrl would: one picture filtered by the radars, voice between controllers, ranges held as a
range control holds them, and nothing to install in DCS.

### Not verified
- Read at the source: both Aurora manuals, EuroScope 3.2.14, CRC, STARS, vStrips, vatSys, DKS ATC, LotAtc. **Through search extracts only**: OLDI. The NTTR manual was
  read in a [copy](https://gist.github.com/robbiekills/ce2c2281fda5615377f65d5d481470e1), its own site refusing programs; it is of 2020, and frequencies change. None of these programs was run. "Not found" does not mean absent.
- **Whether the DCS host needs a paid Tacview** for its real-time telemetry. Tacview's comparison table gives it to Advanced and Enterprise only, without saying whether
  that is to send or to receive. It worked with exporter 1.9.6 on the owner's computer: which edition was it?
- The owner tried it on Windows and approved it. A real router, a real microphone and macOS could not be tried by its author.

Main sources: [Aurora](https://wiki.ivao.aero/en/home/devops/manuals/aurora_manual) and its [advanced functions](https://wiki.ivao.aero/en/home/devops/manuals/advanced_aurora_functions),
[CRC](https://docs.virtualnas.net/crc/overview/), [STARS](https://docs.virtualnas.net/crc/stars/), [vStrips](https://docs.virtualnas.net/vstrips/),
[EuroScope](https://www.euroscope.hu/documents/EuroScopeUsersManual.3.2.14.0.pdf), [vatSys](https://virtualairtrafficsystem.com/docs/vscs/), [DKS ATC](https://www.digitalkneeboardsimulator.com/manual/atc-positions),
[NTTR manual](https://static.e-publishing.af.mil/production/1/nellisafb/publication/afi13-212v1_accsup_nttrsup_add_a/afman13-212v1_nttr_add_a.pdf), [OLDI](https://www.icao.int/MID/Documents/2023/AIDC-OLDI/ICAO%20MID%20workshop%20-OLDI%20message%20set.pdf),
[TRACS](https://github.com/denimchickensoft/TRACS), [LotAtc](https://www.lotatc.com/documentation/manual/lotatc_client/topics/connect/), [SRS](https://github.com/ciribob/DCS-SimpleRadioStandalone/blob/master/PROTOCOL.md),
[Tacview editions](https://www.tacview.net/features/comparison/en/).
