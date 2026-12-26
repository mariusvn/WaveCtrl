//! What the receiver does with echoes, for every radar of the table.

mod receiver_common;
use receiver_common::*;
use wave::Radar;
use wave::chance::exponential;
use wave::radar::{Chain, Interval};
use wave::receiver::{Ground, GroundLevel, Look, Receiver, Return, Video, Workspace, video_db};
use wave::to_db;

fn reference_strength(receiver: &Receiver, radar: &Radar) -> f64 {
    receiver.strength(radar.reference.echo_m2, radar.reference.range_nm * 1852.0)
}

/// Share of looks where the echo is seen, and what the oracle told.
fn seen_and_told(radar: &Radar, strength: f64, level: GroundLevel, looks: u64) -> (f64, f64) {
    let receiver = Receiver::new(radar);
    let mut workspace = Workspace::default();
    let ground = |_: f64, _: i64, land: &mut [f32], sea: &mut [f32]| (land.fill(level.land as f32), sea.fill(level.sea as f32)).1;
    let ground: Option<Ground> = if level == GroundLevel::default() { None } else { Some(&ground) };
    let (mut seen, mut told) = (0, 0.0);
    for index in 0..looks {
        let speed_mps = usual_speed_mps(index);
        let echo = echo(&receiver, index, strength, speed_mps);
        look(&receiver, index, &[echo], ground, &mut workspace);
        seen += usize::from(is_seen(&receiver, radar, &echo, &workspace));
        told += receiver.chance_this_turn(strength, level, Some(speed_mps));
    }
    (seen as f64 / looks as f64, told / looks as f64)
}

#[test]
fn every_radar_sees_its_reference_as_often_as_known() {
    for radar in Radar::all() {
        let radar = exact(radar);
        let receiver = Receiver::new(&radar);
        let strength = reference_strength(&receiver, &radar);
        assert!(
            (receiver.chance_to_see(strength, GroundLevel::default(), None) - radar.reference.chance).abs() < 0.01,
            "{}",
            radar.shown_as
        );
        // at the speeds that its filters like, for an echo that fluctuates from turn to turn
        let (mut seen, mut looks, mut workspace) = (0, 0, Workspace::default());
        for index in 0.. {
            let speed_mps = usual_speed_mps(index);
            if receiver.filter_loss_db(GroundLevel::default(), speed_mps).abs() > 1.0 {
                assert!(index < 20_000, "{} is blind", radar.shown_as);
                continue;
            }
            let echo = echo(&receiver, index, strength * exponential(index), speed_mps);
            look(&receiver, index, &[echo], None, &mut workspace);
            seen += usize::from(is_seen(&receiver, &radar, &echo, &workspace));
            looks += 1;
            if looks == 600 {
                break;
            }
        }
        let share = seen as f64 / looks as f64;
        assert!((share - radar.reference.chance).abs() < 0.08, "{}: {share} for {}", radar.shown_as, radar.reference.chance);
    }
}

#[test]
fn the_power_of_each_radar_explains_its_range() {
    for radar in Radar::all() {
        let loss_db = Receiver::new(radar).loss_db();
        assert!((-3.0..26.0).contains(&loss_db), "{}: {loss_db} dB", radar.shown_as);
    }
}

#[test]
fn the_oracle_tells_what_the_looks_give() {
    let quiet = GroundLevel::default();
    for (index, radar) in Radar::all().iter().enumerate() {
        let radar = exact(radar);
        let strength = reference_strength(&Receiver::new(&radar), &radar);
        // one strength and one ground for each radar, others for the next
        let times_db = [-3.0, 0.0, 6.0][index % 3];
        let level = [quiet, GroundLevel { land: 1e3, sea: 0.0 }, quiet, GroundLevel { land: 0.0, sea: 30.0 }][index % 4];
        let (seen, told) = seen_and_told(&radar, strength * wave::from_db(times_db), level, 500);
        assert!((seen - told).abs() < 0.12, "{} {times_db} dB {level:?}: {seen}, told {told}", radar.shown_as);
    }
}

#[test]
fn a_blind_speed_hides_an_aircraft_unless_there_is_another_rate() {
    let blind_mps = 0.5 * metric().wavelength_m() * 300.0;
    let alone = Radar { intervals: vec![Interval { pulses: 8, rate_hz: 300.0 }], ..exact(metric()) };
    let share = |radar: &Radar, speed_mps: f64| {
        let receiver = Receiver::new(radar);
        let mut workspace = Workspace::default();
        let strength = reference_strength(&receiver, radar) * 10.0;
        let seen = |index: &u64| {
            let echo = echo(&receiver, *index, strength, speed_mps);
            look(&receiver, *index, &[echo], None, &mut workspace);
            is_seen(&receiver, radar, &echo, &workspace)
        };
        (0..300).filter(seen).count() as f64 / 300.0
    };
    assert!(share(&alone, blind_mps) < 0.02);
    assert!(share(&alone, 0.5 * blind_mps) > 0.98);
    let together = share(&exact(metric()), blind_mps);
    assert!(together > 0.6, "{together}");
}

#[test]
fn no_speed_of_an_aircraft_is_lost_by_a_radar_of_several_rates() {
    // strong enough echo: ten times that of the reference
    for radar in Radar::all().iter().filter(|radar| radar.intervals.len() > 1) {
        let receiver = Receiver::new(radar);
        let strength = 10.0 * reference_strength(&receiver, radar);
        let hidden = (60..350)
            .filter(|speed_mps| receiver.chance_this_turn(strength, GroundLevel::default(), Some(*speed_mps as f64)) < 0.3)
            .count();
        assert!(hidden < 30, "{}: {hidden} m/s of 290", radar.shown_as);
    }
}

#[test]
fn what_hovers_or_crosses_is_hidden_by_the_ground_only() {
    let radar = exact(approach());
    let receiver = Receiver::new(&radar);
    let strength = 10.0 * reference_strength(&receiver, &radar);
    let level = GroundLevel { land: 1e4, sea: 0.0 };
    assert!(receiver.chance_this_turn(strength, level, Some(0.0)) < 0.01);
    assert!(receiver.chance_this_turn(strength, GroundLevel::default(), Some(0.0)) > 0.95);
    assert!(receiver.chance_this_turn(strength, level, Some(110.0)) > 0.95);
    let ground = |_: f64, _: i64, land: &mut [f32], _: &mut [f32]| land.fill(1e4);
    let mut workspace = Workspace::default();
    let mut seen = |speed_mps: f64, ground: Option<Ground>| {
        let is_there = |index: &u64| {
            let echo = echo(&receiver, *index, strength, speed_mps);
            look(&receiver, *index, &[echo], ground, &mut workspace);
            is_seen(&receiver, &radar, &echo, &workspace)
        };
        (0..200).filter(is_there).count()
    };
    assert!(seen(0.0, Some(&ground)) < 4 && seen(0.0, None) > 190 && seen(110.0, Some(&ground)) > 190);
}

#[test]
fn errors_follow_the_strength_and_are_told() {
    for radar in Radar::all() {
        let radar = exact(radar);
        let receiver = Receiver::new(&radar);
        let mut workspace = Workspace::default();
        let mut widths = Vec::new();
        for times in [2.0, 30.0] {
            let strength = reference_strength(&receiver, &radar) * times;
            let (mut found, mut range, mut bearing, mut told_deg, mut strength_db) = (0f64, 0.0, 0.0, 0.0, 0.0);
            for index in 0..300 {
                let echo = echo(&receiver, index, strength, usual_speed_mps(index));
                look(&receiver, index, &[echo], None, &mut workspace);
                let Some(plot) = workspace.detections().iter().find(|plot| (plot.range_m - echo.range_m).abs() < 2.0 * radar.cell_m) else {
                    continue;
                };
                found += 1.0;
                range += ((plot.range_m - echo.range_m) / plot.range_error_m).powi(2);
                bearing += (apart_deg(plot.bearing_deg, echo.bearing_deg) / plot.bearing_error_deg).powi(2);
                told_deg += plot.bearing_error_deg;
                strength_db += plot.strength_db - to_db(strength);
            }
            let (range, bearing, strength_db) = ((range / found).sqrt(), (bearing / found).sqrt(), strength_db / found);
            assert!(range < 1.4 && bearing < 1.6, "{} x{times}: {range} and {bearing} times what it tells", radar.shown_as);
            assert!(range > 0.2 && bearing > 0.15, "{} x{times}: {range} and {bearing} times what it tells", radar.shown_as);
            assert!(strength_db.abs() < 4.0, "{} x{times}: {strength_db} dB", radar.shown_as);
            widths.push(told_deg / found);
        }
        assert!(widths[1] < 0.6 * widths[0], "{}: {widths:?}", radar.shown_as);
    }
}

#[test]
fn the_errors_of_the_radar_come_on_top() {
    let radar = Radar { error_range_m: 60.0, error_bearing_deg: 0.16, ..approach().clone() };
    let receiver = Receiver::new(&radar);
    let mut workspace = Workspace::default();
    let (mut range, mut bearing) = (0.0, 0.0);
    for index in 0..1000 {
        let echo = echo(&receiver, index, 1e4, usual_speed_mps(index));
        look(&receiver, index, &[echo], None, &mut workspace);
        let plot = workspace.detections()[0];
        range += (plot.range_m - echo.range_m).powi(2) / 1000.0;
        bearing += apart_deg(plot.bearing_deg, echo.bearing_deg).powi(2) / 1000.0;
    }
    assert!((range.sqrt() - 60.0).abs() < 5.0 && (bearing.sqrt() - 0.16).abs() < 0.015, "{} {}", range.sqrt(), bearing.sqrt());
}

/// Share of looks that give two plots, for two equal aircraft.
fn parted(radar: &Radar, cells: f64, beams: f64) -> f64 {
    let receiver = Receiver::new(radar);
    let mut workspace = Workspace::default();
    let strength = 30.0 * reference_strength(&receiver, radar);
    let is_parted = |index: &u64| {
        let one = echo(&receiver, *index, strength, 110.0);
        let other = Return {
            range_m: one.range_m + cells * radar.cell_m,
            bearing_deg: one.bearing_deg + beams * radar.beam_width_deg,
            phase_turns: draw(&[*index, 8]),
            ..one
        };
        look(&receiver, *index, &[one, other], None, &mut workspace);
        workspace.detections().len() == 2
    };
    (0..300).filter(is_parted).count() as f64 / 300.0
}

#[test]
fn two_aircraft_melt_and_part_by_themselves() {
    for radar in [exact(approach()), exact(metric())] {
        assert!(parted(&radar, 0.3, 0.2) < 0.05, "{}", radar.shown_as);
        assert!(parted(&radar, 1.0, 0.0) < 0.2, "{}", radar.shown_as);
        // in trail: each is among the references of the other
        for cells in [3.0, 5.0, 8.0, 20.0] {
            assert!(parted(&radar, cells, 0.0) > 0.9, "{} {cells}", radar.shown_as);
        }
        assert!(parted(&radar, 0.0, 2.2) > 0.9, "{}", radar.shown_as);
    }
}

#[test]
fn aircraft_far_enough_apart_do_not_change_each_other() {
    let radar = exact(approach());
    let receiver = Receiver::new(&radar);
    let place = |cells: f64, beams: f64| (30_000.0 + cells * radar.cell_m, 359.5 + beams * radar.beam_width_deg);
    assert!(receiver.are_together(place(0.0, 0.0), place(12.0, 0.0)) && receiver.are_together(place(0.0, 0.0), place(0.0, 2.0)));
    assert!(!receiver.are_together(place(0.0, 0.0), place(13.5, 0.0)) && !receiver.are_together(place(0.0, 0.0), place(0.0, 2.6)));
    let (mut alone, mut together) = (Workspace::default(), Workspace::default());
    for index in 0..200 {
        let one = echo(&receiver, index, 10.0, 110.0);
        let other = Return { range_m: one.range_m + 14.0 * radar.cell_m, amplitude: 30.0, ..one };
        look(&receiver, index, &[one], None, &mut alone);
        let patch = receiver.patch(index as i64, &[(one.range_m, one.bearing_deg)]);
        receiver.look(&Look { radar: 5, patch, returns: &[one, other], ground: None }, &mut together);
        assert_eq!(alone.detections(), together.detections());
    }
}

#[test]
fn a_radar_of_several_rates_measures_the_speed() {
    let mut count = 0;
    for radar in Radar::all().iter().filter(|radar| radar.measures_speed) {
        let receiver = Receiver::new(radar);
        let mut workspace = Workspace::default();
        let strength = 30.0 * reference_strength(&receiver, radar);
        let (mut told, mut right) = (0, 0);
        for index in 0..200 {
            let echo = echo(&receiver, index, strength, usual_speed_mps(index));
            look(&receiver, index, &[echo], None, &mut workspace);
            if let Some(speed_mps) = workspace.detections().first().and_then(|plot| plot.radial_speed_mps) {
                told += 1;
                right += usize::from((speed_mps - echo.radial_speed_mps).abs() < 10.0);
            }
        }
        // two rates too close to each other leave a doubt, and then nothing is told
        assert!(right as f64 >= 0.95 * told as f64, "{}: {right} of {told}", radar.shown_as);
        count += usize::from(told > 100);
    }
    assert!(count >= 6, "{count}");
}

#[test]
fn a_miss_is_explained() {
    let radar = exact(approach());
    let receiver = Receiver::new(&radar);
    let mut workspace = Workspace::default();
    let (mut missing_db, mut misses) = (0.0, 0);
    let strength = reference_strength(&receiver, &radar) / 30.0;
    for index in 0..200 {
        let echo = echo(&receiver, index, strength, 110.0);
        let look =
            Look { radar: 5, patch: receiver.patch(index as i64, &[(echo.range_m, echo.bearing_deg)]), returns: &[echo], ground: None };
        receiver.look(&look, &mut workspace);
        let evidence = receiver.evidence(&look, &workspace, echo.range_m, echo.bearing_deg).unwrap();
        assert!((evidence.signal_db - evidence.threshold_db - evidence.over_threshold_db).abs() < 1e-3);
        if is_seen(&receiver, &radar, &echo, &workspace) {
            assert!(evidence.over_threshold_db > 0.0);
        } else {
            assert!(evidence.over_threshold_db <= 0.0);
            missing_db -= evidence.over_threshold_db;
            misses += 1;
        }
        assert!(receiver.evidence(&look, &workspace, echo.range_m + 50.0 * radar.cell_m, echo.bearing_deg).is_none());
    }
    assert!(misses > 150);
    let mean_db = missing_db / misses as f64;
    assert!(mean_db > 2.0 && mean_db < 12.0, "{mean_db}");
}

#[test]
fn the_beam_passes_the_north_without_a_seam() {
    for radar in [exact(approach()), exact(metric())] {
        let receiver = Receiver::new(&radar);
        let mut workspace = Workspace::default();
        for (index, bearing_deg) in [359.99, 0.0, 0.01, 359.5, 0.7].into_iter().enumerate() {
            let one = Return { bearing_deg, ..echo(&receiver, index as u64, 1e3, 110.0) };
            let other = Return { bearing_deg: (bearing_deg + 0.1) % 360.0, range_m: one.range_m + 6.0 * radar.cell_m, ..one };
            look(&receiver, 3, &[one, other], None, &mut workspace);
            assert_eq!(workspace.detections().len(), 2, "{bearing_deg}");
            for (plot, echo) in workspace.detections().iter().zip([one, other]) {
                assert!(
                    apart_deg(plot.bearing_deg, echo.bearing_deg).abs() < 0.1 * radar.beam_width_deg
                        && (0.0..360.0).contains(&plot.bearing_deg)
                );
            }
        }
    }
}

#[test]
fn looks_do_not_depend_on_those_before() {
    let receiver = Receiver::new(approach());
    let play = |indices: &mut dyn Iterator<Item = u64>| {
        let mut workspace = Workspace::default();
        let mut plots: Vec<_> = indices
            .map(|index| {
                let echo = echo(&receiver, index, 20.0, usual_speed_mps(index));
                look(&receiver, index, &[echo], None, &mut workspace);
                (index, workspace.detections().to_vec())
            })
            .collect();
        plots.sort_by_key(|plot| plot.0);
        plots
    };
    let forwards = play(&mut (0..200));
    assert_eq!(play(&mut (0..200).rev()), forwards);
    let halves = std::thread::scope(|scope| {
        [0..100, 100..200].map(|half: std::ops::Range<u64>| scope.spawn(|| play(&mut { half }))).map(|thread| thread.join().unwrap())
    });
    assert_eq!(halves.concat(), forwards);
}

#[test]
fn turning_blades_flash() {
    // a hovering helicopter: the body stands still, the blades answer for a few thousandths of a second from time to time
    let radar = exact(approach());
    let receiver = Receiver::new(&radar);
    let ground = |_: f64, _: i64, land: &mut [f32], _: &mut [f32]| land.fill(1e4);
    let mut workspace = Workspace::default();
    let mut seen = |are_turning: bool| {
        let is_there = |index: &u64| {
            let first_flash_s = 0.05 * draw(&[*index, 6]);
            let blades = |time_s: f64| {
                let is_flash = are_turning && (time_s - first_flash_s).rem_euclid(0.05) < 0.002;
                let (cosine, sine) = wave::chance::turn_f32(-2500.0 * time_s);
                if is_flash { [1.0 + 3.0 * cosine, 3.0 * sine] } else { [1.0, 0.0] }
            };
            let echo = Return { modulation: Some(&blades), ..echo(&receiver, *index, 100.0, 0.0) };
            look(&receiver, *index, &[echo], Some(&ground), &mut workspace);
            is_seen(&receiver, &radar, &echo, &workspace)
        };
        (0..200).filter(is_there).count()
    };
    let (still, turning) = (seen(false), seen(true));
    assert!(still < 5 && turning > 40 && turning < 190, "{still} {turning}");
}

#[test]
fn the_pictures_show_the_aircraft() {
    for radar in [exact(approach()), exact(metric())] {
        let receiver = Receiver::new(&radar);
        let mut workspace = Workspace::default();
        let line = 30;
        let echo =
            Return { range_m: 150.0 * radar.cell_m, bearing_deg: receiver.line_bearing_deg(line), ..echo(&receiver, 1, 300.0, 110.0) };
        let mut video = Video::default();
        receiver.video(5, 2, 20..40, 300, &[echo], None, &mut workspace, &mut video);
        assert_eq!((video.lines, video.cells, video.raw.len(), video.filtered.len()), (20, 300, 6000, 6000));
        let place = (line - 20) * 300 + 150;
        assert!((video_db(video.raw[place]) - 24.8).abs() < 2.0, "{}", video_db(video.raw[place]));
        assert!(video_db(video.filtered[place]) > receiver.video_threshold_db());
        let far = video.raw.chunks(300).flat_map(|line| &line[200..]);
        let mean = far.map(|byte| wave::from_db(video_db(*byte) as f64)).sum::<f64>() / 2000.0;
        assert!((mean - 1.0).abs() < 0.1, "{mean}");

        let points = receiver.line(5, 2, echo.bearing_deg, 300, &[echo], None, &mut workspace);
        assert!(points[150].signal_db > points[150].threshold_db + 3.0);
        assert!(points.iter().filter(|point| point.signal_db > point.threshold_db).count() < 8);

        let picture = receiver.range_speed(5, 2, echo.range_m, echo.bearing_deg, 48, &[echo], None);
        assert_eq!(picture.strengths_db.len(), picture.cells * 48);
        assert!(picture.speeds_mps.windows(2).all(|pair| pair[1] > pair[0]));
        let best = (0..picture.strengths_db.len()).max_by(|a, b| picture.strengths_db[*a].total_cmp(&picture.strengths_db[*b])).unwrap();
        assert!((picture.first_range_m + (best % picture.cells) as f64 * picture.cell_m - echo.range_m).abs() < 1.5 * radar.cell_m);
        // the speed is folded by the rate of these pulses
        let fold_mps = picture.speeds_mps[47] - picture.speeds_mps[0] + picture.speeds_mps[1] - picture.speeds_mps[0];
        let away = picture.speeds_mps[best / picture.cells] - 110.0;
        assert!((away - (away / fold_mps).round() * fold_mps).abs() < 0.12 * fold_mps, "{} {away} {fold_mps}", radar.shown_as);
    }
}

#[test]
fn nothing_breaks_a_receiver() {
    let odd = [
        Radar { intervals: vec![], ..approach().clone() },
        Radar { intervals: vec![Interval { pulses: 1, rate_hz: 10.0 }], ..approach().clone() },
        Radar { intervals: vec![Interval { pulses: 0, rate_hz: 0.0 }; 6], ..approach().clone() },
        Radar { intervals: vec![Interval { pulses: 100_000, rate_hz: 1e6 }], ..approach().clone() },
        Radar { intervals: vec![Interval { pulses: 1, rate_hz: 5.0 }], chain: Chain::Canceller { delays: 9 }, ..approach().clone() },
        Radar {
            intervals: vec![Interval { pulses: 2, rate_hz: 900.0 }; 5],
            chain: Chain::Canceller { delays: 2 },
            beams_in_turn: 40,
            ..approach().clone()
        },
        Radar { beam_width_deg: 90.0, turn_s: 1.0, ..metric().clone() },
        Radar { beam_width_deg: 0.05, turn_s: 60.0, ..approach().clone() },
        Radar { best_improvement_db: 0.0, ..metric().clone() },
    ];
    let mut workspace = Workspace::default();
    let ground = |_: f64, _: i64, land: &mut [f32], sea: &mut [f32]| (land.fill(1e9), sea.fill(1e6)).1;
    for radar in Radar::all().iter().chain(&odd) {
        let receiver = Receiver::new(radar);
        assert!(reference_strength(&receiver, radar) > 0.0);
        for (range_m, bearing_deg, amplitude, speed_mps) in
            [(0.0, 0.0, 0.0, 0.0), (1.0, 360.0, 1e9, 1e5), (1e6, -720.0, 1e-9, -3e3), (5e4, 123.4, 3.0, 1.0)]
        {
            let one = Return { range_m, bearing_deg, amplitude, phase_turns: -1e6, radial_speed_mps: speed_mps, modulation: None };
            let returns =
                [one, Return { range_m: range_m + 30.0 * radar.cell_m, bearing_deg: bearing_deg + 3.0 * radar.beam_width_deg, ..one }];
            for ground in [None, Some(&ground as Ground)] {
                look(&receiver, 0, &returns, ground, &mut workspace);
                look(&receiver, 1_000_000, &returns[..1], ground, &mut workspace);
            }
            for plot in workspace.detections() {
                assert!(
                    plot.range_m.is_finite()
                        && plot.bearing_deg.is_finite()
                        && plot.strength_db.is_finite()
                        && plot.bearing_error_deg.is_finite()
                );
            }
            assert!((0.0..=1.0).contains(&receiver.chance_to_see(amplitude, GroundLevel { land: 1e3, sea: 1e3 }, Some(speed_mps))));
        }
        look(&receiver, 5, &[], None, &mut workspace);
        receiver.range_speed(1, 1, 1000.0, 10.0, 16, &[], None);
    }
}
