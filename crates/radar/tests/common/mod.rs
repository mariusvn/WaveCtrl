//! The hour whose speed is measured.

use picture::geometry::{METRES_PER_NM, MPS_PER_KNOT, offset};
use world::{Mount, Object, ObjectId, Recording, Sample, Side, Station, Terrain, World};

const DURATION_S: f64 = 3600.0;

/// Aircraft on circles all over the terrain of the sample.
fn aircraft(index: u64) -> Object {
    let centre = offset([0.0, 0.0], index as f64 * 137.5, (index % 60) as f64 * METRES_PER_NM);
    let (radius_m, speed_mps) = (15_000.0, (250.0 + (index % 5) as f64 * 50.0) * MPS_PER_KNOT);
    let sample = |step: u32| {
        let time_s = step as f64 * 2.0;
        let angle_deg = (time_s * speed_mps / radius_m).to_degrees() + index as f64 * 31.0;
        Sample::new(time_s, offset(centre, angle_deg, radius_m), 3000.0 + (index % 30) as f64 * 200.0, angle_deg + 90.0)
    };
    let samples = (0..=(DURATION_S / 2.0) as u32).map(sample).collect();
    Object { id: ObjectId(index + 1), kind: "F-16C_50".into(), side: Some(Side::Blue), tags: vec!["Air".into()], squawks: vec![(0.0, (index % 2 == 0).then_some(4000 + index as u16))], samples, ..Object::default() }
}

/// A hundred aircraft and six radars over the terrain of the sample.
pub fn hour() -> World {
    let terrain = Terrain::parse(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/senaki.terrain")).unwrap()).unwrap();
    let station = |index: u32| {
        let position = offset([0.0, 0.0], index as f64 * 60.0, 25.0 * METRES_PER_NM);
        Station { name: format!("R{index}"), kind: if index < 3 { "Approach" } else { "55G6 EWR" }.into(), mount: Mount::Fixed { position, mast_m: 25.0 }, side: Side::Blue }
    };
    let recording = Recording { duration_s: DURATION_S, objects: (0..100).map(aircraft).collect(), ..Recording::default() };
    World { recording, terrain, stations: (0..6).map(station).collect(), airports: Vec::new() }
}
