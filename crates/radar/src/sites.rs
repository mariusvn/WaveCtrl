//! The radars of one side: which they are, and where their antennas stand.

use crate::detection::Antenna;
use crate::model::{RadarModel, radar_model};
use picture::chart::AirfieldRadar;
use world::{Mount, Object, Recording, Side, State, Station, Terrain, World};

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
    let carried = carried.into_iter().map(|(model, object)| Station {
        // the callsign of one's own radar aircraft is known; a radar without a name is called by its kind
        name: if object.pilot.is_empty() { model.shown_as.clone() } else { object.pilot.clone() },
        kind: object.kind.clone(),
        mount: Mount::Object { id: object.id, mast_m: model.mast_m },
        side,
    });
    declared.chain(carried).collect()
}

/// The antenna of a station at a moment; none when it is not there yet, or not any more.
pub fn antenna_at(world: &World, station: &Station, time_s: f64) -> Option<Antenna> {
    match station.mount {
        Mount::Fixed { position, mast_m } => Some(Antenna { position, altitude_m: world.terrain.height_m(position) + mast_m }),
        Mount::Object { id, mast_m } => {
            let state = world.recording.object(id)?.state_at(time_s)?;
            Some(carried_antenna(&world.terrain, radar_model(&station.kind)?, mast_m, &state))
        }
    }
}

pub(crate) fn carried_antenna(terrain: &Terrain, model: &RadarModel, mast_m: f64, state: &State) -> Antenna {
    // on the ground, our terrain and the simulator's may differ by some metres: the antenna never sinks into either
    let foot_m = if model.is_airborne { state.altitude_m } else { state.altitude_m.max(terrain.height_m(state.position)) };
    Antenna { position: state.position, altitude_m: foot_m + mast_m }
}
