//! What the controllers of one side share. The host changes it, tells what changed, and every guest makes the same change: all rooms are the
//! same (`Room::apply`). What may be changed, and by whom, is in `rules`.

use picture::handover::PositionCode;
use picture::{Area, Board, Command, Contact, Flat, FlightPlan, Picture, Position, Subject, Viewer, flight};
use picture::exercise::Weather;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

/// Zero is the session itself: what was done before it began.
pub type MemberId = u32;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub id: MemberId,
    pub name: String,
    /// The one they work first, then the others. Empty: they watch and listen.
    pub positions: Vec<PositionCode>,
    /// Their session is the one.
    pub is_host: bool,
    /// Seconds since 1970; none while they are there. Their positions are kept for a while.
    pub lost_unix_s: Option<u64>,
}

/// What one gesture gave: it is taken back whole.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub number: u32,
    pub by: MemberId,
    /// That of the author, for who reads it later.
    pub position: PositionCode,
    pub commands: Vec<Command>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum To {
    #[default]
    Everybody,
    /// Whoever holds it, or answers for it.
    Position(PositionCode),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub number: u32,
    pub time_s: f64,
    pub by: MemberId,
    /// As the author was called then.
    pub from: String,
    /// Where they worked; empty for who watches.
    pub position: PositionCode,
    pub to: To,
    /// A flight, and its name then.
    pub about: Option<(Subject, String)>,
    pub text: String,
}

/// What pilots are told of an airfield, and the runway in use.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub weather: Weather,
    /// Empty: that of the traffic.
    pub runway: String,
    /// Who wrote it last.
    pub by: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MarkKind {
    /// "Look here": it goes by itself.
    #[default]
    Here,
    Line,
    Zone,
    Note,
}

/// Something that everybody of the side sees on the map.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub number: u32,
    pub by: MemberId,
    pub author: String,
    pub kind: MarkKind,
    pub places: Vec<Flat>,
    pub text: String,
    pub time_s: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Room {
    pub name: String,
    pub positions: Vec<Position>,
    pub members: Vec<Member>,
    pub plans: Vec<FlightPlan>,
    pub steps: Vec<Step>,
    pub messages: Vec<Message>,
    pub areas: Vec<Area>,
    pub fields: Vec<Field>,
    pub marks: Vec<Mark>,
    /// Given to the next step, message or mark.
    pub next_number: u32,
}

/// One thing that is not as it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Change {
    Member(Member),
    MemberGone(MemberId),
    Position(Position),
    Step(Step),
    /// The number of a step.
    TakenBack(u32),
    Message(Message),
    Area(Area),
    Field(Field),
    Mark(Mark),
    MarkGone(u32),
    Plan(FlightPlan),
}

const MESSAGES_KEPT: usize = 300;

/// In place of the one that has the same name, else at the end.
fn put<T>(all: &mut Vec<T>, new: T, is_same: impl Fn(&T, &T) -> bool) {
    match all.iter().position(|known| is_same(known, &new)) {
        Some(place) => all[place] = new,
        None => all.push(new),
    }
}

impl Room {
    pub fn apply(&mut self, change: Change) {
        match change {
            Change::Member(member) => put(&mut self.members, member, |a, b| a.id == b.id),
            Change::MemberGone(id) => self.members.retain(|member| member.id != id),
            Change::Position(position) => put(&mut self.positions, position, |a, b| a.code == b.code),
            Change::Step(step) => {
                self.next_number = step.number + 1;
                self.steps.push(step);
            }
            Change::TakenBack(number) => self.steps.retain(|step| step.number != number),
            Change::Message(message) => {
                self.next_number = message.number + 1;
                self.messages.push(message);
                let excess = self.messages.len().saturating_sub(MESSAGES_KEPT);
                self.messages.drain(..excess);
            }
            Change::Area(area) => put(&mut self.areas, area, |a, b| a.name == b.name),
            Change::Field(field) => put(&mut self.fields, field, |a, b| a.weather.airfield == b.weather.airfield),
            Change::Mark(mark) => {
                self.next_number = self.next_number.max(mark.number + 1);
                put(&mut self.marks, mark, |a, b| a.number == b.number);
            }
            Change::MarkGone(number) => self.marks.retain(|mark| mark.number != number),
            Change::Plan(plan) => put(&mut self.plans, plan, |a, b| a.callsign == b.callsign),
        }
    }

    pub fn member(&self, id: MemberId) -> Option<&Member> {
        self.members.iter().find(|member| member.id == id)
    }

    pub fn position(&self, code: &str) -> Option<&Position> {
        self.positions.iter().find(|position| position.code == code)
    }

    /// Its name; the code itself when nobody knows it.
    pub fn position_name<'a>(&'a self, code: &'a str) -> &'a str {
        self.position(code).map_or(code, |position| position.name.as_str())
    }

    /// Who holds it, there or lost for a moment.
    pub fn holder(&self, code: &str) -> Option<&Member> {
        self.members.iter().find(|member| member.positions.iter().any(|held| held == code))
    }

    /// Who holds it, else the first of those that cover it.
    pub fn answering(&self, code: &str) -> Option<&Member> {
        self.holder(code).or_else(|| self.position(code)?.covered_by.iter().find_map(|other| self.holder(other)))
    }

    /// What this member answers for: what they hold, then what they cover.
    pub fn positions_of(&self, id: MemberId) -> Vec<PositionCode> {
        let held = self.member(id).map(|member| member.positions.clone()).unwrap_or_default();
        let is_covered = |position: &&Position| !held.contains(&position.code) && self.answering(&position.code).is_some_and(|member| member.id == id);
        let covered: Vec<PositionCode> = self.positions.iter().filter(is_covered).map(|position| position.code.clone()).collect();
        held.into_iter().chain(covered).collect()
    }

    /// Every order until now.
    pub fn board(&self) -> Board {
        Board::new(self.steps.iter().flat_map(|step| step.commands.iter().cloned()).collect())
    }

    pub fn shared_plans(&self) -> Vec<Arc<FlightPlan>> {
        self.plans.iter().cloned().map(Arc::new).collect()
    }

    /// The traffic as this member sees it: what is theirs, what is offered to them, what is a neighbour's.
    pub fn contacts_for(&self, id: MemberId, picture: &Picture, plans: &[Arc<FlightPlan>], board: &Board) -> Vec<Contact> {
        let mut contacts = flight::contacts(picture, plans, &board.works_at(f64::INFINITY));
        let mine = self.positions_of(id);
        self.show_to(&mine, contacts.iter_mut().map(|contact| &mut contact.work));
        contacts
    }

    /// `mine`: `positions_of` who looks.
    pub fn show_to<'a>(&self, mine: &[PositionCode], works: impl Iterator<Item = &'a mut flight::Work>) {
        let answered: HashMap<&str, bool> = self.positions.iter().map(|position| (position.code.as_str(), self.answering(&position.code).is_some())).collect();
        let viewer = Viewer { mine, is_answered: &|code| answered.get(code).copied().unwrap_or(false) };
        works.for_each(|work| work.seen_by(&viewer));
    }

    /// What is left when another mission begins: people, posts and what they agreed on. The tracks of the former one mean nothing any more.
    /// `first`: what the mission comes with. On another map the posts and the areas are its own, and one keeps those that are there too.
    pub fn for_another_mission(&mut self, first: Room, is_same_map: bool) {
        self.steps.clear();
        self.plans = first.plans;
        if !is_same_map {
            (self.positions, self.areas, self.fields) = (first.positions, first.areas, first.fields);
            self.marks.clear();
            for member in &mut self.members {
                member.positions.retain(|code| self.positions.iter().any(|position| position.code == *code));
            }
            return;
        }
        self.marks.retain(|mark| mark.kind != MarkKind::Here);
        for area in &mut self.areas {
            (area.state, area.until_s, area.asked_by) = (Default::default(), None, None);
        }
    }

    /// Whether this member may read it.
    pub fn is_for(&self, message: &Message, id: MemberId) -> bool {
        match &message.to {
            _ if message.by == id => true,
            To::Everybody => true,
            To::Position(code) => self.answering(code).is_some_and(|member| member.id == id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(code: &str) -> Position {
        Position { code: code.into(), name: code.into(), ..Position::default() }
    }

    fn area(name: &str) -> Area {
        Area { name: name.into(), state: picture::AreaState::Hot, ..Area::default() }
    }

    #[test]
    fn on_another_map_the_areas_and_the_posts_are_its_own() {
        let member = Member { id: 1, positions: vec!["NT".into(), "GC".into()], ..Member::default() };
        let former = Room { positions: vec![post("NT"), post("GC")], areas: vec![area("R-61A")], members: vec![member], marks: vec![Mark { kind: MarkKind::Zone, ..Mark::default() }], ..Room::default() };
        let first = Room { positions: vec![post("GC"), post("ST")], ..Room::default() };
        let mut same = former.clone();
        same.for_another_mission(first.clone(), true);
        assert_eq!((same.areas[0].name.as_str(), same.areas[0].state, same.marks.len(), same.members[0].positions.len()), ("R-61A", picture::AreaState::Cold, 1, 2));
        let mut other = former;
        other.for_another_mission(first, false);
        assert!(other.areas.is_empty() && other.marks.is_empty() && other.positions.len() == 2);
        assert_eq!(other.members[0].positions, ["GC"]);
    }
}
