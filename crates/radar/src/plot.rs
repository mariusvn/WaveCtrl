//! What one passage of a beam brings back: only what that radar measures, with its error, and nothing that says who it is.

use crate::detection::{Answer, Antenna, Look};
use crate::model::RadarModel;
use crate::sight::drop_m;
use picture::geometry::{METRES_PER_FOOT, distance_m};
use std::cmp::Ordering;
use world::Flat;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Height {
    pub altitude_ft: f64,
    /// One standard deviation.
    pub error_ft: f64,
    /// Said by the transponder rather than measured.
    pub is_mode_c: bool,
}

/// What came back when the radar asked who is there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reply {
    /// It does not ask, or an answer from there would not be heard for sure.
    NotExpected,
    /// An answer would have been heard, and there was none: no transponder, or off, or hidden by the aircraft itself in a turn. The radar
    /// cannot tell which.
    Silence,
    /// Something answered, and nobody can read it: two answers at once, for instance. It holds no code, not even a likely one.
    Doubtful,
    Valid {
        /// None when only mode 4 answered.
        code: Option<u16>,
        /// A valid answer in mode 4.
        is_friend: bool,
    },
}

/// Speed away from the radar, over the ground.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RadialSpeed {
    pub away_mps: f64,
    /// One standard deviation.
    pub error_mps: f64,
    /// It may as well be this much more or less, any number of times.
    pub fold_mps: Option<f64>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Plot {
    pub time_s: f64,
    /// Index of the radar on its side.
    pub radar: usize,
    /// Where it was measured from.
    pub antenna: Antenna,
    /// Along the ray, not over the ground: how far the aircraft is also depends on its height, which many radars do not know.
    pub slant_range_m: f64,
    /// Measured direction, over the ground, of length 1.
    pub outwards: Flat,
    /// Errors, one standard deviation, along the ray and across it.
    pub error_along_m: f64,
    pub error_across_m: f64,
    pub height: Option<Height>,
    pub away: Option<RadialSpeed>,
    pub reply: Reply,
    pub has_echo: bool,
    /// Of being seen again at the next turn, as far as the strength of the echo tells.
    pub chance: f32,
    /// Plots that this radar makes out of nothing around there: for each square metre, in a turn. Given by `Detector::false_plots_per_m2`.
    pub false_per_m2: f32,
}

/// Errors, in standard deviations, by which a plot at the edge of a transponder's range may be inside in truth.
const EDGE_ERRORS: f64 = 3.0;
/// Beside the antenna an error may be larger than the distance: no plot is nearer than this, whatever was measured.
pub(crate) const NEAREST_M: f64 = 1.0;
/// Of the slant range: an aircraft is never taken to be higher above the antenna than this, or it would have no distance.
const STEEPEST: f64 = 0.98;

impl Plot {
    pub fn code(&self) -> Option<u16> {
        if let Reply::Valid { code, .. } = self.reply { code } else { None }
    }

    /// A valid answer in mode 4, which comes with or without a code.
    pub fn is_friend(&self) -> bool {
        matches!(self.reply, Reply::Valid { is_friend: true, .. })
    }

    /// It was asked for a code, and gave none that would have been heard.
    pub(crate) fn has_kept_its_code(&self) -> bool {
        matches!(self.reply, Reply::Silence | Reply::Valid { code: None, .. })
    }

    /// This radar asked in mode 4 and got no valid answer.
    pub(crate) fn has_failed_mode_4(&self, model: &RadarModel) -> bool {
        model.has_mode_4 && matches!(self.reply, Reply::Silence | Reply::Valid { is_friend: false, .. })
    }

    /// Where the aircraft is if it flies at that altitude, and how many metres farther it seems for each metre that it flies higher.
    pub(crate) fn place_at(&self, altitude_m: f64) -> (Flat, f64) {
        let level_m = altitude_m - self.antenna.altitude_m;
        let slant_range_m = self.slant_range_m.max(NEAREST_M);
        let ground_m = |above_m: f64| (slant_range_m * slant_range_m - above_m * above_m).max(0.0).sqrt();
        let most_m = STEEPEST * slant_range_m;
        let above_m = (level_m - drop_m(ground_m(level_m.clamp(-most_m, most_m)))).clamp(-most_m, most_m);
        let distance_m = ground_m(above_m);
        let position = [0, 1].map(|axis| self.antenna.position[axis] + self.outwards[axis] * distance_m);
        (position, above_m / distance_m)
    }
}

/// Mode C counts by hundreds of feet.
const MODE_C_STEP_FT: f64 = 100.0;
/// Error of a height rounded to a hundred feet, with a little more for its smoothing.
const MODE_C_ERROR_FT: f64 = 40.0;
const SEED: u64 = 0x5761_7665_4374_726c;

/// Chance that is the same at each run.
struct Chance(u64);

impl Chance {
    fn new(words: [u64; 3]) -> Chance {
        Chance(words.into_iter().fold(SEED, |state, word| mix(state ^ word)))
    }

    /// In 0..1.
    fn draw(&mut self) -> f64 {
        self.0 = mix(self.0);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Mean 0 and standard deviation 1; a triangle rather than a bell, so that no plot ever lands absurdly far.
    fn error(&mut self) -> f64 {
        (self.draw() + self.draw() - 1.0) * 6f64.sqrt()
    }
}

/// The finaliser of splitmix64.
pub(crate) fn mix(word: u64) -> u64 {
    let word = word.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let word = (word ^ (word >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let word = (word ^ (word >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    word ^ (word >> 31)
}

/// The plot of one aircraft alone, as examined: with the errors of that radar, whatever the strength of the echo.
pub(crate) fn measure(look: &Look, answer: &Answer) -> Plot {
    let Look { model, antenna, state, .. } = *look;
    let ground_m = distance_m(antenna.position, state.position).max(1.0);
    let [east, north] = [0, 1].map(|axis| (state.position[axis] - antenna.position[axis]) / ground_m);
    let slant_m = ground_m.hypot(state.altitude_m - antenna.altitude_m - drop_m(ground_m));
    let mut chance = Chance::new([look.radar as u64, look.turn, look.entropy]);
    let slant_range_m = (slant_m + chance.error() * model.error_range_m).max(NEAREST_M);
    let (sine, cosine) = (chance.error() * model.error_bearing_deg.to_radians()).sin_cos();

    let code = look.squawk().filter(|_| answer.has_answered);
    let is_friend = answer.has_answered && look.is_friend_in_mode_4();
    let is_well_in_range = model.transponder_range_m().is_some_and(|range_m| slant_range_m + EDGE_ERRORS * model.error_range_m < range_m);
    let reply = match (code.is_some() || is_friend, is_well_in_range) {
        (true, _) => Reply::Valid { code, is_friend },
        (false, true) => Reply::Silence,
        (false, false) => Reply::NotExpected,
    };
    let altitude_ft = state.altitude_m / METRES_PER_FOOT;
    let height = if code.is_some() {
        Some(Height { altitude_ft: (altitude_ft / MODE_C_STEP_FT).round() * MODE_C_STEP_FT, error_ft: MODE_C_ERROR_FT, is_mode_c: true })
    } else if model.measures_altitude {
        Some(Height { altitude_ft: altitude_ft + chance.error() * model.error_altitude_ft, error_ft: model.error_altitude_ft, is_mode_c: false })
    } else {
        None
    };
    Plot {
        time_s: look.time_s,
        radar: look.radar,
        antenna,
        slant_range_m,
        outwards: [east * cosine + north * sine, north * cosine - east * sine],
        error_along_m: model.error_range_m,
        error_across_m: model.error_bearing_deg.to_radians() * ground_m,
        height,
        away: None,
        reply,
        has_echo: answer.echo.is_ok(),
        chance: 1.0,
        false_per_m2: 0.0,
    }
}

/// The same order whatever that of the recording, which is that of the simulator's identifiers.
pub(crate) fn plot_order(a: &Plot, b: &Plot) -> Ordering {
    let values = |plot: &Plot| [plot.time_s, plot.radar as f64, plot.slant_range_m, plot.outwards[0], plot.outwards[1], f64::from(plot.chance)];
    let said = |plot: &Plot| (plot.code(), plot.is_friend(), plot.reply == Reply::Doubtful, plot.has_echo);
    let pairs = values(a).into_iter().zip(values(b));
    pairs.map(|(a, b)| a.total_cmp(&b)).find(|order| order.is_ne()).unwrap_or_else(|| said(a).cmp(&said(b)))
}

/// Echoes of one radar that fall in one of its resolution cells come out as one, and the others as they are.
pub(crate) fn merge_cells(mut plots: Vec<Plot>, model: &RadarModel, merged: &mut Vec<Plot>) {
    plots.sort_by(plot_order);
    let sine = model.resolution_deg.to_radians().sin();
    while !plots.is_empty() {
        let (first, first_range_m) = (plots[0].outwards, plots[0].slant_range_m);
        let is_in_cell = |plot: &Plot| {
            let is_same_way = (plot.outwards[0] * first[1] - plot.outwards[1] * first[0]).abs() <= sine;
            is_same_way && (plot.slant_range_m - first_range_m).abs() <= model.resolution_m
        };
        if plots.iter().skip(1).any(is_in_cell) {
            let (cell, others): (Vec<Plot>, Vec<Plot>) = plots.into_iter().partition(is_in_cell);
            plots = others;
            merge(&cell, merged);
        } else {
            merged.push(plots.remove(0));
        }
    }
}

/// One plot for each code heard in the cell, or one for all the echoes. An echo that says nothing is taken in by those that answer.
fn merge(cell: &[Plot], merged: &mut Vec<Plot>) {
    let mut codes: Vec<Option<u16>> = cell.iter().map(Plot::code).filter(Option::is_some).collect();
    codes.sort_unstable();
    codes.dedup();
    if codes.is_empty() {
        codes.push(None);
    }
    let has_echo = cell.iter().any(|plot| plot.has_echo);
    for code in codes {
        let members: Vec<&Plot> = cell.iter().filter(|plot| plot.code() == code).collect();
        let mean = |value: &dyn Fn(&Plot) -> f64| members.iter().map(|&plot| value(plot)).sum::<f64>() / members.len() as f64;
        let first = members[0];
        let slant_range_m = mean(&|plot| plot.slant_range_m);
        let (east, north) = (mean(&|plot| plot.outwards[0]), mean(&|plot| plot.outwards[1]));
        let outwards = [east / east.hypot(north), north / east.hypot(north)];
        // the farther apart they are, the less the middle says of each
        let aside_m = |plot: &Plot| slant_range_m * (plot.outwards[0] * outwards[1] - plot.outwards[1] * outwards[0]);
        // a transponder says its own height; the echoes of a cell come back as one
        let height = first.height.map(|height| {
            let measured_ft = mean(&|plot| plot.height.map_or(height.altitude_ft, |height| height.altitude_ft));
            Height { altitude_ft: if height.is_mode_c { height.altitude_ft } else { measured_ft }, ..height }
        });
        let has_said = |reply: Reply| members.iter().any(|plot| plot.reply == reply);
        let is_friend = members.iter().any(|plot| plot.is_friend());
        let reply = if code.is_some() || is_friend {
            Reply::Valid { code, is_friend }
        } else {
            [Reply::Doubtful, Reply::Silence].into_iter().find(|&reply| has_said(reply)).unwrap_or(Reply::NotExpected)
        };
        merged.push(Plot {
            time_s: cell[0].time_s,
            slant_range_m,
            outwards,
            error_along_m: first.error_along_m.hypot(mean(&|plot| (plot.slant_range_m - slant_range_m).powi(2)).sqrt()),
            error_across_m: first.error_across_m.hypot(mean(&|plot| aside_m(plot).powi(2)).sqrt()),
            height,
            // two speeds in one echo say nothing of either
            away: first.away.filter(|_| members.len() == 1),
            reply,
            has_echo,
            ..first.clone()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::radar_model;

    const ANTENNA: Antenna = Antenna { position: [0.0, 0.0], altitude_m: 25.0, facing_deg: 0.0 };

    fn plot(bearing_deg: f64, slant_range_m: f64, code: Option<u16>) -> Plot {
        let (east, north) = bearing_deg.to_radians().sin_cos();
        let reply = if code.is_some() { Reply::Valid { code, is_friend: false } } else { Reply::Silence };
        Plot {
            time_s: bearing_deg,
            radar: 0,
            antenna: ANTENNA,
            slant_range_m,
            outwards: [east, north],
            error_along_m: 10.0,
            error_across_m: 10.0,
            height: None,
            away: None,
            reply,
            has_echo: true,
            chance: 1.0,
            false_per_m2: 0.0,
        }
    }

    fn seen(plots: Vec<Plot>) -> Vec<(f64, Option<u16>)> {
        let mut merged = Vec::new();
        merge_cells(plots, radar_model("Approach").unwrap(), &mut merged);
        merged.iter().map(|plot| (plot.slant_range_m, plot.code())).collect()
    }

    #[test]
    fn echoes_of_one_cell_are_one_and_codes_stay_apart() {
        // an approach radar parts 232 m and 2.45 degrees
        assert_eq!(seen(vec![plot(90.0, 40_000.0, None), plot(91.0, 40_200.0, None)]), [(40_100.0, None)]);
        assert_eq!(seen(vec![plot(90.0, 40_000.0, None), plot(91.0, 40_300.0, None)]).len(), 2);
        assert_eq!(seen(vec![plot(90.0, 40_000.0, None), plot(92.6, 40_000.0, None)]).len(), 2);
        let two_codes = seen(vec![plot(90.0, 40_000.0, Some(4212)), plot(91.0, 40_100.0, Some(4201)), plot(91.2, 40_050.0, None)]);
        assert_eq!(two_codes, [(40_100.0, Some(4201)), (40_000.0, Some(4212))]);
    }

    #[test]
    fn a_place_depends_on_the_height_that_is_supposed() {
        // 13 km away and 6 km up: 14.3 km along the ray
        let above_m = 6000.0 - 25.0 - drop_m(13_000.0);
        let measured = plot(90.0, 13_000f64.hypot(above_m), None);
        let (place, farther) = measured.place_at(6000.0);
        assert!((place[0] - 13_000.0).abs() < 1.0 && place[1].abs() < 1e-6, "{place:?}");
        assert!((farther - 6000.0 / 13_000.0).abs() < 0.01);
        assert!(measured.place_at(0.0).0[0] > 14_300.0);
        // no height is absurd enough to lose it
        assert!(measured.place_at(50_000.0).0[0] > 1000.0);
        // nor a range short enough
        for slant_range_m in [0.0, -36.0] {
            let (place, farther) = plot(90.0, slant_range_m, None).place_at(6000.0);
            assert!((0.0..1.0).contains(&place[0]) && farther.is_finite(), "{place:?} {farther}");
        }
    }
}
