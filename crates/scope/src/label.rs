//! What a label says: lines of fields chosen by the controller for each kind of flight, saved as a profile. `compose` turns a contact into
//! cells of text, `layout` finds where the label goes, `traffic` draws it.
//!
//! A label only writes what its `Contact` holds: what no sensor and no controller gave leaves no trace, or "---" for the level.

use crate::canvas::Canvas;
use crate::font;
use crate::symbol::{IdentityColors, SymbolSet};
use crate::theme::{Theme, ThemeName};
use egui::{Color32, Pos2, Rect, Stroke, Vec2, vec2};
use i18n::tr;
use picture::geometry::{MPS_PER_KNOT, bearing_deg, distance_m, distance_nm};
use picture::identity::{self, Basis, Identity};
use picture::{Chart, Contact, ControlState, Flat, Source, Subject};
use serde::{Deserialize, Serialize};
use std::fmt::{Arguments, Write};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, OnceLock, PoisonError};

pub mod layout;

/// Which of the arrangements of a profile a flight takes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub enum LabelKind {
    #[default]
    NotConcerned,
    Announced,
    Assumed,
    Concerned,
    /// An echo or a code without a flight plan.
    Unknown,
    Hostile,
    // With the symbols of air defence; so are `Unknown`, pending or not, and `Hostile`.
    /// Assumed or not.
    Friend,
    Neutral,
    Suspect,
    /// On the ground: kept in the profile for the tower, not used by the radar yet.
    Arrival,
    Departure,
}

impl LabelKind {
    pub const IN_THE_AIR: [LabelKind; 6] =
        [LabelKind::NotConcerned, LabelKind::Announced, LabelKind::Assumed, LabelKind::Concerned, LabelKind::Unknown, LabelKind::Hostile];
    pub const IDENTITIES: [LabelKind; 5] = [LabelKind::Unknown, LabelKind::Friend, LabelKind::Neutral, LabelKind::Suspect, LabelKind::Hostile];
    pub const ON_THE_GROUND: [LabelKind; 2] = [LabelKind::Arrival, LabelKind::Departure];

    /// Those that the traffic in the air takes with these symbols.
    pub fn in_the_air(symbols: SymbolSet) -> &'static [LabelKind] {
        match symbols {
            SymbolSet::Control => &LabelKind::IN_THE_AIR,
            SymbolSet::Identity => &LabelKind::IDENTITIES,
        }
    }

    pub fn of(contact: &Contact, symbols: SymbolSet) -> LabelKind {
        let identity = identity::of(contact);
        if symbols == SymbolSet::Identity {
            return match identity {
                Identity::Pending | Identity::Unknown => LabelKind::Unknown,
                Identity::AssumedFriend | Identity::Friend => LabelKind::Friend,
                Identity::Neutral => LabelKind::Neutral,
                Identity::Suspect => LabelKind::Suspect,
                Identity::Hostile => LabelKind::Hostile,
            };
        }
        match contact.work.state {
            _ if identity == Identity::Hostile => LabelKind::Hostile,
            ControlState::NotConcerned if contact.plan.is_none() => LabelKind::Unknown,
            ControlState::NotConcerned => LabelKind::NotConcerned,
            ControlState::Announced => LabelKind::Announced,
            ControlState::Assumed => LabelKind::Assumed,
            ControlState::Concerned => LabelKind::Concerned,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LabelKind::NotConcerned => tr!("Not concerned"),
            LabelKind::Announced => tr!("Announced"),
            LabelKind::Assumed => tr!("Assumed"),
            LabelKind::Concerned => tr!("Concerned"),
            // not `Identity::Unknown`: these kinds say who works on the flight
            LabelKind::Unknown => tr!("Without a plan"),
            LabelKind::Hostile => tr!("Declared hostile"),
            LabelKind::Friend => tr!("Friend"),
            LabelKind::Neutral => tr!("Neutral"),
            LabelKind::Suspect => tr!("Suspect"),
            LabelKind::Arrival => tr!("Arrival"),
            LabelKind::Departure => tr!("Departure"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub enum LabelSize {
    Reduced,
    #[default]
    Normal,
    /// Under the mouse.
    Extended,
}

impl LabelSize {
    pub const ALL: [LabelSize; 3] = [LabelSize::Reduced, LabelSize::Normal, LabelSize::Extended];

    pub fn label(self) -> &'static str {
        match self {
            LabelSize::Reduced => tr!("Reduced"),
            LabelSize::Normal => tr!("Normal"),
            LabelSize::Extended => tr!("Extended"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub enum FieldKind {
    #[default]
    Callsign,
    NextSector,
    Level,
    ClimbArrow,
    ClearedLevel,
    ExitLevel,
    ExitPoint,
    GroundSpeed,
    AssignedHeading,
    AssignedSpeed,
    Type,
    Squawk,
    Wake,
    FlightSize,
    ClimbRate,
    MagneticHeading,
    Bullseye,
    FuelState,
    FreeText,
    TimeToPoint,
    RadarSource,
    Alert,
    /// A valid answer to the encrypted question. No answer proves nothing, and is not written.
    Mode4,
    /// Who or what says the identity, and what contradicts it.
    IdentityBasis,
    DeclaredCount,
    DeclaredType,
    OfPlugin(PluginField),
}

/// A field that a plugin fills: "altitude-watch/deviation". A saved profile keeps it while its plugin is away.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct PluginField(&'static str);

/// Of the fields of plugins that this program ever heard of, by their keys. Fields are copied at each frame: these texts stay for its life.
static PLUGIN_FIELDS: Mutex<BTreeMap<&'static str, Option<&'static str>>> = Mutex::new(BTreeMap::new());
/// A plugin whose fields have other names each time would fill the memory.
const MOST_PLUGIN_FIELDS: usize = 500;

impl PluginField {
    /// `name`: none when only a saved profile speaks of it. The first name given stays.
    pub fn new(key: &str, name: Option<&str>) -> PluginField {
        let for_ever = |text: &str| -> &'static str { Box::leak(text.to_string().into_boxed_str()) };
        let mut known = PLUGIN_FIELDS.lock().unwrap_or_else(PoisonError::into_inner);
        let key = match known.get_key_value(key) {
            Some((key, _)) => *key,
            None if known.len() < MOST_PLUGIN_FIELDS => for_ever(key),
            None => "?",
        };
        let kept = known.entry(key).or_default();
        if kept.is_none() {
            *kept = name.map(for_ever);
        }
        PluginField(key)
    }

    pub fn name(self) -> &'static str {
        PLUGIN_FIELDS.lock().unwrap_or_else(PoisonError::into_inner).get(self.0).copied().flatten().unwrap_or(self.0)
    }
}

impl Serialize for PluginField {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0)
    }
}

impl<'de> Deserialize<'de> for PluginField {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<PluginField, D::Error> {
        String::deserialize(deserializer).map(|key| PluginField::new(&key, None))
    }
}

/// What plugins write in their fields, by the number of the track.
pub type PluginTexts = HashMap<PluginField, HashMap<u32, (String, FieldColor)>>;

impl FieldKind {
    /// Those of the program.
    pub const ALL: [FieldKind; 26] = [
        FieldKind::Callsign,
        FieldKind::NextSector,
        FieldKind::Level,
        FieldKind::ClimbArrow,
        FieldKind::ClearedLevel,
        FieldKind::ExitLevel,
        FieldKind::ExitPoint,
        FieldKind::GroundSpeed,
        FieldKind::AssignedHeading,
        FieldKind::AssignedSpeed,
        FieldKind::Type,
        FieldKind::Squawk,
        FieldKind::Wake,
        FieldKind::FlightSize,
        FieldKind::ClimbRate,
        FieldKind::MagneticHeading,
        FieldKind::Bullseye,
        FieldKind::FuelState,
        FieldKind::FreeText,
        FieldKind::TimeToPoint,
        FieldKind::RadarSource,
        FieldKind::Alert,
        FieldKind::Mode4,
        FieldKind::IdentityBasis,
        FieldKind::DeclaredCount,
        FieldKind::DeclaredType,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FieldKind::Callsign => tr!("Callsign"),
            FieldKind::NextSector => tr!("Next sector"),
            FieldKind::Level => tr!("Level"),
            FieldKind::ClimbArrow => tr!("Climb arrow"),
            FieldKind::ClearedLevel => tr!("Cleared level"),
            FieldKind::ExitLevel => tr!("Exit level"),
            FieldKind::ExitPoint => tr!("Exit point"),
            FieldKind::GroundSpeed => tr!("Ground speed"),
            FieldKind::AssignedHeading => tr!("Assigned heading"),
            FieldKind::AssignedSpeed => tr!("Assigned speed"),
            FieldKind::Type => tr!("Type"),
            FieldKind::Squawk => tr!("Squawk"),
            FieldKind::Wake => tr!("Wake"),
            FieldKind::FlightSize => tr!("Flight size"),
            FieldKind::ClimbRate => tr!("Climb rate"),
            FieldKind::MagneticHeading => tr!("Magnetic heading"),
            FieldKind::Bullseye => tr!("Bullseye"),
            FieldKind::FuelState => tr!("Fuel state"),
            FieldKind::FreeText => tr!("Free text"),
            FieldKind::TimeToPoint => tr!("Time to a point"),
            FieldKind::RadarSource => tr!("Radar source"),
            FieldKind::Alert => tr!("Alert"),
            FieldKind::Mode4 => tr!("Mode 4"),
            FieldKind::IdentityBasis => tr!("Source of the identity"),
            FieldKind::DeclaredCount => tr!("Declared number"),
            FieldKind::DeclaredType => tr!("Declared type"),
            FieldKind::OfPlugin(field) => field.name(),
        }
    }

    /// Written in place of a value that nobody gave, when the field is always shown: it can then be clicked to give one.
    pub fn placeholder(self) -> &'static str {
        match self {
            FieldKind::Level => "---",
            FieldKind::ClearedLevel => "cfl",
            FieldKind::ExitLevel => "xfl",
            FieldKind::AssignedHeading => "ahdg",
            FieldKind::AssignedSpeed => "asp",
            _ => "",
        }
    }

    /// Comes from the last plots: nothing is known of it once the track coasts.
    fn is_measured(self) -> bool {
        use FieldKind::*;
        matches!(self, Level | ClimbArrow | GroundSpeed | ClimbRate | MagneticHeading | Bullseye | TimeToPoint | RadarSource | Mode4)
    }
}

/// In what a level or a speed is counted.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub enum Scale {
    /// The first of `Scale::choices`.
    #[default]
    Usual,
    HundredsOfFeet,
    ThousandsOfFeet,
    TensOfKnots,
    Knots,
}

impl Scale {
    /// Those that a field may be written in, the usual one first; none for the fields without a scale.
    pub fn choices(kind: FieldKind) -> &'static [Scale] {
        match kind {
            FieldKind::Level | FieldKind::ClearedLevel | FieldKind::ExitLevel => &[Scale::HundredsOfFeet, Scale::ThousandsOfFeet],
            FieldKind::GroundSpeed => &[Scale::TensOfKnots, Scale::Knots],
            FieldKind::AssignedSpeed => &[Scale::Knots, Scale::TensOfKnots],
            _ => &[],
        }
    }

    /// The one that this field takes: a field that shows something else now keeps no scale that means nothing for it.
    pub fn of(self, kind: FieldKind) -> Scale {
        let choices = Scale::choices(kind);
        if choices.contains(&self) { self } else { choices.first().copied().unwrap_or_default() }
    }

    pub fn label(self) -> &'static str {
        match self {
            Scale::Usual => tr!("Usual"),
            Scale::HundredsOfFeet => tr!("Hundreds of feet: 180"),
            Scale::ThousandsOfFeet => tr!("Thousands of feet: 18"),
            Scale::TensOfKnots => tr!("Tens of knots: 43"),
            Scale::Knots => tr!("Knots: 430"),
        }
    }

    /// Before and after the figure. Those of flight plans: F180 is flight level 180, N430 is 430 knots. K is for thousands.
    fn letters(self) -> [&'static str; 2] {
        match self {
            Scale::Usual => ["", ""],
            Scale::HundredsOfFeet => ["F", ""],
            Scale::ThousandsOfFeet => ["", "K"],
            Scale::TensOfKnots | Scale::Knots => ["N", ""],
        }
    }
}

/// How the value of a field is written.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Format {
    pub scale: Scale,
    pub has_unit: bool,
}

/// When a field is written, besides having something to write.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub enum Visible {
    #[default]
    Always,
    /// Without a placeholder otherwise.
    WhenAssigned,
    WhenDifferentFromLevel,
    /// Another sector asks for this exit level, or it was agreed and is not the cleared one.
    WhenAskedOrAgreed,
    /// A machine recognises a friend, and the controller says something else.
    WhenContradicted,
}

impl Visible {
    pub const ALL: [Visible; 5] =
        [Visible::Always, Visible::WhenAssigned, Visible::WhenDifferentFromLevel, Visible::WhenAskedOrAgreed, Visible::WhenContradicted];

    pub fn label(self) -> &'static str {
        match self {
            Visible::Always => tr!("Always"),
            Visible::WhenAssigned => tr!("When it was given"),
            Visible::WhenDifferentFromLevel => tr!("When it differs from the level"),
            Visible::WhenAskedOrAgreed => tr!("When it is asked or agreed"),
            Visible::WhenContradicted => tr!("When the identity is contradicted"),
        }
    }

    fn holds(self, kind: FieldKind, contact: &Contact) -> bool {
        match self {
            Visible::Always | Visible::WhenAssigned => true,
            Visible::WhenDifferentFromLevel => match kind {
                // beside an exit level that is asked, a cleared level left out would be mistaken for it
                FieldKind::ClearedLevel => is_exit_level_discussed(contact) || differs_from_level(contact.work.cleared_level, contact),
                FieldKind::ExitLevel => is_exit_level_discussed(contact) || differs_from_level(exit_level_shown(contact), contact),
                _ => true,
            },
            Visible::WhenAskedOrAgreed => is_exit_level_discussed(contact),
            Visible::WhenContradicted => is_contradicted(contact),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub enum FieldColor {
    #[default]
    OfState,
    Pink,
    Yellow,
    Red,
    /// That of an assumed flight.
    White,
}

impl FieldColor {
    pub const ALL: [FieldColor; 5] = [FieldColor::OfState, FieldColor::Pink, FieldColor::Yellow, FieldColor::Red, FieldColor::White];

    pub fn label(self) -> &'static str {
        match self {
            FieldColor::OfState => tr!("Colour of the state"),
            FieldColor::Pink => tr!("Pink"),
            FieldColor::Yellow => tr!("Yellow"),
            FieldColor::Red => tr!("Red"),
            FieldColor::White => tr!("White"),
        }
    }

    pub fn in_theme(self, theme: &Theme, of_state: Color32) -> Color32 {
        match self {
            FieldColor::OfState => of_state,
            FieldColor::Pink => theme.negotiation,
            FieldColor::Yellow => theme.caution,
            FieldColor::Red => theme.conflict,
            FieldColor::White => theme.assumed,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub enum Condition {
    #[default]
    InNegotiation,
    /// Neither reached nor on the way to it a minute after the clearance.
    NotReachedAfter60s,
    TransferredWithoutExitLevel,
    Coasting,
    /// 7500, 7600 or 7700.
    EmergencyCode,
    Assumed,
    /// As `Visible::WhenContradicted`.
    Contradicted,
}

impl Condition {
    pub const ALL: [Condition; 7] = [
        Condition::InNegotiation,
        Condition::NotReachedAfter60s,
        Condition::TransferredWithoutExitLevel,
        Condition::Coasting,
        Condition::EmergencyCode,
        Condition::Assumed,
        Condition::Contradicted,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Condition::InNegotiation => tr!("In negotiation"),
            Condition::NotReachedAfter60s => tr!("Not reached after 60 s"),
            Condition::TransferredWithoutExitLevel => tr!("Transferred without exit level"),
            Condition::Coasting => tr!("Lost by the radars"),
            Condition::EmergencyCode => tr!("Emergency code"),
            Condition::Assumed => tr!("Assumed"),
            Condition::Contradicted => tr!("Identity contradicted"),
        }
    }

    fn holds(self, contact: &Contact, time_s: f64) -> bool {
        match self {
            Condition::InNegotiation => contact.work.ask.is_some(),
            Condition::NotReachedAfter60s => {
                time_s - contact.work.cleared_level_since_s > 60.0 && differs_from_level(contact.work.cleared_level, contact) && !is_on_the_way_to_cleared_level(contact)
            }
            Condition::TransferredWithoutExitLevel => contact.work.state != ControlState::Assumed && contact.work.transferred_to.is_some() && contact.exit_level().is_none(),
            Condition::Coasting => contact.track.coasting_s.is_some(),
            Condition::EmergencyCode => emergency(contact).is_some(),
            Condition::Assumed => contact.work.state == ControlState::Assumed,
            Condition::Contradicted => is_contradicted(contact),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub struct ColorRule {
    pub when: Condition,
    pub color: FieldColor,
}

/// What a click on a field does. The scope only reports it: the program acts.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub enum ClickAction {
    #[default]
    Nothing,
    LevelMenu,
    ConfirmLevel,
    AskNextSector,
    HeadingMenu,
    SpeedMenu,
    DirectMenu,
    Assume,
    Transfer,
    OpenFlight,
    /// For the wheel: one step of the value of the field.
    UpOrDown10,
}

impl ClickAction {
    pub const ALL: [ClickAction; 11] = [
        ClickAction::Nothing,
        ClickAction::LevelMenu,
        ClickAction::ConfirmLevel,
        ClickAction::AskNextSector,
        ClickAction::HeadingMenu,
        ClickAction::SpeedMenu,
        ClickAction::DirectMenu,
        ClickAction::Assume,
        ClickAction::Transfer,
        ClickAction::OpenFlight,
        ClickAction::UpOrDown10,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ClickAction::Nothing => tr!("Nothing"),
            ClickAction::LevelMenu => tr!("Level menu"),
            ClickAction::ConfirmLevel => tr!("Confirm the level"),
            ClickAction::AskNextSector => tr!("Exit level"),
            ClickAction::HeadingMenu => tr!("Heading menu"),
            ClickAction::SpeedMenu => tr!("Speed menu"),
            ClickAction::DirectMenu => tr!("Direct-to menu"),
            ClickAction::Assume => tr!("Assume"),
            ClickAction::Transfer => tr!("Transfer"),
            ClickAction::OpenFlight => tr!("Open the flight"),
            ClickAction::UpOrDown10 => tr!("Up or down 10"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ClickActions {
    pub left: ClickAction,
    pub middle: ClickAction,
    pub right: ClickAction,
    pub wheel: ClickAction,
}

impl ClickActions {
    /// What a controller expects of this field; the editor starts from it.
    pub fn usual(kind: FieldKind) -> ClickActions {
        use ClickAction::*;
        let actions = |left, middle, right, wheel| ClickActions { left, middle, right, wheel };
        match kind {
            FieldKind::Callsign => actions(OpenFlight, Assume, Transfer, Nothing),
            FieldKind::NextSector => actions(Transfer, Nothing, OpenFlight, Nothing),
            FieldKind::Level | FieldKind::ClimbArrow | FieldKind::ClearedLevel => actions(LevelMenu, ConfirmLevel, AskNextSector, UpOrDown10),
            FieldKind::ExitLevel => actions(AskNextSector, Nothing, Nothing, Nothing),
            FieldKind::ExitPoint | FieldKind::TimeToPoint => actions(DirectMenu, Nothing, Nothing, Nothing),
            FieldKind::AssignedHeading | FieldKind::MagneticHeading => actions(HeadingMenu, Nothing, Nothing, UpOrDown10),
            FieldKind::AssignedSpeed | FieldKind::GroundSpeed => actions(SpeedMenu, Nothing, Nothing, UpOrDown10),
            _ => actions(OpenFlight, Nothing, Nothing, Nothing),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Field {
    pub shows: FieldKind,
    /// Written before the value: "H" for a heading.
    pub prefix: String,
    /// In characters. 0: as long as needed.
    pub width: u8,
    pub format: Format,
    pub visible: Visible,
    /// The first that holds decides, else `color`.
    pub rules: Vec<ColorRule>,
    pub color: FieldColor,
    pub is_bold: bool,
    pub alternates_with: Option<FieldKind>,
    pub clicks: ClickActions,
}

impl Field {
    pub fn new(shows: FieldKind) -> Field {
        Field { shows, clicks: ClickActions::usual(shows), ..Field::default() }
    }

    fn visible(mut self, visible: Visible) -> Field {
        self.visible = visible;
        self
    }

    fn prefix(mut self, prefix: &str) -> Field {
        self.prefix = prefix.into();
        self
    }

    fn rule(mut self, when: Condition, color: FieldColor) -> Field {
        self.rules.push(ColorRule { when, color });
        self
    }

    fn bold(mut self) -> Field {
        self.is_bold = true;
        self
    }

    fn alternating(mut self, with: FieldKind) -> Field {
        self.alternates_with = Some(with);
        self
    }
}

pub type Line = Vec<Field>;

/// The arrangements of one kind of flight.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LabelStyle {
    pub kind: LabelKind,
    /// Which one is shown when the mouse is elsewhere.
    pub at_rest: LabelSize,
    pub reduced: Vec<Line>,
    pub normal: Vec<Line>,
    pub extended: Vec<Line>,
}

impl LabelStyle {
    pub fn lines(&self, size: LabelSize) -> &Vec<Line> {
        match size {
            LabelSize::Reduced => &self.reduced,
            LabelSize::Normal => &self.normal,
            LabelSize::Extended => &self.extended,
        }
    }

    pub fn lines_mut(&mut self, size: LabelSize) -> &mut Vec<Line> {
        match size {
            LabelSize::Reduced => &mut self.reduced,
            LabelSize::Normal => &mut self.normal,
            LabelSize::Extended => &mut self.extended,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct LabelProfile {
    pub name: String,
    pub theme: ThemeName,
    /// Height of an em, in points.
    pub label_size: f32,
    pub symbols: SymbolSet,
    /// With the symbols of air defence. Otherwise orange: red says that something must be done now.
    pub is_hostile_red: bool,
    pub styles: Vec<LabelStyle>,
}

impl Default for LabelProfile {
    fn default() -> LabelProfile {
        LabelProfile::night()
    }
}

impl LabelProfile {
    /// One for each theme, in their order, then the one of air defence.
    pub fn built_in() -> [LabelProfile; 4] {
        [LabelProfile::night(), LabelProfile::eurocontrol(), LabelProfile::american_terminal(), LabelProfile::air_defence()]
    }

    /// Of a file that does not hold this kind: as in the Night profile, or in the one of air defence.
    pub fn style(&self, kind: LabelKind) -> &LabelStyle {
        static USUAL: OnceLock<[LabelProfile; 2]> = OnceLock::new();
        let usual = || USUAL.get_or_init(|| [LabelProfile::night(), LabelProfile::air_defence()]);
        let missing = || usual().iter().flat_map(|profile| &profile.styles).find(|style| style.kind == kind).expect("one of the two has every kind");
        self.styles.iter().find(|style| style.kind == kind).unwrap_or_else(missing)
    }

    pub fn style_mut(&mut self, kind: LabelKind) -> &mut LabelStyle {
        let index = self.styles.iter().position(|style| style.kind == kind).unwrap_or_else(|| {
            let built_in = self.style(kind).clone();
            self.styles.push(built_in);
            self.styles.len() - 1
        });
        &mut self.styles[index]
    }

    /// Of the symbol, the label, the vector and the history of a contact, out of a conflict.
    pub fn color_of(&self, theme: &Theme, contact: &Contact) -> Color32 {
        let identity = identity::of(contact);
        match self.symbols {
            SymbolSet::Identity => IdentityColors::of(theme, self.is_hostile_red).color(identity),
            SymbolSet::Control if identity == Identity::Hostile => theme.hostile,
            SymbolSet::Control => theme.state(contact.work.state),
        }
    }

    /// The reference: docs/mockups/control.png.
    pub fn night() -> LabelProfile {
        LabelProfile {
            name: "Night".into(),
            theme: ThemeName::Night,
            label_size: 12.5,
            symbols: SymbolSet::Control,
            is_hostile_red: false,
            styles: styles_of_night(),
        }
    }

    /// Eurocontrol's report EEC 292: the cleared and exit levels of a flight on the frequency are always written.
    pub fn eurocontrol() -> LabelProfile {
        let mut profile = LabelProfile { name: "Eurocontrol".into(), theme: ThemeName::Eurocontrol, ..LabelProfile::night() };
        let assumed = profile.style_mut(LabelKind::Assumed);
        for field in assumed.normal.iter_mut().flatten().filter(|field| matches!(field.shows, FieldKind::ClearedLevel | FieldKind::ExitLevel)) {
            field.visible = Visible::Always;
        }
        profile
    }

    /// Two lines as on American terminal displays: the level takes turns with where the flight goes, the speed with its type.
    pub fn american_terminal() -> LabelProfile {
        let mut profile = LabelProfile { name: "American terminal".into(), theme: ThemeName::American, ..LabelProfile::night() };
        let two_lines = || {
            vec![
                vec![Field::new(FieldKind::Callsign)],
                vec![alert(), Field::new(FieldKind::Level).alternating(FieldKind::ExitPoint), Field::new(FieldKind::GroundSpeed).alternating(FieldKind::Type)],
            ]
        };
        for kind in [LabelKind::NotConcerned, LabelKind::Announced, LabelKind::Assumed, LabelKind::Concerned] {
            let style = profile.style_mut(kind);
            style.normal = two_lines();
            if kind == LabelKind::Assumed {
                style.normal.push(vec![cleared_level().visible(Visible::WhenDifferentFromLevel), exit_level().visible(Visible::WhenAskedOrAgreed)]);
                style.normal.push(assigned(Visible::WhenAssigned));
            }
        }
        profile
    }

    /// Friend or foe: docs/MILITARY.md, 6.
    pub fn air_defence() -> LabelProfile {
        LabelProfile { name: "Air defence".into(), symbols: SymbolSet::Identity, styles: styles_of_air_defence(), ..LabelProfile::night() }
    }
}

fn alert() -> Field {
    Field::new(FieldKind::Alert).rule(Condition::EmergencyCode, FieldColor::Red).rule(Condition::Coasting, FieldColor::Yellow)
}

fn cleared_level() -> Field {
    Field::new(FieldKind::ClearedLevel).rule(Condition::NotReachedAfter60s, FieldColor::Yellow).rule(Condition::TransferredWithoutExitLevel, FieldColor::Yellow)
}

fn exit_level() -> Field {
    Field::new(FieldKind::ExitLevel).rule(Condition::InNegotiation, FieldColor::Pink)
}

fn assigned(visible: Visible) -> Line {
    vec![Field::new(FieldKind::AssignedHeading).prefix("H").visible(visible), Field::new(FieldKind::AssignedSpeed).prefix("S").visible(visible)]
}

fn identity_basis() -> Field {
    Field::new(FieldKind::IdentityBasis).rule(Condition::Contradicted, FieldColor::Yellow)
}

/// Who says that it is a foe, and which machine says that it is a friend: a line that is there only when they disagree.
fn contradiction() -> Line {
    vec![identity_basis().visible(Visible::WhenContradicted)]
}

fn styles_of_night() -> Vec<LabelStyle> {
    use FieldKind::*;
    let fields = |kinds: &[FieldKind]| kinds.iter().map(|kind| Field::new(*kind)).collect::<Line>();
    let identity = || vec![Field::new(Callsign).bold(), Field::new(NextSector)];
    let name = || vec![Field::new(Callsign).bold()];
    let measured = |kinds: &[FieldKind]| [vec![alert()], fields(kinds)].concat();
    let whole_second_line = || measured(&[Level, ClimbArrow, ExitPoint, GroundSpeed]);
    let style = |kind, reduced, normal, extended| LabelStyle { kind, at_rest: LabelSize::Normal, reduced, normal, extended };
    vec![
        style(
            LabelKind::NotConcerned,
            vec![name(), measured(&[Level])],
            vec![identity(), measured(&[Level])],
            vec![identity(), whole_second_line(), fields(&[Type, Squawk])],
        ),
        style(
            LabelKind::Announced,
            vec![name(), measured(&[Level, ClimbArrow])],
            vec![identity(), whole_second_line(), vec![exit_level().visible(Visible::WhenDifferentFromLevel)]],
            vec![identity(), whole_second_line(), vec![exit_level(), Field::new(Type)], fields(&[Squawk, FreeText])],
        ),
        style(
            LabelKind::Assumed,
            vec![name(), measured(&[Level, ClimbArrow, GroundSpeed]), vec![cleared_level().visible(Visible::WhenDifferentFromLevel)]],
            vec![
                identity(),
                whole_second_line(),
                vec![cleared_level().visible(Visible::WhenDifferentFromLevel), exit_level().visible(Visible::WhenAskedOrAgreed)],
                assigned(Visible::WhenAssigned),
            ],
            vec![identity(), whole_second_line(), vec![cleared_level(), exit_level(), Field::new(Type)], assigned(Visible::Always)],
        ),
        style(
            LabelKind::Concerned,
            vec![name(), measured(&[Level, ClimbArrow])],
            vec![identity(), whole_second_line()],
            vec![identity(), whole_second_line(), vec![cleared_level().visible(Visible::WhenAssigned), exit_level().visible(Visible::WhenAssigned), Field::new(Type)]],
        ),
        style(
            LabelKind::Unknown,
            vec![name()],
            vec![name(), measured(&[Level, GroundSpeed])],
            vec![name(), measured(&[Level, ClimbArrow, GroundSpeed]), fields(&[Squawk, RadarSource]), fields(&[Bullseye, FreeText])],
        ),
        style(
            LabelKind::Hostile,
            vec![name(), measured(&[Level])],
            vec![name(), measured(&[Level, GroundSpeed]), contradiction()],
            vec![name(), measured(&[Level, ClimbArrow, GroundSpeed]), fields(&[MagneticHeading, Bullseye]), fields(&[RadarSource, FreeText]), contradiction()],
        ),
        style(LabelKind::Arrival, vec![name()], vec![name(), fields(&[Type, Wake, FreeText])], vec![name(), fields(&[Type, Wake, FlightSize]), fields(&[Squawk, FreeText])]),
        style(LabelKind::Departure, vec![name()], vec![name(), fields(&[Type, Wake, ExitPoint])], vec![name(), fields(&[Type, Wake, ExitPoint]), fields(&[Squawk, FreeText])]),
    ]
}

fn styles_of_air_defence() -> Vec<LabelStyle> {
    use FieldKind::*;
    let fields = |kinds: &[FieldKind]| kinds.iter().map(|kind| Field::new(*kind)).collect::<Line>();
    // the colour says the identity: what one controls is told by its name
    let named = |others: &[FieldKind]| [vec![Field::new(Callsign).bold().rule(Condition::Assumed, FieldColor::White)], fields(others)].concat();
    let measured = |kinds: &[FieldKind]| [vec![alert()], fields(kinds)].concat();
    let movement = || measured(&[Level, ClimbArrow, GroundSpeed]);
    let basis = identity_basis;
    let style = |kind, reduced, normal, extended| LabelStyle { kind, at_rest: LabelSize::Normal, reduced, normal, extended };
    let foe = |kind| {
        style(
            kind,
            vec![named(&[]), measured(&[Level]), contradiction()],
            vec![named(&[DeclaredCount]), movement(), contradiction()],
            vec![named(&[DeclaredCount]), movement(), fields(&[MagneticHeading, Bullseye]), fields(&[DeclaredType, RadarSource]), vec![basis()], fields(&[FreeText])],
        )
    };
    let mut styles = vec![
        style(
            LabelKind::Unknown,
            vec![named(&[]), contradiction()],
            vec![named(&[]), movement(), contradiction()],
            vec![named(&[DeclaredCount]), movement(), fields(&[MagneticHeading, Bullseye]), fields(&[Squawk, Mode4, RadarSource]), vec![basis()], fields(&[FreeText])],
        ),
        style(
            LabelKind::Friend,
            vec![named(&[]), measured(&[Level])],
            vec![named(&[FlightSize]), movement()],
            vec![named(&[FlightSize]), movement(), fields(&[Type, Squawk, Mode4]), fields(&[MagneticHeading, Bullseye]), vec![basis()], fields(&[FuelState, FreeText])],
        ),
        style(
            LabelKind::Neutral,
            vec![named(&[]), contradiction()],
            vec![named(&[]), measured(&[Level]), contradiction()],
            vec![named(&[]), movement(), fields(&[Squawk, Mode4]), fields(&[MagneticHeading, Bullseye]), vec![basis()], fields(&[FreeText])],
        ),
        foe(LabelKind::Suspect),
        foe(LabelKind::Hostile),
    ];
    styles.extend(styles_of_night().into_iter().filter(|style| LabelKind::ON_THE_GROUND.contains(&style.kind)));
    styles
}

/// What a label needs besides its contact.
#[derive(Clone, Copy)]
pub struct LabelContext<'a> {
    pub time_s: f64,
    pub variation_deg: f64,
    /// Seconds of the day at the start of the recording.
    pub day_start_s: f64,
    pub bullseye: Option<Flat>,
    pub chart: &'a Chart,
    /// The other half of the time: fields show what they alternate with.
    pub shows_alternate: bool,
    pub plugin_texts: &'a PluginTexts,
}

impl LabelContext<'_> {
    fn of_plugin(&self, field: PluginField, contact: &Contact) -> Option<&(String, FieldColor)> {
        self.plugin_texts.get(&field)?.get(&contact.track.number)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClimbArrow {
    Up,
    Down,
}

/// Slower, an aircraft is said to be level.
const CLIMBING_FPM: f64 = 300.0;
/// Hundreds of feet between a level and the one an aircraft really holds.
const LEVEL_TOLERANCE: i32 = 2;

impl ClimbArrow {
    fn of(contact: &Contact) -> Option<ClimbArrow> {
        let climb_fpm = contact.track.climb_fpm.filter(|climb_fpm| climb_fpm.abs() >= CLIMBING_FPM && contact.track.coasting_s.is_none())?;
        Some(if climb_fpm > 0.0 { ClimbArrow::Up } else { ClimbArrow::Down })
    }
}

/// One field of a composed label. A column is as wide as a character.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cell {
    /// Its place in the style, for the editor: lines that say nothing are not in `Composed`.
    pub style_line: usize,
    pub style_field: usize,
    /// What it shows now, `shows` or `alternates_with`.
    pub shows: FieldKind,
    pub clicks: ClickActions,
    pub column: usize,
    pub columns: usize,
    pub arrow: Option<ClimbArrow>,
    pub color: FieldColor,
    pub is_bold: bool,
    /// Bytes of `Composed::text`.
    start: usize,
    end: usize,
}

/// A label ready to be placed and drawn. Kept and refilled, so that nothing is allocated at each frame.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Composed {
    text: String,
    cells: Vec<Cell>,
    line_ends: Vec<usize>,
    /// Of the longest line.
    pub columns: usize,
    /// It will change by itself.
    pub alternates: bool,
}

impl Composed {
    pub fn line_count(&self) -> usize {
        self.line_ends.len()
    }

    pub fn line(&self, line: usize) -> &[Cell] {
        let start = if line == 0 { 0 } else { self.line_ends[line - 1] };
        &self.cells[start..self.line_ends[line]]
    }

    pub fn lines(&self) -> impl Iterator<Item = &[Cell]> {
        (0..self.line_count()).map(move |line| self.line(line))
    }

    pub fn text(&self, cell: &Cell) -> &str {
        &self.text[cell.start..cell.end]
    }

    /// Of the whole label, in points.
    pub fn size(&self, label_size: f32) -> Vec2 {
        box_size(self.columns, self.line_count(), label_size)
    }

    pub fn first_line_size(&self, label_size: f32) -> Vec2 {
        let columns = if self.line_count() == 0 { 0 } else { self.line(0).last().map_or(0, |cell| cell.column + cell.columns) };
        box_size(columns, self.line_count().min(1), label_size)
    }

    /// The field at `pointer` in a label drawn from `top_left`, and its rectangle.
    pub fn cell_at(&self, pointer: Pos2, top_left: Pos2, label_size: f32) -> Option<(&Cell, Rect)> {
        self.lines().enumerate().find_map(|(line, cells)| {
            cells.iter().map(|cell| (cell, cell_rect(cell, line, top_left, label_size))).find(|(_, rect)| rect.contains(pointer))
        })
    }

    /// Draws the first `line_count` lines from `top_left`.
    pub fn paint(&self, canvas: &mut Canvas, ink: &Ink, top_left: Pos2, line_count: usize) {
        let Ink { theme, of_state, look, label_size } = *ink;
        let em = label_size / DRAWN_SIZE;
        let advance = font::ADVANCE_EM * label_size;
        for (line, cells) in self.lines().take(line_count).enumerate() {
            let line_start = top_left + vec2(PADDING_X, FIRST_BASELINE + LINE_HEIGHT * line as f32) * em;
            for cell in cells {
                let baseline = line_start + vec2(cell.column as f32 * advance, 0.0);
                let own_color = cell.color.in_theme(theme, of_state);
                let color = match look {
                    Look::Plain => own_color,
                    Look::Conflict => theme.conflict_text,
                    Look::Filled => {
                        if cell.color != FieldColor::OfState {
                            // a coloured text would be lost on the fill
                            canvas.rect(cell_rect(cell, line, top_left, label_size), own_color, Stroke::NONE);
                        }
                        theme.filled_label_text
                    }
                };
                if let Some(arrow) = cell.arrow {
                    let tip = baseline + vec2(advance / 2.0, if arrow == ClimbArrow::Up { -7.2 } else { -1.3 } * em);
                    let base = if arrow == ClimbArrow::Up { 5.1 } else { -5.1 } * em;
                    canvas.triangle([tip, tip + vec2(-3.0 * em, base), tip + vec2(3.0 * em, base)], color);
                } else {
                    canvas.text(baseline, self.text(cell), label_size, cell.is_bold, color);
                }
            }
        }
    }
}

/// How a label stands out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    Plain,
    /// Under the mouse: on the colour of its state.
    Filled,
    Conflict,
}

#[derive(Clone, Copy)]
pub struct Ink<'a> {
    pub theme: &'a Theme,
    pub of_state: Color32,
    pub look: Look,
    /// Height of an em, in points.
    pub label_size: f32,
}

/// The mock-ups' labels have this size; the measures below are theirs.
const DRAWN_SIZE: f32 = 12.5;
const LINE_HEIGHT: f32 = 16.0;
const FIRST_BASELINE: f32 = 14.8;
const PADDING_X: f32 = 4.0;
const PADDING_Y: f32 = 3.0;

fn box_size(columns: usize, line_count: usize, label_size: f32) -> Vec2 {
    let em = label_size / DRAWN_SIZE;
    vec2(columns as f32 * font::ADVANCE_EM * label_size + 2.0 * PADDING_X * em, (line_count as f32 * LINE_HEIGHT + 2.0 * PADDING_Y) * em)
}

/// The rectangle of a cell on the line `line` of a label drawn from `top_left`.
pub fn cell_rect(cell: &Cell, line: usize, top_left: Pos2, label_size: f32) -> Rect {
    let em = label_size / DRAWN_SIZE;
    let advance = font::ADVANCE_EM * label_size;
    let baseline = top_left + vec2(PADDING_X * em + cell.column as f32 * advance, (FIRST_BASELINE + LINE_HEIGHT * line as f32) * em);
    Rect::from_min_size(baseline + vec2(-2.0, -11.0) * em, vec2(cell.columns as f32 * advance + 4.0 * em, 14.4 * em))
}

pub fn compose(profile: &LabelProfile, contact: &Contact, size: LabelSize, context: &LabelContext) -> Composed {
    let mut composed = Composed::default();
    compose_lines(&mut composed, profile.style(LabelKind::of(contact, profile.symbols)).lines(size), contact, context);
    composed
}

/// Fills `composed` again. A field without anything to say leaves no hole, and a line without fields no blank.
pub fn compose_lines(composed: &mut Composed, lines: &[Line], contact: &Contact, context: &LabelContext) {
    composed.text.clear();
    composed.cells.clear();
    composed.line_ends.clear();
    (composed.columns, composed.alternates) = (0, false);
    for (style_line, line) in lines.iter().enumerate() {
        let first_cell = composed.cells.len();
        let mut column = 0;
        for (style_field, field) in line.iter().enumerate() {
            let Some(mut cell) = compose_field(composed, field, contact, context) else { continue };
            // the arrow belongs to the level before it
            let is_attached = column == 0 || cell.arrow.is_some();
            (cell.style_line, cell.style_field, cell.column) = (style_line, style_field, column + usize::from(!is_attached));
            column = cell.column + cell.columns;
            composed.cells.push(cell);
        }
        if composed.cells.len() > first_cell {
            composed.line_ends.push(composed.cells.len());
            composed.columns = composed.columns.max(column);
        }
    }
}

fn compose_field(composed: &mut Composed, field: &Field, contact: &Contact, context: &LabelContext) -> Option<Cell> {
    if !field.visible.holds(field.shows, contact) {
        return None;
    }
    let Composed { text, alternates, .. } = composed;
    let mut shows = field.shows;
    let mut start = text.len();
    write_field(text, field, contact, context);
    let mut end = text.len();
    let mut columns = text[start..end].chars().count();
    if let Some(other) = field.alternates_with {
        write_value(text, other, field.format, contact, context);
        if text.len() > end {
            // the longest of the two decides, so that the label does not breathe
            columns = columns.max(text[end..].chars().count());
            if end == start || context.shows_alternate {
                (shows, start, end) = (other, end, text.len());
            }
            *alternates = true;
        }
    }
    let arrow = if shows == FieldKind::ClimbArrow { ClimbArrow::of(contact) } else { None };
    if arrow.is_some() {
        columns = 1;
    } else if start == end {
        return None;
    }
    if field.width > 0 {
        columns = field.width as usize;
        end = text[start..end].char_indices().nth(columns).map_or(end, |(cut, _)| start + cut);
    }
    let color = field.rules.iter().find(|rule| rule.when.holds(contact, context.time_s)).map_or(field.color, |rule| rule.color);
    // a plugin says how much its words matter
    let color = match shows {
        FieldKind::OfPlugin(its) if color == FieldColor::OfState => context.of_plugin(its, contact).map_or(color, |(_, color)| *color),
        _ => color,
    };
    Some(Cell { style_line: 0, style_field: 0, shows, clicks: field.clicks, column: 0, columns, arrow, color, is_bold: field.is_bold, start, end })
}

fn write_field(text: &mut String, field: &Field, contact: &Contact, context: &LabelContext) {
    let start = text.len();
    text.push_str(&field.prefix);
    let after_prefix = text.len();
    write_value(text, field.shows, field.format, contact, context);
    if text.len() == after_prefix {
        text.truncate(start);
        let is_lost = field.shows.is_measured() && contact.track.coasting_s.is_some();
        // who has no plan leaves the sector at no agreed level
        let is_meaningless = field.shows == FieldKind::ExitLevel && contact.plan.is_none();
        if field.visible == Visible::Always && !is_lost && !is_meaningless {
            text.push_str(field.shows.placeholder());
        }
    }
}

fn put(text: &mut String, arguments: Arguments) {
    // writing to a String does not fail
    let _ = text.write_fmt(arguments);
}

/// Writes nothing when the contact does not hold the value.
fn write_value(text: &mut String, kind: FieldKind, format: Format, contact: &Contact, context: &LabelContext) {
    let Contact { track, plan, work } = contact;
    if kind.is_measured() && track.coasting_s.is_some() {
        return;
    }
    let speed_mps = || distance_m([0.0, 0.0], track.velocity_mps);
    match kind {
        FieldKind::Callsign => write_name(text, contact),
        FieldKind::NextSector => {
            let planned = || plan.as_ref().map(|plan| plan.next_sector.as_str());
            let handover = &work.handover;
            match &handover.offer {
                // offered to a neighbour, or by one
                Some(offer) if work.state == ControlState::Assumed => put(text, format_args!("»{}", offer.to)),
                Some(_) if work.state == ControlState::Announced => put(text, format_args!("{}»", handover.holder.as_deref().unwrap_or_default())),
                _ => text.push_str(work.transferred_to.as_deref().or_else(planned).unwrap_or_default()),
            }
        }
        FieldKind::Level => write_level(text, track.flight_level(), format),
        FieldKind::ClimbArrow => {}
        FieldKind::ClearedLevel => write_level(text, work.cleared_level.map(i32::from), format),
        FieldKind::ExitLevel => write_level(text, exit_level_shown(contact).map(i32::from), format),
        FieldKind::ExitPoint => text.push_str(contact.next_point().unwrap_or_default()),
        FieldKind::GroundSpeed => {
            if track.has_velocity {
                write_speed(text, speed_mps() / MPS_PER_KNOT, format, kind);
            }
        }
        FieldKind::AssignedHeading => {
            if let Some(heading) = work.heading {
                put(text, format_args!("{heading:03}"));
            }
        }
        FieldKind::AssignedSpeed => {
            if let Some(speed) = work.speed {
                write_speed(text, f64::from(speed), format, kind);
            }
        }
        FieldKind::Type => text.push_str(plan.as_ref().map_or("", |plan| plan.short_type.as_str())),
        FieldKind::Squawk => {
            if let Some(code) = track.code {
                put(text, format_args!("{code:04}"));
            }
        }
        FieldKind::Wake => text.push_str(plan.as_ref().map_or("", |plan| plan.wake.as_str())),
        FieldKind::FlightSize => {
            // one aircraft is what everybody expects
            if let Some(plan) = plan.as_ref().filter(|plan| plan.aircraft_count > 1) {
                put(text, format_args!("x{}", plan.aircraft_count));
            }
        }
        FieldKind::ClimbRate => {
            if let Some(climb_fpm) = track.climb_fpm {
                put(text, format_args!("{:+03}", (climb_fpm / 100.0).round() as i32));
            }
        }
        FieldKind::MagneticHeading => {
            if track.has_velocity {
                write_bearing(text, bearing_deg([0.0, 0.0], track.velocity_mps) - context.variation_deg);
            }
        }
        FieldKind::Bullseye => {
            if let Some(bullseye) = context.bullseye {
                write_bearing(text, bearing_deg(bullseye, track.position) - context.variation_deg);
                put(text, format_args!("/{:.0}", distance_nm(bullseye, track.position)));
            }
        }
        // only the crew knows it, and nothing carries it to the controller yet
        FieldKind::FuelState => {}
        FieldKind::FreeText => text.push_str(work.note.as_deref().unwrap_or_default()),
        FieldKind::TimeToPoint => {
            let point = contact.next_point().and_then(|name| context.chart.point(name));
            if let Some(point) = point.filter(|_| track.has_velocity && speed_mps() > 20.0) {
                put(text, format_args!("{:.0}min", distance_m(track.position, point) / speed_mps() / 60.0));
            }
        }
        FieldKind::RadarSource => {
            text.push_str(match track.source {
                Source::Echo => "P",
                Source::Transponder => "S",
                Source::Both => "PS",
            });
            if track.seen_by.len() > 1 {
                put(text, format_args!("/{}", track.seen_by.len()));
            }
        }
        FieldKind::Alert => {
            let emergency = emergency(contact).unwrap_or_default();
            text.push_str(emergency);
            if let Some(coasting_s) = track.coasting_s {
                put(text, format_args!("{}CST {coasting_s:.0}s", if emergency.is_empty() { "" } else { " " }));
            }
        }
        FieldKind::Mode4 => {
            if track.is_friend {
                text.push_str(MODE_4);
            }
        }
        FieldKind::IdentityBasis => write_basis(text, contact, context),
        FieldKind::DeclaredCount => {
            if let Some(count) = work.declared_count {
                put(text, format_args!("x{count}"));
            }
        }
        FieldKind::DeclaredType => text.push_str(work.declared_type.as_deref().unwrap_or_default()),
        FieldKind::OfPlugin(field) => text.push_str(context.of_plugin(field, contact).map_or("", |(text, _)| text)),
    }
}

const MODE_4: &str = "M4";

/// "SA 09:41", "M4", "PLAN", or "HAND" for a plan that a controller gave to the echo; then what says a friend when the controller does not.
fn write_basis(text: &mut String, contact: &Contact, context: &LabelContext) {
    let written = |basis| match basis {
        Basis::Nothing | Basis::Declared => "",
        Basis::Mode4 => MODE_4,
        Basis::PlanByCode => "PLAN",
        Basis::PlanByHand => "HAND",
    };
    let known = identity::known(contact);
    text.push_str(written(known.basis));
    if let Some(declaration) = contact.work.declaration.as_ref().filter(|_| known.basis == Basis::Declared) {
        let minute = ((context.day_start_s + declaration.time_s) / 60.0).floor().rem_euclid(1440.0) as u32;
        put(text, format_args!("{}{}{:02}:{:02}", declaration.author, if declaration.author.is_empty() { "" } else { " " }, minute / 60, minute % 60));
    }
    if let Some(friend) = known.contradicted_by {
        put(text, format_args!(" {}", written(friend)));
    }
}

fn is_contradicted(contact: &Contact) -> bool {
    identity::known(contact).contradicted_by.is_some()
}

/// As `Contact::name`, without allocating.
fn write_name(text: &mut String, contact: &Contact) {
    match (&contact.plan, &contact.work.name) {
        (Some(plan), _) => text.push_str(&plan.callsign),
        (None, Some(name)) => text.push_str(name),
        (None, None) => put(text, format_args!("{}{}", if identity::of(contact) == Identity::Hostile { 'H' } else { 'P' }, contact.track.number)),
    }
}

/// `level`: hundreds of feet.
fn write_level(text: &mut String, level: Option<i32>, format: Format) {
    let Some(level) = level.map(|level| level.max(0)) else { return };
    // the three levels are counted the same way
    let scale = format.scale.of(FieldKind::Level);
    let [before, after] = if format.has_unit { scale.letters() } else { ["", ""] };
    match scale {
        Scale::ThousandsOfFeet => put(text, format_args!("{before}{:02}{after}", (level + 5) / 10)),
        _ => put(text, format_args!("{before}{level:03}{after}")),
    }
}

fn write_speed(text: &mut String, speed_kt: f64, format: Format, kind: FieldKind) {
    let scale = format.scale.of(kind);
    let [before, after] = if format.has_unit { scale.letters() } else { ["", ""] };
    match scale {
        Scale::TensOfKnots => put(text, format_args!("{before}{:02.0}{after}", speed_kt / 10.0)),
        _ => put(text, format_args!("{before}{speed_kt:.0}{after}")),
    }
}

fn write_bearing(text: &mut String, bearing_deg: f64) {
    // north is said 360, never 000
    let bearing = bearing_deg.round().rem_euclid(360.0) as u32;
    put(text, format_args!("{:03}", if bearing == 0 { 360 } else { bearing }));
}

/// Without allocating, unlike comparing with `Contact::subject`.
pub fn is_about(subject: &Subject, contact: &Contact) -> bool {
    match (subject, &contact.plan) {
        (Subject::Callsign(callsign), Some(plan)) => *callsign == plan.callsign,
        (Subject::Track(number), None) => *number == contact.track.number,
        _ => false,
    }
}

/// Before a flight enters, the level that matters is the one it comes at.
fn exit_level_shown(contact: &Contact) -> Option<u16> {
    let asked = contact.work.ask.as_ref().map(|ask| ask.level);
    let entry_level = contact.plan.as_ref().and_then(|plan| plan.entry_level).filter(|_| contact.work.state == ControlState::Announced);
    asked.or(contact.work.exit_level).or(entry_level).or_else(|| contact.exit_level())
}

fn is_exit_level_discussed(contact: &Contact) -> bool {
    let work = &contact.work;
    work.ask.is_some() || work.exit_level.is_some_and(|level| work.cleared_level != Some(level))
}

fn differs_from_level(level: Option<u16>, contact: &Contact) -> bool {
    level.is_some_and(|level| contact.track.flight_level().is_none_or(|now| (i32::from(level) - now).abs() > LEVEL_TOLERANCE))
}

fn is_on_the_way_to_cleared_level(contact: &Contact) -> bool {
    match (contact.work.cleared_level, contact.track.flight_level(), ClimbArrow::of(contact)) {
        (Some(cleared), Some(now), Some(arrow)) => (i32::from(cleared) > now) == (arrow == ClimbArrow::Up),
        _ => false,
    }
}

fn emergency(contact: &Contact) -> Option<&'static str> {
    match contact.track.code? {
        7500 => Some("HIJ"),
        7600 => Some("RDO"),
        7700 => Some("EMG"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use picture::{FlightPlan, Track, Work};
    use std::sync::Arc;

    fn contact(state: ControlState, level: Option<u16>, climb_fpm: f64, tens_of_knots: u32) -> Contact {
        let track = Track {
            number: 4041,
            velocity_mps: [tens_of_knots as f64 * 10.0 * MPS_PER_KNOT, 0.0],
            has_velocity: true,
            altitude_ft: level.map(|level| level as f64 * 100.0),
            climb_fpm: Some(climb_fpm),
            ..Track::default()
        };
        Contact { track, work: Work { state, ..Work::default() }, plan: None }
    }

    fn planned(callsign: &str, next_sector: &str, exit_point: &str, exit_level: Option<u16>, contact: Contact) -> Contact {
        let plan = FlightPlan {
            callsign: callsign.into(),
            next_sector: next_sector.into(),
            exit_point: exit_point.into(),
            exit_level,
            short_type: "F16C".into(),
            ..FlightPlan::default()
        };
        Contact { plan: Some(Arc::new(plan)), ..contact }
    }

    fn declared(identity: Identity, contact: Contact) -> Contact {
        // 09:41:50, for a recording that starts at midnight
        let declaration = picture::identity::Declaration { identity, author: "SA".into(), time_s: 34_910.0 };
        Contact { work: Work { declaration: Some(declaration), ..contact.work }, ..contact }
    }

    fn written(profile: &LabelProfile, contact: &Contact, size: LabelSize, shows_alternate: bool) -> Vec<String> {
        let context = LabelContext { time_s: 300.0, variation_deg: 6.0, day_start_s: 0.0, bullseye: Some([0.0, 0.0]), chart: &Chart::default(), shows_alternate, plugin_texts: &PluginTexts::new() };
        let composed = compose(profile, contact, size, &context);
        let line = |cells: &[Cell]| {
            let mut line = String::new();
            for cell in cells {
                line.push_str(&" ".repeat(cell.column - line.chars().count()));
                line.push_str(match cell.arrow {
                    Some(ClimbArrow::Up) => "^",
                    Some(ClimbArrow::Down) => "v",
                    None => composed.text(cell),
                });
            }
            line
        };
        composed.lines().map(line).collect()
    }

    fn night(contact: &Contact, size: LabelSize) -> Vec<String> {
        written(&LabelProfile::night(), contact, size, false)
    }

    use ControlState::*;
    use LabelSize::{Extended, Normal};

    #[test]
    fn night_writes_the_labels_of_the_mock_up() {
        let mut enfield = planned("ENFLD11", "KC", "KTS", Some(220), contact(Assumed, Some(180), 0.0, 43));
        enfield.work.cleared_level = Some(180);
        assert_eq!(night(&enfield, Normal), ["ENFLD11 KC", "180 KTS 43"]);
        assert_eq!(night(&enfield, Extended), ["ENFLD11 KC", "180 KTS 43", "180 220 F16C", "ahdg asp"]);

        let mut uzi = planned("UZI31", "TW", "ILS07", None, contact(Assumed, Some(43), -900.0, 21));
        (uzi.work.cleared_level, uzi.work.speed) = (Some(30), Some(180));
        assert_eq!(night(&uzi, Normal), ["UZI31 TW", "043v ILS07 21", "030", "S180"]);

        let mut colt = planned("COLT21", "KB", "OSTIR", Some(60), contact(Assumed, Some(96), -1500.0, 34));
        (colt.work.cleared_level, colt.work.heading) = (Some(60), Some(120));
        assert_eq!(night(&colt, Normal), ["COLT21 KB", "096v OSTIR 34", "060", "H120"]);

        let mut pontiac = planned("PONTC21", "KS", "DELVO", Some(180), contact(Announced, Some(220), -800.0, 45));
        assert_eq!(night(&pontiac, Normal), ["PONTC21 KS", "220v DELVO 45", "180"]);
        pontiac.track.altitude_ft = Some(18000.0);
        assert_eq!(night(&pontiac, Normal).len(), 2);

        assert_eq!(night(&planned("SPRFD31", "KN", "BANSA", None, contact(Concerned, Some(120), 700.0, 33)), Normal), ["SPRFD31 KN", "120^ BANSA 33"]);
        assert_eq!(night(&planned("RAVEN71", "TW", "", None, contact(NotConcerned, Some(15), 0.0, 9)), Normal), ["RAVEN71 TW", "015"]);
        assert_eq!(night(&declared(Identity::Hostile, contact(NotConcerned, Some(240), 0.0, 48)), Normal), ["H4041", "240 48"]);
        assert_eq!(night(&contact(NotConcerned, None, 0.0, 30), Normal), ["P4041", "--- 30"]);
    }

    #[test]
    fn a_coasting_track_says_only_since_when() {
        let mut sting = contact(NotConcerned, Some(100), 0.0, 40);
        sting.track.coasting_s = Some(22.0);
        sting.work.name = Some("STING61".into());
        assert_eq!(night(&sting, Normal), ["STING61", "CST 22s"]);
        let context = LabelContext { time_s: 0.0, variation_deg: 0.0, day_start_s: 0.0, bullseye: None, chart: &Chart::default(), shows_alternate: false, plugin_texts: &PluginTexts::new() };
        assert_eq!(compose(&LabelProfile::night(), &sting, Normal, &context).line(1)[0].color, FieldColor::Yellow);
    }

    #[test]
    fn air_defence_says_who_calls_it_hostile_and_what_contradicts_them() {
        let write = |contact: &Contact, size| written(&LabelProfile::air_defence(), contact, size, false);
        let mut foe = declared(Identity::Hostile, contact(NotConcerned, Some(240), 0.0, 48));
        (foe.work.declared_count, foe.work.declared_type) = (Some(2), Some("SU27".into()));
        assert_eq!(write(&foe, Normal), ["H4041 x2", "240 48"]);
        assert!(write(&foe, Extended).contains(&"SA 09:41".to_string()) && write(&foe, Extended).iter().any(|line| line.starts_with("SU27")));
        foe.track.is_friend = true;
        assert_eq!(write(&foe, Normal), ["H4041 x2", "240 48", "SA 09:41 M4"]);
        // the same echo without a word from anybody is a friend
        foe.work = Work::default();
        assert_eq!((write(&foe, Normal), LabelKind::of(&foe, SymbolSet::Identity)), (vec!["P4041".to_string(), "240 48".into()], LabelKind::Friend));
        assert!(write(&foe, Extended).iter().any(|line| line.contains("M4")));
    }

    /// Every kind that a profile can meet has a label of its own.
    #[test]
    fn built_in_profiles_have_their_kinds() {
        for profile in LabelProfile::built_in() {
            for kind in LabelKind::in_the_air(profile.symbols).iter().chain(&LabelKind::ON_THE_GROUND) {
                assert!(profile.styles.iter().any(|style| style.kind == *kind), "{} {kind:?}", profile.name);
            }
        }
    }

    /// Rule 1: an echo has no altitude, name, type or code, and its label says none, whatever the profile and the size.
    #[test]
    fn an_echo_stays_an_echo() {
        let mut echo = contact(NotConcerned, None, 0.0, 30);
        (echo.track.has_velocity, echo.track.climb_fpm) = (false, None);
        for profile in LabelProfile::built_in() {
            for size in LabelSize::ALL {
                for line in written(&profile, &echo, size, false) {
                    assert!(["P4041", "---", "P", "354/0"].contains(&line.as_str()), "{line}");
                }
            }
        }
    }

    #[test]
    fn an_asked_exit_level_is_pink_beside_the_cleared_one() {
        let mut dodge = planned("DODGE11", "KB", "KBL", Some(140), contact(Assumed, Some(140), 0.0, 38));
        dodge.work.cleared_level = Some(140);
        assert_eq!(night(&dodge, Normal).len(), 2);
        dodge.work.ask = Some(picture::flight::Ask { sector: "KC".into(), level: 110, since_s: 280.0 });
        assert_eq!(night(&dodge, Normal)[2], "140 110");
        let context = LabelContext { time_s: 300.0, variation_deg: 0.0, day_start_s: 0.0, bullseye: None, chart: &Chart::default(), shows_alternate: false, plugin_texts: &PluginTexts::new() };
        let composed = compose(&LabelProfile::night(), &dodge, Normal, &context);
        assert_eq!(composed.line(2)[1].color, FieldColor::Pink);
        let (cell, rect) = composed.cell_at(Pos2::new(40.0, 42.0), Pos2::ZERO, 12.5).unwrap();
        assert!(cell.shows == FieldKind::ExitLevel && cell.clicks.left == ClickAction::AskNextSector && rect.contains(Pos2::new(40.0, 42.0)));
    }

    #[test]
    fn a_forgotten_clearance_turns_yellow() {
        let mut herky = planned("HERKY51", "SU", "RIKSO", Some(180), contact(Assumed, Some(140), 0.0, 27));
        (herky.work.cleared_level, herky.work.cleared_level_since_s) = (Some(160), 203.0);
        let rule = Condition::NotReachedAfter60s;
        assert!(rule.holds(&herky, 300.0) && !rule.holds(&herky, 250.0));
        herky.track.climb_fpm = Some(800.0);
        assert!(!rule.holds(&herky, 300.0));
        herky.track.climb_fpm = Some(-800.0);
        assert!(rule.holds(&herky, 300.0));
    }

    #[test]
    fn levels_and_speeds_are_counted_as_asked() {
        let mut flight = planned("ENFLD11", "KC", "KTS", None, contact(Assumed, Some(176), 0.0, 43));
        (flight.work.cleared_level, flight.work.speed) = (Some(40), Some(250));
        let write = |scales: [Scale; 2], has_unit: bool| {
            let field = |shows, scale| Field { format: Format { scale, has_unit }, ..Field::new(shows) };
            let mut profile = LabelProfile::night();
            let [level, speed] = scales;
            profile.style_mut(LabelKind::Assumed).normal =
                vec![vec![field(FieldKind::Level, level), field(FieldKind::ClearedLevel, level)], vec![field(FieldKind::GroundSpeed, speed), field(FieldKind::AssignedSpeed, speed)]];
            written(&profile, &flight, Normal, false)
        };
        assert_eq!(write([Scale::Usual; 2], false), ["176 040", "43 250"]);
        assert_eq!(write([Scale::ThousandsOfFeet, Scale::Knots], false), ["18 04", "430 250"]);
        assert_eq!(write([Scale::HundredsOfFeet, Scale::TensOfKnots], true), ["F176 F040", "N43 N25"]);
        assert_eq!(write([Scale::ThousandsOfFeet, Scale::Knots], true), ["18K 04K", "N430 N250"]);
        // what a field showed before leaves nothing to the next one
        assert_eq!((Scale::Knots.of(FieldKind::Level), Scale::Knots.of(FieldKind::Callsign)), (Scale::HundredsOfFeet, Scale::Usual));
    }

    #[test]
    fn an_assumed_echo_has_no_exit_level_to_give() {
        assert_eq!(night(&contact(Assumed, None, 0.0, 30), Extended), ["P4041", "--- 30", "cfl", "ahdg asp"]);
    }

    #[test]
    fn a_contradicted_word_is_shown_with_both_sources() {
        let mut friend = declared(Identity::Hostile, contact(NotConcerned, Some(180), 0.0, 43));
        assert_eq!(night(&friend, Normal), ["H4041", "180 43"]);
        friend.track.is_friend = true;
        assert_eq!(night(&friend, Normal), ["H4041", "180 43", "SA 09:41 M4"]);
    }

    #[test]
    fn american_labels_alternate_without_changing_size() {
        let profile = LabelProfile::american_terminal();
        let flight = planned("CHEVY41", "KN", "LANOR", None, contact(Announced, Some(210), 0.0, 41));
        assert_eq!(written(&profile, &flight, Normal, false), ["CHEVY41", "210   41"]);
        assert_eq!(written(&profile, &flight, Normal, true), ["CHEVY41", "LANOR F16C"]);
    }

    #[test]
    fn the_width_of_a_field_is_fixed_and_cuts() {
        let mut flight = contact(Concerned, Some(210), 0.0, 41);
        flight.work.note = Some("low fuel".into());
        let mut profile = LabelProfile::night();
        let note = Field { width: 3, ..Field::new(FieldKind::FreeText) };
        profile.style_mut(LabelKind::Concerned).normal = vec![vec![note, Field::new(FieldKind::Level)], vec![Field::new(FieldKind::FuelState)]];
        assert_eq!(written(&profile, &flight, Normal, false), ["low 210"]);
    }

    #[test]
    fn a_field_of_a_plugin_is_written_in_its_colour_and_kept_without_it() {
        let field = PluginField::new("watch/deviation", Some("Deviation"));
        let line = vec![Field::new(FieldKind::OfPlugin(field))];
        assert_eq!((PluginField::new("watch/deviation", None), line[0].shows.label()), (field, "Deviation"));
        let contact = Contact { track: picture::Track { number: 7, ..Default::default() }, ..Contact::default() };
        let texts = PluginTexts::from([(field, HashMap::from([(7, ("+4".to_string(), FieldColor::Red))]))]);
        let context = LabelContext { time_s: 0.0, variation_deg: 0.0, day_start_s: 0.0, bullseye: None, chart: &Chart::default(), shows_alternate: false, plugin_texts: &texts };
        let mut composed = Composed::default();
        compose_lines(&mut composed, &[line.clone()], &contact, &context);
        let cell = composed.line(0)[0];
        assert_eq!((composed.text(&cell), cell.color), ("+4", FieldColor::Red));
        // the plugin is away: no hole
        compose_lines(&mut composed, &[line], &contact, &LabelContext { plugin_texts: &PluginTexts::new(), ..context });
        assert_eq!(composed.line_count(), 0);
    }
}
