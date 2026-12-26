//! Runs the plugins of the user (docs/PLUGINS.md). Each one is a WebAssembly file on a thread of its own: it reads snapshots of what the
//! controller sees, and publishes panels that the window draws. Nothing here ever waits for a plugin, and nothing here knows the truth of
//! the mission: this crate depends on `picture`, never on `world`, `feed` or `radar`.

mod network;
mod runner;
mod sandbox;

pub use network::Host;
pub use runner::Plugin;

use picture::{Chart, Conflict, Contact, FlightPlan, RadarStatus, Subject};
use std::sync::Arc;

/// What the controller sees at one moment, never changed once made.
#[derive(Clone, Default)]
pub struct Snapshot {
    pub time_s: f64,
    pub is_live: bool,
    pub contacts: Vec<Contact>,
    pub plans: Vec<Arc<FlightPlan>>,
    pub radars: Vec<RadarStatus>,
    pub conflicts: Vec<Conflict>,
    pub selected: Option<Subject>,
    pub chart: Arc<Chart>,
    pub own_sector: String,
    /// "en", "fr".
    pub language: String,
}

/// What the file says of itself, before anything is allowed to it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub summary: String,
    pub permissions: Vec<Permission>,
}

/// What the user reads before turning a plugin on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Permission {
    /// Talks to this host, and could send it anything that the plugin sees.
    Network(Host),
}

impl Permission {
    /// As the plugin writes it: "network:example.org". None: this program does not know it.
    pub fn read(word: &str) -> Option<Permission> {
        word.strip_prefix("network:").and_then(Host::read).map(Permission::Network)
    }

    pub fn word(&self) -> String {
        match self {
            Permission::Network(host) => format!("network:{host}"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    #[default]
    Loading,
    Off,
    Running,
    /// It was running, and will not until it is started again.
    Stopped(Fault),
    /// It never ran.
    Refused(Refusal),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fault {
    TooSlow,
    TooMuchMemory,
    /// Its last words.
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    Unreadable(String),
    NotAPlugin(String),
    /// It asks for a permission that this program does not know.
    NeedsNewer(String),
}

/// How much a word matters: themes choose the colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Normal,
    Weak,
    Accent,
    Good,
    Caution,
    Alert,
}

/// A docked panel, as the plugin showed it last.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panel {
    pub id: String,
    pub title: String,
    pub widgets: Vec<Widget>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Widget {
    Heading(String),
    Text(String, Tone),
    Pair(String, String, Tone),
    Button { id: String, label: String },
    Toggle { id: String, label: String, is_on: bool },
    Slider { id: String, label: String, value: f64, minimum: f64, maximum: f64 },
    Field { id: String, label: String, value: String },
    Table { columns: Vec<String>, rows: Vec<(Option<Subject>, Vec<String>)> },
    /// Alone in its panel.
    Screen(Arc<Screen>),
}

/// What a plugin drew itself, in units of its own: the window makes it as large as its panel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screen {
    pub width: f32,
    pub height: f32,
    pub shapes: Vec<Shape>,
}

/// Places are left, top, width and height.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Rectangle { place: [f32; 4], radius: f32, top: [u8; 3], bottom: [u8; 3] },
    Line { from: [f32; 2], to: [f32; 2], width: f32, color: [u8; 3] },
    /// `place`: `side` across, its middle down.
    Text { place: [f32; 2], text: String, size: f32, side: TextSide, font: Option<Font>, is_bold: bool, color: [u8; 3] },
    Button { id: String, place: [f32; 4] },
    /// Typed over by the user. The plugin draws `value` itself.
    Field { id: String, place: [f32; 4], value: String, size: f32, side: TextSide, font: Option<Font>, is_bold: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextSide {
    Left,
    Middle,
    Right,
}

/// Those that a plugin may ask by name. They stay on the computer that has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Font {
    Tahoma,
    Verdana,
    Arial,
    CourierNew,
}

impl Font {
    pub fn read(name: &str) -> Option<Font> {
        Some(match name {
            "Tahoma" => Font::Tahoma,
            "Verdana" => Font::Verdana,
            "Arial" => Font::Arial,
            "Courier New" => Font::CourierNew,
            _ => return None,
        })
    }
}

/// What happens to a plugin, beside the picture that changes.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Jumped,
    SessionOpened,
    SessionClosed,
    Selected(Option<Subject>),
    Clicked(String),
    Changed { id: String, value: String },
}

/// What a plugin shows and says, for the window to read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Published {
    pub about: Option<About>,
    pub status: Status,
    pub panels: Vec<Panel>,
    /// The newest last.
    pub log: Vec<String>,
    /// Of the longest of its last events.
    pub longest_ms: f32,
}

/// A second for one event.
pub const LONGEST_MS: u64 = 1000;
pub const MOST_MEMORY_BYTES: usize = 64 << 20;
const MOST_PANELS: usize = 4;
const MOST_WIDGETS: usize = 100;
const MOST_ROWS: usize = 300;
const MOST_SHAPES: usize = 2000;
const MOST_COLUMNS: usize = 12;
const MOST_LETTERS: usize = 1000;
const MOST_LOG_LINES: usize = 100;
const MOST_STORED_BYTES: usize = 1 << 20;
