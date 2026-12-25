//! Flight plans, and what controllers did with them. The state of a flight is the sum of the commands given until now: jumping in a
//! recording therefore gives the same state as playing it, and Debrief reads the same list.

use crate::identity::{self, Declaration, Identity};
use crate::{Picture, Track};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

/// Known before the flight, from the mission or typed by a controller; never from the simulator's truth.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FlightPlan {
    /// "ENFLD11".
    pub callsign: String,
    /// Said on the radio: "Enfield 1-1".
    pub spoken: String,
    /// "F16C" in a label.
    pub short_type: String,
    /// "F-16C".
    pub aircraft_type: String,
    pub aircraft_count: u8,
    /// L, M or H.
    pub wake: String,
    pub code: Option<u16>,
    pub is_friend: bool,
    pub from: String,
    pub to: String,
    pub entry_point: String,
    /// Seconds of the day.
    pub entry_time_s: Option<u32>,
    /// Hundreds of feet.
    pub entry_level: Option<u16>,
    /// Codes of sectors.
    pub previous_sector: String,
    pub next_sector: String,
    pub exit_point: String,
    pub exit_level: Option<u16>,
    pub approach: Approach,
}

/// Who works on the flight; it decides the colour (PLAN.md, 5). What the aircraft is, is another matter: `identity`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub enum ControlState {
    /// Also an unknown echo.
    #[default]
    NotConcerned,
    /// Will enter the sector.
    Announced,
    /// The controller has it on the frequency.
    Assumed,
    /// Was transferred, or passes close: still of interest.
    Concerned,
}

/// Whom a command is about: a flight by its callsign, an echo without a plan by its track.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Subject {
    Callsign(String),
    Track(u32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum BreakSide {
    Left,
    Right,
}

/// How a flight comes to its runway.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Approach {
    /// Down the final, by ILS, talkdown or in sight.
    #[default]
    Straight,
    /// The military overhead: along the axis at pattern altitude, a hard turn over the runway, downwind, then a turn to a short final.
    Break(BreakSide),
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Order {
    Approach(Approach),
    Announce,
    Assume,
    /// To the sector with this code.
    Transfer(String),
    /// Seen, not controlled.
    Concern,
    Release,
    /// Hundreds of feet.
    Level(u16),
    /// Magnetic degrees; none: own navigation.
    Heading(Option<u16>),
    /// Knots; none: free.
    Speed(Option<u16>),
    /// A point of the chart.
    Direct(String),
    /// Exit level agreed with the next sector.
    ExitLevel(u16),
    /// The sector with this code asks for this exit level.
    Ask { sector: String, level: u16 },
    AcceptAsk,
    RefuseAsk,
    /// `by`: the position of the controller who says it. `Pending` takes back what was said.
    Declare { identity: Identity, by: String },
    // The next four are only read, from files written before `Declare`.
    DeclareHostile,
    DeclareFriend,
    DeclareUnknown,
    DeclareNeutral,
    /// How many aircraft the controller believes there are; 0 takes it back.
    DeclareCount(u8),
    /// "SU27"; empty, it is taken back.
    DeclareType(String),
    /// The controller says that this echo flies the plan with this callsign. Given to a track, and lost with it.
    MatchPlan(String),
    UnmatchPlan,
    /// Name given by a controller to an echo.
    Name(String),
    Note(String),
}

impl Order {
    /// The program writes the author when it gives the order.
    pub fn declare(identity: Identity) -> Order {
        Order::Declare { identity, by: String::new() }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Command {
    /// Seconds since the start of the recording.
    pub time_s: f64,
    pub subject: Subject,
    pub order: Order,
}

/// What another sector asks and nobody answered yet: drawn in pink.
#[derive(Clone, PartialEq, Debug)]
pub struct Ask {
    pub sector: String,
    pub level: u16,
    pub since_s: f64,
}

/// What was done with one flight or echo.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Work {
    pub state: ControlState,
    pub cleared_level: Option<u16>,
    pub cleared_level_since_s: f64,
    pub heading: Option<u16>,
    pub speed: Option<u16>,
    pub direct: Option<String>,
    /// None until a controller chose: what the plan says then holds.
    pub approach: Option<Approach>,
    pub exit_level: Option<u16>,
    pub transferred_to: Option<String>,
    pub ask: Option<Ask>,
    pub name: Option<String>,
    pub note: Option<String>,
    /// What a controller said it is, and who.
    pub declaration: Option<Declaration>,
    /// Said by a controller, never counted by a radar.
    pub declared_count: Option<u8>,
    pub declared_type: Option<String>,
    /// Callsign of the plan that a controller gave to this echo: no code says so.
    pub plan_by_hand: Option<String>,
}

impl Work {
    fn apply(&mut self, command: &Command) {
        match command.order.clone() {
            Order::Approach(approach) => self.approach = Some(approach),
            Order::Announce => self.state = ControlState::Announced,
            Order::Assume => {
                self.state = ControlState::Assumed;
                self.transferred_to = None;
            }
            Order::Transfer(sector) => {
                self.state = ControlState::Concerned;
                self.transferred_to = Some(sector);
            }
            Order::Concern => self.state = ControlState::Concerned,
            Order::Release => self.state = ControlState::NotConcerned,
            Order::Level(level) => {
                self.cleared_level = Some(level);
                self.cleared_level_since_s = command.time_s;
            }
            Order::Heading(heading) => {
                self.heading = heading;
                // a heading ends the direct route, and a direct route the heading
                if heading.is_some() {
                    self.direct = None;
                }
            }
            Order::Speed(speed) => self.speed = speed,
            Order::Direct(point) => {
                self.direct = Some(point);
                self.heading = None;
            }
            Order::ExitLevel(level) => self.exit_level = Some(level),
            Order::Ask { sector, level } => self.ask = Some(Ask { sector, level, since_s: command.time_s }),
            Order::AcceptAsk => {
                if let Some(ask) = self.ask.take() {
                    self.exit_level = Some(ask.level);
                }
            }
            Order::RefuseAsk => self.ask = None,
            Order::Declare { identity, by } => self.declare(identity, by, command.time_s),
            Order::DeclareHostile => self.declare(Identity::Hostile, String::new(), command.time_s),
            Order::DeclareFriend => self.declare(Identity::Friend, String::new(), command.time_s),
            Order::DeclareNeutral => self.declare(Identity::Neutral, String::new(), command.time_s),
            Order::DeclareUnknown => self.declare(Identity::Unknown, String::new(), command.time_s),
            Order::DeclareCount(count) => self.declared_count = Some(count).filter(|&count| count > 0),
            Order::DeclareType(name) => self.declared_type = Some(name).filter(|name| !name.is_empty()),
            Order::MatchPlan(callsign) => self.plan_by_hand = Some(callsign),
            Order::UnmatchPlan => self.plan_by_hand = None,
            Order::Name(name) => self.name = Some(name).filter(|name| !name.is_empty()),
            Order::Note(note) => self.note = Some(note).filter(|note| !note.is_empty()),
        }
    }

    fn declare(&mut self, identity: Identity, author: String, time_s: f64) {
        self.declaration = (identity != Identity::Pending).then_some(Declaration { identity, author, time_s });
    }
}

/// Every command of the session, in time order.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Board {
    commands: Vec<Command>,
}

impl Board {
    pub fn new(mut commands: Vec<Command>) -> Board {
        commands.sort_by(|a, b| a.time_s.total_cmp(&b.time_s));
        Board { commands }
    }

    /// After those of the same second: the last word is the controller's.
    pub fn give(&mut self, command: Command) {
        let place = self.commands.partition_point(|earlier| earlier.time_s <= command.time_s);
        self.commands.insert(place, command);
    }

    pub fn until(&self, time_s: f64) -> &[Command] {
        &self.commands[..self.commands.partition_point(|command| command.time_s <= time_s)]
    }

    pub fn all(&self) -> &[Command] {
        &self.commands
    }

    pub fn works_at(&self, time_s: f64) -> HashMap<Subject, Work> {
        let mut works: HashMap<Subject, Work> = HashMap::new();
        for command in self.until(time_s) {
            // a flight is in one place: the last echo it was given to
            if let Order::MatchPlan(callsign) = &command.order {
                works.values_mut().filter(|work| work.plan_by_hand.as_ref() == Some(callsign)).for_each(|work| work.plan_by_hand = None);
            }
            works.entry(command.subject.clone()).or_default().apply(command);
        }
        works
    }
}

/// A track with all that a controller knows of it: what the scope draws and the panels show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contact {
    pub track: Track,
    /// Found by its transponder's code, or given by a controller (`is_matched_by_hand`).
    pub plan: Option<Arc<FlightPlan>>,
    pub work: Work,
}

impl Contact {
    pub fn subject(&self) -> Subject {
        match &self.plan {
            Some(plan) => Subject::Callsign(plan.callsign.clone()),
            None => Subject::Track(self.track.number),
        }
    }

    /// The plan is the word of a controller: no radar confirms it.
    pub fn is_matched_by_hand(&self) -> bool {
        self.plan.is_some() && self.work.plan_by_hand.is_some()
    }

    /// "ENFLD11"; for an echo "P4041", "H4033" once declared hostile, or the name a controller gave it.
    pub fn name(&self) -> String {
        if let Some(plan) = &self.plan {
            return plan.callsign.clone();
        }
        let letter = if identity::of(self) == Identity::Hostile { 'H' } else { 'P' };
        self.work.name.clone().unwrap_or_else(|| format!("{letter}{}", self.track.number))
    }

    /// The exit level: agreed, else planned.
    pub fn exit_level(&self) -> Option<u16> {
        self.work.exit_level.or_else(|| self.plan.as_ref().and_then(|plan| plan.exit_level))
    }

    /// How it comes to land: as told, else as planned.
    pub fn approach(&self) -> Approach {
        self.work.approach.or(self.plan.as_ref().map(|plan| plan.approach)).unwrap_or_default()
    }

    /// Where it is going now: a direct point, else the exit point of its plan.
    pub fn next_point(&self) -> Option<&str> {
        self.work.direct.as_deref().or_else(|| self.plan.as_ref().map(|plan| plan.exit_point.as_str())).filter(|name| !name.is_empty())
    }
}

/// Joins tracks, plans and work. A plan is matched to a track by its code, when one track alone answers with it and no other plan has it;
/// else to the track a controller gave it to. That word lasts as long as the track: the tracker never gives a number twice.
pub fn contacts(picture: &Picture, plans: &[Arc<FlightPlan>], works: &HashMap<Subject, Work>) -> Vec<Contact> {
    let mut plan_of_code: HashMap<u16, Option<&Arc<FlightPlan>>> = HashMap::new();
    for plan in plans {
        // two plans with the same code: it does not say which one flies
        let Some(code) = plan.code else { continue };
        plan_of_code.entry(code).and_modify(|only| *only = None).or_insert(Some(plan));
    }
    let only_plan_of = |code: u16| plan_of_code.get(&code).copied().flatten();
    let mut tracks_with_code: HashMap<u16, u32> = HashMap::new();
    for code in picture.tracks.iter().filter_map(|track| track.code) {
        *tracks_with_code.entry(code).or_default() += 1;
    }
    let is_alone_with = |code: u16| tracks_with_code.get(&code) == Some(&1);
    // the tracker may have joined two tracks: what was said of the other one still holds
    let said_of = |track: &Track| std::iter::once(&track.number).chain(&track.former_numbers).find_map(|&number| works.get(&Subject::Track(number)));
    let given_by_hand = |track: &Track| {
        let callsign = said_of(track)?.plan_by_hand.as_ref()?;
        let plan = plans.iter().find(|plan| plan.callsign == *callsign)?;
        // the transponder has the last word
        let is_found_by_code = plan.code.is_some_and(|code| is_alone_with(code) && only_plan_of(code).is_some_and(|only| Arc::ptr_eq(only, plan)));
        (!is_found_by_code).then_some(plan)
    };
    let contact = |track: &Track| {
        let by_code = track.code.filter(|&code| is_alone_with(code)).and_then(only_plan_of);
        let by_hand = if by_code.is_none() { given_by_hand(track) } else { None };
        let mut contact = Contact { track: track.clone(), plan: by_code.or(by_hand).cloned(), work: Work::default() };
        let own = if contact.plan.is_some() { works.get(&contact.subject()) } else { said_of(track) };
        contact.work = own.cloned().unwrap_or_default();
        contact.work.plan_by_hand = by_hand.map(|plan| plan.callsign.clone());
        contact
    };
    picture.tracks.iter().map(contact).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(time_s: f64, order: Order) -> Command {
        Command { time_s, subject: Subject::Callsign("HERKY51".into()), order }
    }

    #[test]
    fn the_state_is_the_sum_of_the_commands_until_now() {
        let mut board = Board::new(vec![command(20.0, Order::Level(160)), command(10.0, Order::Assume)]);
        let state = |board: &Board, time_s| board.works_at(time_s).remove(&Subject::Callsign("HERKY51".into())).unwrap_or_default();
        assert_eq!((state(&board, 5.0).state, state(&board, 10.0).state), (ControlState::NotConcerned, ControlState::Assumed));
        assert_eq!((state(&board, 15.0).cleared_level, state(&board, 25.0).cleared_level), (None, Some(160)));
        board.give(command(22.0, Order::Ask { sector: "KC".into(), level: 110 }));
        board.give(command(24.0, Order::AcceptAsk));
        assert_eq!((state(&board, 23.0).ask.unwrap().level, state(&board, 23.0).exit_level), (110, None));
        assert_eq!((state(&board, 30.0).ask, state(&board, 30.0).exit_level), (None, Some(110)));
    }

    /// Hostile or not, a flight stays with whoever works on it.
    #[test]
    fn declaring_does_not_change_who_controls() {
        let board = Board::new(vec![command(1.0, Order::Assume), command(2.0, Order::Declare { identity: Identity::Hostile, by: "SA".into() }), command(3.0, Order::declare(Identity::Pending))]);
        let work = |time_s| board.works_at(time_s).into_values().next().unwrap();
        assert_eq!(work(2.0).declaration, Some(Declaration { identity: Identity::Hostile, author: "SA".into(), time_s: 2.0 }));
        assert_eq!((work(2.0).state, work(3.0).state, work(3.0).declaration), (ControlState::Assumed, ControlState::Assumed, None));
    }

    /// Files written before `Order::Declare` say the same as those written now.
    #[test]
    fn former_declarations_are_still_understood() {
        let former = [(Order::DeclareHostile, Identity::Hostile), (Order::DeclareFriend, Identity::Friend), (Order::DeclareNeutral, Identity::Neutral), (Order::DeclareUnknown, Identity::Unknown)];
        for (order, identity) in former {
            let work = |order| Board::new(vec![command(1.0, order)]).works_at(1.0);
            assert_eq!(work(order), work(Order::declare(identity)));
        }
    }

    #[test]
    fn a_heading_ends_the_direct_route() {
        let board = Board::new(vec![command(1.0, Order::Direct("KTS".into())), command(2.0, Order::Heading(Some(120)))]);
        let work = board.works_at(3.0).into_values().next().unwrap();
        assert_eq!((work.direct, work.heading), (None, Some(120)));
    }

    /// Two aircraft with the same code: neither may be given the name.
    #[test]
    fn a_plan_belongs_to_the_only_track_with_its_code() {
        let track = |number, code| Track { number, code, ..Track::default() };
        let plans = vec![Arc::new(FlightPlan { callsign: "ENFLD11".into(), code: Some(4201), ..FlightPlan::default() })];
        let names = |tracks: Vec<Track>| contacts(&Picture { tracks, ..Picture::default() }, &plans, &HashMap::new()).iter().map(Contact::name).collect::<Vec<_>>();
        assert_eq!(names(vec![track(1, Some(4201)), track(2, None)]), ["ENFLD11", "P2"]);
        assert_eq!(names(vec![track(1, Some(4201)), track(2, Some(4201))]), ["P1", "P2"]);
    }

    /// Two plans with the same code: the track that answers with it may be either.
    #[test]
    fn a_code_written_in_two_plans_names_nobody() {
        let plan = |callsign: &str| Arc::new(FlightPlan { callsign: callsign.into(), code: Some(4201), ..FlightPlan::default() });
        let plans = [plan("ENFLD11"), plan("DODGE11")];
        let picture = Picture { tracks: vec![Track { number: 1, code: Some(4201), ..Track::default() }], ..Picture::default() };
        assert_eq!(contacts(&picture, &plans, &HashMap::new())[0].plan, None);
        let board = Board::new(vec![Command { time_s: 1.0, subject: Subject::Track(1), order: Order::MatchPlan("DODGE11".into()) }]);
        assert_eq!(contacts(&picture, &plans, &board.works_at(1.0))[0].name(), "DODGE11");
    }

    #[test]
    fn a_plan_given_by_hand_lasts_as_long_as_its_track_and_yields_to_a_code() {
        let track = |number, code| Track { number, code, ..Track::default() };
        let plans = vec![Arc::new(FlightPlan { callsign: "ENFLD11".into(), code: Some(4201), ..FlightPlan::default() })];
        let order = |time_s, number, order| Command { time_s, subject: Subject::Track(number), order };
        let given = |time_s, number| order(time_s, number, Order::MatchPlan("ENFLD11".into()));
        let board = Board::new(vec![given(1.0, 1), given(2.0, 2), order(9.0, 2, Order::UnmatchPlan)]);
        let seen = |time_s, tracks: Vec<Track>| {
            let contacts = contacts(&Picture { tracks, ..Picture::default() }, &plans, &board.works_at(time_s));
            contacts.iter().map(|contact| (contact.name(), contact.is_matched_by_hand())).collect::<Vec<_>>()
        };
        let echo = |name: &str| (name.to_string(), false);
        let by_hand = ("ENFLD11".to_string(), true);
        assert_eq!(seen(1.0, vec![track(1, None), track(2, None)]), [by_hand.clone(), echo("P2")]);
        // given to another echo, then taken back
        assert_eq!(seen(2.0, vec![track(1, None), track(2, None)]), [echo("P1"), by_hand.clone()]);
        assert_eq!(seen(9.0, vec![track(2, None)]), [echo("P2")]);
        // the echo that comes after the loss is unknown again
        assert_eq!(seen(1.0, vec![track(3, None)]), [echo("P3")]);
        // which of two aircraft with the same code; and the code of one alone against the controller's word
        assert_eq!(seen(1.0, vec![track(1, Some(4201)), track(4, Some(4201))]), [by_hand, echo("P4")]);
        assert_eq!(seen(1.0, vec![track(1, None), track(4, Some(4201))]), [echo("P1"), echo("ENFLD11")]);
    }
}
