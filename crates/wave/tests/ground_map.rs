//! The ground around a radar, on the sample and on even ground.

mod support;

use std::time::Instant;
use support::{Even, Sample, approach, pulse_level_db, radar_of};
use wave::Radar;
use wave::ground::{FalsePlot, Ground, Improvement, Level, Plan, Reflectivity, SECTORS, Site, Terrain, Wind, improvement};

const SENAKI: [f64; 2] = [0.0, 0.0];
const KOBULETI: [f64; 2] = [-8.306_564 * 1852.0, -18.6 * 1852.0];
const KEY: u64 = 41;
/// A sea of state 3.
const BREEZE: Wind = Wind { speed_mps: 7.0, from_deg: None };

fn ground(radar: &Radar, site: Site, terrain: &(impl Terrain + Sync), threads: usize) -> Ground {
    let plan = Plan::new(radar, site, BREEZE, KEY);
    let mut sectors: Vec<Option<_>> = (0..SECTORS).map(|_| None).collect();
    std::thread::scope(|scope| {
        for (index, sectors) in sectors.chunks_mut(SECTORS.div_ceil(threads)).enumerate() {
            let plan = &plan;
            scope.spawn(move || {
                for (offset, sector) in sectors.iter_mut().enumerate() {
                    *sector = Some(plan.sector(terrain, index * SECTORS.div_ceil(threads) + offset));
                }
            });
        }
    });
    Ground::new(plan, sectors.into_iter().map(Option::unwrap).collect())
}

fn on_sample(radar: &Radar, position: [f64; 2]) -> Ground {
    let sample = Sample::get();
    ground(radar, sample.site(radar, position), sample, 4)
}

fn turn_of(ground: &Ground, turn: u64) -> Vec<FalsePlot> {
    let mut plots = Vec::new();
    (0..SECTORS).for_each(|sector| ground.false_plots(turn, sector, &mut plots));
    plots
}

/// Strengths in decibels of the patches of land, then of sea, weakest first.
fn strengths_db(ground: &Ground) -> [Vec<f64>; 2] {
    let mut strengths = [Vec::new(), Vec::new()];
    for azimuth in 0..ground.azimuths() {
        for cell in 0..ground.cells() {
            let Level { land, sea } = ground.patch(azimuth, cell);
            for (strengths, level) in strengths.iter_mut().zip([land, sea]) {
                if level > 0.0 {
                    strengths.push(wave::to_db(level));
                }
            }
        }
    }
    strengths.iter_mut().for_each(|strengths| strengths.sort_by(f64::total_cmp));
    strengths
}

fn at_share(sorted: &[f64], share: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * share) as usize]
}

#[test]
fn the_ground_of_the_sample_is_seen_where_nothing_hides_it() {
    let (radar, sample) = (approach(), Sample::get());
    let site = sample.site(&radar, SENAKI);
    let map = ground(&radar, site, sample, 4);
    let (mut same, mut count) = (0, 0);
    for azimuth in (0..map.azimuths()).step_by(7) {
        for cell in (3..map.cells()).step_by(11) {
            // the walk of the crate `radar`, one cell of the terrain a step, on the rays that share the patch
            let rays = [0.25, 0.75].map(|part| ((azimuth as f64 + part) / map.azimuths() as f64 * std::f64::consts::TAU).sin_cos());
            let is_seen = rays.iter().any(|(sine, cosine)| {
                let at = |distance_m: f64| [sine * distance_m, cosine * distance_m];
                let slope = |distance_m: f64| (sample.height_m(at(distance_m)) - wave::drop_m(distance_m) - site.antenna_altitude_m) / distance_m;
                let distance_m = (cell as f64 + 0.5) * radar.cell_m;
                let steps = (distance_m / sample.cell_m) as usize;
                let skyline = (1..=steps).map(|step| slope(step as f64 * sample.cell_m)).fold(f64::NEG_INFINITY, f64::max);
                let tops_m = if sample.is_sea(at(distance_m)) { 0.5 } else { 6.0 };
                (skyline - slope(distance_m)) * distance_m < tops_m
            });
            count += 1;
            same += usize::from(is_seen == (map.patch(azimuth, cell) != Level::default()));
        }
    }
    assert!(same as f64 > 0.99 * f64::from(count), "{same} of {count}");
}

#[test]
fn land_and_sea_are_as_strong_as_the_study_found() {
    let [land, sea] = strengths_db(&on_sample(&approach(), SENAKI));
    assert!(sea.is_empty(), "from a mast of 25 m the sea ends before the coast");
    let (median_db, strong_db) = (at_share(&land, 0.5), at_share(&land, 0.99));
    println!("land: median {median_db:.1} dB, 1 % over {strong_db:.1} dB, {} patches", land.len());
    assert!((10.0..25.0).contains(&median_db) && (40.0..55.0).contains(&strong_db));
    let [_, sea] = strengths_db(&on_sample(&approach(), KOBULETI));
    println!("sea: median {:.1} dB, {} patches", at_share(&sea, 0.5), sea.len());
    assert!(sea.len() > 10_000 && at_share(&sea, 0.5) < median_db);
}

#[test]
fn over_an_even_sea_the_levels_follow_the_distance_and_the_wind() {
    let radar = approach();
    let site = Site { position: [5000.0, -3000.0], antenna_altitude_m: 25.0, pulse_level_db: pulse_level_db(&radar) };
    let terrain = Even { is_sea: true };
    let map = ground(&radar, site, &terrain, 4);
    // the mean over the circle, which the strong points leave alone, against that of one look
    for range_m in [5000.0, 12_000.0, 18_000.0] {
        let steps = 720;
        let mean = (0..steps).map(|step| map.level(f64::from(step) * 0.5, range_m).sea).sum::<f64>() / f64::from(steps);
        let of_look = Reflectivity::new(&radar, BREEZE).mean_level(site, &terrain, [5000.0, -3000.0 + range_m]);
        assert!(of_look.land == 0.0 && (wave::to_db(mean / of_look.sea)).abs() < 0.7, "{range_m} m: {} dB apart", wave::to_db(mean / of_look.sea));
    }
    // the horizon of a mast of 25 m is at 20.6 km
    assert!(map.level(90.0, 20_000.0).sea > 0.0 && map.level(90.0, 27_000.0) == Level::default());
    assert_eq!(Reflectivity::new(&radar, BREEZE).mean_level(site, &terrain, [5000.0, 20_000.0]), Level::default());
    let facing = |bearing_deg: f64| {
        let place = [5000.0 + 10_000.0 * bearing_deg.to_radians().sin(), -3000.0 + 10_000.0 * bearing_deg.to_radians().cos()];
        wave::to_db(Reflectivity::new(&radar, Wind { speed_mps: 7.0, from_deg: Some(270.0) }).mean_level(site, &terrain, place).sea)
    };
    assert!((facing(270.0) - facing(90.0) - 6.0).abs() < 0.01);
}

#[test]
fn a_radar_in_flight_receives_the_land_below_it() {
    let radar = Radar { is_airborne: true, tilt_deg: 0.0, beam_height_deg: 40.0, ..approach() };
    let site = Site { position: [0.0, 0.0], antenna_altitude_m: 9000.0, pulse_level_db: pulse_level_db(&radar) };
    let level_db = |distance_m: f64| wave::to_db(Reflectivity::new(&radar, BREEZE).mean_level(site, &Even { is_sea: false }, [distance_m, 0.0]).land);
    assert!(level_db(100_000.0) > level_db(200_000.0) + 5.0 && level_db(200_000.0) > level_db(380_000.0) + 5.0);
    assert!(level_db(420_000.0) < -200.0, "past the horizon");
}

#[test]
fn the_filters_take_what_their_formulas_say() {
    // measured on simulated pulses: 26.5 and 50.1 dB for 25 pulses in the beam
    let canceller = |delays: u32| {
        let radar = Radar { chain: wave::radar::Chain::Canceller { delays }, best_improvement_db: 80.0, ..approach() };
        let rate_hz = 25.0 / radar.dwell_s();
        improvement(&Radar { intervals: vec![wave::radar::Interval { pulses: 25, rate_hz }], ..radar })
    };
    assert!((canceller(1).land_db - 26.5).abs() < 0.2 && (canceller(2).land_db - 50.1).abs() < 0.2);
    assert!(canceller(2).sea_db < canceller(2).land_db);
    let of_approach = improvement(&approach());
    assert!((of_approach.land_db - (approach().best_improvement_db - 10.0)).abs() < 1e-9 && (30.0..38.0).contains(&of_approach.sea_db), "{of_approach:?}");
}

/// The radars of the table that have a map of the ground.
fn fixed() -> impl Iterator<Item = &'static Radar> {
    Radar::all().iter().filter(|radar| !radar.is_airborne)
}

#[test]
fn no_radar_of_the_table_drowns_in_false_plots_nor_takes_much_memory() {
    let sample = Sample::get();
    for (name, position) in [("Senaki", SENAKI), ("Kobuleti", KOBULETI)] {
        // by the sea, the approach radar alone: the others would add nothing but time
        for radar in fixed().filter(|radar| position == SENAKI || radar.shown_as == "approach radar") {
            let start = Instant::now();
            let map = ground(radar, sample.site(radar, position), sample, 4);
            let Improvement { land_db, sea_db } = map.improvement();
            println!(
                "{name:8} {:14} {:6} MHz {:4} NM: {:5.1} false plots a turn of {:4.1} s, threshold x{:.2}, {:.2} MB, {:4.0} ms, filters {land_db:.0} and {sea_db:.0} dB",
                radar.shown_as, radar.frequency_mhz, radar.instrumented_range_nm, map.expected_false_plots(), radar.turn_s, map.threshold_rise(),
                map.bytes() as f64 / 1e6, start.elapsed().as_secs_f64() * 1e3,
            );
            assert!(map.expected_false_plots() < 22.0 && map.bytes() < 8_000_000, "{}", radar.shown_as);
            assert!(radar.shown_as != "approach radar" || (5.0..21.0).contains(&map.expected_false_plots()), "{name}");
        }
    }
}

#[test]
fn the_plots_of_a_turn_are_as_many_as_expected_and_where_they_are_expected() {
    let map = on_sample(&approach(), SENAKI);
    let turns = 750;
    let counts: Vec<f64> = (0..turns).map(|turn| turn_of(&map, turn).len() as f64).collect();
    let mean = counts.iter().sum::<f64>() / turns as f64;
    let deviation = (counts.iter().map(|count| (count - mean).powi(2)).sum::<f64>() / turns as f64).sqrt();
    println!("expected {:.2}, drawn {mean:.2}, deviation {deviation:.2}", map.expected_false_plots());
    assert!((mean / map.expected_false_plots() - 1.0).abs() < 0.05 && (deviation / mean.sqrt() - 1.0).abs() < 0.15);

    // the density adds up to the same number, and plots fall where it says
    let (mut total, mut in_dense, mut expected_in_dense, step_m) = (0.0, 0.0, 0.0, 500.0);
    let threshold = 3.0 * mean / (std::f64::consts::PI * 111_000f64.powi(2));
    for east in -223..=223 {
        for north in -223..=223 {
            let expected = map.false_plots_per_m2([f64::from(east) * step_m, f64::from(north) * step_m]) * step_m * step_m;
            total += expected;
            expected_in_dense += if expected > threshold * step_m * step_m { expected } else { 0.0 };
        }
    }
    assert!((total / map.expected_false_plots() - 1.0).abs() < 0.03, "{total}");
    for turn in 0..turns {
        in_dense += turn_of(&map, turn).iter().filter(|plot| map.false_plots_per_m2(plot.position) > threshold).count() as f64 / turns as f64;
    }
    assert!((in_dense / expected_in_dense - 1.0).abs() < 0.05, "{in_dense} for {expected_in_dense}");
    assert_eq!(map.false_plots_per_m2([200_000.0, 0.0]), 0.0);
}

#[test]
fn the_same_turn_gives_the_same_plots_in_any_order_and_with_any_number_of_threads() {
    let (radar, sample) = (approach(), Sample::get());
    let site = sample.site(&radar, SENAKI);
    let (one, four) = (ground(&radar, site, sample, 1), ground(&radar, site, sample, 4));
    let first = turn_of(&one, 12);
    turn_of(&one, 3);
    assert!(!first.is_empty() && first == turn_of(&one, 12) && first == turn_of(&four, 12) && first != turn_of(&one, 13));
    assert!(first.is_sorted_by(|a, b| a.bearing_deg <= b.bearing_deg));
    for plot in &first {
        let [east_m, north_m] = plot.position;
        assert!((east_m.hypot(north_m) - plot.range_m).abs() < 1e-6 && plot.range_m < 60.0 * 1852.0 && plot.strength_db > 11.0);
    }
    let mut alone = Vec::new();
    one.false_plots(12, 5, &mut alone);
    let sector_deg = 360.0 / SECTORS as f64;
    let in_sector: Vec<FalsePlot> = first.iter().copied().filter(|plot| (plot.bearing_deg / sector_deg) as usize == 5).collect();
    assert_eq!(alone, in_sector);
    assert_eq!(format!("{:?}", one.level(200.0, 40_000.0)), format!("{:?}", four.level(200.0, 40_000.0)));
}

#[test]
#[ignore = "a measure, to run in release"]
fn speed_of_the_ground() {
    let sample = Sample::get();
    for radar in ["Approach", "1L13 EWR", "FPS-117", "Patriot str"].map(radar_of) {
        let site = sample.site(&radar, SENAKI);
        for threads in [1, 4] {
            let mut times_ms: Vec<f64> = (0..7)
                .map(|_| {
                    let start = Instant::now();
                    std::hint::black_box(ground(&radar, site, sample, threads));
                    start.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            times_ms.sort_by(f64::total_cmp);
            println!("{} MHz, {} NM, {threads} threads: {:.0} ms", radar.frequency_mhz, radar.instrumented_range_nm, times_ms[3]);
        }
        let plan = Plan::new(&radar, site, BREEZE, KEY);
        let sectors: Vec<_> = (0..SECTORS).map(|sector| plan.sector(sample, sector)).collect();
        let start = Instant::now();
        let map = Ground::new(plan, sectors);
        println!("  joining the sectors: {:.1} ms; {:.2} MB", start.elapsed().as_secs_f64() * 1e3, map.bytes() as f64 / 1e6);
        let start = Instant::now();
        let count: usize = (0..2000).map(|turn| turn_of(&map, turn).len()).sum();
        println!("  a turn of false plots: {:.1} us, {:.1} plots", start.elapsed().as_secs_f64() * 1e6 / 2000.0, count as f64 / 2000.0);
        let start = Instant::now();
        let sum: f64 = (0..200_000).map(|index| map.patch(index % map.azimuths(), index % map.cells()).land).sum();
        println!("  a patch: {:.0} ns ({sum:.0})", start.elapsed().as_secs_f64() * 1e9 / 200_000.0);
    }
}
