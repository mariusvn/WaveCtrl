//! Small worlds made for one question each, over a flat sea.

use picture::RadarStatus;
use picture::geometry::{METRES_PER_NM, MPS_PER_KNOT};
use radar::{Answer, Detector, Look, Reason, Replay, coverage, lowest_visible, sight_profile};
use std::sync::Arc;
use world::{Flat, Mount, Object, ObjectId, Recording, Sample, Side, Station, Terrain, World};

const LENGTH_S: usize = 240;

/// One sample a second along a path.
fn aircraft(id: u64, squawk: Option<u16>, position_at: impl Fn(f64) -> Flat) -> Object {
    let samples = (0..=LENGTH_S).map(|second| second as f64);
    let samples = samples.map(|time_s| Sample { time_s, position: position_at(time_s), altitude_m: 5000.0, heading_deg: 90.0 }).collect();
    Object { id: ObjectId(id), kind: "MiG-29S".into(), tags: vec!["Air".into(), "FixedWing".into()], squawks: vec![(0.0, squawk)], samples, ..Object::default() }
}

fn world_of(objects: Vec<Object>) -> Arc<World> {
    let mount = Mount::Fixed { position: [0.0, 0.0], mast_m: 25.0 };
    let station = Station { name: "Test".into(), kind: "Approach".into(), mount, side: Side::Blue };
    let recording = Recording { duration_s: LENGTH_S as f64, objects, ..Recording::default() };
    Arc::new(World { recording, terrain: Terrain::flat(), stations: vec![station], airports: Vec::new() })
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

/// A pilot who speaks from their parking must not light up the one who lands beside them.
#[test]
fn a_voice_belongs_to_the_aircraft_that_the_radars_see() {
    let ours = |id: u64, squawk: Option<u16>, speed_mps: f64, altitude_m: f64| {
        let mut object = aircraft(id, squawk, |time_s| [20_000.0 + speed_mps * time_s, 0.0]);
        object.side = Some(Side::Blue);
        object.samples.iter_mut().for_each(|sample| sample.altitude_m = altitude_m);
        object
    };
    let mut replay = Replay::new(world_of(vec![ours(1, Some(77), 0.0, 2.0), ours(2, Some(4201), 70.0, 300.0), ours(3, None, 0.0, 2.0)]), Side::Blue);
    // the one who flies goes over the others
    let picture = replay.picture_at(30.0);
    assert_eq!(picture.tracks.len(), 1);
    let voices = [1, 2, 3, 9].map(|id| replay.track_of(ObjectId(id), &picture));
    assert_eq!(voices, [None, Some(picture.tracks[0].number), None, None]);
}

/// Sees everything until it is told to stop: DCS's own detection will answer through the same trait.
struct Until(f64);

impl Detector for Until {
    fn examine(&self, look: &Look) -> Answer {
        let is_seen = look.time_s < self.0;
        Answer { echo: if is_seen { Ok(()) } else { Err(Reason::AboveBeam) }, has_answered: is_seen && look.squawk().is_some() }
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

    // a beam without edges: only the terrain counts here
    let radar = |echo_range_m: f64| RadarStatus { antenna_altitude_m: 25.0, echo_range_m, ceiling_m: f64::INFINITY, blind_cone_deg: 90.0, lowest_elevation_deg: -90.0, ..RadarStatus::default() };
    let reach_east_m = |altitude_m: f64| coverage(&terrain, &radar(100_000.0), altitude_m, 4).reach_m[1];
    assert_eq!(reach_east_m(1500.0), 49_000.0);
    // a pilot above the line of sight at 80 km is seen there, one just under it is not
    assert!(reach_east_m(sight.lowest_visible_m + 10.0) >= 80_000.0);
    assert!(reach_east_m(sight.lowest_visible_m - 10.0) < 80_000.0);
    assert_eq!(coverage(&terrain, &radar(60.0 * METRES_PER_NM), 5000.0, 720).reach_m.len(), 720);
}

/// Along the runway at 350 kt, a break of 3.5 g to the left at `break_s`, over the middle of the map, slowing to 250 kt, then back downwind.
/// One sample a second.
fn overhead_break(break_s: f64, squawk: Option<u16>) -> Object {
    const STEP_S: f64 = 0.05;
    let (mut heading_deg, mut speed_mps, mut position) = (90.0f64, 350.0 * MPS_PER_KNOT, [-350.0 * MPS_PER_KNOT * break_s, 0.0]);
    let mut samples = Vec::new();
    for step in 0..=(LENGTH_S as f64 / STEP_S) as usize {
        if step % 20 == 0 {
            samples.push(Sample { time_s: step as f64 * STEP_S, position, altitude_m: 470.0, heading_deg: heading_deg.rem_euclid(360.0) });
        }
        if step as f64 * STEP_S >= break_s && heading_deg > -90.0 {
            // level, the load beyond 1 g turns the aircraft
            let turn_deg = (9.81 * (3.5f64 * 3.5 - 1.0).sqrt() / speed_mps).to_degrees() * STEP_S;
            heading_deg = (heading_deg - turn_deg).max(-90.0);
            speed_mps = (speed_mps - 100.0 * MPS_PER_KNOT * turn_deg / 180.0).max(250.0 * MPS_PER_KNOT);
        }
        let (sine, cosine) = heading_deg.to_radians().sin_cos();
        position = [position[0] + sine * speed_mps * STEP_S, position[1] + cosine * speed_mps * STEP_S];
    }
    Object { id: ObjectId(1), kind: "FA-18C_hornet".into(), tags: vec!["Air".into(), "FixedWing".into()], squawks: squawk.map(|code| (0.0, Some(code))).into_iter().collect(), samples, ..Object::default() }
}

#[test]
fn one_track_through_a_break_with_or_without_a_transponder() {
    let radar = |name: &str, position: Flat| Station { name: name.into(), kind: "Approach".into(), mount: Mount::Fixed { position, mast_m: 25.0 }, side: Side::Blue };
    // one beside the runway and one 20 NM away, then the far one alone
    let (near, far) = (radar("Near", [0.0, 600.0]), radar("Far", [15_000.0, 34_000.0]));
    for stations in [vec![near, far.clone()], vec![far]] {
        // the beams come at any moment of the turn
        for (squawk, sixth) in [Some(4256), None].into_iter().flat_map(|squawk| (0..6).map(move |sixth| (squawk, sixth))) {
            let aircraft = overhead_break(100.0 + sixth as f64 * 0.8, squawk);
            let recording = Recording { duration_s: LENGTH_S as f64, objects: vec![aircraft.clone()], ..Recording::default() };
            let mut replay = Replay::new(Arc::new(World { recording, terrain: Terrain::flat(), stations: stations.clone(), airports: Vec::new() }), Side::Blue);
            let what = format!("{} radars, code {squawk:?}, break {sixth}/6 of a turn later", stations.len());
            for second in 60..=160 {
                let time_s = second as f64;
                let picture = replay.picture_at(time_s);
                assert_eq!(picture.tracks.iter().map(|track| (track.number, track.code)).collect::<Vec<_>>(), [(4001, squawk)], "{what}, at {time_s} s");
                let (shown, place) = (picture.tracks[0].position, aircraft.state_at(time_s).unwrap().position);
                let error_m = (shown[0] - place[0]).hypot(shown[1] - place[1]);
                // it goes straight on until the beam comes back; across the beam its echo is even missed once
                assert!(error_m < if squawk.is_some() { 1400.0 } else { 2700.0 }, "{what}, at {time_s} s: {error_m:.0} m");
            }
        }
    }
}
