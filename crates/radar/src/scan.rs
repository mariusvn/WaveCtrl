//! How a radar looks round: where its beam is at each moment, and what it passes over.

pub use wave::radar::Scan;

/// Beams advance by this much at a time. `picture::HISTORY_STEP_S` is a whole number of ticks.
pub(crate) const TICK_S: f64 = 0.4;

/// Fixed arrays are beams that follow one another: when one leaves a sector, the next comes in on the other side. An aircraft is then
/// met once a turn, whatever the radar.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Beams {
    /// From one beam to the next.
    pub spacing_deg: f64,
    pub turn_s: f64,
    phase_deg: f64,
    /// Nothing is looked at farther than this from the heading of the carrier.
    half_sector_deg: Option<f64>,
}

impl Beams {
    pub fn new(scan: Scan, turn_s: f64, phase_deg: f64) -> Beams {
        let (spacing_deg, half_sector_deg) = match scan {
            Scan::Turning => (360.0, None),
            Scan::AllAround => (90.0, None),
            Scan::Sector { width_deg } => (width_deg, Some(width_deg / 2.0)),
        };
        Beams { spacing_deg, turn_s, phase_deg, half_sector_deg }
    }

    pub fn is_single(&self) -> bool {
        self.spacing_deg == 360.0
    }

    /// Parts of a tick in which no beam goes as far as a quarter of the way to the next one.
    pub fn steps_in_a_tick(&self) -> u32 {
        1 + (4.0 * TICK_S / self.turn_s) as u32
    }

    /// Of one of the beams, from the heading of the carrier if it looks at a sector and from north otherwise.
    pub fn beam_deg(&self, time_s: f64) -> f64 {
        self.phase_deg + self.spacing_deg * (time_s / self.turn_s).fract()
    }

    /// Where the first beam goes between two moments, less than one turn apart: from a second to another, and the bearing at the first of them,
    /// as `beam_deg` counts it. The beam of a sector comes back to its left edge on the way: those are then two.
    pub fn strokes(&self, from_s: f64, to_s: f64) -> impl Iterator<Item = (f64, f64, f64)> {
        let from_deg = self.beam_deg(from_s);
        let (whole, rest) = match self.half_sector_deg {
            None => ((from_s, to_s, from_deg), None),
            Some(half_deg) => {
                let from_deg = (from_deg + half_deg).rem_euclid(self.spacing_deg) - half_deg;
                let edge_s = from_s + self.crossing_s(half_deg - from_deg);
                ((from_s, to_s.min(edge_s), from_deg), (edge_s < to_s).then_some((edge_s, to_s, -half_deg)))
            }
        };
        std::iter::once(whole).chain(rest)
    }

    /// Turns since second 0.
    pub fn turn(&self, time_s: f64) -> u64 {
        (time_s / self.turn_s) as u64
    }

    /// Turns counted from the moment when the beam passes north, as a picture of the whole circle wants them; for beams that go together, from
    /// second 0.
    pub fn turn_from_north(&self, time_s: f64) -> i64 {
        (time_s / self.turn_s + self.before_north()).floor() as i64
    }

    /// When such a turn begins.
    pub fn north_s(&self, turn_from_north: i64) -> f64 {
        (turn_from_north as f64 - self.before_north()) * self.turn_s
    }

    /// The turn since second 0 in which a bearing is passed during such a turn. Negative before the start.
    pub fn turn_at_bearing(&self, turn_from_north: i64, bearing_deg: f64) -> i64 {
        // the beam starts a turn at its phase, and passes north later
        turn_from_north - i64::from(bearing_deg.rem_euclid(360.0) < 360.0 * self.before_north())
    }

    /// Part of a turn already done at second 0.
    fn before_north(&self) -> f64 {
        if self.is_single() { (self.phase_deg / 360.0).rem_euclid(1.0) } else { 0.0 }
    }

    /// How many beams go round at once.
    pub fn count(&self) -> u32 {
        if self.half_sector_deg.is_some() { 1 } else { (360.0 / self.spacing_deg) as u32 }
    }

    /// Degrees from the nearest beam to a bearing: positive while the beam has not reached it.
    pub fn ahead_deg(&self, bearing_deg: f64, beam_deg: f64) -> f64 {
        (bearing_deg - beam_deg + self.spacing_deg / 2.0).rem_euclid(self.spacing_deg) - self.spacing_deg / 2.0
    }

    /// Whether the radar looks there at all.
    pub fn covers(&self, bearing_deg: f64, facing_deg: f64) -> bool {
        self.half_sector_deg.is_none_or(|half_deg| ((bearing_deg - facing_deg + 180.0).rem_euclid(360.0) - 180.0).abs() <= half_deg)
    }

    /// From what beams are counted.
    pub fn origin_deg(&self, facing_deg: f64) -> f64 {
        if self.half_sector_deg.is_some() { facing_deg } else { 0.0 }
    }

    /// The time that a beam takes to go over that angle.
    pub fn crossing_s(&self, angle_deg: f64) -> f64 {
        angle_deg / self.spacing_deg * self.turn_s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Times at which something that stands at `bearing_deg` is met.
    fn meetings_s(beams: &Beams, bearing_deg: f64, duration_s: f64) -> Vec<f64> {
        let step_s = TICK_S / beams.steps_in_a_tick() as f64;
        let ahead_deg = |step: u32| beams.ahead_deg(bearing_deg, beams.beam_deg(step as f64 * step_s));
        let is_met = |step: &u32| (0.0..beams.spacing_deg / 4.0).contains(&ahead_deg(*step)) && ahead_deg(step + 1) < 0.0;
        (0..(duration_s / step_s) as u32).filter(is_met).map(|step| step as f64 * step_s).collect()
    }

    #[test]
    fn each_place_is_met_once_a_turn_by_every_kind_of_radar() {
        for (scan, turn_s) in [(Scan::Turning, 4.8), (Scan::Turning, 1.0), (Scan::Turning, 0.3), (Scan::AllAround, 4.0), (Scan::AllAround, 1.0), (Scan::Sector { width_deg: 120.0 }, 2.0)] {
            let beams = Beams::new(scan, turn_s, 137.5);
            for bearing_deg in [-59.0, 0.0, 12.3, 44.9, 58.0] {
                let meetings_s = meetings_s(&beams, bearing_deg, 60.0);
                let expected = 60.0 / turn_s;
                assert!((meetings_s.len() as f64 - expected).abs() <= 1.0, "{scan:?} in {turn_s} s, at {bearing_deg}: {} times", meetings_s.len());
                assert!(meetings_s.windows(2).all(|pair| (pair[1] - pair[0] - turn_s).abs() < TICK_S), "{scan:?}: {meetings_s:?}");
            }
        }
    }

    #[test]
    fn a_beam_goes_everywhere_once_a_turn_and_nowhere_else() {
        for (scan, half_deg) in [(Scan::Turning, 180.0), (Scan::AllAround, 45.0), (Scan::Sector { width_deg: 90.0 }, 45.0)] {
            let beams = Beams::new(scan, 4.0, 137.5);
            let strokes: Vec<_> = (0..10).flat_map(|tick| beams.strokes(f64::from(tick) * TICK_S, f64::from(tick + 1) * TICK_S)).collect();
            let gone_deg = |(from_s, to_s, _): &(f64, f64, f64)| (to_s - from_s) / 4.0 * beams.spacing_deg;
            assert!((strokes.iter().map(gone_deg).sum::<f64>() - 2.0 * half_deg).abs() < 1e-9, "{scan:?}");
            if beams.half_sector_deg.is_some() {
                assert!(strokes.iter().all(|stroke| stroke.2 >= -half_deg && stroke.2 + gone_deg(stroke) <= half_deg + 1e-9), "{strokes:?}");
            }
            // where an aircraft is met is where the beam is
            for (from_s, _, from_deg) in strokes {
                assert!(beams.ahead_deg(from_deg, beams.beam_deg(from_s)).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn turns_from_north_and_turns_from_the_start_tell_the_same_moments() {
        for (scan, phase_deg) in [(Scan::Turning, 137.5), (Scan::Turning, 0.0), (Scan::Turning, 825.0), (Scan::AllAround, 137.5)] {
            let beams = Beams::new(scan, 4.8, phase_deg);
            for time_s in [0.0, 1.7, 3.3, 40.1, 1234.5] {
                let turn = beams.turn_from_north(time_s);
                assert!(beams.north_s(turn) <= time_s + 1e-9 && beams.north_s(turn + 1) > time_s, "{scan:?} {phase_deg}: {time_s}");
                assert_eq!(beams.turn_at_bearing(turn, beams.beam_deg(time_s)), beams.turn(time_s) as i64, "{scan:?} {phase_deg}: {time_s}");
            }
        }
    }

    #[test]
    fn a_sector_follows_its_carrier() {
        let beams = Beams::new(Scan::Sector { width_deg: 120.0 }, 2.0, 0.0);
        assert!(beams.covers(350.0, 20.0) && beams.covers(80.0, 20.0) && !beams.covers(81.0, 20.0) && !beams.covers(200.0, 20.0));
        assert!(Beams::new(Scan::AllAround, 2.0, 0.0).covers(200.0, 20.0));
    }
}
