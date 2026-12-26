//! Flight plans, and what controllers did with them. The state of a flight is the sum of the commands given until now: jumping in a
//! recording therefore gives the same state as playing it, and Debrief reads the same list.

use crate::handover::{CheckIn, Handover, Offer, PointAnswer, PointOut, PositionCode, Refusal, Request};
use crate::identity::{self, Declaration, Identity};
use crate::{Picture, Track};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

/// The order inside a request. A request in a request in a request... has no meaning, and read from the network it would exhaust the stack.
fn one_deep<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Box<Order>, D::Error> {
    thread_local!(static IS_INSIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    if IS_INSIDE.replace(true) {
        return Err(serde::de::Error::custom("a request in a request"));
    }
    let order = Box::<Order>::deserialize(deserializer);
    IS_INSIDE.set(false);
    order
}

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
    // Between controllers who work together (`handover`), instead of `Assume`, `Transfer` and `Release`, which only know one of them.
    /// This position has it from now on: taken, or an offer that it accepts.
    Hold { by: PositionCode },
    LetGo,
    Offer { to: PositionCode },
    TakeBackOffer,
    RefuseOffer { by: PositionCode, word: String },
    PointOut { by: PositionCode, to: PositionCode },
    AnswerPointOut(PointAnswer),
    /// The point out was read, or is not needed any more.
    ForgetPointOut,
    /// `Ask` is what a neighbour asks in a recording: an exit level, and nothing else.
    RequestOf {
        by: PositionCode,
        to: PositionCode,
        #[serde(deserialize_with = "one_deep")]
        order: Box<Order>,
    },
    AcceptRequest,
    RefuseRequest,
    CheckIn(CheckIn),
    CheckOut,
    /// The pilot was heard on the frequency of who has the flight.
    HeardOnFrequency,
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

/// What the orders are about: an order replaces the ones before it on the same topic, and leaves the others.
#[derive(Clone, Copy)]
enum Topic {
    Control,
    Level,
    /// A heading ends the direct route, and a direct route the heading.
    Route,
    Speed,
    Approach,
    /// What is asked by a neighbour is settled by an exit level.
    Exit,
    Name,
    Note,
    Identity,
    Count,
    Type,
    Plan,
    PointOut,
    Request,
    Range,
}

pub const TOPICS: usize = Topic::Range as usize + 1;

impl Order {
    fn topic(&self) -> Topic {
        match self {
            Order::Announce | Order::Assume | Order::Transfer(_) | Order::Concern | Order::Release => Topic::Control,
            Order::Level(_) => Topic::Level,
            Order::Heading(_) | Order::Direct(_) => Topic::Route,
            Order::Speed(_) => Topic::Speed,
            Order::Approach(_) => Topic::Approach,
            Order::ExitLevel(_) | Order::Ask { .. } | Order::AcceptAsk | Order::RefuseAsk => Topic::Exit,
            Order::Declare { .. } | Order::DeclareHostile | Order::DeclareFriend | Order::DeclareUnknown | Order::DeclareNeutral => Topic::Identity,
            Order::DeclareCount(_) => Topic::Count,
            Order::DeclareType(_) => Topic::Type,
            Order::MatchPlan(_) | Order::UnmatchPlan => Topic::Plan,
            Order::Name(_) => Topic::Name,
            Order::Note(_) => Topic::Note,
            Order::Hold { .. } | Order::LetGo | Order::Offer { .. } | Order::TakeBackOffer | Order::RefuseOffer { .. } | Order::HeardOnFrequency => Topic::Control,
            Order::PointOut { .. } | Order::AnswerPointOut(_) | Order::ForgetPointOut => Topic::PointOut,
            Order::RequestOf { .. } | Order::AcceptRequest | Order::RefuseRequest => Topic::Request,
            Order::CheckIn(_) | Order::CheckOut => Topic::Range,
        }
    }

    /// One given after the other would change what it says.
    pub fn is_on_the_topic_of(&self, other: &Order) -> bool {
        self.topic() as usize == other.topic() as usize
    }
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
    /// Between controllers who work together; empty when one is alone.
    pub handover: Handover,
    /// Seconds of the last order on each topic, those that take something back included.
    pub last_order_s: [Option<f64>; TOPICS],
}

impl Work {
    fn apply(&mut self, command: &Command) {
        self.last_order_s[command.order.topic() as usize] = Some(command.time_s);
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
            Order::Hold { by } => self.handover.hold(by),
            Order::LetGo => self.handover.let_go(),
            Order::Offer { to } => (self.handover.offer, self.handover.refusal) = (Some(Offer { to, since_s: command.time_s }), None),
            Order::TakeBackOffer => self.handover.offer = None,
            Order::RefuseOffer { by, word } => (self.handover.offer, self.handover.refusal) = (None, Some(Refusal { by, word, time_s: command.time_s })),
            Order::HeardOnFrequency => self.handover.is_on_frequency = true,
            Order::PointOut { by, to } => self.handover.point_out = Some(PointOut { by, to, since_s: command.time_s, answer: None }),
            Order::AnswerPointOut(answer) => self.handover.point_out.iter_mut().for_each(|point_out| point_out.answer = Some(answer)),
            Order::ForgetPointOut => self.handover.point_out = None,
            Order::RequestOf { by, to, order } => self.handover.request = Some(Request { by, to, order, since_s: command.time_s }),
            Order::AcceptRequest => {
                if let Some(request) = self.handover.request.take() {
                    self.apply(&Command { time_s: command.time_s, subject: command.subject.clone(), order: *request.order });
                }
            }
            Order::RefuseRequest => self.handover.request = None,
            Order::CheckIn(check_in) => (self.handover.check_in, self.handover.is_done_there) = (Some(CheckIn { time_s: command.time_s, ..check_in }), false),
            Order::CheckOut => (self.handover.check_in, self.handover.is_done_there) = (None, true),
        }
    }

    /// The same aircraft was worked on under two names: on each topic, the last word holds.
    fn join(&mut self, other: &Work) {
        let is_later: [bool; TOPICS] = std::array::from_fn(|topic| other.last_order_s[topic] > self.last_order_s[topic]);
        let is_later = |topic: Topic| is_later[topic as usize];
        if is_later(Topic::Control) {
            (self.state, self.transferred_to) = (other.state, other.transferred_to.clone());
            let (ours, theirs) = (&mut self.handover, &other.handover);
            (ours.holder, ours.former_holder) = (theirs.holder.clone(), theirs.former_holder.clone());
            (ours.offer, ours.refusal, ours.is_on_frequency) = (theirs.offer.clone(), theirs.refusal.clone(), theirs.is_on_frequency);
        }
        if is_later(Topic::PointOut) {
            self.handover.point_out.clone_from(&other.handover.point_out);
        }
        if is_later(Topic::Request) {
            self.handover.request.clone_from(&other.handover.request);
        }
        if is_later(Topic::Range) {
            self.handover.check_in.clone_from(&other.handover.check_in);
            self.handover.is_done_there = other.handover.is_done_there;
        }
        if is_later(Topic::Level) {
            (self.cleared_level, self.cleared_level_since_s) = (other.cleared_level, other.cleared_level_since_s);
        }
        if is_later(Topic::Route) {
            (self.heading, self.direct) = (other.heading, other.direct.clone());
        }
        if is_later(Topic::Speed) {
            self.speed = other.speed;
        }
        if is_later(Topic::Approach) {
            self.approach = other.approach;
        }
        if is_later(Topic::Exit) {
            (self.exit_level, self.ask) = (other.exit_level, other.ask.clone());
        }
        if is_later(Topic::Name) {
            self.name.clone_from(&other.name);
        }
        if is_later(Topic::Note) {
            self.note.clone_from(&other.note);
        }
        if is_later(Topic::Identity) {
            self.declaration.clone_from(&other.declaration);
        }
        if is_later(Topic::Count) {
            self.declared_count = other.declared_count;
        }
        if is_later(Topic::Type) {
            self.declared_type.clone_from(&other.declared_type);
        }
        if is_later(Topic::Plan) {
            self.plan_by_hand.clone_from(&other.plan_by_hand);
        }
        for (last_s, other_s) in self.last_order_s.iter_mut().zip(other.last_order_s) {
            *last_s = if other_s > *last_s { other_s } else { *last_s };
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

    /// The last one that is the same: the others stay. Whether there was one.
    pub fn take_back(&mut self, command: &Command) -> bool {
        let place = self.commands.iter().rposition(|given| given == command);
        place.map(|place| self.commands.remove(place)).is_some()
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

/// Unlawful interference, radio failure, emergency: codes that every pilot may answer, and that no plan has.
pub fn is_emergency_code(code: u16) -> bool {
    matches!(code, 7500 | 7600 | 7700)
}

/// Which code finds the plan of a track: the one it answers, or the one it answered until it called for help. That one is a memory of
/// the same track, and a track that answers it now has the last word.
#[derive(Default)]
struct CodesHeard {
    /// How many tracks answer each code, and how many answered it before an emergency code.
    counts: HashMap<u16, [u32; 2]>,
}

impl CodesHeard {
    fn of(tracks: &[Track]) -> CodesHeard {
        let mut heard = CodesHeard::default();
        for track in tracks {
            if let Some(code) = track.code {
                heard.counts.entry(code).or_default()[0] += 1;
            }
            if let Some(code) = Self::remembered(track) {
                heard.counts.entry(code).or_default()[1] += 1;
            }
        }
        heard
    }

    fn remembered(track: &Track) -> Option<u16> {
        track.code_before_emergency.filter(|_| track.code.is_some_and(is_emergency_code))
    }

    /// One track alone has it.
    fn is_found(&self, code: u16) -> bool {
        matches!(self.counts.get(&code), Some([1, _] | [0, 1]))
    }

    fn code_of(&self, track: &Track) -> Option<u16> {
        let is_heard_nowhere = |code: &u16| self.counts.get(code).is_some_and(|[heard, _]| *heard == 0);
        Self::remembered(track).filter(is_heard_nowhere).or(track.code).filter(|&code| self.is_found(code))
    }
}

/// Joins tracks, plans and work. A plan is matched to a track by its code, when one track alone answers with it and no other plan has it;
/// else to the track a controller gave it to. That word lasts as long as the track: the tracker never gives a number twice.
/// A flight that changes to 7500, 7600 or 7700 keeps its plan: it is still the same track.
pub fn contacts(picture: &Picture, plans: &[Arc<FlightPlan>], works: &HashMap<Subject, Work>) -> Vec<Contact> {
    let mut plan_of_code: HashMap<u16, Option<&Arc<FlightPlan>>> = HashMap::new();
    for plan in plans {
        // two plans with the same code: it does not say which one flies
        let Some(code) = plan.code else { continue };
        plan_of_code.entry(code).and_modify(|only| *only = None).or_insert(Some(plan));
    }
    let only_plan_of = |code: u16| plan_of_code.get(&code).copied().flatten();
    let heard = CodesHeard::of(&picture.tracks);
    // the tracker may have joined two tracks: what was said of the other one still holds
    let said_of = |track: &Track| {
        let mut said = Work::default();
        std::iter::once(&track.number).chain(&track.former_numbers).filter_map(|&number| works.get(&Subject::Track(number))).for_each(|work| said.join(work));
        said
    };
    let given_by_hand = |said: &Work| {
        let callsign = said.plan_by_hand.as_ref()?;
        let plan = plans.iter().find(|plan| plan.callsign == *callsign)?;
        // the transponder has the last word
        let is_found_by_code = plan.code.is_some_and(|code| heard.is_found(code) && only_plan_of(code).is_some_and(|only| Arc::ptr_eq(only, plan)));
        (!is_found_by_code).then_some(plan)
    };
    let contact = |track: &Track| {
        let by_code = heard.code_of(track).and_then(only_plan_of);
        let said = said_of(track);
        let by_hand = if by_code.is_none() { given_by_hand(&said) } else { None };
        let plan = by_code.or(by_hand).cloned();
        // a name does not wipe what was said of the echo that takes it: declared hostile, it stays so, and what says a friend is shown
        let of_flight = plan.as_ref().and_then(|plan| works.get(&Subject::Callsign(plan.callsign.clone())));
        let mut work = of_flight.cloned().unwrap_or_default();
        work.join(&said);
        work.plan_by_hand = by_hand.map(|plan| plan.callsign.clone());
        Contact { track: track.clone(), plan, work }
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

    fn said_of_track(time_s: f64, number: u32, order: Order) -> Command {
        Command { time_s, subject: Subject::Track(number), order }
    }

    #[test]
    fn a_word_on_an_echo_outlives_its_name() {
        let hostile = |by: &str| Order::Declare { identity: Identity::Hostile, by: by.into() };
        let plans = vec![Arc::new(FlightPlan { callsign: "ENFLD11".into(), code: Some(4201), is_friend: true, ..FlightPlan::default() })];
        let picture = |code| Picture { tracks: vec![Track { number: 1, code, ..Track::default() }], ..Picture::default() };
        let mut board = Board::new(vec![command(1.0, Order::Assume), said_of_track(5.0, 1, hostile("SA")), said_of_track(6.0, 1, Order::Note("fast".into()))]);
        board.commands[0].subject = Subject::Callsign("ENFLD11".into());
        // recognised by its code, or by a controller
        let by_code = contacts(&picture(Some(4201)), &plans, &board.works_at(9.0)).remove(0);
        board.give(said_of_track(7.0, 1, Order::MatchPlan("ENFLD11".into())));
        let by_hand = contacts(&picture(None), &plans, &board.works_at(9.0)).remove(0);
        for contact in [&by_code, &by_hand] {
            assert_eq!((contact.name().as_str(), contact.work.state, contact.work.note.as_deref()), ("ENFLD11", ControlState::Assumed, Some("fast")));
            let known = identity::known(contact);
            assert!(known.identity == Identity::Hostile && known.contradicted_by.is_some(), "{known:?}");
        }
        // taken back under its new name, it does not come again from the echo
        board.give(Command { time_s: 8.0, subject: by_hand.subject(), order: Order::declare(Identity::Pending) });
        assert_eq!(contacts(&picture(None), &plans, &board.works_at(9.0))[0].work.declaration, None);
    }

    #[test]
    fn two_tracks_joined_keep_the_last_word_on_each_topic() {
        let board = Board::new(vec![
            said_of_track(1.0, 1, Order::Assume),
            said_of_track(2.0, 1, Order::Level(160)),
            said_of_track(3.0, 2, Order::Level(90)),
            said_of_track(4.0, 2, Order::Declare { identity: Identity::Hostile, by: "SA".into() }),
            said_of_track(5.0, 2, Order::DeclareCount(2)),
            said_of_track(6.0, 1, Order::DeclareCount(0)),
        ]);
        let track = Track { number: 1, former_numbers: vec![2], ..Track::default() };
        let work = contacts(&Picture { tracks: vec![track], ..Picture::default() }, &[], &board.works_at(9.0)).remove(0).work;
        assert_eq!((work.state, work.cleared_level, work.declared_count), (ControlState::Assumed, Some(90), None));
        assert_eq!(work.declaration.map(|declaration| declaration.identity), Some(Identity::Hostile));
    }

    #[test]
    fn an_order_is_taken_back_alone() {
        let mut board = Board::new(vec![command(1.0, Order::Level(160)), command(2.0, Order::Level(180)), command(2.0, Order::Level(160))]);
        assert!(board.take_back(&command(2.0, Order::Level(180))) && !board.take_back(&command(2.0, Order::Level(180))));
        assert_eq!(board.all().len(), 2);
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

    #[test]
    fn a_flight_in_distress_keeps_its_plan_and_its_work() {
        let track = |number, code, code_before_emergency| Track { number, code, code_before_emergency, ..Track::default() };
        let plans = vec![Arc::new(FlightPlan { callsign: "ENFLD11".into(), code: Some(4201), ..FlightPlan::default() })];
        let board = Board::new(vec![Command { time_s: 1.0, subject: Subject::Callsign("ENFLD11".into()), order: Order::Assume }]);
        let seen = |tracks: Vec<Track>| contacts(&Picture { tracks, ..Picture::default() }, &plans, &board.works_at(2.0));
        let names = |tracks| seen(tracks).iter().map(Contact::name).collect::<Vec<_>>();
        for code in [7500, 7600, 7700] {
            let contacts = seen(vec![track(1, Some(code), Some(4201))]);
            assert_eq!((contacts[0].name().as_str(), contacts[0].work.state, contacts[0].is_matched_by_hand()), ("ENFLD11", ControlState::Assumed, false));
        }
        // another code is a change of code; a track that never said it is nobody
        assert_eq!(names(vec![track(1, Some(1200), Some(4201)), track(2, Some(7700), None)]), ["P1", "P2"]);
        // the code that is answered now against the one that is remembered, and two memories of it
        assert_eq!(names(vec![track(1, Some(7700), Some(4201)), track(2, Some(4201), None)]), ["P1", "ENFLD11"]);
        assert_eq!(names(vec![track(1, Some(7700), Some(4201)), track(2, Some(7600), Some(4201))]), ["P1", "P2"]);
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
