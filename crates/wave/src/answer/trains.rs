//! The trains of pulses of modes A and C, and what two of them make when they overlap.

/// Between the first and the last pulse of a train.
pub(super) const TRAIN_US: f64 = 20.3;
const STEP_US: f64 = 1.45;
/// A pulse of 0.45 µs this near the middle of a place is taken for one of ours: assumed.
const WINDOW_US: f64 = 0.35;
/// Places after the first pulse, from the lowest digit: C1 A1 C2 A2 C4 A4, one that stays empty, B1 D1 B2 D2 B4 D4.
const PLACES: [(u16, u32); 12] = [
    (0o0010, 1), // C1
    (0o1000, 2), // A1
    (0o0020, 3), // C2
    (0o2000, 4), // A2
    (0o0040, 5), // C4
    (0o4000, 6), // A4
    (0o0100, 8), // B1
    (0o0001, 9), // D1
    (0o0200, 10), // B2
    (0o0002, 11), // D2
    (0o0400, 12), // B4
    (0o0004, 13), // D4
];
const LAST_PLACE: u32 = 14;
/// All the places that hold a digit: a pulse in the empty one changes nothing to what is read.
const DIGITS: u32 = 0b11_1111_0111_1110;

/// Pulses as bits, from the first to the last of the frame, which are always there. The digits ABCD of the code are octal.
pub(super) fn train_of(code: u16) -> u32 {
    let digits = PLACES.iter().filter(|(digit, _)| code & digit != 0).map(|(_, place)| 1 << place);
    digits.sum::<u32>() | 1 | 1 << LAST_PLACE
}

pub(super) fn code_of(train: u32) -> u16 {
    PLACES.iter().filter(|(_, place)| train & 1 << place != 0).map(|(digit, _)| digit).sum()
}

/// What is read in our places when `other` begins `late_us` after `ours`.
pub(super) fn overlapped(ours: u32, other: u32, late_us: f64) -> u32 {
    let places = (late_us / STEP_US).round();
    if (late_us - places * STEP_US).abs() > WINDOW_US || places.abs() > f64::from(LAST_PLACE) {
        return ours;
    }
    let shifted = if places >= 0.0 { other << places as u32 } else { other >> -places as u32 };
    ours | shifted & DIGITS
}

/// The code of a height in mode C: hundreds of feet, in Gillham's code, where one pulse alone changes from one step to the next.
pub(super) fn code_of_altitude(altitude_ft: f64) -> u16 {
    const LOWEST_FT: f64 = -1200.0;
    let hundreds = ((altitude_ft.clamp(-1000.0, 126_700.0) - LOWEST_FT) / 100.0).round() as u16;
    let (five_hundreds, rest) = (hundreds / 5, hundreds % 5);
    let gray = five_hundreds ^ (five_hundreds >> 1);
    // from the highest digit to the lowest
    const HIGHEST_FIRST: [u16; 8] = [0o0002, 0o0004, 0o1000, 0o2000, 0o4000, 0o0100, 0o0200, 0o0400];
    let high: u16 = HIGHEST_FIRST.iter().enumerate().filter(|(index, _)| gray & 1 << (7 - index) != 0).map(|(_, digit)| digit).sum();
    const RISING: [u16; 5] = [0o0010, 0o0030, 0o0020, 0o0060, 0o0040];
    high | RISING[usize::from(if five_hundreds % 2 == 0 { rest } else { 4 - rest })]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elementary::Draws;

    #[test]
    fn a_code_goes_into_pulses_and_back() {
        assert_eq!((train_of(0), train_of(0o7777)), (0b100_0000_0000_0001, 0b111_1111_0111_1111));
        assert!((0..0o10000).all(|code| code_of(train_of(code)) == code));
    }

    #[test]
    fn heights_are_those_of_mode_c() {
        let of = |altitude_ft: f64| code_of_altitude(altitude_ft);
        assert_eq!([of(0.0), of(1000.0), of(-1000.0)], [0o0620, 0o0320, 0o0020]);
        for step in -10..1266 {
            let (here, above) = (of(f64::from(step) * 100.0), of(f64::from(step + 1) * 100.0));
            assert_eq!((here ^ above).count_ones(), 1, "one pulse between {step} and the next");
            assert_eq!(here & 0o0001, 0, "D1 is never used");
        }
    }

    #[test]
    fn trains_mix_only_when_their_pulses_fall_on_each_other() {
        let (ours, other) = (train_of(0o4201), train_of(0o7012));
        assert_eq!(overlapped(ours, other, 0.0), ours | other);
        assert_eq!(overlapped(ours, other, 0.7), ours, "between two places");
        assert_eq!(overlapped(ours, other, 21.0), ours);
        assert_eq!(overlapped(ours, other, -21.0), ours);
        assert_eq!(overlapped(ours, other, TRAIN_US), ours, "their first pulse is on our last one");
        assert_eq!(overlapped(train_of(0), train_of(0), -7.0 * 1.45), train_of(0), "their last pulse is in the empty place");
        assert_eq!(overlapped(train_of(0), train_of(0), 1.45), train_of(0o0010));
    }

    #[test]
    fn half_the_codes_are_misread_when_nothing_parts_two_trains() {
        let mut draws = Draws::new(5);
        for (from_nm, to_nm, expected) in [(0.05, 0.5, 0.48), (0.5, 1.0, 0.40), (1.0, 1.643, 0.31), (1.7, 2.0, 0.0)] {
            let count = 60_000;
            let mut wrong = 0;
            for _ in 0..count {
                let mut code = || train_of((draws.part() * 4096.0) as u16);
                let (ours, other) = (code(), code());
                let late_us = (from_nm + (to_nm - from_nm) * draws.part()) * 1852.0 / 149.896;
                wrong += u32::from(overlapped(ours, other, late_us) != ours);
            }
            let share = f64::from(wrong) / f64::from(count);
            assert!((share - expected).abs() < 0.01, "{share} for {expected} from {from_nm} to {to_nm} NM");
        }
    }
}
