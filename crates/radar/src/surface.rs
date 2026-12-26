//! The surface radars: each airport that the side holds watches its own ground, and what flies just over it. No other radar sees an
//! aircraft that stands or taxies.

use picture::geometry::{METRES_PER_NM, MPS_PER_KNOT, distance_m};
use picture::surface::{TRAIL_LENGTH, TRAIL_STEP_S, Target};
use world::{Airport, Object, Side, State, World};

const REACH_M: f64 = 2.5 * METRES_PER_NM;
/// From the height of the airport: some slope, and the chart rounds it.
const ABOVE_M: f64 = 60.0;
const TRAIL_GAP_M: f64 = 3.0;

/// Length and span in metres, by the beginning of the DCS type; the first one that fits.
const SIZES: [(&str, f64, f64); 45] = [
    ("F-16", 15.0, 10.0),
    ("FA-18", 17.1, 12.3),
    ("F-15", 19.4, 13.0),
    ("F-14", 19.1, 19.5),
    ("F-4", 19.2, 11.7),
    ("F-5", 14.5, 8.1),
    ("F-86", 11.4, 11.3),
    ("F-117", 20.1, 13.2),
    ("A-10", 16.3, 17.5),
    ("AV8B", 14.1, 9.2),
    ("M-2000", 14.4, 9.1),
    ("Mirage", 15.3, 8.4),
    ("AJS37", 16.4, 10.6),
    ("JF-17", 14.9, 9.4),
    ("J-11", 21.9, 14.7),
    ("MiG-15", 10.1, 10.1),
    ("MiG-19", 12.5, 9.0),
    ("MiG-21", 15.8, 7.2),
    ("MiG-23", 16.7, 14.0),
    ("MiG-25", 23.8, 14.0),
    ("MiG-27", 17.1, 14.0),
    ("MiG-29", 17.3, 11.4),
    ("MiG-31", 22.7, 13.5),
    ("Su-17", 19.0, 13.7),
    ("Su-24", 22.6, 17.6),
    ("Su-25", 15.5, 14.4),
    ("Su-", 21.9, 14.7),
    ("Tornado", 16.7, 13.9),
    ("C-101", 12.5, 10.6),
    ("L-39", 12.1, 9.5),
    ("B-1", 44.5, 41.8),
    ("B-52", 48.5, 56.4),
    ("Tu-22", 42.5, 34.3),
    ("Tu-", 49.0, 51.0),
    ("C-130", 29.8, 40.4),
    ("C-17", 53.0, 51.7),
    ("KC-", 41.5, 39.9),
    ("KC130", 29.8, 40.4),
    ("E-3", 46.6, 44.4),
    ("E-2", 17.6, 24.6),
    ("A-50", 46.6, 50.5),
    ("IL-", 46.6, 50.5),
    ("An-", 23.8, 29.2),
    ("CH-", 30.2, 18.3),
    ("Mi-26", 40.0, 32.0),
];

fn size_m(aircraft: &Object) -> [f64; 2] {
    let known = SIZES.iter().find(|(kind, ..)| aircraft.kind.starts_with(kind));
    // of a rotorcraft, the rotor is as wide as the body is long
    known.map_or(if aircraft.is_rotorcraft() { [17.0, 15.0] } else { [16.0, 11.0] }, |&(_, length_m, span_m)| [length_m, span_m])
}

fn is_at(airport: &Airport, place: world::Flat, altitude_m: f64) -> bool {
    (altitude_m - airport.elevation_m).abs() < ABOVE_M && distance_m(place, airport.position) < REACH_M
}

/// Which airports the side holds: those where its aircraft were the first to stand. Where nobody ever did, whoever is there now.
fn is_held(airport: &Airport, side: Side, present: &[(&Object, State)], aircraft: &[&Object], time_s: f64) -> bool {
    let began_there = aircraft.iter().filter_map(|object| {
        let first = object.samples.first().filter(|first| first.time_s <= time_s && is_at(airport, first.position, first.altitude_m))?;
        Some((first.time_s, object.side))
    });
    match began_there.min_by(|a, b| a.0.total_cmp(&b.0).then((a.1 != Some(side)).cmp(&(b.1 != Some(side))))) {
        Some((_, holder)) => holder == Some(side),
        None => present.iter().any(|(object, state)| object.side == Some(side) && is_at(airport, state.position, state.altitude_m)),
    }
}

/// What the surface radars of the side show at a moment.
pub(crate) fn targets(world: &World, side: Side, aircraft: &[&Object], time_s: f64) -> Vec<Target> {
    let states = aircraft.iter().filter_map(|&object| Some((object, object.state_at(time_s)?)));
    // nobody else is worth asking about
    let low: Vec<(&Object, State)> = states.filter(|(_, state)| world.airports.iter().any(|airport| is_at(airport, state.position, state.altitude_m))).collect();
    let is_busy = |airport: &&Airport| low.iter().any(|(_, state)| is_at(airport, state.position, state.altitude_m));
    let held: Vec<&Airport> = world.airports.iter().filter(is_busy).filter(|airport| is_held(airport, side, &low, aircraft, time_s)).collect();
    let seen = low.iter().filter(|(_, state)| held.iter().any(|airport| is_at(airport, state.position, state.altitude_m)));
    let mut targets: Vec<Target> = seen
        .map(|(object, state)| {
            let [length_m, span_m] = size_m(object);
            let speed_kt = state.velocity_mps[0].hypot(state.velocity_mps[1]) / MPS_PER_KNOT;
            let former = (1..=TRAIL_LENGTH).map_while(|step| object.state_at(time_s - step as f64 * TRAIL_STEP_S).map(|state| state.position));
            let mut trail: Vec<world::Flat> = former.collect();
            // where it stands still, dots would lie under it
            let mut last = state.position;
            trail.retain(|&place| {
                let has_moved = distance_m(last, place) > TRAIL_GAP_M;
                last = if has_moved { place } else { last };
                has_moved
            });
            Target { trail, position: state.position, heading_deg: state.heading_deg, length_m, span_m, speed_kt, code: object.squawk_at(time_s) }
        })
        .collect();
    // the order of the recording is that of the simulator's identifiers
    targets.sort_by(|a, b| a.position[0].total_cmp(&b.position[0]).then(a.position[1].total_cmp(&b.position[1])));
    targets
}

#[cfg(test)]
mod tests {
    use super::*;
    use world::{Recording, Sample, Terrain};

    fn aircraft(side: Side, from_s: f64, east_m: f64, altitude_m: f64) -> Object {
        let sample = |time_s: f64, east_m: f64| Sample { time_s, position: [east_m, 0.0], altitude_m, heading_deg: 90.0 };
        Object { kind: "F-16C_50".into(), side: Some(side), samples: vec![sample(from_s, east_m), sample(from_s + 100.0, east_m + 500.0)], ..Object::default() }
    }

    fn seen_at(time_s: f64, objects: &[Object]) -> Vec<f64> {
        let airports = [0.0, 50_000.0].map(|east_m| Airport { position: [east_m, 0.0], elevation_m: 100.0 }).to_vec();
        let world = World { recording: Recording::default(), terrain: Terrain::flat(), stations: Vec::new(), airports };
        targets(&world, Side::Blue, &objects.iter().collect::<Vec<_>>(), time_s).iter().map(|target| target.position[0]).collect()
    }

    #[test]
    fn a_side_watches_the_ground_of_its_own_airports_only() {
        let (ours, theirs) = (aircraft(Side::Blue, 0.0, 0.0, 105.0), aircraft(Side::Red, 0.0, 50_000.0, 105.0));
        let (flying, elsewhere) = (aircraft(Side::Blue, 0.0, 10.0, 800.0), aircraft(Side::Blue, 0.0, 25_000.0, 105.0));
        let all = [ours, theirs, flying, elsewhere];
        assert_eq!(seen_at(50.0, &all), [250.0]);
        // whoever comes to it is seen, and coming to theirs does not make it ours
        let (guest, lost) = (aircraft(Side::Red, 200.0, 1000.0, 105.0), aircraft(Side::Blue, 200.0, 50_100.0, 105.0));
        assert_eq!(seen_at(200.0, &[all[0].clone(), all[1].clone(), guest, lost]), [500.0, 1000.0]);
    }

    #[test]
    fn it_knows_shape_speed_and_code_and_nothing_else() {
        let world = World { recording: Recording::default(), terrain: Terrain::flat(), stations: Vec::new(), airports: vec![Airport { position: [0.0, 0.0], elevation_m: 100.0 }] };
        let object = Object { squawks: vec![(10.0, Some(4201))], ..aircraft(Side::Blue, 0.0, 0.0, 100.0) };
        let at = |time_s| targets(&world, Side::Blue, &[&object], time_s).remove(0);
        assert_eq!((at(5.0).code, at(20.0).code), (None, Some(4201)));
        assert!((at(20.0).speed_kt - 5.0 / MPS_PER_KNOT).abs() < 1e-6 && at(20.0).length_m == 15.0 && at(20.0).heading_deg == 90.0);
        assert_eq!(at(10.0).trail.iter().map(|place| place[0].round()).collect::<Vec<_>>(), [30.0, 10.0]);
    }
}
