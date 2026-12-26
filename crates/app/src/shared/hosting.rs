//! The host in this program: it takes the mission that was followed, makes the picture of each side that somebody asks for, and gives them
//! to `together::Host`. The window then joins its own session like everybody else.

use super::positions::first_positions;
use crate::connect::{self, Source};
use crate::control::dcs_towers;
use crate::player::{Aboard, Ending, Moment, OtherSide};
use crate::session::Session;
use picture::{AreaState, Chart, CheckIn, Procedures};
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
use together::{DEFAULT_PORT, Field, Host, Mission, OpenPort, Room, Router, SIDES, Snapshot, Step};

const LOOK_EVERY: Duration = Duration::from_millis(40);

pub struct Hosting {
    pub host: Arc<Host>,
    pub name: String,
    router: Option<OpenPort>,
    pub local: Ipv4Addr,
    /// The address seen from outside, typed by who opened the port by hand.
    pub typed_address: String,
    is_over: Arc<AtomicBool>,
    returned: Receiver<Session>,
}

pub struct Wishes {
    pub name: String,
    pub port: u16,
    /// Those of a host that never changes.
    pub keys: Option<[[u8; 3]; SIDES]>,
    /// Where the rooms are kept in case of a crash.
    pub folder: Option<PathBuf>,
    /// Whether the router is asked for a port.
    pub asks_router: bool,
}

/// What the thread that makes the pictures reads.
struct Kitchen {
    host: Arc<Host>,
    chart: Arc<Chart>,
    procedures: Option<Procedures>,
    source: Option<Source>,
    is_over: Arc<AtomicBool>,
}

impl Hosting {
    /// `session`: what everybody will see. `published_chart`: that of the program, for the next mission.
    pub fn open(session: Session, wishes: Wishes, published_chart: Arc<Chart>, procedures: Option<Procedures>, source: Option<Source>, changed: impl Fn() + Send + 'static) -> Result<Hosting, (Box<Session>, String)> {
        let host = match Host::open(&wishes.name, if wishes.port == 0 { DEFAULT_PORT } else { wishes.port }, wishes.keys, wishes.folder) {
            Ok(host) => Arc::new(host),
            Err(error) => return Err((Box::new(session), error.to_string())),
        };
        let is_over: Arc<AtomicBool> = Arc::default();
        let (sender, returned) = channel();
        let kitchen = Kitchen { host: host.clone(), chart: published_chart, procedures, source, is_over: is_over.clone() };
        std::thread::spawn(move || {
            // the window may be closed already
            let _ = sender.send(kitchen.work(session));
        });
        let router = wishes.asks_router.then(|| together::open_port(host.port(), changed));
        Ok(Hosting { host, name: wishes.name, router, local: together::own_address().unwrap_or(Ipv4Addr::LOCALHOST), typed_address: String::new(), is_over, returned })
    }

    pub fn router(&self) -> Option<Router> {
        self.router.as_ref().map(OpenPort::state)
    }

    pub fn ask_router_again(&mut self, changed: impl Fn() + Send + 'static) {
        self.router = None;
        self.router = Some(together::open_port(self.host.port(), changed));
    }

    /// Blue, then red.
    pub fn code(&self, side: usize) -> String {
        let (public, port) = match self.router() {
            Some(Router::Open(public, port)) => (Some(public), port),
            _ => (self.typed_address.trim().parse().ok(), self.host.port()),
        };
        self.host.code_at(side, public, self.local, port).to_string()
    }

    /// Closes it for everybody; the mission goes on for this window alone.
    pub fn close(self) -> Option<Session> {
        self.is_over.store(true, Ordering::Relaxed);
        self.returned.recv_timeout(Duration::from_secs(5)).ok()
    }
}

impl Drop for Hosting {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Relaxed);
    }
}

fn snapshot_of(moment: &Moment) -> Snapshot {
    let live = moment.live.as_ref();
    Snapshot {
        picture: picture::Picture::clone(&moment.picture),
        speaking: moment.speaking.clone(),
        speaking_on_ground: moment.speaking_on_ground.clone(),
        behind_s: live.map_or(0.0, |live| live.behind_s),
        silence_s: live.and_then(|live| live.silence_s),
    }
}

impl Kitchen {
    fn is_wanted(&self) -> bool {
        !self.is_over.load(Ordering::Relaxed)
    }

    fn work(&self, mut session: Session) -> Session {
        while self.is_wanted() {
            if !self.serve(&session) {
                break;
            }
            // the mission is over, and the server flies another one
            let next = self.source.as_ref().and_then(|source| connect::follow_again(source, &self.chart, || self.is_wanted()));
            match next {
                Some(next) => session = next,
                None => break,
            }
        }
        session
    }

    /// Gives the pictures of one mission. Returns whether another one begins.
    fn serve(&self, session: &Session) -> bool {
        let towers = dcs_towers::of_chart(&session.chart);
        let own = usize::from(session.side_is_red());
        let other = 1 - own;
        let mission = Mission {
            title: session.title.clone(),
            start_unix_s: session.start_unix_s,
            chart: Chart::clone(&session.chart),
            placement: session.chart.placement.clone(),
            centre: session.centre(),
            is_red: session.side_is_red(),
        };
        let mut first = first_positions(&session.chart, self.procedures.as_ref(), &towers);
        // those who are there already
        let checked_in: Vec<CheckIn> = session.contacts.iter().filter_map(|contact| contact.work.handover.check_in.clone()).filter(|check_in| check_in.is_cleared).collect();
        for area in &mut first.areas {
            for check_in in checked_in.iter().filter(|check_in| check_in.areas.contains(&area.name)) {
                (area.state, area.until_s) = (AreaState::Hot, area.until_s.max(check_in.until_s));
            }
        }
        let orders = session.first_orders();
        let room = Room {
            positions: first.positions,
            areas: first.areas,
            plans: session.plans.iter().map(|plan| picture::FlightPlan::clone(plan)).collect(),
            steps: if orders.is_empty() { Vec::new() } else { vec![Step { number: 1, by: 0, position: String::new(), commands: orders }] },
            fields: session.exercise.weather.iter().map(|weather| Field { weather: weather.clone(), ..Field::default() }).collect(),
            next_number: 2,
            ..Room::default()
        };
        self.host.begin(own, mission, Some(room));
        self.host.show(own, snapshot_of(&session.player.moment()));

        let mut last_number = 0;
        let mut other_asked: Option<Receiver<Result<OtherSide, String>>> = None;
        let mut other_side: Option<OtherSide> = None;
        while self.is_wanted() {
            std::thread::sleep(LOOK_EVERY);
            let wanted = self.host.wanted();
            if let Some(pilots) = wanted.aboard {
                session.player.tell_aboard(pilots.into_iter().map(Aboard::from).collect());
            }
            if wanted.sides[other] && other_side.is_none() && other_asked.is_none() {
                other_asked = Some(session.player.other_side(&self.chart));
            }
            if let Some(Ok(answer)) = other_asked.as_ref().map(Receiver::try_recv) {
                other_asked = None;
                if let Ok(side) = answer {
                    self.begin_other(other, session, &side, &towers);
                    other_side = Some(side);
                }
            }
            if session.player.moment_number() == last_number {
                continue;
            }
            let moment = session.player.moment();
            last_number = moment.number;
            self.host.show(own, snapshot_of(&moment));
            if let Some(side) = &other_side {
                self.host.show(other, snapshot_of(&side.moment()));
            }
            if moment.ending == Some(Ending::OtherMission) {
                return true;
            }
        }
        false
    }

    /// The other side of the same mission: other radars, another bullseye, and nothing of what the first one knows.
    fn begin_other(&self, side: usize, session: &Session, made: &OtherSide, towers: &[dcs_towers::Tower]) {
        let opened = &made.opened;
        let first = first_positions(&opened.chart, self.procedures.as_ref(), towers);
        let mission = Mission {
            title: session.title.clone(),
            start_unix_s: session.start_unix_s,
            chart: Chart::clone(&opened.chart),
            placement: opened.chart.placement.clone(),
            centre: opened.centre(),
            is_red: side == 1,
        };
        self.host.begin(side, mission, Some(Room { positions: first.positions, areas: first.areas, ..Room::default() }));
        self.host.show(side, snapshot_of(&made.moment()));
    }
}
