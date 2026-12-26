//! `cargo test --release -p radar --test speed -- --ignored --nocapture`

use picture::geometry::{METRES_PER_NM, MPS_PER_KNOT, offset};
use radar::Replay;
use std::sync::Arc;
use std::time::Instant;
use world::{Mount, Object, ObjectId, Recording, Sample, Side, Station, Terrain, World};

const DURATION_S: f64 = 3600.0;

/// Aircraft on circles all over the terrain of the sample.
fn aircraft(index: u64) -> Object {
    let centre = offset([0.0, 0.0], index as f64 * 137.5, (index % 60) as f64 * METRES_PER_NM);
    let (radius_m, speed_mps) = (15_000.0, (250.0 + (index % 5) as f64 * 50.0) * MPS_PER_KNOT);
    let sample = |step: u32| {
        let time_s = step as f64 * 2.0;
        let angle_deg = (time_s * speed_mps / radius_m).to_degrees() + index as f64 * 31.0;
        Sample { time_s, position: offset(centre, angle_deg, radius_m), altitude_m: 3000.0 + (index % 30) as f64 * 200.0, heading_deg: (angle_deg + 90.0).rem_euclid(360.0) }
    };
    let samples = (0..=(DURATION_S / 2.0) as u32).map(sample).collect();
    Object { id: ObjectId(index + 1), kind: "F-16C_50".into(), side: Some(Side::Blue), tags: vec!["Air".into()], squawks: vec![(0.0, (index % 2 == 0).then_some(4000 + index as u16))], samples, ..Object::default() }
}

/// Of all the threads of this program, ended or not; none where the system does not say it.
fn processor_s() -> Option<f64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    // after the name, which may hold spaces: the 12th and 13th fields, in hundredths of a second
    let fields: Vec<&str> = stat.rsplit(')').next()?.split_whitespace().collect();
    Some((fields.get(11)?.parse::<f64>().ok()? + fields.get(12)?.parse::<f64>().ok()?) / 100.0)
}

#[test]
#[ignore = "a measure of speed, for a release build"]
fn an_hour_of_a_hundred_aircraft_and_six_radars() {
    let terrain = Terrain::parse(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/senaki.terrain")).unwrap()).unwrap();
    let station = |index: u32| {
        let position = offset([0.0, 0.0], index as f64 * 60.0, 25.0 * METRES_PER_NM);
        Station { name: format!("R{index}"), kind: if index < 3 { "Approach" } else { "55G6 EWR" }.into(), mount: Mount::Fixed { position, mast_m: 25.0 }, side: Side::Blue }
    };
    let recording = Recording { duration_s: DURATION_S, objects: (0..100).map(aircraft).collect(), ..Recording::default() };
    let world = Arc::new(World { recording, terrain, stations: (0..6).map(station).collect(), airports: Vec::new() });
    let mut replay = Replay::new(world.clone(), Side::Blue);
    for thread_count in [1, 4] {
        replay = Replay::new(world.clone(), Side::Blue).on_threads(thread_count);
        let (start, processor_before_s) = (Instant::now(), processor_s());
        while !replay.prepare(std::time::Duration::from_millis(15)) {}
        let of_processor_s = processor_s().zip(processor_before_s).map_or(f64::NAN, |(after, before)| after - before);
        println!("the hour on {thread_count} threads: {:.2} s, {of_processor_s:.2} s of processor", start.elapsed().as_secs_f64());
    }
    for time_s in [3599.0, 12.0, 1829.0, 1861.5] {
        let start = Instant::now();
        let picture = replay.picture_at(time_s);
        println!("jump to {time_s} s, {} tracks: {:.1} ms", picture.tracks.len(), start.elapsed().as_secs_f64() * 1e3);
    }
}
