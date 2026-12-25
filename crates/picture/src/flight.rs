//! Flight plans, and what controllers did with them. The state of a flight is the sum of the commands given until now: jumping in a
//! recording therefore gives the same state as playing it, and Debrief reads the same list.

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
}

/// Decides the colour (PLAN.md, 5).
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
    /// Declared hostile by a controller.
    Hostile,
}

/// Whom a command is about: a flight by its callsign, an echo without a plan by its track.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Subject {
    Callsign(String),
    Track(u32),
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Order {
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
    DeclareHostile,
    DeclareFriend,
    DeclareUnknown,
    /// Name given by a controller to an echo.
    Name(String),
    Note(String),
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
    pub exit_level: Option<u16>,
    pub transferred_to: Option<String>,
    pub ask: Option<Ask>,
    pub name: Option<String>,
    pub note: Option<String>,
    pub is_declared_friend: bool,
}

impl Work {
    fn apply(&mut self, command: &Command) {
        match command.order.clone() {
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
            Order::DeclareHostile => self.state = ControlState::Hostile,
            Order::DeclareFriend => {
                self.is_declared_friend = true;
                self.state = ControlState::NotConcerned;
            }
            Order::DeclareUnknown => {
                self.is_declared_friend = false;
                self.state = ControlState::NotConcerned;
            }
            Order::Name(name) => self.name = Some(name).filter(|name| !name.is_empty()),
            Order::Note(note) => self.note = Some(note).filter(|note| !note.is_empty()),
        }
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
            works.entry(command.subject.clone()).or_default().apply(command);
        }
        works
    }
}

/// A track with all that a controller knows of it: what the scope draws and the panels show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contact {
    pub track: Track,
    /// Found by its transponder's code.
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

    /// "ENFLD11"; for an echo "P4041", "H4033" once declared hostile, or the name a controller gave it.
    pub fn name(&self) -> String {
        if let Some(plan) = &self.plan {
            return plan.callsign.clone();
        }
        let letter = if self.work.state == ControlState::Hostile { 'H' } else { 'P' };
        self.work.name.clone().unwrap_or_else(|| format!("{letter}{}", self.track.number))
    }

    /// The exit level: agreed, else planned.
    pub fn exit_level(&self) -> Option<u16> {
        self.work.exit_level.or_else(|| self.plan.as_ref().and_then(|plan| plan.exit_level))
    }

    /// Where it is going now: a direct point, else the exit point of its plan.
    pub fn next_point(&self) -> Option<&str> {
        self.work.direct.as_deref().or_else(|| self.plan.as_ref().map(|plan| plan.exit_point.as_str())).filter(|name| !name.is_empty())
    }
}

/// Joins tracks, plans and work. A plan is matched to a track by its code only, and only when one track answers with it.
pub fn contacts(picture: &Picture, plans: &[Arc<FlightPlan>], works: &HashMap<Subject, Work>) -> Vec<Contact> {
    let plan_of_code: HashMap<u16, &Arc<FlightPlan>> = plans.iter().filter_map(|plan| Some((plan.code?, plan))).collect();
    let mut tracks_with_code: HashMap<u16, u32> = HashMap::new();
    for code in picture.tracks.iter().filter_map(|track| track.code) {
        *tracks_with_code.entry(code).or_default() += 1;
    }
    let contact = |track: &Track| {
        let plan = track.code.filter(|code| tracks_with_code[code] == 1).and_then(|code| plan_of_code.get(&code)).map(|&plan| plan.clone());
        let mut contact = Contact { track: track.clone(), plan, work: Work::default() };
        contact.work = works.get(&contact.subject()).cloned().unwrap_or_default();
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
}
