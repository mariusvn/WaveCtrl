//! Runs the plugins of the user (docs/PLUGINS.md). Each one is a WebAssembly file on a thread of its own: it reads snapshots of what the
//! controller sees, and publishes panels that the window draws. Nothing here ever waits for a plugin, and nothing here knows the truth of
//! the mission: this crate depends on `picture`, never on `world`, `feed` or `radar`.

mod network;
mod post;
mod runner;
mod sandbox;

pub use network::Host;
pub use post::{Letter, Post};
pub use runner::Plugin;

use picture::{Chart, Conflict, Contact, Flat, FlightPlan, Order, RadarStatus, Subject};
use std::collections::HashMap;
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
    /// Gives orders in the name of the user.
    Orders,
    /// Raises alerts, and makes the conflict alert ring earlier.
    Alerts,
}

impl Permission {
    /// As the plugin writes it: "network:example.org". None: this program does not know it.
    pub fn read(word: &str) -> Option<Permission> {
        match word {
            "orders" => Some(Permission::Orders),
            "alerts" => Some(Permission::Alerts),
            _ => word.strip_prefix("network:").and_then(Host::read).map(Permission::Network),
        }
    }

    pub fn word(&self) -> String {
        match self {
            Permission::Network(host) => format!("network:{host}"),
            Permission::Orders => "orders".into(),
            Permission::Alerts => "alerts".into(),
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

/// Where a drawing begins: a contact takes it along.
#[derive(Clone, Debug, PartialEq)]
pub enum Spot {
    Place(Flat),
    Contact(Subject),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Line { ends: [Spot; 2], is_dashed: bool, tone: Tone },
    Circle { centre: Spot, radius_m: f64, tone: Tone },
    /// Its outline.
    Area { limits: Vec<Flat>, tone: Tone },
    Text { at: Spot, text: String, tone: Tone },
}

/// On the scope, as the plugin showed it last.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawing {
    pub id: String,
    pub marks: Vec<Mark>,
}

/// In the strip on the left of the scope.
#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub hint: String,
}

/// What the mouse meets while a tool is in hand.
#[derive(Clone, Debug, PartialEq)]
pub struct Pointer {
    pub place: Flat,
    pub contact: Option<Subject>,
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
    ToolStarted(String),
    /// Only the newest is told to a plugin that is late: `Plugin::point`.
    ToolMoved { id: String, pointer: Pointer },
    ToolClicked { id: String, pointer: Pointer, is_secondary: bool },
    ToolEnded(String),
    /// By the user, or by another plugin.
    OrderGiven { about: Subject, order: Order },
    /// `rest`: what was typed after the word.
    Command { word: String, about: Option<Subject>, rest: String },
}

/// Orders to one flight that a plugin gives in the name of the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Gesture {
    pub about: Subject,
    pub orders: Vec<Order>,
}

/// A field that the user may place in the labels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LabelField {
    pub id: String,
    pub name: String,
    pub texts: HashMap<Subject, (String, Tone)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Alert {
    pub id: String,
    pub title: String,
    pub text: String,
    /// One at least.
    pub about: Vec<Subject>,
}

/// Of the command line.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandWord {
    /// In capitals.
    pub word: String,
    pub help: String,
}

/// What a plugin put in the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub panels: Vec<Panel>,
    pub drawings: Vec<Drawing>,
    pub tools: Vec<Tool>,
    pub label_fields: Vec<LabelField>,
    pub alerts: Vec<Alert>,
    /// Wanted by the conflict alert: NM, feet.
    pub conflict_minima: Option<[f64; 2]>,
    pub commands: Vec<CommandWord>,
    /// Of the messages of other plugins that it wants to hear.
    pub topics: Vec<String>,
}

/// What a plugin shows and says, for the window to read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Published {
    pub about: Option<About>,
    pub status: Status,
    pub shown: Shown,
    /// Another number each time `shown` changes.
    pub revision: u64,
    /// Another number each time it is started.
    pub run: u32,
    /// The newest last.
    pub log: Vec<String>,
    /// Of the longest of its last events.
    pub longest_ms: f32,
}

impl Published {
    pub fn is_running(&self) -> bool {
        self.status == Status::Running
    }
}

/// A second for one event.
pub const LONGEST_MS: u64 = 1000;
pub const MOST_MEMORY_BYTES: usize = 64 << 20;
const MOST_PANELS: usize = 4;
const MOST_WIDGETS: usize = 100;
const MOST_ROWS: usize = 300;
const MOST_SHAPES: usize = 2000;
const MOST_DRAWINGS: usize = 8;
const MOST_TOOLS: usize = 4;
const MOST_LABEL_FIELDS: usize = 4;
const MOST_LABEL_TEXTS: usize = 1000;
const MOST_LABEL_LETTERS: usize = 24;
const MOST_ALERTS: usize = 20;
const MOST_COMMANDS: usize = 8;
/// Two plugins that answer each other would never end.
const MOST_GESTURES_A_SECOND: u32 = 20;
const MOST_TOPICS: usize = 32;
const MOST_MESSAGES_A_SECOND: u32 = 100;
const MOST_MESSAGE_BYTES: usize = 64 << 10;
/// Sent and not carried yet: nobody carries them while the window is hidden.
const MOST_WAITING_LETTERS: usize = 1000;
const MOST_KEPT_MESSAGES: usize = 500;
const MOST_COLUMNS: usize = 12;
const MOST_LETTERS: usize = 1000;
const MOST_LOG_LINES: usize = 100;
const MOST_STORED_BYTES: usize = 1 << 20;
