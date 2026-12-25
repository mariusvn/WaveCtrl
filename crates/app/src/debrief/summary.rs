//! The whole recording at a glance, for the timeline: replayed once more on a thread of its own.

use crate::session::Session;
use picture::Command;
use radar::Replay;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use world::Side;

/// A conflict shorter than this may be missed: it is a drawing of a few points.
const STEP_S: f64 = 5.0;

#[derive(Default, Debug, PartialEq)]
pub struct Found {
    /// From and to, in seconds.
    pub conflicts: Vec<(f64, f64)>,
}

pub struct Summary {
    world: Arc<world::World>,
    commands: Vec<Command>,
    receiver: Receiver<Found>,
    pub found: Found,
}

impl Summary {
    pub fn start(session: &Session, ctx: &egui::Context) -> Summary {
        let (sender, receiver) = channel();
        let world = session.player.world.clone();
        let (board, plans, ctx) = (session.board.clone(), session.plans.clone(), ctx.clone());
        let (replayed, duration_s) = (world.clone(), session.duration_s);
        std::thread::spawn(move || {
            let mut replay = Replay::new(replayed, Side::Blue);
            let steps = (0..=(duration_s / STEP_S) as u32).map(|step| step as f64 * STEP_S);
            let mut found = Found::default();
            for time_s in steps {
                let contacts = picture::flight::contacts(&replay.picture_at(time_s), &plans, &board.works_at(time_s));
                if picture::conflict::find(&contacts).is_empty() {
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
        Summary { world, commands: session.board.all().to_vec(), receiver, found: Found::default() }
    }

    /// Whether it is that of this recording with these commands.
    pub fn is_of(&self, session: &Session) -> bool {
        Arc::ptr_eq(&self.world, &session.player.world) && self.commands == session.board.all()
    }

    pub fn receive(&mut self) {
        if let Ok(found) = self.receiver.try_recv() {
            self.found = found;
        }
    }
}
