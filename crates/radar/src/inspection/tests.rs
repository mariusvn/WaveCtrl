//! The views against the replay and the detector: they must tell the same story.

use super::*;
use crate::detection::{Detector, Findings, Look};
use crate::engine::{Met, OurModel, grid, machine};
use crate::plot::Plot;
use crate::replay::Replay;
use crate::stage::is_flyer;
use picture::RadarStatus;
use picture::chart::AirfieldRadar;
use picture::geometry::{METRES_PER_FOOT, bearing_deg, distance_m};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};
use wave::chance::{key, uniform};
use wave::path::Walk;
use wave::to_db;
use world::{Object, Side, Terrain, World};

const UNTIL_S: f64 = 300.0;

/// The sample, the radars of its airfields and those that it brings.
fn world() -> Arc<World> {
    static WORLD: OnceLock<Arc<World>> = OnceLock::new();
    WORLD
        .get_or_init(|| {
            let sample = |name: &str| std::fs::read(format!("{}/../../samples/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
            let terrain = Terrain::parse(&sample("senaki.terrain")).unwrap();
            let recording = feed::parse(&sample("senaki.acmi")).unwrap().recording;
            let radar = |name: &str, position| AirfieldRadar { name: name.into(), position, mast_m: 25.0 };
            let stations = crate::stations(&recording, &[radar("Senaki", [0.0, 0.0]), radar("Kobuleti", [-15383.756528, -34447.2])], Side::Blue);
            Arc::new(World { recording, terrain, stations, airports: Vec::new() })
        })
        .clone()
}

/// What the detector was asked and what it found, by radar: times of the looks, and plots.
#[derive(Default)]
struct Told {
    looks: HashSet<(usize, u64, u64)>,
    plots: Vec<Plot>,
}

struct Listener(Arc<Mutex<Told>>);

impl Detector for Listener {
    fn examine(&self, look: &Look) -> crate::Answer {
        OurModel.examine(look)
    }

    fn neighbourhood(&self, model: &crate::RadarModel) -> crate::Neighbourhood {
        OurModel.neighbourhood(model)
    }

    fn observe(&self, looks: &[Look], findings: &mut Findings) {
        let known = findings.plots.len();
        OurModel.observe(looks, findings);
        let mut told = self.0.lock().unwrap();
        told.looks.extend(looks.iter().map(|look| (look.radar, look.entropy, look.time_s.to_bits())));
        told.plots.extend(findings.plots[known..].iter().cloned());
    }
}

fn replayed() -> &'static (Arc<Told>, Vec<RadarStatus>) {
    static REPLAYED: OnceLock<(Arc<Told>, Vec<RadarStatus>)> = OnceLock::new();
    REPLAYED.get_or_init(|| {
        let told = Arc::new(Mutex::new(Told::default()));
        let mut replay = Replay::with_detector(world(), Side::Blue, Box::new(Listener(told.clone())));
        let picture = replay.picture_at(UNTIL_S + 2.0);
        drop(replay);
        (Arc::new(Arc::into_inner(told).unwrap().into_inner().unwrap()), picture.radars.clone())
    })
}

fn sites(world: &World) -> impl Iterator<Item = (usize, Site<'_>)> {
    (0..).map_while(|radar| Some((radar, Site::of_picture(world, Side::Blue, radar, UNTIL_S)?)))
}

fn flyers(world: &World) -> impl Iterator<Item = &Object> {
    world.recording.objects.iter().filter(|object| is_flyer(object))
}

fn apart_deg(one_deg: f64, other_deg: f64) -> f64 {
    ((one_deg - other_deg + 180.0).rem_euclid(360.0) - 180.0).abs()
}

#[test]
fn the_turns_that_are_studied_are_those_of_the_replay() {
    let (world, (told, radars)) = (world(), replayed());
    let (mut count, mut seen) = (0, 0);
    assert_eq!(sites(&world).count(), radars.len());
    for (_, site) in sites(&world) {
        for flyer in flyers(&world) {
            for passage in site.passages_over(flyer.id, 25, UNTIL_S) {
                let look = passage.look(&world.terrain);
                assert!(told.looks.contains(&(look.radar, look.entropy, passage.time_s.to_bits())), "{} at {} s", flyer.pilot, passage.time_s);
                let pass = passes(&world.terrain, std::slice::from_ref(&passage))[0];
                let study = study(&world.terrain, 0, std::slice::from_ref(&passage), Truth::default()).unwrap();
                let radar = look.model.radar;
                let is_there = |plot: &&Plot| {
                    let is_of_look = plot.radar == look.radar && (plot.time_s - passage.time_s).abs() < 1.0;
                    let bearing_deg = bearing_deg([0.0, 0.0], plot.outwards);
                    let is_near = (plot.slant_range_m - passage.range_m()).abs() < 4.0 * (radar.cell_m + plot.error_along_m);
                    is_of_look && plot.has_echo && is_near && apart_deg(bearing_deg, passage.bearing_deg) < 1.2 * radar.beam_width_deg
                };
                let was_seen = told.plots.iter().any(|plot| is_there(&plot));
                assert!(!pass.is_seen || was_seen, "{} at {} s: seen, and no plot", flyer.pilot, passage.time_s);
                if let Some(measured) = study.measured {
                    let is_same = |plot: &Plot| plot.radar == look.radar && plot.slant_range_m == measured.distance_m && plot.error_along_m == measured.error_distance_m;
                    assert!(told.plots.iter().any(is_same), "{} at {} s: a plot that the tracker never had", flyer.pilot, passage.time_s);
                }
                assert_eq!(pass.is_seen, pass.miss.is_none());
                assert!(!pass.is_seen || pass.strength_db >= pass.needed_db);
                assert!(pass.miss != Some(Miss::Weak) || pass.strength_db < pass.needed_db);
                count += 1;
                seen += usize::from(pass.is_seen);
            }
        }
    }
    assert!(count > 1500 && seen > count / 5 && seen < count, "{seen} of {count}");
}

#[test]
fn the_picture_of_a_turn_shows_what_became_plots() {
    let (world, (told, _)) = (world(), replayed());
    for (radar, site) in sites(&world) {
        let turn = site.turn_at(UNTIL_S) - 1;
        let (from_s, to_s) = (site.north_s(turn), site.north_s(turn + 1));
        let Some(post) = site.post(from_s) else { continue };
        assert_eq!(post.beams.count(), 1);
        let of_turn = |turn: i64| turn_of_video(&world.terrain, &post, turn, &site.passages(turn, f64::INFINITY));
        let (now, before) = (of_turn(turn), of_turn(turn - 1));
        let video = video(&post, radar, from_s, &now, &before);
        assert_eq!((video.raw.now.len(), video.filtered.now.len()), (video.cells * video.bearings, video.cells * video.bearings));
        let [low_db, high_db] = video.filtered.scale_db;
        let threshold_db = machine(post.model.radar).receiver.video_threshold_db();
        // the strongest of the cells around a place
        let brightest = |plot: &Plot| {
            let bearing = bearing_deg([0.0, 0.0], plot.outwards) / 360.0 * video.bearings as f64;
            let cell = plot.slant_range_m / video.range_m * video.cells as f64;
            let half_beam = (post.model.radar.beam_width_deg / 360.0 * video.bearings as f64 / 2.0).ceil() as i64;
            let around = (-half_beam..=half_beam).flat_map(|aside| (-2..=2).map(move |along| (bearing as i64 + aside, cell as i64 + along)));
            let byte = |(bearing, cell): (i64, i64)| video.filtered.now[bearing.rem_euclid(video.bearings as i64) as usize * video.cells + cell.clamp(0, video.cells as i64 - 1) as usize];
            low_db + f32::from(around.map(byte).max().unwrap()) / 255.0 * (high_db - low_db)
        };
        let of_turn = |plot: &&Plot| plot.radar == post.number && plot.has_echo && (from_s..to_s).contains(&plot.time_s);
        let plots: Vec<&Plot> = told.plots.iter().filter(of_turn).collect();
        let shown = plots.iter().filter(|plot| brightest(plot) > threshold_db - 1.0).count();
        assert!(shown + plots.len() / 20 >= plots.len(), "{}: {shown} of {}", post.model.shown_as(), plots.len());
        assert!(plots.len() > 2, "{}", post.model.shown_as());
        // over the threshold in few other places: the ground is mostly taken away
        let byte = ((threshold_db - low_db) / (high_db - low_db) * 255.0) as u8;
        let share = video.filtered.now.iter().filter(|value| **value > byte + 8).count() as f64 / video.filtered.now.len() as f64;
        assert!(share < 0.02, "{}: {share}", post.model.shown_as());
    }
}

#[test]
fn the_beam_is_a_line_of_the_picture() {
    let world = world();
    let (radar, site) = sites(&world).next().unwrap();
    let turn = site.turn_at(UNTIL_S) - 1;
    let post = site.post(site.north_s(turn)).unwrap();
    let passages = site.passages(turn, f64::INFINITY);
    let strongest = passages.iter().find(|passage| passes(&world.terrain, std::slice::from_ref(passage))[0].is_seen).unwrap();
    let beam = beam(&world.terrain, &post, radar, turn, strongest.time_s, strongest.bearing_deg, &passages);
    let SignalLine { cell_m, raw_db, filtered_db, threshold_db } = &beam.signal;
    assert!(raw_db.len() == filtered_db.len() && raw_db.len() == threshold_db.len() && raw_db.len() as f64 * cell_m >= post.model.echo_range_m());
    let cell = (strongest.range_m() / cell_m).round() as usize;
    assert!((cell - 2..=cell + 2).any(|cell| filtered_db[cell] > threshold_db[cell]));
}

#[test]
fn a_budget_adds_up_to_the_strength_of_the_engine() {
    let world = world();
    let mut count = 0;
    for (_, site) in sites(&world) {
        for flyer in flyers(&world) {
            for passage in site.passages_over(flyer.id, 1, UNTIL_S) {
                let study = study(&world.terrain, 0, std::slice::from_ref(&passage), Truth::default()).unwrap();
                let look = passage.look(&world.terrain);
                let machine = machine(look.model.radar);
                let mut walk = Walk::new(&grid(&world.terrain), look.antenna.position, look.antenna.altitude_m, look.state.position);
                let met = Met::new(&look, machine, &mut walk);
                let wanted_db = to_db(met.mean_strength(machine, look.model.radar));
                assert!((study.pulse_db - wanted_db).abs() < 0.2, "{} from {}: {} for {wanted_db}", flyer.pilot, look.model.shown_as(), study.pulse_db);
                let sum: f64 = study.budget.iter().map(|(_, decibels)| decibels).sum();
                assert!((sum - study.received_dbm).abs() < 1e-9 && (study.received_dbm - study.noise_dbm - study.pulse_db).abs() < 1e-9);
                assert!((0.0..=1.0).contains(&study.chance) && study.budget.len() == 7);
                assert!(study.reason.is_some() == (study.chance < 0.5) && study.taken_db >= 0.0);
                let speeds = study.speeds.unwrap();
                assert_eq!(speeds.strength_db.len(), speeds.cells * speeds.speeds);
                count += 1;
            }
        }
    }
    assert!(count > 60, "{count}");
}

#[test]
fn the_map_tells_the_chance_that_the_detector_has() {
    let world = world();
    let terrain = &world.terrain;
    let (_, radars) = replayed();
    let (mut count, mut agreed, mut apart) = (0, 0, 0.0);
    for ((_, site), status) in sites(&world).zip(radars) {
        let around = Surroundings::new(terrain, status);
        for (index, flyer) in flyers(&world).enumerate() {
            for passage in site.passages_over(flyer.id, 1, 60.0 + 240.0 * uniform(key(&[index as u64]))) {
                let look = passage.look(terrain);
                let (radar, machine) = (look.model.radar, machine(look.model.radar));
                let mut walk = Walk::new(&grid(terrain), look.antenna.position, look.antenna.altitude_m, look.state.position);
                let met = Met::new(&look, machine, &mut walk);
                // the map is for a speed that suits the filters, and for a radar that stands
                let is_usual = machine.receiver.filter_loss_db(met.ground, met.away_mps) < 1.0 && met.away_mps.abs() > 50.0 && !met.is_rejected(radar) && !radar.is_airborne;
                if !is_usual {
                    continue;
                }
                let echo_m2 = f64::from(met.body.mean_m2(&met.view, machine.wave.length_m));
                let map = chance_map(terrain, &around, look.state.altitude_m, echo_m2);
                let bearing = (passage.bearing_deg / 360.0 * map.bearings as f64) as usize % map.bearings;
                let cell = (distance_m(look.antenna.position, look.state.position) / map.range_m * map.cells as f64) as usize;
                let of_map = if cell < map.cells { f64::from(map.chance[bearing * map.cells + cell]) / 255.0 } else { 0.0 };
                let above = above(terrain, status, look.state.position, look.state.altitude_m, echo_m2).map_or(0.0, |above| above.chance);
                let is_detected = OurModel.examine(&look).echo.is_ok();
                assert!((above - met.chance(machine, radar)).abs() < 0.25, "{}: {above} for {}", flyer.pilot, met.chance(machine, radar));
                count += 1;
                agreed += usize::from((of_map >= 0.5) == is_detected);
                apart += (of_map - above).abs();
            }
        }
    }
    assert!(count > 25 && agreed as f64 > 0.93 * count as f64, "{agreed} of {count}");
    assert!(apart / (count as f64) < 0.06, "{}", apart / count as f64);
}

#[test]
fn a_cut_tells_what_the_place_above_tells() {
    let (world, (_, radars)) = (world(), replayed());
    let status = &radars[0];
    let frame = Frame { range_m: 80_000.0, ceiling_m: 6000.0, columns: 200, rows: 60 };
    for bearing in [20.0, 100.0, 355.0] {
        let cut = chance_cut(&world.terrain, status, bearing, frame, 4.0);
        assert!(cut.values.iter().all(|chance| (0.0..=1.0).contains(chance)));
        for (column, row) in [(60, 50), (120, 30), (190, 55)] {
            let (along_m, altitude_m) = ((column as f64 + 0.5) * 400.0, (row as f64 + 0.5) * 100.0);
            let place = picture::geometry::offset(status.position, bearing, along_m);
            let above = above(&world.terrain, status, place, altitude_m, 4.0).unwrap();
            let of_cut = f64::from(cut.values[row * cut.columns + column]);
            assert!((of_cut - above.chance).abs() < 0.2, "{bearing} {column} {row}: {of_cut} for {}", above.chance);
            if let Some(from_m) = above.half_from_m {
                assert!(from_m >= world.terrain.height_m(place) && from_m < 7620.0);
            }
        }
    }
}

#[test]
fn the_wave_fades_behind_the_relief_and_can_be_given_up() {
    let (world, (_, radars)) = (world(), replayed());
    let frame = Frame { range_m: 111_000.0, ceiling_m: 6000.0, columns: 200, rows: 100 };
    let cut = wave_cut(&world.terrain, &radars[0], 20.0, frame, || true).unwrap();
    assert_eq!((cut.values.len(), cut.ground_m.len()), (20_000, 200));
    assert!(cut.values.iter().any(|value| *value > -3.0) && cut.values.iter().any(|value| *value < -30.0));
    assert!(wave_cut(&world.terrain, &radars[0], 20.0, frame, || false).is_none());
}

#[test]
fn each_radar_finds_its_sheet() {
    for radar in wave::Radar::all() {
        let status = RadarStatus {
            kind: radar.shown_as.clone(),
            turn_s: radar.turn_s,
            echo_range_m: radar.instrumented_range_nm * 1852.0,
            blind_cone_deg: radar.highest_elevation_deg,
            ..RadarStatus::default()
        };
        let sheet = sheet(&status);
        assert_eq!((sheet.frequency_mhz, sheet.cell_m, sheet.turn_s), (radar.frequency_mhz, radar.cell_m, radar.turn_s));
        assert!(sheet.pattern.iter().all(|(_, decibels)| *decibels <= 0.01) && !sheet.rates_hz.is_empty());
    }
    assert_eq!(sheet(&RadarStatus::default()), Sheet::default());
}

/// `cargo test --release -p radar --lib how_long -- --ignored --nocapture`
#[test]
#[ignore = "a measure"]
fn how_long_each_picture_takes() {
    let (world, (_, radars)) = (world(), replayed());
    let terrain = &world.terrain;
    for ((_, site), status) in sites(&world).zip(radars) {
        println!("{} ({})", status.name, status.kind);
        let measure = |name: &str, work: &dyn Fn()| {
            let time = || {
                let start = std::time::Instant::now();
                work();
                start.elapsed().as_secs_f64() * 1e3
            };
            println!("  {name}: {:.1} ms", (0..8).map(|_| time()).fold(f64::MAX, f64::min));
        };
        let turn = site.turn_at(UNTIL_S);
        let Some(post) = site.post(UNTIL_S) else { continue };
        let passages = site.passages(turn, f64::INFINITY);
        let around = Surroundings::new(terrain, status);
        measure("the aircraft of a turn", &|| drop(site.passages(turn, f64::INFINITY)));
        measure("a turn of video", &|| drop(turn_of_video(terrain, &post, turn, &passages)));
        measure("a beam", &|| drop(beam(terrain, &post, 0, turn, UNTIL_S, 20.0, &passages)));
        let flyer = flyers(&world).next().unwrap().id;
        let over = site.passages_over(flyer, 25, UNTIL_S);
        measure("the turns over an aircraft", &|| drop(site.passages_over(flyer, 25, UNTIL_S)));
        measure("a study", &|| drop(study(terrain, 0, &over, Truth::default())));
        measure("what surrounds it", &|| drop(Surroundings::new(terrain, status)));
        measure("a map of the chance to be seen", &|| drop(chance_map(terrain, &around, 3000.0 * METRES_PER_FOOT, 4.0)));
        let frame = Frame { range_m: 1.12 * status.echo_range_m, ceiling_m: 3658.0, columns: 560, rows: 200 };
        measure("a cut of it", &|| drop(chance_cut(terrain, status, 20.0, frame, 4.0)));
        let place = picture::geometry::offset(status.position, 20.0, 0.7 * status.echo_range_m);
        measure("above a place", &|| assert!(above(terrain, status, place, 900.0, 4.0).is_some()));
        let frame = Frame { range_m: status.echo_range_m, ceiling_m: 6096.0, columns: 744, rows: 400 };
        measure("the wave along a bearing", &|| drop(wave_cut(terrain, status, 20.0, frame, || true)));
    }
}
