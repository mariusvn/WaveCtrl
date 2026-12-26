//! The whole recording at a glance, for the timeline: replayed once more on a thread of its own.

use crate::session::Session;
use picture::Command;
use radar::Replay;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

/// A conflict shorter than this may be missed: it is a drawing of a few points.
const STEP_S: f64 = 5.0;
/// Orders often come several at once (the wheel over a level): only the last state is worth a replay.
const PAUSE_AFTER_ORDER: Duration = Duration::from_millis(400);

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Found {
    /// From and to, in seconds.
    pub conflicts: Vec<(f64, f64)>,
}

pub struct Summary {
    world: Arc<world::World>,
    commands: Vec<Command>,
    receiver: Receiver<Found>,
    pub found: Found,
    /// The thread holds the other end, and stops when this one is gone.
    _is_wanted: Arc<()>,
}

impl Summary {
    /// `former`: what was known before the last orders. It stays on the timeline until this one is ready.
    pub fn start(session: &Session, former: Option<&Summary>, ctx: &egui::Context) -> Summary {
        let (sender, receiver) = channel();
        let is_wanted = Arc::new(());
        let wanted = Arc::downgrade(&is_wanted);
        let former = former.filter(|former| former.is_about(session));
        let pause = if former.is_some() { PAUSE_AFTER_ORDER } else { Duration::ZERO };
        let world = session.player.world.clone();
        let (board, plans, chart, ctx) = (session.board.clone(), session.plans.clone(), session.chart.clone(), ctx.clone());
        let (replayed, duration_s, side) = (world.clone(), session.duration_s, session.player.side);
        std::thread::spawn(move || {
            std::thread::sleep(pause);
            if wanted.strong_count() == 0 {
                return;
            }
            let mut replay = Replay::new(replayed, side);
            let steps = (0..=(duration_s / STEP_S) as u32).map(|step| step as f64 * STEP_S);
            let mut found = Found::default();
            for time_s in steps {
                if wanted.strong_count() == 0 {
                    return;
                }
                let contacts = picture::flight::contacts(&replay.picture_at(time_s), &plans, &board.works_at(time_s));
                if picture::conflict::find(&contacts, &chart.airfields, picture::conflict::Minima::default()).is_empty() {
                    continue;
                }
                match found.conflicts.last_mut().filter(|last| time_s - last.1 <= STEP_S) {
                    Some(last) => last.1 = time_s,
                    None => found.conflicts.push((time_s, time_s)),
                }
            }
            // the window may have gone to another recording meanwhile
            let _ = sender.send(found);
            ctx.request_repaint();
        });
        Summary { world, commands: session.board.all().to_vec(), receiver, found: former.map(|former| former.found.clone()).unwrap_or_default(), _is_wanted: is_wanted }
    }

    pub fn is_about(&self, session: &Session) -> bool {
        Arc::ptr_eq(&self.world, &session.player.world)
    }

    /// Whether it is that of this recording with these commands.
    pub fn is_of(&self, session: &Session) -> bool {
        self.is_about(session) && self.commands == session.board.all()
    }

    pub fn receive(&mut self) {
        if let Ok(found) = self.receiver.try_recv() {
            self.found = found;
        }
    }
}
