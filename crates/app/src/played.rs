//! The sample played from end to end through the radars and the scope, as the window does it.

use crate::session::{self, Session};
use egui::{Rect, Vec2};
use picture::{Chart, ControlState, Order, Subject};
use scope::label::LabelProfile;
use scope::map::Layers;
use scope::traffic::{Scene, Traffic};
use scope::{Canvas, Theme, View};
use std::collections::HashMap;
use std::path::Path;

fn chart() -> Chart {
    ron::from_str::<Chart>(include_str!("../data/georgia.ron")).unwrap().from_nautical()
}

fn sample(chart: &Chart) -> session::Opened {
    session::open(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/senaki.acmi")), chart).unwrap()
}

#[test]
fn labels_of_the_sample_neither_overlap_nor_jump() {
    let chart = chart();
    let opened = sample(&chart);
    let mut replay = radar::Replay::new(opened.world.clone(), world::Side::Blue);
    let plans: Vec<_> = opened.exercise.plans.iter().cloned().map(std::sync::Arc::new).collect();
    let board = picture::Board::new(opened.exercise.commands.clone());
    let (view, theme, profile, layers) = (View::default(), Theme::night(), LabelProfile::night(), Layers::default());
    let mut traffic = Traffic::default();
    let mut former: HashMap<Subject, Vec2> = HashMap::new();
    let (mut moved, mut greatest_move, mut shown) = (0.0, 0.0_f32, 0);
    const STEPS: u32 = 900;
    for second in 0..STEPS {
        let time_s = second as f64;
        let picture = replay.picture_at(time_s);
        let contacts = picture::flight::contacts(&picture, &plans, &board.works_at(time_s));
        let conflicts = picture::conflict::find(&contacts, &chart.airfields, picture::conflict::Minima::default());
        let scene = |delta_s| Scene {
            view: &view,
            theme: &theme,
            layers: &layers,
            profile: &profile,
            contacts: &contacts,
            time_s,
            conflicts: &conflicts,
            selected: None,
            hovered: None,
            speaking: None,
            obstacles: &[],
            quiet_areas: &[],
            variation_deg: 0.0,
            day_start_s: 0.0,
            bullseye: chart.bullseye,
            chart: &chart,
            delta_s,
        };
        // a second of frames: the glides are over
        for _ in 0..10 {
            traffic.draw(&mut Canvas::new(), &scene(0.1));
        }
        let mut rects: Vec<Rect> = Vec::new();
        let mut now: HashMap<Subject, Vec2> = HashMap::new();
        for contact in &contacts {
            let symbol = view.to_screen(contact.track.position);
            let Some(rect) = traffic.label_rect(&contact.subject()).filter(|_| view.rect.contains(symbol)) else {
                // whoever is being worked on is never left without a label
                assert!(contact.work.state != ControlState::Assumed || !view.rect.contains(symbol), "{} at {time_s} s", contact.name());
                continue;
            };
            let overlapped = rects.iter().find(|other| other.shrink(0.5).intersects(rect.shrink(0.5)));
            assert!(overlapped.is_none(), "{} is over another label at {time_s} s", contact.name());
            rects.push(rect);
            let offset = rect.min - symbol;
            if let Some(before) = former.get(&contact.subject()) {
                let step = (offset - *before).length();
                moved += step;
                greatest_move = greatest_move.max(step);
            }
            now.insert(contact.subject(), offset);
        }
        shown += rects.len();
        former = now;
    }
    let moved_per_label_and_minute = moved / (shown as f32 / 60.0);
    println!("{:.1} labels a second, {moved_per_label_and_minute:.1} points moved per label and minute, {greatest_move:.0} at most", shown as f32 / STEPS as f32);
    assert!(moved_per_label_and_minute < 60.0 && greatest_move < 250.0, "{moved_per_label_and_minute} {greatest_move}");
}

/// HAWG41 from its first call to the tower, with the command line as only tool.
#[test]
fn an_approach_is_controlled_from_start_to_end() {
    let chart = chart();
    let mut session = Session::new(sample(&chart), 60.0, || {});
    // what the exercise did is undone: everything is ours to do
    session.board = picture::Board::default();
    let hawg = Subject::Callsign("HAWG41".into());
    let mut order = |time_s: f64, line: &str| {
        session.player.jump(time_s);
        while session.time_s() != time_s {
            std::thread::sleep(std::time::Duration::from_millis(1));
            session.update();
        }
        let understood = crate::work::command_line::parse(line, &session.contacts, None, &chart).unwrap();
        understood.orders.into_iter().for_each(|order| session.give(&understood.subject, order));
        session.contact(&hawg).unwrap().work.clone()
    };
    assert_eq!(order(60.0, "HAWG41 A C060 H070").state, ControlState::Assumed);
    let work = order(180.0, "HAWG C030 S160");
    assert_eq!((work.cleared_level, work.heading, work.speed), (Some(30), Some(70), Some(160)));
    assert_eq!(order(300.0, "HAWG41 D KBL").direct.as_deref(), Some("KBL"));
    let work = order(420.0, "HAWG41 T TW");
    assert_eq!((work.state, work.transferred_to.as_deref()), (ControlState::Concerned, Some("TW")));
    // going back in time takes the orders back
    assert_eq!(session.board.until(200.0).len(), 5);
    assert!(session.board.all().iter().any(|command| command.order == Order::Transfer("TW".into())));
}
