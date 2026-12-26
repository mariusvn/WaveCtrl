//! Throwaway: writes every picture to compare two versions of the code.
use picture::chart::AirfieldRadar;
use picture::geometry::{METRES_PER_NM, MPS_PER_KNOT, distance_m, offset};
use radar::{Replay, stations};
use std::io::Write;
use std::sync::Arc;
use world::*;

fn sample() -> World {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/");
    let recording = feed::read(format!("{dir}senaki.acmi").as_ref()).unwrap().recording;
    let radar = |name: &str, nm: [f64; 2]| AirfieldRadar { name: name.into(), position: nm.map(|nm| nm * METRES_PER_NM), mast_m: 25.0 };
    let stations = stations(&recording, &[radar("Senaki", [0.0, 0.0]), radar("Kobuleti", [-8.306564, -18.6])], Side::Blue);
    let terrain = Terrain::parse(&std::fs::read(format!("{dir}senaki.terrain")).unwrap()).unwrap();
    World { recording, terrain, stations, airports: Vec::new() }
}

fn crowd() -> World {
    let aircraft = |index: u64| {
        let centre = offset([0.0, 0.0], index as f64 * 137.5, (index % 60) as f64 * METRES_PER_NM);
        let (radius_m, speed_mps) = (15_000.0, (250.0 + (index % 5) as f64 * 50.0) * MPS_PER_KNOT);
        let sample = |step: u32| {
            let time_s = step as f64 * 2.0;
            let angle_deg = (time_s * speed_mps / radius_m).to_degrees() + (index / 2 * 2) as f64 * 31.0;
            Sample::new(time_s, offset(centre, angle_deg, radius_m), 3000.0 + (index % 30) as f64 * 200.0, angle_deg + 90.0)
        };
        Object { id: ObjectId(index + 1), kind: "F-16C_50".into(), side: Some(Side::Blue), tags: vec!["Air".into()], squawks: vec![(0.0, (index % 2 == 0).then_some(4000 + index as u16))], samples: (0..=300).map(sample).collect(), ..Object::default() }
    };
    let station = |index: u32| Station { name: format!("R{index}"), kind: if index < 3 { "Approach" } else { "55G6 EWR" }.into(), mount: Mount::Fixed { position: offset([0.0, 0.0], index as f64 * 60.0, 25.0 * METRES_PER_NM), mast_m: 25.0 }, side: Side::Blue };
    World { recording: Recording { duration_s: 600.0, objects: (0..300).map(aircraft).collect(), ..Recording::default() }, terrain: sample().terrain, stations: (0..6).map(station).collect(), airports: Vec::new() }
}

#[test]
#[ignore = "throwaway"]
fn write_pictures() {
    let path = std::env::var("GOLDEN").unwrap();
    for (name, world) in [("sample", sample()), ("crowd", crowd())] {
        let mut file = std::io::BufWriter::new(std::fs::File::create(format!("{path}.{name}")).unwrap());
        let mut hidden = std::io::BufWriter::new(std::fs::File::create(format!("{path}.{name}.hidden")).unwrap());
        let end = world.recording.duration_s as u32;
        let mut replay = Replay::new(Arc::new(world), Side::Blue);
        for second in 0..=end {
            writeln!(file, "{:?}", replay.picture_at(second as f64)).unwrap();
            if second % 7 == 0 { writeln!(hidden, "{second} {:?}", replay.hidden()).unwrap(); }
        }
    }
}

#[test]
#[ignore = "throwaway"]
fn who_is_who() {
    let mut replay = Replay::new(Arc::new(sample()), Side::Blue);
    for time_s in [100.0, 253.0, 300.0, 600.0, 890.0] {
        let picture = replay.picture_at(time_s);
        println!("-- {time_s} s, {} tracks", picture.tracks.len());
        for track in &picture.tracks {
            let gap = |object: &&Object| object.state_at(time_s).map_or(f64::INFINITY, |state| distance_m(state.position, track.position));
            let nearest = replay.world().recording.objects.iter().filter(|object| object.is_aircraft()).min_by(|a, b| gap(a).total_cmp(&gap(b))).unwrap();
            println!("P{} {:?} former {:?} {:?} {} {} {:.0} m, {:.1} NM {:.0} deg, coasting {:?} alt {:?} seen_by {:?}", track.number, track.code, track.former_numbers, track.source, nearest.pilot, nearest.kind, gap(&nearest), distance_m([0.0, 0.0], track.position) / METRES_PER_NM, picture::geometry::bearing_deg([0.0, 0.0], track.position), track.coasting_s, track.altitude_ft, track.seen_by);
        }
    }
}

fn births(world: World, from_s: u32) {
    let end = world.recording.duration_s as u32;
    let mut replay = Replay::new(Arc::new(world), Side::Blue);
    let mut last: std::collections::BTreeMap<u32, picture::Track> = Default::default();
    for second in 0..=end {
        let time_s = second as f64;
        let picture = replay.picture_at(time_s);
        let near = |place: Flat| {
            let gap = |object: &&Object| object.state_at(time_s).map_or(f64::INFINITY, |state| distance_m(state.position, place));
            let objects = &replay.world().recording.objects;
            let nearest = objects.iter().filter(|object| object.is_aircraft()).min_by(|a, b| gap(a).total_cmp(&gap(b))).unwrap();
            format!("{} {} ({:?}) at {:.0} m, alt {:.0} m, sq {:?}", nearest.id.0, nearest.pilot, nearest.kind, gap(&nearest), nearest.state_at(time_s).map_or(0.0, |s| s.altitude_m), nearest.squawk_at(time_s))
        };
        let now: std::collections::BTreeMap<u32, picture::Track> = picture.tracks.iter().map(|track| (track.number, track.clone())).collect();
        if second >= from_s {
            for (number, track) in &now {
                if !last.contains_key(number) {
                    let others: Vec<String> = picture.tracks.iter().filter(|other| other.number != *number && distance_m(other.position, track.position) < 8000.0).map(|other| format!("P{} {:?} {:.0} m coasting {:?}", other.number, other.code, distance_m(other.position, track.position), other.coasting_s.map(|s| s as u32))).collect();
                    println!("{second} s: P{number} {:?} born near {} | {}", track.code, near(track.position), others.join(", "));
                }
                if track.coasting_s.is_some() && last.get(number).is_some_and(|l| l.coasting_s.is_none()) { println!("{second} s: P{number} {:?} coasts; {}", track.code, near(track.position)); }
                if track.coasting_s.is_none() && last.get(number).is_some_and(|l| l.coasting_s.is_some()) { println!("{second} s: P{number} {:?} is back; {}", track.code, near(track.position)); }
            }
            for number in last.keys().filter(|number| !now.contains_key(number)) {
                println!("{second} s: P{number} gone {:?}", now.values().find(|t| t.former_numbers.contains(number)).map(|t| t.number));
            }
        }
        last = now;
    }
}

#[test]
#[ignore = "throwaway"]
fn births_of_the_sample() {
    births(sample(), 12);
}
#[test]
#[ignore = "throwaway"]
fn births_of_the_crowd() {
    births(crowd(), 30);
}
#[test]
#[ignore = "throwaway"]
fn follow_one() {
    let var = |name: &str| std::env::var(name).unwrap().parse::<f64>().unwrap();
    let (pilot, from, to) = (std::env::var("PILOT").unwrap(), var("FROM"), var("TO"));
    let world = Arc::new(sample());
    let mut replay = Replay::new(world.clone(), Side::Blue);
    let object = world.recording.objects.iter().find(|o| o.pilot == pilot).unwrap();
    let mut t = from;
    while t <= to {
        let p = replay.picture_at(t);
        let s = object.state_at(t).unwrap();
        let near: Vec<String> = p.tracks.iter().filter(|k| k.code.is_none() && distance_m(k.position, s.position) < 9000.0).map(|k| format!("P{} {:.0},{:.0} m v {:.0},{:.0} by {:?} c {:?}", k.number, k.position[0]-s.position[0], k.position[1]-s.position[1], k.velocity_mps[0], k.velocity_mps[1], k.seen_by, k.coasting_s.map(|c| c as u32))).collect();
        println!("{t:.1} at {:.0},{:.0} v {:.0},{:.0}: {}", s.position[0], s.position[1], s.velocity_mps[0], s.velocity_mps[1], near.join(" | "));
        t += 0.8;
    }
}
