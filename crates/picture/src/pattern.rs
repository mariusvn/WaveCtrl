//! The military overhead pattern: down the axis at pattern altitude, a hard turn of 180° over the runway, downwind, then one descending
//! turn to a short final. Where a flight is in it is told from its track alone: position, movement, and altitude when a radar gave it.

use crate::chart::Airfield;
use crate::geometry::{self, METRES_PER_FOOT, METRES_PER_NM, MPS_PER_KNOT};
use crate::{Approach, BreakSide, Contact, Flat, Track};
use std::f64::consts::PI;

/// The glide path crosses the threshold at this height: the touchdown point is where it then meets the runway.
pub const THRESHOLD_CROSSING_FT: f64 = 50.0;
const FEET_PER_NM: f64 = METRES_PER_NM / METRES_PER_FOOT;

/// Length of the final, and so how far before the touchdown point the base turn begins.
const FINAL_NM: f64 = 1.0;
/// Load of an ordinary break, and what the turn loses in width because the aircraft slows down in it.
const BREAK_LOAD: f64 = 3.0;
const SLOWING_SHARE: f64 = 0.85;
/// Distance between the runway and the downwind, whatever the speed.
const WIDTHS_NM: [f64; 2] = [0.8, 1.5];
const USUAL_WIDTH_NM: f64 = 1.1;
/// Speeds on the way: of the initial when it is not known, downwind, in the base turn, on final.
const INITIAL_KT: f64 = 350.0;
const DOWNWIND_KT: f64 = 200.0;
const BASE_KT: f64 = 160.0;
const FINAL_KT: f64 = 145.0;

/// Degrees from the runway's heading within which an aircraft flies along it, and from which it flies back.
const ALONG_DEG: f64 = 30.0;
const BACK_DEG: f64 = 150.0;
/// The estimated course passes 180° for a while at the end of the break: the base turn has begun once this much of a turn is left.
const BASE_DEG: f64 = 140.0;
/// What a leg already entered keeps on every side before the aircraft is said to have gone back to the one before.
const HOLD_DEG: f64 = 25.0;
const HOLD_NM: f64 = 0.4;
/// Of the axis: an aircraft within this is on it.
const AXIS_NM: f64 = 0.6;
/// Under this share of the pattern's height, along the runway, it comes to land.
const LOW_SHARE: f64 = 0.6;
/// The pattern is not flown higher than this share of its height.
const HIGH_SHARE: f64 = 1.5;
/// A flight without a plan is bound for the runway it was cleared to only this near.
const NEAR_NM: f64 = 30.0;
/// Nobody lands from farther than this, by the final or by the initial point.
const LANDING_WITHIN_NM: f64 = 25.0;

/// In the order they are flown.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Leg {
    /// Cleared for the overhead, on its way to the initial point.
    Inbound,
    /// Along the axis at pattern altitude.
    Initial,
    /// In the hard turn over the runway.
    Break,
    Downwind,
    /// In the descending turn.
    Base,
    Final,
    /// On the runway, or a few feet above it.
    Landed,
}

/// Where a flight is in the pattern.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub leg: Leg,
    pub side: BreakSide,
    /// Still to fly on this leg, then along the pattern to the touchdown point.
    pub leg_nm: f64,
    pub to_go_nm: f64,
    pub to_go_s: f64,
    /// Between the runway and its downwind.
    pub width_nm: f64,
}

/// The pattern as it should be flown.
#[derive(Clone, Copy, Debug)]
pub struct Shape<'a> {
    pub airfield: &'a Airfield,
    pub side: BreakSide,
    pub width_nm: f64,
}

fn half_turn_nm(width_nm: f64) -> f64 {
    PI * width_nm / 2.0
}

impl<'a> Shape<'a> {
    pub fn new(airfield: &'a Airfield, side: BreakSide) -> Shape<'a> {
        Shape { airfield, side, width_nm: USUAL_WIDTH_NM }
    }

    /// From the threshold to the touchdown point.
    fn threshold_nm(&self) -> f64 {
        THRESHOLD_CROSSING_FT / self.airfield.runway.glide_path_deg.to_radians().tan() / FEET_PER_NM
    }

    /// Nautical miles past the touchdown point along the runway's heading, and away from the axis towards the side of the pattern.
    pub fn seen(&self, position: Flat) -> [f64; 2] {
        let [before_threshold_m, right_m] = self.airfield.along_and_right_of_final(position);
        let aside_m = if self.side == BreakSide::Left { -right_m } else { right_m };
        [-before_threshold_m / METRES_PER_NM - self.threshold_nm(), aside_m / METRES_PER_NM]
    }

    /// The other way.
    pub fn point(&self, past_nm: f64, aside_nm: f64) -> Flat {
        let heading_deg = self.airfield.runway.true_heading_deg;
        let on_axis = geometry::offset(self.airfield.threshold(), heading_deg, (past_nm + self.threshold_nm()) * METRES_PER_NM);
        let aside_deg = if self.side == BreakSide::Left { heading_deg - 90.0 } else { heading_deg + 90.0 };
        geometry::offset(on_axis, aside_deg, aside_nm * METRES_PER_NM)
    }

    /// These three are places on the axis, as `seen` counts them.
    pub fn initial_nm(&self) -> f64 {
        -self.airfield.pattern.initial_nm - self.threshold_nm()
    }

    pub fn break_nm(&self) -> f64 {
        self.runway_end_nm() - self.airfield.runway.length_ft / FEET_PER_NM / 2.0
    }

    pub fn runway_end_nm(&self) -> f64 {
        self.airfield.runway.length_ft / FEET_PER_NM - self.threshold_nm()
    }

    pub fn altitude_ft(&self) -> f64 {
        self.airfield.elevation_ft + self.airfield.pattern.height_ft
    }

    /// What is left to fly at the start of the initial, of the break, of the downwind, of the base turn and of the final.
    pub fn starts_nm(&self) -> [f64; 5] {
        let base_nm = half_turn_nm(self.width_nm) + FINAL_NM;
        let downwind_nm = base_nm + self.break_nm() + FINAL_NM;
        let break_nm = downwind_nm + half_turn_nm(self.width_nm);
        [break_nm + self.break_nm() - self.initial_nm(), break_nm, downwind_nm, base_nm, FINAL_NM]
    }

    /// Level until the base turn, then down to the runway.
    pub fn ideal_altitude_ft(&self, to_go_nm: f64) -> f64 {
        self.airfield.elevation_ft + self.airfield.pattern.height_ft * (to_go_nm / self.starts_nm()[3]).clamp(0.0, 1.0)
    }

    /// From the break to the touchdown point, as points close enough to be joined by lines.
    pub fn oval(&self) -> Vec<Flat> {
        const STEPS: u32 = 16;
        let radius_nm = self.width_nm / 2.0;
        let half_turn = |centre_nm: f64, start: f64| {
            (0..=STEPS).map(move |step| {
                let (sine, cosine) = (start + PI * step as f64 / STEPS as f64).sin_cos();
                self.point(centre_nm + radius_nm * sine, radius_nm - radius_nm * cosine)
            })
        };
        half_turn(self.break_nm(), 0.0).chain(half_turn(-FINAL_NM, PI)).chain([self.point(0.0, 0.0)]).collect()
    }
}

/// What one look at a track tells of it, seen from the pattern.
struct Look {
    past_nm: f64,
    aside_nm: f64,
    /// From the runway's heading towards the side of the pattern: -180 to 180.
    turned_deg: f64,
    speed_kt: f64,
    /// Above the airfield, as a share of the pattern's.
    height_share: Option<f64>,
    is_low: bool,
}

impl Look {
    fn new(shape: &Shape, track: &Track, before: Option<Leg>) -> Look {
        let [past_nm, aside_nm] = shape.seen(track.position);
        let right_deg = (track.course_deg() - shape.airfield.runway.true_heading_deg + 180.0).rem_euclid(360.0) - 180.0;
        let speed_kt = track.speed_kt();
        let height_share = track.altitude_ft.map(|altitude_ft| (altitude_ft - shape.airfield.elevation_ft) / shape.airfield.pattern.height_ft);
        // after a long downwind the final is long too, and higher
        let was_landing = before.is_some_and(|leg| leg >= Leg::Base) && past_nm < 0.0 && height_share.map_or(speed_kt < 320.0, |share| share < 1.0);
        Look {
            past_nm,
            aside_nm,
            turned_deg: if shape.side == BreakSide::Left { -right_deg } else { right_deg },
            speed_kt,
            height_share,
            is_low: height_share.map_or(speed_kt < 190.0, |share| share < LOW_SHARE) || was_landing,
        }
    }

    /// Whether it may be on that leg, with `deg` and `nm` of tolerance around it.
    fn fits(&self, shape: &Shape, leg: Leg, deg: f64, nm: f64) -> bool {
        let is_along = self.turned_deg.abs() <= ALONG_DEG + deg;
        let is_on_axis = self.aside_nm.abs() <= AXIS_NM + nm;
        let is_past = |from_nm: f64, to_nm: f64| (from_nm - nm..=to_nm + nm).contains(&self.past_nm);
        let is_aside = |from_nm: f64, to_nm: f64| (from_nm - nm..=to_nm + nm).contains(&self.aside_nm);
        let is_at_pattern_height = self.height_share.is_none_or(|share| share < HIGH_SHARE);
        let end_nm = shape.runway_end_nm();
        match leg {
            Leg::Inbound => false,
            Leg::Initial => is_along && is_on_axis && is_past(shape.initial_nm() - 0.3, end_nm + 0.3) && !self.is_low,
            Leg::Break => (ALONG_DEG - deg..BACK_DEG + deg).contains(&self.turned_deg) && is_past(-1.5, end_nm + 3.0) && is_aside(-0.4, 2.5) && is_at_pattern_height && !self.is_low,
            Leg::Downwind => (self.turned_deg >= BACK_DEG - deg || self.turned_deg <= deg - BASE_DEG) && is_past(-6.0, end_nm + 3.0) && is_aside(0.4, 3.0) && is_at_pattern_height,
            Leg::Base => (-BASE_DEG - deg..-ALONG_DEG + deg).contains(&self.turned_deg) && is_past(-7.0, -0.4) && is_aside(-0.4, 3.0) && is_at_pattern_height,
            Leg::Final => is_along && is_on_axis && is_past(-7.0, 0.0) && self.is_low,
            Leg::Landed => is_along && is_on_axis && self.past_nm > 0.0 && is_past(0.0, end_nm + 0.3) && self.is_low,
        }
    }

    fn leg(&self, shape: &Shape, before: Option<Leg>) -> Leg {
        const LAST_FIRST: [Leg; 6] = [Leg::Landed, Leg::Final, Leg::Base, Leg::Downwind, Leg::Break, Leg::Initial];
        let now = LAST_FIRST.into_iter().find(|&leg| self.fits(shape, leg, 0.0, 0.0)).unwrap_or(Leg::Inbound);
        let Some(before) = before else { return now };
        // the estimated course trembles and is late: a leg is left backwards only when it is out of question
        let is_kept = match now {
            // between two legs
            Leg::Inbound if before >= Leg::Break => {
                (-7.0..shape.runway_end_nm() + 3.0).contains(&self.past_nm) && (-1.0..3.0).contains(&self.aside_nm) && self.height_share.is_none_or(|share| share < HIGH_SHARE)
            }
            // nobody turns back from the base turn
            Leg::Break | Leg::Downwind | Leg::Base if before >= Leg::Base => true,
            _ => false,
        };
        if now < before && (is_kept || self.fits(shape, before, HOLD_DEG, HOLD_NM)) {
            return before;
        }
        match (before, now) {
            // on its way to the initial point it may cross the axis, which is no base turn
            (Leg::Inbound | Leg::Initial, Leg::Base) => Leg::Inbound,
            (Leg::Break, Leg::Base) => Leg::Break,
            _ => now,
        }
    }

    /// Nobody cleared it, but nothing else looks like this: along the axis, level at pattern altitude, and far too fast to land.
    fn is_clearly_initial(&self, shape: &Shape, track: &Track) -> bool {
        let is_level = track.climb_fpm.is_none_or(|climb_fpm| climb_fpm.abs() < 1000.0);
        let is_straight = self.turned_deg.abs() <= 12.0 && self.aside_nm.abs() <= 0.3 && self.past_nm < shape.runway_end_nm() && self.past_nm > shape.initial_nm();
        let glide_ft = (-self.past_nm).max(0.0) * FEET_PER_NM * shape.airfield.runway.glide_path_deg.to_radians().tan();
        let pattern_ft = shape.airfield.pattern.height_ft;
        let is_in_the_air = match self.height_share {
            Some(share) => self.speed_kt >= 250.0 && ((share - 1.0) * pattern_ft).abs() <= 400.0 && share * pattern_ft > glide_ft + 300.0,
            None => self.speed_kt >= 280.0 && self.past_nm > -2.5,
        };
        is_level && is_straight && is_in_the_air
    }
}

/// The side that a controller or its plan gave to a flight that comes to this airfield by the overhead.
pub fn cleared_side(airfield: &Airfield, contact: &Contact) -> Option<BreakSide> {
    let Approach::Break(side) = contact.approach() else { return None };
    let is_bound_here = match &contact.plan {
        Some(plan) => plan.to == airfield.name || plan.to == airfield.code,
        None => geometry::distance_nm(contact.track.position, airfield.position) < NEAR_NM,
    };
    is_bound_here.then_some(side)
}

/// Where a flight is in the pattern of an airfield. `cleared`: the side it was given, as `cleared_side` says; without it, only a flight
/// that clearly flies the pattern has a place. `before`: its place in the picture before, so that a leg does not flicker.
/// None for a track that nobody refreshes: where it is, is not known.
pub fn place(airfield: &Airfield, track: &Track, cleared: Option<BreakSide>, before: Option<Place>) -> Option<Place> {
    if !track.has_velocity || track.coasting_s.is_some() {
        return None;
    }
    // until it breaks, the last side it was told holds; then, the one it took
    let side = match before {
        Some(before) if before.leg > Leg::Initial || cleared.is_none() => before.side,
        _ => cleared.unwrap_or(airfield.pattern.side),
    };
    let mut shape = Shape::new(airfield, side);
    let leg_before = before.map(|before| before.leg);
    let mut look = Look::new(&shape, track, leg_before);
    // it turns the other way than expected
    let is_over_runway = (-0.5..=shape.runway_end_nm() + 1.0).contains(&look.past_nm);
    if leg_before == Some(Leg::Initial) && is_over_runway && (-120.0..-ALONG_DEG).contains(&look.turned_deg) {
        shape.side = if shape.side == BreakSide::Left { BreakSide::Right } else { BreakSide::Left };
        look = Look::new(&shape, track, leg_before);
    }
    if cleared.is_none() && before.is_none() && !look.is_clearly_initial(&shape, track) {
        return None;
    }
    let leg = look.leg(&shape, leg_before);
    if cleared.is_none() && leg == Leg::Inbound {
        return None;
    }
    // the break decides how wide it is; until then, the speed
    let break_radius_m = (look.speed_kt.clamp(200.0, 450.0) * MPS_PER_KNOT).powi(2) / (9.81 * (BREAK_LOAD * BREAK_LOAD - 1.0).sqrt());
    let usual_width_nm = (2.0 * break_radius_m * SLOWING_SHARE / METRES_PER_NM).clamp(WIDTHS_NM[0], WIDTHS_NM[1]);
    shape.width_nm = match leg {
        Leg::Inbound | Leg::Initial => usual_width_nm,
        // no longer once it turns to base
        Leg::Downwind if look.turned_deg.abs() > 160.0 || before.is_none() => look.aside_nm.clamp(0.6, 2.5),
        Leg::Break => before.map_or(USUAL_WIDTH_NM, |before| before.width_nm.max(look.aside_nm)),
        _ => before.map_or(USUAL_WIDTH_NM, |before| before.width_nm),
    };
    Some(measured(&shape, &look, leg, track.position))
}

/// How long after the leader the last of `others` aircraft may break, in intervals for each: pilots count roughly, and the estimates of
/// two tracks do not tremble together.
const LATEST_INTERVALS: f64 = 2.0;

/// Another aircraft of a flight that breaks one after the other: an echo that answers nothing, close behind the leader in its pattern,
/// when the plan of the leader says that they are several. `leader_place`: that of the leader; `before`: that of the echo, as for `place`.
/// Returns where the echo is. It has no name of its own for all that.
pub fn place_of_companion(airfield: &Airfield, leader: &Contact, leader_place: &Place, echo: &Contact, before: Option<Place>) -> Option<Place> {
    let others = leader.plan.as_ref()?.aircraft_count.saturating_sub(1);
    if others == 0 || leader_place.leg < Leg::Initial || echo.plan.is_some() || echo.track.code.is_some() {
        return None;
    }
    let place = place(airfield, &echo.track, Some(leader_place.side), before).filter(|place| place.leg >= Leg::Initial)?;
    let interval_s = airfield.pattern.break_interval_s.max(1.0);
    let behind_s = place.to_go_s - leader_place.to_go_s;
    (-interval_s..=interval_s * (1.0 + LATEST_INTERVALS * f64::from(others))).contains(&behind_s).then_some(place)
}

/// The same from one look, without what was known before.
pub fn is_companion(airfield: &Airfield, leader: &Contact, echo: &Contact) -> bool {
    let leader_place = place(airfield, &leader.track, cleared_side(airfield, leader), None);
    leader_place.is_some_and(|leader_place| place_of_companion(airfield, leader, &leader_place, echo, None).is_some())
}

/// How much of a half turn lies between the axis and the aircraft. The distance from the axis tells it badly at both ends of the turn,
/// and the course is known late: the truth is between them.
fn turned_share(look: &Look, width_nm: f64) -> f64 {
    let by_distance = (1.0 - 2.0 * look.aside_nm / width_nm).clamp(-1.0, 1.0).acos() / PI;
    (by_distance + look.turned_deg.abs() / 180.0) / 2.0
}

fn measured(shape: &Shape, look: &Look, leg: Leg, position: Flat) -> Place {
    let half_turn_nm = half_turn_nm(shape.width_nm);
    let bulge_nm = |turned_share: f64| shape.width_nm / 2.0 * (PI * turned_share).sin();
    let to_break_nm = (shape.break_nm() - look.past_nm).max(0.0);
    // initial, break, downwind, base, final: what is left of each
    let left_nm = match leg {
        Leg::Inbound => {
            let straight_nm = geometry::distance_nm(position, shape.point(shape.initial_nm(), 0.0));
            [straight_nm + shape.break_nm() - shape.initial_nm(), half_turn_nm, shape.break_nm() + FINAL_NM, half_turn_nm, FINAL_NM]
        }
        Leg::Initial => {
            // past the usual point it will break where it is, unless it has begun to turn
            let turned_share = if to_break_nm > 0.0 { 0.0 } else { (look.turned_deg / 180.0).max(0.0) };
            let downwind_nm = shape.break_nm().max(look.past_nm - bulge_nm(turned_share)) + FINAL_NM;
            [to_break_nm, half_turn_nm * (1.0 - turned_share), downwind_nm, half_turn_nm, FINAL_NM]
        }
        Leg::Break => {
            let turned_share = turned_share(look, shape.width_nm);
            [0.0, half_turn_nm * (1.0 - turned_share), (look.past_nm - bulge_nm(turned_share) + FINAL_NM).max(0.0), half_turn_nm, FINAL_NM]
        }
        Leg::Downwind => {
            let turned_share = if look.turned_deg < 0.0 { 1.0 + look.turned_deg / 180.0 } else { 0.0 };
            let left_nm = half_turn_nm * (1.0 - turned_share);
            [0.0, 0.0, (look.past_nm + FINAL_NM).max(0.0), left_nm, FINAL_NM.max(-look.past_nm - bulge_nm(turned_share))]
        }
        Leg::Base => {
            let left_share = turned_share(look, shape.width_nm);
            [0.0, 0.0, (look.past_nm + FINAL_NM).max(0.0), half_turn_nm * left_share, FINAL_NM.max(-look.past_nm - bulge_nm(left_share))]
        }
        Leg::Final => [0.0, 0.0, 0.0, 0.0, (-look.past_nm).max(0.0)],
        Leg::Landed => [0.0; 5],
    };
    let entry_kt = if leg <= Leg::Initial { look.speed_kt.clamp(DOWNWIND_KT, 450.0) } else { INITIAL_KT };
    let speeds_kt = [entry_kt, (entry_kt + DOWNWIND_KT) / 2.0, DOWNWIND_KT, BASE_KT, FINAL_KT];
    let leg_nm = match leg {
        Leg::Inbound => geometry::distance_nm(position, shape.point(shape.initial_nm(), 0.0)),
        Leg::Landed => 0.0,
        leg => left_nm[leg as usize - Leg::Initial as usize],
    };
    Place {
        leg,
        side: shape.side,
        leg_nm,
        to_go_nm: left_nm.iter().sum(),
        to_go_s: left_nm.iter().zip(speeds_kt).map(|(nm, speed_kt)| nm / speed_kt * 3600.0).sum(),
        width_nm: shape.width_nm,
    }
}

/// The runway a flight comes down to now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Landing {
    /// Index of the airfield.
    pub airfield: usize,
    /// By the overhead, between the initial point and the runway; else on the final.
    pub is_in_pattern: bool,
}

/// As far as one look tells: a flight that nobody cleared for the overhead is not recognised once it has turned.
pub fn landing(airfields: &[Airfield], contact: &Contact) -> Option<Landing> {
    airfields.iter().enumerate().find_map(|(index, airfield)| {
        // a real theatre has a hundred of them
        if geometry::distance_nm(airfield.position, contact.track.position) > LANDING_WITHIN_NM {
            return None;
        }
        if place(airfield, &contact.track, cleared_side(airfield, contact), None).is_some_and(|place| place.leg >= Leg::Initial) {
            return Some(Landing { airfield: index, is_in_pattern: true });
        }
        let is_bound_here = contact.plan.as_ref().is_none_or(|plan| plan.to == airfield.name || plan.to == airfield.code);
        (is_bound_here && is_on_final(airfield, &contact.track)).then_some(Landing { airfield: index, is_in_pattern: false })
    })
}

fn is_on_final(airfield: &Airfield, track: &Track) -> bool {
    if !track.has_velocity || track.coasting_s.is_some() {
        return false;
    }
    let shape = Shape::new(airfield, airfield.pattern.side);
    let look = Look::new(&shape, track, None);
    let to_go_nm = -look.past_nm;
    let glide_ft = to_go_nm * FEET_PER_NM * airfield.runway.glide_path_deg.to_radians().tan();
    look.turned_deg.abs() <= ALONG_DEG
        && (0.0..=12.0).contains(&to_go_nm)
        && look.aside_nm.abs() <= (to_go_nm * 0.09).max(0.2)
        && look.height_share.is_none_or(|share| share * airfield.pattern.height_ft < glide_ft + 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{Pattern, Runway};

    fn kobuleti() -> Airfield {
        let runway = Runway { name: "07".into(), true_heading_deg: 69.0, length_ft: 7870.0, glide_path_deg: 3.0, decision_altitude_ft: 245.0 };
        Airfield { name: "Kobuleti".into(), code: "KBL".into(), position: [-8.3, -18.6].map(|nm| nm * METRES_PER_NM), elevation_ft: 45.0, runway, other_runways: Vec::new(), pattern: Pattern::default() }
    }

    /// The pattern flown as it is drawn, from 3 NM before the initial point: a track every 2 s, trembling as a radar's do.
    fn flown(shape: &Shape, trembling_deg: f64) -> Vec<(f64, Track)> {
        let mut way = vec![shape.point(shape.initial_nm() - 3.0, 0.0)];
        way.extend(shape.oval());
        let length_nm: f64 = way.windows(2).map(|ends| geometry::distance_nm(ends[0], ends[1])).sum();
        let [_, break_nm, downwind_nm, base_nm, final_nm] = shape.starts_nm();
        let at = |to_go_nm: f64| {
            let mut left_nm = length_nm - to_go_nm;
            for ends in way.windows(2) {
                let step_nm = geometry::distance_nm(ends[0], ends[1]);
                if left_nm <= step_nm {
                    return geometry::offset(ends[0], geometry::bearing_deg(ends[0], ends[1]), left_nm * METRES_PER_NM);
                }
                left_nm -= step_nm;
            }
            way[way.len() - 1]
        };
        let (mut to_go_nm, mut time_s, mut tracks) = (length_nm, 0.0, Vec::new());
        while to_go_nm > 0.05 {
            let speed_kt = match to_go_nm {
                nm if nm > break_nm => 350.0,
                nm if nm > downwind_nm => 275.0,
                nm if nm > base_nm => DOWNWIND_KT,
                nm if nm > final_nm => BASE_KT,
                _ => FINAL_KT,
            };
            let trembling = if tracks.len() % 2 == 0 { trembling_deg } else { -trembling_deg };
            let course_deg = geometry::bearing_deg(at(to_go_nm + 0.03), at(to_go_nm - 0.03)) + trembling;
            let position = geometry::offset(at(to_go_nm), course_deg + 90.0, trembling * 10.0);
            let track = Track { position, velocity_mps: geometry::offset([0.0, 0.0], course_deg, speed_kt * MPS_PER_KNOT), has_velocity: true, altitude_ft: Some(shape.ideal_altitude_ft(to_go_nm)), ..Track::default() };
            tracks.push((time_s, track));
            time_s += 2.0;
            to_go_nm -= speed_kt * 2.0 / 3600.0;
        }
        tracks
    }

    fn legs_of(airfield: &Airfield, tracks: &[(f64, Track)], cleared: Option<BreakSide>) -> Vec<Leg> {
        let (mut before, mut legs) = (None, Vec::new());
        for (_, track) in tracks {
            before = place(airfield, track, cleared, before);
            legs.extend(before.map(|place| place.leg));
        }
        legs.dedup();
        legs
    }

    const ALL_LEGS: [Leg; 6] = [Leg::Inbound, Leg::Initial, Leg::Break, Leg::Downwind, Leg::Base, Leg::Final];

    #[test]
    fn every_leg_comes_once_on_either_side_and_without_altitude() {
        let airfield = kobuleti();
        for side in [BreakSide::Left, BreakSide::Right] {
            let mut tracks = flown(&Shape::new(&airfield, side), 6.0);
            assert_eq!(legs_of(&airfield, &tracks, Some(side)), ALL_LEGS, "{side:?}");
            // nobody cleared it: it is recognised on the initial, and whatever its side
            assert_eq!(legs_of(&airfield, &tracks, None), ALL_LEGS[1..], "{side:?}");
            tracks.iter_mut().for_each(|(_, track)| track.altitude_ft = None);
            assert_eq!(legs_of(&airfield, &tracks, Some(side)), ALL_LEGS, "{side:?}, an echo");
        }
    }

    #[test]
    fn the_side_may_be_changed_until_the_break() {
        let airfield = kobuleti();
        let shape = Shape::new(&airfield, BreakSide::Left);
        let tracks = flown(&shape, 0.0);
        let at = |leg: Leg| tracks.iter().find_map(|(_, track)| place(&airfield, track, Some(BreakSide::Left), None).filter(|place| place.leg == leg).map(|place| (track, place))).unwrap();
        for (leg, side) in [(Leg::Inbound, BreakSide::Right), (Leg::Initial, BreakSide::Right), (Leg::Downwind, BreakSide::Left)] {
            let (track, before) = at(leg);
            assert_eq!(place(&airfield, track, Some(BreakSide::Right), Some(before)).unwrap().side, side, "{leg:?}");
        }
    }

    #[test]
    fn what_is_left_to_fly_is_told_in_miles_and_seconds() {
        let airfield = kobuleti();
        let shape = Shape::new(&airfield, BreakSide::Left);
        assert!((shape.starts_nm()[0] - 11.6).abs() < 0.1, "{:?}", shape.starts_nm());
        let tracks = flown(&shape, 0.0);
        let last_s = tracks[tracks.len() - 1].0;
        let mut before: Option<Place> = None;
        for (time_s, track) in &tracks {
            let now = place(&airfield, track, Some(BreakSide::Left), before).unwrap();
            let real_s = last_s - time_s;
            assert!((now.to_go_s - real_s).abs() < 6.0 + 0.1 * real_s, "{now:?}, {real_s} s in fact");
            assert!(before.is_none_or(|before| now.to_go_nm < before.to_go_nm + 0.15), "{before:?} {now:?}");
            before = Some(now);
        }
    }

    #[test]
    fn a_straight_final_is_not_a_break_and_a_lost_track_is_nowhere() {
        let airfield = kobuleti();
        let shape = Shape::new(&airfield, BreakSide::Left);
        let on_final = |to_go_nm: f64, speed_kt: f64, altitude_ft: f64| Track {
            position: shape.point(-to_go_nm, 0.0),
            velocity_mps: geometry::offset([0.0, 0.0], 69.0, speed_kt * MPS_PER_KNOT),
            has_velocity: true,
            altitude_ft: Some(altitude_ft),
            ..Track::default()
        };
        // on the glide path; high and a little fast; level and slow under it
        for track in [on_final(4.0, 160.0, 1318.0), on_final(3.0, 220.0, 1500.0), on_final(5.0, 260.0, 1637.0)] {
            assert_eq!(place(&airfield, &track, None, None), None);
        }
        let initial = on_final(2.0, 350.0, 1545.0);
        assert_eq!(place(&airfield, &initial, None, None).map(|place| place.leg), Some(Leg::Initial));
        assert_eq!(place(&airfield, &Track { coasting_s: Some(12.0), ..initial.clone() }, Some(BreakSide::Left), None), None);

        let airfields = [kobuleti()];
        let landing = |track: Track| landing(&airfields, &Contact { track, ..Contact::default() });
        assert_eq!(landing(initial), Some(Landing { airfield: 0, is_in_pattern: true }));
        assert_eq!(landing(on_final(4.0, 160.0, 1318.0)), Some(Landing { airfield: 0, is_in_pattern: false }));
        assert_eq!(landing(on_final(4.0, 400.0, 9000.0)), None);
    }

    #[test]
    fn the_second_aircraft_of_a_flight_is_told_by_its_place() {
        let airfield = kobuleti();
        let tracks = flown(&Shape::new(&airfield, BreakSide::Left), 0.0);
        let plan = |aircraft_count| crate::FlightPlan { to: "Kobuleti".into(), aircraft_count, approach: Approach::Break(BreakSide::Left), ..crate::FlightPlan::default() };
        let leader = |step: usize, count| Contact { track: tracks[step].1.clone(), plan: Some(std::sync::Arc::new(plan(count))), ..Contact::default() };
        let echo = |step: usize| Contact { track: tracks[step].1.clone(), ..Contact::default() };
        // the leader is in the break or after it, and the other one 6 s behind
        let first = tracks.iter().position(|(_, track)| place(&airfield, track, Some(BreakSide::Left), None).is_some_and(|place| place.leg == Leg::Break)).unwrap();
        let steps = first..tracks.len();
        let found = steps.clone().filter(|&step| is_companion(&airfield, &leader(step, 2), &echo(step - 3))).count();
        // one look alone cannot tell the end of a base turn from an initial
        assert!(found * 4 >= steps.len() * 3, "{found} of {}", steps.len());
        // alone by its plan; an echo a minute behind; one that says who it is
        assert!(!steps.clone().any(|step| is_companion(&airfield, &leader(step, 1), &echo(step - 3))));
        assert!(!is_companion(&airfield, &leader(first + 30, 2), &echo(first)));
        let mut coded = echo(first - 3);
        coded.track.code = Some(4201);
        assert!(!is_companion(&airfield, &leader(first, 2), &coded));
    }

    /// It extends its downwind behind another one: the turn and the final come later.
    #[test]
    fn a_long_downwind_makes_a_long_final() {
        let airfield = kobuleti();
        let shape = Shape::new(&airfield, BreakSide::Left);
        let track = Track { position: shape.point(-3.0, 1.1), velocity_mps: geometry::offset([0.0, 0.0], 249.0, 100.0), has_velocity: true, altitude_ft: Some(1545.0), ..Track::default() };
        let now = place(&airfield, &track, Some(BreakSide::Left), None).unwrap();
        assert_eq!(now.leg, Leg::Downwind);
        assert!((now.to_go_nm - (PI * 1.1 / 2.0 + 3.0)).abs() < 0.01, "{now:?}");
    }
}
