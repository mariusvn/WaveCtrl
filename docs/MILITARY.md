# Military radars: what is displayed, and what WaveCtrl should take

Researched on 2026-12-25. Sections 1 to 5: findings with their sources; 6: a proposal; 7: what could not be checked. Marks: **[2nd]** a secondary source (encyclopaedia, library, simulator), **[choice]** ours, not a standard.

## 1. Symbols
Seven identities are common to the standards: pending, unknown, assumed friend, friend, neutral, suspect, hostile ([APP-6 list][app6] [2nd]).
Only **friend, hostile and unknown** look the same on every linked system; the four others vary from one system to another ([JP 3-01][jp301], III-16).

| Identity | NTDS and its heirs, air | MIL-STD-2525 / APP-6, air (open at the bottom) | DCS F/A-18C | Colour in 2525 |
|---|---|---|---|---|
| Friend | half circle | arch | hemisphere, green | blue or cyan |
| Hostile | chevron `^` | pointed arch | caret, red | red |
| Unknown | half square | three-lobed cloud | bracket, yellow | yellow |
| Neutral | half hexagon (deduced: only whole ones, ships, are pictured) | square | none | green |
| Suspect | broken chevron | as hostile, dashed | none | red; amber in the newest |
| Assumed friend | broken half circle | as friend, dashed | none | blue |
| Pending | not found | as unknown, dashed | none | yellow |

Sources: pictures of colour NTDS beside 2525B in a [US Navy study][iitsec] (fig. 1); frames, dashes and colours in [milsymbol][milsymbol] (MIT) [2nd];
[DCS F/A-18C guide][hornet], p. 209 to 212.

| Question | Finding |
|---|---|
| Air, surface, under water | NTDS and 2525: top half for air, whole shape for the surface, bottom half under water. APP-6: closed on land and sea, open at the bottom in the air ([list][app6] [2nd]) |
| Trap for DCS players | In the Hornet the **top half is what your own sensors say, the bottom half what others say** ([guide][hornet], p. 209). A half shape there is not "air" |
| Confidence | A broken line means "not certain": pending, assumed, suspect |
| Colour | Always doubled by a shape. The Navy study used the same colours for both sets; 2525 symbols about 30 pixels wide, NTDS 24 |
| Speed leader | A line from the symbol in the direction of movement. Its length is a time on ATC displays ([STARS][stars], "PTL") [2nd]. In 2525 one arrow has a fixed length and means direction only ([milsymbol][milsymbol] notes that this length is debated) [2nd] |
| Raw video and tracks | SAGE showed the last seven sweeps as a trail, the newest brighter; an operator gave a track number to a trail ([an engineer's recollections][sage]). LotAtc's strictest profile also separates the radar spot from the track ([docs][lotadv]) |
| Lost tracks | STARS moves a coasting track along its last course and speed, then puts it in a list ([STARS][stars] [2nd]). The Hornet flashes a lost AWACS track at 3 Hz for 6 s, then removes it ([guide][hornet], p. 212). Never separate traffic with a coasting track ([FAA 7110.65][faa], 5-13-7) |
| Track quality | A number sent with each track on the data link. It decides which unit reports the track ([APL Technical Digest][apl]) |
| Jamming | Noise from a jammer gives a bearing without a range: the **strobe**, a line from the radar outwards (common knowledge, no source read). A fighter that reports a strobe is told the nearest group along that bearing, within 30° ([ACC][acc]) |

## 2. Data beside a track
No public document describing the label of an AWACS or CRC console was found (section 7). This is what doctrine and simulators say is known, and by whom.

| Item | Form | Given by |
|---|---|---|
| Track number | Five octal digits on Link 16, said digit by digit: "TRACK 0-1-2-3-3" ([ACC][acc]). DCS tools write "TN1005" | the system; it says nothing of the aircraft |
| Mode 1, mode 2 | two and four octal digits: mission, unit or tail ([list][iff] [2nd]) | transponder |
| Mode 3/A, mode C | four octal digits; altitude by 100 ft ([list][iff] [2nd]) | transponder |
| Mode 4, mode 5 | an encrypted answer: valid, or none ([list][iff] [2nd]) | transponder |
| Altitude | Labels: hundreds of feet. **Voice: nearest thousand**; "altitude unknown" if a radar able to measure it did not; left out if it cannot ([ACC][acc], IV-5) | 3D radar, mode C |
| Speed, course | knots; "fast" from 600 kt, "very fast" above 900 kt ([ACC][acc], IV-8) | the tracker |
| Aircraft count | one track with a number for a formation ([JP 3-01][jp301], III-15) | person, or radar if it tells them apart |
| Type | "FULCRUM", "fighter" | person, plan, recognition by the aircraft's radar |
| Fuel, weapons | LotAtc: only for aircraft that report it by data link, else "No datalink data" ([docs][lotobj]) | data link or the pilot's voice |
| Target of a fighter | word "targeted", or a shot line within 3 NM of the track ([ACC][acc], IV) | pilot's voice, data link |
| Hooked track | Hornet: friend: type, callsign, fuel, bearing and range; hostile: type, speed, course, bearing and range; unknown: the same without type ([guide][hornet], p. 213 to 215) | |

LotAtc's default label for aircraft: name, altitude, type; under the mouse, also climb, speed and position from the bullseye. An enemy whose name
is hidden shows its track number instead ([docs][lotlabel]).

## 3. References, and how a picture is said
| Reference | Rule |
|---|---|
| **Bullseye** | Magnetic bearing and range **from the point**, to the degree and the mile: "225/30". For everyone ([ACC][acc], IV-4) |
| **BRAA** | Bearing, range, altitude, aspect **from one friendly aircraft**. For one pilot, and for a threat call. It never needs the bullseye |
| **Aspect** | Angle between the target's course and the line to the fighter: hot 0 to 30°, flank 40 to 70°, beam 80 to 110°, drag 120 to 180° ([ACC][acc], fig. 1). All but hot are followed by a direction: "flank northeast" |
| **Group** | Any number of contacts within **3 NM** of each other in azimuth and range; one contact is assumed unless more are said; "heavy" from three |
| **Order of a group** | place, altitude, course or aspect, declaration (bogey, friendly, neutral, bandit, hostile), then count, type, high, fast |
| **Picture** | Number of groups, shape, names, then each group. Shapes: single, azimuth, range, wall, champagne, vic, box, ladder. Friends and neutrals are left out |
| **Priority** | nearest to the fighters, then most capable, then above 40,000 ft, then largest |
| **Threat** | default 35 NM from an untargeted group; targeting starts at 45 NM |
| Killbox, grid | A killbox is an area with rules for fires, defined on top of an area reference system ([AJP-3.3.5][ajp], annex B). Not checked in a primary source: the 30-minute cell cut in quadrants and nine keys |
| Zones | ROZ: airspace where some users are restricted, such as a tanker's orbit; MEZ: airspace reserved for surface-to-air missiles ([AJP-3.3.5][ajp], annex B) |
| DCS tools | LotAtc: rings, corridors, orbits, polygons with a floor and ceiling ([docs][lotdraw]); an F-14 navigation grid ([docs][lotgrid]). SkyEye, a voice bot, follows the same ACC manual ([docs][skyeye]) |

For the display: a controller reads **groups, not aircraft**; numbers must be those said (magnetic, whole miles); a group keeps its name until a new picture.

## 4. Identification
| Question | Air defence | Civil control |
|---|---|---|
| Aim | friend or foe, for a decision to engage | which flight plan is this echo |
| Who | the air defence commander holds the authority and delegates it down to the console ([JP 3-01][jp301], III-16) | the controller of the sector |
| By what | **Positive**: eye, IFF, recognition of the echo. **Procedural**: obeys the corridors, altitudes, times ([JP 3-01][jp301], III-13) | code, position report, turn ([FAA 7110.65][faa], 5-3) |
| Criteria listed | IFF modes, position sent by data link, procedures, voice report matching an echo, visual, point of origin, manoeuvres, same formation ([JP 3-01][jp301], V-8) | |
| No answer | **proves nothing**: "lack of friend" is not a positive identification (III-13) | cannot be matched |
| Over time | pending or unknown, then an identity; it changes when better evidence comes, and a group that splits keeps its identity if it was never lost | the label stays with the echo |
| Hostile | an identity, **not an order to fire** (III-16) | does not exist |

SAGE worked the same way: a new track was "unknown", was compared with flight plans, became "friendly" or "unidentified", and "hostile" only by a
decision, often after an interceptor had looked ([recollections][sage]). In the brevity words, bogey is an unknown, bandit a known enemy, hostile an
enemy that may be engaged ([SkyEye's definitions][skyeye] [2nd]).

## 5. Military control at airfields
| Subject | Finding |
|---|---|
| RAPCON | The same system as a civil American approach: STARS serves the FAA and the radar approach controls of the Defense Department ([FAA][tamr]). So: the same labels, our "American terminal" profile |
| Formation | One flight for the controller; only the leader answers with a code, the others on standby. Standard: within 1 NM and 100 ft of the leader. **Add 1 NM** to the minimum around one, 2 NM between two ([FAA 7110.65][faa], 2-1-13, 5-5-8). The count comes before the type in the flight data. So a wingman is an echo without a code: no radar says it is a friend |
| Overhead break | "Report initial", "break at midfield, report break", pattern altitude, "right turns" if not standard; from the initial point the flight is visual and its IFR plan cancelled ([FAA 7110.65][faa], 3-10-12). Already in `crates/picture/src/pattern.rs` |
| PAR display | Two views one above the other: elevation with the glide path, azimuth with the centreline ([description][par] [2nd]); 10 to 20 NM ([AFMAN][afman]). The Approach page already has both |
| PAR words | every 5 s: "on glidepath", "slightly / well above", "left of course and correcting", "going above"; the distance at each mile; "at decision altitude"; "over landing threshold" ([FAA 7110.65][faa], 5-12) |

## 6. Proposal: an "Air defence" profile
### 6.1 Rules
1. **Identity is separate from control.** Today `ControlState::Hostile` is both, and declaring a friend releases the flight (`Work::declare`). Add
   `Identity { Pending, Unknown, AssumedFriend, Friend, Neutral, Suspect, Hostile }` to `Work`, and keep `ControlState` for who controls.
2. **The machine only says three things:** Pending; Friend, from a valid mode 4 answer (`Track::is_friend`); Assumed friend, from a plan of our side
   matched by its code. All the rest is a person's word. Hostile and Suspect are never automatic.
3. **No mode 4 answer changes nothing**, neither shape nor colour. It may be written ("M4 none") only if a radar that asks was in range.
4. **Two sources that disagree are both shown**: the shape follows the person, and the label writes the sensor's word in yellow (declared hostile, `M4` valid).
5. **A lost track takes its identity with it:** a new track is Pending, even at the same place.
6. A person's declaration is kept with its author and its time, for Debrief and for the other controllers.

### 6.2 Symbols
Top halves, as NTDS: all are aircraft, they are small, and Hornet pilots know three of them. Points from the centre at 1x, y downwards, upright whatever the
course. Lines 2.0 wide. In the centre, what the radars gave: disc of radius 2.2 (transponder) or cross with arms of 3.0, line 1.5 (echo only).

| Identity | Shape around the centre | Night | on `#0b1115` | on `#10191c` |
|---|---|---|---|---|
| Pending | none: today's disc of 4.0, or cross of 5.0 | `#c3ccd1` | 11.7 | 10.9 |
| Unknown | (-7, 1) (-7, -7) (7, -7) (7, 1) | `#f0e2a0` | 14.6 | 13.7 |
| Friend | half circle of radius 8 above the centre, 0° to 180° | `#7fd4ff` | 11.5 | 10.8 |
| Assumed friend | the same in three pieces: 0 to 40°, 65 to 115°, 140 to 180° | `#7fd4ff` | 11.5 | 10.8 |
| Neutral | one bar: (-8, -7) (8, -7) | `#7be08e` | 11.7 | 10.9 |
| Hostile | (-8, 3) (0, -8) (8, 3) | `#ff9a55` | 9.1 | 8.5 |
| Suspect | the same in three pieces: (-8, 3) (-5.8, 0); (-3.6, -3) (0, -8) (3.6, -3); (5.8, 0) (8, 3) | `#ff9a55` | 9.1 | 8.5 |

- Drawn at 1x and 2x on `#10191c`: the seven are told apart without colour. Two first drafts failed: a half hexagon for Neutral looks like Friend, and
  automatic dashes blur at this size. Hence the bar **[choice]** and the fixed pieces.
- **Hostile stays orange**, as PLAN 5 decided: red belongs to what needs action now. Players expect red, so the theme editor should allow it.
  Unknown is a pale yellow, away from the caution yellow `#ffd84a`. To a colour-blind eye Unknown and Neutral are nearly one colour: only the shape tells.
- States: selected, the ring moves from 9 to 12; speaking, rings at 15 and 20; coasting, the shape stays, the centre becomes today's dashed X and the vector
  is dashed; mine (`Assumed`), the callsign in `#f4f7f8`, the rest in the colour of the identity.
- **Vector: 1 minute**, as today, with 2 minutes proposed beyond 100 NM. A fighter at 480 kt covers 8 NM in it. None without a measured speed.
- Own radars: a small mast, line (0, 5) (0, -3) and an arc of radius 5 above it, `#6f828b` **[choice]**. A destroyed radar is crossed.

### 6.3 Labels
Fields of `FieldKind`; those in **bold** do not exist yet.

| Kind | At rest | Under the mouse, more |
|---|---|---|
| Pending, Unknown | `Callsign` (gives `P4041`) / `Alert` `Level` `ClimbArrow` `GroundSpeed` | `MagneticHeading` `Bullseye` / `Squawk` **Mode4** `RadarSource` / `FreeText` |
| Suspect, Hostile | the same, **DeclaredCount** after the name | `MagneticHeading` `Bullseye` / **DeclaredType** `RadarSource` / **IdentityBasis** `FreeText` |
| Friend, Assumed friend | `Callsign` `FlightSize` / `Alert` `Level` `ClimbArrow` `GroundSpeed` / **Target** | `Type` `Squawk` **Mode4** / `MagneticHeading` `Bullseye` / `FuelState` **Weapons** / `FreeText` |
| Neutral | `Callsign` / `Level` | `GroundSpeed` `Squawk` / `Bullseye` `FreeText` |

| Missing field | Writes | Needs |
|---|---|---|
| **Mode4** | `M4`, or `M4 none` if asked without answer | `Track::is_friend` cannot tell "no answer" from "not asked": make it three values |
| **IdentityBasis** | `M4`, `PLAN`, or `iris 09:41` | author and time in `Work` |
| **DeclaredCount**, **DeclaredType** | `x2`, `SU27`, typed by a controller | two orders. `FlightSize` and `Type` read only the plan, and rightly |
| **Target** | `> H4033`, given by the controller | one order; a data link later |
| **Weapons**; `FuelState` exists but is always empty | as reported | the pilot's voice typed in, or a data link from DCS |
| **Braa** | `225/10 39 HOT` from a chosen fighter | the reference fighter |

Also: an option to write levels in thousands of feet, as they are said (`39` for `390`). Track numbers can stay decimal.

### 6.4 Bullseye and BRAA
- **Bullseye**: today it is only a beacon of the chart (`georgia.ron`). Draw it from `Chart::bullseye`: rings of 9 and 5, disc of 1.5, `#8d9ba2`, its name beside
  it; on demand, a rose with ticks each 30° and rings each 20 NM. Copy "225/30" from the menu of any track or place.
- **BRAA line**, from a friend A to a track B: a line of 1.2 in `#ffd84a`, a ring of 4 around A's end so that the direction is seen, and the text beside the middle:
  `225/10  39  HOT` or `225/10  39  FLANK NE`.
  - Bearing: `bearing_deg(A, B)` minus the variation, whole degree, 360 and never 000. Range: whole miles.
  - Altitude of B in thousands. No altitude: `---` if a radar that measures it sees B, else nothing.
  - Aspect: angle between B's velocity and the bearing from B to A. The manual leaves gaps between its bands; cut at 35, 75 and 115° **[choice]**. No measured speed, no aspect.
  - Second line on demand, the intercept: smallest t > 0 with |AB + vB·t| = speed of A × t, written `HDG 210  3 min`. Without a solution: nothing.
  - If either end coasts: the line is dashed, the values stay those of the last plot and their age is written; removed with the track. LotAtc does this too ([docs][lotbraa]).
- **Rule 1 trap**: the count in a group is the number of *tracks*, a minimum. Write `2 contacts`, never `2 aircraft`, and nothing at all for one.

### 6.5 Tools, by value for a DCS player acting as GCI
Effort is agent time, tests and pictures included, by comparison with the 4 to 25 minutes of each block in `docs/progress/plan.md`.

| Rank | Tool | Exists today | Effort |
|---|---|---|---|
| 1 | Identity apart from control, seven symbols, "Air defence" profile, one key for each declaration | four declarations, one hostile symbol | 25 to 40 min |
| 2 | BRAA line between two flights, kept in a list, with aspect | `measure.rs`: follows flights, bearing and range | 10 to 15 min |
| 3 | Bullseye drawn and named, "225/30" from any track, measures from it | cursor's position in the status bar | 10 min |
| 4 | Group box: tracks chosen by hand, or suggested within 3 NM; rounded outline 14 points around, one label (name, bullseye, altitudes, course, declaration, contacts) | none | 25 to 40 min |
| 5 | "Nearest threat" of a fighter: the BRAA to the nearest track that is not a friend | none | 10 min, after 2 |
| 6 | Picture: groups by priority, shape, and the sentence to say | `speech.rs` for orders | 30 to 45 min, after 4 |
| 7 | Zones with floor and ceiling: ROZ, MEZ, CAP station, tanker track; a warning when a track enters | sectors, minimum areas | 30 to 45 min |
| 8 | Threat ring: untargeted hostile within 35 NM of a friend, in yellow | conflict alert | 15 min, after 1 |
| 9 | Fighter to target: a thin line and the `Target` field, given by the controller | none | 15 min |
| 10 | Intercept heading and time | time to a place | 10 min, after 2 |
| 11 | Formation: +1 NM in the conflict alert when the plan has several aircraft | `conflict.rs` | 10 min |
| 12 | Killbox grid, F-14 grid | none | 15 min each; check the numbering first |
| 13 | Surface symbols (whole shapes), jamming strobes, fuel and weapons by data link | none | wait for DCS: unknown |

1 to 3 make the page usable; 4 to 6 make it a GCI's.

## 7. Not verified, or not public
- **Own radar**: no standard symbol found. **Consoles**: the labels, colours and keys of the E-3, of CRCs, of ACCS and of STRIDA. Only general descriptions were found; nothing here claims to copy them.
- **Read refused by the site**: MIL-STD-2525C and D, the Navy's symbol guide (ADA484484), the study of 2525 air symbols (ADA552350), the AWACS station redesign
  (ADA275187), the CRC manuals (AFMAN 13-1 CRC). The 2525 column comes from milsymbol. STANAG 1241 and 5516 were not found in full.
- **Older editions**: ACC was read in the 2021 edition (public release, from a [copy][acccopy]); October 2024 replaces it. JP 3-01 was read in the 2012 edition.
- Real values: identification matrices, formation criteria, engagement ranges and mode 4 or 5 procedures are set for each theatre and not public. The 3 NM × 10,000 ft
  of JP 3-01's figure is an example.
- The meaning of NTDS shapes rests on one picture and on their use in the Hornet; no Navy table was read. The PAR display rests on one encyclopaedia.
- LotAtc and SkyEye were read, not run. The F10 map of DCS and its F-16C pages were not checked.

[app6]: https://en.wikipedia.org/wiki/NATO_Joint_Military_Symbology
[jp301]: https://defenseinnovationmarketplace.dtic.mil/wp-content/uploads/2018/02/JointDoctrine-CounteringAirandMissileThreats.pdf
[iitsec]: https://xcdacademy.s3.amazonaws.com/iitsec/2002/RLADAH2157JKC03D.pdf
[milsymbol]: https://www.npmjs.com/package/milsymbol
[hornet]: https://www.digitalcombatsimulator.com/upload/iblock/ea9/lxf69u2uk1fhqq7ndb55z9egzabe8hdg/DCS%20FA-18C%20Early%20Access%20Guide%20EN.pdf
[stars]: https://docs.virtualnas.net/crc/stars/
[sage]: https://www.ed-thelen.org/comp-hist/CasteelSageRecollections.html
[apl]: https://secwww.jhuapl.edu/techdigest/Content/techdigest/pdf/V23-N2-3/23-02-McDonald.pdf
[faa]: https://www.faa.gov/documentLibrary/media/Order/7110.65BB_Basic_dtd_2-20-25.pdf
[tamr]: https://www.faa.gov/air_traffic/technology/tamr
[acc]: https://www.alssa.mil/MTTPs/ACC
[acccopy]: https://patchwiki.biligame.com/images/falconbms/4/4d/bk4r9hhn7nikkkx0xte1bmcd0uncskf.pdf
[iff]: https://en.wikipedia.org/wiki/Identification_friend_or_foe
[ajp]: https://assets.publishing.service.gov.uk/media/65eb0ff562ff489bab87b366/AJP_3_3_5_EdC_Airspace.pdf
[par]: https://en.wikipedia.org/wiki/Precision_approach_radar
[afman]: https://www.wbdg.org/FFC/AF/AFMAN/116401_Precision_Approach_Radar.pdf
[skyeye]: https://pkg.go.dev/github.com/dharmab/skyeye/pkg/brevity
[lotadv]: https://www.lotatc.com/documentation/annexes/server_profiles/advanced-realistic/
[lotobj]: https://www.lotatc.com/documentation/manual/lotatc_client/topics/objects/
[lotlabel]: https://www.lotatc.com/documentation/manual/lotatc_client/topics/labels/
[lotbraa]: https://www.lotatc.com/documentation/manual/lotatc_client/topics/braa/
[lotdraw]: https://www.lotatc.com/documentation/manual/lotatc_client/topics/drawing/
[lotgrid]: https://www.lotatc.com/documentation/manual/lotatc_client/topics/navgrid/
