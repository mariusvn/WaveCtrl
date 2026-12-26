//! The reasons of the detection model in plain words: short in the table, whole on the scope, by radar in "Why".

use super::{feet_of_metres, miles};
use i18n::tr;
use radar::{Hidden, Reason};

/// The radar whose reason was kept as the most telling.
pub fn radar_of(aircraft: &Hidden) -> String {
    aircraft.reason_radar.clone()
}

pub fn short(reason: &Reason) -> &'static str {
    match reason {
        Reason::Off { .. } | Reason::Destroyed { .. } => tr!("No radar left"),
        Reason::OutOfRange { .. } => tr!("Too far"),
        Reason::AboveBeam => tr!("Above the beam"),
        Reason::AboveCeiling { .. } => tr!("Too high"),
        Reason::BelowBeam => tr!("Below the beam"),
        Reason::Hidden { is_horizon: true, .. } => tr!("Below the horizon"),
        Reason::Hidden { .. } => tr!("In a valley"),
        Reason::WeakEcho { .. } => tr!("Echo too weak"),
        Reason::BetweenLobes { .. } => tr!("Between two lobes"),
        Reason::InGround { .. } => tr!("Lost in the ground"),
        Reason::BlindSpeed { .. } => tr!("At a blind speed"),
        Reason::TooSlow { is_crossing: true, .. } => tr!("Across the beam"),
        Reason::TooSlow { .. } => tr!("Too slow"),
    }
}

/// On the scope, under the type.
pub fn sentence(reason: &Reason, radar: &str) -> String {
    match reason {
        Reason::Off { .. } | Reason::Destroyed { .. } => tr!("No radar left to see it").to_string(),
        Reason::OutOfRange { .. } => tr!("Too far from every radar").to_string(),
        Reason::AboveBeam => tr!("Above the beam of {radar}", radar = radar),
        Reason::AboveCeiling { .. } => tr!("Too high for {radar}", radar = radar),
        Reason::BelowBeam => tr!("Below the beam of {radar}", radar = radar),
        Reason::Hidden { is_horizon: true, too_low_m, .. } => tr!("Below the horizon, {height} too low", height = feet_of_metres(*too_low_m)),
        Reason::Hidden { too_low_m, .. } => tr!("In a valley, {height} too low", height = feet_of_metres(*too_low_m)),
        Reason::WeakEcho { .. } => tr!("Echo too weak for {radar}", radar = radar),
        Reason::BetweenLobes { .. } => tr!("Between two lobes of {radar}", radar = radar),
        Reason::InGround { .. } => tr!("Lost in the echoes of the ground for {radar}", radar = radar),
        Reason::BlindSpeed { .. } => tr!("At a blind speed of {radar}", radar = radar),
        Reason::TooSlow { is_hovering: true, .. } => tr!("Hovering, too slow to be seen").to_string(),
        Reason::TooSlow { is_crossing: true, .. } => tr!("Flying across the beam of {radar}", radar = radar),
        Reason::TooSlow { .. } => tr!("Too slow for {radar}", radar = radar),
    }
}

/// What hides it from one radar. `clock` writes a time of the recording.
pub fn cause(reason: &Reason, clock: impl Fn(f64) -> String) -> String {
    match reason {
        Reason::Off { since_s } => tr!("Off since {time}", time = clock(*since_s)),
        Reason::Destroyed { since_s } => tr!("Destroyed at {time}", time = clock(*since_s)),
        Reason::OutOfRange { distance_m, .. } => tr!("Too far, {distance}", distance = miles(*distance_m)),
        Reason::AboveBeam => tr!("Above the beam").to_string(),
        Reason::AboveCeiling { .. } => tr!("Too high").to_string(),
        Reason::BelowBeam => tr!("Below the beam").to_string(),
        Reason::Hidden { is_horizon: true, .. } => tr!("The horizon").to_string(),
        Reason::Hidden { ridge_distance_m, .. } => tr!("Ridge at {distance}", distance = miles(*ridge_distance_m)),
        Reason::WeakEcho { .. } => tr!("Echo too weak").to_string(),
        Reason::BetweenLobes { .. } => tr!("Between two lobes").to_string(),
        Reason::InGround { .. } => tr!("Lost in the ground").to_string(),
        Reason::BlindSpeed { .. } => tr!("At a blind speed").to_string(),
        Reason::TooSlow { is_hovering: true, .. } => tr!("Hovering").to_string(),
        Reason::TooSlow { radial_kt, .. } => tr!("{speed} kt towards it", speed = radial_kt.abs().round()),
    }
}

/// What it would take to be seen by that radar.
pub fn needed(reason: &Reason) -> String {
    match reason {
        Reason::Hidden { lowest_visible_m, .. } => feet_of_metres(*lowest_visible_m),
        Reason::OutOfRange { range_m, .. } => miles(*range_m),
        Reason::WeakEcho { missing_db } | Reason::BetweenLobes { missing_db } | Reason::InGround { missing_db } | Reason::BlindSpeed { missing_db, .. } => {
            tr!("{strength} dB more", strength = missing_db.ceil())
        }
        Reason::TooSlow { needed_kt, .. } => tr!("{speed} kt", speed = needed_kt.round()),
        Reason::AboveCeiling { ceiling_m } => tr!("under {height}", height = feet_of_metres(*ceiling_m)),
        Reason::Off { .. } | Reason::Destroyed { .. } | Reason::AboveBeam | Reason::BelowBeam => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_are_said_with_their_numbers() {
        let hidden = Reason::Hidden { ridge_distance_m: 31.2 * 1852.0, lowest_visible_m: 1341.0, too_low_m: 122.0, is_horizon: false, missing_db: 20.0 };
        assert_eq!(sentence(&hidden, "Senaki"), "In a valley, 400 ft too low");
        assert_eq!((cause(&hidden, |_| String::new()), needed(&hidden)), ("Ridge at 31 NM".to_string(), "4,400 ft".to_string()));
        assert_eq!(needed(&Reason::WeakEcho { missing_db: 5.2 }), "6 dB more");
        let crossing = Reason::TooSlow { radial_kt: 12.0, needed_kt: 60.0, is_hovering: false, is_crossing: true };
        assert_eq!(sentence(&crossing, "MAGIC11"), "Flying across the beam of MAGIC11");
        assert_eq!(cause(&Reason::Destroyed { since_s: 42.0 }, |_| "09:38".into()), "Destroyed at 09:38");
    }
}
