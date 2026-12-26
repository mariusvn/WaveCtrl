# Writing a plugin

A plugin is one `.wasm` file, written in Rust. It adds panels, tools, drawings, alerts, fields to the labels or words to the command line. You need
Rust, WaveCtrl, and nothing else.

## The first one
```bash
rustup target add wasm32-unknown-unknown
```

Copy the folder [`plugins/template`](../plugins/template) anywhere, then, inside it:

```bash
cargo build --release --target wasm32-unknown-unknown
wavectrl recording.acmi --plugin target/wasm32-unknown-unknown/release/my_plugin.wasm
```

A panel **Fast aircraft** is on the right. Leave WaveCtrl open, change something in `src/lib.rs`, build again: the panel changes. `--plugin` turns a
plugin on whatever it asks, and reads it again each time the file changes. No recording at hand? **File > Practise Without DCS**.

To share it, give the `.wasm` file. **Tools > Plugins… > Add a Plugin…** takes it, and **Turn On** starts it. Rust writes in it the paths of your
folders, your user name included; `RUSTFLAGS="--remap-path-prefix=/home/me=home"`, with your own folder, takes them out.

## How it lives
```rust
use wavectrl_plugin::prelude::*;

#[derive(Default)]
struct Hello;

impl Plugin for Hello {
    const ABOUT: About = About::new("hello", "Hello").summary("How many aircraft there are.");

    fn handle(&mut self, event: Event) {
        if let Event::PictureChanged = event {
            let mut panel = Panel::new("hello", "Hello");
            panel.pair("Aircraft", &picture::contacts().len().to_string(), Tone::Normal);
            panel.show();
        }
    }
}
wavectrl_plugin::export!(Hello);
```

WaveCtrl makes one `Hello` with `Default` when the user turns it on, calls `start` once if you wrote it, then `handle` for each event. What you keep in
`self` stays until it is turned off. What you show stays until you show something else under the same `id`.

The first word of `About::new` names your plugin for ever, in small letters, digits and hyphens: settings and labels are kept under it.

| Event | When |
|---|---|
| `PictureChanged` | about once a second while time goes on, and after orders. Most plugins only need this one |
| `Tick` | once a second, even in pause: a clock |
| `Jumped` | time went back, or far ahead: forget what you computed from the past |
| `SessionOpened`, `SessionClosed` | a recording or a mission |
| `Selected(subject)` | the user selected a flight, or none |
| `Clicked { id }`, `Changed { id, value }` | your buttons; your sliders, fields and toggles |
| `ToolStarted`, `ToolMoved`, `ToolClicked`, `ToolEnded` | the mouse, with your tool in hand |
| `OrderGiven { about, order, value }` | the user or another plugin gave an order |
| `Command { word, about, rest }` | your word was typed in the command line |
| `Message { from, topic, text }` | another plugin says something that you listen to |
| `Answered { id }` | the answer to a request of yours is there |

End your `match` with `_ => {}`: newer versions have more events.

## What you see
What the controller sees, and nothing else. An aircraft that no radar holds is not in the list, and you are not told that something is missing.

| | |
|---|---|
| `picture::contacts()` | the aircraft on the scope: `subject`, `name`, `position`, `state`, `identity`, and `altitude_ft`, `speed_kt`, `course_deg`, `climb_fpm`, `code`, which are `None` when no sensor gave them |
| `picture::selected()`, `history(subject)` | the selected flight; its former places, one every 12 seconds |
| `picture::plan(subject)`, `clearance(subject)` | its flight plan; what the controller told it |
| `picture::radars()`, `conflicts()` | the radars of the side; what the conflict alert found |
| `picture::time_s()`, `is_live()` | since the start of the mission; whether it is being flown now |
| `chart::airfields()`, `points()`, `sectors()`, `bullseye()`… | the map |
| `clock::unix_s()`, `language::current()` | the clock of the computer; `"en"` or `"fr"` |

A `Subject` names an aircraft: by its callsign when it has a flight plan, by its track number otherwise. Keep it to find the same one later; it works as
the key of a `HashMap`. When `coasting_s` is not `None`, no radar holds it any more and its place is a guess.

Places are in metres on the flat map. `distance_nm(a, b)`, `bearing_deg(a, b)` and `ahead(from, course_deg, nm)` do the usual work. Courses are from
true north: take `chart::magnetic_variation_deg()` away to get what a pilot reads.

## What you show
**A panel** follows the theme and the size that the user chose. Fill it, then `show` it; at most four panels are docked for all plugins together.

```rust
let mut panel = Panel::new("list", "My list");
panel.heading("Fuel");
panel.text("Two aircraft are low", Tone::Caution);
panel.pair("Bullseye", "104/33", Tone::Normal);
panel.table(&["Flight", "Fuel"], [Row::new(["HAWG41", "2.1"]).about(subject)]);   // a click on the row selects it
panel.slider("minimum", "Below", 2.5, 0.0..=10.0);
panel.toggle("sound", "Say it", true);
panel.field("note", "Note", "");
panel.button("clear", "Clear");
panel.show();
```

Say what matters with a `Tone`, never a colour: `Alert` is for what needs action now.

**A drawing** lies on the scope, under the traffic. Give a `Place` to stay on the map, a `Subject` to follow an aircraft. It is not drawn while the
aircraft is lost.

```rust
let mut drawing = Drawing::new("line");
drawing.dashed_line(fighter, target_place, Tone::Accent);
drawing.circle(tanker, 10.0, Tone::Weak);          // NM
drawing.text(target_place, "2:31", Tone::Accent);
drawing.show();
```

**A tool** goes in the strip on the left. `tools::add("measure", "My tool", "route", "Click two flights")` in `start`; while it is in hand, `ToolClicked`
gives the place `at` and the aircraft `on` under the mouse. [`intercept-line`](../plugins/intercept-line/src/lib.rs) is a whole one.

**A field of the labels**: `labels::add_field("fuel", "Fuel")` in `start`, then `labels::set("fuel", &subject, "2.1", Tone::Caution)`. The user places it
where they want in the view Labels; until then nobody sees it. An empty text takes it out.

**A word of the command line**: `commands::add("FUEL", "FUEL 2.1: warns below 2.1")`. The user types `FUEL 2.1`, or `HAWG41 FUEL 2.1`. 3 to 12 letters; the
words of WaveCtrl and the names of flights come first.

**A screen of your own**, down to its colours, for what must look like another machine: `Screen`, as in
[`tower-conditions`](../plugins/tower-conditions/src/lib.rs). For everything else a panel is better.

## What you must ask for
The user reads it in yellow before turning your plugin on. Ask in `About`: `.permissions(&["orders", "alerts", "network:example.org"])`. Without it,
the function answers with an error.

**`alerts`**: `alerts::raise("fuel-HAWG41", "Low fuel", "2.1 left", &[subject])` shows a red box that waits for **Acknowledge**. Raised again under the same id, it
is the same alert; `alerts::clear` ends it. `alerts::conflict_minima(8.0, 2000.0)` makes the conflict alert ring earlier, never later.

**`orders`**: what the user would do by hand. One gesture is taken back with one Ctrl+Z.

```rust
if let Err(refusal) = Gesture::new(subject).level(160).heading(Some(90)).give() {
    log::write(&refusal);
}
```

Give them when the user asked, with a button or a word: an order that comes by itself surprises. 20 gestures a second at most.

**`network:example.org`**: HTTPS to that host. `*.example.org` is for those under it, `localhost` for this computer. Nothing waits: ask, then take the answer
when it comes.

```rust
network::get("weather", "https://example.org/nellis.json")?;
// later, in handle
Event::Answered { id } => match network::take_answer(&id) {
    Some(Ok(answer)) if answer.status == 200 => self.read(&answer.body),
    _ => {}
},
```

## Talking to other plugins
A plugin says something to whoever listens, without knowing them:

```rust
messages::send("altimeter", "29.97")?;
```

Another one, of anybody, listens to it by the id of the first and its topic:

```rust
fn start(&mut self) {
    messages::listen("tower-conditions/altimeter");
}

// in handle
Event::Message { topic, text, .. } if topic == "altimeter" => self.altimeter = text,
```

`*/altimeter` is that of any plugin. The last message of each topic waits for those that come later, as long as its sender runs: say it when it changes, no
need to say it again. A plugin never hears itself. The text is yours to choose, 64 KB at most; 100 messages a second.

To ask something of another plugin, send it on a topic that it listens to: `messages::send("set-altimeter", "29.92")`, and the other one listens to
`*/set-altimeter`. What you do because another plugin asked is done with your permissions and in your name: only do what you would let anybody do.

`tower-conditions` says each of its values when it changes: `altimeter`, `atis`, `ceiling`, `visibility`, `birds`, `departures`, and for each runway, by its
lower end, `direction-03L`, `speed-03L`, `gusts-03L`.

## What you keep
`store::set("minimum", "300")` and `store::get("minimum")`: text, 1 MB in all, found again at the next start. There are no files.

## When something goes wrong
`log::write("…")` writes in the list of plugins, **Tools > Plugins…**. If your plugin panics, its last words are there too.

| It is stopped when | |
|---|---|
| it panics | the radar and the other plugins go on |
| it works more than a second on one event | most answer in less than a millisecond: the list says how long |
| it takes more than 64 MB | |

`f64::hypot` is slow in WebAssembly: use `distance_nm`. Threads, files and `std::time` do not work there: use `clock` and `Event::Tick`.

Your own logic can be tested as any Rust code with `cargo test`, as long as the test calls nothing of WaveCtrl: compute in a function that takes values,
as `meet` in `intercept-line`.

## Versions
What you build with version 1 runs in every WaveCtrl that offers version 1, today's and later ones: nothing is taken out, only functions are added. If you use a
function that somebody's WaveCtrl does not have yet, it says that the plugin needs a newer one.

## To read
| | |
|---|---|
| [`template`](../plugins/template/src/lib.rs) | a panel with a slider and a table |
| [`closest-pairs`](../plugins/closest-pairs/src/lib.rs) | the same in two languages |
| [`intercept-line`](../plugins/intercept-line/src/lib.rs) | a tool and a drawing |
| [`altitude-watch`](../plugins/altitude-watch/src/lib.rs) | an alert, a label field, a command word, an order |
| [`tower-conditions`](../plugins/tower-conditions/src/lib.rs) | a screen drawn from nothing, with dialogs |

How it works inside, and why: [PLUGINS.md](PLUGINS.md).
