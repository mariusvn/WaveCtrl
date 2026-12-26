//! A radar that stands somewhere, and the ground that it sees from there: made once, for whoever looks through it.

use crate::detection::Antenna;
use crate::engine::machine;
use picture::geometry::distance_m;
use std::num::NonZero;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use wave::chance;
use wave::ground::{FalsePlot, Ground, Level, Plan, Reflectivity, SECTORS, Site, Wind};
use world::{Flat, Mount, Object, Sample, Terrain, World};

/// A radar has moved once it is this far from where it stood: more than what a recording wavers by, less than what changes its ground.
const MOVED_M: f64 = 25.0;
/// What moved stands again once it has not moved for so long.
const SETTLED_S: f64 = 60.0;

/// One radar of the table where it is: at one place, or on what flies or sails.
pub struct Stand {
    pub radar: &'static wave::Radar,
    /// None for a radar that moves.
    pub antenna: Option<Antenna>,
    /// Of what is drawn by chance for this radar.
    pub key: u64,
    terrain: Terrain,
    wind: Wind,
    /// That of its machine if nobody gave it: it is long to make, and a stand is known before.
    pulse_level_db: Option<f64>,
    reflectivity: Reflectivity,
    ground: OnceLock<Ground>,
    /// Somebody makes it, or did.
    is_begun: AtomicBool,
}

/// The terrain as the engine asks for it.
struct Land<'a>(&'a Terrain);

impl wave::ground::Terrain for Land<'_> {
    #[inline]
    fn height_m(&self, place: Flat) -> f64 {
        self.0.height_m(place)
    }

    #[inline]
    fn slope_deg(&self, place: Flat) -> f64 {
        self.0.slope_deg(place)
    }

    #[inline]
    fn is_sea(&self, place: Flat) -> bool {
        self.0.is_sea(place)
    }
}

impl Stand {
    /// The one that everybody shares: it is made if nobody holds it. `place` is that of the antenna, or for a radar that moves (`moves`)
    /// where it was first. `pulse_level_db`: see `wave::ground::Site`.
    pub fn shared(radar: &'static wave::Radar, place: Antenna, moves: bool, terrain: &Terrain, wind: Wind, pulse_level_db: f64) -> Arc<Stand> {
        Stand::shared_at_level(radar, place, moves, terrain, wind, Some(pulse_level_db))
    }

    /// Without a level, that of its machine.
    pub(crate) fn shared_at_level(radar: &'static wave::Radar, place: Antenna, moves: bool, terrain: &Terrain, wind: Wind, pulse_level_db: Option<f64>) -> Arc<Stand> {
        static SHARED: Mutex<Vec<Weak<Stand>>> = Mutex::new(Vec::new());
        let stand = Stand::new(radar, place, moves, terrain, wind, pulse_level_db);
        // nothing under the lock can leave the table half made
        let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
        shared.retain(|known| known.strong_count() > 0);
        if let Some(known) = shared.iter().filter_map(Weak::upgrade).find(|known| known.is_same(&stand)) {
            return known;
        }
        let stand = Arc::new(stand);
        shared.push(Arc::downgrade(&stand));
        stand
    }

    fn new(radar: &'static wave::Radar, place: Antenna, moves: bool, terrain: &Terrain, wind: Wind, pulse_level_db: Option<f64>) -> Stand {
        let name = radar.shown_as.bytes().fold(0, |state, byte| chance::mix(state ^ u64::from(byte)));
        // to the metre: the same place written otherwise is the same
        let [east, north] = place.position.map(|metres| metres.round() as i64 as u64);
        Stand {
            radar,
            antenna: (!moves && !radar.is_airborne).then_some(place),
            key: chance::key(&[name, radar.frequency_mhz.to_bits(), east, north]),
            terrain: terrain.clone(),
            wind,
            pulse_level_db,
            reflectivity: Reflectivity::new(radar, wind),
            ground: OnceLock::new(),
            is_begun: AtomicBool::new(false),
        }
    }

    fn is_same(&self, other: &Stand) -> bool {
        std::ptr::eq(self.radar, other.radar)
            && self.antenna == other.antenna
            && self.key == other.key
            && self.wind == other.wind
            && self.pulse_level_db == other.pulse_level_db
            && self.terrain.is_same(&other.terrain)
    }

    fn pulse_level_db(&self) -> f64 {
        self.pulse_level_db.unwrap_or_else(|| machine(self.radar).pulse_level_db)
    }

    /// All that a first look would wait for.
    fn make(&self, threads: usize) {
        self.is_begun.store(true, Ordering::Relaxed);
        self.pulse_level_db();
        self.ground_with(threads);
    }

    /// The map of what it sees around, made on first need by all the threads there are. None for a radar that moves, and over a ground that
    /// nobody described.
    pub fn ground(&self) -> Option<&Ground> {
        // to count the threads is a call to the system, and this is asked for every cell of a signal
        if let Some(ground) = self.ground.get() {
            return Some(ground);
        }
        self.antenna?;
        self.ground_with(std::thread::available_parallelism().map_or(1, NonZero::get).min(SECTORS))
    }

    /// Whether its ground is made.
    #[cfg(test)]
    pub(crate) fn is_ready(&self) -> bool {
        self.ground.get().is_some()
    }

    fn ground_with(&self, threads: usize) -> Option<&Ground> {
        let Antenna { position, altitude_m, .. } = self.antenna.filter(|_| !self.terrain.is_flat())?;
        Some(self.ground.get_or_init(|| {
            let site = Site { position, antenna_altitude_m: altitude_m, pulse_level_db: self.pulse_level_db() };
            let plan = Plan::new(self.radar, site, self.wind, self.key);
            let sectors = in_parallel(SECTORS, threads, |sector| plan.sector(&Land(&self.terrain), sector));
            Ground::new(plan, sectors)
        }))
    }

    /// What the beam receives from the ground beside an echo at that place. `antenna`: where it is at that moment.
    pub fn level(&self, antenna: Antenna, place: Flat) -> Level {
        if self.terrain.is_flat() {
            return Level::default();
        }
        if let Some(ground) = self.ground() {
            return ground.level_at(place);
        }
        let site = Site { position: antenna.position, antenna_altitude_m: antenna.altitude_m, pulse_level_db: self.pulse_level_db() };
        self.reflectivity.mean_level(site, &Land(&self.terrain), place)
    }

    /// Whether the ground is known cell by cell.
    pub fn has_map(&self) -> bool {
        self.ground().is_some()
    }

    /// Fills what the ground gives at a bearing, in cells of the receiver from the one given on, as `wave::receiver::Ground` wants it. False
    /// when there is no map.
    pub fn fill(&self, bearing_deg: f64, first_cell: i64, land: &mut [f32], sea: &mut [f32]) -> bool {
        self.ground().map(|ground| ground.fill(bearing_deg, first_cell, land, sea)).is_some()
    }

    /// Adds the false plots of one of the `SECTORS` of one turn; none for a radar that moves.
    pub fn false_plots(&self, turn: u64, sector: usize, plots: &mut Vec<FalsePlot>) {
        if let Some(ground) = self.ground() {
            ground.false_plots(turn, sector, plots);
        }
    }

    /// Mean number of them in a turn, for each square metre around that place.
    pub fn false_plots_per_m2(&self, place: Flat) -> f64 {
        self.ground().map_or(0.0, |ground| ground.false_plots_per_m2(place))
    }
}

/// Makes the grounds of all of them together, which takes less time than one after the other: at the opening of a recording.
pub fn prepare(stands: &[Arc<Stand>]) {
    let threads = std::thread::available_parallelism().map_or(1, NonZero::get);
    in_parallel(stands.len(), threads, |index| {
        stands[index].make(1);
    });
}

/// Makes what nobody makes yet of them on another thread, one after the other. Whoever needs one before it is ready waits for it, so that
/// nothing is ever seen without its ground.
pub(crate) fn prepare_aside(stands: impl Iterator<Item = Arc<Stand>>) {
    let stands: Vec<Arc<Stand>> = stands.filter(|stand| !stand.is_begun.swap(true, Ordering::Relaxed)).collect();
    if stands.is_empty() {
        return;
    }
    let make = move || {
        // one is left to the window
        let threads = std::thread::available_parallelism().map_or(1, |count| count.get().saturating_sub(1)).clamp(1, SECTORS);
        stands.iter().for_each(|stand| stand.make(threads));
    };
    // without a thread, they are made at the first look
    let _ = std::thread::Builder::new().name("grounds".into()).spawn(make);
}

/// Results in their order, whatever thread made them.
fn in_parallel<T: Send>(count: usize, threads: usize, make: impl Fn(usize) -> T + Sync) -> Vec<T> {
    if threads < 2 || count < 2 {
        return (0..count).map(make).collect();
    }
    let next = AtomicUsize::new(0);
    let work = || {
        let mut made = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            if index >= count {
                return made;
            }
            made.push((index, make(index)));
        }
    };
    let mut made: Vec<(usize, T)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads.min(count)).map(|_| scope.spawn(work)).collect();
        workers.into_iter().flat_map(|worker| worker.join().expect("a thread that makes a ground has failed")).collect()
    });
    made.sort_unstable_by_key(|(index, _)| *index);
    made.into_iter().map(|(_, made)| made).collect()
}

/// A stand and the seconds it lasts, the first included, the last not.
#[derive(Clone)]
pub struct Posting {
    pub from_s: f64,
    pub to_s: f64,
    pub stand: Arc<Stand>,
}

/// The stands of one radar of a station, one after the other, from the first time it is seen on: a carrier that starts moving leaves its
/// stand, and takes another where it stops. What is said of a second depends on what was recorded until then alone, so that a mission
/// followed live and its recording agree. It says nothing of when the radar works.
pub fn postings(world: &World, mount: Mount, radar: &'static wave::Radar, wind: Wind, pulse_level_db: f64) -> Vec<Posting> {
    postings_after(None, world, mount, radar, wind, Some(pulse_level_db))
}

/// The same when the samples of the carrier until some moment may have been thinned: `moorings` followed it until then.
pub(crate) fn postings_after(moorings: Option<&Moorings>, world: &World, mount: Mount, radar: &'static wave::Radar, wind: Wind, pulse_level_db: Option<f64>) -> Vec<Posting> {
    let terrain = &world.terrain;
    let stand = |place: Antenna, moves: bool| Stand::shared_at_level(radar, place, moves, terrain, wind, pulse_level_db);
    match mount {
        Mount::Fixed { position, mast_m } => {
            let antenna = Antenna { position, altitude_m: terrain.height_m(position) + mast_m, facing_deg: 0.0 };
            vec![Posting { from_s: f64::NEG_INFINITY, to_s: f64::INFINITY, stand: stand(antenna, false) }]
        }
        Mount::Object { id, .. } => {
            let Some(carrier) = world.recording.object(id) else { return Vec::new() };
            let Some(moorings) = Moorings::followed(moorings, carrier, f64::INFINITY) else { return Vec::new() };
            let antenna_at = |sample: &Sample| {
                // on the ground, our terrain and the simulator's may differ by some metres: the antenna never sinks into either
                let foot_m = if radar.is_airborne { sample.altitude_m } else { sample.altitude_m.max(terrain.height_m(sample.position)) };
                Antenna { position: sample.position, altitude_m: foot_m + radar.mast_m, facing_deg: 0.0 }
            };
            let stops = if radar.is_airborne { Vec::new() } else { moorings.stops() };
            let mut postings = Vec::with_capacity(2 * stops.len() + 1);
            let mut until_s = moorings.first.time_s;
            for Stop { from_s, to_s, place } in stops {
                if until_s < from_s {
                    postings.push(Posting { from_s: until_s, to_s: from_s, stand: stand(antenna_at(&moorings.first), true) });
                }
                postings.push(Posting { from_s, to_s, stand: stand(antenna_at(&place), false) });
                until_s = to_s;
            }
            if until_s < f64::INFINITY {
                postings.push(Posting { from_s: until_s, to_s: f64::INFINITY, stand: stand(antenna_at(&moorings.first), true) });
            }
            postings
        }
    }
}

#[derive(Clone)]
struct Stop {
    from_s: f64,
    to_s: f64,
    /// The first sample of it.
    place: Sample,
}

/// Where a carrier stood still, as far as its samples were read: those may then be thinned, which would move the beginning of a stop.
#[derive(Clone)]
pub(crate) struct Moorings {
    first: Sample,
    last: Sample,
    /// Those that are over.
    left: Vec<Stop>,
    /// Since when it has hardly moved.
    still: Sample,
    is_ship: bool,
}

impl Moorings {
    /// Goes on from what was already read, with the samples that came after and before `until_s`. None when there was never any.
    pub fn followed(known: Option<&Moorings>, carrier: &Object, until_s: f64) -> Option<Moorings> {
        let mut moorings = match known {
            Some(known) => known.clone(),
            None => {
                let first = *carrier.samples.first()?;
                Moorings { first, last: first, left: Vec::new(), still: first, is_ship: carrier.has_tag("Sea") }
            }
        };
        let is_new = |sample: &&Sample| sample.time_s > moorings.last.time_s;
        let start = carrier.samples.len() - carrier.samples.iter().rev().take_while(is_new).count();
        for sample in carrier.samples[start..].iter().take_while(|sample| sample.time_s < until_s) {
            moorings.read(sample);
        }
        Some(moorings)
    }

    fn read(&mut self, sample: &Sample) {
        let before = std::mem::replace(&mut self.last, *sample);
        let away_m = distance_m(self.still.position, sample.position);
        if away_m <= MOVED_M {
            return;
        }
        // it left between two samples
        let before_m = distance_m(self.still.position, before.position);
        let left_s = before.time_s + (sample.time_s - before.time_s) * (MOVED_M - before_m) / (away_m - before_m);
        let from_s = self.stands_from_s();
        if from_s < left_s {
            self.left.push(Stop { from_s, to_s: left_s, place: self.still });
        }
        self.still = *sample;
    }

    fn stands_from_s(&self) -> f64 {
        // a vehicle was put where it is, a ship was sailing before it was seen
        let was_put_there = self.still.time_s == self.first.time_s && !self.is_ship;
        if was_put_there { self.first.time_s } else { self.still.time_s + SETTLED_S }
    }

    /// The last one goes on.
    fn stops(&self) -> Vec<Stop> {
        let under_way = Stop { from_s: self.stands_from_s(), to_s: f64::INFINITY, place: self.still };
        self.left.iter().cloned().chain([under_way]).collect()
    }
}
