//! The ground around a radar, on the sample and on even ground.

mod support;

use std::time::Instant;
use support::{Even, Sample, approach, pulse_level_db, radar_of};
use wave::Radar;
use wave::ground::{FalsePlot, Ground, Improvement, Level, Plan, Reflectivity, SECTORS, Site, Terrain, Wind, improvement, near_gain};
use wave::path;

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
fn the_ground_of_the_sample_is_seen_where_nothing_hides_its_tops() {
    let (radar, sample) = (approach(), Sample::get());
    // strong enough for the map to keep the last of the tops, 43 dB under the ground that carries them
    let site = Site { pulse_level_db: 80.0 + pulse_level_db(&radar), ..sample.site(&radar, SENAKI) };
    let map = ground(&radar, site, sample, 4);
    // range cells share their mean by lengths of some 200 m, and the ground is read in the middle of each, on rays half a degree apart
    let cells_a_step = (200.0 / radar.cell_m).round() as usize;
    let step_m = cells_a_step as f64 * radar.cell_m;
    let ray_count = (360.0 / map.azimuths() as f64 / 0.5).ceil();
    let [mut open_count, mut tops_count, mut hidden_count] = [0; 3];
    for azimuth in (0..map.azimuths()).step_by(7) {
        let bearing_rad = |ray: usize| (azimuth as f64 + (ray as f64 + 0.5) / ray_count) / map.azimuths() as f64 * std::f64::consts::TAU;
        let mut rays: Vec<_> = (0..ray_count as usize).map(|ray| (bearing_rad(ray).sin_cos(), f64::NEG_INFINITY)).collect();
        for step in 0..map.cells() / cells_a_step {
            let distance_m = (step as f64 + 0.5) * step_m;
            // how deep the ground is in the shadow, in heights of what stands on it: the ray that sees the most decides
            let mut hidden_tops = f64::INFINITY;
            for ((sine, cosine), skyline) in &mut rays {
                let place = [*sine * distance_m, *cosine * distance_m];
                let slope = (sample.height_m(place) - wave::drop_m(distance_m) - site.antenna_altitude_m) / distance_m;
                let tops_m = if sample.is_sea(place) { 0.5 } else { 6.0 };
                hidden_tops = hidden_tops.min((*skyline - slope).max(0.0) * distance_m / tops_m);
                *skyline = skyline.max(slope);
            }
            let is_seen = map.patch(azimuth, step * cells_a_step) != Level::default();
            assert_eq!(is_seen, hidden_tops < 5.0, "azimuth {azimuth}, {distance_m} m: {hidden_tops} heights of its tops in the shadow");
            *(if hidden_tops == 0.0 { &mut open_count } else if is_seen { &mut tops_count } else { &mut hidden_count }) += 1;
        }
    }
    println!("{open_count} in sight, {tops_count} by their tops alone, {hidden_count} hidden");
    assert!(open_count > 1000 && tops_count > 1000 && hidden_count > 1000);
}

/// Past the horizon of a mast of 25 m, at 11.1 NM, the land everywhere at the height of the sea shows its tops alone, fewer and fewer.
#[test]
fn over_even_land_the_echoes_fade_past_the_horizon_as_diffraction_does() {
    let radar = approach();
    let site = Site { position: [0.0, 0.0], antenna_altitude_m: 25.0, pulse_level_db: 40.0 + pulse_level_db(&radar) };
    let map = ground(&radar, site, &Even { is_sea: false }, 4);
    // mean over a ring one mile wide, without what the receiver turns down near the antenna
    let level_db = |mile: u32| {
        let ranges_m = (0..32).map(|part| (f64::from(mile) - 0.5 + (f64::from(part) + 0.5) / 32.0) * 1852.0);
        let of_range = |range_m: f64| (0..120).map(|step| map.level(f64::from(step) * 3.0, range_m).land).sum::<f64>() / near_gain(&radar, range_m);
        wave::to_db(ranges_m.map(of_range).sum::<f64>() / (32.0 * 120.0))
    };
    // both ways, over tops of 3 m in the mean whose number falls by e each 3 m: the high ones are few, the low ones in a deeper shadow
    let radio = path::Wave { length_m: radar.wavelength_m(), polarisation: radar.polarisation };
    let diffracted_db = |mile: u32| {
        let mut walk = path::Walk::new(&path::Grid::SEA, [0.0, 0.0], 25.0, [0.0, f64::from(mile) * 1852.0]);
        let of_height = |height_m: f64, walk: &mut path::Walk| (-height_m / 3.0).exp() * wave::from_db(2.0 * walk.strength(height_m, radio, |_| 0.0).strength_db);
        wave::to_db((1..=30).map(|height_m| of_height(f64::from(height_m), &mut walk)).sum::<f64>())
    };
    let mut before_db = level_db(11);
    let at_horizon_db = before_db;
    for mile in 12..=22 {
        let now_db = level_db(mile);
        // the smaller patch and the longer way are not the shadow
        let shadow_db = now_db - at_horizon_db + 30.0 * (f64::from(mile) / 11.0).log10();
        let expected_db = diffracted_db(mile) - diffracted_db(11);
        println!("{mile} NM: {:5.1} dB under the last mile, {shadow_db:5.1} dB lost to the shadow, {expected_db:5.1} by diffraction", before_db - now_db);
        // the law alone takes 6.1 dB in the last mile, the distance 0.6
        assert!((0.0..7.0).contains(&(before_db - now_db)), "a step of {} dB before {mile} NM", before_db - now_db);
        // the wave is already weaker where it grazes the horizon, and some tops are higher than this law has them
        assert!((0.0..11.0).contains(&(shadow_db - expected_db)), "at {mile} NM: {shadow_db} dB for {expected_db}");
        before_db = now_db;
    }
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
