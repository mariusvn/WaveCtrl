# <img src="assets/wavectrl-256.png" alt="" width="40" align="top"> WaveCtrl

A native, GPU-drawn air traffic control radar for DCS World first, and any simulator later. Free and open source, in Rust.

**It shows what a real controller would see:** an aircraft is on the scope when a radar detects it, and never otherwise.

![The control window: relief, traffic, a clearance being given, the radio](docs/progress/control.png)

*The program playing a recording. DCS and SRS are not connected yet: for now it plays Tacview files (`.acmi`) as a radar would see them.*

```bash
cargo run --release -p wavectrl -- samples/senaki.acmi
```

Windows, Linux and macOS, with Rust from [rustup.rs](https://rustup.rs). On a bare Debian or Ubuntu, `sh tools/setup-linux.sh` first.

- [PLAN.md](PLAN.md): decisions, architecture, the detection model
- [JOURNAL.md](JOURNAL.md): what works, how it was checked, open questions
- [ROADMAP.md](ROADMAP.md): what is built, in which order
- [docs/FEATURES.fr.md](docs/FEATURES.fr.md): every feature, with its importance (in French)

Sibling of [rosm](https://github.com/mariusvn/ROSM) and [landleft](https://github.com/mariusvn/Landleft). MIT licence.
