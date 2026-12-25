//! The overhead approach: how a flight in the pattern makes room for the others, and what to say to its pilot. The phrases are English
//! for the same reason as those of the talkdown.

use super::talkdown::{FEET_PER_NM, Inbound, Path, Phrase, final_seconds, is_led};
use picture::pattern::{Leg, Place, Shape};
use picture::{BreakSide, Subject};

/// Miles of final wanted between two flights when one of them comes by the overhead: they see each other, and the first has left the
/// runway when the second lands.
pub const SPACING_NM: f64 = 2.0;
/// Less than this is not worth a word.
const TOLERANCE_NM: f64 = 0.2;
/// Later than this, everything can still change by itself.
const NEAR_S: f64 = 420.0;
/// Speed around the downwind: a mile more of it is two miles to fly.
const DOWNWIND_KT: f64 = 180.0;
/// Before the break, the pilot is told what to do over the runway.
const BEFORE_BREAK_S: f64 = 25.0;
const BETWEEN_PHRASES_S: f64 = 8.0;

/// How a flight in the pattern makes room: the one that comes straight in goes on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Manoeuvre {
    HoldAtInitial,
    BreakAtDepartureEnd,
    /// Along the runway without breaking, and once more to the initial point.
    ContinueStraightThrough,
    ExtendDownwind { nm: f64 },
    GoAround,
}

/// What a flight by the overhead has to do, and the index of the flight it does it for.
pub fn manoeuvre(path: &Path, sequence: &[Inbound], index: usize) -> Option<(Manoeuvre, usize)> {
    let inbound = &sequence[index];
    if is_led(sequence, index) {
        return None;
    }
    let place = inbound.place.filter(|place| !inbound.is_lost() && place.to_go_s < NEAR_S)?;
    let is_committed = |other: &Inbound| other.fix.is_some() || other.leg_in_pattern().is_some();
    let ahead = flight_ahead(sequence, index).filter(|&ahead| is_committed(&sequence[ahead]));
    // it goes behind the one that comes straight in after it, if its last aircraft cannot land well before
    let is_ours = |other: &usize| sequence.get(*other).is_some_and(|other| other.is_same_flight(inbound));
    let last = (index..sequence.len()).take_while(is_ours).last().unwrap_or(index);
    let behind = Some(last + 1).filter(|&behind| sequence.get(behind).is_some_and(|other| other.fix.is_some()));
    let gap_nm = |other: usize| (sequence[other].order_nm - inbound.order_nm).abs();
    let gap_after_last_nm = |other: usize| (sequence[other].order_nm - sequence[last].order_nm).max(0.0);
    let lacking_ahead = ahead.map(|other| (SPACING_NM - gap_nm(other), other));
    let lacking_behind = behind.filter(|&other| gap_after_last_nm(other) < SPACING_NM - TOLERANCE_NM).map(|other| (SPACING_NM + gap_nm(other), other));
    let (lacking_nm, other) = lacking_behind.or(lacking_ahead).filter(|(lacking_nm, _)| *lacking_nm > TOLERANCE_NM)?;
    let lacking_s = final_seconds(lacking_nm);
    let manoeuvre = match place.leg {
        Leg::Inbound => Manoeuvre::HoldAtInitial,
        Leg::Initial => {
            let shape = Shape::new(path.airfield, place.side);
            // there and back along the rest of the runway
            let longer_s = 2.0 * (shape.runway_end_nm() - shape.break_nm()) / ((inbound.speed_kt.max(200.0) + 200.0) / 2.0) * 3600.0;
            // what is left can be made downwind, by one mile at most: farther, the flight loses the runway
            if lacking_s <= longer_s + 2.0 / DOWNWIND_KT * 3600.0 { Manoeuvre::BreakAtDepartureEnd } else { Manoeuvre::ContinueStraightThrough }
        }
        Leg::Break | Leg::Downwind => Manoeuvre::ExtendDownwind { nm: ((lacking_s * DOWNWIND_KT / 3600.0 / 2.0) * 2.0).ceil() / 2.0 },
        Leg::Base | Leg::Final if lacking_nm > SPACING_NM / 2.0 => Manoeuvre::GoAround,
        Leg::Base | Leg::Final | Leg::Landed => return None,
    };
    Some((manoeuvre, other))
}

/// The last aircraft before those of this flight.
fn flight_ahead(sequence: &[Inbound], index: usize) -> Option<usize> {
    (0..index).rev().find(|&ahead| !sequence[ahead].is_same_flight(&sequence[index]))
}

/// When something is said.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Call {
    Approved,
    Initial,
    Break,
    Downwind,
    Base,
}

impl Call {
    fn at(place: &Place, speed_kt: f64) -> Option<Call> {
        match place.leg {
            Leg::Inbound => Some(Call::Approved),
            Leg::Initial if place.leg_nm / speed_kt.max(100.0) * 3600.0 > BEFORE_BREAK_S => Some(Call::Initial),
            Leg::Initial => Some(Call::Break),
            Leg::Break | Leg::Downwind => Some(Call::Downwind),
            Leg::Base => Some(Call::Base),
            Leg::Final | Leg::Landed => None,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
struct Said {
    call: Call,
    side: BreakSide,
    /// Without its distance, which changes at each picture.
    manoeuvre: Option<std::mem::Discriminant<Manoeuvre>>,
    ahead: Option<Subject>,
}

/// What is said to one flight that comes by the overhead: one phrase for each leg, and one when it has to make room.
#[derive(Clone, Debug, Default)]
pub struct OverheadTalk {
    said: Option<Said>,
    said_s: f64,
    phrase: Option<Phrase>,
    is_lost: bool,
}

impl OverheadTalk {
    pub fn phrase(&self) -> Option<&Phrase> {
        self.phrase.as_ref()
    }

    /// Nobody sees it any more; `leg` is the last that was known. Returns whether that is something new to say.
    pub fn lose(&mut self, path: &Path, spoken: &str, leg: Leg) -> bool {
        if self.is_lost {
            return false;
        }
        let body = match leg {
            Leg::Inbound => "radar contact lost, say position and altitude".to_string(),
            Leg::Initial => "radar contact lost, report the break".to_string(),
            Leg::Break | Leg::Downwind => "radar contact lost, report base".to_string(),
            Leg::Base | Leg::Final | Leg::Landed => {
                let words = path.words("radar contact lost, if runway not in sight, execute missed approach", "identification lost, continue visually or go around");
                format!("{words}, climb to {:.0} feet", path.missed_approach_ft)
            }
        };
        *self = OverheadTalk { phrase: Some(Phrase::new(spoken, &body)), is_lost: true, ..OverheadTalk::default() };
        true
    }

    /// Returns whether there is something new to say.
    pub fn follow(&mut self, path: &Path, sequence: &[Inbound], index: usize, time_s: f64) -> bool {
        let inbound = &sequence[index];
        let Some(place) = inbound.place else { return false };
        let Some(call) = Call::at(&place, inbound.speed_kt) else { return false };
        let asked = manoeuvre(path, sequence, index);
        let ahead = asked.map(|(_, other)| other).or(flight_ahead(sequence, index)).and_then(|other| sequence.get(other)).filter(|other| other.fix.is_some() || other.leg_in_pattern().is_some());
        let manoeuvre = asked.map(|(manoeuvre, _)| manoeuvre);
        let now = Said { call, side: place.side, manoeuvre: manoeuvre.as_ref().map(std::mem::discriminant), ahead: ahead.map(|ahead| ahead.subject.clone()) };
        let is_new = match &self.said {
            None => true,
            Some(before) if before.call != now.call => true,
            Some(before) => *before != now && time_s - self.said_s >= BETWEEN_PHRASES_S,
        };
        if !is_new {
            return false;
        }
        // told once already, and the other way: only the base turn cannot be changed any more
        let has_new_side = self.said.as_ref().is_some_and(|said| said.side != place.side) && matches!(call, Call::Initial | Call::Break);
        let was_extending = self.said.as_ref().is_some_and(|said| said.call == Call::Downwind && said.manoeuvre.is_some());
        let mut parts = Vec::new();
        if std::mem::take(&mut self.is_lost) {
            parts.push("radar contact".to_string());
        }
        if has_new_side {
            parts.push(break_words(place.side).to_string());
        }
        // a flight counts for one, however many they are
        let flights_before = (0..index).filter(|&other| !is_led(sequence, other) && !sequence[other].is_same_flight(inbound)).count();
        parts.extend(words(path, call, place.side, manoeuvre, was_extending, following(flights_before, ahead)));
        self.said = Some(now);
        self.said_s = time_s;
        let phrase = Phrase::new(&inbound.spoken, &parts.join(", "));
        if self.phrase.as_ref() == Some(&phrase) {
            return false;
        }
        self.phrase = Some(phrase);
        true
    }
}

fn break_words(side: BreakSide) -> &'static str {
    if side == BreakSide::Left { "left break" } else { "right break" }
}

fn words(path: &Path, call: Call, side: BreakSide, manoeuvre: Option<Manoeuvre>, was_extending: bool, following: Option<String>) -> Vec<String> {
    let runway = format!("runway {}", path.airfield.runway.name);
    let report_base = "report base, gear down";
    let texts = |texts: &[&str]| texts.iter().map(|text| text.to_string()).collect::<Vec<_>>();
    match (call, manoeuvre) {
        (_, Some(Manoeuvre::GoAround)) => texts(&["go around", "report initial"]),
        (Call::Approved, asked) => {
            let mut parts = vec![path.airfield.name.clone(), runway, "overhead approved".to_string(), break_words(side).to_string()];
            parts.push(if asked.is_some() { "hold at the initial".to_string() } else { "report initial".to_string() });
            parts
        }
        (Call::Initial, asked) => {
            // whether it can break is only known once it is near: until then, whom to look for
            let mut parts: Vec<String> = following.into_iter().collect();
            if asked == Some(Manoeuvre::ContinueStraightThrough) {
                parts.push("expect to continue straight through".to_string());
            }
            parts.push("report the break".to_string());
            parts
        }
        (Call::Break, Some(Manoeuvre::ContinueStraightThrough)) => texts(&["continue straight through", "report departure end"]),
        (Call::Break, Some(_)) => {
            let mut parts = texts(&["break at the departure end"]);
            parts.extend(following);
            parts.push(report_base.to_string());
            parts
        }
        (Call::Break, None) => {
            let mut parts = texts(&["break approved"]);
            parts.extend(following);
            parts.push(report_base.to_string());
            parts
        }
        (Call::Downwind, Some(_)) => {
            let mut parts = texts(&["extend downwind"]);
            parts.extend(following);
            parts
        }
        (Call::Downwind, None) => {
            let mut parts = if was_extending { texts(&["turn base"]) } else { Vec::new() };
            parts.extend(following);
            parts.push(report_base.to_string());
            parts
        }
        (Call::Base, _) => {
            // the clearance to land is the tower's
            let mut parts = texts(&["check gear down", "continue"]);
            parts.extend(path.wind_words());
            parts
        }
    }
}

/// "number two, follow the A-10 on two mile final".
fn following(flights_before: usize, ahead: Option<&Inbound>) -> Option<String> {
    const NUMBERS: [&str; 10] = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
    let ahead = ahead?;
    let place = match (ahead.leg_in_pattern(), &ahead.fix) {
        (Some(Leg::Initial), _) => "at the initial".to_string(),
        (Some(Leg::Break), _) => "in the break".to_string(),
        (Some(Leg::Downwind), _) => "on downwind".to_string(),
        (Some(Leg::Base), _) => "on base".to_string(),
        (_, Some(fix)) if fix.to_go_nm * FEET_PER_NM > 3000.0 => match NUMBERS.get((fix.to_go_nm.round().max(1.0) as usize) - 1) {
            Some(miles) => format!("on {miles} mile final"),
            None => format!("on {:.0} mile final", fix.to_go_nm),
        },
        _ => "on short final".to_string(),
    };
    // the flight it goes behind may be the next one in the sequence
    let number = NUMBERS.get(flights_before.max(1)).copied().unwrap_or("last");
    let kind = short_type(&ahead.aircraft_type);
    Some(if kind.is_empty() { format!("number {number}, follow traffic {place}") } else { format!("number {number}, follow the {kind} {place}") })
}

/// "A-10" for "A-10C": nobody says the variant.
fn short_type(aircraft_type: &str) -> &str {
    let without_variant = aircraft_type.trim_end_matches(|character: char| character.is_ascii_uppercase());
    if without_variant.ends_with(|character: char| character.is_ascii_digit()) { without_variant } else { aircraft_type }
}

#[cfg(test)]
mod tests {
    use super::super::talkdown::{Companion, Fix, Progress};
    use super::*;
    use picture::chart::{Airfield, Runway};

    fn kobuleti() -> Airfield {
        let runway = Runway { name: "07".into(), true_heading_deg: 69.0, length_ft: 7870.0, glide_path_deg: 3.0, decision_altitude_ft: 245.0 };
        Airfield { name: "Kobuleti".into(), code: "KBL".into(), position: [0.0, 0.0], elevation_ft: 45.0, runway, other_runways: Vec::new(), pattern: Default::default() }
    }

    fn inbound(name: &str, aircraft_type: &str, order_nm: f64, leg: Option<(Leg, f64)>) -> Inbound {
        let fix = Fix { to_go_nm: order_nm, right_ft: 0.0, altitude_ft: None, right_fps: 0.0, climb_fpm: None, speed_kt: 165.0, course_deg: 69.0 };
        let place = leg.map(|(leg, leg_nm)| Place { leg, side: BreakSide::Left, leg_nm, to_go_nm: leg_nm + 6.0, to_go_s: final_seconds(order_nm), width_nm: 1.1 });
        Inbound {
            subject: Subject::Callsign(name.into()),
            name: name.into(),
            spoken: "Colt 21".into(),
            aircraft_type: aircraft_type.into(),
            to_go_nm: order_nm,
            order_nm,
            speed_kt: if leg.is_some() { 350.0 } else { 165.0 },
            progress: place.map_or(Progress::OnFinal, |place| Progress::Overhead(place.leg)),
            behind_nm: None,
            fix: place.is_none().then_some(fix),
            place,
            seen: fix,
            companion: None,
        }
    }

    #[test]
    fn one_phrase_for_each_leg() {
        let airfield = kobuleti();
        let path = Path::new(&airfield, 0.0);
        let mut talk = OverheadTalk::default();
        let mut said = Vec::new();
        let way = [(Leg::Inbound, 6.0), (Leg::Initial, 5.6), (Leg::Initial, 2.0), (Leg::Break, 1.0), (Leg::Downwind, 1.5), (Leg::Base, 1.0), (Leg::Final, 0.8), (Leg::Landed, 0.0)];
        for (step, leg) in way.into_iter().enumerate() {
            let order_nm = 9.0 - step as f64;
            for repeated in 0..3 {
                if talk.follow(&path, &[inbound("COLT21", "F/A-18C", order_nm, Some(leg))], 0, step as f64 * 20.0 + repeated as f64) {
                    said.push(talk.phrase().unwrap().text.clone());
                }
            }
        }
        let expected = [
            "Colt 21, Kobuleti, runway 07, overhead approved, left break, report initial.",
            "Colt 21, report the break.",
            "Colt 21, break approved, report base, gear down.",
            "Colt 21, report base, gear down.",
            "Colt 21, check gear down, continue.",
        ];
        assert_eq!(said, expected);
        assert!(talk.lose(&path, "Colt 21", Leg::Downwind) && !talk.lose(&path, "Colt 21", Leg::Downwind));
        assert_eq!(talk.phrase().unwrap().text, "Colt 21, radar contact lost, report base.");
    }

    #[test]
    fn the_flight_in_the_pattern_makes_room() {
        let airfield = kobuleti();
        let path = Path::new(&airfield, 0.0);
        let hawg = |order_nm: f64| inbound("HAWG41", "A-10C", order_nm, None);
        let colt = |order_nm: f64, leg: Leg, leg_nm: f64| inbound("COLT21", "F/A-18C", order_nm, Some((leg, leg_nm)));
        let asked = |sequence: &[Inbound]| sequence.iter().position(|inbound| inbound.place.is_some()).and_then(|index| manoeuvre(&path, sequence, index));
        assert_eq!(asked(&[hawg(2.0), colt(4.5, Leg::Downwind, 1.0)]), None);
        assert_eq!(asked(&[hawg(2.0), colt(3.0, Leg::Downwind, 1.0)]), Some((Manoeuvre::ExtendDownwind { nm: 1.0 }, 0)));
        assert_eq!(asked(&[hawg(4.0), colt(5.0, Leg::Initial, 2.0)]), Some((Manoeuvre::BreakAtDepartureEnd, 0)));
        // it would land just before the other one: it goes behind, which is more than the runway gives
        assert_eq!(asked(&[colt(5.0, Leg::Initial, 2.0), hawg(6.0)]), Some((Manoeuvre::ContinueStraightThrough, 1)));
        assert_eq!(asked(&[hawg(8.0), colt(9.0, Leg::Inbound, 3.0)]), Some((Manoeuvre::HoldAtInitial, 0)));
        assert_eq!(asked(&[hawg(1.0), colt(1.5, Leg::Base, 1.0)]), Some((Manoeuvre::GoAround, 0)));

        let mut talk = OverheadTalk::default();
        talk.follow(&path, &[hawg(2.0), colt(3.0, Leg::Downwind, 1.0)], 1, 0.0);
        assert_eq!(talk.phrase().unwrap().text, "Colt 21, extend downwind, number two, follow the A-10 on two mile final.");
        assert!(talk.follow(&path, &[hawg(1.0), colt(3.0, Leg::Downwind, 1.0)], 1, 20.0));
        assert_eq!(talk.phrase().unwrap().text, "Colt 21, turn base, number two, follow the A-10 on one mile final, report base, gear down.");
        assert!(talk.follow(&path, &[colt(5.0, Leg::Initial, 2.0), hawg(6.0)], 0, 40.0));
        assert_eq!(talk.phrase().unwrap().text, "Colt 21, continue straight through, report departure end.");
    }

    /// The leader makes room for both, and nobody is told to keep away from their own wingman.
    #[test]
    fn a_flight_of_two_is_one_flight() {
        let airfield = kobuleti();
        let path = Path::new(&airfield, 0.0);
        let second = |order_nm: f64| {
            let companion = Companion { leader: Subject::Callsign("COLT21".into()), callsign: "COLT21".into(), number: 2 };
            Inbound { companion: Some(companion), ..inbound("P4051", "F/A-18C", order_nm, Some((Leg::Downwind, 1.0))) }
        };
        let colt = |order_nm: f64| inbound("COLT21", "F/A-18C", order_nm, Some((Leg::Downwind, 1.0)));
        let hawg = |order_nm: f64| inbound("HAWG41", "A-10C", order_nm, None);
        let alone = [colt(3.0), second(3.4)];
        assert_eq!([manoeuvre(&path, &alone, 0), manoeuvre(&path, &alone, 1)], [None, None]);
        // enough room behind the leader, not behind the other one
        let before_hawg = [colt(3.0), second(3.4), hawg(5.1)];
        assert!(matches!(manoeuvre(&path, &before_hawg, 0), Some((Manoeuvre::ExtendDownwind { .. }, 2))));
        let after_colt = [colt(3.0), second(3.4), inbound("UZI31", "M-2000C", 4.4, Some((Leg::Downwind, 1.2)))];
        let mut talk = OverheadTalk::default();
        assert!(talk.follow(&path, &after_colt, 2, 0.0));
        assert!(talk.phrase().unwrap().text.contains("number two, follow the F/A-18 on downwind"), "{:?}", talk.phrase());
    }

    #[test]
    fn a_change_of_side_is_said() {
        let airfield = kobuleti();
        let path = Path::new(&airfield, 0.0);
        let mut colt = inbound("COLT21", "F/A-18C", 8.0, Some((Leg::Initial, 5.0)));
        let mut talk = OverheadTalk::default();
        talk.follow(&path, std::slice::from_ref(&colt), 0, 0.0);
        colt.place.as_mut().unwrap().side = BreakSide::Right;
        assert!(talk.follow(&path, std::slice::from_ref(&colt), 0, 20.0));
        assert_eq!(talk.phrase().unwrap().text, "Colt 21, right break, report the break.");
    }

    #[test]
    fn the_variant_is_not_said() {
        assert_eq!(["A-10C", "F/A-18C", "M-2000C", "E-3A", "KC-135", "UH-60A", "TANKER", ""].map(short_type), ["A-10", "F/A-18", "M-2000", "E-3", "KC-135", "UH-60", "TANKER", ""]);
    }
}
