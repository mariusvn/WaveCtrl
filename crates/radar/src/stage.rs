//! The world, the radars of the side and the aircraft that they look at: what never changes during a replay, but for what a mission adds.

use crate::detection::{Antenna, Look};
use crate::model::{RadarModel, Reason, radar_model, radar_models};
use crate::plot::mix;
use crate::scan::Beams;
use crate::sites::{carried_antenna, is_during, station_on, working_periods};
use crate::stand::{Moorings, Posting, Stand, postings_after, prepare, prepare_aside};
use picture::{RadarState, RadarStatus};
use std::sync::Arc;
use wave::body::{Body, body_of};
use wave::chance;
use wave::ground::Wind;
use world::{Mount, Object, ObjectId, Recording, Side, State, Station, World};

/// Of what is drawn from the key of a stand: where the beam was at second 0.
const PHASE: u64 = 9;

pub(crate) struct Site {
    pub station: Station,
    pub model: &'static RadarModel,
    /// Index of the object that carries it; none for a radar declared by the program.
    pub carrier: Option<usize>,
    /// When it works: from a second to another.
    pub periods: Vec<(f64, f64)>,
    /// Of a radar that never moves.
    pub fixed_antenna: Option<Antenna>,
    pub beams: Beams,
    /// Where it stands, one after the other.
    pub postings: Vec<Posting>,
    /// Of its carrier until the samples that were thinned.
    moorings: Option<Moorings>,
}

pub(crate) struct Flyer {
    pub id: ObjectId,
    /// Index in the recording.
    pub object: usize,
    pub body: Body,
    /// See `Look::entropy`.
    pub entropy: u64,
}

/// What never changes during a replay, but for what a mission adds to it.
pub(crate) struct Stage {
    pub world: Arc<World>,
    pub side: Side,
    pub sites: Vec<Site>,
    pub models: Vec<&'static RadarModel>,
    pub flyers: Vec<Flyer>,
}

/// Radars do not turn together, and none depends on which others there are or on when they came: a mission and its recording do not know
/// them in the same order.
fn beams_of(model: &RadarModel, postings: &[Posting]) -> Beams {
    let phase = postings.first().map_or(0.0, |first| chance::uniform(chance::key(&[first.stand.key, PHASE])));
    Beams::new(model.scan, model.turn_s, 360.0 * phase)
}

impl Site {
    pub fn new(world: &World, station: Station, model: &'static RadarModel, carrier: Option<usize>) -> Site {
        let (periods, fixed_antenna) = match carrier {
            Some(index) => (working_periods(model, &world.recording.objects[index]), None),
            None => (vec![(f64::NEG_INFINITY, f64::INFINITY)], crate::sites::antenna_at(world, &station, 0.0)),
        };
        let postings = postings_of(world, &station, model, None);
        let beams = beams_of(model, &postings);
        Site { station, model, carrier, periods, fixed_antenna, beams, postings, moorings: None }
    }

    pub fn antenna_at(&self, world: &World, time_s: f64) -> Option<Antenna> {
        let Some(carrier) = self.carrier.map(|index| &world.recording.objects[index]) else { return self.fixed_antenna };
        if !is_during(&self.periods, time_s) {
            return None;
        }
        let Mount::Object { mast_m, .. } = self.station.mount else { return None };
        Some(carried_antenna(&world.terrain, self.model, mast_m, &carrier.state_at(time_s)?))
    }

    /// The last one goes on: a radar is still somewhere once it is lost.
    pub fn stand_at(&self, time_s: f64) -> &Arc<Stand> {
        let index = self.postings.partition_point(|posting| posting.from_s <= time_s).saturating_sub(1);
        &self.postings[index].stand
    }

    /// Where it works before that moment: a ship under way will only be at anchor after the end of what is known of it.
    fn stands_until(&self, end_s: f64) -> impl Iterator<Item = &Arc<Stand>> {
        let is_used = move |posting: &&Posting| {
            let works = |&(from_s, to_s): &(f64, f64)| from_s < posting.to_s && posting.from_s < to_s && from_s <= end_s;
            posting.from_s <= end_s && self.periods.iter().any(works)
        };
        self.postings.iter().filter(is_used).map(|posting| &posting.stand)
    }
}

fn postings_of(world: &World, station: &Station, model: &RadarModel, moorings: Option<&Moorings>) -> Vec<Posting> {
    let postings = postings_after(moorings, world, station.mount, model.radar, Wind::default(), None);
    if !postings.is_empty() {
        return postings;
    }
    // a carrier that was announced and never placed: it does not work either
    let nowhere = Antenna { position: [0.0, 0.0], altitude_m: 0.0, facing_deg: 0.0 };
    let stand = Stand::shared_at_level(model.radar, nowhere, true, &world.terrain, Wind::default(), None);
    vec![Posting { from_s: f64::NEG_INFINITY, to_s: f64::INFINITY, stand }]
}

impl Stage {
    pub fn new(world: Arc<World>, side: Side) -> Stage {
        let objects = &world.recording.objects;
        let mut sites = Vec::new();
        for station in world.stations.iter().filter(|station| station.side == side) {
            let carrier = match station.mount {
                Mount::Fixed { .. } => None,
                Mount::Object { id, .. } => match objects.iter().position(|object| object.id == id) {
                    Some(index) => Some(index),
                    None => continue,
                },
            };
            for (model, station) in radars_of(station) {
                sites.push(Site::new(&world, station, model, carrier));
            }
        }
        let flyers = objects.iter().enumerate().filter(|(_, object)| is_flyer(object));
        let flyers = flyers.map(|(index, object)| Flyer { id: object.id, object: index, body: body_of(&object.kind, &object.tags), entropy: entropy_of(object) }).collect();
        // the grounds of all radars together: the first picture needs them
        let stands: Vec<Arc<Stand>> = sites.iter().flat_map(|site: &Site| site.stands_until(world.recording.duration_s)).cloned().collect();
        prepare(&stands);
        let models = sites.iter().map(|site| site.model).collect();
        Stage { side, sites, models, flyers, world }
    }

    /// Aircraft and radars keep their places, which the engine and its copies count by; new ones come after them. Returns the first second
    /// of which something is no longer as it was known.
    pub fn grow(&mut self, piece: Recording) -> f64 {
        let changed_s = piece.objects.iter().map(|object| changed_s(&self.world.recording, object)).fold(f64::INFINITY, f64::min);
        let world = Arc::make_mut(&mut self.world);
        let former_count = world.recording.objects.len();
        let described = world.recording.add(piece);
        let objects = &world.recording.objects;
        let index_of = |id: ObjectId| objects.binary_search_by_key(&id, |object| object.id).expect("a recording forgets no object");
        if objects.len() != former_count {
            for flyer in &mut self.flyers {
                flyer.object = index_of(flyer.id);
            }
            for site in &mut self.sites {
                if let Mount::Object { id, .. } = site.station.mount {
                    site.carrier = Some(index_of(id));
                }
            }
        }
        for id in described {
            let index = index_of(id);
            let object = &objects[index];
            if is_flyer(object) {
                let body = body_of(&object.kind, &object.tags);
                match self.flyers.iter_mut().find(|flyer| flyer.id == id) {
                    Some(flyer) => flyer.body = body,
                    None => self.flyers.push(Flyer { id, object: index, body, entropy: entropy_of(object) }),
                }
            }
            let is_known_site = || self.sites.iter().any(|site| site.carrier == Some(index));
            if object.side == Some(self.side) && let Some(model) = radar_model(&object.kind) && !is_known_site() {
                let station = station_on(object, model, self.side);
                world.stations.push(station.clone());
                for (model, station) in radars_of(&station) {
                    let beams = beams_of(model, &[]);
                    self.models.push(model);
                    self.sites.push(Site { station, model, carrier: Some(index), periods: Vec::new(), fixed_antenna: None, beams, postings: Vec::new(), moorings: None });
                }
            }
        }
        // those of a radar aircraft change as it flies, and a destroyed radar stops
        for site in &mut self.sites {
            if let Some(carrier) = site.carrier {
                site.periods = working_periods(site.model, &objects[carrier]);
                site.postings = postings_of(world, &site.station, site.model, site.moorings.as_ref());
                site.beams = beams_of(site.model, &site.postings);
            }
        }
        // the first look at a new radar would wait for its machine and its ground, and the picture with it
        let known_s = world.recording.duration_s;
        prepare_aside(self.sites.iter().flat_map(|site| site.stands_until(known_s)).cloned());
        changed_s
    }

    /// Keeps fewer samples between two moments (`Recording::thin`); the radars stay where they stood.
    pub fn thin(&mut self, from_s: f64, to_s: f64) {
        let recording = &mut Arc::make_mut(&mut self.world).recording;
        for site in &mut self.sites {
            if let Some(carrier) = site.carrier {
                site.moorings = Moorings::followed(site.moorings.as_ref(), &recording.objects[carrier], to_s);
            }
        }
        recording.thin(from_s, to_s);
    }

    pub fn carrier(&self, site: &Site) -> Option<&Object> {
        site.carrier.map(|index| &self.world.recording.objects[index])
    }

    pub fn antenna_at(&self, site: &Site, time_s: f64) -> Option<Antenna> {
        site.antenna_at(&self.world, time_s)
    }

    /// A radar that will only appear later is not known yet, nor is a radar aircraft that did not take off.
    pub fn exists(&self, site: &Site, time_s: f64) -> bool {
        site.periods.first().is_some_and(|&(from_s, _)| from_s <= time_s)
    }

    /// When it last stopped working.
    pub fn stopped_s(&self, site: &Site, time_s: f64) -> Option<f64> {
        site.periods.iter().rev().map(|&(_, to_s)| to_s).find(|&to_s| to_s <= time_s)
    }

    pub fn antenna_or_reason(&self, site: &Site, time_s: f64) -> Result<Antenna, Reason> {
        self.antenna_at(site, time_s).ok_or_else(|| {
            let destroyed_s = self.carrier(site).and_then(|carrier| carrier.destroyed_s);
            match destroyed_s.filter(|&destroyed_s| destroyed_s <= time_s) {
                Some(since_s) => Reason::Destroyed { since_s },
                None => Reason::Off { since_s: self.stopped_s(site, time_s).unwrap_or(0.0) },
            }
        })
    }

    pub fn status_at(&self, site: &Site, time_s: f64) -> Option<RadarStatus> {
        if !self.exists(site, time_s) {
            return None;
        }
        let (antenna, state) = match self.antenna_at(site, time_s) {
            Some(antenna) => (antenna, RadarState::Working),
            None => {
                // what became of it since is not known: neither that it was destroyed on the ground, nor where its wreck fell
                let since_s = self.stopped_s(site, time_s)?;
                let samples = &self.carrier(site)?.samples;
                let last = samples.get(samples.partition_point(|sample| sample.time_s <= since_s).checked_sub(1)?)?;
                (Antenna { position: last.position, altitude_m: last.altitude_m, facing_deg: last.heading_deg.into() }, RadarState::Lost { since_s })
            }
        };
        let model = site.model;
        Some(RadarStatus {
            name: site.station.name.clone(),
            kind: model.shown_as().into(),
            position: antenna.position,
            antenna_altitude_m: antenna.altitude_m,
            state,
            contacts: 0,
            turn_s: model.turn_s,
            echo_range_m: model.echo_range_m(),
            ceiling_m: model.ceiling_m(),
            transponder_range_m: model.transponder_range_m(),
            measures_altitude: model.measures_altitude,
            blind_cone_deg: model.highest_elevation_deg,
            lowest_elevation_deg: model.lowest_elevation_deg,
        })
    }

    pub fn look<'a>(&'a self, radar: usize, antenna: Antenna, flyer: &Flyer, state: &'a State, time_s: f64) -> Look<'a> {
        let site = &self.sites[radar];
        Look {
            time_s,
            turn: site.beams.turn(time_s),
            entropy: flyer.entropy,
            radar,
            station: &site.station,
            model: site.model,
            antenna,
            aircraft: &self.world.recording.objects[flyer.object],
            state,
            body: flyer.body,
            stand: site.stand_at(time_s),
            terrain: &self.world.terrain,
        }
    }
}

/// Each radar of a station, with its own mast and its name: that of the station, and its kind too when there are several.
pub(crate) fn radars_of(station: &Station) -> Vec<(&'static RadarModel, Station)> {
    let models: Vec<&RadarModel> = radar_models(&station.kind).collect();
    let named = |model: &RadarModel| if models.len() > 1 { format!("{} {}", station.name, model.shown_as()) } else { station.name.clone() };
    let on_its_mast = |model: &RadarModel| match station.mount {
        Mount::Object { id, .. } => Mount::Object { id, mast_m: model.mast_m },
        fixed => fixed,
    };
    models.iter().map(|&model| (model, Station { name: named(model), mount: on_its_mast(model), ..station.clone() })).collect()
}

pub(crate) fn entropy_of(object: &Object) -> u64 {
    let Some(first) = object.samples.first() else { return 0 };
    [first.time_s, first.position[0], first.position[1], first.altitude_m].into_iter().fold(0, |entropy, value| mix(entropy ^ value.to_bits()))
}

/// From when an object is another than it was known to be, once this piece of it is taken in.
fn changed_s(recording: &Recording, piece: &Object) -> f64 {
    let first_s = piece.samples.first().map(|sample| sample.time_s).into_iter().chain(piece.squawks.first().map(|(from_s, _)| *from_s)).fold(f64::INFINITY, f64::min);
    let Some(known) = recording.object(piece.id) else { return first_s };
    if !is_flyer(piece) && !is_flyer(known) && radar_model(&piece.kind).is_none() {
        return f64::INFINITY;
    }
    if (&known.kind, known.side, &known.tags) != (&piece.kind, piece.side, &piece.tags) {
        return f64::NEG_INFINITY;
    }
    // where it was after its last sample was not known yet
    let moved_s = if piece.samples.is_empty() { f64::INFINITY } else { known.samples.last().map_or(first_s, |last| last.time_s) };
    let ends_s = [(known.removed_s, piece.removed_s), (known.destroyed_s, piece.destroyed_s)];
    let ended_s = ends_s.into_iter().filter(|(known, now)| known != now).flat_map(|(known, now)| known.into_iter().chain(now));
    ended_s.fold(first_s.min(moved_s), f64::min)
}

pub(crate) fn is_flyer(object: &Object) -> bool {
    object.is_aircraft() && !object.has_tag("Parachutist")
}

#[cfg(test)]
mod tests {
    use super::*;
    use world::{Sample, Terrain};

    fn alone(kind: &str, tags: &[&str], samples: Vec<Sample>) -> Stage {
        let object = Object { id: ObjectId(1), kind: kind.into(), tags: tags.iter().map(|tag| tag.to_string()).collect(), side: Some(Side::Blue), samples, ..Object::default() };
        let recording = Recording { duration_s: 200.0, objects: vec![object], ..Recording::default() };
        let stations = crate::sites::stations(&recording, &[], Side::Blue);
        let terrain = Terrain::parse(include_bytes!("../../../samples/senaki.terrain")).unwrap();
        Stage::new(Arc::new(World { recording, terrain, stations, airports: Vec::new() }), Side::Blue)
    }

    #[test]
    fn each_radar_of_a_ship_has_its_own_mast_for_its_wave_as_for_its_ground() {
        for kind in ["TICONDEROG", "Stennis", "MOSCOW", "PIOTR"] {
            let stage = alone(kind, &["Sea"], vec![Sample::new(0.0, [-60_000.0, 0.0], 0.0, 0.0)]);
            assert!(stage.sites.len() > 1, "{kind}");
            for site in &stage.sites {
                let heights_m = [stage.antenna_at(site, 100.0), site.stand_at(100.0).antenna].map(|antenna| antenna.unwrap().altitude_m);
                assert_eq!(heights_m, [site.model.mast_m; 2], "{kind}, {}", site.station.name);
            }
        }
    }

    /// A ship that slows down to a stop, followed for an hour: its samples are thinned in the middle of its stay.
    #[test]
    fn a_ship_at_anchor_keeps_its_stand_when_its_past_is_thinned() {
        let place_m = |time_s: f64| -60_000.0 + if time_s < 600.0 { 8.0 * time_s - time_s * time_s / 150.0 } else { 2400.0 + 8.0 * (time_s - 3000.0).max(0.0) };
        let samples = |from: u32, to: u32| (from..to).map(|second| Sample::new(f64::from(second), [place_m(second.into()), 0.0], 0.0, 90.0)).collect::<Vec<_>>();
        let told = |stage: &Stage| -> Vec<(f64, f64, u64)> { stage.sites[0].postings.iter().map(|posting| (posting.from_s, posting.to_s, posting.stand.key)).collect() };
        let whole = told(&alone("MOSCOW", &["Sea"], samples(0, 3600)));
        // under way, at anchor, under way, and maybe at anchor
        assert_eq!(whole.len(), 4, "{whole:?}");
        let mut live = alone("MOSCOW", &["Sea"], samples(0, 100));
        for minute in 1..36 {
            let known = &live.world.recording.objects[0];
            let piece = Object { samples: samples(minute * 100, (minute + 1) * 100), ..known.clone() };
            live.grow(Recording { duration_s: f64::from(minute + 1) * 100.0, objects: vec![piece], ..Recording::default() });
            let to_s = f64::from(minute * 100) - 300.0;
            live.thin((to_s - 100.0).max(0.0), to_s.max(0.0));
        }
        assert!(live.world.recording.objects[0].samples.len() < 1000);
        assert_eq!(told(&live), whole);
    }

    #[test]
    fn no_ground_is_made_for_where_a_ship_never_stands() {
        let sails = |from: u32, to: u32| (from..to).map(|second| Sample::new(f64::from(second), [-60_000.0 + 9.0 * f64::from(second), 0.0], 0.0, 90.0)).collect::<Vec<_>>();
        let fixed = |stage: &Stage| stage.sites[0].postings.iter().filter(|posting| posting.stand.antenna.is_some()).map(|posting| posting.stand.is_ready()).collect::<Vec<_>>();
        // `alone` ends at 200 s: under way until then, or at anchor since 160 s
        assert_eq!(fixed(&alone("MOSCOW", &["Sea"], sails(0, 200))), [false]);
        assert_eq!(fixed(&alone("MOSCOW", &["Sea"], sails(0, 100))), [true]);
    }

    #[test]
    fn the_ground_of_a_radar_that_comes_is_made_before_anybody_looks() {
        let mut stage = alone("Su-27", &["Air"], vec![Sample::new(0.0, [0.0, 9000.0], 5000.0, 0.0)]);
        let came = Object { id: ObjectId(2), kind: "Dog Ear radar".into(), side: Some(Side::Blue), samples: vec![Sample::new(201.0, [777.0, 0.0], 0.0, 0.0)], ..Object::default() };
        stage.grow(Recording { duration_s: 202.0, objects: vec![came], ..Recording::default() });
        let start = std::time::Instant::now();
        while !stage.sites[0].postings[0].stand.is_ready() {
            assert!(start.elapsed().as_secs() < 60);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}
