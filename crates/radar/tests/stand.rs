//! Radars that stand on the ground of the sample, or move over it.

use picture::geometry::{METRES_PER_NM, distance_m};
use radar::{Antenna, Posting, Stand, postings, prepare};
use std::sync::Arc;
use std::time::Instant;
use wave::Radar;
use wave::ground::{Level, SECTORS, Wind};
use wave::radar::radars_of;
use world::{Flat, Mount, Object, ObjectId, Recording, Sample, Terrain, World};

const SENAKI: Flat = [0.0, 0.0];
const KOBULETI: Flat = [-8.306_564 * METRES_PER_NM, -18.6 * METRES_PER_NM];
/// Such as that of the approach radar: the true one comes from the reference of each radar.
const PULSE_LEVEL_DB: f64 = 208.0;

/// The sample with the sea of its chart.
fn terrain() -> Terrain {
    let chart: picture::Chart = ron::from_str(include_str!("../../app/data/georgia.ron")).unwrap();
    Terrain::parse(include_bytes!("../../../samples/senaki.terrain")).unwrap().with_sea(&chart.from_nautical().sea)
}

fn approach() -> &'static Radar {
    radars_of("Approach").next().unwrap()
}

fn on_ground(radar: &'static Radar, position: Flat, terrain: &Terrain) -> Arc<Stand> {
    let place = Antenna { position, altitude_m: terrain.height_m(position) + radar.mast_m, facing_deg: 0.0 };
    Stand::shared(radar, place, false, terrain, Wind::default(), PULSE_LEVEL_DB)
}

#[test]
fn the_sample_has_the_sea_of_its_chart_and_not_that_of_its_heights() {
    let terrain = terrain();
    let at_zero = |place: Flat| terrain.height_m(place) == 0.0;
    // off the coast, then the airfields, at height 0 as the sea
    for place in [[-40.0, 0.0], [-20.0, -20.0], [-60.0, 40.0]].map(|place| place.map(|nm| nm * METRES_PER_NM)) {
        assert!(terrain.is_sea(place) && at_zero(place), "{place:?}");
    }
    for place in [SENAKI, KOBULETI] {
        assert!(!terrain.is_sea(place) && at_zero(place), "{place:?}");
    }
    // the Caucasus, north of Senaki
    assert!(terrain.slope_deg([30_000.0, 90_000.0]) > 3.0 && terrain.slope_deg(SENAKI) < 0.5);
}

#[test]
fn a_radar_by_the_sea_hears_it_and_one_inland_hears_the_mountains_alone() {
    let terrain = terrain();
    let sum_of = |position: Flat| {
        let stand = on_ground(approach(), position, &terrain);
        let ground = stand.ground().unwrap();
        println!("{:.1} false plots a turn", ground.expected_false_plots());
        assert!((5.0..21.0).contains(&ground.expected_false_plots()));
        let places = (0..360).flat_map(|bearing| (3..100).map(move |km| (f64::from(bearing), f64::from(km) * 1000.0)));
        places.map(|(bearing_deg, range_m)| ground.level(bearing_deg, range_m)).fold(Level::default(), |sum, level| Level { land: sum.land + level.land, sea: sum.sea + level.sea })
    };
    let (inland, coast) = (sum_of(SENAKI), sum_of(KOBULETI));
    assert!(inland.land > 0.0 && inland.sea == 0.0 && coast.land > 0.0 && coast.sea > 0.0, "{inland:?} {coast:?}");
}

#[test]
fn everybody_who_asks_for_a_stand_gets_the_same_and_its_ground_is_made_once() {
    let terrain = terrain();
    let first = on_ground(approach(), [0.0, 4000.0], &terrain);
    let second = std::thread::scope(|scope| scope.spawn(|| on_ground(approach(), [0.0, 4000.0], &terrain.clone())).join().unwrap());
    assert!(Arc::ptr_eq(&first, &second) && std::ptr::eq(first.ground().unwrap(), second.ground().unwrap()));
    // another place, another terrain, another radar
    let others = [on_ground(approach(), [0.0, 4001.0], &terrain), on_ground(approach(), [0.0, 4000.0], &self::terrain()), on_ground(radars_of("Dog Ear radar").next().unwrap(), [0.0, 4000.0], &terrain)];
    assert!(others.iter().all(|other| !Arc::ptr_eq(&first, other)));
    // made again when nobody held it any more, it is the same ground
    let of_turn = |stand: &Stand| {
        let mut plots = Vec::new();
        (0..SECTORS).for_each(|sector| stand.false_plots(7, sector, &mut plots));
        plots
    };
    let plots = of_turn(&first);
    let level = format!("{:?}", first.level(first.antenna.unwrap(), [9000.0, 9000.0]));
    drop((first, second));
    let again = on_ground(approach(), [0.0, 4000.0], &terrain);
    prepare(std::slice::from_ref(&again));
    assert!(!plots.is_empty() && of_turn(&again) == plots && format!("{:?}", again.level(again.antenna.unwrap(), [9000.0, 9000.0])) == level);
}

/// A carrier that is at these places at these seconds.
fn carrier(tags: &[&str], places: &[(f64, f64)]) -> World {
    let samples = places.iter().map(|&(time_s, east_m)| Sample::new(time_s, [east_m, 0.0], 0.0, 90.0)).collect();
    let object = Object { id: ObjectId(1), tags: tags.iter().map(|tag| tag.to_string()).collect(), samples, ..Object::default() };
    World { recording: Recording { objects: vec![object], ..Recording::default() }, terrain: terrain(), stations: Vec::new(), airports: Vec::new() }
}

fn postings_of(world: &World, kind: &str) -> Vec<Posting> {
    postings(world, Mount::Object { id: ObjectId(1), mast_m: 0.0 }, radars_of(kind).next().unwrap(), Wind::default(), PULSE_LEVEL_DB)
}

/// From, to, and where it stands, if it does.
fn told(postings: &[Posting]) -> Vec<(f64, f64, Option<f64>)> {
    postings.iter().map(|posting| (posting.from_s, posting.to_s, posting.stand.antenna.map(|antenna| antenna.position[0]))).collect()
}

const ALWAYS: f64 = f64::INFINITY;

#[test]
fn a_radar_on_the_ground_stands_until_it_drives_away_and_again_once_it_has_stopped() {
    let still = carrier(&["Ground"], &[(5.0, 100.0)]);
    assert_eq!(told(&postings_of(&still, "Kub 1S91 str")), [(5.0, ALWAYS, Some(100.0))]);
    let wavering = carrier(&["Ground"], &[(5.0, 100.0), (50.0, 104.0), (90.0, 97.0)]);
    assert_eq!(told(&postings_of(&wavering, "Kub 1S91 str")), [(5.0, ALWAYS, Some(100.0))]);
    // 10 m/s from 200 s to 400 s, then nothing more
    let mut places = vec![(0.0, 0.0), (200.0, 0.0)];
    places.extend((1..=40).map(|step| (200.0 + f64::from(step) * 5.0, f64::from(step) * 50.0)));
    let driven = told(&postings_of(&carrier(&["Ground"], &places), "Kub 1S91 str"));
    assert_eq!(driven, [(0.0, 202.5, Some(0.0)), (202.5, 460.0, None), (460.0, ALWAYS, Some(2000.0))]);
}

#[test]
fn what_flies_or_sails_has_no_ground_of_its_own() {
    let sailing: Vec<(f64, f64)> = (0..100).map(|step| (f64::from(step) * 10.0, f64::from(step) * 100.0)).collect();
    let ship = carrier(&["Sea"], &sailing);
    let under_way = postings_of(&ship, "Stennis");
    // it may have dropped its anchor where the recording ends
    assert_eq!(told(&under_way), [(0.0, 1050.0, None), (1050.0, ALWAYS, Some(9900.0))]);
    let parked = carrier(&["Air"], &[(0.0, 0.0), (500.0, 0.0)]);
    assert_eq!(told(&postings_of(&parked, "E-3A")), [(0.0, ALWAYS, None)]);

    let stand = &postings_of(&parked, "E-3A")[0].stand;
    let mut plots = Vec::new();
    stand.false_plots(1, 0, &mut plots);
    assert!(stand.ground().is_none() && plots.is_empty() && stand.false_plots_per_m2([1000.0, 0.0]) == 0.0);
    // but it hears the plain and the sea below it
    let antenna = Antenna { position: SENAKI, altitude_m: 9000.0, facing_deg: 0.0 };
    let (plain, sea) = (stand.level(antenna, [10_000.0, 0.0]), stand.level(antenna, [-100_000.0, 0.0]));
    assert!(plain.land > 0.0 && plain.sea == 0.0 && sea.land == 0.0 && sea.sea > 0.0, "{plain:?} {sea:?}");
}

#[test]
fn a_mission_followed_live_and_its_recording_say_the_same_of_each_second() {
    let mut places = vec![(0.0, 0.0), (100.0, 0.0)];
    places.extend((1..=30).map(|step| (100.0 + f64::from(step), f64::from(step) * 8.0)));
    places.extend([(400.0, 240.0), (401.0, 270.0), (402.0, 300.0)]);
    let whole = postings_of(&carrier(&["Ground"], &places), "Kub 1S91 str");
    let at = |postings: &[Posting], time_s: f64| {
        postings.iter().find(|posting| (posting.from_s..posting.to_s).contains(&time_s)).map(|posting| posting.stand.antenna.map(|antenna| antenna.position))
    };
    for known in 2..places.len() {
        let live = postings_of(&carrier(&["Ground"], &places[..known]), "Kub 1S91 str");
        for time_s in (0..=places[known - 1].0 as u32).map(f64::from) {
            assert_eq!(at(&live, time_s), at(&whole, time_s), "at {time_s} s, with {known} samples");
        }
    }
}

#[test]
fn over_a_ground_that_nobody_described_nothing_comes_back() {
    let stand = on_ground(approach(), SENAKI, &Terrain::flat());
    assert!(stand.ground().is_none() && stand.level(stand.antenna.unwrap(), [9000.0, 0.0]) == Level::default());
}

#[test]
#[ignore = "a measure, to run in release"]
fn speed_of_ten_grounds() {
    let start = Instant::now();
    let terrain = terrain();
    println!("terrain and its sea: {:.1} ms", start.elapsed().as_secs_f64() * 1e3);
    let start = Instant::now();
    terrain.slope_deg(SENAKI);
    println!("its slopes: {:.1} ms", start.elapsed().as_secs_f64() * 1e3);
    let kinds = ["Approach", "Approach", "55G6 EWR", "1L13 EWR", "FPS-117", "S-300PS 64H6E sr", "SA-11 Buk SR 9S18M1", "Hawk sr", "Patriot str", "Dog Ear radar"];
    let mut times_ms = Vec::new();
    for round in 0..7 {
        let of_kind = |(index, kind): (usize, &&str)| on_ground(radars_of(kind).next().unwrap(), [f64::from(index as u32) * 1500.0, f64::from(round) * 10.0], &terrain);
        let stands: Vec<Arc<Stand>> = kinds.iter().enumerate().map(of_kind).collect();
        let start = Instant::now();
        prepare(&stands);
        times_ms.push(start.elapsed().as_secs_f64() * 1e3);
        assert!(stands.iter().all(|stand| distance_m(stand.antenna.unwrap().position, SENAKI) < 20_000.0 && stand.ground().is_some()));
    }
    times_ms.sort_by(f64::total_cmp);
    println!("ten grounds together: {:.0} ms, the best {:.0}", times_ms[3], times_ms[0]);
}
