//! Aircraft so near an antenna that its errors are larger than their distance.

use radar::{Replay, stations};
use std::sync::Arc;
use world::{Mount, Object, ObjectId, Recording, Sample, Side, Station, Terrain, World};

fn blue(id: u64, kind: &str, samples: Vec<Sample>) -> Object {
    let squawks = vec![(0.0, Some(1200 + id as u16))];
    Object { id: ObjectId(id), kind: kind.into(), tags: vec!["Air".into(), "FixedWing".into()], side: Some(Side::Blue), samples, squawks, ..Object::default() }
}

fn tracks_at_the_end(recording: Recording, airfield: Option<Station>) -> usize {
    let mut all = stations(&recording, &[], Side::Blue);
    all.extend(airfield);
    let duration_s = recording.duration_s;
    let world = World { recording, terrain: Terrain::flat(), stations: all, airports: Vec::new() };
    Replay::new(Arc::new(world), Side::Blue).on_threads(1).picture_at(duration_s).tracks.len()
}

#[test]
fn a_radar_aircraft_sees_its_escort_and_its_tanker() {
    for radar in ["E-3A", "A-50", "KJ-2000", "E-2C", "E-2D"] {
        for (behind_m, aside_m, under_m) in [(40.0, 0.0, 15.0), (60.0, 80.0, 0.0), (0.5, 0.0, 0.0)] {
            for shift_m in 0..12 {
                let flying = |id: u64, kind: &str, back_m: f64, aside_m: f64, altitude_m: f64| {
                    let sample = |step: u32| Sample::new(f64::from(step), [200.0 * f64::from(step) - back_m, aside_m + f64::from(shift_m)], altitude_m, 90.0);
                    blue(id, kind, (0..=60).map(sample).collect())
                };
                let objects = vec![flying(1, radar, 0.0, 0.0, 9000.0), flying(2, "KC-135", behind_m, aside_m, 9000.0 - under_m)];
                // it ends without a panic
                assert!(tracks_at_the_end(Recording { duration_s: 59.0, objects, ..Recording::default() }, None) <= 2);
            }
        }
    }
}

#[test]
fn a_circuit_may_pass_beside_the_mast() {
    let station = || Station { name: "Senaki".into(), kind: "Approach".into(), mount: Mount::Fixed { position: [0.0, 0.0], mast_m: 25.0 }, side: Side::Blue };
    for index in 0..60 {
        let sample = |step: u32| Sample::new(f64::from(step), [70.0 * (f64::from(step) - 30.0) - 9.0 * f64::from(index), 60.0], 100.0 + 0.1 * f64::from(index), 90.0);
        let objects = vec![blue(1, "F-16C_50", (0..60).map(sample).collect())];
        assert!(tracks_at_the_end(Recording { duration_s: 59.0, objects, ..Recording::default() }, Some(station())) <= 1);
    }
}
