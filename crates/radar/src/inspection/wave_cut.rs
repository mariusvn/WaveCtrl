//! The wave along one bearing, from its own equation over the relief.

use super::sheet::radar_of;
use super::{Cut, Frame};
use crate::engine::{grid, machine};
use picture::RadarStatus;
use wave::path::equation::{Equation, Scene};
use world::Terrain;

/// Strength of the wave, in decibels against the middle of the beam in empty space. None when `is_wanted` came to say no meanwhile.
pub fn wave_cut(terrain: &Terrain, status: &RadarStatus, bearing_deg: f64, frame: Frame, is_wanted: impl Fn() -> bool) -> Option<Cut> {
    /// Some milliseconds.
    const STEPS_AT_ONCE: usize = 20;
    let Frame { range_m, ceiling_m, columns, rows } = frame;
    let radar = radar_of(status)?;
    let mast_m = (status.antenna_altitude_m - terrain.height_m(status.position)).max(1.0);
    let scene = Scene::for_picture(machine(radar).wave, mast_m, range_m, ceiling_m);
    let mut equation = Equation::new(scene, columns, rows, |elevation_deg| radar.pattern_db(elevation_deg));
    equation.start(&grid(terrain), status.position, bearing_deg);
    while !equation.advance(STEPS_AT_ONCE) {
        if !is_wanted() {
            return None;
        }
    }
    let picture = equation.picture();
    Some(Cut { columns, rows, range_m, ceiling_m, values: picture.strength_db, ground_m: picture.ground_m })
}
