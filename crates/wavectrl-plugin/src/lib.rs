//! Write a plugin for WaveCtrl. A plugin sees what the controller sees, shows panels, and hears what the user does with them. It runs apart
//! from the radar: if it fails, the radar goes on.
//!
//! ```ignore
//! use wavectrl_plugin::prelude::*;
//!
//! #[derive(Default)]
//! struct Hello;
//!
//! impl Plugin for Hello {
//!     const ABOUT: About = About::new("hello", "Hello");
//!
//!     fn handle(&mut self, event: Event) {
//!         if let Event::PictureChanged = event {
//!             let mut panel = Panel::new("hello", "Hello");
//!             panel.pair("Aircraft", &picture::contacts().len().to_string(), Tone::Normal);
//!             panel.show();
//!         }
//!     }
//! }
//! wavectrl_plugin::export!(Hello);
//! ```
//!
//! With `crate-type = ["cdylib"]`, `cargo build --release --target wasm32-unknown-unknown` makes the `.wasm` file to give to WaveCtrl.

#[doc(hidden)]
pub mod bindings {
    #![allow(missing_docs)]
    wit_bindgen::generate!({ world: "plugin", path: "wit", pub_export_macro: true, additional_derives: [PartialEq] });
}

pub use bindings::wavectrl::plugin::types::{Contact, ControlState, Identity, Place, Subject, Tone};
pub use bindings::wavectrl::plugin::screens::Side;
pub use bindings::wavectrl::plugin::{chart, clock, picture};

pub mod prelude {
    pub use crate::{About, Contact, ControlState, Event, Identity, Panel, Place, Plugin, Row, Screen, Side, Subject, Tone, Value, bearing_deg, chart, clock, distance_nm, language, log, network, picture, store};
}

/// What the list of plugins says of it.
#[derive(Clone, Copy, Debug)]
pub struct About {
    pub id: &'static str,
    pub name: &'static str,
    pub version: &'static str,
    pub author: &'static str,
    pub summary: &'static str,
    /// Words that the user reads before turning it on: `network:example.org`.
    pub permissions: &'static [&'static str],
}

impl About {
    /// `id`: small letters, digits and hyphens.
    pub const fn new(id: &'static str, name: &'static str) -> About {
        About { id, name, version: "0.1.0", author: "", summary: "", permissions: &[] }
    }
    /// Usually `env!("CARGO_PKG_VERSION")`.
    pub const fn version(self, version: &'static str) -> About {
        About { version, ..self }
    }
    pub const fn author(self, author: &'static str) -> About {
        About { author, ..self }
    }
    pub const fn summary(self, summary: &'static str) -> About {
        About { summary, ..self }
    }
    pub const fn permissions(self, permissions: &'static [&'static str]) -> About {
        About { permissions, ..self }
    }
}

pub trait Plugin: Default + 'static {
    const ABOUT: About;

    /// Once, when it is turned on.
    fn start(&mut self) {}

    /// It has one second for each event: later, WaveCtrl stops it.
    fn handle(&mut self, event: Event);
}

/// More may come: `_ => {}` ignores them.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Event {
    /// About once a second while time goes on.
    PictureChanged,
    /// Time went back, or far ahead: what was computed until then may be wrong.
    Jumped,
    SessionOpened,
    SessionClosed,
    /// None: nothing is selected any more.
    Selected(Option<Subject>),
    /// A button of one of its panels.
    Clicked { id: String },
    /// A toggle, a slider or a field of one of its panels.
    Changed { id: String, value: Value },
    /// `network::take_answer` gives what came for this request.
    Answered { id: String },
    /// Once a second, whatever the traffic does: for a clock, or a page to read again.
    Tick,
}

/// Of a toggle, a slider or a field.
#[derive(Clone, Debug, PartialEq)]
pub struct Value(pub String);

impl Value {
    pub fn is_on(&self) -> bool {
        self.0 == "true"
    }
    /// Zero when it is no number.
    pub fn number(&self) -> f64 {
        self.0.parse().unwrap_or(0.0)
    }
    pub fn text(&self) -> &str {
        &self.0
    }
}

impl Event {
    /// None for a kind that this version of the crate does not know.
    #[doc(hidden)]
    pub fn read(event: bindings::wavectrl::plugin::types::Event) -> Option<Event> {
        Some(match event.kind.as_str() {
            "picture-changed" => Event::PictureChanged,
            "jumped" => Event::Jumped,
            "session-opened" => Event::SessionOpened,
            "session-closed" => Event::SessionClosed,
            "selected" => Event::Selected(event.subject),
            "clicked" => Event::Clicked { id: event.id },
            "changed" => Event::Changed { id: event.id, value: Value(event.value) },
            "answered" => Event::Answered { id: event.id },
            "tick" => Event::Tick,
            _ => return None,
        })
    }
}

/// A docked panel. It is made again each time it changes: `show` puts it in place of the former one with the same id.
pub struct Panel(bindings::wavectrl::plugin::panels::Panel);

impl Panel {
    pub fn new(id: &str, title: &str) -> Panel {
        Panel(bindings::wavectrl::plugin::panels::Panel::new(id, title))
    }
    pub fn heading(&mut self, text: &str) {
        self.0.heading(text);
    }
    pub fn text(&mut self, text: &str, tone: Tone) {
        self.0.text(text, tone);
    }
    pub fn pair(&mut self, label: &str, value: &str, tone: Tone) {
        self.0.pair(label, value, tone);
    }
    pub fn button(&mut self, id: &str, label: &str) {
        self.0.button(id, label);
    }
    pub fn toggle(&mut self, id: &str, label: &str, is_on: bool) {
        self.0.toggle(id, label, is_on);
    }
    pub fn slider(&mut self, id: &str, label: &str, value: f64, range: std::ops::RangeInclusive<f64>) {
        self.0.slider(id, label, value, *range.start(), *range.end());
    }
    pub fn field(&mut self, id: &str, label: &str, value: &str) {
        self.0.field(id, label, value);
    }
    pub fn table(&mut self, columns: &[&str], rows: impl IntoIterator<Item = Row>) {
        let columns: Vec<String> = columns.iter().map(|column| column.to_string()).collect();
        let rows: Vec<(Option<Subject>, Vec<String>)> = rows.into_iter().map(|row| (row.about, row.cells)).collect();
        self.0.table(&columns, &rows);
    }
    pub fn show(self) {
        self.0.show();
    }
    pub fn hide(id: &str) {
        bindings::wavectrl::plugin::panels::hide(id);
    }
}

/// A panel that the plugin draws itself, for what must look like something else. It grows with its panel and keeps its proportions.
pub struct Screen(bindings::wavectrl::plugin::screens::Screen);

/// 0xRRGGBB.
fn color(rgb: u32) -> bindings::wavectrl::plugin::screens::Color {
    let [_, red, green, blue] = rgb.to_be_bytes();
    bindings::wavectrl::plugin::screens::Color { red, green, blue }
}

impl Screen {
    /// `width`, `height`: in units of its own, that all its lengths are in.
    pub fn new(id: &str, title: &str, width: f32, height: f32) -> Screen {
        Screen(bindings::wavectrl::plugin::screens::Screen::new(id, title, width, height))
    }
    /// Colours are 0xRRGGBB, places left, top, width and height.
    pub fn rectangle(&mut self, [x, y, width, height]: [f32; 4], fill: u32) {
        self.0.rectangle(x, y, width, height, 0.0, color(fill));
    }
    pub fn rounded(&mut self, [x, y, width, height]: [f32; 4], radius: f32, fill: u32) {
        self.0.rectangle(x, y, width, height, radius, color(fill));
    }
    pub fn gradient(&mut self, [x, y, width, height]: [f32; 4], top: u32, bottom: u32) {
        self.0.gradient(x, y, width, height, color(top), color(bottom));
    }
    pub fn line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, its: u32) {
        self.0.line(from[0], from[1], to[0], to[1], width, color(its));
    }
    /// For the texts that follow: "Tahoma", "Verdana", "Arial", "Courier New", when the computer has it.
    pub fn font(&mut self, name: &str, is_bold: bool) {
        self.0.font(name, is_bold);
    }
    /// `x`: of the end that `side` says. `y`: of its middle.
    pub fn text(&mut self, [x, y]: [f32; 2], text: &str, size: f32, side: Side, its: u32) {
        self.0.text(x, y, text, size, side, color(its));
    }
    /// A click there gives an `Event::Clicked` with this id.
    pub fn button(&mut self, id: &str, [x, y, width, height]: [f32; 4]) {
        self.0.button(id, x, y, width, height);
    }
    /// A click there lets the user type over it, in the last font, then gives an `Event::Changed` with this id. Draw the value yourself.
    pub fn field(&mut self, id: &str, [x, y, width, height]: [f32; 4], value: &str, size: f32, side: Side) {
        self.0.field(id, x, y, width, height, value, size, side);
    }
    pub fn show(self) {
        self.0.show();
    }
}

/// Of a table.
pub struct Row {
    cells: Vec<String>,
    about: Option<Subject>,
}

impl Row {
    pub fn new(cells: impl IntoIterator<Item = impl Into<String>>) -> Row {
        Row { cells: cells.into_iter().map(Into::into).collect(), about: None }
    }
    /// A click on the row selects it.
    pub fn about(self, subject: Subject) -> Row {
        Row { about: Some(subject), ..self }
    }
}

pub mod log {
    /// A line in the list of plugins.
    pub fn write(text: &str) {
        crate::bindings::wavectrl::plugin::log::write(text);
    }
}

pub mod store {
    pub use crate::bindings::wavectrl::plugin::store::{get, set};
}

pub mod language {
    pub use crate::bindings::wavectrl::plugin::language::current;
}

/// Only to the hosts of its permissions, by HTTPS. An `Event::Answered` comes with the same `id`.
pub mod network {
    pub use crate::bindings::wavectrl::plugin::network::{Answer, Request, send, take_answer};

    pub fn get(id: &str, url: &str) -> Result<(), String> {
        send(id, &Request { method: "GET".into(), url: url.into(), headers: Vec::new(), body: Vec::new() })
    }

    pub fn post_json(id: &str, url: &str, json: &str) -> Result<(), String> {
        send(id, &Request { method: "POST".into(), url: url.into(), headers: vec![("Content-Type".into(), "application/json".into())], body: json.as_bytes().to_vec() })
    }
}

/// `f64::hypot` is 25 times slower in WebAssembly.
pub fn distance_nm(one: Place, other: Place) -> f64 {
    let (east_m, north_m) = (other.east_m - one.east_m, other.north_m - one.north_m);
    (east_m * east_m + north_m * north_m).sqrt() / 1852.0
}

/// From the north of the flat map, 0 to 360.
pub fn bearing_deg(from: Place, to: Place) -> f64 {
    (to.east_m - from.east_m).atan2(to.north_m - from.north_m).to_degrees().rem_euclid(360.0)
}

#[doc(hidden)]
pub fn describe<P: Plugin>() -> bindings::Description {
    let About { id, name, version, author, summary, permissions } = P::ABOUT;
    bindings::Description { id: id.into(), name: name.into(), version: version.into(), author: author.into(), summary: summary.into(), permissions: permissions.iter().map(|word| word.to_string()).collect() }
}

/// What a panic says would be lost: nobody hears a plugin that stops.
#[doc(hidden)]
pub fn tell_panics() {
    std::panic::set_hook(Box::new(|info| bindings::wavectrl::plugin::log::failed(&info.to_string())));
}

/// Makes a type that implements `Plugin` the one of this `.wasm` file.
#[macro_export]
macro_rules! export {
    ($plugin:ty) => {
        const _: () = {
            std::thread_local! {
                static PLUGIN: std::cell::RefCell<$plugin> = std::cell::RefCell::new(<$plugin as std::default::Default>::default());
            }
            struct Exported;
            impl $crate::bindings::Guest for Exported {
                fn describe() -> $crate::bindings::Description {
                    $crate::describe::<$plugin>()
                }
                fn start() {
                    $crate::tell_panics();
                    PLUGIN.with_borrow_mut(|plugin| $crate::Plugin::start(plugin));
                }
                fn handle(event: $crate::bindings::Event) {
                    if let Some(event) = $crate::Event::read(event) {
                        PLUGIN.with_borrow_mut(|plugin| $crate::Plugin::handle(plugin, event));
                    }
                }
            }
            $crate::bindings::export!(Exported with_types_in $crate::bindings);
        };
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_and_bearings_are_those_of_the_map() {
        let place = |east_m, north_m| Place { east_m, north_m };
        assert_eq!(distance_nm(place(0.0, 0.0), place(1852.0 * 3.0, 1852.0 * 4.0)), 5.0);
        assert_eq!([bearing_deg(place(0.0, 0.0), place(0.0, 9.0)), bearing_deg(place(0.0, 0.0), place(-9.0, 0.0))], [0.0, 270.0]);
    }

    #[test]
    fn an_event_of_a_newer_program_is_skipped() {
        let event = |kind: &str| Event::read(bindings::wavectrl::plugin::types::Event { kind: kind.into(), id: "far".into(), subject: None, value: "12.5".into() });
        assert_eq!(event("weather-changed"), None);
        let Some(Event::Changed { value, .. }) = event("changed") else { panic!() };
        assert_eq!((value.number(), value.is_on()), (12.5, false));
    }
}
