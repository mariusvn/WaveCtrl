//! Real plugins, built for WebAssembly by the test itself: `rustup target add wasm32-unknown-unknown` once.

use picture::{Contact, Track};
use plugin::{Event, Fault, Font, Permission, Plugin, Published, Refusal, Shape, Snapshot, Status, Widget};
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
    match published.panels.first().map(|panel| &panel.widgets[0]) {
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
    let published = wait(&plugin, "a panel", |published| !published.panels.is_empty());
    let [Widget::Slider { value, .. }, Widget::Table { columns, rows }] = &published.panels[0].widgets[..] else { panic!("{published:?}") };
    assert_eq!((*value, columns.len(), rows.len()), (10.0, 4, 3));
    assert_eq!(rows.iter().map(|(_, cells)| cells[3].as_str()).collect::<Vec<_>>(), ["3.0", "3.0", "6.0"]);
    plugin.tell(Event::Changed { id: "maximum".into(), value: "4".into() }, snapshot(3, 5556.0));
    wait(&plugin, "fewer pairs", |published| matches!(&published.panels[0].widgets[1], Widget::Table { rows, .. } if rows.len() == 2));
    plugin.turn(false);
    assert!(wait(&plugin, "it is off", |published| published.status == Status::Off).panels.is_empty());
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
        assert!(is_it(fault) && published.panels.is_empty(), "{what}: {published:?}");
        // what comes later is for nobody
        bad.see(snapshot(1, 1.0));
        bad.turn(true);
        wait(&bad, "it runs again", |published| published.status == Status::Running && said(published).starts_with("started"));
    }
    assert!(start.elapsed() < Duration::from_secs(20));
    good.see(snapshot(2, 1852.0));
    wait(&good, "the good one works", |published| !published.panels.is_empty());
}

#[test]
fn what_it_gives_is_limited() {
    let plugin = started(unruly(), None);
    click(&plugin, "panels");
    let published = wait(&plugin, "some panels", |published| published.panels.len() > 1);
    assert!(published.panels.len() <= 4 && published.panels.iter().all(|panel| panel.title.len() <= 1000));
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
    assert_eq!(plugin.published().about.unwrap().permissions.iter().map(Permission::word).collect::<Vec<_>>(), ["network:localhost"]);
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
    let published = wait(&plugin, "a screen", |published| published.panels.iter().any(|panel| panel.id == "screen"));
    let Some(Widget::Screen(screen)) = published.panels.iter().find(|panel| panel.id == "screen").map(|panel| &panel.widgets[0]) else { panic!("{published:?}") };
    let [Shape::Rectangle { top: [255, 0, 16], .. }, Shape::Text { font: Some(Font::Tahoma), is_bold: true, .. }, Shape::Button { .. }, Shape::Field { value, .. }] = &screen.shapes[..] else { panic!("{screen:?}") };
    assert_eq!((screen.width, screen.height, value.as_str()), (640.0, 480.0, "174/06"));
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
