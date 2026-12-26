use super::*;
use crate::{from_db, to_db};

const METRES_PER_NM: f64 = 1852.0;
const FALSE_ALARM: f64 = 1e-6;
/// More pulses in a look would cost more than the budget of a look allows.
const MOST_PULSES: f64 = 128.0;

fn name(radar: &Radar) -> String {
    format!("{} ({})", radar.shown_as, radar.kinds[0])
}

/// Signal to noise that gives this chance to see an echo that fluctuates from turn to turn, all pulses summed in phase.
fn needed_db(chance: f64) -> f64 {
    to_db(FALSE_ALARM.ln() / chance.ln() - 1.0)
}

/// What is left of the signal at the reference once the noise and the need are paid: lines, filters, shape of the beam, air.
fn losses_db(radar: &Radar) -> f64 {
    const NOISE_W_PER_HZ: f64 = 1.380_649e-23 * 290.0;
    let range_m = radar.reference.range_nm * METRES_PER_NM;
    let energy_j = radar.average_power_w * radar.dwell_s();
    let spread = (4.0 * std::f64::consts::PI).powi(3) * range_m.powi(4);
    let signal = energy_j * from_db(2.0 * radar.gain_db) * radar.wavelength_m().powi(2) * radar.reference.echo_m2 / spread;
    to_db(signal / NOISE_W_PER_HZ) - radar.noise_db - needed_db(radar.reference.chance)
}

fn cycle_s(radar: &Radar) -> f64 {
    radar.intervals.iter().map(|interval| f64::from(interval.pulses) / interval.rate_hz).sum()
}

fn pulses_in_look(radar: &Radar) -> f64 {
    f64::from(radar.intervals.iter().map(|interval| interval.pulses).sum::<u32>()) * radar.dwell_s() / cycle_s(radar)
}

#[test]
fn a_ship_has_several_radars_and_an_unknown_type_none() {
    assert_eq!(radars_of("Approach").count(), 1);
    assert_eq!(radars_of("Stennis").map(|radar| radar.shown_as.as_str()).collect::<Vec<_>>(), ["SPS-48", "SPS-49", "SPN-43"]);
    assert_eq!(radars_of("F-16C_50").count(), 0);
}

#[test]
fn only_one_radar_of_a_type_asks_the_transponders_except_on_the_ticonderoga() {
    for kind in Radar::all().iter().flat_map(|radar| &radar.kinds).filter(|kind| *kind != "TICONDEROG") {
        assert!(radars_of(kind).filter(|radar| radar.transponder.is_some()).count() <= 1, "{kind}");
    }
}

#[test]
fn the_intervals_fit_in_the_look() {
    for radar in Radar::all() {
        let name = name(radar);
        assert!(cycle_s(radar) <= radar.dwell_s(), "{name}: {:.2} ms in {:.2}", 1e3 * cycle_s(radar), 1e3 * radar.dwell_s());
        assert!(radar.intervals.windows(2).all(|pair| pair[0].rate_hz != pair[1].rate_hz) && radar.intervals.len() >= 2, "{name}");
        let needed = if let Chain::Canceller { delays } = radar.chain { delays + 1 } else { 4 };
        assert!(radar.intervals.iter().all(|interval| interval.pulses >= needed), "{name}");
        assert!(pulses_in_look(radar) <= MOST_PULSES, "{name}: {:.0}", pulses_in_look(radar));
    }
}

/// The table says "ambiguous" beside the rates of each of these.
#[test]
fn the_rates_that_are_too_high_for_the_range_are_known() {
    let farthest_nm = |rate_hz: f64| LIGHT_MPS / 2.0 / rate_hz / METRES_PER_NM;
    let ambiguous = |radar: &&Radar| radar.intervals.iter().any(|interval| farthest_nm(interval.rate_hz) < radar.instrumented_range_nm);
    let flagged = TABLE.lines().filter(|line| line.contains("intervals:") && line.ends_with("ambiguous")).count();
    assert_eq!(Radar::all().iter().filter(ambiguous).count(), flagged);
}

#[test]
fn the_beam_agrees_with_the_gain() {
    for radar in Radar::all() {
        let expected_db = to_db(26_000.0 / (radar.beam_width_deg * radar.beam_height_deg));
        // what a fan spends above its beam is lost to its axis
        let least_db = expected_db - if radar.elevation == Elevation::Fan { 4.5 } else { 3.0 };
        let fits = (least_db..expected_db + 3.0).contains(&radar.gain_db);
        assert!(fits, "{}: {} dB, its beam says {expected_db:.1}", name(radar), radar.gain_db);
    }
}

#[test]
fn the_reference_holds_with_losses_that_make_sense() {
    // at the top, the SPS-48E, whose nine beams share the power, and the 55G6, published with more power than its range asks for
    for radar in Radar::all() {
        let losses_db = losses_db(radar);
        assert!((6.0..=26.0).contains(&losses_db), "{}: {losses_db:.1} dB", name(radar));
    }
}

#[test]
fn the_other_values_are_sound() {
    for radar in Radar::all() {
        let name = name(radar);
        assert!(radar.reference.range_nm <= radar.instrumented_range_nm && (0.1..1.0).contains(&radar.reference.chance), "{name}");
        assert!(radar.lowest_elevation_deg < radar.tilt_deg && radar.tilt_deg < radar.highest_elevation_deg, "{name}");
        assert_eq!(radar.measures_altitude, radar.error_altitude_ft > 0.0, "{name}");
        assert!(radar.error_bearing_deg < radar.beam_width_deg / 2.0, "{name}");
        assert_eq!(radar.is_airborne, radar.mast_m == 0.0, "{name}");
        assert!(radar.turn_s >= 1.0 && radar.cell_m > 0.0 && radar.beams_in_turn > 0, "{name}");
    }
}

/// It flies over what it looks for: what it is said to cover must not be left to its side lobes.
#[test]
fn a_radar_in_flight_looks_down_as_far_as_it_says() {
    for radar in Radar::all().iter().filter(|radar| radar.is_airborne) {
        let all_db = (0..=10).map(|step| radar.pattern_db(radar.lowest_elevation_deg * f64::from(step) / 10.0));
        assert!(all_db.clone().all(|strength_db| strength_db > -6.1), "{}: {:.0?}", name(radar), all_db.collect::<Vec<_>>());
    }
}

#[test]
#[ignore = "prints the table of the budgets"]
fn budgets() {
    for radar in Radar::all() {
        let blind_kt = |interval: &Interval| (radar.wavelength_m() * interval.rate_hz / 2.0 * 1.943_84).round();
        let blind_kt: Vec<_> = radar.intervals.iter().map(blind_kt).collect();
        println!(
            "{:34} look {:6.2} ms, intervals {:6.2} ms, {:4.0} pulses, losses {:5.1} dB, blind {blind_kt:?} kt",
            name(radar), 1e3 * radar.dwell_s(), 1e3 * cycle_s(radar), pulses_in_look(radar), losses_db(radar)
        );
    }
}

fn approach(elevation: Elevation) -> Radar {
    Radar { elevation, ..radars_of("Approach").next().unwrap().clone() }
}

#[test]
fn the_pattern_is_full_at_its_peak_half_at_its_edges_and_without_a_step() {
    for elevation in [Elevation::Fan, Elevation::Stacked] {
        let radar = approach(elevation);
        let steps = (-9000..9000).map(|step| f64::from(step) * 0.01);
        assert!((radar.pattern_db(2.0)).abs() < 1e-12 && steps.clone().all(|elevation_deg| radar.pattern_db(elevation_deg) <= 0.0));
        assert!((radar.pattern_db(2.0 - 2.4) + 3.0).abs() < 1e-9);
        for elevation_deg in steps {
            let step_db = radar.pattern_db(elevation_deg + 0.01) - radar.pattern_db(elevation_deg);
            assert!(step_db.abs() < 0.2, "{elevation:?} jumps by {step_db} dB at {elevation_deg} degrees");
        }
        assert_eq!(radar.pattern_db(-89.0), SIDE_LOBES_DB);
    }
    assert_eq!(approach(Elevation::Stacked).pattern_db(29.9), 0.0);
    assert!((approach(Elevation::Fan).pattern_db(4.4) + 3.0).abs() < 1e-9);
}

#[test]
fn under_a_fan_an_aircraft_at_a_constant_height_keeps_its_echo() {
    let radar = approach(Elevation::Fan);
    // twice the pattern, and the fourth power of the distance
    let echo_db = |elevation_deg: f64| 2.0 * radar.pattern_db(elevation_deg) + 40.0 * elevation_deg.to_radians().sin().log10();
    let at_edge_db = echo_db(4.4);
    assert!([5.0, 10.0, 20.0, 30.0].iter().all(|&elevation_deg| (echo_db(elevation_deg) - at_edge_db).abs() < 1e-9));
    assert!(echo_db(50.0) < at_edge_db - 20.0);
}

#[test]
fn every_radar_of_the_table_has_a_pattern_without_a_step() {
    for radar in Radar::all() {
        assert_eq!(radar.pattern_db(radar.tilt_deg), 0.0, "{}", name(radar));
        for step in -900..900 {
            let (here_db, next_db) = (radar.pattern_db(f64::from(step) * 0.1), radar.pattern_db(f64::from(step + 1) * 0.1));
            assert!(here_db <= 0.0 && (next_db - here_db).abs() < 5.0, "{} at {step} tenths of a degree: {here_db} then {next_db}", name(radar));
        }
    }
}
