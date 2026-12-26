# Plugins

Proposed on 2026-12-25, built since: how plugins work inside, and why. **To write one, read [WRITING_PLUGINS.md](WRITING_PLUGINS.md).** Answers
`FEATURES.fr.md` P3 (isolated plugins) and P4 (fields, lists, tools and drawings).

A plugin is written in Rust, compiled to WebAssembly, and dropped as one `.wasm` file in a folder. WaveCtrl runs it with
[Wasmtime](https://wasmtime.dev), on a thread of its own. It sees the controller's picture, never the truth.

## 1. Feasibility
Measured with a throwaway program and plugin, on the owner's Windows PC while it was busy with something else; Wasmtime 52.0.1, Rust 1.101.

| Question | Measured |
|---|---|
| Copy 500 contacts to the plugin | 0.18 ms |
| A useful panel (closest pairs) with 40 contacts, then 500 (125,000 pairs) | 0.02 ms, then 2.4 ms |
| An event the plugin ignores | 100 ns |
| Load a plugin of 60 KB, compiled to machine code at each start | 75 ms, away from the interface |
| Plugin that panics | stopped, its message is kept, the others go on |
| Plugin that loops for ever | stopped at the limit it was given (250 ms in the test) |
| Plugin that takes all the memory | stopped at 64 MB, in 11 ms |
| What the author types | `cargo build --release --target wasm32-unknown-unknown`, no other tool |
| Weight added to `wavectrl.exe` | about 14 MB, for 47 MB today |
| Added to a first build | about 3 min, once; 86 crates |

**Verdict: feasible, and within the targets of PLAN 2**, since nothing of it runs on the interface's thread.

| Risk | Answer |
|---|---|
| Only measured on Windows x86-64 | Wasmtime supports Linux and macOS ARM; to be run there in step 1. macOS may ask for a permission to generate machine code once the program is notarised |
| `f64::hypot` is 25 times slower than `sqrt` in WebAssembly (6 ms against 0.24 ms for 125,000 pairs) | the crate gives `distance_nm` and `bearing_deg`, and says why |
| Wasmtime needs Rust 1.98 at least, and publishes often | `rust-version` in the workspace; updated on purpose, for security fixes |
| A plugin published today must run in two years | section 3: the shape of the API is chosen for that |
| Authors want egui itself | not possible across this border. They describe a panel, WaveCtrl draws it: it looks right in every theme and size |

**Discarded.** *Native libraries*: Rust has no stable binary interface, so each plugin would be tied to one compiler and one egui; a crash closes
the radar; and the library reads the whole memory, the truth included, which breaks rule 1. *Lua and other scripts*: not Rust. *Separate programs*: that is
P2, the local API, still wanted for other languages.

## 2. What a plugin can do
| It can | It cannot |
|---|---|
| Read contacts, plans, radars, alerts, chart, time | Read the truth, Debrief's hidden aircraft included, or learn that something is hidden |
| Add docked panels | Draw with egui, or change our panels |
| Add tools to the strip on the left, and draw on the scope in map coordinates | Change the renderer, our symbols, or hide a contact |
| Add fields to labels, which the user places in the label editor | Place them itself |
| Give orders, taken back with Ctrl+Z like any other, and marked with its name | Undo or prevent the user's orders |
| Raise its own alerts, tighten the minima of the conflict alert | Change detection or tracking |
| Add words to the command line | Replace ours |
| Keep its settings | Touch files |
| Talk to the hosts of its permissions | Talk to any other |
| Send messages to other plugins | See or change what they hold |
| Draw a screen of its own, with its own colours | Draw outside its panels |

**Nothing waits for a plugin.** It receives events and publishes results; the window draws the last ones. So there is no "before this order" hook: a
plugin that disagrees raises an alert. This is what keeps 144 images a second whatever people install.

## 3. Rules of the API
Tried with a plugin built against 0.1.0 and a program offering 0.1.1:

| Change in the program | The old plugin |
|---|---|
| New function, new method, new interface | **works** |
| New field in a record | refused |
| New case in a variant | refused |
| New function asked of the plugin | refused |

Hence:
1. **It grows by functions only.** Widgets, shapes and orders are methods (`panel.table(…)`), not cases of a variant.
2. **Records and enums are few and frozen.** `contact` holds what the scope shows. Whatever comes later is a function: `fuel(subject)`.
3. **Events are an envelope** whose `kind` is a word. The crate turns it into a `#[non_exhaustive]` Rust enum; unknown kinds are skipped.
4. **Three exports, for ever**: `describe`, `start`, `handle`.
5. **Permissions are words**, and an unknown one means "this plugin needs a newer WaveCtrl".
6. **Tones, not colours**: `alert`, `caution`, `good`… Themes and colour-blind palettes stay right. Only `screens` has colours, for what must
   look like another machine.
7. **Units in every name**, `none` for what no sensor gave, as everywhere else in WaveCtrl.

**Versions.** Frozen as **1.0.0**: nothing is taken out or changed, records, enums and variants never grow. A break would be a 2.0, and the program would
keep serving 1 through an adapter. Two tests hold the promise: a plugin built with 1.0.0 is kept in `crates/plugin/tests/frozen` and must run, and the
contract is compared with the one of 1.0.0, line by line. A plugin that needs a function this program does not have is refused, and says so.

## 4. The API
Two layers: the contract, in WIT (`crates/wavectrl-plugin/wit/plugin.wit`), and the crate `wavectrl-plugin`, which is what authors see.

```rust
use wavectrl_plugin::prelude::*;

#[derive(Default)]
struct ClosestPairs { maximum_nm: f64 }

impl Plugin for ClosestPairs {
    const ABOUT: About = About::new("closest-pairs", "Closest pairs").permissions(&[]);

    fn handle(&mut self, event: Event) {
        match event {
            Event::PictureChanged => {
                let contacts = picture::contacts();
                let mut panel = Panel::new("pairs", "Closest pairs");
                panel.slider("maximum", "Within", self.maximum_nm, 1.0..=20.0);
                panel.table(&["One", "Other", "NM"], rows(&contacts, self.maximum_nm));
                panel.show();
            }
            Event::Changed { id: "maximum", value } => self.maximum_nm = value.number(),
            _ => {}
        }
    }
}
wavectrl_plugin::export!(ClosestPairs);
```

| Interface | Functions | Permission | Step |
|---|---|---|---|
| `picture` | `time-s`, `is-live`, `contacts`, `selected`, `history`, `plan`, `clearance`, `radars`, `conflicts` | | 1 |
| `chart` | `airfields`, `points`, `sectors`, `own-sector`, `bullseye`, `magnetic-variation-deg` | | 1 |
| `panels` | `panel`: `heading`, `text`, `pair`, `table`, `button`, `toggle`, `slider`, `field`, `show` | | 1 |
| `screens` | `screen`: `rectangle`, `gradient`, `line`, `font`, `text`, `button`, `field`, `show` | | 1 |
| `log`, `store`, `language`, `clock` | `write`; `get`, `set` (text, 1 MB for each plugin); `current`; `unix-s` | | 1 |
| `network` | `send`, `take-answer` | `network:host` | 1 |
| `scope` | `drawing`: `line`, `dashed-line`, `circle`, `area`, `text`, `show`; each end is a place or a contact, which takes it along | | 2 |
| `tools` | `add` (name, icon of ours, hint) | | 2 |
| `orders` | `gesture` on a subject: one method for each order, then `give`: one step of undo | `orders` | 3 |
| `labels` | `add-field`, `set` (subject, text, tone) | | 3 |
| `alerts` | `raise`, `clear`, `conflict-minima` | `alerts` | 3 |
| `commands` | `add` (word, help) | | 3 |
| `messages` | `send` (topic, text), `listen` (topic): between plugins | | 3 |

| Event | When |
|---|---|
| `picture-changed` | about once a second, and after orders; only the newest one if the plugin is late |
| `jumped`, `session-opened`, `session-closed` | time may go backwards: forget what was computed |
| `selected`, `order-given` | never `order-given` for its own orders: two plugins could still answer each other, hence a limit of 20 gestures a second |
| `clicked`, `changed` | a button or a field of its panel |
| `answered` | what it asked of the network is there |
| `tick` | each second, whatever the traffic does |
| `tool-started`, `tool-moved`, `tool-clicked`, `tool-ended` | with the place and the contact under the mouse; only the newest move if the plugin is late |
| `command` | its word was typed |
| `message` | another plugin sent one on a topic that it listens to |

**Messages.** Asked by the owner. The program carries them (`plugin/src/post.rs`): two plugins never touch. A topic begins with the id of its sender, written by
the program, so nobody speaks for another. The last of each topic is kept while its sender runs, for those that start later. A plugin that has no permission can
ask one that has it, which then answers for what it does.

Differences with the first design: a drawing has no `follow`, since a line between two aircraft must follow both; the fields of a label are known by the `id` of
the plugin and theirs, so that a saved profile keeps them while the plugin is away.

**Network.** HTTPS only, but for this computer (`network:localhost`); `*.example.org` is for the hosts under a name. A redirection is followed when it
leads to an allowed host. 20 s, 4 MB for an answer, four requests at once. The user reads "Talks to example.org, and could send it all that it
sees" before turning the plugin on.

## 5. Installing and trusting
- **Where**: `plugins/` in the user's WaveCtrl folder, one file each. A window lists them: on, off, restart, permissions, messages, time used.
- **A new file is off** until the user turns it on, and sees what it asks. `describe` is called in the sandbox, with nothing allowed.
- **Stopped** after 1 s on one event, 64 MB, or a panic: its panel says so, with a button to restart it. The radar does not notice.
- **While writing one**: `--plugin path.wasm` loads a file, turned on, and again each time it changes.
- **No compiled code is kept on disk**: loading it back would mean trusting that file, for 75 ms.
- **Checks** (`--script`, `--screenshot`) load no plugin of the user's, as for the other settings.

## 6. In the code
`crates/plugin` depends on `picture` and `wasmtime`, **never on `world`, `feed` or `radar`**; the dependency test of PLAN 3 covers it. `app` hands it
immutable snapshots and reads back what was published.

| Place | What it does |
|---|---|
| `plugin/src/sandbox.rs` | what a plugin may call, and the limits of what it gives |
| `plugin/src/runner.rs` | its thread: events, time, faults |
| `app/src/plugins.rs` | tells them what changes; gathers their alerts, words, label fields and minima; gives their orders; the list |
| `app/src/plugins/draw_panel.rs`, `on_scope.rs` | panels and screens; drawings and tools |
| `scope/src/label.rs` | `FieldKind::OfPlugin` |
| `app/src/control/alerts.rs`, `work/command_line.rs` | their alerts beside ours, their words after ours |
| `picture/src/conflict.rs` | `Minima::tightened` |

## 7. Steps
| Step | Content | Done when |
|---|---|---|
| ✓ **1** | `crates/plugin`, the crate for authors, `picture`, `chart`, `panels`, `store`, `--plugin`, list of plugins, example *closest pairs* | the example shows its panel on the sample; tests stop a panic, a loop and a memory hog while another plugin goes on; no contact is given that the picture does not have; run on Linux too |
| ✓ **2** | `scope`, `tools`, example *intercept line* | a tool of a plugin measures between two flights with the mouse |
| ✓ **3** | `orders`, `labels`, `alerts`, `commands`, permissions, example *altitude watch* | the example warns of a level bust; its orders are undone with Ctrl+Z |
| **4** | ✓ Template, ✓ guide for authors, ✓ contract frozen as 1.0; crate ready, not published yet | someone else writes a plugin with the guide alone |

Left: publish the crate; run on Linux and macOS; a plugin written by somebody else with the guide alone.

## 8. Decisions
- **Network**: allowed by the owner, with a permission for each host.
- **Orders**: a plugin may give them, with a permission. The status bar says which plugin did.
- **Conflict minima**: a plugin only tightens them, out of finals and patterns. When it stops, they go back.
- **Multiplayer**: whether a server may refuse plugins is decided with the server.
- **Crate**: `wavectrl-plugin`, MIT. Its name was free on crates.io on 2026-12-26. `cargo publish` in `crates/wavectrl-plugin` needs the account of the
  owner, and cannot be undone.
