//! What a radar is, as its maker would write it, and the echoes that a controller knows the size of.

use super::{Sheet, UsualEcho};
use picture::RadarStatus;
use picture::geometry::METRES_PER_NM;

/// Several radars may have one name, from one carrier to another: what else is known of it tells them apart.
pub(super) fn radar_of(status: &RadarStatus) -> Option<&'static wave::Radar> {
    let known = |radar: &&wave::Radar| radar.shown_as == status.kind;
    let gap = |radar: &wave::Radar| {
        let range_m = radar.instrumented_range_nm * METRES_PER_NM;
        (radar.turn_s - status.turn_s).abs() + (range_m - status.echo_range_m).abs() / 1000.0 + (radar.highest_elevation_deg - status.blind_cone_deg).abs()
    };
    wave::Radar::all().iter().filter(known).min_by(|a, b| gap(a).total_cmp(&gap(b)))
}

pub fn sheet(status: &RadarStatus) -> Sheet {
    let Some(radar) = radar_of(status) else { return Sheet::default() };
    let elevations_deg = (-40..=360).map(|quarter| f64::from(quarter) / 4.0);
    Sheet {
        frequency_mhz: radar.frequency_mhz,
        wavelength_m: radar.wavelength_m(),
        average_power_w: radar.average_power_w,
        cell_m: radar.cell_m,
        rates_hz: radar.intervals.iter().map(|interval| interval.rate_hz).collect(),
        beam_width_deg: radar.beam_width_deg,
        beam_height_deg: radar.beam_height_deg,
        turn_s: radar.turn_s,
        reference: (radar.reference.echo_m2, radar.reference.range_nm * METRES_PER_NM, radar.reference.chance),
        pattern: elevations_deg.map(|elevation_deg| (elevation_deg as f32, radar.pattern_db(elevation_deg) as f32)).collect(),
    }
}

/// Orders of magnitude for a loaded aircraft: assumed.
pub fn echo_m2(echo: UsualEcho) -> f64 {
    match echo {
        UsualEcho::FighterAhead => 4.0,
        UsualEcho::FighterAside => 15.0,
        UsualEcho::Transport => 40.0,
        UsualEcho::Helicopter => 5.0,
        UsualEcho::Drone => 0.5,
    }
}
