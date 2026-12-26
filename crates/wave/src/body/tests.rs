use super::*;

const S_BAND_M: f64 = LIGHT_MPS / 3e9;
const L_BAND_M: f64 = LIGHT_MPS / 1.3e9;
const VHF_M: f64 = LIGHT_MPS / 200e6;

fn named(kind: &str) -> Body {
    assert!(known_kinds().any(|known| known == kind), "{kind}");
    body_of(kind, &[])
}

/// Of the mean echo all around, near the level of the wings.
fn median_m2(body: &Body, wavelength_m: f64) -> f32 {
    let mut means_m2: Vec<f32> = (0..72).flat_map(|step| [-10.0, 0.0, 10.0].map(|elevation_deg| body.mean_m2(&View::from_aircraft(f64::from(step) * 5.0, elevation_deg), wavelength_m))).collect();
    means_m2.sort_by(f32::total_cmp);
    means_m2[means_m2.len() / 2]
}

fn db(ratio: f32) -> f32 {
    10.0 * ratio.log10()
}

#[test]
fn a_view_turns_with_the_aircraft() {
    let is_near = |found: [f32; 3], expected: [f32; 3]| assert!(found.iter().zip(expected).all(|(found, expected)| (found - expected).abs() < 1e-6), "{found:?} {expected:?}");
    // flying east, the radar to the north, level with it: on the left
    let level = View::new(90.0, 0.0, 0.0, 0.0, 0.0);
    is_near(level.towards_radar, [0.0, -1.0, 0.0]);
    // seen from the north its nose points to the left of the radar, and bearings grow towards its tail
    is_near(level.across, [1.0, 0.0, 0.0]);
    is_near(level.above, [0.0, 0.0, 1.0]);
    // banked to the right, it shows its back to a radar on its right and its belly to one on its left
    is_near(View::new(90.0, 60.0, 0.0, 180.0, 0.0).towards_radar, [0.0, 0.5, 0.75f32.sqrt()]);
    is_near(View::new(90.0, 60.0, 0.0, 0.0, 0.0).towards_radar, [0.0, -0.5, -(0.75f32.sqrt())]);
    // nose up towards the radar: seen from below
    is_near(View::new(0.0, 0.0, 30.0, 0.0, 0.0).towards_radar, [-(0.75f32.sqrt()), 0.0, -0.5]);
    is_near(View::new(0.0, 0.0, 0.0, 0.0, -30.0).towards_radar, [-(0.75f32.sqrt()), 0.0, -0.5]);
}

#[test]
fn both_sides_of_an_aircraft_are_alike() {
    let body = named("F-16C_50");
    for (azimuth_deg, elevation_deg) in [(0.5, 3.0), (47.0, -12.0), (91.0, 30.0), (170.0, 0.0)] {
        let [right, left] = [azimuth_deg, -azimuth_deg].map(|azimuth_deg| body.echo(&View::from_aircraft(azimuth_deg, elevation_deg), S_BAND_M, 5));
        assert!((right.m2() / left.m2() - 1.0).abs() < 1e-2, "{right:?} {left:?}");
        assert!((right.across_m + left.across_m).abs() < 0.02 && (right.beyond_m - left.beyond_m).abs() < 0.02, "{right:?} {left:?}");
    }
}

#[test]
fn an_echo_fades_around_its_mean() {
    for (kind, length_m) in [("F-16C_50", 15.0f64), ("C-130", 30.0), ("UH-60A", 15.0)] {
        let body = named(kind);
        for wavelength_m in [L_BAND_M, S_BAND_M] {
            // over a turn of 20 degrees, for several aircraft: what is left once the mean is taken away
            let ratios = |seed: u64| (0..2000).map(move |step| {
                let view = View::from_aircraft(30.0 + f64::from(step) * 0.01, 4.0);
                body.echo(&view, wavelength_m, seed).m2() / body.mean_m2(&view, wavelength_m)
            });
            let all: Vec<f32> = (0..40).flat_map(ratios).collect();
            let mean = all.iter().sum::<f32>() / all.len() as f32;
            let of_squares = all.iter().map(|ratio| ratio * ratio).sum::<f32>() / all.len() as f32;
            assert!((mean - 1.0).abs() < 0.12, "{kind}: {mean}");
            // an echo made of many equal parts gives 2, one that has a master 1.5
            assert!((1.3..2.2).contains(&(of_squares / mean / mean)), "{kind}: {}", of_squares / mean / mean);
            // how far it turns before the echo is another
            let one: Vec<f32> = ratios(3).collect();
            let one_mean = one.iter().sum::<f32>() / one.len() as f32;
            let alike = |lag: usize| one.iter().zip(&one[lag..]).map(|(a, b)| (a - one_mean) * (b - one_mean)).sum::<f32>();
            let lag = (0..one.len()).find(|&lag| alike(lag) < alike(0) / std::f32::consts::E).unwrap();
            let (turned_deg, expected_deg) = (lag as f64 * 0.01, (wavelength_m / 2.0 / length_m).to_degrees());
            assert!((0.4..2.5).contains(&(turned_deg / expected_deg)), "{kind}: {turned_deg} for {expected_deg}");
        }
    }
}

#[test]
fn each_type_is_near_its_published_size() {
    let [fighter, transport, helicopter] = ["F-16C_50", "C-130", "UH-60A"].map(|kind| median_m2(&named(kind), S_BAND_M));
    assert!((1.5..6.0).contains(&fighter), "{fighter}");
    assert!((20.0..80.0).contains(&transport), "{transport}");
    assert!((3.0..20.0).contains(&helicopter), "{helicopter}");
    // the side flashes
    let fighter = named("F-16C_50");
    assert!(db(fighter.mean_m2(&View::from_aircraft(90.0, 0.0), S_BAND_M) / fighter.mean_m2(&View::from_aircraft(50.0, 0.0), S_BAND_M)) > 10.0);
    // metric waves see a fighter better from the front
    assert!(db(fighter.mean_m2(&View::from_aircraft(5.0, 0.0), VHF_M) / fighter.mean_m2(&View::from_aircraft(5.0, 0.0), S_BAND_M)) > 3.0);
}

#[test]
fn every_type_of_the_table_has_a_size_that_makes_sense() {
    assert_eq!(known_kinds().count(), 141);
    for kind in known_kinds() {
        let body = named(kind);
        let is_hidden = kind == "F-117A";
        for wavelength_m in [VHF_M, L_BAND_M, S_BAND_M] {
            let median_m2 = median_m2(&body, wavelength_m);
            assert!(if is_hidden { (0.003..0.025).contains(&median_m2) } else { (0.5..130.0).contains(&median_m2) }, "{kind}: {median_m2}");
        }
    }
    let sizes_m2 = ["Yak-52", "MiG-21Bis", "Su-27", "C-130", "B-52H"].map(|kind| median_m2(&named(kind), S_BAND_M));
    assert!(sizes_m2.is_sorted(), "{sizes_m2:?}");
}

#[test]
fn between_two_bands_the_echo_is_between() {
    let (body, view) = (named("C-130"), View::from_aircraft(40.0, 5.0));
    let [vhf, uhf, l, s, x] = [VHF_M, LIGHT_MPS / 425e6, L_BAND_M, S_BAND_M, LIGHT_MPS / 10e9].map(|wavelength_m| body.mean_m2(&view, wavelength_m));
    assert!(uhf >= vhf.min(l) && uhf <= vhf.max(l), "{vhf} {uhf} {l}");
    assert_eq!(s, x);
}

#[test]
fn an_unknown_type_is_that_of_its_class() {
    let tags = |words: &[&str]| words.iter().map(|word| word.to_string()).collect::<Vec<_>>();
    let unknown = |words: &[&str]| body_of("what is it?", &tags(words));
    assert_eq!(unknown(&["Air", "Rotorcraft"]).shape_name(), body_of("UH-60A", &[]).shape_name());
    let lengths_m = [&["Air", "FixedWing"], &["Air", "Drone"]].map(|words| unknown(words).length_m().round());
    assert_eq!(lengths_m, [16.0, 8.0]);
    let [light, fighter, heavy] = [&["Light"][..], &[], &["Heavy"]].map(|words| median_m2(&unknown(words), S_BAND_M));
    assert!(light < fighter && fighter < heavy, "{light} {fighter} {heavy}");
    let twice = body_of("F-16C_50", &[]).with_length_m(30.12);
    let view = View::from_aircraft(20.0, 0.0);
    assert!((twice.mean_m2(&view, S_BAND_M) / body_of("F-16C_50", &[]).mean_m2(&view, S_BAND_M) - 4.0).abs() < 1e-3);
}

#[test]
fn a_hovering_helicopter_flashes() {
    let body = named("UH-60A");
    // one second in S band, a pulse each tenth of a millisecond
    let times_s: Vec<f64> = (0..10_000).map(|pulse| 7200.0 + f64::from(pulse) * 1e-4).collect();
    let mut pulses = vec![[0f32; 2]; times_s.len()];
    body.add_moving(&View::from_aircraft(0.0, 0.0), S_BAND_M, Polarisation::Horizontal, 9, &times_s, &mut pulses);
    let powers: Vec<f32> = pulses.iter().map(|pulse| pulse[0] * pulse[0] + pulse[1] * pulse[1]).collect();
    let is_flash: Vec<bool> = powers.iter().map(|&m2| m2 > 5.0).collect();
    // two opposite blades shine together and may cancel in the middle of a flash
    let flashes = (20..is_flash.len()).filter(|&pulse| is_flash[pulse] && !is_flash[pulse - 20..pulse].iter().any(|&is_lit| is_lit)).count();
    // four blades at 4.3 turns a second: 17 a second, of a third of a millisecond, a dozen square metres each
    assert!((16..=19).contains(&flashes), "{flashes}");
    let lit = is_flash.iter().filter(|&&is_lit| is_lit).count();
    assert!((1..=6).contains(&(lit / flashes)), "{lit}");
    let strongest = powers.iter().copied().fold(0.0, f32::max);
    assert!((8.0..45.0).contains(&strongest), "{strongest}");
    // the body stays, the blades come and go
    assert!(!named("F-16C_50").shape.engines.is_empty() && named("F-16C_50").shape.rotors.is_empty());
}

#[test]
fn an_engine_adds_its_lines_from_the_front_only() {
    let body = named("F-16C_50");
    let times_s: Vec<f64> = (0..4096).map(|pulse| f64::from(pulse) * 1e-5).collect();
    let power_at = |azimuth_deg: f64, line_hz: f64| {
        let mut pulses = vec![[0f32; 2]; times_s.len()];
        body.add_moving(&View::from_aircraft(azimuth_deg, 0.0), S_BAND_M, Polarisation::Vertical, 1, &times_s, &mut pulses);
        let (mut real, mut imaginary) = (0.0, 0.0);
        for (time_s, pulse) in times_s.iter().zip(&pulses) {
            let (sine, cosine) = (std::f64::consts::TAU * line_hz * time_s).sin_cos();
            real += f64::from(pulse[0]) * cosine + f64::from(pulse[1]) * sine;
            imaginary += f64::from(pulse[1]) * cosine - f64::from(pulse[0]) * sine;
        }
        (real * real + imaginary * imaginary) / (times_s.len() as f64).powi(2)
    };
    let duct_m2 = 4.0 * 0.52;
    assert!((0.01..0.03).contains(&(power_at(0.0, 4500.0) / duct_m2)), "{}", power_at(0.0, 4500.0));
    assert!(power_at(0.0, 5300.0) < 1e-4 && power_at(90.0, 4500.0) == 0.0);
}

#[test]
fn chaff_opens_and_metric_waves_pass_through() {
    let at = |age_s| puff(age_s, 0.1).m2;
    assert!(at(0.0) == 0.0 && at(0.3) < at(1.0) && at(1.0) < at(4.0) && at(12.0) < 30.0 && at(12.0) > 20.0, "{} {}", at(1.0), at(12.0));
    assert!(puff(10.0, 1.5).m2 < 0.01);
}

#[test]
fn the_air_moves_an_aircraft_a_little_and_smoothly() {
    let mut largest = 0f64;
    for step in 0..2000 {
        let (now, next) = (sway_deg(4, f64::from(step) * 0.05), sway_deg(4, f64::from(step) * 0.05 + 0.05));
        for axis in 0..3 {
            largest = largest.max(now[axis].abs());
            assert!((now[axis] - next[axis]).abs() < 0.03);
        }
    }
    assert!((0.1..=0.25).contains(&largest), "{largest}");
}

#[test]
fn an_echo_is_finite_whatever_the_view() {
    for step in 0..500u64 {
        let of = |factor: u64| (step * factor % 3600) as f64 / 10.0;
        let view = View::new(of(77), of(131) - 180.0, of(19) / 10.0 - 15.0, of(1013), of(7) / 20.0 - 5.0);
        let (body, wavelength_m) = (Body::of_class([Class::Fighter, Class::Heavy, Class::Helicopter][step as usize % 3]), [VHF_M, 0.7, L_BAND_M, S_BAND_M][step as usize % 4]);
        let echo = body.echo(&view, wavelength_m, step);
        for value in [echo.amplitude[0], echo.amplitude[1], echo.across_m, echo.beyond_m, body.mean_m2(&view, wavelength_m)] {
            assert!(value.is_finite());
        }
    }
}

/// By hand, in release: `cargo test --release -p wave body -- --ignored --nocapture`.
#[test]
#[ignore = "a measure of speed, for a release build"]
fn an_echo_costs_less_than_a_microsecond() {
    use std::{hint::black_box, time::Instant};
    let body = named("F-16C_50");
    let views: Vec<View> = (0..4096).map(|step| View::from_aircraft(f64::from(step) * 7.3, f64::from(step % 40) - 20.0)).collect();
    let nanoseconds = |work: &dyn Fn(usize) -> f32| {
        let best = (0..20).map(|_| {
            let start = Instant::now();
            for index in 0..views.len() {
                black_box(work(index));
            }
            start.elapsed().as_secs_f64()
        });
        best.fold(f64::MAX, f64::min) * 1e9 / views.len() as f64
    };
    println!("an echo: {:.0} ns", nanoseconds(&|index| body.echo(&views[index], S_BAND_M, 1).m2()));
    println!("an echo between two bands: {:.0} ns", nanoseconds(&|index| body.echo(&views[index], 0.7, 1).m2()));
    println!("its mean: {:.0} ns", nanoseconds(&|index| body.mean_m2(&views[index], S_BAND_M)));
    println!("a view: {:.0} ns", nanoseconds(&|index| View::new(index as f64, 3.0, 2.0, 40.0, 1.0).cosine_to_nose()));
    let (helicopter, times_s) = (named("UH-60A"), [0.0, 1e-3, 2e-3, 3e-3, 4e-3, 5e-3, 6e-3, 7e-3]);
    println!("the rotors of a helicopter, a pulse: {:.0} ns", nanoseconds(&|index| {
        let mut pulses = [[0f32; 2]; 8];
        helicopter.add_moving(&views[index], S_BAND_M, Polarisation::Horizontal, 1, &times_s, &mut pulses);
        pulses[3][0]
    }) / 8.0);
}
