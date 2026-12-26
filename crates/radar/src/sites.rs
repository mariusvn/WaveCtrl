//! The radars of one side: which they are, and where their antennas stand.

use crate::detection::Antenna;
use crate::model::{RadarModel, radar_model};
use picture::chart::AirfieldRadar;
use picture::geometry::{MPS_PER_KNOT, distance_m};
use world::{Mount, Object, Recording, Side, State, Station, Terrain, World};

/// A radar aircraft turns its antenna on once it flies: slower than this it is on the ground, or on the deck of its ship.
const SLOWEST_FLIGHT_KT: f64 = 60.0;
/// Two flights closer than this are one: some samples jitter.
const SHORTEST_STOP_S: f64 = 20.0;

/// Radars declared by the program, then those of the recording that the table knows: on the ground first, airborne ones last.
pub fn stations(recording: &Recording, airfield_radars: &[AirfieldRadar], side: Side) -> Vec<Station> {
    let declared = airfield_radars.iter().map(|radar| Station {
        name: radar.name.clone(),
        kind: "Approach".into(),
        mount: Mount::Fixed { position: radar.position, mast_m: radar.mast_m },
        side,
    });
    let carriers = recording.objects.iter().filter(|object| object.side == Some(side));
    let mut carried: Vec<(&RadarModel, &Object)> = carriers.filter_map(|object| Some((radar_model(&object.kind)?, object))).collect();
    // stable: they stay in the order of the recording otherwise
    carried.sort_by_key(|(model, _)| model.is_airborne);
    declared.chain(carried.into_iter().map(|(model, object)| station_on(object, model, side))).collect()
}

pub(crate) fn station_on(carrier: &Object, model: &RadarModel, side: Side) -> Station {
    Station {
        // the callsign of one's own radar aircraft is known; a radar without a name is called by its kind
        name: if carrier.pilot.is_empty() { model.shown_as.clone() } else { carrier.pilot.clone() },
        kind: carrier.kind.clone(),
        mount: Mount::Object { id: carrier.id, mast_m: model.mast_m },
        side,
    }
}

/// The antenna of a station at a moment; none when it is not there yet, or not any more.
pub fn antenna_at(world: &World, station: &Station, time_s: f64) -> Option<Antenna> {
    match station.mount {
        Mount::Fixed { position, mast_m } => Some(Antenna { position, altitude_m: world.terrain.height_m(position) + mast_m, facing_deg: 0.0 }),
        Mount::Object { id, mast_m } => {
            let (carrier, model) = (world.recording.object(id)?, radar_model(&station.kind)?);
            if !is_during(&working_periods(model, carrier), time_s) {
                return None;
            }
            Some(carried_antenna(&world.terrain, model, mast_m, &carrier.state_at(time_s)?))
        }
    }
}

/// When a radar carried by an object works: from a second, included, to another, not included.
pub(crate) fn working_periods(model: &RadarModel, carrier: &Object) -> Vec<(f64, f64)> {
    let end_s = carrier.out_of_action_s().unwrap_or(f64::INFINITY);
    let mut periods: Vec<(f64, f64)> = Vec::new();
    if model.is_airborne {
        for pair in carrier.samples.windows(2) {
            let [from, to] = [pair[0], pair[1]];
            let speed_kt = distance_m(from.position, to.position) / (to.time_s - from.time_s) / MPS_PER_KNOT;
            if speed_kt < SLOWEST_FLIGHT_KT {
                continue;
            }
            match periods.last_mut().filter(|last| from.time_s - last.1 < SHORTEST_STOP_S) {
                Some(last) => last.1 = to.time_s,
                None => periods.push((from.time_s, to.time_s)),
            }
        }
        // it was flying when the recording last spoke of it
        if let (Some(last), Some(sample)) = (periods.last_mut(), carrier.samples.last())
            && last.1 == sample.time_s
        {
            last.1 = f64::INFINITY;
        }
    } else if let Some(first) = carrier.samples.first() {
        periods.push((first.time_s, f64::INFINITY));
    }
    periods.into_iter().map(|(from_s, to_s)| (from_s, to_s.min(end_s))).filter(|(from_s, to_s)| from_s < to_s).collect()
}

pub(crate) fn is_during(periods: &[(f64, f64)], time_s: f64) -> bool {
    periods.iter().any(|&(from_s, to_s)| (from_s..to_s).contains(&time_s))
}

pub(crate) fn carried_antenna(terrain: &Terrain, model: &RadarModel, mast_m: f64, state: &State) -> Antenna {
    // on the ground, our terrain and the simulator's may differ by some metres: the antenna never sinks into either
    let foot_m = if model.is_airborne { state.altitude_m } else { state.altitude_m.max(terrain.height_m(state.position)) };
    Antenna { position: state.position, altitude_m: foot_m + mast_m, facing_deg: state.heading_deg }
}

#[cfg(test)]
mod tests {
    use super::*;
    use world::Sample;

    fn carrier(places_m: &[(f64, f64)]) -> Object {
        let sample = |&(time_s, east_m): &(f64, f64)| Sample { time_s, position: [east_m, 0.0], altitude_m: 0.0, heading_deg: 90.0 };
        Object { samples: places_m.iter().map(sample).collect(), ..Object::default() }
    }

    #[test]
    fn a_radar_aircraft_works_in_flight_only() {
        let awacs = radar_model("E-3A").unwrap();
        // parked, then in flight, then landed and parked again
        let flight = carrier(&[(0.0, 0.0), (100.0, 10.0), (200.0, 15_000.0), (300.0, 30_000.0), (400.0, 30_200.0)]);
        assert_eq!(working_periods(awacs, &flight), [(100.0, 300.0)]);
        assert!(working_periods(awacs, &carrier(&[(0.0, 0.0), (900.0, 0.0)])).is_empty());
        // still in flight at the end of the recording
        assert_eq!(working_periods(awacs, &carrier(&[(0.0, 0.0), (100.0, 15_000.0)])), [(0.0, f64::INFINITY)]);
    }

    #[test]
    fn a_radar_stops_when_destroyed_not_when_its_wreck_is_gone() {
        let hit = |places_m: &[(f64, f64)]| Object { destroyed_s: Some(150.0), removed_s: Some(200.0), ..carrier(places_m) };
        assert_eq!(working_periods(radar_model("E-3A").unwrap(), &hit(&[(0.0, 0.0), (100.0, 15_000.0), (199.0, 30_000.0)])), [(0.0, 150.0)]);
        assert_eq!(working_periods(radar_model("55G6 EWR").unwrap(), &hit(&[(5.0, 0.0)])), [(5.0, 150.0)]);
    }
}
