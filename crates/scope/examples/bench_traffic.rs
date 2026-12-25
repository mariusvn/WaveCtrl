//! CPU time of `Traffic::draw` for 500 aircraft with labels on a large screen, without a window:
//! `cargo run --release -p scope --example bench_traffic`

use egui::{Pos2, Rect, vec2};
use picture::geometry::{MPS_PER_KNOT, offset};
use picture::{Chart, Contact, ControlState, FlightPlan, HISTORY_LENGTH, HISTORY_STEP_S, Source, Track, Work};
use scope::label::LabelProfile;
use scope::map::Layers;
use scope::traffic::{Scene, Traffic};
use scope::{Canvas, Theme, View};
use std::sync::Arc;
use std::time::Instant;

const AIRCRAFT: usize = 500;
const FRAMES: usize = 600;
const FRAME_S: f32 = 1.0 / 144.0;
/// The recording plays faster than real time, so that labels have reasons to move.
const PLAYING_SPEED: f64 = 8.0;

fn main() {
    let theme = Theme::night();
    let layers = Layers::default();
    let chart = Chart::default();
    let profile = LabelProfile::night();
    // built at the first letter, once in the life of the program
    scope::font::atlas();
    println!("{AIRCRAFT} aircraft, 2560 x 1440, {FRAMES} frames at {PLAYING_SPEED}x");
    for zoom in [1.0, 2.0, 3.0, 4.0] {
        let mut view = View { rect: Rect::from_min_size(Pos2::ZERO, vec2(2560.0, 1440.0)), ..View::default() };
        let mut contacts = crowd(&view);
        view.metres_per_point /= zoom;
        // as many names as a busy map has, everywhere on the screen
        let name = |i: usize| Rect::from_min_size(Pos2::new((i % 8) as f32 * 320.0 + 60.0, (i / 8) as f32 * 240.0 + 40.0), vec2(55.0, 14.0));
        let quiet_areas: Vec<Rect> = (0..48).map(name).collect();
        let mut traffic = Traffic::default();
        let mut canvas = Canvas::new();
        let mut times_us = Vec::with_capacity(FRAMES);
        for frame in 0..FRAMES {
            for contact in &mut contacts {
                let velocity_mps = contact.track.velocity_mps;
                for axis in 0..2 {
                    contact.track.position[axis] += velocity_mps[axis] * FRAME_S as f64 * PLAYING_SPEED;
                }
            }
            let scene = Scene {
                view: &view,
                theme: &theme,
                layers: &layers,
                profile: &profile,
                contacts: &contacts,
                time_s: frame as f64 * FRAME_S as f64 * PLAYING_SPEED,
                conflicts: &[],
                selected: None,
                hovered: None,
                speaking: None,
                obstacles: &[],
                quiet_areas: &quiet_areas,
                variation_deg: 6.0,
                day_start_s: 0.0,
                bullseye: None,
                chart: &chart,
                delta_s: FRAME_S,
            };
            canvas.clear();
            let start = Instant::now();
            traffic.draw(&mut canvas, &scene);
            times_us.push(start.elapsed().as_secs_f64() * 1e6);
        }
        let first_us = times_us.remove(0);
        times_us.sort_by(f64::total_cmp);
        println!(
            "zoom {zoom}: median {:.0} us, 99 % {:.0} us, worst {:.0} us, first frame {first_us:.0} us, {} shapes",
            times_us[times_us.len() / 2],
            times_us[times_us.len() * 99 / 100],
            times_us[times_us.len() - 1],
            canvas.instances.len()
        );
    }
}

fn crowd(view: &View) -> Vec<Contact> {
    let mut seed = 7u32;
    let mut chance = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f64 / (1u32 << 24) as f64
    };
    let states = [ControlState::Assumed, ControlState::Announced, ControlState::NotConcerned, ControlState::NotConcerned, ControlState::Concerned];
    (0..AIRCRAFT)
        .map(|i| {
            let position = view.to_flat(view.rect.lerp_inside(vec2(chance() as f32, chance() as f32)));
            let course_deg = chance() * 360.0;
            let velocity_mps = offset([0.0, 0.0], course_deg, (150.0 + chance() * 330.0) * MPS_PER_KNOT);
            let history = (1..=HISTORY_LENGTH).map(|step| offset(position, course_deg + 180.0, velocity_mps[0].hypot(velocity_mps[1]) * HISTORY_STEP_S * step as f64)).collect();
            let track = Track {
                number: i as u32,
                position,
                velocity_mps,
                has_velocity: true,
                altitude_ft: Some((chance() * 350.0).round() * 100.0),
                climb_fpm: Some((chance() - 0.5) * 3000.0),
                source: Source::Both,
                history,
                ..Track::default()
            };
            let plan = FlightPlan {
                callsign: format!("CREW{i}"),
                short_type: "F16C".into(),
                next_sector: "KC".into(),
                exit_point: "DELVO".into(),
                exit_level: Some(180),
                ..FlightPlan::default()
            };
            let state = states[i % states.len()];
            let cleared_level = (state == ControlState::Assumed).then_some(200);
            Contact { track, plan: (i % 3 != 0).then(|| Arc::new(plan)), work: Work { state, cleared_level, ..Work::default() } }
        })
        .collect()
}
