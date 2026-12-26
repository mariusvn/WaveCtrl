//! The ground of an airport: its plan, what its surface radar shows, and whether a runway is free for who lands.

use crate::chart::{Airfield, Chart};
use crate::geometry::{METRES_PER_FOOT, METRES_PER_NM, MPS_PER_KNOT, bearing_deg, distance_m, offset};
use crate::{Contact, Flat, Subject};
use serde::{Deserialize, Serialize};

/// One aircraft on the ground, as a surface radar shows it: a shape and where it points. Who it is, only its transponder says.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub position: Flat,
    /// From the north of the flat map.
    pub heading_deg: f64,
    pub length_m: f64,
    pub span_m: f64,
    pub speed_kt: f64,
    pub code: Option<u16>,
    /// Where it was, the newest first, one place every `TRAIL_STEP_S`; empty while it stands.
    pub trail: Vec<Flat>,
}

pub const TRAIL_STEP_S: f64 = 4.0;
pub const TRAIL_LENGTH: usize = 5;

/// The plan of an airport, in the flat metres of the recording.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub strips: Vec<Strip>,
    pub stands: Vec<Stand>,
    /// Each end of each runway.
    pub runways: Vec<RunwayAxis>,
}

/// A piece of runway or of taxiway, by its middle line.
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    pub line: Vec<Flat>,
    pub width_m: f64,
    pub is_runway: bool,
    /// Whether its first and its last ends meet another strip; otherwise it stops there, at a stand.
    pub joins: [bool; 2],
}

/// What covers the ground of an airport, to the last painted line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pavement {
    pub surface: Vec<[Flat; 3]>,
    /// Around `surface`.
    pub outline: Vec<[Flat; 2]>,
    /// Where the concrete ends, shoulders included.
    pub edges: Vec<Line>,
    /// Axes, limits of the stands, holding points, thresholds.
    pub paint: Vec<Line>,
    /// What is painted and is no line: the arms of a letter.
    pub signs: Vec<[Flat; 3]>,
}

impl Pavement {
    pub fn is_empty(&self) -> bool {
        self.surface.is_empty() && self.paint.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub from: Flat,
    pub to: Flat,
    pub width_m: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stand {
    /// "49", as on the maps of the simulator.
    pub name: String,
    pub position: Flat,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RunwayAxis {
    /// "05".
    pub name: String,
    pub threshold: Flat,
    /// The other end.
    pub end: Flat,
    pub width_m: f64,
}

/// The chart does not say how wide a runway is.
pub const USUAL_RUNWAY_WIDTH_M: f64 = 45.0;
/// A plan is that of an airfield when one of its runways passes this near.
const SAME_AIRFIELD_M: f64 = 1500.0;
const SAME_RUNWAY_DEG: f64 = 12.0;
/// Beside the runway, the wing of who waits there may be over it.
const BESIDE_RUNWAY_M: f64 = 10.0;
/// Faster than this towards the other end, an aircraft takes off or leaves the runway to the next one.
const ROLLING_KT: f64 = 60.0;
/// Time left to go around when the alert comes.
const WARNED_S: f64 = 40.0;
const FINAL_WITHIN_M: f64 = 5.0 * METRES_PER_NM;
/// A radar may still show short of the threshold who just crossed it: that one is not in its own way.
const SAME_AIRCRAFT_M: f64 = 400.0;

/// Somebody lands on a runway that is not free.
#[derive(Clone, Debug, PartialEq)]
pub struct Occupied {
    pub airfield: String,
    pub runway: String,
    pub threshold: Flat,
    /// Who lands.
    pub subject: Subject,
    pub track: u32,
    pub name: String,
}

impl RunwayAxis {
    /// How far past the threshold, and how far beside the middle line.
    fn along_and_across_m(&self, place: Flat) -> (f64, f64) {
        let length_m = self.length_m().max(1.0);
        let axis = [0, 1].map(|i| (self.end[i] - self.threshold[i]) / length_m);
        let from = [0, 1].map(|i| place[i] - self.threshold[i]);
        (from[0] * axis[0] + from[1] * axis[1], (from[0] * axis[1] - from[1] * axis[0]).abs())
    }

    fn length_m(&self) -> f64 {
        distance_m(self.threshold, self.end)
    }

    fn heading_deg(&self) -> f64 {
        bearing_deg(self.threshold, self.end)
    }

    pub fn has_on_it(&self, target: &Target) -> bool {
        let (along_m, across_m) = self.along_and_across_m(target.position);
        (0.0..=self.length_m()).contains(&along_m) && across_m < self.width_m / 2.0 + BESIDE_RUNWAY_M
    }

    fn is_leaving(&self, target: &Target) -> bool {
        target.speed_kt > ROLLING_KT && turn_deg(self.heading_deg(), target.heading_deg) < 45.0
    }

    /// Seconds until this contact is over the threshold; none when it does not come to land here.
    fn lands_in_s(&self, contact: &Contact, elevation_ft: f64) -> Option<f64> {
        let track = &contact.track;
        let (along_m, across_m) = self.along_and_across_m(track.position);
        let before_m = -along_m;
        let is_on_final = track.has_velocity && (0.0..FINAL_WITHIN_M).contains(&before_m) && across_m < 150.0 + before_m * 0.1;
        // a slope of 3 degrees, and as much again for who comes in high
        let highest_ft = elevation_ft + 300.0 + before_m * 0.105 / METRES_PER_FOOT;
        let is_low = track.altitude_ft.is_none_or(|altitude_ft| altitude_ft < highest_ft);
        let speed_mps = track.speed_kt() * MPS_PER_KNOT;
        (is_on_final && is_low && speed_mps > 1.0 && turn_deg(self.heading_deg(), track.course_deg()) < 20.0).then(|| before_m / speed_mps)
    }
}

/// Between two headings, 0 to 180.
fn turn_deg(one: f64, other: f64) -> f64 {
    ((one - other + 180.0).rem_euclid(360.0) - 180.0).abs()
}

impl Plan {
    fn is_of(&self, airfield: &Airfield) -> bool {
        self.runways.iter().any(|axis| {
            let (along_m, across_m) = axis.along_and_across_m(airfield.position);
            (0.0..axis.length_m()).contains(&along_m) && across_m < SAME_AIRFIELD_M
        })
    }

    /// Puts the runways of the chart where the simulator has them. Their names stay: the chart has those of today.
    pub fn correct(&self, airfield: &mut Airfield) {
        let in_use = (&mut airfield.position, &mut airfield.runway);
        for (centre, runway) in airfield.other_runways.iter_mut().map(|other| (&mut other.centre, &mut other.runway)).chain([in_use]) {
            let has_its_heading = |axis: &&RunwayAxis| turn_deg(axis.heading_deg(), runway.true_heading_deg) < SAME_RUNWAY_DEG;
            // of parallel ones, that which passes the nearest
            let across_m = |axis: &RunwayAxis| axis.along_and_across_m(*centre).1;
            if let Some(axis) = self.runways.iter().filter(has_its_heading).min_by(|a, b| across_m(a).total_cmp(&across_m(b))) {
                (runway.true_heading_deg, runway.length_ft) = (axis.heading_deg(), axis.length_m() / METRES_PER_FOOT);
                *centre = [0, 1].map(|i| (axis.threshold[i] + axis.end[i]) / 2.0);
            }
        }
    }
}

pub fn plan_of<'a>(plans: &'a [Plan], airfield: &Airfield) -> Option<&'a Plan> {
    plans.iter().find(|plan| plan.is_of(airfield))
}

/// Both ends of every runway: from the plan of the simulator, else from the chart.
pub fn runways_of(plans: &[Plan], airfield: &Airfield) -> Vec<RunwayAxis> {
    if let Some(plan) = plan_of(plans, airfield) {
        return plan.runways.clone();
    }
    let in_use = (airfield.position, &airfield.runway);
    let ends = airfield.other_runways.iter().map(|other| (other.centre, &other.runway)).chain([in_use]);
    ends.map(|(centre, runway)| {
        let half_m = runway.length_ft * METRES_PER_FOOT / 2.0;
        let at = |along_m: f64| offset(centre, runway.true_heading_deg, along_m);
        RunwayAxis { name: runway.name.clone(), threshold: at(-half_m), end: at(half_m), width_m: USUAL_RUNWAY_WIDTH_M }
    })
    .collect()
}

/// The runways where an aircraft is, each once.
pub fn busy(chart: &Chart, plans: &[Plan], targets: &[Target]) -> Vec<RunwayAxis> {
    let mut found: Vec<RunwayAxis> = Vec::new();
    for airfield in chart.airfields.iter().filter(|airfield| has_near(airfield, targets)) {
        for axis in runways_of(plans, airfield) {
            let is_known = found.iter().any(|known| distance_m(known.end, axis.threshold) < 1.0);
            if !is_known && targets.iter().any(|target| axis.has_on_it(target)) {
                found.push(axis);
            }
        }
    }
    found
}

fn has_near(airfield: &Airfield, targets: &[Target]) -> bool {
    targets.iter().any(|target| distance_m(target.position, airfield.position) < FINAL_WITHIN_M)
}

/// Whoever is about to land where an aircraft stands or taxies, one line for each of them.
pub fn occupied(chart: &Chart, plans: &[Plan], targets: &[Target], contacts: &[Contact]) -> Vec<Occupied> {
    let mut found: Vec<Occupied> = Vec::new();
    for airfield in chart.airfields.iter().filter(|airfield| has_near(airfield, targets)) {
        for axis in runways_of(plans, airfield) {
            let in_the_way: Vec<&Target> = targets.iter().filter(|target| axis.has_on_it(target) && !axis.is_leaving(target)).collect();
            if in_the_way.is_empty() {
                continue;
            }
            for contact in contacts {
                let is_soon = axis.lands_in_s(contact, airfield.elevation_ft).is_some_and(|in_s| in_s < WARNED_S);
                let is_other = |target: &&Target| distance_m(target.position, contact.track.position) > SAME_AIRCRAFT_M;
                let is_new = !found.iter().any(|occupied| occupied.track == contact.track.number);
                if is_soon && is_new && in_the_way.iter().any(is_other) {
                    found.push(Occupied { airfield: airfield.name.clone(), runway: axis.name.clone(), threshold: axis.threshold, subject: contact.subject(), track: contact.track.number, name: contact.name() });
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Track;
    use crate::chart::{Pattern, Runway, RunwayEnd};

    /// 09/27, 3,000 m long, its middle at the origin.
    fn chart() -> Chart {
        let runway = |name: &str, true_heading_deg| Runway { name: name.into(), true_heading_deg, length_ft: 3000.0 / METRES_PER_FOOT, glide_path_deg: 3.0, decision_altitude_ft: 200.0 };
        let airfield = Airfield {
            name: "Home".into(),
            code: String::new(),
            position: [0.0, 0.0],
            elevation_ft: 100.0,
            runway: runway("09", 90.0),
            other_runways: vec![RunwayEnd { centre: [0.0, 0.0], runway: runway("27", 270.0) }],
            pattern: Pattern::default(),
        };
        Chart { airfields: vec![airfield], ..Chart::default() }
    }

    /// At 70 m/s towards the east.
    fn landing(east_m: f64, altitude_ft: f64) -> Contact {
        let track = Track { number: 7, position: [east_m, 20.0], velocity_mps: [70.0, 0.0], has_velocity: true, altitude_ft: Some(altitude_ft), ..Track::default() };
        Contact { track, ..Contact::default() }
    }

    fn standing(position: Flat) -> Target {
        Target { position, heading_deg: 0.0, ..Target::default() }
    }

    fn alerts(targets: &[Target], contact: Contact) -> Vec<String> {
        occupied(&chart(), &[], targets, &[contact]).into_iter().map(|occupied| occupied.runway).collect()
    }

    #[test]
    fn who_lands_on_an_occupied_runway_is_told() {
        let on_runway = [standing([200.0, 5.0])];
        assert_eq!(busy(&chart(), &[], &on_runway).len(), 1);
        assert_eq!(alerts(&on_runway, landing(-3500.0, 500.0)), ["09"]);
        // a minute and more away, passing above, or going the other way
        assert!(alerts(&on_runway, landing(-6500.0, 1200.0)).is_empty());
        assert!(alerts(&on_runway, landing(-3500.0, 5000.0)).is_empty());
        let mut away = landing(-3500.0, 500.0);
        away.track.velocity_mps = [-70.0, 0.0];
        assert!(alerts(&on_runway, away).is_empty());
    }

    #[test]
    fn who_waits_or_leaves_is_not_in_the_way() {
        // at the holding point
        assert!(alerts(&[standing([-1400.0, 90.0])], landing(-3500.0, 500.0)).is_empty());
        let rolling = |speed_kt, heading_deg| Target { speed_kt, heading_deg, ..standing([0.0, 0.0]) };
        assert!(alerts(&[rolling(120.0, 90.0)], landing(-3500.0, 500.0)).is_empty());
        assert_eq!(alerts(&[rolling(120.0, 270.0)], landing(-3500.0, 500.0)), ["09"]);
        // the surface radar shows the one that lands, already over the threshold
        assert!(alerts(&[standing([-1450.0, 0.0])], landing(-1600.0, 150.0)).is_empty());
    }

    #[test]
    fn the_plan_of_the_simulator_comes_before_the_chart() {
        let axis = |name: &str, threshold: Flat, end: Flat| RunwayAxis { name: name.into(), threshold, end, width_m: 60.0 };
        let plan = |north_m: f64| Plan { runways: vec![axis("08", [-1500.0, north_m], [1500.0, north_m])], ..Plan::default() };
        let names = |plans: &[Plan]| runways_of(plans, &chart().airfields[0]).into_iter().map(|axis| axis.name).collect::<Vec<_>>();
        assert_eq!(names(&[plan(9000.0), plan(80.0)]), ["08"]);
        assert_eq!(names(&[plan(9000.0)]), ["27", "09"]);
        let mut airfield = chart().airfields.remove(0);
        plan(80.0).correct(&mut airfield);
        assert_eq!((airfield.position, airfield.runway.name.as_str(), airfield.runway.length_ft.round()), ([0.0, 80.0], "09", 9843.0));
        // the plan has no other end here
        assert_eq!(airfield.other_runways[0].centre, [0.0, 0.0]);
    }
}
