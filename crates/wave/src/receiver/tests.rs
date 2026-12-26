//! What can only be seen from inside: crossings, residues, bits.

use super::*;
use crate::chance::{key, uniform};
use crate::radar::{Chain, Interval, radars_of};
use crate::to_db;

fn approach() -> Radar {
    radars_of("Approach").next().unwrap().clone()
}

/// One rate only, and the ground taken away as well as a turning beam lets it be.
fn canceller(delays: u32, pulses_per_beam: f64) -> Radar {
    let metric = radars_of("1L13 EWR").next().unwrap();
    let rate_hz = pulses_per_beam / metric.dwell_s();
    Radar {
        chain: Chain::Canceller { delays },
        intervals: vec![Interval { pulses: 8, rate_hz }],
        best_improvement_db: 150.0,
        ..metric.clone()
    }
}

fn empty_patch(receiver: &Receiver, index: u64) -> Patch {
    receiver.patch(index as i64, &[(300.0 * receiver.cell_m, 360.0 * uniform(index))])
}

/// Share of the cells whose score is over 1, before the decision between rows, where there is one.
fn crossings(receiver: &Receiver, ground: Option<Ground>, looks: u64) -> f64 {
    let (mut workspace, mut over, mut all) = (Workspace::default(), 0, 0);
    for index in 0..looks {
        receiver.play(3, &empty_patch(receiver, index), &[], ground, Wanted::default(), &mut workspace);
        let map = &workspace.map;
        for row in (0..map.rows).filter(|row| map.score[map.at(*row, 5)] > 0.0) {
            over += (0..map.cells).filter(|cell| map.score[map.at(row, *cell)] > 1.0).count();
            all += map.cells;
        }
    }
    over as f64 / all as f64
}

#[test]
fn noise_and_ground_cross_as_often_as_wanted() {
    let over_land = |_: f64, _: i64, land: &mut [f32], _: &mut [f32]| land.fill(1e4);
    for (radar, times, wanted) in [(approach(), 10.0, 1e-2), (canceller(2, 25.0), 1000.0, 1e-3), (canceller(1, 25.0), 1000.0, 1e-3)] {
        let receiver = Receiver::with_false_alarms(&radar, times);
        let in_noise = crossings(&receiver, None, 6000);
        assert!(in_noise > 0.8 * wanted && in_noise < 1.6 * wanted, "{:?} {in_noise} for {wanted}", radar.chain);
        // what the transmitter spoils is spoilt in every cell at once, so that the references rise too
        let on_land = crossings(&receiver, Some(&over_land), 6000);
        assert!(on_land < 1.6 * wanted, "{:?} {on_land} for {wanted}", radar.chain);
    }
}

#[test]
fn uneven_ground_makes_few_more_crossings() {
    // one cell out of ten a thousand times stronger, as summits are
    let summits = |bearing_deg: f64, first: i64, land: &mut [f32], _: &mut [f32]| {
        for (index, level) in land.iter_mut().enumerate() {
            let is_summit = uniform(key(&[(bearing_deg / 4.0) as u64, (first + index as i64) as u64])) < 0.1;
            *level = if is_summit { 1e5 } else { 1e2 };
        }
    };
    let receiver = Receiver::with_false_alarms(&approach(), 10.0);
    let found = crossings(&receiver, Some(&summits), 4000);
    assert!(found < 4e-2, "{found}");
}

/// A turning beam limits a canceller to n²/1.388 for one delay and n⁴/3.853 for two, with n pulses in the half-power beam (Skolnik).
#[test]
fn a_turning_beam_limits_what_a_canceller_takes_away() {
    let on_land = |_: f64, _: i64, land: &mut [f32], _: &mut [f32]| land.fill(1e8);
    for (delays, wanted_db) in [(1, 26.5), (2, 50.1)] {
        let radar = canceller(delays, 25.0);
        let receiver = Receiver::new(&radar);
        let (mut workspace, mut left, mut count) = (Workspace::default(), 0.0, 0);
        for index in 0..400 {
            receiver.play(index, &empty_patch(&receiver, index), &[], Some(&on_land), Wanted::default(), &mut workspace);
            let map = &workspace.map;
            left += map.power.iter().zip(&map.level).map(|(power, level)| (power * level) as f64).sum::<f64>();
            count += map.power.len();
        }
        let improvement_db = 80.0 - to_db(left / count as f64);
        assert!((improvement_db - wanted_db).abs() < 0.7, "{delays}: {improvement_db}");
        let Processing::Canceller(canceller) = &receiver.processing else { panic!() };
        assert!((-to_db(canceller.residue.land as f64) - wanted_db).abs() < 0.7);
    }
}

#[test]
fn the_instability_of_the_transmitter_limits_the_improvement() {
    let on_land = |_: f64, _: i64, land: &mut [f32], _: &mut [f32]| land.fill(1e6);
    let receiver = Receiver::new(&Radar { best_improvement_db: 30.0, ..canceller(2, 25.0) });
    let (mut workspace, mut left, mut count) = (Workspace::default(), 0.0, 0);
    for index in 0..300 {
        receiver.play(index, &empty_patch(&receiver, index), &[], Some(&on_land), Wanted::default(), &mut workspace);
        left += workspace.map.power.iter().zip(&workspace.map.level).map(|(power, level)| (power * level) as f64).sum::<f64>();
        count += workspace.map.power.len();
    }
    assert!((60.0 - to_db(left / count as f64) - 30.0).abs() < 1.0);
}

/// Crossings of one row against those that the threshold was made for, and these against Marcum in `threshold`.
#[test]
fn a_filtered_echo_crosses_as_theory_says() {
    let receiver = Receiver::new(&Radar { measures_speed: true, ..approach() });
    let Processing::Filters(filters) = &receiver.processing else { panic!() };
    let mut workspace = Workspace::default();
    for wanted_db in [8.0, 10.0, 12.0] {
        // right on the third filter of the first rate, on a cell, and in the middle of the row
        let rate_hz = receiver.dwell.pattern[0].rate_hz;
        let speed_mps = -0.5 * receiver.wavelength_m * rate_hz * 0.3;
        // the beam moves while the ten pulses leave
        let pulse_beams = |pulse: usize| receiver.dwell.pulse_beams(0, pulse) - receiver.dwell.centre_beams(0);
        let in_beam = (0..10).map(|pulse| exp(-BEAM_FALL * pulse_beams(pulse).powi(2))).sum::<f64>() / 10.0;
        let strength = crate::from_db(wanted_db) / filters[0].in_clear.gain(3, 0.3) / (in_beam * in_beam);
        let (mut found, looks) = (0, 4000);
        for index in 0..looks {
            let row = 2 * (index as i64 % 200);
            let bearing_deg = receiver.dwell.centre_beams(row) * receiver.beam_width_deg;
            let echo = Return {
                range_m: 300.0 * receiver.cell_m,
                bearing_deg,
                amplitude: strength.sqrt(),
                phase_turns: uniform(index),
                radial_speed_mps: speed_mps,
                modulation: None,
            };
            let patch = receiver.patch(0, &[(echo.range_m, bearing_deg)]);
            receiver.play(index, &patch, &[echo], None, Wanted::default(), &mut workspace);
            let map = &workspace.map;
            found += u64::from(map.score[map.at((row - map.first_row) as usize, (300 - map.first_cell) as usize)] > 1.0);
        }
        let (found, wanted) = (found as f64 / looks as f64, filters[0].threshold.crossing(wanted_db));
        assert!((found - wanted).abs() < 0.04, "{wanted_db} dB: {found} for {wanted}");
    }
}

fn all_the_bits(receiver: &Receiver, radar: u64) -> u64 {
    let ground = |bearing_deg: f64, first: i64, land: &mut [f32], sea: &mut [f32]| {
        for (cell, (land, sea)) in (first..).zip(land.iter_mut().zip(sea)) {
            *land = if (cell + bearing_deg as i64) % 7 < 3 { 50.0 } else { 0.0 };
            *sea = if bearing_deg > 180.0 { 3.0 } else { 0.0 };
        }
    };
    let mut workspace = Workspace::default();
    (0..40).fold(0, |state, index| {
        let range_m = (100.0 + uniform(index) * 50.0) * receiver.cell_m;
        let echo = |offset: f64| Return {
            range_m: range_m + offset * receiver.cell_m,
            bearing_deg: 360.0 * uniform(index ^ 99),
            amplitude: 3.0,
            phase_turns: offset,
            radial_speed_mps: 100.0 * offset,
            modulation: None,
        };
        // narrow and wide patches
        let returns = [echo(0.0), echo(if index % 2 == 0 { 1.5 } else { 20.0 })];
        let patch = receiver.patch(index as i64, &returns.map(|one| (one.range_m, one.bearing_deg)));
        receiver.look(&Look { radar, patch, returns: &returns, ground: Some(&ground) }, &mut workspace);
        let map = &workspace.map;
        let values = map.score.iter().chain(&map.power).chain(&map.level);
        values.fold(state, |state, value| crate::chance::mix(state ^ value.to_bits() as u64))
    })
}

#[test]
fn every_set_of_instructions_gives_the_same_bits() {
    for radar in ["Approach", "1L13 EWR", "P-14", "E-3A"].iter().flat_map(|kind| radars_of(kind).next()) {
        let mut receiver = Receiver::new(radar);
        receiver.instructions = Instructions::Any;
        let wanted = all_the_bits(&receiver, 7);
        #[cfg(target_arch = "x86_64")]
        for (instructions, is_there) in
            [(Instructions::Avx2, is_x86_feature_detected!("avx2")), (Instructions::Avx512, Instructions::best() == Instructions::Avx512)]
        {
            if is_there {
                receiver.instructions = instructions;
                assert_eq!(all_the_bits(&receiver, 7), wanted, "{} {instructions:?}", radar.shown_as);
            }
        }
    }
}

#[test]
fn the_same_pulses_come_again_without_the_returns() {
    let ground = |bearing_deg: f64, first: i64, land: &mut [f32], _: &mut [f32]| {
        (first..).zip(land).for_each(|(cell, level)| *level = if (cell + bearing_deg as i64) % 9 < 4 { 40.0 } else { 0.0 });
    };
    for radar in ["Approach", "1L13 EWR", "P-14", "E-3A"].iter().flat_map(|kind| radars_of(kind).next()) {
        let receiver = Receiver::new(radar);
        let (mut again, mut anew) = (Workspace::default(), Workspace::default());
        for index in 0..60 {
            let range_m = (100.0 + uniform(index) * 50.0) * receiver.cell_m;
            // one tile of each width, then several
            let returns = [0.0, [0.0, 20.0, 60.0, 200.0][index as usize % 4]].map(|cells| Return {
                range_m: range_m + cells * receiver.cell_m,
                bearing_deg: 360.0 * uniform(index ^ 99),
                amplitude: 6.0,
                phase_turns: 0.2,
                radial_speed_mps: 120.0,
                modulation: None,
            });
            let patch = receiver.patch(index as i64, &returns.map(|one| (one.range_m, one.bearing_deg)));
            let look = Look { radar: 5, patch, returns: &returns, ground: (index % 3 > 0).then_some(&ground) };
            receiver.look(&look, &mut again);
            receiver.look_again_without_returns(&look, &mut again);
            receiver.look(&Look { returns: &[], ..look }, &mut anew);
            let bits = |workspace: &Workspace| {
                let map = &workspace.map;
                map.score.iter().chain(&map.power).chain(&map.level).map(|value| value.to_bits()).collect::<Vec<u32>>()
            };
            assert!(bits(&again) == bits(&anew) && again.detections() == anew.detections(), "{}, look {index}", radar.shown_as);
        }
    }
}

/// Of the approach radar: another machine must find the same.
#[test]
fn the_bits_never_change() {
    let bits = all_the_bits(&Receiver::new(&approach()), 7);
    assert_eq!(bits, 0xeb40_950a_063f_21ad, "{bits:#x}");
}

#[test]
fn a_patch_is_a_window_on_the_video() {
    let ground = |bearing_deg: f64, first: i64, land: &mut [f32], _: &mut [f32]| {
        (first..)
            .zip(land)
            .for_each(|(cell, level)| *level = if cell > 0 { 1e4 * uniform(key(&[cell as u64, bearing_deg as u64])) as f32 } else { 0.0 });
    };
    for radar in [approach(), radars_of("1L13 EWR").next().unwrap().clone()] {
        let receiver = Receiver::new(&radar);
        let (mut small, mut large) = (Workspace::default(), Workspace::default());
        for index in 0..20 {
            let place = ((30.0 + 200.0 * uniform(index)) * receiver.cell_m, 20.0 + 320.0 * uniform(index ^ 7));
            let echo = Return {
                range_m: place.0,
                bearing_deg: place.1,
                amplitude: 4.0,
                phase_turns: 0.3,
                radial_speed_mps: 80.0,
                modulation: None,
            };
            let patch = receiver.patch(2, &[place]);
            receiver.play(1, &patch, &[echo], Some(&ground), Wanted { wants_raw: true, ..Wanted::default() }, &mut small);
            let sector = Patch {
                first_row: patch.first_row - 7,
                rows: patch.rows + 20,
                first_cell: 0,
                cells: 300,
                middle_beams: patch.middle_beams,
            };
            receiver.play(1, &sector, &[echo], Some(&ground), Wanted { wants_raw: true, ..Wanted::default() }, &mut large);
            let (small, large) = (&small.map, &large.map);
            for row in 0..patch.rows {
                let from = small.at(row, 0);
                let to = large.at(row + 7, patch.first_cell as usize);
                assert_eq!(small.raw[from..from + patch.cells], large.raw[to..to + patch.cells]);
                assert_eq!(small.power[from..from + patch.cells], large.power[to..to + patch.cells]);
                if small.score[from] > 0.0 {
                    assert_eq!(small.score[from..from + patch.cells], large.score[to..to + patch.cells]);
                }
            }
        }
    }
}

#[test]
fn a_false_plot_is_rare() {
    // a turn of an airfield radar holds some 570,000 cells: about one false crossing each turn, hence one in a thousand looks
    for radar in [approach(), radars_of("1L13 EWR").next().unwrap().clone()] {
        let receiver = Receiver::new(&radar);
        let mut workspace = Workspace::default();
        let found: usize = (0..10_000)
            .map(|index| {
                receiver.look(&Look { radar: 4, patch: empty_patch(&receiver, index), returns: &[], ground: None }, &mut workspace);
                workspace.detections().len()
            })
            .sum();
        assert!(found <= 12, "{found}");
    }
}

/// Two aircraft in one echo: the plot is between them, and says so.
#[test]
fn an_echo_of_two_aircraft_announces_a_larger_error() {
    let receiver = Receiver::new(&approach());
    let mut workspace = Workspace::default();
    let mut told_cells = |apart_cells: f64| {
        let (mut sum, mut count) = (0.0, 0);
        for index in 0..200u64 {
            let echo = |cells: f64, key: u64| Return {
                range_m: (300.0 + uniform(index) + cells) * receiver.cell_m,
                bearing_deg: 90.0,
                amplitude: 30.0,
                phase_turns: uniform(key),
                radial_speed_mps: 60.0,
                modulation: None,
            };
            let returns = [echo(0.0, index ^ 1000), echo(apart_cells, index ^ 2000)];
            let returns = if apart_cells > 0.0 { &returns[..] } else { &returns[..1] };
            let patch = receiver.patch(index as i64, &[(returns[0].range_m, 90.0)]);
            receiver.look(&Look { radar: 5, patch, returns, ground: None }, &mut workspace);
            if let [one] = workspace.detections() {
                sum += one.range_error_m / receiver.cell_m;
                count += 1;
            }
        }
        assert!(count > 20, "{apart_cells}: {count}");
        sum / f64::from(count)
    };
    let (alone, together) = (told_cells(0.0), told_cells(1.5));
    let of_radar = receiver.error_range_m / receiver.cell_m;
    assert!(alone < of_radar + 0.1, "{alone} cells for one aircraft, {of_radar} for the radar itself");
    assert!(together > alone + 0.2, "{together} cells for two aircraft, {alone} for one");
}
