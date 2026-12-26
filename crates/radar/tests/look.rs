use picture::geometry::*;
use radar::*;
use std::sync::Arc;
use world::*;
fn sample() -> World {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/");
    let terrain = Terrain::parse(&std::fs::read(format!("{dir}senaki.terrain")).unwrap()).unwrap();
    let recording = feed::parse(&std::fs::read(format!("{dir}senaki.acmi")).unwrap()).unwrap().recording;
    let radar = |name: &str, position| picture::chart::AirfieldRadar { name: name.into(), position, mast_m: 25.0 };
    let stations = stations(&recording, &[radar("Senaki", [0.0, 0.0]), radar("Kobuleti", [-15383.756528, -34447.2])], Side::Blue);
    World { recording, terrain, stations, airports: Vec::new() }
}
#[test]
#[ignore]
fn look() {
    let world = Arc::new(sample());
    let start = std::time::Instant::now();
    let mut replay = Replay::new(world.clone(), Side::Blue);
    println!("new {:?}", start.elapsed());
    for t in [20.0, 60.0, 300.0, 600.0, 900.0] {
        let start = std::time::Instant::now();
        let picture = replay.picture_at(t);
        println!("== {t}: {} tracks, {:?}", picture.tracks.len(), start.elapsed());
        let mut used = vec![];
        for o in world.recording.objects.iter().filter(|o| o.is_aircraft()) {
            let Some(s) = o.state_at(t) else { continue };
            let near = picture.tracks.iter().min_by(|a, b| distance_m(a.position, s.position).total_cmp(&distance_m(b.position, s.position)));
            let Some(tr) = near else { continue };
            let d = distance_m(tr.position, s.position);
            if d < 3000.0 { used.push(tr.number); }
            println!("  {:14} {:14} {}", o.pilot, o.kind, if d < 3000.0 { format!("P{} {:4.0} m off, code {:?} friend {} alt {:?}/{:.0} v {:.0}/{:.0} by {:?} coast {:?}", tr.number, d, tr.code, tr.is_friend, tr.altitude_ft.map(|a| a.round()), s.altitude_m / METRES_PER_FOOT, tr.speed_kt(), s.velocity_mps[0].hypot(s.velocity_mps[1]) / MPS_PER_KNOT, tr.seen_by, tr.coasting_s) } else { "-- not shown".into() });
        }
        for tr in picture.tracks.iter().filter(|t| !used.contains(&t.number)) { println!("  FALSE P{} at {:?} {:.0} kt code {:?} by {:?} coasting {:?}", tr.number, tr.position.map(|m| (m / 1852.0).round()), tr.speed_kt(), tr.code, tr.seen_by, tr.coasting_s); }
        for h in replay.hidden() { println!("  hidden {} for {:.0} s", h.kind, h.unseen_for_s); for (n, r) in h.by_radar { println!("      {n}: {r:?}"); } }
    }
}
