//! Same pictures whatever computes them: one thread or eight, played or jumped to, a recording or a mission that grows.

use picture::Picture;
use picture::geometry::{METRES_PER_NM, MPS_PER_KNOT, distance_m, offset};
use radar::{Answer, Detector, Look, OurModel, Replay};
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::{Mount, Object, ObjectId, Recording, Sample, Side, Station, Terrain, World};

/// On circles, two by two: the wingman is near enough to be one echo with its leader now and then.
fn aircraft(index: u64, duration_s: f64, samples_per_s: f64) -> Object {
    let (pair, rank) = (index / 2, index % 2);
    let centre = offset([0.0, 0.0], pair as f64 * 137.5, (pair % 40) as f64 * METRES_PER_NM);
    let (radius_m, speed_mps) = (9000.0 + rank as f64 * 200.0, (250.0 + (pair % 5) as f64 * 50.0) * MPS_PER_KNOT);
    let sample = |step: u32| {
        let time_s = step as f64 / samples_per_s;
        let angle_deg = (time_s * speed_mps / 9000.0).to_degrees() + pair as f64 * 31.0;
        Sample::new(time_s, offset(centre, angle_deg, radius_m), 3000.0 + pair as f64 * 100.0, angle_deg + 90.0)
    };
    Object {
        id: ObjectId(index + 1),
        kind: "MiG-29S".into(),
        tags: vec!["Air".into()],
        squawks: vec![(0.0, index.is_multiple_of(3).then_some(4000 + index as u16))],
        samples: (0..=(duration_s * samples_per_s) as u32).map(sample).collect(),
        ..Object::default()
    }
}

fn world(aircraft_count: u64, duration_s: f64, samples_per_s: f64) -> World {
    let station = |index: u32| {
        let position = offset([0.0, 0.0], index as f64 * 90.0, 20.0 * METRES_PER_NM);
        Station { name: format!("R{index}"), kind: ["Approach", "55G6 EWR"][index as usize % 2].into(), mount: Mount::Fixed { position, mast_m: 25.0 }, side: Side::Blue }
    };
    let objects = (0..aircraft_count).map(|index| aircraft(index, duration_s, samples_per_s)).collect();
    World { recording: Recording { duration_s, objects, ..Recording::default() }, terrain: Terrain::flat(), stations: (0..4).map(station).collect(), airports: Vec::new() }
}

#[test]
fn one_thread_and_eight_give_the_same_pictures() {
    let world = Arc::new(world(40, 200.0, 0.5));
    let replay = |thread_count: usize| Replay::new(world.clone(), Side::Blue).on_threads(thread_count);
    let mut alone = replay(1);
    let played: Vec<Arc<Picture>> = (0..=200).map(|second| alone.picture_at(second as f64)).collect();
    assert!(played[100].tracks.len() > 10, "{}", played[100].tracks.len());
    let (mut played_by_eight, mut jumped, mut prepared) = (replay(8), replay(8), replay(8));
    while !prepared.prepare(Duration::from_millis(3)) {}
    for (second, picture) in played.iter().enumerate() {
        assert_eq!(&played_by_eight.picture_at(second as f64), picture, "played, at {second} s");
    }
    for second in [199, 31, 33, 7, 150, 149, 60, 61, 59] {
        assert_eq!(jumped.picture_at(second as f64), played[second], "jumped, at {second} s");
        assert_eq!(prepared.picture_at(second as f64), played[second], "prepared, at {second} s");
        assert_eq!(alone.picture_at(second as f64), played[second], "alone, back at {second} s");
    }
}

#[test]
fn a_far_moment_is_reached_little_by_little() {
    let world = Arc::new(world(20, 200.0, 0.5));
    let mut replay = Replay::new(world.clone(), Side::Blue).on_threads(2);
    replay.picture_at(5.0);
    assert!(replay.is_near(30.0) && !replay.is_near(190.0) && replay.prepared_s() == 0.0);
    while !replay.is_near(190.0) {
        replay.prepare(Duration::from_millis(3));
    }
    assert!(replay.prepared_s() >= 150.0 && replay.is_near(12.0));
    assert_eq!(replay.picture_at(190.0), Replay::new(world, Side::Blue).picture_at(190.0));
}

/// What came of the recording between two moments, as a mission gives it.
fn piece(whole: &Recording, from_s: f64, to_s: f64) -> Recording {
    let of = |object: &Object| {
        let samples: Vec<Sample> = object.samples.iter().copied().filter(|sample| sample.time_s > from_s && sample.time_s <= to_s).collect();
        let squawks = object.squawks.iter().copied().filter(|&(code_s, _)| code_s > from_s && code_s <= to_s).collect();
        (!samples.is_empty()).then(|| Object { samples, squawks, ..object.clone() })
    };
    Recording { duration_s: to_s, objects: whole.objects.iter().filter_map(of).collect(), ..Recording::default() }
}

/// A mission known until `known_s`, and the function that makes it grow to another moment.
fn mission(whole: &World, known_s: f64, thread_count: usize) -> Replay {
    let recording = piece(&whole.recording, f64::NEG_INFINITY, known_s);
    let known = World { recording, terrain: whole.terrain.clone(), stations: whole.stations.clone(), airports: Vec::new() };
    Replay::of_mission(Arc::new(known), Side::Blue, known_s - 2.0).on_threads(thread_count)
}

#[test]
fn a_mission_gives_the_pictures_of_its_recording_on_any_number_of_threads() {
    let whole = world(20, 150.0, 1.0);
    let mut expected = Replay::new(Arc::new(whole.clone()), Side::Blue).on_threads(1);
    for (thread_count, batch_s) in [(1, 1.0), (8, 1.0), (8, 7.0)] {
        let mut known_s = 3.0;
        let mut replay = mission(&whole, known_s, thread_count);
        while known_s + batch_s <= 150.0 {
            replay.grow(piece(&whole.recording, known_s, known_s + batch_s), known_s + batch_s - 2.0);
            known_s += batch_s;
            let now_s = replay.end_s();
            assert_eq!(replay.picture_at(now_s), expected.picture_at(now_s), "{thread_count} threads, at {now_s} s");
            if known_s as u32 % 21 == 0 {
                let past_s = (now_s - 41.3).max(0.0);
                assert_eq!(replay.picture_at(past_s), expected.picture_at(past_s), "{thread_count} threads, back at {past_s} s");
                replay.prepare(Duration::from_millis(1));
            }
        }
    }
}

/// The past of a mission loses most of its samples after a quarter of an hour: what was computed of it before does not come back.
#[test]
fn the_past_of_a_mission_is_the_same_whether_it_was_looked_at_before_or_not() {
    const PAST_S: f64 = 47.0;
    let whole = world(12, 1100.0, 5.0);
    let mut looked_at = mission(&whole, 1000.0, 4);
    let mut left_alone = mission(&whole, 1000.0, 1);
    // copies are made on the way in both, and the past is seen in one
    assert_eq!(looked_at.picture_at(950.0), left_alone.picture_at(950.0));
    let before = looked_at.picture_at(PAST_S);
    let sample_count = |replay: &Replay| replay.world().recording.objects[0].samples.len();
    let count_before = sample_count(&looked_at);
    for replay in [&mut looked_at, &mut left_alone] {
        replay.grow(piece(&whole.recording, 1000.0, 1100.0), 1098.0);
        replay.picture_at(1000.0);
    }
    assert!(sample_count(&looked_at) < count_before);
    let after = looked_at.picture_at(PAST_S);
    assert_eq!(after, left_alone.picture_at(PAST_S));
    // chance does not depend on the samples left, and what they lost is small
    assert_eq!(after.tracks.len(), before.tracks.len());
    for (track, former) in after.tracks.iter().zip(&before.tracks) {
        assert_eq!((track.number, track.code), (former.number, former.code));
        // an attitude read between fewer samples moves the echo by less than a symbol
        let moved_m = distance_m(track.position, former.position);
        assert!(moved_m < 120.0, "{moved_m} m: {track:?} instead of {former:?}");
    }
}

/// As slow as a detection that would weigh every pulse.
struct Slow;

impl Detector for Slow {
    fn examine(&self, look: &Look) -> Answer {
        std::thread::sleep(Duration::from_millis(2));
        OurModel.examine(look)
    }
}

#[test]
fn preparing_stops_when_its_time_is_over() {
    // the first copy, after 30 s, takes some 800 looks
    let mut replay = Replay::with_detector(Arc::new(world(40, 200.0, 0.5)), Side::Blue, Box::new(Slow)).on_threads(2);
    let start = Instant::now();
    assert!(!replay.prepare(Duration::from_millis(10)));
    assert!(start.elapsed() < Duration::from_millis(400), "{:?}", start.elapsed());
}
