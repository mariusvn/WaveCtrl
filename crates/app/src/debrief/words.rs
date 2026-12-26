//! The reasons of the detection model in plain words: short in the table, whole on the scope, by radar in "Why".

use super::{feet_of_metres, miles};
use i18n::tr;
use radar::Reason;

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
        Reason::InGround { .. } => tr!("In the echoes of the ground"),
        Reason::BlindSpeed { .. } => tr!("At a blind speed"),
        Reason::TooSlow { is_hovering: true, .. } => tr!("Hovering"),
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
        Reason::WeakEcho { missing_db } => tr!("Echo {loss} dB too weak for {radar}", loss = whole(*missing_db), radar = radar),
        Reason::BetweenLobes { .. } => tr!("Between two lobes of {radar}", radar = radar),
        Reason::InGround { .. } => tr!("Lost in the echoes of the ground").to_string(),
        Reason::BlindSpeed { radial_kt, .. } => tr!("At a blind speed of {radar}, {speed} kt", radar = radar, speed = radial_kt.round()),
        Reason::TooSlow { is_hovering: true, .. } => tr!("Hovering, too slow to be seen").to_string(),
        Reason::TooSlow { is_crossing: true, .. } => tr!("Flying across the beam of {radar}", radar = radar),
        Reason::TooSlow { .. } => tr!("Too slow for {radar}", radar = radar),
    }
}

/// At least one: nobody would believe a lack of none.
fn whole(decibels: f64) -> f64 {
    decibels.round().max(1.0)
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
        Reason::InGround { .. } => tr!("The echoes of the ground").to_string(),
        Reason::BlindSpeed { radial_kt, .. } => tr!("Blind speed, {speed} kt", speed = radial_kt.round()),
        Reason::TooSlow { is_hovering: true, .. } => tr!("Hovering").to_string(),
        Reason::TooSlow { radial_kt, .. } => tr!("{speed} kt towards it", speed = radial_kt.abs().round()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_are_said_with_their_numbers() {
        let hidden = Reason::Hidden { ridge_distance_m: 31.2 * 1852.0, lowest_visible_m: 1341.0, too_low_m: 122.0, is_horizon: false, missing_db: 21.0 };
        assert_eq!(sentence(&hidden, "Senaki"), "In a valley, 400 ft too low");
        assert_eq!(cause(&hidden, |_| String::new()), "Ridge at 31 NM");
        let crossing = Reason::TooSlow { radial_kt: 12.0, needed_kt: 60.0, is_hovering: false, is_crossing: true };
        assert_eq!(sentence(&crossing, "MAGIC11"), "Flying across the beam of MAGIC11");
        let weak = Reason::WeakEcho { missing_db: 7.4 };
        assert_eq!((sentence(&weak, "Senaki"), cause(&weak, |_| String::new())), ("Echo 7 dB too weak for Senaki".into(), "Echo too weak".into()));
        assert_eq!(cause(&Reason::BlindSpeed { radial_kt: 101.4, missing_db: 9.0 }, |_| String::new()), "Blind speed, 101 kt");
        assert_eq!(cause(&Reason::Destroyed { since_s: 42.0 }, |_| "09:38".into()), "Destroyed at 09:38");
    }
}
