# WaveCtrl

Air traffic control radar in Rust (egui/wgpu), for DCS World first. Sibling of [landleft](https://github.com/mariusvn/Landleft) and
[rosm](https://github.com/mariusvn/ROSM): when a convention is missing here, do as landleft does.

- `PLAN.md`: decisions, architecture, detection model. `ROADMAP.md`: blocks, order, "done when". `JOURNAL.md`: what was done, choices, questions.
- `docs/mockups/*.png`: the look, at the exact window size (HTML sources in `source/`). `docs/FEATURES.fr.md`: features, scores (ids like `C12`).
- `docs/TOGETHER.md`: several controllers on one map. To try it alone: `wavectrl samples/nellis.acmi --at 300 --serve`, then `--join CODE --name me --position BJ,CR` and
  `cargo run -p together --example robot`.
- `samples/`: invented recordings, their terrain, and line-of-sight reference values (`samples/README.md`).

**Watchwords: performance, fluidity, beauty, professional.** When two solutions compete, they decide.

## Rule 1: what a real controller would see
If a radar of the controller's side detects an aircraft, it is shown. If none does, it is not shown, and the client is not even given its position.
An echo stays an echo: no type, name, side, count or altitude unless a sensor or a controller gave it. Anything that reveals more is a bug.
The compiler enforces it: the crate that draws never depends on the crate that knows the truth (PLAN, 3).

## Language
Code, comments, commits, docs and interface in English. Every visible string is a literal in `i18n::tr!("…")` (named placeholders, never
`format!` around it), with its French in `crates/app/src/french/<area>.rs`; a test calls `i18n::check::assert_translated`.

## Code
Names say what a value is (`visible_bbox`, not `vb`), with its unit when it has one (`altitude_m`, `range_nm`). Comments say why, never what.
New logic comes with its test. No warnings. No new dependency for a few lines; nothing under the GPL (do not copy from TRACS, which is).

## Casing
Theme, icons, dialogs, docked panels, shortcuts, palette, translations and window checks come from [Casing](https://github.com/mariusvn/Casing)
(`ui`, `i18n`, `osm`; not `api`), pinned to `6f4d55477a0a71ba47db852034e80468d25d2911`, egui 0.34. Do not push to Casing: what is missing there
is written here and noted in `JOURNAL.md`. Never turn on `osm`'s `josm-rules` (GPL).

## Checking the window
`wavectrl samples/senaki.acmi --at 300 --size 1600x960 --script "…" --screenshot out.png` draws, saves a picture and quits (Casing's
`ui::automation`; landleft's `main.rs` and `app.rs` are the example). Look at the picture, and compare it with the mock-up of the same size.
Without a screen: `xvfb-run`, with Mesa's software Vulkan (`mesa-vulkan-drivers`).

## Branches
`main` only receives what the owner has validated. **An agent in a cloud environment never commits, pushes or merges to `main`**: it works on the
branch it was given, in small commits that each build and pass `cargo test --workspace`, and pushes often.
