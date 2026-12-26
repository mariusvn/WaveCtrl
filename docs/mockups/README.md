# Mock-ups
The window at its exact size (1600 × 960; dialogs 1600 × 800, together 1600 × 1160, welcome 720 × 440). They settle the look, PLAN.md the behaviour.
`source/` holds the HTML, with every colour, size and text. Figures such as frame times are examples.
Since the owner asked for a more sober scope, the program differs from them on purpose: see "A more sober scope" in `JOURNAL.md`.
`together.png` and `ranges.png` are for several controllers on one map (`docs/TOGETHER.md`): the pieces, then Blackjack's window over the NTTR.
They were drawn before the owner said that a closed position is answered by nobody: the lines about covered positions are not to be followed.

`inspector.png` is a page to come, opened from the Radar menu and absent from the views: how one radar works, for one beam and one aircraft. Its wave, its
echoes and its signal were worked out roughly from `samples/senaki.*`; the turns, the errors and the chance to be seen are examples. In a live mission it
may only show what the radar itself knows: neither the type and altitude of an echo, nor the strength of one aircraft (rule 1).

Views that change with the radar engine (`docs/RADAR_ENGINE.md`), over the mock-ups above; their figures are rough too:
- `coverage-chance.png`: beside the edges, the chance to be seen each turn by the chosen radar, for a chosen echo; the bright line is one turn in two. The line of sight becomes
  a cut of the same chance.
- `debrief-echo.png`: what the echo lacked, in decibels, for each radar, turn after turn, and the way to the inspector.
- `raw-video.png`: the raw video of one radar under the traffic, off by default.
