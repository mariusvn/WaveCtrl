# Signatures
Computes what each type of aircraft sends back to a radar, from its outline. The program carries the result, `crates/wave/data/bodies.bin`, and nothing
of this folder: run it only when a shape changes. The study, with its sources and its errors, is `docs/radar/targets.md`.

    cargo run --release -- check                 reads the shapes, and says what is wrong with them
    python3 draw.py f16                          drawings/f16.png: from above, from the side, from ahead. Look at it before computing
    cargo run --release -- optics 2 [shape...]   L and S band, on 2 threads: 1 to 10 minutes a shape
    python3 full_wave.py [shape...]              VHF, where optics fail: 1 to 5 minutes a shape (numpy, scipy)
    cargo run --release -- pack                  writes bodies.bin; shapes without results are left out, and said
    cargo run --release -- cut f16 3000 0 0.05   the echo itself around one shape: azimuth, square metres
    cargo test --release; python3 full_wave.py --check      against plates, cylinders, spheres and edges, whose echo is known

Results stay in `results/`, under a key made from the shape: both calculations can be stopped at any moment, and only do what is missing.

## Shapes
`shapes/<name>.txt`, one part a line, in metres: x aft of the nose, y right, z up from the axis of the body. Made from public dimensions and from proportions read on
three-view drawings; never from the models of a game nor from the database of Tacview (GPL). An error of a tenth in a chord changes little; a part that is missing
does not.

| Line | Then |
|---|---|
| `kinds` | types of the simulator that share it, between bars; `@12.5` after one: the same shape at that length |
| `class` | `fighter`, `heavy`, `light`, `helicopter`, `drone`, `missile`: it stands for the unknown types of that class |
| `length_m` | overall, without a rotor |
| `median_m2` | the middle value all around, in L and S band, then where it comes from. Details too small to be described are added, alike in every direction, until it is reached |
| `flat_m2` | instead of a geometry: the same in every direction. For stealth aircraft, whose shape alone does not tell |
| `tube name - 2 [y1.8] x,z,w,h ...` | a body: exponent (2 round, 3 or 4 squarer), distance from the middle, then sections: x, height of the middle, half width, half height |
| `wing name - .05 x,y,z x,y,z 3 1.1` | wing, fin or pylon: thickness over chord, leading edge at the root, at the tip, chord at the root, at the tip |
| `cavity name - x,y,z dx,dy,dz area diameter share [Hz]` | intake, nozzle, cockpit, radome: centre, way it opens, share of the wave that comes back (1 for a duct, 0.3 to 0.5 behind glass or a radome), blades that pass each second |
| `rotor name - x,y,z dx,dy,dz radius blades chord thickness turns` | rotor or propeller: centre, axis, thickness over chord, turns a second |

`m` in the place of `-`: one on each side.

## How far to trust it
Simple shapes come out within 1.1 dB, spheres in VHF within 2 dB. Real aircraft: no measured pattern was found for any of them. Expect 5 dB on a mean, 10 dB in the
quarters where only small details answer.

In VHF a grid of wires rings at some frequencies, and an echo moves by 5 dB from one grid to another. So: what lies under a skin is left out, the skin loses a little, and the
middle one of three frequencies is kept. Large aircraft are solved lower than 200 MHz, down to 60 for the largest, where they are as many waves long as a fighter at 200: the frequency
is in `results/<shape>.full.csv`. Their VHF tables are then an order of magnitude more than a value.

Not converged from the nose: with wires a tenth of a wave long instead of an eighth, the F-16 falls from 15 to 10 dBsm there at 200 MHz, while its side stays within 0.2 dB and its median
within 2. So in VHF, do not compare two fighters seen from the front: their differences are mostly those of their grids.
