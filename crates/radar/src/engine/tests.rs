use super::*;
use crate::stage::Stage;
use picture::geometry::{METRES_PER_NM, offset};
use std::sync::Arc;
use world::{Mount, Object, ObjectId, Recording, Sample, Side, Station, Terrain, World};

/// One radar at the origin, 25 m high unless its table says otherwise, over a sea without waves.
struct Sky {
    stage: Stage,
}

struct Flight {
    kind: &'static str,
    tags: &'static [&'static str],
    bearing_deg: f64,
    range_nm: f64,
    altitude_m: f64,
    heading_deg: f64,
    speed_kt: f64,
    side: Option<Side>,
    squawks: Vec<(f64, Option<u16>)>,
}

const NOON_S: f64 = 200.0;

impl Default for Flight {
    /// It comes, 20 NM away.
    fn default() -> Flight {
        let squawks = vec![(0.0, None)];
        Flight { kind: "Su-27", tags: &["Air", "FixedWing"], bearing_deg: 90.0, range_nm: 20.0, altitude_m: 3000.0, heading_deg: 270.0, speed_kt: 400.0, side: Some(Side::Red), squawks }
    }
}

impl Sky {
    /// Each flight is where it is said to be at `NOON_S`.
    fn new(radar: &str, flights: &[Flight]) -> Sky {
        Sky::with_mast(radar, 25.0, flights)
    }

    fn with_mast(radar: &str, mast_m: f64, flights: &[Flight]) -> Sky {
        let object = |(index, flight): (usize, &Flight)| {
            let place = offset([0.0, 0.0], flight.bearing_deg, flight.range_nm * METRES_PER_NM);
            let at = |time_s: f64| {
                let position = offset(place, flight.heading_deg, flight.speed_kt * MPS_PER_KNOT * (time_s - NOON_S));
                Sample::new(time_s, position, flight.altitude_m, flight.heading_deg)
            };
            Object {
                id: ObjectId(index as u64 + 1),
                kind: flight.kind.into(),
                tags: flight.tags.iter().map(|tag| tag.to_string()).collect(),
                side: flight.side,
                squawks: flight.squawks.clone(),
                samples: (0..=40).map(|step| at(step as f64 * 10.0)).collect(),
                ..Object::default()
            }
        };
        let recording = Recording { duration_s: 400.0, objects: flights.iter().enumerate().map(object).collect(), ..Recording::default() };
        let station = Station { name: "Test".into(), kind: radar.into(), mount: Mount::Fixed { position: [0.0, 0.0], mast_m }, side: Side::Blue };
        let world = World { recording, terrain: Terrain::flat(), stations: vec![station], airports: Vec::new() };
        Sky { stage: Stage::new(Arc::new(world), Side::Blue) }
    }

    /// `turn` only changes what is drawn by chance, and how the echo fades.
    fn with_looks<T>(&self, turn: u64, what: impl FnOnce(&[Look]) -> T) -> T {
        let states: Vec<_> = self.stage.flyers.iter().map(|flyer| self.stage.world.recording.objects[flyer.object].state_at(NOON_S).unwrap()).collect();
        let antenna = self.stage.antenna_at(&self.stage.sites[0], NOON_S).unwrap();
        let looks: Vec<Look> = self.stage.flyers.iter().zip(&states).map(|(flyer, state)| Look { turn, entropy: chance::mix(flyer.entropy ^ turn), ..self.stage.look(0, antenna, flyer, state, NOON_S) }).collect();
        what(&looks)
    }

    fn plots(&self, turn: u64) -> Vec<Plot> {
        self.with_looks(turn, |looks| {
            let mut findings = Findings::default();
            OurModel.observe(looks, &mut findings);
            findings.plots
        })
    }

    /// Of a hundred turns, how many gave an echo.
    fn seen(&self) -> usize {
        (0..100).filter(|&turn| self.plots(turn).iter().any(|plot| plot.has_echo)).count()
    }

    fn reason(&self) -> Option<Reason> {
        self.with_looks(0, |looks| OurModel.examine(&looks[0]).echo.err())
    }
}

#[test]
fn an_aircraft_is_seen_where_the_wave_reaches_it() {
    let one = |flight: Flight| Sky::new("Approach", &[flight]);
    let coming = one(Flight::default());
    assert_eq!((coming.reason(), coming.seen()), (None, 100));
    assert!(matches!(one(Flight { range_nm: 70.0, ..Flight::default() }).reason(), Some(Reason::OutOfRange { .. })));
    assert!(matches!(one(Flight { range_nm: 1.0, ..Flight::default() }).reason(), Some(Reason::AboveBeam)));
    assert!(matches!(one(Flight { altitude_m: 8000.0, range_nm: 40.0, ..Flight::default() }).reason(), Some(Reason::AboveCeiling { .. })));
    let low = one(Flight { altitude_m: 100.0, range_nm: 50.0, ..Flight::default() });
    assert!(matches!(low.reason(), Some(Reason::Hidden { is_horizon: true, too_low_m, missing_db, .. }) if too_low_m > 0.0 && missing_db > 10.0), "{:?}", low.reason());
    assert_eq!(low.seen(), 0);
    let stealthy = one(Flight { kind: "F-117A", range_nm: 45.0, ..Flight::default() });
    assert!(matches!(stealthy.reason(), Some(Reason::WeakEcho { missing_db }) if missing_db > 3.0), "{:?}", stealthy.reason());
    assert!(stealthy.seen() < 20);
}

#[test]
fn the_chance_that_is_told_is_what_happens() {
    let (mut gaps, mut worst) = (Vec::new(), (0.0, String::new()));
    for (index, kind) in ["Su-27", "F-16C_50", "C-130", "MQ-9 Reaper", "F-117A"].into_iter().enumerate() {
        for range_nm in [25.0, 45.0, 58.0] {
            for heading_deg in [270.0, 225.0, 100.0] {
                let sky = Sky::new("Approach", &[Flight { kind, range_nm, heading_deg, bearing_deg: 60.0 + 40.0 * index as f64, altitude_m: 4000.0, ..Flight::default() }]);
                let machine = machine(sky.stage.sites[0].model.radar);
                let chance = sky.with_looks(0, |looks| Met::new(&looks[0], machine, walk_in(&mut None, &looks[0])).chance(machine, looks[0].model.radar));
                let gap = sky.seen() as f64 / 100.0 - chance;
                if gap.abs() > f64::abs(worst.0) {
                    worst = (gap, format!("{kind} at {range_nm} NM, {heading_deg} degrees: chance {chance:.2}, {gap:+.2} in truth"));
                }
                gaps.push(gap);
            }
        }
    }
    let mean = gaps.iter().map(|gap| gap.abs()).sum::<f64>() / gaps.len() as f64;
    assert!(mean < 0.12 && f64::abs(worst.0) < 0.45, "{mean:.3}, {}", worst.1);
}

#[test]
fn a_helicopter_that_hovers_becomes_ground_and_its_blades_show_it_to_old_radars() {
    let hovering = || Flight { kind: "Ka-50", tags: &["Air", "Rotorcraft"], speed_kt: 0.0, altitude_m: 500.0, range_nm: 12.0, ..Flight::default() };
    let modern = Sky::new("Approach", &[hovering()]);
    assert!(matches!(modern.reason(), Some(Reason::TooSlow { is_hovering: true, .. })), "{:?}", modern.reason());
    // a blade that flashes at the right moment, once in a while: never enough for a track
    assert!(modern.seen() < 5, "{}", modern.seen());
    // above the sea some heights lie between two lobes
    let seen = [400.0, 700.0, 1000.0, 1300.0].map(|altitude_m| Sky::new("p-19 s-125 sr", &[Flight { altitude_m, ..hovering() }]).seen());
    assert!(seen.iter().any(|count| *count > 5), "{seen:?}");
}

#[test]
fn a_radar_in_flight_sees_what_flies_under_it() {
    for (radar, nearest_nm) in [("E-3A", 10.0), ("A-50", 10.0), ("KJ-2000", 10.0), ("E-2C", 20.0), ("E-2D", 20.0)] {
        for altitude_m in [500.0, 5000.0] {
            for range_nm in [nearest_nm, 30.0] {
                let sky = Sky::with_mast(radar, 9000.0, &[Flight { altitude_m, range_nm, ..Flight::default() }]);
                assert!(sky.reason().is_none() && sky.seen() > 60, "{radar} at {altitude_m} m, {range_nm} NM: {:?}, {}", sky.reason(), sky.seen());
            }
        }
    }
    // too steep for a fan that is not moved: the reason and the coverage say the same
    let under = Sky::with_mast("E-2C", 9000.0, &[Flight { altitude_m: 500.0, range_nm: 12.0, ..Flight::default() }]);
    assert_eq!(under.reason(), Some(Reason::BelowBeam));
}

#[test]
fn an_aircraft_across_the_beam_of_a_radar_in_flight_is_taken_for_the_road_traffic() {
    let crossing = Sky::new("E-3A", &[Flight { heading_deg: 5.0, range_nm: 60.0, ..Flight::default() }]);
    assert!(matches!(crossing.reason(), Some(Reason::TooSlow { is_crossing: true, .. })), "{:?}", crossing.reason());
    assert_eq!(crossing.seen(), 0);
}

#[test]
fn a_transponder_needs_neither_echo_nor_speed_but_a_clear_view() {
    let coded = |range_nm: f64, altitude_m: f64| {
        let flight = Flight { heading_deg: 0.0, speed_kt: 300.0, range_nm, altitude_m, squawks: vec![(0.0, Some(4201))], ..Flight::default() };
        (0..20).filter(|&turn| Sky::new("Approach", &[Flight { squawks: flight.squawks.clone(), ..flight }]).plots(turn).iter().any(|plot| plot.code() == Some(4201))).count()
    };
    assert!(coded(20.0, 3000.0) > 17 && coded(100.0, 10_000.0) > 17);
    assert_eq!((coded(50.0, 100.0), coded(130.0, 10_000.0)), (0, 0));
}

#[test]
fn an_answer_comes_from_as_far_as_the_delay_of_its_transponder_says() {
    for index in 0..5 {
        let altitude_m = 3000.0 + f64::from(index);
        let sky = Sky::new("Approach", &[Flight { altitude_m, squawks: vec![(0.0, Some(4201))], ..Flight::default() }]);
        let truth_m = (20.0 * METRES_PER_NM).hypot(altitude_m - 25.0 - drop_m(20.0 * METRES_PER_NM));
        let gaps_m: Vec<f64> = sky.with_looks(0, |looks| {
            let mut findings = Findings::default();
            // the same aircraft, with the same transponder, turn after turn
            (0..400).for_each(|turn| OurModel.observe(&[Look { turn, ..looks[0] }], &mut findings));
            findings.plots.iter().filter(|plot| plot.code().is_some()).map(|plot| plot.slant_range_m - truth_m).collect()
        });
        let expected_m = answer::transponder_delay_us(chance::mix(sky.stage.flyers[0].entropy)) * 1e-6 * wave::LIGHT_MPS / 2.0;
        let mean_m = gaps_m.iter().sum::<f64>() / gaps_m.len() as f64;
        assert!(gaps_m.len() > 350 && (mean_m - expected_m).abs() < 6.0, "{mean_m} m for {expected_m}");
    }
}

#[test]
fn without_any_code_only_the_side_of_the_radar_answers_in_mode_4() {
    let answers = |side, squawks: Vec<(f64, Option<u16>)>, altitude_m, speed_kt| {
        let flight = Flight { side, squawks, altitude_m, speed_kt, heading_deg: 0.0, range_nm: 5.0, ..Flight::default() };
        let plots = Sky::new("Approach", &[flight]).plots(3);
        plots.iter().any(|plot| plot.is_friend())
    };
    assert!(answers(Some(Side::Blue), Vec::new(), 1000.0, 300.0));
    assert!(!answers(Some(Side::Red), Vec::new(), 1000.0, 300.0) && !answers(Some(Side::Neutral), Vec::new(), 1000.0, 300.0) && !answers(None, Vec::new(), 1000.0, 300.0));
    assert!(!answers(Some(Side::Blue), vec![(0.0, None)], 1000.0, 300.0), "its transponder is off");
    let parked_with_a_code = vec![(0.0, Some(4201))];
    assert!(!answers(Some(Side::Blue), parked_with_a_code, 10.0, 0.0) && !answers(Some(Side::Blue), Vec::new(), 10.0, 15.0), "parked, taxiing");
}

#[test]
fn an_aircraft_on_its_wheels_is_for_the_surface_radars() {
    let parked = Sky::new("Approach", &[Flight { altitude_m: 5.0, speed_kt: 10.0, range_nm: 3.0, ..Flight::default() }]);
    assert_eq!((0..20).map(|turn| parked.plots(turn).len()).sum::<usize>(), 0);
}

#[test]
fn a_slow_helicopter_near_the_ground_is_seen_or_there_is_a_reason() {
    let flying = |altitude_m: f64| Sky::new("Approach", &[Flight { kind: "Mi-24P", tags: &["Air", "Rotorcraft"], speed_kt: 45.0, altitude_m, range_nm: 4.0, ..Flight::default() }]);
    let above = flying(45.0);
    assert!(above.reason().is_none() && above.seen() > 60, "{:?}, {}", above.reason(), above.seen());
    let rolling = flying(10.0);
    assert!(matches!(rolling.reason(), Some(Reason::InGround { missing_db }) if missing_db >= 0.0) && rolling.seen() == 0, "{:?}", rolling.reason());
}

#[test]
fn aircraft_that_the_receiver_mixes_are_given_together() {
    for model in ["Approach", "55G6 EWR", "Stennis", "E-2C"].map(|kind| crate::model::radar_model(kind).unwrap()) {
        let Neighbourhood { across_deg, along_m } = OurModel.neighbourhood(model);
        let is_mixed = |range_m: f64, bearing_deg: f64| machine(model.radar).receiver.are_together((90_000.0, 10.0), (90_000.0 + range_m, 10.0 + bearing_deg));
        assert!(is_mixed(1.0, 0.0) && !is_mixed(along_m, 0.0) && !is_mixed(0.0, across_deg), "{}", model.shown_as());
    }
}

#[test]
fn two_aircraft_side_by_side_are_one_echo_and_apart_two() {
    let echoes = |apart_nm: f64| {
        let pair = [Flight::default(), Flight { range_nm: 20.0 + apart_nm, ..Flight::default() }];
        let sky = Sky::new("Approach", &pair);
        (0..40).map(|turn| sky.plots(turn).len()).sum::<usize>() as f64 / 40.0
    };
    assert!(echoes(0.03) < 1.1, "{}", echoes(0.03));
    assert!(echoes(0.6) > 1.8, "{}", echoes(0.6));
}

#[test]
fn a_radar_said_to_measure_speeds_tells_them() {
    for radar in wave::Radar::all().iter().filter(|radar| radar.measures_speed) {
        let (mut plots, mut told, mut farthest_mps) = (0, 0, 0f64);
        for index in 0..12 {
            let speed_kt = 250.0 + 20.0 * f64::from(index);
            let range_nm = (radar.instrumented_range_nm / 3.0).min(40.0) + 0.3 * f64::from(index);
            let sky = Sky::new(&radar.kinds[0], &[Flight { range_nm, speed_kt, altitude_m: 4000.0, ..Flight::default() }]);
            for plot in (0..10).flat_map(|turn| sky.plots(turn)) {
                plots += 1;
                if let Some(away) = plot.away {
                    told += 1;
                    farthest_mps = farthest_mps.max((away.away_mps + speed_kt * MPS_PER_KNOT).abs());
                }
            }
        }
        // one in four is enough to begin a track well; the elevation takes a little of the speed
        assert!(4 * told > plots && plots > 40 && farthest_mps < 15.0, "{}: {told} of {plots}, {farthest_mps:.0} m/s from the truth", radar.shown_as);
    }
}

#[test]
fn whoever_gave_the_echo_that_goes_with_an_answer_was_detected() {
    let pair = [Flight { squawks: vec![(0.0, Some(4201))], ..Flight::default() }, Flight { altitude_m: 3010.0, ..Flight::default() }];
    let sky = Sky::new("Approach", &pair);
    let detections = |turn: u64| {
        sky.with_looks(turn, |looks| {
            let mut findings = Findings::default();
            OurModel.observe(looks, &mut findings);
            assert_eq!(findings.plots.len(), 1, "the two are one echo, and it goes with the answer");
            findings.detected
        })
    };
    let of_the_silent_one = (0..50).filter(|&turn| detections(turn).contains(&1)).count();
    assert!((10..=40).contains(&of_the_silent_one), "{of_the_silent_one}");
}

#[test]
fn the_height_of_two_echoes_in_one_is_that_of_their_middle() {
    let at = |altitude_m: f64| Flight { altitude_m, range_nm: 30.0, ..Flight::default() };
    let sky = Sky::new("FPS-117", &[at(4000.0), at(7000.0)]);
    let machine = machine(sky.stage.sites[0].model.radar);
    let of_turn = |turn: u64| {
        sky.with_looks(turn, |looks| {
            let alike = |look: usize| Echoing { look, range_m: 55_560.0, bearing_deg: 90.0, strength: 1e4, phase_turns: 0.0, away_mps: -200.0, is_turning: false, amplitude: [1.0, 0.0] };
            play(looks, machine, &[alike(0), alike(1)], &mut Workspace::default(), &mut Probe::default())[0].plot.height.unwrap().altitude_ft * METRES_PER_FOOT
        })
    };
    let mean_m = (0..100).map(of_turn).sum::<f64>() / 100.0;
    assert!((mean_m - 5500.0).abs() < 100.0, "{mean_m}");
}

#[test]
fn a_plot_is_as_good_as_its_echo_is_strong() {
    let errors = |range_nm: f64| {
        let sky = Sky::new("Approach", &[Flight { range_nm, ..Flight::default() }]);
        let plots: Vec<Plot> = (0..60).flat_map(|turn| sky.plots(turn)).collect();
        assert!(plots.len() > 30);
        // against the truth, in the deviations that the plots announce
        let truth_m = (range_nm * METRES_PER_NM).hypot(3000.0 - 25.0 - drop_m(range_nm * METRES_PER_NM));
        let along = plots.iter().map(|plot| ((plot.slant_range_m - truth_m) / plot.error_along_m).powi(2)).sum::<f64>() / plots.len() as f64;
        let across = plots.iter().map(|plot| (plot.outwards[1] * plot.slant_range_m / plot.error_across_m).powi(2)).sum::<f64>() / plots.len() as f64;
        assert!((0.3..2.5).contains(&along) && (0.3..2.5).contains(&across), "{range_nm} NM: {along} {across}");
        plots.iter().map(|plot| plot.error_across_m).sum::<f64>() / plots.len() as f64 / range_nm
    };
    assert!(errors(55.0) >= errors(15.0));
}

#[test]
#[ignore = "a measure of speed, for a release build"]
fn speed_of_a_look() {
    for radar in ["Approach", "55G6 EWR", "FPS-117", "p-19 s-125 sr"] {
        let sky = Sky::new(radar, &[Flight::default()]);
        sky.plots(0);
        let start = std::time::Instant::now();
        const TURNS: u64 = 2000;
        let seen: usize = (0..TURNS).map(|turn| sky.plots(turn).len()).sum();
        println!("{radar}: {:.1} us a look, seen {seen} times of {TURNS}", start.elapsed().as_secs_f64() * 1e6 / TURNS as f64);
    }
}

/// One radar at Senaki, and aircraft everywhere over the hills around.
fn over_the_hills(radar: &str) -> Stage {
    let terrain = Terrain::parse(include_bytes!("../../../../samples/senaki.terrain")).unwrap();
    let aircraft = |index: u64| {
        let (bearing_deg, range_m) = (index as f64 * 137.5, 5000.0 + (index % 40) as f64 * 1500.0);
        let place = offset([0.0, 0.0], bearing_deg, range_m);
        let sample = |time_s: f64| Sample::new(time_s, offset(place, bearing_deg + 90.0, 100.0 * (time_s - NOON_S)), terrain.height_m(place) + 150.0, bearing_deg + 90.0);
        Object { id: ObjectId(index + 1), kind: "Su-25T".into(), tags: vec!["Air".into()], side: Some(Side::Red), samples: vec![sample(0.0), sample(400.0)], ..Object::default() }
    };
    let recording = Recording { duration_s: 400.0, objects: (0..200).map(aircraft).collect(), ..Recording::default() };
    let station = Station { name: "Test".into(), kind: radar.into(), mount: Mount::Fixed { position: [0.0, 0.0], mast_m: 25.0 }, side: Side::Blue };
    Stage::new(Arc::new(World { recording, terrain: terrain.clone(), stations: vec![station], airports: Vec::new() }), Side::Blue)
}

/// Rule 1: what the ground sends back must not gather around who is hidden there.
#[test]
fn the_ground_alone_makes_no_plot_around_an_aircraft_that_sends_nothing_back() {
    for radar in ["p-19 s-125 sr", "55G6 EWR", "Hawk sr", "Approach"] {
        let stage = over_the_hills(radar);
        let machine = machine(stage.sites[0].model.radar);
        let antenna = stage.antenna_at(&stage.sites[0], NOON_S).unwrap();
        let (mut workspace, mut found) = (Workspace::default(), 0);
        for flyer in &stage.flyers {
            let state = stage.world.recording.objects[flyer.object].state_at(NOON_S).unwrap();
            for turn in 0..20 {
                let look = Look { turn, ..stage.look(0, antenna, flyer, &state, NOON_S) };
                let (range_m, bearing_deg) = (distance_m(antenna.position, state.position), bearing_deg(antenna.position, state.position));
                let silent = Echoing { look: 0, range_m, bearing_deg, strength: 1e-12, phase_turns: 0.0, away_mps: 0.0, is_turning: false, amplitude: [0.0; 2] };
                found += play(&[look], machine, &[silent], &mut workspace, &mut Probe::default()).len();
            }
        }
        assert_eq!(found, 0, "{radar}");
    }
}

#[test]
fn the_ground_beside_an_aircraft_is_as_far_along_the_ray_as_it_is() {
    let mut stage = over_the_hills("Approach");
    let world = Arc::make_mut(&mut stage.world);
    // 7 km up, where the hills nearby stand under it and not beside it
    world.recording.objects.iter_mut().flat_map(|object| &mut object.samples).for_each(|sample| sample.altitude_m = 7000.0);
    let machine = machine(stage.sites[0].model.radar);
    let antenna = stage.antenna_at(&stage.sites[0], NOON_S).unwrap();
    let mut elsewhere = 0;
    for flyer in &stage.flyers {
        let state = stage.world.recording.objects[flyer.object].state_at(NOON_S).unwrap();
        let look = stage.look(0, antenna, flyer, &state, NOON_S);
        let met = Met::new(&look, machine, walk_in(&mut None, &look));
        let level = |range_m: f64| look.stand.ground().unwrap().level(met.bearing_deg, range_m);
        let expected = if met.volume.is_ok() { level(met.slant_m) } else { Default::default() };
        // the bearing is worked out twice: at the edge of a patch of ground, it may fall in the next one
        elsewhere += usize::from((met.ground.land, met.ground.sea) != (expected.land, expected.sea));
    }
    assert!(elsewhere <= 2, "{elsewhere} of {}", stage.flyers.len());
}

/// What Debrief says at each picture is worked out by a sum: it must agree with the chance that takes longer.
#[test]
fn what_an_echo_lacks_agrees_with_its_chance() {
    for radar in ["Approach", "p-19 s-125 sr", "55G6 EWR", "Stennis"] {
        let stage = over_the_hills(radar);
        let machine = machine(stage.sites[0].model.radar);
        let antenna = stage.antenna_at(&stage.sites[0], NOON_S).unwrap();
        for flyer in &stage.flyers {
            let state = stage.world.recording.objects[flyer.object].state_at(NOON_S).unwrap();
            let look = stage.look(0, antenna, flyer, &state, NOON_S);
            let met = Met::new(&look, machine, walk_in(&mut None, &look));
            assert_eq!(met.is_seen(machine, look.model.radar), met.chance(machine, look.model.radar) >= EVEN_CHANCE, "{radar}");
            let lacked_db = match OurModel.examine(&look).echo {
                Err(Reason::WeakEcho { missing_db } | Reason::BetweenLobes { missing_db } | Reason::InGround { missing_db } | Reason::BlindSpeed { missing_db, .. }) => missing_db,
                _ => continue,
            };
            // with so much more and a little, it is seen
            let strength = met.mean_strength(machine, look.model.radar) * from_db(lacked_db + ROUGH_DB);
            assert!(lacked_db > 0.0 && machine.receiver.chance_to_see(strength, met.ground, Some(met.away_mps)) >= EVEN_CHANCE, "{radar}: {lacked_db}");
        }
    }
}
