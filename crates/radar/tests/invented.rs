//! Small worlds made for one question each, over a flat sea.

use picture::geometry::METRES_PER_NM;
use radar::{Answer, Detector, Look, Reason, Replay, coverage, lowest_visible, sight_profile};
use std::sync::Arc;
use world::{Flat, Mount, Object, ObjectId, Recording, Sample, Side, Station, Terrain, World};

const LENGTH_S: usize = 240;

/// One sample a second along a path.
fn aircraft(id: u64, squawk: Option<u16>, position_at: impl Fn(f64) -> Flat) -> Object {
    let samples = (0..=LENGTH_S).map(|second| second as f64);
    let samples = samples.map(|time_s| Sample { time_s, position: position_at(time_s), altitude_m: 5000.0, heading_deg: 90.0 }).collect();
    Object { id: ObjectId(id), kind: "MiG-29S".into(), tags: vec!["Air".into(), "FixedWing".into()], squawk, samples, ..Object::default() }
}

fn world_of(objects: Vec<Object>) -> Arc<World> {
    let mount = Mount::Fixed { position: [0.0, 0.0], mast_m: 25.0 };
    let station = Station { name: "Test".into(), kind: "Approach".into(), mount, side: Side::Blue };
    let recording = Recording { duration_s: LENGTH_S as f64, objects, ..Recording::default() };
    Arc::new(World { recording, terrain: Terrain::flat(), stations: vec![station] })
}

#[test]
fn a_tight_pair_is_one_echo_until_it_splits() {
    let leader = |time_s: f64| [30_000.0 + 150.0 * time_s, 0.0];
    // 100 m behind, then slower from 120 s on
    let wingman = move |time_s: f64| [leader(time_s)[0] - 100.0 - 40.0 * (time_s - 120.0).max(0.0), 0.0];
    let mut replay = Replay::new(world_of(vec![aircraft(1, None, leader), aircraft(2, None, wingman)]), Side::Blue);
    for time_s in [20.0, 60.0, 119.0] {
        assert_eq!(replay.picture_at(time_s).tracks.len(), 1, "at {time_s} s");
    }
    let split = replay.picture_at(200.0);
    assert_eq!(split.tracks.iter().map(|track| track.number).collect::<Vec<_>>(), [4001, 4002]);
    assert!(split.tracks.iter().all(|track| track.code.is_none() && track.altitude_ft.is_none() && track.coasting_s.is_none()));
}

/// Sees everything until it is told to stop: DCS's own detection will answer through the same trait.
struct Until(f64);

impl Detector for Until {
    fn examine(&self, look: &Look) -> Answer {
        let is_seen = look.time_s < self.0;
        Answer { echo: if is_seen { Ok(()) } else { Err(Reason::AboveBeam) }, has_answered: is_seen && look.aircraft.squawk.is_some() }
    }
}

#[test]
fn a_track_that_nobody_refreshes_coasts_then_is_lost() {
    let path = |time_s: f64| [30_000.0 + 200.0 * time_s, 10_000.0];
    let world = world_of(vec![aircraft(1, Some(4201), path)]);
    let mut replay = Replay::with_detector(world, Side::Blue, Box::new(Until(100.0)));

    let seen = replay.picture_at(99.0);
    assert_eq!((seen.tracks[0].coasting_s, seen.tracks[0].seen_by.as_slice()), (None, [0usize].as_slice()));
    assert_eq!((seen.tracks[0].history.len(), seen.radars[0].contacts), (6, 1));

    let coasting = replay.picture_at(125.0);
    let track = &coasting.tracks[0];
    assert!(track.coasting_s.is_some_and(|coasting_s| (25.0..30.0).contains(&coasting_s)), "{track:?}");
    assert!((track.position[0] - path(125.0)[0]).abs() < 800.0, "it goes on as it went: {track:?}");
    assert_eq!((track.number, track.code, track.seen_by.len()), (4001, Some(4201), 0));
    // an altitude lives half a minute without news
    assert_eq!(replay.picture_at(135.0).tracks[0].altitude_ft, None);
    assert!(replay.picture_at(161.0).tracks.is_empty());
    assert_eq!(replay.hidden()[0].reason, Reason::AboveBeam);
}

/// A strip of cells of 1 km, 100 km long: a wall 2,000 m high stands 50 km east of the origin.
fn walled() -> Terrain {
    let (columns, rows) = (101u32, 3u32);
    let mut bytes = b"WCTERR01".to_vec();
    bytes.extend(columns.to_le_bytes());
    bytes.extend(rows.to_le_bytes());
    for value in [0.0f64, -1000.0, 1000.0] {
        bytes.extend(value.to_le_bytes());
    }
    for _ in 0..rows {
        let heights_m = (0..columns).map(|column| if column == 50 { 2000i16 } else { 0 });
        bytes.extend(heights_m.flat_map(i16::to_le_bytes));
    }
    Terrain::parse(&bytes).unwrap()
}

#[test]
fn the_profile_and_the_coverage_agree_with_the_line_of_sight() {
    let terrain = walled();
    let target = [80_000.0, 0.0];
    let sight = lowest_visible(&terrain, [0.0, 0.0], 25.0, target);
    let ridge = sight.ridge.unwrap();
    assert_eq!((ridge.distance_m, ridge.ground_m, ridge.is_horizon()), (50_000.0, 2000.0, false));
    let profile = sight_profile(&terrain, [0.0, 0.0], 25.0, target);
    assert_eq!(profile.last().unwrap().line_m, sight.lowest_visible_m);
    assert!(profile.iter().all(|point| point.line_m >= point.ground_m));

    let reach_east_m = |altitude_m: f64| coverage(&terrain, [0.0, 0.0], 25.0, altitude_m, 100_000.0, 4)[1];
    assert_eq!(reach_east_m(1500.0), 49_000.0);
    // a pilot above the line of sight at 80 km is seen there, one just under it is not
    assert!(reach_east_m(sight.lowest_visible_m + 10.0) >= 80_000.0);
    assert!(reach_east_m(sight.lowest_visible_m - 10.0) < 80_000.0);
    assert_eq!(coverage(&terrain, [0.0, 0.0], 25.0, 5000.0, 60.0 * METRES_PER_NM, 720).len(), 720);
}
