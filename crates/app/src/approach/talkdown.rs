//! What a precision approach controller works out: where an aircraft is against the final path, what to say to its pilot, who comes
//! behind and how fast. All of it comes from the tracks of the radars, never from the recording.
//!
//! The phrases are English whatever the language of the interface, since they are said to pilots: they never go through `tr!`.
//! American words: FAA Order JO 7110.65CC, 5-10 and 5-12. ICAO words: PANS-ATM (Doc 4444), 12.4.2.5, read in the UK CAA's AMC1 SERA.14001,
//! appendix 1, 2.2.5, which repeats them.

use picture::chart::{Airfield, Chart, Sector};
use picture::geometry::{self, METRES_PER_FOOT, METRES_PER_NM};
use picture::pattern::{self, Leg, Place, THRESHOLD_CROSSING_FT};
use picture::{Contact, Flat, Subject, Track};

pub const FEET_PER_NM: f64 = METRES_PER_NM / METRES_PER_FOOT;
/// Angles lose their meaning on the runway: they are counted as if no aircraft came closer than this.
const NEAREST_NM: f64 = 0.3;

/// Shares of the greatest deviation from which one is slight, plain, large, then too much.
const GLIDE_STEPS: [f64; 4] = [0.3, 0.6, 0.85, 1.0];
const COURSE_STEPS: [f64; 4] = [0.07, 0.15, 0.4, 1.0];
/// A deviation is said to be smaller once it is this far inside the smaller step, so that words do not come and go.
const STEP_MARGIN: f64 = 0.8;
/// Degrees of turn for each degree of deviation, and the smallest and greatest turn.
const TURN_FOR_DEVIATION: f64 = 7.0;
const TURNS_DEG: [f64; 2] = [2.0, 20.0];
/// Between two phrases that only correct each other: a pilot needs time to answer with the aircraft.
const BETWEEN_PHRASES_S: f64 = 5.0;
/// Closer than this, an aircraft that never was within limits cannot be brought back any more.
const LAST_CORRECTION_NM: f64 = 4.0;
/// Descending less than this is flying level, before the glide path.
const LEVEL_FPM: f64 = -300.0;

const FARTHEST_FINAL_NM: f64 = 25.0;
const SLOWEST_KT: f64 = 40.0;
/// Where flights that are not on final yet are expected to join it.
const JOINING_NM: [f64; 2] = [4.0, 8.0];
/// Speeds that compare those who come straight in with those who come by the overhead: the last miles, and before them.
const LAST_MILES_KT: f64 = 150.0;
const BEFORE_KT: f64 = 250.0;
const LAST_MILES_NM: f64 = 8.0;
/// Farther than this from its last known place, a lost flight cannot be on the runway.
const LANDED_WITHIN_NM: f64 = 3.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wind {
    /// Magnetic.
    pub from_deg: f64,
    pub speed_kt: f64,
}

/// Whose words are said on the radio.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Phraseology {
    #[default]
    American,
    Icao,
}

/// The way down to a runway, with what the controller set.
#[derive(Clone, Copy, Debug)]
pub struct Path<'a> {
    pub airfield: &'a Airfield,
    pub variation_deg: f64,
    pub glide_path_deg: f64,
    pub decision_altitude_ft: f64,
    /// Greatest deviations from the glide path and from the course.
    pub glide_limit_deg: f64,
    pub course_limit_deg: f64,
    pub missed_approach_ft: f64,
    pub wind: Option<Wind>,
    pub phraseology: Phraseology,
}

/// An aircraft seen from the final.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Fix {
    /// To the touchdown point; negative past it.
    pub to_go_nm: f64,
    /// Of the course, for the pilot.
    pub right_ft: f64,
    pub altitude_ft: Option<f64>,
    /// How fast `right_ft` grows.
    pub right_fps: f64,
    pub climb_fpm: Option<f64>,
    pub speed_kt: f64,
    /// Of its movement over the ground, magnetic.
    pub course_deg: f64,
}

/// How much `offset_ft` is, seen from the touchdown point.
fn angle_deg(offset_ft: f64, to_go_nm: f64) -> f64 {
    (offset_ft / (to_go_nm.max(NEAREST_NM) * FEET_PER_NM)).atan().to_degrees()
}

/// From one direction to another by the shortest way: positive to the right.
fn turn_deg(from_deg: f64, to_deg: f64) -> f64 {
    (to_deg - from_deg + 180.0).rem_euclid(360.0) - 180.0
}

/// 1 to 360: north is said 360, never 000.
pub fn whole_heading(heading_deg: f64) -> u16 {
    match heading_deg.round().rem_euclid(360.0) as u16 {
        0 => 360,
        heading => heading,
    }
}

impl<'a> Path<'a> {
    /// As published, with the usual limits.
    pub fn new(airfield: &'a Airfield, variation_deg: f64) -> Path<'a> {
        let runway = &airfield.runway;
        Path {
            airfield,
            variation_deg,
            glide_path_deg: runway.glide_path_deg,
            decision_altitude_ft: runway.decision_altitude_ft,
            glide_limit_deg: 0.5,
            course_limit_deg: 2.5,
            missed_approach_ft: 3000.0,
            wind: None,
            phraseology: Phraseology::American,
        }
    }

    /// The words of the phraseology in use.
    pub fn words<T>(&self, american: T, icao: T) -> T {
        if self.phraseology == Phraseology::Icao { icao } else { american }
    }

    /// "3L" for 03L to Americans, who never say the first zero.
    pub fn runway_words(&self) -> &str {
        let name = self.airfield.runway.name.as_str();
        self.words(name.trim_start_matches('0'), name)
    }

    /// "wind 060 at 8", "wind 060 degrees 8 knots".
    pub fn wind_words(&self) -> Option<String> {
        let wind = self.wind?;
        let (direction, speed_kt) = (whole_heading(wind.from_deg), wind.speed_kt);
        Some(self.words(format!("wind {direction:03} at {speed_kt:.0}"), format!("wind {direction:03} degrees {speed_kt:.0} knots")))
    }

    fn slope(&self) -> f64 {
        self.glide_path_deg.to_radians().tan()
    }

    /// Magnetic.
    pub fn course_deg(&self) -> f64 {
        self.airfield.runway.true_heading_deg - self.variation_deg
    }

    /// How far before the touchdown point the runway begins.
    pub fn threshold_nm(&self) -> f64 {
        THRESHOLD_CROSSING_FT / self.slope() / FEET_PER_NM
    }

    /// Where the runway ends, counted as `Fix::to_go_nm`.
    pub fn runway_end_nm(&self) -> f64 {
        self.threshold_nm() - self.airfield.runway.length_ft / FEET_PER_NM
    }

    pub fn decision_nm(&self) -> f64 {
        ((self.decision_altitude_ft - self.airfield.elevation_ft) / self.slope() / FEET_PER_NM).max(self.threshold_nm())
    }

    pub fn glide_altitude_ft(&self, to_go_nm: f64) -> f64 {
        self.airfield.elevation_ft + to_go_nm.max(0.0) * FEET_PER_NM * self.slope()
    }

    pub fn fix(&self, track: &Track) -> Fix {
        let [before_threshold_m, right_m] = self.airfield.along_and_right_of_final(track.position);
        let (sine, cosine) = self.airfield.runway.true_heading_deg.to_radians().sin_cos();
        let [east_mps, north_mps] = track.velocity_mps;
        Fix {
            to_go_nm: before_threshold_m / METRES_PER_NM + self.threshold_nm(),
            right_ft: right_m / METRES_PER_FOOT,
            altitude_ft: track.altitude_ft,
            right_fps: (east_mps * cosine - north_mps * sine) / METRES_PER_FOOT,
            climb_fpm: track.climb_fpm,
            speed_kt: track.speed_kt(),
            course_deg: if track.has_velocity { track.course_deg() - self.variation_deg } else { self.course_deg() },
        }
    }

    /// Above the glide path, in feet; none when no radar gave the altitude.
    pub fn high_ft(&self, fix: &Fix) -> Option<f64> {
        fix.altitude_ft.map(|altitude_ft| altitude_ft - self.glide_altitude_ft(fix.to_go_nm))
    }

    pub fn glide_amount(&self, fix: &Fix) -> Option<Amount> {
        self.high_ft(fix).map(|high_ft| amount(angle_deg(high_ft, fix.to_go_nm) / self.glide_limit_deg, &GLIDE_STEPS))
    }

    pub fn course_amount(&self, fix: &Fix) -> Amount {
        amount(angle_deg(fix.right_ft, fix.to_go_nm) / self.course_limit_deg, &COURSE_STEPS)
    }

    /// The heading that gives this movement over the ground, with the wind of the airfield.
    fn heading_for(&self, course_deg: f64, speed_kt: f64) -> f64 {
        let drift_deg = self.wind.filter(|_| speed_kt > SLOWEST_KT).map_or(0.0, |wind| {
            let from_the_right_kt = wind.speed_kt * (wind.from_deg - course_deg).to_radians().sin();
            (from_the_right_kt / speed_kt).clamp(-0.5, 0.5).asin().to_degrees()
        });
        course_deg + drift_deg
    }

    fn is_destination(&self, contact: &Contact) -> bool {
        contact.plan.as_ref().is_some_and(|plan| plan.to == self.airfield.name || plan.to == self.airfield.code)
    }

    /// Whether it flies down to this runway now, whatever its plan says.
    pub fn is_on_final(&self, contact: &Contact) -> bool {
        let track = &contact.track;
        // where nobody sees it any more, it is not known to be on final
        if track.coasting_s.is_some() || !track.has_velocity || track.speed_kt() < SLOWEST_KT || turn_deg(self.airfield.runway.true_heading_deg, track.course_deg()).abs() > 30.0 {
            return false;
        }
        let fix = self.fix(track);
        // a flight that leaves this airfield also follows the runway
        let last_nm = if contact.plan.is_none() || self.is_destination(contact) { self.runway_end_nm() } else { self.threshold_nm() };
        let widest_ft = (fix.to_go_nm * FEET_PER_NM * 5.0_f64.to_radians().tan()).max(1000.0);
        (last_nm..=FARTHEST_FINAL_NM).contains(&fix.to_go_nm) && fix.right_ft.abs() <= widest_ft && self.high_ft(&fix).is_none_or(|high_ft| high_ft < 2000.0)
    }

    /// Whether a plan or a controller brings it here.
    pub fn is_bound_here(&self, contact: &Contact) -> bool {
        self.is_destination(contact) || contact.plan.is_none() && pattern::cleared_side(self.airfield, contact).is_some()
    }

    /// `before`: what was known of it in the picture before.
    fn inbound(&self, contact: &Contact, before: Option<&Inbound>) -> Option<Inbound> {
        let track = &contact.track;
        if track.coasting_s.is_some() {
            return self.lost(contact, before);
        }
        let place = pattern::place(self.airfield, track, pattern::cleared_side(self.airfield, contact), before.and_then(|before| before.place));
        let is_on_final = place.is_none() && self.is_on_final(contact);
        let is_parked = track.has_velocity && track.speed_kt() < SLOWEST_KT;
        let (to_go_nm, order_nm, progress) = if let Some(place) = place.filter(|_| !is_parked) {
            if place.leg == Leg::Inbound && self.is_leaving(track, place.leg_nm, pattern::Shape::new(self.airfield, place.side).point(-self.airfield.pattern.initial_nm, 0.0)) {
                return None;
            }
            let progress = if place.leg == Leg::Inbound && contact.work.heading.is_some() { Progress::Vectors } else { Progress::Overhead(place.leg) };
            (place.to_go_nm, final_miles(place.to_go_s), progress)
        } else if is_on_final {
            let to_go_nm = self.fix(track).to_go_nm;
            (to_go_nm, to_go_nm, Progress::OnFinal)
        } else if self.is_destination(contact) && !is_parked {
            let (joining_nm, joining) = self.joining_point(track.position);
            let straight_nm = geometry::distance_nm(track.position, joining);
            if self.is_leaving(track, straight_nm, joining) {
                return None;
            }
            let to_go_nm = straight_nm + joining_nm;
            (to_go_nm, to_go_nm, if contact.work.heading.is_some() { Progress::Vectors } else { Progress::Expected })
        } else {
            return None;
        };
        Some(Inbound {
            subject: contact.subject(),
            name: contact.name(),
            spoken: spoken_name(contact),
            aircraft_type: contact.plan.as_ref().map(|plan| plan.aircraft_type.clone()).unwrap_or_default(),
            to_go_nm,
            order_nm,
            speed_kt: track.speed_kt(),
            progress,
            behind_nm: None,
            fix: is_on_final.then(|| self.fix(track)),
            place,
            seen: self.fix(track),
            companion: None,
        })
    }

    /// The other aircraft of the flights that break one after the other, which their plans announce. Each flight stays whole: they come
    /// behind their leader, and the leader is the one that is talked to.
    fn companions(&self, sequence: &[Inbound], contacts: &[Contact], before: &[Inbound]) -> Vec<Inbound> {
        let mut companions: Vec<Inbound> = Vec::new();
        for leader in sequence.iter().filter(|inbound| inbound.leg_in_pattern().is_some()) {
            let leader_contact = contacts.iter().find(|contact| leader.is_of(contact));
            let Some((contact, leader_place)) = leader_contact.zip(leader.place) else { continue };
            let others = contact.plan.as_ref().map_or(0, |plan| usize::from(plan.aircraft_count.saturating_sub(1)));
            if others == 0 {
                continue;
            }
            let known = |echo: &Contact| before.iter().find(|inbound| inbound.is_of(echo));
            let place_of = |echo: &Contact| pattern::place_of_companion(self.airfield, contact, &leader_place, echo, known(echo).and_then(|inbound| inbound.place));
            let mut behind: Vec<(&Contact, Place)> = contacts.iter().filter_map(|echo| Some((echo, place_of(echo)?))).collect();
            behind.sort_by(|one, other| one.1.to_go_s.total_cmp(&other.1.to_go_s));
            for (echo, place) in behind.into_iter().take(others) {
                let subject = echo.subject();
                let is_of_leader = |companion: &&Companion| companion.leader == leader.subject;
                let former = known(echo).and_then(|inbound| inbound.companion.as_ref()).filter(is_of_leader).map(|companion| companion.number);
                let is_free = |number: &u8| !companions.iter().filter_map(|inbound| inbound.companion.as_ref()).filter(is_of_leader).any(|companion| companion.number == *number);
                let number = former.filter(is_free).or_else(|| (2..=u8::MAX).find(is_free)).unwrap_or(2);
                let rank = ["second", "third", "fourth"].get(usize::from(number) - 2).copied().unwrap_or("last");
                companions.push(Inbound {
                    subject,
                    name: echo.name(),
                    spoken: format!("{} {rank} aircraft", leader.spoken),
                    aircraft_type: leader.aircraft_type.clone(),
                    to_go_nm: place.to_go_nm,
                    order_nm: final_miles(place.to_go_s).max(leader.order_nm),
                    speed_kt: echo.track.speed_kt(),
                    progress: Progress::Overhead(place.leg),
                    behind_nm: None,
                    fix: None,
                    place: Some(place),
                    seen: self.fix(&echo.track),
                    companion: Some(Companion { leader: leader.subject.clone(), callsign: leader.name.clone(), number }),
                });
            }
        }
        companions
    }

    /// Close to the airfield, the back of a circuit also flies away from it.
    fn is_leaving(&self, track: &Track, distance_nm: f64, towards: Flat) -> bool {
        track.has_velocity && distance_nm > 20.0 && turn_deg(track.course_deg(), geometry::bearing_deg(track.position, towards)).abs() > 90.0
    }

    /// The tracker moves on a track that nobody refreshes, and nobody knows whether the aircraft does the same: what was last seen
    /// is kept, and nothing is made of the rest.
    fn lost(&self, contact: &Contact, before: Option<&Inbound>) -> Option<Inbound> {
        if let Some(before) = before {
            // it went under the beam over its runway: it has landed
            let has_landed = before.progress != Progress::Lost && before.seen.to_go_nm <= self.threshold_nm() && (before.fix.is_some() || before.place.is_some_and(|place| place.leg >= Leg::Final));
            return (!has_landed).then(|| Inbound { progress: Progress::Lost, fix: None, behind_nm: None, ..before.clone() });
        }
        let distance_nm = geometry::distance_nm(contact.track.position, self.airfield.position);
        (self.is_destination(contact) && distance_nm > LANDED_WITHIN_NM).then(|| Inbound {
            subject: contact.subject(),
            name: contact.name(),
            spoken: spoken_name(contact),
            aircraft_type: contact.plan.as_ref().map(|plan| plan.aircraft_type.clone()).unwrap_or_default(),
            // after all those that are seen
            to_go_nm: f64::MAX,
            order_nm: f64::MAX,
            speed_kt: 0.0,
            progress: Progress::Lost,
            behind_nm: None,
            fix: None,
            place: None,
            seen: self.fix(&contact.track),
            companion: None,
        })
    }

    fn joining_point(&self, position: Flat) -> (f64, Flat) {
        let joining_nm = (self.airfield.along_and_right_of_final(position)[0] / METRES_PER_NM).clamp(JOINING_NM[0], JOINING_NM[1]);
        (joining_nm, geometry::offset(self.airfield.threshold(), self.airfield.runway.true_heading_deg + 180.0, joining_nm * METRES_PER_NM))
    }
}

/// How large a deviation is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Amount {
    None,
    Slight,
    Plain,
    Large,
    BeyondLimit,
}

const AMOUNTS: [Amount; 5] = [Amount::None, Amount::Slight, Amount::Plain, Amount::Large, Amount::BeyondLimit];

fn amount(share_of_limit: f64, steps: &[f64; 4]) -> Amount {
    AMOUNTS[steps.iter().filter(|&&step| share_of_limit.abs() > step).count()]
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Deviation {
    amount: Amount,
    /// Above, or right.
    is_positive: bool,
    /// Its movement alone brings it back.
    is_correcting: bool,
}

impl Deviation {
    fn new(offset_ft: f64, offset_fps: f64, to_go_nm: f64, limit_deg: f64, steps: &[f64; 4], said_before: Option<Deviation>) -> Deviation {
        let share = angle_deg(offset_ft, to_go_nm) / limit_deg;
        let is_positive = offset_ft > 0.0;
        let now = amount(share, steps);
        let amount = match said_before {
            Some(before) if before.amount > now && before.is_positive == is_positive => amount(share / STEP_MARGIN, steps).min(before.amount),
            _ => now,
        };
        // a third of it gone in twenty seconds
        let is_correcting = amount != Amount::None && (offset_fps > 0.0) != is_positive && offset_fps.abs() > 2.0 && offset_fps.abs() * 20.0 > offset_ft.abs() * 0.35;
        Deviation { amount, is_positive, is_correcting }
    }

    fn is_said_as(&self, other: &Deviation) -> bool {
        self.amount == other.amount && (self.amount == Amount::None || self.is_positive == other.is_positive)
    }

    fn is_beyond(&self) -> bool {
        self.amount == Amount::BeyondLimit
    }

    /// `returning`: said after the words when it corrects itself.
    fn words(&self, on: &str, sides: [&str; 2], returning: &str) -> String {
        let side = sides[usize::from(self.is_positive)];
        let words = match self.amount {
            Amount::None => return on.to_string(),
            Amount::Slight => format!("slightly {side}"),
            Amount::Plain => side.to_string(),
            Amount::Large | Amount::BeyondLimit => format!("well {side}"),
        };
        if self.is_correcting { format!("{words}{returning}") } else { words }
    }

    fn glide_words(&self, path: &Path) -> String {
        self.words("on glide path", ["below glide path", "above glide path"], path.words(" and correcting", ", coming back to the glide path"))
    }

    fn course_words(&self, path: &Path) -> String {
        match path.phraseology {
            Phraseology::American => self.words("on course", ["left of course", "right of course"], " and correcting"),
            Phraseology::Icao => self.words("on track", ["left of track", "right of track"], ", closing"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    /// Level, under the glide path.
    Approaching,
    Descending,
    /// Out of limits: the approach has to be broken off.
    BrokenOff,
    Decision,
    Threshold,
}

/// What the last phrase was about.
#[derive(Clone, Copy, Debug)]
struct Report {
    stage: Stage,
    vertical: Option<Deviation>,
    lateral: Deviation,
    /// The next whole mile was passed when it changes.
    mile: u32,
    time_s: f64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Phrase {
    /// "Hawg 41, on glide path, on course, heading 069."
    pub text: String,
    /// For the list of what was said: "On glide path, on course, heading 069".
    pub short: String,
}

impl Phrase {
    pub fn new(spoken: &str, body: &str) -> Phrase {
        let mut letters = body.chars();
        let short = letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default();
        Phrase { text: format!("{spoken}, {body}."), short }
    }
}

/// Miles on the final that take as long: a flight in the pattern lands with the one that is there.
fn final_miles(seconds: f64) -> f64 {
    let last_miles_s = LAST_MILES_NM / LAST_MILES_KT * 3600.0;
    if seconds <= last_miles_s { seconds * LAST_MILES_KT / 3600.0 } else { LAST_MILES_NM + (seconds - last_miles_s) * BEFORE_KT / 3600.0 }
}

/// And how long some of the last miles take.
pub fn final_seconds(miles: f64) -> f64 {
    miles / LAST_MILES_KT * 3600.0
}

/// The talk that brings one aircraft down. A new phrase comes when a mile passes or when something changed, not at each picture.
#[derive(Clone, Debug, Default)]
pub struct Talkdown {
    report: Option<Report>,
    phrase: Option<Phrase>,
    /// The last one said, magnetic.
    heading: Option<u16>,
    /// It was within limits once: out of them is a reason to break off.
    is_established: bool,
    has_begun_descent: bool,
    /// Nobody sees it any more, and that was said.
    is_lost: bool,
}

impl Talkdown {
    pub fn phrase(&self) -> Option<&Phrase> {
        self.phrase.as_ref()
    }

    /// Nobody sees it any more. Returns whether that is something new to say: not for a flight that was never talked to.
    pub fn lose(&mut self, path: &Path, spoken: &str) -> bool {
        if self.is_lost || self.report.is_none() {
            return false;
        }
        let heading = whole_heading(path.course_deg());
        let body = format!("{}, climb to {:.0} feet, heading {heading:03}", path.words("radar contact lost, if runway not in sight, execute missed approach", "identification lost, continue visually or go around"), path.missed_approach_ft);
        // whatever was known of it is forgotten
        *self = Talkdown { phrase: Some(Phrase::new(spoken, &body)), is_lost: true, ..Talkdown::default() };
        true
    }

    /// Returns whether there is something new to say.
    pub fn follow(&mut self, path: &Path, fix: &Fix, spoken: &str, time_s: f64) -> bool {
        let before = self.report;
        let nominal_climb_fps = -fix.speed_kt * FEET_PER_NM / 3600.0 * path.slope();
        let vertical = path.high_ft(fix).map(|high_ft| {
            let away_fps = fix.climb_fpm.map_or(0.0, |climb_fpm| climb_fpm / 60.0 - nominal_climb_fps);
            Deviation::new(high_ft, away_fps, fix.to_go_nm, path.glide_limit_deg, &GLIDE_STEPS, before.and_then(|report| report.vertical))
        });
        let lateral = Deviation::new(fix.right_ft, fix.right_fps, fix.to_go_nm, path.course_limit_deg, &COURSE_STEPS, before.map(|report| report.lateral));
        let stage = self.stage(path, fix, vertical, lateral);
        // the position trembles around a whole mile: it is passed once
        let mile = before.map_or(u32::MAX, |report| report.mile).min(fix.to_go_nm.ceil().max(0.0) as u32);
        let is_new = before.is_none_or(|before| {
            let is_same = vertical.zip(before.vertical).map_or(vertical.is_none() == before.vertical.is_none(), |(now, before)| now.is_said_as(&before)) && lateral.is_said_as(&before.lateral);
            stage != before.stage
                || matches!(stage, Stage::Approaching | Stage::Descending) && (mile != before.mile || !is_same && time_s - before.time_s >= BETWEEN_PHRASES_S)
        });
        if !is_new {
            return false;
        }
        let miles_said = match before {
            None => Some((fix.to_go_nm.round() as u32).max(1)),
            Some(before) => (mile < before.mile).then_some(mile),
        };
        let begins_descent = stage == Stage::Descending && before.is_some_and(|before| before.stage == Stage::Approaching);
        let mut parts = self.parts(path, fix, stage, vertical, lateral, miles_said, begins_descent);
        if std::mem::take(&mut self.is_lost) {
            parts.insert(0, path.words("radar contact", "identified").to_string());
        }
        self.has_begun_descent |= stage != Stage::Approaching;
        self.report = Some(Report { stage, vertical, lateral, mile, time_s });
        let phrase = Phrase::new(spoken, &parts.join(", "));
        // a deviation can grow without changing the words
        if self.phrase.as_ref() == Some(&phrase) {
            return false;
        }
        self.phrase = Some(phrase);
        true
    }

    fn stage(&mut self, path: &Path, fix: &Fix, vertical: Option<Deviation>, lateral: Deviation) -> Stage {
        let before = self.report.map(|report| report.stage);
        let is_beyond = lateral.is_beyond() || vertical.is_some_and(|vertical| vertical.is_beyond());
        // too high is no danger: the pilot can still come down, or will go around at the decision altitude
        let is_dangerous = lateral.is_beyond() || vertical.is_some_and(|vertical| vertical.is_beyond() && !vertical.is_positive);
        let is_low = vertical.is_some_and(|vertical| vertical.amount != Amount::None && !vertical.is_positive);
        let is_level = fix.climb_fpm.is_some_and(|climb_fpm| climb_fpm > LEVEL_FPM);
        self.is_established |= !is_beyond;
        let is_at_decision = fix.to_go_nm <= path.decision_nm() || !is_beyond && fix.altitude_ft.is_some_and(|altitude_ft| altitude_ft <= path.decision_altitude_ft);
        if fix.to_go_nm <= path.threshold_nm() {
            Stage::Threshold
        } else if is_at_decision || before == Some(Stage::Decision) {
            Stage::Decision
        } else if is_low && is_level && !self.has_begun_descent && !lateral.is_beyond() && fix.to_go_nm > LAST_CORRECTION_NM {
            Stage::Approaching
        } else if is_dangerous && (self.is_established || fix.to_go_nm < LAST_CORRECTION_NM) || is_beyond && before == Some(Stage::BrokenOff) {
            Stage::BrokenOff
        } else {
            Stage::Descending
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn parts(&mut self, path: &Path, fix: &Fix, stage: Stage, vertical: Option<Deviation>, lateral: Deviation, miles_said: Option<u32>, begins_descent: bool) -> Vec<String> {
        let mut parts = Vec::new();
        let too_far = || {
            let reason = match vertical {
                Some(vertical) if vertical.is_beyond() && !vertical.is_positive => "too low",
                _ if lateral.is_beyond() => ["too far left", "too far right"][usize::from(lateral.is_positive)],
                _ => "too high",
            };
            // the reason comes last in the words of ICAO
            path.words([format!("{reason} for safe approach"), "if runway not in sight, execute missed approach".to_string()], ["continue visually or go around".to_string(), reason.to_string()])
        };
        match stage {
            Stage::Threshold => {
                parts.push(path.words("over landing threshold", "over threshold").to_string());
                parts.push(lateral.course_words(path));
            }
            Stage::Decision => {
                parts.push(path.words("at decision altitude", "check decision altitude").to_string());
                if lateral.is_beyond() || vertical.is_some_and(|vertical| vertical.is_beyond()) {
                    parts.extend(too_far());
                } else {
                    parts.extend(vertical.map(|vertical| vertical.glide_words(path)));
                    parts.push(lateral.course_words(path));
                }
            }
            Stage::BrokenOff => {
                let heading = whole_heading(path.course_deg());
                self.heading = Some(heading);
                let away = [format!("climb to {:.0} feet", path.missed_approach_ft), format!("heading {heading:03}")];
                if path.phraseology == Phraseology::Icao {
                    let [_, reason] = too_far();
                    parts.push("go around immediately".to_string());
                    parts.extend(away);
                    parts.push(reason);
                } else {
                    parts.extend(too_far());
                    parts.extend(away);
                }
            }
            Stage::Approaching | Stage::Descending => {
                match miles_said {
                    Some(1) => parts.push("1 mile from touchdown".to_string()),
                    Some(miles) => parts.push(format!("{miles} miles from touchdown")),
                    None => {}
                }
                if begins_descent {
                    parts.push(path.words("begin descent", "commence descent now").to_string());
                }
                match vertical {
                    _ if stage == Stage::Approaching => parts.push("approaching glide path".to_string()),
                    Some(vertical) => {
                        parts.push(vertical.glide_words(path));
                        if vertical.amount >= Amount::Large && !vertical.is_correcting {
                            parts.push("adjust rate of descent".to_string());
                        }
                    }
                    // the pilot reads the altitude that nobody here can see
                    None if miles_said.is_some() => parts.push(format!("altitude should be {:.0} feet", (path.glide_altitude_ft(fix.to_go_nm) / 100.0).round() * 100.0)),
                    None => {}
                }
                parts.push(lateral.course_words(path));
                // what works is left alone
                if !lateral.is_correcting {
                    parts.push(self.heading_words(path, fix, lateral));
                }
            }
        }
        parts
    }

    fn heading_words(&mut self, path: &Path, fix: &Fix, lateral: Deviation) -> String {
        let correction_deg = if lateral.amount == Amount::None { 0.0 } else { (angle_deg(fix.right_ft, fix.to_go_nm).abs() * TURN_FOR_DEVIATION).clamp(TURNS_DEG[0], TURNS_DEG[1]) };
        let wanted_deg = path.heading_for(path.course_deg(), fix.speed_kt) + if lateral.is_positive { -correction_deg } else { correction_deg };
        let flown_deg = self.heading.map_or_else(|| path.heading_for(fix.course_deg, fix.speed_kt), f64::from);
        let turn = turn_deg(flown_deg, wanted_deg);
        let is_known = self.heading.is_some();
        // nobody turns by one degree: the heading already given is still good
        let heading = self.heading.filter(|_| turn.abs() < 1.5).unwrap_or_else(|| whole_heading(wanted_deg));
        self.heading = Some(heading);
        match turn {
            turn if turn >= 1.5 => format!("turn right heading {heading:03}"),
            turn if turn <= -1.5 => format!("turn left heading {heading:03}"),
            _ if is_known && path.phraseology == Phraseology::Icao => "heading is good".to_string(),
            _ => format!("heading {heading:03}"),
        }
    }
}

/// Phrases for when nothing has changed.
pub const OTHER_PHRASES: usize = 3;

pub fn other_phrase(index: usize, spoken: &str, path: &Path, is_by_overhead: bool) -> Phrase {
    let runway = path.runway_words();
    let body = match index % OTHER_PHRASES {
        0 if is_by_overhead => format!("runway {runway}, pattern altitude {:.0} feet", ((path.airfield.elevation_ft + path.airfield.pattern.height_ft) / 100.0).round() * 100.0),
        0 => format!("this will be a {} runway {runway}, do not acknowledge further transmissions", path.words("P-A-R approach to", "precision radar approach")),
        1 => path.words("wheels should be down", "check gear down and locked").to_string(),
        // the clearance to land in the pattern is the tower's
        _ => {
            let clearance = if is_by_overhead { "continue".to_string() } else { format!("runway {runway}, cleared to land") };
            match path.wind_words() {
                Some(wind) if path.phraseology == Phraseology::Icao => format!("{clearance}, {wind}"),
                Some(wind) => format!("{wind}, {clearance}"),
                None => clearance,
            }
        }
    };
    Phrase::new(spoken, &body)
}

/// "Hawg 41", from the plan's "Hawg 4-1"; an echo has only its number.
fn spoken_name(contact: &Contact) -> String {
    match &contact.plan {
        Some(plan) if !plan.spoken.is_empty() => plan.spoken.replace('-', ""),
        _ => contact.name(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Progress {
    OnFinal,
    Overhead(Leg),
    /// On a heading of the controller.
    Vectors,
    Expected,
    /// Nobody sees it any more: the rest is what was last known.
    Lost,
}

/// One more aircraft of a flight. It answers nothing and has no name: only the plan of its leader says that it is there.
#[derive(Clone, PartialEq, Debug)]
pub struct Companion {
    pub leader: Subject,
    /// Of the leader.
    pub callsign: String,
    /// 2 for the one behind the leader.
    pub number: u8,
}

/// A flight that comes to the runway.
#[derive(Clone, PartialEq, Debug)]
pub struct Inbound {
    pub subject: Subject,
    pub name: String,
    pub spoken: String,
    pub aircraft_type: String,
    /// Along the pattern, or straight to where it joins the final and then along it.
    pub to_go_nm: f64,
    /// Decides who lands first: `to_go_nm` of those who come straight in, and for the overhead the miles of final that take as long.
    pub order_nm: f64,
    pub speed_kt: f64,
    pub progress: Progress,
    /// The one that lands before it, in miles of final.
    pub behind_nm: Option<f64>,
    /// On final only, and seen by a radar.
    pub fix: Option<Fix>,
    /// Of a flight that comes by the overhead.
    pub place: Option<Place>,
    /// Against the final, wherever it is.
    pub seen: Fix,
    /// None for a flight, or for its leader.
    pub companion: Option<Companion>,
}

impl Inbound {
    pub fn is_lost(&self) -> bool {
        self.progress == Progress::Lost
    }

    /// The callsign of the flight it belongs to.
    pub fn flight_name(&self) -> &str {
        self.companion.as_ref().map_or(&self.name, |companion| &companion.callsign)
    }

    fn flight(&self) -> &Subject {
        self.companion.as_ref().map_or(&self.subject, |companion| &companion.leader)
    }

    pub fn is_same_flight(&self, other: &Inbound) -> bool {
        self.flight() == other.flight()
    }

    /// Without making the subject of the contact, which would be done for each flight at each frame.
    pub fn is_of(&self, contact: &Contact) -> bool {
        match (&self.subject, &contact.plan) {
            (Subject::Callsign(callsign), Some(plan)) => *callsign == plan.callsign,
            (Subject::Track(number), None) => *number == contact.track.number,
            _ => false,
        }
    }

    /// Between the initial point and the runway, and seen.
    pub fn leg_in_pattern(&self) -> Option<Leg> {
        self.place.map(|place| place.leg).filter(|&leg| leg >= Leg::Initial && !self.is_lost())
    }
}

/// Whether it follows a leader who is there: what is said to the leader is said to both.
pub fn is_led(sequence: &[Inbound], index: usize) -> bool {
    let companion = sequence.get(index).and_then(|inbound| inbound.companion.as_ref());
    companion.is_some_and(|companion| sequence.iter().any(|inbound| inbound.subject == companion.leader && !inbound.is_lost()))
}

/// The first to land first. `before`: that of the picture before, to know where each one comes from.
pub fn sequence(path: &Path, contacts: &[Contact], before: &[Inbound]) -> Vec<Inbound> {
    let known = |contact: &Contact| before.iter().find(|inbound| inbound.is_of(contact));
    let mut sequence: Vec<Inbound> = contacts.iter().filter_map(|contact| path.inbound(contact, known(contact))).collect();
    let mut companions = path.companions(&sequence, contacts, before);
    sequence.retain(|inbound| companions.iter().all(|companion| companion.subject != inbound.subject));
    let has_gone = |leader: &Subject, sequence: &[Inbound]| sequence.iter().all(|inbound| inbound.subject != *leader || inbound.is_lost());
    for i in 0..sequence.len() {
        // its leader has landed, or was lost on the way: it is still the other one
        let former = before.iter().find(|inbound| inbound.subject == sequence[i].subject);
        if let Some(former) = former.filter(|former| former.companion.as_ref().is_some_and(|companion| has_gone(&companion.leader, &sequence))) {
            (sequence[i].companion, sequence[i].spoken, sequence[i].aircraft_type) = (former.companion.clone(), former.spoken.clone(), former.aircraft_type.clone());
        }
    }
    sequence.sort_by(|one, other| one.order_nm.total_cmp(&other.order_nm));
    // a flight is not cut in two by whoever comes between its aircraft
    companions.sort_by(|one, other| other.order_nm.total_cmp(&one.order_nm));
    for companion in companions {
        if let Some(leader) = sequence.iter().position(|inbound| inbound.subject == *companion.flight()) {
            sequence.insert(leader + 1, companion);
        }
    }
    for i in 1..sequence.len() {
        // nobody knows how far behind a flight that is not seen
        if !sequence[i].is_lost() && !sequence[i - 1].is_lost() {
            sequence[i].behind_nm = Some((sequence[i].order_nm - sequence[i - 1].order_nm).max(0.0));
        }
    }
    sequence
}

/// The spacing between two flights on final will not hold.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Advice {
    pub gap_nm: f64,
    /// When the first one lands, if nobody changes speed.
    pub gap_at_landing_nm: f64,
    /// Greatest speed of the second one that keeps the spacing; none when it cannot fly slowly enough.
    pub speed_kt: Option<u32>,
}

pub fn spacing_advice(leader: &Inbound, follower: &Inbound, wanted_nm: f64) -> Option<Advice> {
    if leader.fix.is_none() || follower.fix.is_none() || leader.speed_kt < SLOWEST_KT || leader.to_go_nm < 1.0 {
        return None;
    }
    let gap_nm = follower.to_go_nm - leader.to_go_nm;
    let landing_in_h = leader.to_go_nm / leader.speed_kt;
    let gap_at_landing_nm = gap_nm - (follower.speed_kt - leader.speed_kt) * landing_in_h;
    if gap_at_landing_nm >= wanted_nm {
        return None;
    }
    let greatest_kt = leader.speed_kt + (gap_nm - wanted_nm) / landing_in_h;
    let rounded_kt = (greatest_kt / 10.0).floor() * 10.0;
    let slowest_kt = (leader.speed_kt - 40.0).max(100.0);
    Some(Advice { gap_nm, gap_at_landing_nm, speed_kt: (rounded_kt >= slowest_kt).then_some(rounded_kt as u32) })
}

/// Index of the airfield whose approach is worked: that of the selected flight if it is on final, else the one in use as long as
/// somebody lands there, else the first with somebody on final.
pub fn airfield_in_use(chart: &Chart, contacts: &[Contact], selected: Option<&Contact>, in_use: usize) -> usize {
    let path = |index: usize| chart.airfields.get(index).map(|airfield| Path::new(airfield, chart.variation_deg));
    let on_final = |index: usize, contact: &Contact| {
        let path = path(index)?;
        let place = pattern::place(path.airfield, &contact.track, pattern::cleared_side(path.airfield, contact), None).filter(|place| place.leg >= Leg::Initial);
        place.map(|place| place.to_go_nm).or_else(|| path.is_on_final(contact).then(|| path.fix(&contact.track).to_go_nm))
    };
    let all = 0..chart.airfields.len();
    let of_selected = selected.and_then(|contact| all.clone().filter_map(|index| Some((index, on_final(index, contact)?))).min_by(|one, other| one.1.total_cmp(&other.1)));
    if let Some((index, _)) = of_selected {
        return index;
    }
    let is_used = |index: &usize| contacts.iter().any(|contact| on_final(*index, contact).is_some());
    std::iter::once(in_use).chain(all).find(is_used).unwrap_or(in_use.min(chart.airfields.len().saturating_sub(1)))
}

/// 2500 ft above the airfield, not under the lowest level of its area, in whole thousands.
pub fn missed_approach_ft(chart: &Chart, airfield: &Airfield) -> f64 {
    let areas = chart.minimum_areas.iter().filter(|area| geometry::is_inside(&area.limits, airfield.position));
    let lowest_ft = areas.map(|area| area.level as f64 * 100.0).fold(airfield.elevation_ft + 2500.0, f64::max);
    (lowest_ft / 1000.0).ceil() * 1000.0
}

/// Whether the sector that takes the flight back is mostly left of the final.
pub fn is_sector_on_the_left(airfield: &Airfield, sector: &Sector) -> bool {
    let count = sector.limits.len().max(1) as f64;
    let middle = if sector.limits.is_empty() { sector.name_position } else { [0, 1].map(|axis| sector.limits.iter().map(|corner| corner[axis]).sum::<f64>() / count) };
    airfield.along_and_right_of_final(middle)[1] < 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use picture::chart::Runway;
    use picture::geometry::MPS_PER_KNOT;
    use picture::{FlightPlan, Work};
    use std::sync::Arc;

    fn kobuleti() -> Airfield {
        let runway = Runway { name: "07".into(), true_heading_deg: 69.0, length_ft: 7870.0, glide_path_deg: 3.0, decision_altitude_ft: 245.0 };
        Airfield { name: "Kobuleti".into(), code: "KBL".into(), position: [-8.3, -18.6].map(|nm| nm * METRES_PER_NM), elevation_ft: 45.0, runway, other_runways: Vec::new(), pattern: Default::default() }
    }

    fn velocity(heading_deg: f64, speed_kt: f64) -> Flat {
        geometry::offset([0.0, 0.0], heading_deg, speed_kt * MPS_PER_KNOT)
    }

    /// As the sample has it at 300 s.
    fn contact(callsign: &str, to: &str, position_nm: Flat, heading_deg: f64, speed_kt: f64, altitude_ft: f64) -> Contact {
        let plan = FlightPlan { callsign: callsign.into(), to: to.into(), ..FlightPlan::default() };
        let track = Track { position: position_nm.map(|nm| nm * METRES_PER_NM), velocity_mps: velocity(heading_deg, speed_kt), has_velocity: true, altitude_ft: Some(altitude_ft), ..Track::default() };
        Contact { track, plan: Some(Arc::new(plan)), work: Work::default() }
    }

    fn traffic() -> Vec<Contact> {
        let mut traffic = vec![
            contact("DODGE11", "Kobuleti", [23.0, 13.0], 226.0, 380.0, 14_000.0),
            contact("ENFLD11", "Kutaisi", [-15.0, 13.0], 96.0, 430.0, 18_000.0),
            contact("COLT21", "Kobuleti", [-38.0, -13.0], 122.0, 340.0, 9600.0),
            contact("UZI31", "Kobuleti", [-21.0, -23.5], 69.0, 210.0, 4300.0),
            contact("FORD61", "Kobuleti", [9.0, -35.0], 158.0, 210.0, 8000.0),
            contact("HAWG41", "Kobuleti", [-15.8, -21.5], 69.0, 165.0, 2600.0),
        ];
        traffic[2].work.heading = Some(120);
        traffic
    }

    /// On the final of `path`, going straight down along it.
    fn fix(path: &Path, to_go_nm: f64, right_ft: f64, high_ft: f64) -> Fix {
        let climb_fpm = -165.0 * FEET_PER_NM / 60.0 * path.slope();
        Fix { to_go_nm, right_ft, altitude_ft: Some(path.glide_altitude_ft(to_go_nm) + high_ft), right_fps: 0.0, climb_fpm: Some(climb_fpm), speed_kt: 165.0, course_deg: 69.0 }
    }

    #[test]
    fn a_track_is_seen_from_the_final() {
        let airfield = kobuleti();
        let path = Path::new(&airfield, 0.0);
        let on_axis = geometry::offset(airfield.threshold(), 249.0, (4.2 - path.threshold_nm()) * METRES_PER_NM);
        let position = geometry::offset(on_axis, 159.0, 180.0 * METRES_PER_FOOT);
        let track = Track { position, velocity_mps: velocity(69.0, 165.0), has_velocity: true, altitude_ft: Some(1500.0), ..Track::default() };
        let fix = path.fix(&track);
        assert!((fix.to_go_nm - 4.2).abs() < 1e-6 && (fix.right_ft - 180.0).abs() < 1e-3 && fix.right_fps.abs() < 1e-6, "{fix:?}");
        // 4.2 NM at 3° are 1337 ft, over an airfield at 45 ft
        assert!((path.high_ft(&fix).unwrap() - 118.0).abs() < 1.0);
        assert!((path.threshold_nm() - 0.157).abs() < 1e-3 && (path.decision_nm() - 0.628).abs() < 1e-3);
    }

    #[test]
    fn says_where_the_aircraft_is_and_where_to_turn() {
        let airfield = kobuleti();
        let path = Path::new(&airfield, 0.0);
        let mut talkdown = Talkdown::default();
        assert!(talkdown.follow(&path, &fix(&path, 4.2, 180.0, 70.0), "Hawg 41", 0.0));
        assert_eq!(talkdown.phrase().unwrap().text, "Hawg 41, 4 miles from touchdown, slightly above glide path, right of course, turn left heading 066.");
        // nothing changed; then it is back on the path, but the pilot was spoken to a moment ago
        assert!(!talkdown.follow(&path, &fix(&path, 4.15, 178.0, 69.0), "Hawg 41", 1.0));
        assert!(!talkdown.follow(&path, &fix(&path, 4.1, 0.0, 0.0), "Hawg 41", 2.0));
        assert!(talkdown.follow(&path, &fix(&path, 4.05, 0.0, 0.0), "Hawg 41", 6.0));
        assert_eq!(talkdown.phrase().unwrap().short, "On glide path, on course, turn right heading 069");
        // the wind blows from the right: the nose goes there
        let windy = Path { wind: Some(Wind { from_deg: 159.0, speed_kt: 20.0 }), ..path };
        let mut talkdown = Talkdown::default();
        talkdown.follow(&windy, &fix(&windy, 6.0, 0.0, 0.0), "Hawg 41", 0.0);
        assert_eq!(talkdown.phrase().unwrap().short, "6 miles from touchdown, on glide path, on course, heading 076");
    }

    /// From 10.5 NM to the runway, high and right at first, corrected little by little.
    #[test]
    fn talks_a_flight_down_to_the_threshold() {
        let airfield = kobuleti();
        let path = Path::new(&airfield, 0.0);
        let mut talkdown = Talkdown::default();
        let mut said: Vec<(f64, String)> = Vec::new();
        for second in 0..240 {
            let time_s = second as f64;
            let right_ft = 600.0 * (-time_s / 50.0).exp();
            // what is left of the steps of mode C once the tracker smoothed them
            let high_ft = 250.0 * (-time_s / 60.0).exp() + 10.0 * (time_s * 0.9).sin();
            let seen = Fix { right_fps: -right_ft / 50.0, ..fix(&path, 10.5 - 165.0 * time_s / 3600.0, right_ft, high_ft) };
            if talkdown.follow(&path, &seen, "Hawg 41", time_s) {
                said.push((time_s, talkdown.phrase().unwrap().text.clone()));
            }
        }
        assert_eq!(said[0].1, "Hawg 41, 11 miles from touchdown, slightly above glide path, right of course and correcting.");
        for miles in 2..=10 {
            assert_eq!(said.iter().filter(|(_, text)| text.contains(&format!(", {miles} miles from touchdown"))).count(), 1, "{miles}: {said:#?}");
        }
        let place = |words: &str| said.iter().position(|(_, text)| text.contains(words)).unwrap_or_else(|| panic!("{words}: {said:#?}"));
        assert!(place("1 mile from touchdown") < place("at decision altitude") && place("at decision altitude") + 1 == place("over landing threshold"));
        assert!(place("on glide path, on course") < place("5 miles"));
        assert!(!said.iter().any(|(_, text)| text.contains("missed approach")), "{said:#?}");
        assert!(said.windows(2).all(|pair| pair[0].1 != pair[1].1) && said.len() <= 20, "{said:#?}");
    }

    /// One flight brought down twice, in the words of each document.
    #[test]
    fn americans_say_neither_the_first_zero_nor_the_knots() {
        let airfield = kobuleti();
        let american = Path { wind: Some(Wind { from_deg: 60.0, speed_kt: 8.0 }), ..Path::new(&airfield, 0.0) };
        assert_eq!((american.runway_words(), american.wind_words().unwrap().as_str()), ("7", "wind 060 at 8"));
        let icao = Path { phraseology: Phraseology::Icao, ..american };
        assert_eq!((icao.runway_words(), icao.wind_words().unwrap().as_str()), ("07", "wind 060 degrees 8 knots"));
        // above the sea: 45 ft and 1,500 ft
        assert!(other_phrase(0, "Hawg 41", &american, true).short.contains("pattern altitude 1500 feet"));
    }

    #[test]
    fn icao_words_are_those_of_doc_4444() {
        let airfield = kobuleti();
        let path = Path { phraseology: Phraseology::Icao, wind: Some(Wind { from_deg: 60.0, speed_kt: 8.0 }), ..Path::new(&airfield, 0.0) };
        // without wind in the headings: they are not what is tested
        let calm = Path { wind: None, ..path };
        let mut talkdown = Talkdown::default();
        let mut say = |fix: Fix, time_s: f64| {
            talkdown.follow(&calm, &fix, "Hawg 41", time_s);
            talkdown.phrase().unwrap().short.clone()
        };
        assert_eq!(say(fix(&calm, 6.0, 0.0, 0.0), 0.0), "6 miles from touchdown, on glide path, on track, heading 069");
        assert_eq!(say(fix(&calm, 4.9, 0.0, 0.0), 20.0), "5 miles from touchdown, on glide path, on track, heading is good");
        assert_eq!(say(fix(&calm, 0.6, 0.0, 0.0), 100.0), "Check decision altitude, on glide path, on track");
        assert_eq!(say(fix(&calm, 0.1, 0.0, 0.0), 110.0), "Over threshold, on track");
        let mut talkdown = Talkdown::default();
        talkdown.follow(&calm, &fix(&calm, 3.0, 0.0, 0.0), "Hawg 41", 0.0);
        talkdown.follow(&calm, &fix(&calm, 2.0, 0.0, -150.0), "Hawg 41", 20.0);
        assert_eq!(talkdown.phrase().unwrap().short, "Go around immediately, climb to 3000 feet, heading 069, too low");
        assert_eq!(other_phrase(0, "Hawg 41", &path, false).short, "This will be a precision radar approach runway 07, do not acknowledge further transmissions");
        assert_eq!(other_phrase(2, "Hawg 41", &path, false).short, "Runway 07, cleared to land, wind 060 degrees 8 knots");
    }

    #[test]
    fn an_approach_out_of_limits_is_broken_off_once() {
        let airfield = kobuleti();
        let path = Path::new(&airfield, 0.0);
        let mut talkdown = Talkdown::default();
        talkdown.follow(&path, &fix(&path, 3.0, 0.0, 0.0), "Hawg 41", 0.0);
        assert!(talkdown.follow(&path, &fix(&path, 2.0, 0.0, -150.0), "Hawg 41", 20.0));
        assert_eq!(talkdown.phrase().unwrap().text, "Hawg 41, too low for safe approach, if runway not in sight, execute missed approach, climb to 3000 feet, heading 069.");
        // it climbs away: nothing more is said of the glide path
        assert!(!talkdown.follow(&path, &fix(&path, 1.5, 0.0, 600.0), "Hawg 41", 35.0));
        // too high is not a danger: the pilot is only told
        let mut talkdown = Talkdown::default();
        talkdown.follow(&path, &fix(&path, 2.0, 0.0, 200.0), "Hawg 41", 0.0);
        assert_eq!(talkdown.phrase().unwrap().short, "2 miles from touchdown, well above glide path, adjust rate of descent, on course, heading 069");
    }

    #[test]
    fn a_level_flight_is_told_when_to_descend() {
        let airfield = kobuleti();
        let path = Path::new(&airfield, 0.0);
        let mut talkdown = Talkdown::default();
        let mut descent_nm = None;
        for second in 0..80 {
            let to_go_nm = 12.4 - second as f64 * 165.0 / 3600.0;
            let level = Fix { altitude_ft: Some(3000.0), climb_fpm: Some(0.0), ..fix(&path, to_go_nm, 0.0, 0.0) };
            if talkdown.follow(&path, &level, "Hawg 41", second as f64) {
                let text = &talkdown.phrase().unwrap().text;
                if text.contains("begin descent") {
                    descent_nm = Some(to_go_nm);
                    break;
                }
                assert!(text.contains("approaching glide path"), "{text}");
            }
        }
        // 3000 ft are on the glide path at 9.3 NM
        assert!(descent_nm.is_some_and(|nm| (9.2..9.8).contains(&nm)), "{descent_nm:?}");
    }

    #[test]
    fn without_altitude_the_pilot_is_told_what_it_should_be() {
        let airfield = kobuleti();
        let path = Path::new(&airfield, 0.0);
        let mut talkdown = Talkdown::default();
        talkdown.follow(&path, &Fix { altitude_ft: None, climb_fpm: None, ..fix(&path, 5.0, 0.0, 0.0) }, "P4041", 0.0);
        assert_eq!(talkdown.phrase().unwrap().text, "P4041, 5 miles from touchdown, altitude should be 1600 feet, on course, heading 069.");
    }

    #[test]
    fn who_comes_to_the_runway() {
        let airfield = kobuleti();
        let sequence = sequence(&Path::new(&airfield, 0.0), &traffic(), &[]);
        let seen: Vec<(&str, Progress)> = sequence.iter().map(|inbound| (inbound.name.as_str(), inbound.progress)).collect();
        // FORD61 is bound for Kobuleti but flies away from it
        assert_eq!(seen, [("HAWG41", Progress::OnFinal), ("UZI31", Progress::OnFinal), ("COLT21", Progress::Vectors), ("DODGE11", Progress::Expected)]);
        assert!((sequence[0].to_go_nm - 7.55).abs() < 0.01 && (sequence[1].behind_nm.unwrap() - 5.57).abs() < 0.01, "{sequence:#?}");
        assert_eq!(sequence[0].behind_nm, None);
    }

    /// The tracker carries a lost track straight on: nothing may be made of where it says it is.
    #[test]
    fn a_flight_that_nobody_sees_is_lost_not_on_glide_path() {
        let airfield = kobuleti();
        let path = Path::new(&airfield, 0.0);
        let mut traffic = traffic();
        let seen = sequence(&path, &traffic, &[]);
        let mut talkdown = Talkdown::default();
        assert!(!talkdown.lose(&path, "Hawg 41"), "nobody talked to it");
        assert!(talkdown.follow(&path, &seen[0].fix.unwrap(), "Hawg 41", 0.0));

        traffic[5].track.coasting_s = Some(12.0);
        traffic[5].track.position = [-9.5 * METRES_PER_NM, -19.0 * METRES_PER_NM];
        let lost = sequence(&path, &traffic, &seen);
        assert_eq!((lost[0].name.as_str(), lost[0].progress, lost[0].fix, lost[0].to_go_nm), ("HAWG41", Progress::Lost, None, seen[0].to_go_nm));
        assert_eq!(lost[1].behind_nm, None);
        assert_eq!(spacing_advice(&lost[0], &lost[1], 5.0), None);
        assert!(!path.is_on_final(&traffic[5]));
        assert!(talkdown.lose(&path, "Hawg 41") && !talkdown.lose(&path, "Hawg 41"));
        assert_eq!(talkdown.phrase().unwrap().text, "Hawg 41, radar contact lost, if runway not in sight, execute missed approach, climb to 3000 feet, heading 069.");
        assert!(talkdown.follow(&path, &fix(&path, 3.0, 0.0, 0.0), "Hawg 41", 30.0));
        assert_eq!(talkdown.phrase().unwrap().short, "Radar contact, 3 miles from touchdown, on glide path, on course, heading 069");

        // the last that was seen of it is over the runway: it has landed
        let mut landing = seen.clone();
        landing[0].seen.to_go_nm = 0.1;
        assert!(sequence(&path, &traffic, &landing).iter().all(|inbound| inbound.name != "HAWG41"));
    }

    #[test]
    fn a_flight_by_the_overhead_lands_among_the_others() {
        let airfield = kobuleti();
        let path = Path::new(&airfield, 0.0);
        let shape = pattern::Shape::new(&airfield, picture::BreakSide::Left);
        let mut traffic = traffic();
        // at the initial point at 350 kt: some three minutes to fly, as at 7.5 NM on the final
        traffic[2] = contact("COLT21", "Kobuleti", shape.point(shape.initial_nm(), 0.0).map(|metres| metres / METRES_PER_NM), 69.0, 350.0, 1545.0);
        traffic[2].work.approach = Some(picture::Approach::Break(picture::BreakSide::Left));
        let sequence = sequence(&path, &traffic, &[]);
        let colt = sequence.iter().find(|inbound| inbound.name == "COLT21").unwrap();
        assert_eq!((colt.progress, colt.fix, colt.leg_in_pattern()), (Progress::Overhead(Leg::Initial), None, Some(Leg::Initial)));
        assert!((colt.to_go_nm - 11.5).abs() < 0.2 && (colt.order_nm - 7.0).abs() < 0.5, "{colt:?}");
        assert_eq!(sequence.iter().map(|inbound| inbound.name.as_str()).collect::<Vec<_>>(), ["COLT21", "HAWG41", "UZI31", "DODGE11"]);
    }

    #[test]
    fn two_aircraft_of_one_flight_stay_together() {
        let airfield = kobuleti();
        let path = Path::new(&airfield, 0.0);
        let shape = pattern::Shape::new(&airfield, picture::BreakSide::Left);
        let at = |past_nm: f64, aside_nm: f64| shape.point(past_nm, aside_nm).map(|metres| metres / METRES_PER_NM);
        // the leader is downwind, the other one half a mile behind
        let mut leader = contact("COLT21", "Kobuleti", at(0.0, 1.1), 249.0, 200.0, 1545.0);
        leader.work.approach = Some(picture::Approach::Break(picture::BreakSide::Left));
        let mut echo = contact("", "Kobuleti", at(0.5, 1.1), 249.0, 200.0, 1545.0);
        (echo.plan, echo.track.number) = (None, 4051);
        let flight = |aircraft_count: u8| {
            let mut leader = leader.clone();
            leader.plan = leader.plan.map(|plan| Arc::new(FlightPlan { aircraft_count, ..FlightPlan::clone(&plan) }));
            vec![leader, echo.clone()]
        };
        let both = sequence(&path, &flight(2), &[]);
        let second = both[1].companion.as_ref().unwrap();
        assert_eq!((both.len(), second.number, both[1].flight_name(), both[1].name.as_str()), (2, 2, "COLT21", "P4051"));
        // a plan for one aircraft makes nothing of the echo
        assert!(sequence(&path, &flight(1), &[]).iter().all(|inbound| inbound.companion.is_none()));
        // once the leader has landed, it is still the second aircraft
        let alone = sequence(&path, &flight(2)[1..], &both);
        assert!(alone.len() == 1 && alone[0].flight_name() == "COLT21" && alone[0].spoken == both[1].spoken);
    }

    #[test]
    fn the_runway_is_that_of_the_traffic() {
        let senaki = Airfield { name: "Senaki".into(), code: "SNK".into(), position: [0.0, 0.0], ..kobuleti() };
        let chart = Chart { airfields: vec![senaki, kobuleti()], ..Chart::default() };
        let traffic = traffic();
        assert_eq!(airfield_in_use(&chart, &traffic, None, 0), 1);
        assert_eq!(airfield_in_use(&chart, &traffic, Some(&traffic[0]), 0), 1);
        // nobody on final any more: it does not change
        assert_eq!(airfield_in_use(&chart, &traffic[..2], None, 1), 1);
        assert_eq!(airfield_in_use(&chart, &[], None, 0), 0);
    }

    #[test]
    fn advice_keeps_the_spacing() {
        let airfield = kobuleti();
        let path = Path::new(&airfield, 0.0);
        let inbound = |to_go_nm: f64, speed_kt: f64| Inbound {
            subject: Subject::Track(1),
            name: String::new(),
            spoken: String::new(),
            aircraft_type: String::new(),
            to_go_nm,
            order_nm: to_go_nm,
            speed_kt,
            progress: Progress::OnFinal,
            behind_nm: None,
            fix: Some(fix(&path, to_go_nm, 0.0, 0.0)),
            place: None,
            seen: fix(&path, to_go_nm, 0.0, 0.0),
            companion: None,
        };
        let leader = inbound(4.2, 165.0);
        assert_eq!(spacing_advice(&leader, &inbound(9.1, 210.0), 5.0).unwrap().speed_kt, Some(160));
        assert_eq!(spacing_advice(&leader, &inbound(9.6, 165.0), 5.0), None);
        // far enough now, not when the first one lands
        let later = spacing_advice(&inbound(7.55, 165.0), &inbound(13.12, 210.0), 5.0).unwrap();
        assert!(later.gap_nm > 5.0 && (later.gap_at_landing_nm - 3.51).abs() < 0.01 && later.speed_kt == Some(170), "{later:?}");
        assert_eq!(spacing_advice(&leader, &inbound(6.0, 210.0), 5.0).unwrap().speed_kt, None);
    }

    #[test]
    fn breaking_off_goes_up_and_back_to_the_sector() {
        let airfield = kobuleti();
        let area = |level: u16| picture::chart::MinimumArea { level, limits: vec![[-1e6, -1e6], [1e6, -1e6], [1e6, 1e6], [-1e6, 1e6]], label_position: [0.0, 0.0] };
        assert_eq!(missed_approach_ft(&Chart::default(), &airfield), 3000.0);
        assert_eq!(missed_approach_ft(&Chart { minimum_areas: vec![area(42)], ..Chart::default() }, &airfield), 5000.0);
        let north = Sector { name: "Senaki Approach".into(), code: "SA".into(), frequency: "132.000".into(), limits: Vec::new(), name_position: [0.0, 0.0] };
        assert!(is_sector_on_the_left(&airfield, &north));
    }
}
