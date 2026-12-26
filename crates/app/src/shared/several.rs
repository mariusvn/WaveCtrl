//! One person often holds several positions, each with its own frequencies, flights and areas (nothing here is "top down"): for which of
//! them a gesture is done. It is a guess that the window shows before, and that one changes with a click.

use picture::chart::Airfield;
use picture::{Contact, Order, PositionKind};
use together::Room;

const METRES_PER_NM: f64 = 1852.0;
/// Within this, a flight is with the tower of the field rather than with whoever keeps the sky around.
const FIELD_RADIUS_NM: f64 = 6.0;
const FIELD_HEIGHT_FT: f64 = 3500.0;

/// What is known of the one who works.
pub struct Desk<'a> {
    pub room: &'a Room,
    pub airfields: &'a [Airfield],
    /// The positions one holds, the main one first.
    pub mine: &'a [String],
}

impl<'a> Desk<'a> {
    fn is_mine(&self, code: &str) -> bool {
        self.mine.iter().any(|mine| mine == code)
    }

    /// Low and close to the field of one of one's towers, else in one of one's areas.
    fn around(&self, contact: &Contact) -> Option<&'a str> {
        let track = &contact.track;
        let is_near = |airfield: &&Airfield| {
            let distance_m = (airfield.position[0] - track.position[0]).hypot(airfield.position[1] - track.position[1]);
            distance_m < FIELD_RADIUS_NM * METRES_PER_NM && track.altitude_ft.is_some_and(|altitude_ft| altitude_ft < airfield.elevation_ft + FIELD_HEIGHT_FT)
        };
        let tower = || {
            let airfield = self.airfields.iter().find(is_near)?;
            let mut mine = self.mine.iter().filter_map(|code| self.room.position(code));
            mine.find(|position| position.airfield == airfield.name).map(|position| position.code.as_str())
        };
        let range = || self.room.areas.iter().filter(|area| self.is_mine(&area.holder)).find(|area| area.contains(track.position, track.altitude_ft)).map(|area| area.holder.as_str());
        tower().or_else(range)
    }

    /// The position that takes a free flight: the one whose frequency its pilot is on, else the one where it flies, else the main one.
    pub fn taker(&self, contact: &Contact, heard_on: Option<&str>) -> Option<&'a str> {
        let heard_on = self.mine.iter().map(String::as_str).find(|code| Some(*code) == heard_on);
        heard_on.or_else(|| self.around(contact)).or(self.mine.first().map(String::as_str))
    }

    /// Where a flight that one holds goes next without leaving one's hands: as its plan says, else where it flies now.
    pub fn next_own(&self, contact: &Contact) -> Option<&'a str> {
        let holder = contact.work.handover.holder.as_deref().filter(|holder| self.is_mine(holder))?;
        let planned = contact.plan.as_ref().map(|plan| plan.next_sector.as_str()).filter(|code| !code.is_empty());
        // the plan names a neighbour: that is where it goes
        let is_there = planned.is_some_and(|code| self.room.holder(code).is_some());
        let next = if is_there { self.mine.iter().map(String::as_str).find(|code| Some(*code) == planned) } else { self.around(contact) };
        next.filter(|code| *code != holder)
    }

    /// The one of one's positions that these orders are for, when it is not said: a check-in is for whoever keeps the area. None: nothing
    /// changes hands.
    pub fn taker_for(&self, contact: &Contact, orders: &[Order], heard_on: Option<&str>) -> Option<&'a str> {
        let handover = &contact.work.handover;
        let is_free = handover.holder.is_none() && handover.offer.is_none();
        let areas = orders.iter().find_map(|order| if let Order::CheckIn(check_in) = order { Some(&check_in.areas) } else { None });
        let keeper = areas.and_then(|areas| self.room.areas.iter().find(|area| areas.contains(&area.name) && self.is_mine(&area.holder))).map(|area| area.holder.as_str());
        if !is_free {
            let is_held_by_another_of_mine = |keeper: &&str| handover.offer.is_none() && handover.holder.as_deref().is_some_and(|holder| self.is_mine(holder) && holder != *keeper);
            return keeper.filter(is_held_by_another_of_mine);
        }
        let takes = |order: &Order| matches!(order, Order::Assume | Order::Level(_) | Order::Heading(_) | Order::Speed(_) | Order::Direct(_) | Order::Approach(_) | Order::CheckIn(_));
        orders.iter().any(takes).then(|| keeper.or_else(|| self.taker(contact, heard_on)))?
    }

    /// The position that asks for an area or draws one: a range control before a tower.
    pub fn for_areas(&self) -> Option<&'a str> {
        let is_range = |code: &&String| self.room.position(code).is_some_and(|position| position.kind == PositionKind::Range);
        self.mine.iter().find(is_range).or(self.mine.first()).map(String::as_str)
    }

    /// The field that one works on, whichever of one's positions does.
    pub fn airfield(&self) -> Option<&'a str> {
        self.mine.iter().filter_map(|code| self.room.position(code)).map(|position| position.airfield.as_str()).find(|name| !name.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use picture::chart::{Pattern, Runway};
    use picture::{Area, CheckIn, ControlState, Position, Track};

    use together::Member;

    /// 1 holds the control, the range and the tower of Creech; 2 holds Nellis.
    fn room() -> Room {
        let position = |code: &str, kind, airfield: &str| Position { code: code.into(), kind, airfield: airfield.into(), ..Position::default() };
        let square = |name: &str, holder: &str, west: f64| Area { name: name.into(), holder: holder.into(), limits: vec![[west, 0.0], [west + 50e3, 0.0], [west + 50e3, 50e3], [west, 50e3]], ..Area::default() };
        let member = |id, codes: &[&str]| Member { id, positions: codes.iter().map(|code| code.to_string()).collect(), ..Member::default() };
        Room {
            positions: vec![position("KE", PositionKind::Radar, ""), position("BJ", PositionKind::Range, ""), position("CR", PositionKind::Airfield, "Creech"), position("NT", PositionKind::Airfield, "Nellis")],
            members: vec![member(1, &["KE", "BJ", "CR"]), member(2, &["NT"])],
            areas: vec![square("R-61A", "BJ", 0.0), square("R-64D", "CR", 100e3)],
            ..Room::default()
        }
    }

    fn at(x_m: f64, altitude_ft: f64, holder: Option<&str>) -> Contact {
        let mut contact = Contact { track: Track { number: 7, position: [x_m, 10e3], altitude_ft: Some(altitude_ft), ..Track::default() }, ..Contact::default() };
        contact.work.handover.holder = holder.map(str::to_string);
        contact.work.state = if holder.is_some() { ControlState::Assumed } else { ControlState::NotConcerned };
        contact
    }

    fn with_desk(check: impl Fn(&Desk)) {
        let room = room();
        let airfields = [Airfield {
            name: "Creech".into(),
            code: String::new(),
            position: [-30e3, 10e3],
            elevation_ft: 3000.0,
            runway: Runway { name: "08".into(), true_heading_deg: 80.0, length_ft: 9000.0, glide_path_deg: 3.0, decision_altitude_ft: 200.0 },
            other_runways: Vec::new(),
            pattern: Pattern::default(),
        }];
        check(&Desk { room: &room, airfields: &airfields, mine: &room.members[0].positions });
    }

    #[test]
    fn a_free_flight_goes_to_the_position_that_works_there() {
        with_desk(|desk| {
            let taker = |x_m, altitude_ft, heard_on| desk.taker(&at(x_m, altitude_ft, None), heard_on).unwrap().to_string();
            assert_eq!((taker(-28e3, 4000.0, None), taker(-28e3, 20_000.0, None), taker(10e3, 20_000.0, None)), ("CR".into(), "KE".into(), "BJ".into()));
            // the pilot says better, but not on the frequency of a neighbour
            assert_eq!((taker(10e3, 20_000.0, Some("CR")), taker(10e3, 20_000.0, Some("NT"))), ("CR".into(), "BJ".into()));
        });
    }

    #[test]
    fn a_check_in_is_for_whoever_keeps_the_area() {
        with_desk(|desk| {
            let check_in = |area: &str| vec![Order::CheckIn(CheckIn { areas: vec![area.into()], ..CheckIn::default() })];
            let far = |holder| at(-200e3, 20_000.0, holder);
            assert_eq!((desk.taker_for(&far(None), &check_in("R-61A"), None), desk.taker_for(&far(Some("KE")), &check_in("R-64D"), None)), (Some("BJ"), Some("CR")));
            // it is there already, or somebody else has it
            assert_eq!((desk.taker_for(&far(Some("BJ")), &check_in("R-61A"), None), desk.taker_for(&far(Some("NT")), &check_in("R-61A"), None)), (None, None));
            // an order leaves a flight where it is, and a note takes nothing
            assert_eq!((desk.taker_for(&far(Some("KE")), &[Order::Level(100)], None), desk.taker_for(&far(None), &[Order::Note("late".into())], None)), (None, None));
        });
    }

    #[test]
    fn a_flight_goes_on_to_the_next_of_ones_positions() {
        with_desk(|desk| {
            assert_eq!((desk.next_own(&at(10e3, 20_000.0, Some("KE"))), desk.next_own(&at(-28e3, 4000.0, Some("BJ")))), (Some("BJ"), Some("CR")));
            assert_eq!((desk.next_own(&at(10e3, 20_000.0, Some("BJ"))), desk.next_own(&at(10e3, 20_000.0, Some("NT")))), (None, None));
            let plan = |next: &str| Some(std::sync::Arc::new(picture::FlightPlan { next_sector: next.into(), ..picture::FlightPlan::default() }));
            // the plan goes before the place, unless nobody answers there
            let planned = |next: &str| desk.next_own(&Contact { plan: plan(next), ..at(10e3, 20_000.0, Some("KE")) }).map(str::to_string);
            assert_eq!((planned("CR"), planned("NT"), planned("NA")), (Some("CR".into()), None, Some("BJ".into())));
        });
    }

    #[test]
    fn areas_are_asked_by_the_range_control_and_the_board_opens_on_ones_field() {
        with_desk(|desk| assert_eq!((desk.for_areas(), desk.airfield()), (Some("BJ"), Some("Creech"))));
    }
}
