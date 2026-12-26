# The radio: what SRS says over the wire
SimpleRadio Standalone (SRS) is under the GPL, so nothing of it was copied. One reader described the protocol of version 2.5.0.0 from its public
source, in facts only; `crates/srs` was written from that description by another, who did not read the source, and checked against a server that ran.
This page is that description, cut down to what WaveCtrl uses.

## TCP, port 5002: who is there
One JSON object for each line (`\n`), in UTF-8. Letters outside ASCII are sent as `\uXXXX`: the server may cut one in two.

| `MsgType` | Meaning |
|---|---|
| 0 | a client changed, without its radios |
| 2 | first message of a client, answered with everybody (`Clients`) and `ServerSettings` (all texts) |
| 3 | a client changed, with its radios |
| 5 | a client left |
| 6 | the version is too old (before 1.9) |
| 7 | External AWACS Mode: `ExternalAWACSModePassword` in clear; the answer holds the side in `Client.Coalition`, 0 when it is refused |

Every message has `Version`; those of a client have `Client`: `ClientGuid` (22 ASCII letters, new for each connection), `Name`, `Coalition` (0 none, 1 red,
2 blue), `Seat`, `RadioInfo`, `LatLngPosition`. The side must be repeated in each message, or it is lost. There is no farewell: one hangs up.

`RadioInfo`: `unit` (type in DCS), `unitId`, `radios` (11 of them, the first one being the intercom: `freq` in Hz, `modulation` 0 AM, 1 FM, 3 off) and `iff`:
`status` (0 off, 1 on, 2 ident), `mode3` (the four octal digits read as a decimal number: 77 is 0077; -1 off), `mode4`, `control` (2: not fitted).

**The server tells everybody all of everybody**, the other side included. `crates/app/src/control/srs_radio.rs` decides what may be shown (rule 1).

## UDP, same port: voices
A client sends its 22 letters every 15 s, and gets them back: the server then knows where to send voices. A voice packet, little-endian:

| Offset | Size | What |
|---|---|---|
| 0 | 2 | length of the packet |
| 2 | 2 | A, length of the audio |
| 4 | 2 | F, 10 for each frequency |
| 6 | A | one Opus packet of 40 ms, mono |
| 6 + A | F | for each frequency: Hz (`f64`), modulation, encryption key (0: none) |
| 6 + A + F | 4 | unit |
| 10 + A + F | 8 | number, one more for each packet |
| 18 + A + F | 1 | times it was relayed |
| 19 + A + F | 22 + 22 | who speaks, then who sends |

With one frequency and 88 bytes of audio: 161 bytes, the frequency at 94, the number at 108, who speaks at 117.

Nothing marks the end of a call: 350 ms of silence do. The server sends a packet to whoever has a radio within 500 Hz with the same modulation. It sends
one's own voice back only on its test frequencies (`TEST_FREQUENCIES`, 247.2 and 120.3 MHz AM at first).

## Aircraft
Seen once: `unitId` 0x01001200 for the aircraft that Tacview calls 0x1201. `player.rs` takes the last six digits plus one, wants the same type, and else
looks for the pilot's name. **To be checked with more aircraft.**

## Not done
Line of sight and range of the radios (each client works them out by itself), encryption, intercom, relays. A transponder that answers in mode 4 alone is taken for a silent one.

## To try it alone
SRS comes with a server without window and with a program that speaks. **Its server opens the port of the router by itself (`UPNP_ENABLED`): turn that off for
a trial.**

```bash
SRS-Server-Commandline.exe --enableEAM=true --eamBluePassword=… --eamRedPassword=…
DCS-SR-ExternalAudio.exe --text="Radio check" --freqs=251.0 --modulations=AM --coalition=2 --name=Robot
cargo run -p srs --example radio_check -- 127.0.0.1 "251, 127" password
```
