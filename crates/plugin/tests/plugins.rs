//! Real plugins, built for WebAssembly by the test itself: `rustup target add wasm32-unknown-unknown` once.

use picture::{Contact, Order, Subject, Track};
use plugin::{Event, Fault, Font, Mark, Permission, Plugin, Pointer, Post, Published, Refusal, Shape, Shown, Snapshot, Spot, Status, Tone, Widget};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// The `.wasm` file of the plugin in this folder of the repository.
fn built(folder: &str, name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let target = root.join("target/plugins");
    // the variables of the build that runs this test are not for that one
    let mut cargo = Command::new(env!("CARGO"));
    std::env::vars().map(|(name, _)| name).filter(|name| name.starts_with("CARGO_") && name != "CARGO_HOME" || name.starts_with("RUSTFLAGS")).for_each(|name| {
        cargo.env_remove(name);
    });
    let output = cargo.current_dir(root.join(folder)).args(["build", "--release", "--target", "wasm32-unknown-unknown", "--target-dir"]).arg(&target).output().unwrap();
    assert!(output.status.success(), "rustup target add wasm32-unknown-unknown?\n{}", String::from_utf8_lossy(&output.stderr));
    target.join("wasm32-unknown-unknown/release").join(name)
}

fn unruly() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| built("crates/plugin/tests/unruly", "unruly.wasm"))
}

/// Asks for no permission, and tries.
fn intruder() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| built("crates/plugin/tests/intruder", "intruder.wasm"))
}

fn closest_pairs() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| built("plugins/closest-pairs", "closest_pairs.wasm"))
}

/// What it published, once `is_it` says yes.
fn wait(plugin: &Plugin, what: &str, is_it: impl Fn(&Published) -> bool) -> Published {
    let start = Instant::now();
    loop {
        let published = plugin.published();
        if is_it(&published) {
            return published;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "{what}: {published:?}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn started(path: &Path, store: Option<PathBuf>) -> Plugin {
    let plugin = Plugin::open(path, store, || {});
    wait(&plugin, "it is read", |published| published.status == Status::Off);
    plugin.turn(true);
    wait(&plugin, "it runs", |published| published.status == Status::Running);
    plugin
}

fn said(published: &Published) -> &str {
    match published.shown.panels.first().map(|panel| &panel.widgets[0]) {
        Some(Widget::Text(text, _)) => text,
        _ => "",
    }
}

fn click(plugin: &Plugin, id: &str) {
    plugin.tell(Event::Clicked(id.into()), Arc::default());
}

/// Aircraft in line to the east, this many metres apart.
fn snapshot(count: u32, apart_m: f64) -> Arc<Snapshot> {
    let contact = |index: u32| Contact { track: Track { number: 4001 + index, position: [f64::from(index) * apart_m, 0.0], ..Track::default() }, ..Contact::default() };
    Arc::new(Snapshot { contacts: (0..count).map(contact).collect(), language: "en".into(), ..Snapshot::default() })
}

#[test]
fn the_example_shows_the_closest_pairs_first() {
    let plugin = started(closest_pairs(), None);
    let about = plugin.published().about.unwrap();
    assert_eq!((about.name.as_str(), about.permissions.len()), ("Closest pairs", 0));
    plugin.see(snapshot(3, 5556.0));
    let published = wait(&plugin, "a panel", |published| !published.shown.panels.is_empty());
    let [Widget::Slider { value, .. }, Widget::Table { columns, rows }] = &published.shown.panels[0].widgets[..] else { panic!("{published:?}") };
    assert_eq!((*value, columns.len(), rows.len()), (10.0, 4, 3));
    assert_eq!(rows.iter().map(|(_, cells)| cells[3].as_str()).collect::<Vec<_>>(), ["3.0", "3.0", "6.0"]);
    plugin.tell(Event::Changed { id: "maximum".into(), value: "4".into() }, snapshot(3, 5556.0));
    wait(&plugin, "fewer pairs", |published| matches!(&published.shown.panels[0].widgets[1], Widget::Table { rows, .. } if rows.len() == 2));
    plugin.turn(false);
    assert!(wait(&plugin, "it is off", |published| published.status == Status::Off).shown.panels.is_empty());
}

#[test]
fn it_sees_the_contacts_of_the_picture_and_no_other() {
    let plugin = started(unruly(), None);
    plugin.see(snapshot(3, 1000.0));
    wait(&plugin, "three contacts", |published| said(published) == "P4001 P4002 P4003");
}

#[test]
fn a_plugin_that_fails_is_stopped_and_the_others_go_on() {
    let good = started(closest_pairs(), None);
    // built before the clock starts: compiling it can take longer than what is measured
    unruly();
    let start = Instant::now();
    for (what, is_it) in [
        ("panic", (|fault| matches!(fault, Fault::Failed(words) if words.contains("asked to"))) as fn(&Fault) -> bool),
        ("loop", |fault| *fault == Fault::TooSlow),
        ("memory", |fault| *fault == Fault::TooMuchMemory),
        ("drafts", |fault| matches!(fault, Fault::Failed(_))),
    ] {
        let bad = started(unruly(), None);
        click(&bad, what);
        let published = wait(&bad, what, |published| matches!(published.status, Status::Stopped(_)));
        let Status::Stopped(fault) = &published.status else { unreachable!() };
        assert!(is_it(fault) && published.shown.panels.is_empty(), "{what}: {published:?}");
        // what comes later is for nobody
        bad.see(snapshot(1, 1.0));
        bad.turn(true);
        wait(&bad, "it runs again", |published| published.status == Status::Running && said(published).starts_with("started"));
    }
    assert!(start.elapsed() < Duration::from_secs(20));
    good.see(snapshot(2, 1852.0));
    wait(&good, "the good one works", |published| !published.shown.panels.is_empty());
}

#[test]
fn what_it_gives_is_limited() {
    let plugin = started(unruly(), None);
    click(&plugin, "panels");
    let published = wait(&plugin, "some panels", |published| published.shown.panels.len() > 1);
    assert!(published.shown.panels.len() <= 4 && published.shown.panels.iter().all(|panel| panel.title.len() <= 1000));
}

#[test]
fn it_keeps_its_settings_and_not_too_much() {
    let store = std::env::temp_dir().join(format!("wavectrl-plugin-{}/unruly.json", std::process::id()));
    let plugin = started(unruly(), Some(store.clone()));
    wait(&plugin, "nothing is kept", |published| said(published) == "started, nothing kept");
    click(&plugin, "keep");
    wait(&plugin, "a refusal", |published| said(published).contains("1 MB"));
    drop(plugin);
    let plugin = started(unruly(), Some(store.clone()));
    wait(&plugin, "a word is kept", |published| said(published) == "started, a word kept");
    std::fs::remove_dir_all(store.parent().unwrap()).unwrap();
}

#[test]
fn it_reaches_the_host_it_named_and_no_other() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for connection in listener.incoming() {
            let mut connection = connection.unwrap();
            let (mut received, mut length) = ([0; 4096], 0);
            // the body of a POST may come after its headers
            while !received[..length].ends_with(b"{}") && !(received.starts_with(b"GET") && received[..length].ends_with(b"\r\n\r\n")) {
                length += connection.read(&mut received[length..]).unwrap();
            }
            let is_post = received[..length].starts_with(b"POST /hook");
            write!(connection, "HTTP/1.1 {}\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello", if is_post { "201 Created" } else if received[..length].starts_with(b"POST /moved") { "302 Found\r\nLocation: /hook" } else if received[..length].starts_with(b"GET /hook") { "200 OK" } else { "302 Found\r\nLocation: https://example.org/" }).unwrap();
        }
    });
    let plugin = started(unruly(), None);
    assert_eq!(plugin.published().about.unwrap().permissions.iter().map(Permission::word).collect::<Vec<_>>(), ["network:localhost", "alerts", "orders"]);
    click(&plugin, "abroad");
    wait(&plugin, "a refusal", |published| said(published).contains("network:example.org is missing"));
    click(&plugin, &format!("http://localhost:{port}/hook"));
    wait(&plugin, "an answer", |published| said(published) == "201 hello");
    click(&plugin, &format!("http://localhost:{port}/moved"));
    wait(&plugin, "a redirection on the same host", |published| said(published) == "200 hello");
    click(&plugin, &format!("http://localhost:{port}/away"));
    wait(&plugin, "no redirection elsewhere", |published| said(published).contains("sent on to https://example.org/: the permission network:example.org is missing"));
}

#[test]
fn it_draws_a_screen_of_its_own() {
    let plugin = started(unruly(), None);
    click(&plugin, "screen");
    let published = wait(&plugin, "a screen", |published| published.shown.panels.iter().any(|panel| panel.id == "screen"));
    let Some(Widget::Screen(screen)) = published.shown.panels.iter().find(|panel| panel.id == "screen").map(|panel| &panel.widgets[0]) else { panic!("{published:?}") };
    let [Shape::Rectangle { top: [255, 0, 16], .. }, Shape::Text { font: Some(Font::Tahoma), is_bold: true, .. }, Shape::Button { .. }, Shape::Field { value, .. }] = &screen.shapes[..] else { panic!("{screen:?}") };
    assert_eq!((screen.width, screen.height, value.as_str()), (640.0, 480.0, "174/06"));
}

#[test]
fn it_draws_on_the_scope_and_hears_the_mouse() {
    let plugin = started(unruly(), None);
    click(&plugin, "draw");
    let shown = wait(&plugin, "a drawing", |published| !published.shown.drawings.is_empty()).shown;
    // the circle has no radius: it is left out, and nothing is at infinity
    let [Mark::Line { ends: [Spot::Place([0.0, 0.0]), Spot::Contact(Subject::Track(4001))], is_dashed: false, tone: Tone::Alert }, Mark::Area { limits, .. }] = &shown.drawings[0].marks[..] else { panic!("{shown:?}") };
    assert_eq!((limits.len(), shown.tools.len()), (3, 4));
    let pointer = |east_m| Pointer { place: [east_m, 0.0], contact: Some(Subject::Track(7)) };
    plugin.tell(Event::ToolStarted("tool-1".into()), Arc::default());
    wait(&plugin, "a tool", |published| said(published) == "tool-1 in hand");
    // it may skip some, never the last one
    (0..500).for_each(|step| plugin.point("tool-1".into(), pointer(f64::from(step)), Arc::default()));
    wait(&plugin, "the last move", |published| said(published) == "moved to 499");
    plugin.tell(Event::ToolClicked { id: "tool-1".into(), pointer: pointer(0.0), is_secondary: true }, Arc::default());
    wait(&plugin, "a click", |published| said(published) == "tool-1 on Some(Subject::Track(7)), secondary true");
}

#[test]
fn it_gives_orders_and_alerts_within_its_limits() {
    let plugin = started(unruly(), None);
    plugin.tell(Event::Clicked("work".into()), snapshot(2, 1000.0));
    let published = wait(&plugin, "its work", |published| said(published).contains("no radar"));
    assert_eq!(said(&published), "it holds no order, no level 0, no point NOWHERE, no radar sees this flight 19");
    let gestures = plugin.take_gestures();
    assert_eq!((gestures.len(), &gestures[0].orders[..]), (20, &[Order::Level(160), Order::Heading(None)][..]));
    assert!(plugin.take_gestures().is_empty());
    let shown = &published.shown;
    let (text, tone) = &shown.label_fields[0].texts[&Subject::Track(4001)];
    assert_eq!((text.chars().count(), text.starts_with("a b"), *tone), (24, true, Tone::Alert));
    assert_eq!((shown.alerts[0].title.as_str(), shown.conflict_minima, shown.commands.len(), shown.commands[0].word.as_str()), ("Title", Some([8.0, 0.0]), 1, "WATCH"));
    plugin.tell(Event::OrderGiven { about: Subject::Track(1), order: Order::Level(90) }, Arc::default());
    wait(&plugin, "an order", |published| said(published) == "level 90 to Subject::Track(1)");
    plugin.tell(Event::Command { word: "WATCH".into(), about: None, rest: "300 ft".into() }, Arc::default());
    wait(&plugin, "a word", |published| said(published) == "WATCH \"300 ft\" None");
    // all it wanted goes with it
    plugin.turn(false);
    assert_eq!(wait(&plugin, "it is off", |published| published.status == Status::Off).shown, Shown::default());
}

#[test]
fn it_does_nothing_that_it_did_not_ask_for() {
    let plugin = started(intruder(), None);
    let said = wait(&plugin, "refusals", |published| !published.log.is_empty()).log;
    assert_eq!(said, ["the permission orders is missing", "the permission alerts is missing", "the permission alerts is missing"]);
    assert!(plugin.take_gestures().is_empty() && plugin.published().shown == Shown { topics: vec!["*/news".into()], ..Shown::default() });
}

#[test]
fn plugins_talk_to_each_other() {
    let (sender, early, late) = (started(unruly(), None), started(intruder(), None), started(intruder(), None));
    let mut post = Post::default();
    let mut carry_until = |plugin: &Plugin, what: &str, is_it: &dyn Fn(&Published) -> bool| {
        let start = Instant::now();
        while !plugin.read(is_it) {
            assert!(start.elapsed() < Duration::from_secs(30), "{what}: {:?}", plugin.published());
            post.carry(&[&sender, &early, &late]);
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let heard = |published: &Published| published.log.iter().filter(|line| line.contains("says")).cloned().collect::<Vec<_>>();
    let is_listening = |published: &Published| !published.shown.topics.is_empty();
    carry_until(&early, "it listens", &is_listening);
    late.turn(false);
    carry_until(&late, "it is off", &|published| published.status == Status::Off);
    click(&sender, "listen");
    click(&sender, "tell");
    carry_until(&early, "both, in their order", &|published| heard(published) == ["unruly says old of news", "unruly says new of news"]);
    // whoever comes later hears the last one, and the sender never hears itself
    late.turn(true);
    carry_until(&late, "the last one", &|published| heard(published) == ["unruly says new of news"]);
    assert_eq!(said(&sender.published()), "listens");
    // gone with its sender
    sender.turn(false);
    carry_until(&sender, "it is off", &|published| published.status == Status::Off);
    late.turn(false);
    carry_until(&late, "it is off", &|published| published.status == Status::Off);
    late.turn(true);
    carry_until(&late, "it listens again", &is_listening);
    (0..10).for_each(|_| post.carry(&[&sender, &early, &late]));
    std::thread::sleep(Duration::from_millis(50));
    assert!(heard(&late.published()).is_empty());
}

/// `frozen/1.0.0.wasm` is the unruly plugin as it was built with version 1.0.0: never build it again. A later version adds its own beside it.
#[test]
fn a_plugin_built_with_a_former_version_still_runs() {
    let plugin = started(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/frozen/1.0.0.wasm"), None);
    plugin.see(snapshot(2, 1000.0));
    wait(&plugin, "two contacts", |published| said(published) == "P4001 P4002");
    for id in ["draw", "screen", "work"] {
        plugin.tell(Event::Clicked(id.into()), snapshot(2, 1000.0));
    }
    let shown = wait(&plugin, "its work", |published| !published.shown.alerts.is_empty()).shown;
    assert_eq!((shown.drawings.len(), shown.panels.len(), shown.commands.len(), plugin.take_gestures().len()), (1, 2, 1, 20));
}

/// Plugins do not use every function: this compares the words themselves.
#[test]
fn the_contract_only_grows() {
    let lines = |file: &str| -> Vec<String> {
        let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap();
        text.lines().map(str::trim).filter(|line| !(line.is_empty() || line.starts_with("///") || line.starts_with("package"))).map(str::to_string).collect()
    };
    let now = lines("../wavectrl-plugin/wit/plugin.wit");
    let mut now = now.iter();
    for promised in lines("tests/frozen/1.0.0.wit") {
        assert!(now.any(|line| *line == promised), "taken out or changed: {promised}");
    }
}

#[test]
fn what_is_no_plugin_is_refused() {
    let file = std::env::temp_dir().join(format!("wavectrl-no-plugin-{}.wasm", std::process::id()));
    for bytes in [&b""[..], b"hello", b"\0asm\x01\0\0\0", b"\0asm\x0d\0\x01\0"] {
        std::fs::write(&file, bytes).unwrap();
        let plugin = Plugin::open(&file, None, || {});
        plugin.turn(true);
        let published = wait(&plugin, "a refusal", |published| matches!(published.status, Status::Refused(_)));
        assert!(published.about.is_none());
    }
    std::fs::remove_file(&file).unwrap();
    let plugin = Plugin::open(&file, None, || {});
    wait(&plugin, "no file", |published| matches!(published.status, Status::Refused(Refusal::Unreadable(_))));
}
