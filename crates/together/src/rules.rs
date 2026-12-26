//! What a controller may do in the room, and what it changes. The host alone decides: of two who take the same flight, it says who was first.

use crate::room::{Change, Field, Mark, MarkKind, Member, MemberId, Message, Room, Step, To};
use picture::handover::PositionCode;
use picture::{Area, AreaState, CheckIn, Command, Contact, FlightPlan, Order, Picture, Position, Subject, Work, flight};
use serde::{Deserialize, Serialize};

/// What becomes of the flights of a position that one leaves.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Then {
    /// They follow to the first position one works now; without any, they are free.
    #[default]
    KeepThem,
    OfferThemTo(PositionCode),
    /// They stay with the position: free as long as it is closed, and there for whoever opens it next.
    LeaveThem,
    LetThemGo,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    /// These positions and no other.
    Work { positions: Vec<PositionCode>, then: Then },
    /// A new one, or another name or frequency.
    Describe(Position),
    /// One gesture. `anyway`: although a neighbour has the flight, who will read it.
    Orders { subject: Subject, orders: Vec<Order>, anyway: bool },
    Undo,
    Say { to: To, about: Option<(Subject, String)>, text: String },
    /// As it should be; who does not hold it can only ask for it (`asked_by`).
    Area(Area),
    Field(Field),
    Draw { kind: MarkKind, places: Vec<picture::Flat>, text: String },
    Erase(u32),
    Plan(FlightPlan),
    /// The host alone.
    Remove(MemberId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    /// This position has the flight, or the area.
    HeldBy(PositionCode),
    /// Somebody of this name was there first.
    PositionTaken(String),
    NobodyAnswers(PositionCode),
    /// Who watches gives no order.
    NoPosition,
    /// The radars lost it, or it is gone already.
    NotThereAnyMore,
    NothingToUndo,
    /// Somebody did something with it since.
    ChangedSince,
    HostOnly,
}

const LONGEST_TEXT: usize = 400;
const MOST_MARKS: usize = 200;
const MOST_PLACES: usize = 200;

/// Said to the pilot, or about who has the flight: only its holder may.
fn is_of_the_holder(order: &Order) -> bool {
    use Order::*;
    matches!(order, Level(_) | Heading(_) | Speed(_) | Direct(_) | Approach(_) | ExitLevel(_) | Hold { .. } | LetGo | Offer { .. } | TakeBackOffer | CheckIn(_) | CheckOut | AcceptRequest)
}

fn is_for_the_pilot(order: &Order) -> bool {
    use Order::*;
    matches!(order, Level(_) | Heading(_) | Speed(_) | Direct(_) | Approach(_) | CheckIn(_))
}

fn cut(text: &str) -> String {
    text.trim().chars().filter(|letter| !letter.is_control()).take(LONGEST_TEXT).collect()
}

/// The host's hands on a room.
pub struct Judge<'a> {
    pub room: &'a mut Room,
    pub picture: &'a Picture,
}

impl Judge<'_> {
    fn now_s(&self) -> f64 {
        self.picture.time_s
    }

    fn make(&mut self, changes: Vec<Change>) -> Vec<Change> {
        changes.iter().cloned().for_each(|change| self.room.apply(change));
        changes
    }

    fn contacts(&self) -> Vec<Contact> {
        flight::contacts(self.picture, &self.room.shared_plans(), &self.room.board().works_at(f64::INFINITY))
    }

    /// The flight under the name it has now, and what was done with it.
    fn flight(&self, subject: &Subject) -> (Subject, Work) {
        let contacts = self.contacts();
        let is_it = |contact: &&Contact| match subject {
            Subject::Callsign(callsign) => contact.plan.as_ref().is_some_and(|plan| plan.callsign == *callsign),
            Subject::Track(number) => contact.track.number == *number || contact.track.former_numbers.contains(number),
        };
        match contacts.iter().find(is_it) {
            Some(contact) => (contact.subject(), contact.work.clone()),
            // no radar sees it now: what was said of it still holds
            None => (subject.clone(), self.room.board().works_at(f64::INFINITY).remove(subject).unwrap_or_default()),
        }
    }

    fn step(&self, by: MemberId, orders: Vec<(Subject, Order)>) -> Change {
        let time_s = self.now_s();
        let position = self.room.member(by).and_then(|member| member.positions.first().cloned()).unwrap_or_default();
        let commands = orders.into_iter().map(|(subject, order)| Command { time_s, subject, order }).collect();
        Change::Step(Step { number: self.room.next_number, by, position, commands })
    }

    /// Does it, or says why not. What it returns is done already in this room, and is for all the others.
    pub fn ask(&mut self, id: MemberId, ask: Ask) -> Result<Vec<Change>, Refusal> {
        let member = self.room.member(id).cloned().ok_or(Refusal::NotThereAnyMore)?;
        let mine = self.room.positions_of(id);
        let changes = match ask {
            Ask::Work { positions, then } => return self.work(member, positions, then),
            Ask::Describe(position) => {
                let code: String = position.code.to_uppercase().chars().filter(char::is_ascii_alphanumeric).take(3).collect();
                if code.is_empty() || position.name.trim().is_empty() {
                    return Err(Refusal::NotThereAnyMore);
                }
                vec![Change::Position(Position { code, name: cut(&position.name), frequency: cut(&position.frequency), ..position })]
            }
            Ask::Orders { subject, orders, anyway } => self.orders(&member, &mine, &subject, orders, anyway)?,
            Ask::Undo => {
                let last = self.room.steps.iter().rposition(|step| step.by == id && !step.is_automatic()).ok_or(Refusal::NothingToUndo)?;
                let step = &self.room.steps[last];
                let is_built_on = |command: &Command| step.commands.iter().any(|own| own.subject == command.subject && own.order.is_on_the_topic_of(&command.order));
                if self.room.steps[last + 1..].iter().filter(|later| !later.is_automatic()).flat_map(|later| &later.commands).any(is_built_on) {
                    return Err(Refusal::ChangedSince);
                }
                let taken_back = Change::TakenBack(step.number);
                let areas = self.areas_without(step, &taken_back, &mine);
                std::iter::once(taken_back).chain(areas.into_iter().map(Change::Area)).collect()
            }
            Ask::Say { to, about, text } => {
                let text = cut(&text);
                if text.is_empty() {
                    return Ok(Vec::new());
                }
                if let To::Position(code) = &to && self.room.holder(code).is_none() {
                    return Err(Refusal::NobodyAnswers(code.clone()));
                }
                let position = self.speaks_as(&mine, &to, about.as_ref().map(|(subject, _)| subject));
                vec![Change::Message(Message { number: self.room.next_number, time_s: self.now_s(), by: id, from: member.name, position, to, about, text })]
            }
            Ask::Area(area) => vec![Change::Area(self.area(&mine, area)?)],
            Ask::Field(field) => {
                if mine.is_empty() {
                    return Err(Refusal::NoPosition);
                }
                vec![Change::Field(Field { by: member.name, ..field })]
            }
            Ask::Draw { kind, places, text } => {
                let places: Vec<_> = places.into_iter().filter(|place| place.iter().all(|metres| metres.is_finite())).take(MOST_PLACES).collect();
                let least = match kind {
                    MarkKind::Here | MarkKind::Note => 1,
                    MarkKind::Line => 2,
                    MarkKind::Zone => 3,
                };
                if places.len() < least || self.room.marks.len() >= MOST_MARKS {
                    return Ok(Vec::new());
                }
                vec![Change::Mark(Mark { number: self.room.next_number, by: id, author: member.name, kind, places, text: cut(&text), time_s: self.now_s() })]
            }
            // anybody tidies the map
            Ask::Erase(number) => vec![Change::MarkGone(number)],
            Ask::Plan(plan) if mine.is_empty() || plan.callsign.is_empty() => return Err(Refusal::NoPosition),
            Ask::Plan(plan) => vec![Change::Plan(plan)],
            Ask::Remove(other) => {
                if !member.is_host || other == id {
                    return Err(Refusal::HostOnly);
                }
                return Ok(self.leave(other));
            }
        };
        Ok(self.make(changes))
    }

    /// Which of one's positions writes: the one that has the flight, else the one that this neighbour last wrote to, else the main one.
    fn speaks_as(&self, mine: &[PositionCode], to: &To, about: Option<&Subject>) -> PositionCode {
        let has_flight = || self.flight(about?).1.handover.holder.filter(|holder| mine.contains(holder));
        let was_asked = || {
            let To::Position(other) = to else { return None };
            let asked = self.room.messages.iter().rev().filter(|message| message.position == *other);
            asked.filter_map(|message| if let To::Position(code) = &message.to { Some(code) } else { None }).find(|code| mine.contains(code)).cloned()
        };
        has_flight().or_else(was_asked).or_else(|| mine.first().cloned()).unwrap_or_default()
    }

    fn work(&mut self, member: Member, mut positions: Vec<PositionCode>, then: Then) -> Result<Vec<Change>, Refusal> {
        positions.retain(|code| self.room.position(code).is_some());
        let mut seen = Vec::new();
        positions.retain(|code| !seen.contains(code) && { seen.push(code.clone()); true });
        // that of somebody whose link is cut can be taken over, with its flights: they are the position's
        let others = |holder: &&Member| holder.id != member.id;
        if let Some(holder) = positions.iter().filter_map(|code| self.room.holder(code)).filter(others).find(|holder| holder.lost_unix_s.is_none()) {
            return Err(Refusal::PositionTaken(holder.name.clone()));
        }
        let is_taken = |holder: &&Member| holder.id != member.id && holder.positions.iter().any(|code| positions.contains(code));
        let without = |holder: &Member| Member { positions: holder.positions.iter().filter(|code| !positions.contains(code)).cloned().collect(), ..holder.clone() };
        let taken_over: Vec<Change> = self.room.members.iter().filter(is_taken).map(|holder| Change::Member(without(holder))).collect();
        let left: Vec<PositionCode> = member.positions.iter().filter(|code| !positions.contains(code)).cloned().collect();
        let then = match then {
            Then::KeepThem if positions.is_empty() => Then::LetThemGo,
            Then::OfferThemTo(to) if self.room.holder(&to).is_none_or(|other| other.id == member.id) => Then::LetThemGo,
            then => then,
        };
        let new_first = positions.first().cloned();
        let moved = self.flights_of(if then == Then::LeaveThem { &[] } else { &left }).into_iter().map(|subject| {
            let order = match (&then, &new_first) {
                (Then::KeepThem, Some(first)) => Order::Hold { by: first.clone() },
                (Then::OfferThemTo(to), _) => Order::Offer { to: to.clone() },
                _ => Order::LetGo,
            };
            (subject, order)
        });
        let moved: Vec<(Subject, Order)> = moved.collect();
        let mut changes = taken_over;
        if !moved.is_empty() {
            changes.push(self.step(member.id, moved));
        }
        changes.push(Change::Member(Member { positions, ..member }));
        Ok(self.make(changes))
    }

    /// Those that one of these positions holds.
    fn flights_of(&self, codes: &[PositionCode]) -> Vec<Subject> {
        let is_held = |work: &Work| work.handover.holder.as_ref().is_some_and(|holder| codes.contains(holder));
        // under the name they have now, then those that no radar sees
        let contacts = self.contacts();
        let mut subjects: Vec<Subject> = contacts.iter().filter(|contact| is_held(&contact.work)).map(Contact::subject).collect();
        let lost = self.room.board().works_at(f64::INFINITY).into_iter().filter(|(_, work)| is_held(work)).map(|(subject, _)| subject);
        let is_seen = |subject: &Subject| match subject {
            Subject::Callsign(callsign) => contacts.iter().any(|contact| contact.plan.as_ref().is_some_and(|plan| plan.callsign == *callsign)),
            Subject::Track(number) => contacts.iter().any(|contact| contact.track.number == *number || contact.track.former_numbers.contains(number)),
        };
        subjects.extend(lost.filter(|subject| !is_seen(subject)));
        subjects.sort_by_key(|subject| format!("{subject:?}"));
        subjects
    }

    fn orders(&self, member: &Member, mine: &[PositionCode], subject: &Subject, orders: Vec<Order>, anyway: bool) -> Result<Vec<Change>, Refusal> {
        let main = mine.first().cloned().ok_or(Refusal::NoPosition)?;
        let is_mine = |code: &str| mine.iter().any(|held| held == code);
        let (subject, work) = self.flight(subject);
        let handover = &work.handover;
        // that of somebody who is not there any more is free
        let holder = handover.holder.as_deref().filter(|holder| self.room.holder(holder).is_some());
        let of_neighbour = holder.filter(|holder| !is_mine(holder));
        let offered_as = handover.offer.as_ref().filter(|offer| is_mine(&offer.to)).map(|offer| offer.to.clone());
        // who holds several positions speaks for the one that has the flight
        let own = holder.filter(|holder| is_mine(holder)).map_or(main, str::to_string);
        let mut given: Vec<Order> = Vec::new();
        let mut is_held_by_us = holder.is_some_and(is_mine);
        for order in orders {
            let order = match order {
                // from one of one's positions to another there is nobody to ask
                Order::Transfer(to) | Order::Offer { to } if is_mine(&to) => Order::Hold { by: to },
                order => order,
            };
            let order = match order {
                Order::Hold { by } if is_held_by_us && is_mine(&by) => Order::Hold { by },
                Order::Hold { .. } | Order::Assume => {
                    if let (Some(neighbour), None) = (of_neighbour, &offered_as)
                        && !(anyway && member.is_host)
                    {
                        return Err(Refusal::HeldBy(neighbour.to_string()));
                    }
                    is_held_by_us = true;
                    let wanted = if let Order::Hold { by } = &order { Some(by.clone()).filter(|by| is_mine(by)) } else { None };
                    Order::Hold { by: offered_as.clone().or(wanted).unwrap_or_else(|| own.clone()) }
                }
                Order::Release => Order::LetGo,
                Order::Transfer(to) => Order::Offer { to },
                Order::RefuseOffer { word, .. } => {
                    let by = offered_as.clone().ok_or(Refusal::NotThereAnyMore)?;
                    // whoever offered it has left: nobody has it any more
                    if handover.holder.as_ref().is_none_or(|holder| self.room.holder(holder).is_none()) {
                        given.push(Order::LetGo);
                        continue;
                    }
                    Order::RefuseOffer { by, word: cut(&word) }
                }
                Order::PointOut { to, .. } => {
                    if self.room.holder(&to).is_none_or(|other| other.id == member.id) {
                        return Err(Refusal::NobodyAnswers(to));
                    }
                    Order::PointOut { by: own.clone(), to }
                }
                Order::AnswerPointOut(answer) => {
                    handover.point_out.as_ref().filter(|point_out| is_mine(&point_out.to)).ok_or(Refusal::NotThereAnyMore)?;
                    Order::AnswerPointOut(answer)
                }
                Order::RequestOf { to, order, .. } => {
                    if self.room.holder(&to).is_none_or(|other| other.id == member.id) {
                        return Err(Refusal::NobodyAnswers(to));
                    }
                    // only what a pilot is told, or an exit level: never an order about who has the flight
                    if !matches!(*order, Order::Level(_) | Order::Heading(_) | Order::Speed(_) | Order::Direct(_) | Order::ExitLevel(_)) {
                        return Err(Refusal::NotThereAnyMore);
                    }
                    Order::RequestOf { by: own.clone(), to, order }
                }
                Order::AcceptRequest | Order::RefuseRequest => {
                    let request = handover.request.as_ref().ok_or(Refusal::NotThereAnyMore)?;
                    // who asked may also take it back
                    if !is_mine(&request.to) && !(is_mine(&request.by) && order == Order::RefuseRequest) {
                        return Err(Refusal::NotThereAnyMore);
                    }
                    order
                }
                Order::Declare { identity, .. } => Order::Declare { identity, by: own.clone() },
                // of one who is alone: they mean nothing here
                Order::Announce | Order::Concern | Order::Ask { .. } | Order::AcceptAsk | Order::RefuseAsk => continue,
                order => order,
            };
            // an answer to what was asked is given by whom it was asked to, whoever has the flight
            let is_answer = matches!(order, Order::AcceptRequest);
            if is_of_the_holder(&order) && !is_held_by_us && !is_answer {
                match of_neighbour {
                    Some(neighbour) if !(anyway && is_for_the_pilot(&order)) => return Err(Refusal::HeldBy(neighbour.to_string())),
                    // it was free: who gives it an order has it
                    None if is_for_the_pilot(&order) => {
                        given.push(Order::Hold { by: offered_as.clone().unwrap_or_else(|| own.clone()) });
                        is_held_by_us = true;
                    }
                    None if matches!(order, Order::ExitLevel(_)) => {}
                    None => return Err(Refusal::NotThereAnyMore),
                    Some(_) => {}
                }
            }
            if let Order::Offer { to } = &order
                && self.room.holder(to).is_none_or(|other| other.id == member.id)
            {
                return Err(Refusal::NobodyAnswers(to.clone()));
            }
            given.push(order);
        }
        if given.is_empty() {
            return Ok(Vec::new());
        }
        // whoever gives a flight away while it is on a range takes it out of it, but to a range control
        let areas = self.areas_after(&subject, handover.check_in.as_ref(), &given, mine);
        let mut changes = vec![self.step(member.id, given.into_iter().map(|order| (subject.clone(), order)).collect())];
        changes.extend(areas.into_iter().map(Change::Area));
        Ok(changes)
    }

    /// The areas of a check-in or a check-out that is taken back.
    fn areas_without(&self, step: &Step, taken_back: &Change, mine: &[PositionCode]) -> Vec<Area> {
        if !step.commands.iter().any(|command| matches!(command.order, Order::CheckIn(_) | Order::CheckOut)) {
            return Vec::new();
        }
        let mut after = self.room.clone();
        after.apply(taken_back.clone());
        let after = flight::contacts(self.picture, &after.shared_plans(), &after.board().works_at(f64::INFINITY));
        let before = self.contacts();
        let is_used = |contacts: &[Contact], area: &Area| contacts.iter().any(|contact| contact.work.handover.is_cleared_on(&area.name));
        let changed = |area: &Area| match (is_used(&before, area), is_used(&after, area), area.state) {
            (true, false, AreaState::Hot) => Some(Area { state: AreaState::Cold, until_s: None, ..area.clone() }),
            (false, true, AreaState::Cold) => Some(Area { state: AreaState::Hot, ..area.clone() }),
            _ => None,
        };
        self.room.areas.iter().filter(|area| mine.contains(&area.holder)).filter_map(changed).collect()
    }

    /// The areas follow those who are cleared in them: hot from the first one, cold once the last one has checked out.
    fn areas_after(&self, subject: &Subject, before: Option<&CheckIn>, given: &[Order], mine: &[PositionCode]) -> Vec<Area> {
        let after = given.iter().rev().find_map(|order| match order {
            Order::CheckIn(check_in) => Some(Some(check_in)),
            Order::CheckOut => Some(None),
            _ => None,
        });
        let Some(after) = after else { return Vec::new() };
        let cleared = |check_in: Option<&CheckIn>, area: &str| check_in.is_some_and(|check_in| check_in.is_cleared && check_in.areas.iter().any(|name| name == area));
        let contacts = self.contacts();
        let has_others = |area: &str| contacts.iter().any(|contact| contact.subject() != *subject && contact.work.handover.is_cleared_on(area));
        let may_change = |area: &&Area| mine.contains(&area.holder);
        let changed = |area: &Area| {
            let mut changed = area.clone();
            if cleared(after, &area.name) {
                if area.state != AreaState::Closed {
                    changed.state = AreaState::Hot;
                }
                changed.until_s = area.until_s.max(after.and_then(|check_in| check_in.until_s));
            } else if cleared(before, &area.name) && area.state == AreaState::Hot && !has_others(&area.name) {
                (changed.state, changed.until_s) = (AreaState::Cold, None);
            }
            (changed != *area).then_some(changed)
        };
        self.room.areas.iter().filter(may_change).filter_map(changed).collect()
    }

    fn area(&self, mine: &[PositionCode], mut area: Area) -> Result<Area, Refusal> {
        if mine.is_empty() {
            return Err(Refusal::NoPosition);
        }
        area.note = cut(&area.note);
        let Some(known) = self.room.areas.iter().find(|known| known.name == area.name) else {
            // a new one, drawn by a controller
            area.name = cut(&area.name);
            return if area.name.is_empty() || area.limits.len() < 3 { Err(Refusal::NotThereAnyMore) } else { Ok(area) };
        };
        let holder = known.holder.as_str();
        let is_ours = mine.iter().any(|code| code == holder) || self.room.holder(holder).is_none();
        if is_ours {
            if area.holder != known.holder {
                if self.room.position(&area.holder).is_none() {
                    return Err(Refusal::NobodyAnswers(area.holder));
                }
                area.asked_by = None;
            }
            return Ok(Area { limits: known.limits.clone(), owner: known.owner.clone(), ..area });
        }
        // one asks, or does not want it any more
        let asked_by = area.asked_by.filter(|code| mine.contains(code));
        let is_only_asked = asked_by.is_some() || known.asked_by.as_ref().is_some_and(|code| mine.contains(code));
        if is_only_asked { Ok(Area { asked_by, ..known.clone() }) } else { Err(Refusal::HeldBy(holder.to_string())) }
    }

    /// Somebody is gone for good: what they held is free.
    pub fn leave(&mut self, id: MemberId) -> Vec<Change> {
        let Some(member) = self.room.member(id).cloned() else { return Vec::new() };
        let mut changes = self.make(vec![Change::MemberGone(id)]);
        let flights = self.flights_of(&member.positions);
        if !flights.is_empty() {
            let step = self.step(0, flights.into_iter().map(|subject| (subject, Order::LetGo)).collect());
            changes.extend(self.make(vec![step]));
        }
        changes
    }

    /// What nobody is there to decide: a flight that was offered by somebody who left and that nobody wants is free, a finger on the map
    /// goes away.
    pub fn tidy(&mut self) -> Vec<Change> {
        const HERE_FOR_S: f64 = 12.0;
        let now_s = self.now_s();
        let old = |mark: &&Mark| mark.kind == MarkKind::Here && !(0.0..HERE_FOR_S).contains(&(now_s - mark.time_s));
        let marks: Vec<Change> = self.room.marks.iter().filter(old).map(|mark| Change::MarkGone(mark.number)).collect();
        self.make(marks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use picture::{ControlState, PositionKind, Track};

    fn position(code: &str) -> Position {
        Position { code: code.into(), name: format!("The {code}"), ..Position::default() }
    }

    fn member(id: MemberId, positions: &[&str]) -> Member {
        Member { id, name: format!("person{id}"), positions: positions.iter().map(|code| code.to_string()).collect(), ..Member::default() }
    }

    struct Table {
        room: Room,
        picture: Picture,
        /// What a guest has, who only hears of the changes.
        guest: Room,
    }

    impl Table {
        /// 1 at the control, 2 at the range, 3 at a tower, 4 watches.
        fn new() -> Table {
            let areas = vec![
                Area { name: "R-64D".into(), holder: "CR".into(), owner: "CR".into(), limits: vec![[0.0, 0.0], [9.0, 0.0], [9.0, 9.0]], ..Area::default() },
                Area { name: "R-61A".into(), holder: "BJ".into(), owner: "BJ".into(), limits: vec![[0.0, 0.0], [9.0, 0.0], [9.0, 9.0]], ..Area::default() },
            ];
            let range = Position { kind: PositionKind::Range, ..position("BJ") };
            let room = Room {
                positions: vec![position("KE"), range, position("CR"), position("NA")],
                members: vec![Member { is_host: true, ..member(1, &["KE"]) }, member(2, &["BJ"]), member(3, &["CR"]), member(4, &[])],
                areas,
                next_number: 1,
                ..Room::default()
            };
            let track = |number| Track { number, ..Track::default() };
            Table { guest: room.clone(), room, picture: Picture { time_s: 10.0, tracks: vec![track(7), track(8)], ..Picture::default() } }
        }

        fn ask(&mut self, id: MemberId, ask: Ask) -> Result<(), Refusal> {
            self.picture.time_s += 1.0;
            let changes = Judge { room: &mut self.room, picture: &self.picture }.ask(id, ask)?;
            changes.into_iter().for_each(|change| self.guest.apply(change));
            assert_eq!(self.room, self.guest);
            Ok(())
        }

        fn orders(&mut self, id: MemberId, track: u32, orders: Vec<Order>) -> Result<(), Refusal> {
            self.ask(id, Ask::Orders { subject: Subject::Track(track), orders, anyway: false })
        }

        fn work(&self, id: MemberId, track: u32) -> Work {
            let contacts = self.room.contacts_for(id, &self.picture, &[], &self.room.board());
            contacts.into_iter().find(|contact| contact.track.number == track).unwrap().work
        }

        fn states(&self, track: u32) -> [ControlState; 3] {
            [1, 2, 3].map(|id| self.work(id, track).state)
        }
    }

    use ControlState::{Announced, Assumed, Concerned, NotConcerned};

    #[test]
    fn a_flight_is_taken_offered_accepted_or_refused() {
        let mut table = Table::new();
        table.orders(1, 7, vec![Order::Assume]).unwrap();
        assert_eq!(table.states(7), [Assumed, NotConcerned, NotConcerned]);
        assert_eq!(table.orders(2, 7, vec![Order::Assume]), Err(Refusal::HeldBy("KE".into())));
        assert_eq!(table.orders(2, 7, vec![Order::Transfer("CR".into())]), Err(Refusal::HeldBy("KE".into())));
        table.orders(1, 7, vec![Order::Transfer("BJ".into())]).unwrap();
        assert_eq!(table.states(7), [Assumed, Announced, NotConcerned]);
        // it is not for the tower to answer
        assert_eq!(table.orders(3, 7, vec![Order::Assume]), Err(Refusal::HeldBy("KE".into())));
        table.orders(2, 7, vec![Order::RefuseOffer { by: String::new(), word: "Range closed".into() }]).unwrap();
        assert_eq!((table.states(7), table.work(1, 7).handover.refusal.unwrap().word.as_str()), ([Assumed, NotConcerned, NotConcerned], "Range closed"));
        table.orders(1, 7, vec![Order::Transfer("BJ".into())]).unwrap();
        table.orders(2, 7, vec![Order::Assume]).unwrap();
        assert_eq!(table.states(7), [Concerned, Assumed, NotConcerned]);
        assert_eq!(table.orders(1, 7, vec![Order::Release]), Err(Refusal::HeldBy("BJ".into())));
    }

    #[test]
    fn an_order_to_a_free_flight_takes_it_and_one_to_a_neighbours_is_told() {
        let mut table = Table::new();
        assert_eq!(table.orders(4, 7, vec![Order::Level(100)]), Err(Refusal::NoPosition));
        table.orders(1, 7, vec![Order::Level(100)]).unwrap();
        assert_eq!((table.states(7)[0], table.work(2, 7).cleared_level), (Assumed, Some(100)));
        assert_eq!(table.orders(2, 7, vec![Order::Level(200)]), Err(Refusal::HeldBy("KE".into())));
        let anyway = Ask::Orders { subject: Subject::Track(7), orders: vec![Order::Level(200)], anyway: true };
        table.ask(2, anyway).unwrap();
        assert_eq!((table.states(7), table.work(1, 7).cleared_level), ([Assumed, NotConcerned, NotConcerned], Some(200)));
        // what it is, anybody may say
        table.orders(3, 7, vec![Order::declare(picture::Identity::Hostile)]).unwrap();
        assert_eq!(table.work(1, 7).declaration.unwrap().author, "CR");
        // the host takes without asking, nobody else
        let take = |anyway| Ask::Orders { subject: Subject::Track(7), orders: vec![Order::Assume], anyway };
        assert!(table.ask(2, take(true)).is_err());
        table.orders(1, 7, vec![Order::Transfer("BJ".into())]).unwrap();
        table.ask(2, take(false)).unwrap();
        table.ask(1, take(true)).unwrap();
        assert_eq!(table.states(7)[0], Assumed);
    }

    #[test]
    fn one_asks_a_neighbour_who_accepts_or_answers_with_something_else() {
        let mut table = Table::new();
        table.orders(1, 7, vec![Order::Assume]).unwrap();
        let ask = |to: &str, level| Order::RequestOf { by: String::new(), to: to.into(), order: Box::new(Order::Level(level)) };
        table.orders(2, 7, vec![ask("KE", 220)]).unwrap();
        assert_eq!(table.orders(3, 7, vec![Order::AcceptRequest]), Err(Refusal::NotThereAnyMore));
        // another level, the other way
        table.orders(1, 7, vec![ask("BJ", 240)]).unwrap();
        table.orders(2, 7, vec![Order::AcceptRequest]).unwrap();
        assert_eq!((table.work(1, 7).cleared_level, table.work(1, 7).handover.request, table.states(7)[0]), (Some(240), None, Assumed));
        // nobody asks for a flight itself this way
        let trick = Order::RequestOf { by: String::new(), to: "KE".into(), order: Box::new(Order::Hold { by: "BJ".into() }) };
        assert!(table.orders(2, 7, vec![trick]).is_err());
    }

    #[test]
    fn who_holds_several_positions_moves_flights_between_them() {
        let mut table = Table::new();
        table.orders(2, 7, vec![Order::Assume]).unwrap();
        // nobody holds it: it is closed, and nobody answers for it
        assert_eq!(table.orders(2, 7, vec![Order::Transfer("NA".into())]), Err(Refusal::NobodyAnswers("NA".into())));
        table.ask(1, Ask::Work { positions: vec!["KE".into(), "NA".into()], then: Then::KeepThem }).unwrap();
        table.orders(2, 7, vec![Order::Transfer("NA".into())]).unwrap();
        assert_eq!(table.states(7), [Announced, Assumed, NotConcerned]);
        // it is taken by the one it was offered to, and then goes to the other one at once
        table.orders(1, 7, vec![Order::Assume]).unwrap();
        assert_eq!(table.work(1, 7).handover.holder.as_deref(), Some("NA"));
        table.orders(1, 7, vec![Order::Offer { to: "KE".into() }]).unwrap();
        assert_eq!((table.work(1, 7).handover.holder.as_deref(), table.states(7)[0]), (Some("KE"), Assumed));
        // a free one goes where it was heard, that of a neighbour does not
        table.orders(1, 8, vec![Order::Hold { by: "NA".into() }]).unwrap();
        assert_eq!(table.work(1, 8).handover.holder.as_deref(), Some("NA"));
        assert_eq!(table.orders(2, 8, vec![Order::Offer { to: "BJ".into() }]), Err(Refusal::HeldBy("NA".into())));
        // an order leaves it where it is
        table.orders(1, 8, vec![Order::Level(100)]).unwrap();
        assert_eq!(table.work(1, 8).handover.holder.as_deref(), Some("NA"));
    }

    #[test]
    fn a_position_has_one_person_and_leaving_it_gives_its_flights() {
        let mut table = Table::new();
        let work = |codes: &[&str], then| Ask::Work { positions: codes.iter().map(|code| code.to_string()).collect(), then };
        assert_eq!(table.ask(4, work(&["BJ"], Then::KeepThem)), Err(Refusal::PositionTaken("person2".into())));
        table.orders(2, 7, vec![Order::Assume]).unwrap();
        table.orders(2, 8, vec![Order::Assume]).unwrap();
        table.ask(2, work(&["NA"], Then::KeepThem)).unwrap();
        assert_eq!((table.work(2, 7).handover.holder.as_deref(), table.states(7)[1]), (Some("NA"), Assumed));
        table.ask(2, work(&[], Then::OfferThemTo("KE".into()))).unwrap();
        assert_eq!((table.states(7)[0], table.states(8)[0]), (Announced, Announced));
        // refused although nobody has it any more: it is free
        table.orders(1, 7, vec![Order::RefuseOffer { by: String::new(), word: String::new() }]).unwrap();
        assert_eq!((table.work(1, 7).handover.holder, table.states(7)[0]), (None, NotConcerned));
    }

    #[test]
    fn a_position_that_is_closed_keeps_its_flights_for_whoever_opens_it_next() {
        let mut table = Table::new();
        let work = |codes: &[&str], then| Ask::Work { positions: codes.iter().map(|code| code.to_string()).collect(), then };
        table.ask(1, work(&["KE", "NA"], Then::KeepThem)).unwrap();
        table.orders(1, 7, vec![Order::Hold { by: "NA".into() }]).unwrap();
        table.orders(1, 8, vec![Order::Assume]).unwrap();
        table.ask(1, work(&["KE"], Then::LeaveThem)).unwrap();
        // free for everybody meanwhile, and the other position keeps its own
        assert_eq!((table.states(7), table.work(1, 7).handover.holder, table.states(8)[0]), ([NotConcerned; 3], None, Assumed));
        table.ask(4, work(&["NA"], Then::KeepThem)).unwrap();
        assert_eq!((table.work(4, 7).state, table.work(4, 8).state), (Assumed, NotConcerned));
        assert_eq!(table.room, table.guest);
    }

    #[test]
    fn the_position_of_a_cut_link_can_be_taken_over_with_its_flights() {
        let mut table = Table::new();
        let take = || Ask::Work { positions: vec!["BJ".into()], then: Then::KeepThem };
        table.orders(2, 7, vec![Order::Assume]).unwrap();
        assert_eq!(table.ask(4, take()), Err(Refusal::PositionTaken("person2".into())));
        for room in [&mut table.room, &mut table.guest] {
            room.members[1].lost_unix_s = Some(1);
        }
        table.ask(4, take()).unwrap();
        assert_eq!((table.work(4, 7).state, table.room.positions_of(2).len(), table.room.positions_of(4)), (Assumed, 0, vec!["BJ".to_string()]));
    }

    #[test]
    fn who_is_gone_leaves_their_flights_free() {
        let mut table = Table::new();
        table.orders(2, 7, vec![Order::Assume]).unwrap();
        let changes = Judge { room: &mut table.room, picture: &table.picture }.leave(2);
        changes.into_iter().for_each(|change| table.guest.apply(change));
        assert_eq!(table.room, table.guest);
        assert!(table.work(1, 7).handover.holder.is_none() && table.room.member(2).is_none());
        table.orders(1, 7, vec![Order::Assume]).unwrap();
        assert_eq!(table.states(7)[0], Assumed);
    }

    #[test]
    fn an_area_is_asked_lent_and_given_back() {
        let mut table = Table::new();
        let area = |table: &Table, name: &str| table.room.areas.iter().find(|area| area.name == name).unwrap().clone();
        let known = area(&table, "R-64D");
        assert_eq!(table.ask(2, Ask::Area(Area { state: AreaState::Hot, ..known.clone() })), Err(Refusal::HeldBy("CR".into())));
        table.ask(2, Ask::Area(Area { asked_by: Some("BJ".into()), ..known.clone() })).unwrap();
        assert_eq!((area(&table, "R-64D").asked_by.as_deref(), area(&table, "R-64D").holder.as_str()), (Some("BJ"), "CR"));
        table.ask(3, Ask::Area(Area { holder: "BJ".into(), ..area(&table, "R-64D") })).unwrap();
        assert_eq!((area(&table, "R-64D").asked_by, area(&table, "R-64D").holder.as_str(), area(&table, "R-64D").owner.as_str()), (None, "BJ", "CR"));
        table.ask(2, Ask::Area(Area { state: AreaState::Hot, ..area(&table, "R-64D") })).unwrap();
        assert!(table.ask(3, Ask::Area(Area { state: AreaState::Cold, ..area(&table, "R-64D") })).is_err());
    }

    #[test]
    fn areas_follow_who_is_cleared_in_them() {
        let mut table = Table::new();
        let state = |table: &Table| table.room.areas[1].state;
        let check_in = |is_cleared| Order::CheckIn(CheckIn { areas: vec!["R-61A".into()], until_s: Some(37_800), is_cleared, ..CheckIn::default() });
        table.orders(2, 7, vec![check_in(false)]).unwrap();
        assert_eq!((table.states(7)[1], state(&table)), (Assumed, AreaState::Cold));
        table.orders(2, 7, vec![check_in(true)]).unwrap();
        table.orders(2, 8, vec![check_in(true)]).unwrap();
        assert_eq!((state(&table), table.room.areas[1].until_s), (AreaState::Hot, Some(37_800)));
        table.orders(2, 7, vec![Order::CheckOut]).unwrap();
        assert_eq!(state(&table), AreaState::Hot);
        table.orders(2, 8, vec![Order::CheckOut]).unwrap();
        assert_eq!((state(&table), table.room.areas[1].until_s), (AreaState::Cold, None));
        // taken back, both ways
        table.ask(2, Ask::Undo).unwrap();
        assert_eq!(state(&table), AreaState::Hot);
        table.orders(2, 8, vec![Order::CheckOut]).unwrap();
        table.orders(2, 7, vec![check_in(true)]).unwrap();
        table.ask(2, Ask::Undo).unwrap();
        assert_eq!(state(&table), AreaState::Cold);
    }

    #[test]
    fn one_takes_back_ones_own_last_gesture_unless_somebody_went_on() {
        let mut table = Table::new();
        table.orders(1, 7, vec![Order::Level(100)]).unwrap();
        table.orders(2, 8, vec![Order::Level(50)]).unwrap();
        // the radio heard the pilot: that is no gesture
        table.orders(1, 7, vec![Order::HeardOnFrequency]).unwrap();
        table.ask(1, Ask::Undo).unwrap();
        assert_eq!((table.states(7)[0], table.work(1, 8).cleared_level), (NotConcerned, Some(50)));
        table.orders(1, 7, vec![Order::Assume]).unwrap();
        table.orders(1, 7, vec![Order::Transfer("BJ".into())]).unwrap();
        table.orders(2, 7, vec![Order::Assume]).unwrap();
        assert_eq!(table.ask(1, Ask::Undo), Err(Refusal::ChangedSince));
        assert_eq!(table.ask(3, Ask::Undo), Err(Refusal::NothingToUndo));
    }

    #[test]
    fn messages_are_for_whom_they_are_written_to() {
        let mut table = Table::new();
        let say = |to, text: &str| Ask::Say { to, about: None, text: text.into() };
        table.ask(1, say(To::Position("BJ".into()), " Range hot? \n")).unwrap();
        let message = table.room.messages[0].clone();
        assert_eq!((message.text.as_str(), [1, 2, 3, 4].map(|id| table.room.is_for(&message, id))), ("Range hot?", [true, true, false, false]));
        table.ask(4, say(To::Everybody, "hello")).unwrap();
        table.ask(4, say(To::Everybody, "  ")).unwrap();
        assert_eq!(table.room.messages.len(), 2);
        assert!((1..=4).all(|id| table.room.is_for(&table.room.messages[1], id)));
    }

    #[test]
    fn who_holds_several_positions_writes_as_the_one_that_is_concerned() {
        let mut table = Table::new();
        table.ask(1, Ask::Work { positions: vec!["KE".into(), "NA".into()], then: Then::KeepThem }).unwrap();
        let say = |to: &str, about: Option<u32>| Ask::Say { to: To::Position(to.into()), about: about.map(|number| (Subject::Track(number), String::new())), text: "hello".into() };
        let written_as = |table: &Table| table.room.messages.last().unwrap().position.clone();
        table.ask(1, say("CR", None)).unwrap();
        assert_eq!(written_as(&table), "KE");
        table.ask(3, say("NA", None)).unwrap();
        table.ask(1, say("CR", None)).unwrap();
        assert_eq!(written_as(&table), "NA");
        // another neighbour never wrote to it
        table.ask(1, say("BJ", None)).unwrap();
        assert_eq!(written_as(&table), "KE");
        table.orders(1, 7, vec![Order::Hold { by: "NA".into() }]).unwrap();
        table.ask(1, say("BJ", Some(7))).unwrap();
        assert_eq!(written_as(&table), "NA");
    }

    #[test]
    fn a_finger_on_the_map_goes_away_and_a_line_stays() {
        let mut table = Table::new();
        table.ask(4, Ask::Draw { kind: MarkKind::Here, places: vec![[1.0, 1.0]], text: String::new() }).unwrap();
        table.ask(4, Ask::Draw { kind: MarkKind::Line, places: vec![[1.0, 1.0], [2.0, 2.0]], text: String::new() }).unwrap();
        table.ask(4, Ask::Draw { kind: MarkKind::Zone, places: vec![[1.0, 1.0], [f64::NAN, 2.0]], text: String::new() }).unwrap();
        assert_eq!(table.room.marks.len(), 2);
        table.picture.time_s += 20.0;
        Judge { room: &mut table.room, picture: &table.picture }.tidy();
        assert!(table.room.marks.len() == 1 && table.room.marks[0].kind == MarkKind::Line);
    }
}
