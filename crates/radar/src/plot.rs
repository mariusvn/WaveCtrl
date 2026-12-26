//! What one passage of a beam brings back: only what that radar measures, with its error, and nothing that says who it is.

use crate::detection::{Answer, Look};
use crate::model::RadarModel;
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

/// Uncertainty of a position: variances along east and north, and their covariance, in square metres.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spread {
    pub east: f64,
    pub both: f64,
    pub north: f64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Plot {
    pub time_s: f64,
    /// Index of the radar on its side.
    pub radar: usize,
    pub position: Flat,
    pub spread: Spread,
    /// From the radar, as measured.
    pub range_m: f64,
    /// Direction from the radar, of length 1.
    pub outwards: Flat,
    pub height: Option<Height>,
    /// Given: the transponder answered.
    pub code: Option<u16>,
    /// Given: a valid answer in mode 4, which comes with or without a code.
    pub is_friend: bool,
    pub has_echo: bool,
}

/// Errors, in standard deviations, by which a plot at the edge of a transponder's range may be inside in truth.
const EDGE_ERRORS: f64 = 3.0;

impl Plot {
    /// The aircraft showed no transponder where this radar would have heard one: it has none, or keeps silent.
    pub fn would_have_answered(&self, model: &RadarModel) -> bool {
        self.code.is_none() && self.is_well_in_transponder_range(model)
    }

    /// This radar asked in mode 4 and got no valid answer.
    pub fn has_failed_mode_4(&self, model: &RadarModel) -> bool {
        !self.is_friend && model.has_mode_4 && self.is_well_in_transponder_range(model)
    }

    fn is_well_in_transponder_range(&self, model: &RadarModel) -> bool {
        model.transponder_range_m().is_some_and(|range_m| self.range_m + EDGE_ERRORS * model.error_range_m < range_m)
    }
}

/// Mode C counts by hundreds of feet.
const MODE_C_STEP_FT: f64 = 100.0;
/// Error of a height rounded to a hundred feet, with a little more for its smoothing.
const MODE_C_ERROR_FT: f64 = 40.0;

struct Chance(u64);

impl Chance {
    fn new(seed: u64, words: [u64; 4]) -> Chance {
        Chance(words.into_iter().fold(seed, |state, word| mix(state ^ word)))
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
fn mix(word: u64) -> u64 {
    let word = word.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let word = (word ^ (word >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let word = (word ^ (word >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    word ^ (word >> 31)
}

/// What the radar heard, besides where.
pub(crate) struct Heard {
    pub has_echo: bool,
    pub code: Option<u16>,
    pub is_friend: bool,
}

impl Heard {
    pub fn of(look: &Look, answer: &Answer) -> Heard {
        let code = look.squawk().filter(|_| answer.has_answered);
        Heard { has_echo: answer.echo.is_ok(), code, is_friend: answer.has_answered && look.is_friend_in_mode_4() }
    }
}

/// Chance that is the same at each run: drawn from what the radar measures, never from an identifier of the simulator.
const SEED: u64 = 0x5761_7665_4374_726c;

/// Distances are counted over the ground. A 2D radar measures them along the slant, and draws an echo of unknown height too far: 0.7 NM
/// for one at 20,000 ft and 7 NM. It is left out: two such radars would then disagree about one aircraft, and show two.
pub(crate) fn measure(look: &Look, heard: Heard) -> Plot {
    let Look { time_s, radar, model, antenna, state, .. } = *look;
    let distance_m = distance_m(antenna.position, state.position).max(1.0);
    let [out_east, out_north] = [0, 1].map(|axis| (state.position[axis] - antenna.position[axis]) / distance_m);
    let mut chance = Chance::new(SEED, [radar as u64, time_s.to_bits(), state.position[0].to_bits(), state.position[1].to_bits()]);

    let across_error_m = model.error_bearing_deg.to_radians() * distance_m;
    let along_m = chance.error() * model.error_range_m;
    let across_m = chance.error() * across_error_m;
    let position = [state.position[0] + out_east * along_m + out_north * across_m, state.position[1] + out_north * along_m - out_east * across_m];
    let (along_variance, across_variance) = (model.error_range_m * model.error_range_m, across_error_m * across_error_m);
    let spread = Spread {
        east: out_east * out_east * along_variance + out_north * out_north * across_variance,
        both: out_east * out_north * (along_variance - across_variance),
        north: out_north * out_north * along_variance + out_east * out_east * across_variance,
    };

    let altitude_ft = state.altitude_m / METRES_PER_FOOT;
    let height = if heard.code.is_some() {
        Some(Height { altitude_ft: (altitude_ft / MODE_C_STEP_FT).round() * MODE_C_STEP_FT, error_ft: MODE_C_ERROR_FT, is_mode_c: true })
    } else if model.measures_altitude {
        Some(Height { altitude_ft: altitude_ft + chance.error() * model.error_altitude_ft, error_ft: model.error_altitude_ft, is_mode_c: false })
    } else {
        None
    };
    Plot {
        time_s,
        radar,
        position,
        spread,
        range_m: distance_m + along_m,
        outwards: [out_east, out_north],
        height,
        code: heard.code,
        is_friend: heard.is_friend,
        has_echo: heard.has_echo,
    }
}

/// The same order whatever that of the recording, which is that of the simulator's identifiers.
pub(crate) fn plot_order(a: &Plot, b: &Plot) -> Ordering {
    let by_position = || a.position[0].total_cmp(&b.position[0]).then(a.position[1].total_cmp(&b.position[1]));
    a.time_s.total_cmp(&b.time_s).then(a.radar.cmp(&b.radar)).then_with(by_position).then_with(|| a.code.cmp(&b.code))
}

/// Echoes of one radar that fall in one of its resolution cells come out as one, and the others as they are.
pub(crate) fn merge_cells(mut plots: Vec<Plot>, model: &RadarModel, merged: &mut Vec<Plot>) {
    plots.sort_by(plot_order);
    let cell_s = model.resolution_deg / 360.0 * model.turn_s;
    while !plots.is_empty() {
        let (first_time_s, first_range_m) = (plots[0].time_s, plots[0].range_m);
        let is_in_cell = |plot: &Plot| plot.time_s - first_time_s <= cell_s && (plot.range_m - first_range_m).abs() <= model.resolution_m;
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
fn merge(cell: &[Plot], complete: &mut Vec<Plot>) {
    let mut codes: Vec<Option<u16>> = cell.iter().map(|plot| plot.code).filter(Option::is_some).collect();
    codes.sort_unstable();
    codes.dedup();
    if codes.is_empty() {
        codes.push(None);
    }
    let has_echo = cell.iter().any(|plot| plot.has_echo);
    for code in codes {
        let members: Vec<&Plot> = cell.iter().filter(|plot| plot.code == code).collect();
        let mean = |value: &dyn Fn(&Plot) -> f64| members.iter().map(|&plot| value(plot)).sum::<f64>() / members.len() as f64;
        let position = [mean(&|plot| plot.position[0]), mean(&|plot| plot.position[1])];
        // the farther apart they are, the less the middle says of each
        let apart = |one: usize, other: usize| mean(&|plot| (plot.position[one] - position[one]) * (plot.position[other] - position[other]));
        let first = members[0];
        let spread = Spread {
            east: first.spread.east + apart(0, 0),
            both: first.spread.both + apart(0, 1),
            north: first.spread.north + apart(1, 1),
        };
        // a transponder says its own height; the echoes of a cell come back as one
        let height = first.height.map(|height| {
            let measured_ft = mean(&|plot| plot.height.map_or(height.altitude_ft, |height| height.altitude_ft));
            Height { altitude_ft: if height.is_mode_c { height.altitude_ft } else { measured_ft }, ..height }
        });
        complete.push(Plot {
            time_s: cell[0].time_s,
            position,
            spread,
            height,
            has_echo,
            is_friend: members.iter().any(|plot| plot.is_friend),
            ..first.clone()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::radar_model;

    fn plot(time_s: f64, range_m: f64, code: Option<u16>) -> Plot {
        let spread = Spread { east: 100.0, both: 0.0, north: 100.0 };
        let position = [range_m, 0.0];
        Plot { time_s, radar: 0, position, spread, range_m, outwards: [1.0, 0.0], height: None, code, is_friend: false, has_echo: true }
    }

    fn seen(plots: Vec<Plot>) -> Vec<(f64, Option<u16>)> {
        let mut merged = Vec::new();
        merge_cells(plots, radar_model("Approach").unwrap(), &mut merged);
        merged.iter().map(|plot| (plot.position[0], plot.code)).collect()
    }

    #[test]
    fn echoes_of_one_cell_are_one_and_codes_stay_apart() {
        // an approach radar parts 230 m and 1.5 degrees, which its beam crosses in 0.02 s
        assert_eq!(seen(vec![plot(1.0, 40_000.0, None), plot(1.01, 40_200.0, None)]), [(40_100.0, None)]);
        assert_eq!(seen(vec![plot(1.0, 40_000.0, None), plot(1.01, 40_300.0, None)]).len(), 2);
        assert_eq!(seen(vec![plot(1.0, 40_000.0, None), plot(1.05, 40_000.0, None)]).len(), 2);
        let two_codes = seen(vec![plot(1.0, 40_000.0, Some(4212)), plot(1.01, 40_100.0, Some(4201)), plot(1.015, 40_050.0, None)]);
        assert_eq!(two_codes, [(40_100.0, Some(4201)), (40_000.0, Some(4212))]);
    }
}
