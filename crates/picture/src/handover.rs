//! What controllers who work together do with one flight: who holds it, to whom it is offered, what is asked about it, and its stay on the
//! ranges. A position holds a flight, never a person (docs/TOGETHER.md).

use crate::flight::{ControlState, Order, Work};
use serde::{Deserialize, Serialize};

/// Code of a position: "BJ".
pub type PositionCode = String;

/// To another position, which has not answered yet. The flight stays with its holder until then.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    pub to: PositionCode,
    pub since_s: f64,
}

/// The last offer that was refused: its holder must read it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Refusal {
    pub by: PositionCode,
    pub word: String,
    pub time_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PointAnswer {
    Seen,
    Unable,
}

/// "Look at this one, it stays mine."
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PointOut {
    pub by: PositionCode,
    pub to: PositionCode,
    pub since_s: f64,
    pub answer: Option<PointAnswer>,
}

/// One position asks another for an order: a level, a heading, a speed, a point. A counter-offer is another request, the other way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub by: PositionCode,
    pub to: PositionCode,
    pub order: Box<Order>,
    pub since_s: f64,
}

/// What the leader says to the range control before entering (AFMAN 13-212, NTTR addendum A, A10.4.1).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CheckIn {
    pub aircraft_count: u8,
    /// Names of the areas.
    pub areas: Vec<String>,
    /// Second of the day at which they leave.
    pub until_s: Option<u32>,
    /// MHz, where they can be reached meanwhile.
    pub frequency: String,
    pub remarks: String,
    /// "Cleared tactical": in the areas, on their own frequency, separating themselves.
    pub is_cleared: bool,
    pub time_s: f64,
}

/// What `Work` keeps of all this.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Handover {
    pub holder: Option<PositionCode>,
    /// Who had it before: they see it go.
    pub former_holder: Option<PositionCode>,
    pub offer: Option<Offer>,
    pub refusal: Option<Refusal>,
    pub point_out: Option<PointOut>,
    pub request: Option<Request>,
    pub check_in: Option<CheckIn>,
    /// Its holder checked it out: it leaves the ranges, and goes back to whoever sent it.
    pub is_done_there: bool,
    /// Its pilot was heard on the frequency of its holder since that one has it.
    pub is_on_frequency: bool,
}

impl Handover {
    pub(crate) fn hold(&mut self, by: PositionCode) {
        if self.holder.as_ref() != Some(&by) {
            self.former_holder = self.holder.replace(by);
            (self.is_on_frequency, self.is_done_there) = (false, false);
        }
        (self.offer, self.refusal) = (None, None);
    }

    pub(crate) fn let_go(&mut self) {
        self.former_holder = self.holder.take();
        (self.offer, self.refusal, self.is_on_frequency) = (None, None, false);
    }

    /// Alone on its range, or with others who separate themselves.
    pub fn is_cleared_on(&self, area: &str) -> bool {
        self.check_in.as_ref().is_some_and(|check_in| check_in.is_cleared && check_in.areas.iter().any(|name| name == area))
    }

    /// Two flights cleared in the same area separate themselves (MARSA).
    pub fn shares_area_with(&self, other: &Handover) -> bool {
        self.check_in.as_ref().is_some_and(|check_in| check_in.areas.iter().any(|area| self.is_cleared_on(area) && other.is_cleared_on(area)))
    }
}

/// Who looks: the positions whose flights are theirs, and those that somebody answers for. A flight held by nobody who is there is free.
pub struct Viewer<'a> {
    pub mine: &'a [PositionCode],
    pub is_answered: &'a dyn Fn(&str) -> bool,
}

impl Work {
    /// The state of the flight for this viewer: the same flight is mine for one and a neighbour's for another.
    pub fn seen_by(&mut self, viewer: &Viewer) {
        let is_mine = |code: &str| viewer.mine.iter().any(|mine| mine == code);
        let handover = &mut self.handover;
        if handover.holder.as_ref().is_some_and(|holder| !(viewer.is_answered)(holder)) && handover.offer.is_none() {
            handover.holder = None;
        }
        let holder = handover.holder.as_deref();
        let is_offered = handover.offer.as_ref().is_some_and(|offer| is_mine(&offer.to));
        let is_shown_to_me = handover.point_out.as_ref().is_some_and(|point_out| is_mine(&point_out.to));
        self.state = match holder {
            // even when one answers for the position that offers it: one has not taken it yet
            _ if is_offered => ControlState::Announced,
            Some(holder) if is_mine(holder) => ControlState::Assumed,
            Some(_) if is_shown_to_me || handover.former_holder.as_deref().is_some_and(is_mine) => ControlState::Concerned,
            _ => ControlState::NotConcerned,
        };
        // who holds several positions reads which one has it
        self.transferred_to = holder.filter(|holder| !is_mine(holder) || viewer.mine.len() > 1).map(str::to_string);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flight::{Board, Command, Subject};

    fn after(orders: &[Order], mine: &[&str]) -> Work {
        let command = |(second, order): (usize, &Order)| Command { time_s: second as f64, subject: Subject::Track(1), order: order.clone() };
        let mut work = Board::new(orders.iter().enumerate().map(command).collect()).works_at(100.0).remove(&Subject::Track(1)).unwrap();
        let mine: Vec<String> = mine.iter().map(|code| code.to_string()).collect();
        work.seen_by(&Viewer { mine: &mine, is_answered: &|code| code != "GONE" });
        work
    }

    #[test]
    fn a_flight_goes_from_one_position_to_another() {
        let hold = Order::Hold { by: "KE".into() };
        let offer = Order::Offer { to: "BJ".into() };
        let states = |orders: &[Order]| [after(orders, &["KE"]).state, after(orders, &["BJ"]).state, after(orders, &["NT"]).state];
        use ControlState::*;
        assert_eq!(states(&[hold.clone()]), [Assumed, NotConcerned, NotConcerned]);
        assert_eq!(states(&[hold.clone(), offer.clone()]), [Assumed, Announced, NotConcerned]);
        assert_eq!(states(&[hold.clone(), offer.clone(), Order::Hold { by: "BJ".into() }]), [Concerned, Assumed, NotConcerned]);
        let refused = after(&[hold.clone(), offer.clone(), Order::RefuseOffer { by: "BJ".into(), word: "full".into() }], &["KE"]);
        assert_eq!((refused.state, refused.handover.offer.as_ref(), refused.handover.refusal.unwrap().word.as_str()), (Assumed, None, "full"));
        assert_eq!(states(&[hold.clone(), offer, Order::TakeBackOffer]), [Assumed, NotConcerned, NotConcerned]);
        // the neighbours read who has it
        assert_eq!(after(&[hold], &["BJ"]).transferred_to.as_deref(), Some("KE"));
    }

    #[test]
    fn a_flight_of_nobody_who_is_there_is_free() {
        let work = after(&[Order::Hold { by: "GONE".into() }], &["BJ"]);
        assert_eq!((work.state, work.handover.holder, work.transferred_to), (ControlState::NotConcerned, None, None));
    }

    #[test]
    fn what_is_asked_becomes_an_order_once_accepted() {
        let ask = Order::RequestOf { by: "BJ".into(), to: "KE".into(), order: Box::new(Order::Level(220)) };
        assert_eq!(after(&[ask.clone()], &[]).handover.request.unwrap().order, Box::new(Order::Level(220)));
        let accepted = after(&[ask.clone(), Order::AcceptRequest], &[]);
        assert_eq!((accepted.cleared_level, accepted.handover.request), (Some(220), None));
        assert_eq!(after(&[ask, Order::RefuseRequest], &[]).cleared_level, None);
    }

    #[test]
    fn who_is_cleared_on_the_same_range_separates_themselves() {
        let on = |area: &str, is_cleared| after(&[Order::CheckIn(CheckIn { areas: vec![area.into()], is_cleared, ..CheckIn::default() })], &[]).handover;
        assert!(on("R-61A", true).shares_area_with(&on("R-61A", true)));
        assert!(!on("R-61A", true).shares_area_with(&on("R-61A", false)) && !on("R-61A", true).shares_area_with(&on("R-61B", true)));
        assert_eq!(after(&[Order::CheckIn(CheckIn::default()), Order::CheckOut], &[]).handover.check_in, None);
        assert!(after(&[Order::CheckIn(CheckIn::default()), Order::CheckOut], &[]).handover.is_done_there);
        // whoever takes it next begins anew
        assert!(!after(&[Order::CheckOut, Order::Hold { by: "KE".into() }], &[]).handover.is_done_there);
    }
}
