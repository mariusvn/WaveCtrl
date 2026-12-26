//! `cargo test --release -p radar --test speed -- --ignored --nocapture`

mod common;

use radar::Replay;
use std::sync::Arc;
use std::time::Instant;
use world::Side;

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
    let world = Arc::new(common::hour());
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
