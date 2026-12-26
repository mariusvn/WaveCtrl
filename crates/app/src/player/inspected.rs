//! What the interface asked to see of the radars, besides their picture: raw video, one bearing, one aircraft. The radars' thread says
//! what the beams passed over; the pictures are worked out on threads of their own and join the moment when they are ready.
//!
//! Rule 1: of a mission that goes on, there is no `EchoStudy` and there are no `Attempts`, whatever is asked.

use super::Moment;
use crate::latest::Latest;
use picture::geometry::{bearing_deg, distance_m};
use picture::{Flat, Picture, RadarState, RadarStatus, Track};
use radar::Replay;
use radar::inspection::draft::{self, Passage, Site, Surroundings, Truth, TurnOfVideo};
use radar::inspection::{Aim, Attempts, Beam, EchoStudy, Video};
use scope::PolarImage;
use std::sync::{Arc, Mutex};
use world::{ObjectId, Side, World};

/// Of a radar that moves, what surrounds it is worked out again only this far from where it was.
const MOVED_M: f64 = 2000.0;
const TURNS_STUDIED: usize = 25;
const TURNS_ATTEMPTED: usize = 15;
/// Turns of video kept: those of a question, and one more for a step back.
const TURNS_KEPT: usize = 4;
/// What came from a mission may be drawn a second late: the beam then never passes over what is not known yet.
pub const LIVE_DELAY_S: f64 = 1.0;
/// How much the smaller copies of a picture keep of its strongest cells.
const RAW_PEAKS: f32 = 0.35;
const FILTERED_PEAKS: f32 = 0.85;
/// An aircraft that no radar has is known by its type and its place: in a second it goes no farther than this.
const SAME_AIRCRAFT_M: f64 = 1500.0;
/// A track is not always where its aircraft is: in a turn, or behind a ridge.
const TRACKED_WITHIN_M: f64 = 4000.0;

/// The raw video of one turn and of the one before, ready to be drawn.
pub struct VideoPicture {
    pub video: Video,
    pub raw: PolarImage,
    pub filtered: PolarImage,
}

impl VideoPicture {
    fn new(video: Video) -> VideoPicture {
        let image = |turns: &radar::inspection::TwoTurns, peaks: f32| PolarImage::with_peaks(video.cells, video.bearings, &turns.now, &turns.before, peaks);
        // once the ground is gone, what is left is echoes of a few cells
        VideoPicture { raw: image(&video.raw, RAW_PEAKS), filtered: image(&video.filtered, FILTERED_PEAKS), video }
    }
}

/// What is wanted now. The moment holds a copy: an answer to an older wish is thrown away.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wishes {
    /// Index in `Picture::radars` of the radar whose video is shown.
    pub watched: Option<usize>,
    pub inspected: Option<(usize, Aim)>,
    /// Debrief: the aircraft of which one wants to know why nobody saw it, by its type and its place.
    pub explained: Option<(String, Flat)>,
}

#[derive(Clone, PartialEq)]
struct VideoQuestion {
    radar: usize,
    status: RadarStatus,
    number: usize,
    /// Three turns, with when each began: the first two are drawn, then the last two.
    turns: Vec<(i64, f64, Vec<Passage>)>,
}

#[derive(Clone, PartialEq)]
struct EchoQuestion {
    radar: usize,
    status: RadarStatus,
    number: usize,
    aim: Aim,
    bearing_deg: f64,
    turn: i64,
    time_s: f64,
    /// Of that turn.
    around: Vec<Passage>,
    /// The truth: never of a mission that goes on.
    study: Option<(Vec<Passage>, Truth)>,
}

#[derive(Clone, PartialEq)]
struct AttemptsQuestion {
    explained: (String, Flat),
    by_radar: Vec<(RadarStatus, usize, Vec<Passage>)>,
}

/// What surrounds the last radar that was looked at.
#[derive(Default)]
struct Ground(Option<(String, Arc<Surroundings>)>);

impl Ground {
    fn around(&mut self, world: &World, radar: &RadarStatus) -> Arc<Surroundings> {
        match &self.0 {
            Some((name, around)) if *name == radar.name && distance_m(around.from, radar.position) < MOVED_M => around.clone(),
            _ => {
                let around = Arc::new(Surroundings::new(&world.terrain, radar));
                self.0 = Some((radar.name.clone(), around.clone()));
                around
            }
        }
    }
}

/// Puts an answer in the moment, unless something else is wanted by now.
#[derive(Clone)]
pub(super) struct Giver {
    pub moment: Arc<Mutex<Moment>>,
    pub repaint: Arc<dyn Fn() + Send + Sync>,
}

impl Giver {
    fn holds(&self, what: impl FnOnce(&Moment) -> bool) -> bool {
        what(&self.moment.lock().expect("the interface does not panic while reading"))
    }

    fn give(&self, put: impl FnOnce(&mut Moment) -> bool) {
        let is_wanted = {
            let mut moment = self.moment.lock().expect("the interface does not panic while reading");
            let is_wanted = put(&mut moment);
            moment.number += u64::from(is_wanted);
            is_wanted
        };
        if is_wanted {
            (self.repaint)();
        }
    }
}

/// On the radars' thread.
pub(super) struct Inspected {
    pub wishes: Wishes,
    side: Side,
    video: Latest<VideoQuestion>,
    echo: Latest<EchoQuestion>,
    attempts: Latest<AttemptsQuestion>,
    /// What was last asked of them, not to ask it twice.
    last_video: Option<VideoQuestion>,
    last_echo: Option<EchoQuestion>,
    last_attempts: Option<AttemptsQuestion>,
    /// The aircraft that no radar has and that one follows, once it was found.
    followed: Option<(Aim, ObjectId)>,
}

impl Inspected {
    /// `world`: only its terrain is read.
    pub fn new(world: Arc<World>, side: Side, giver: Giver) -> Inspected {
        Inspected {
            wishes: Wishes::default(),
            side,
            video: Latest::new(answer_video(world.clone(), giver.clone())),
            echo: Latest::new(answer_echo(world.clone(), giver.clone())),
            attempts: Latest::new(answer_attempts(world, giver)),
            last_video: None,
            last_echo: None,
            last_attempts: None,
            followed: None,
        }
    }

    /// Asks what is wanted for this picture, if it changed. `is_live`: the mission goes on.
    pub fn follow(&mut self, replay: &Replay, picture: &Picture, is_live: bool) {
        let video = self.video_question(replay, picture, is_live);
        if video != self.last_video {
            if let Some(question) = &video {
                self.video.ask(question.clone());
            }
            self.last_video = video;
        }
        let echo = self.echo_question(replay, picture, is_live);
        if echo != self.last_echo {
            if let Some(question) = &echo {
                self.echo.ask(question.clone());
            }
            self.last_echo = echo;
        }
        let attempts = if is_live { None } else { self.attempts_question(replay, picture) };
        if attempts != self.last_attempts {
            if let Some(question) = &attempts {
                self.attempts.ask(question.clone());
            }
            self.last_attempts = attempts;
        }
    }

    fn video_question(&self, replay: &Replay, picture: &Picture, is_live: bool) -> Option<VideoQuestion> {
        let radar = self.wishes.watched?;
        let (site, status) = working_radar(replay.world(), self.side, picture, radar)?;
        // of a recording, a turn is known whole: it is asked once
        let last = self.last_video.as_ref().filter(|last| !is_live && last.radar == radar && last.number == site.number() && last.turns[1].0 == site.turn_at(picture.time_s));
        if let Some(last) = last {
            return Some(last.clone());
        }
        let (first, until_s) = if is_live { (site.turn_at(picture.time_s - LIVE_DELAY_S), picture.time_s) } else { (site.turn_at(picture.time_s), f64::INFINITY) };
        let turns = (first - 1..=first + 1).map(|turn| (turn, site.north_s(turn), site.passages(turn, until_s))).collect();
        Some(VideoQuestion { radar, status, number: site.number(), turns })
    }

    fn echo_question(&mut self, replay: &Replay, picture: &Picture, is_live: bool) -> Option<EchoQuestion> {
        let (radar, aim) = self.wishes.inspected.clone()?;
        let world = replay.world();
        let (site, status) = working_radar(world, self.side, picture, radar)?;
        let time_s = picture.time_s;
        let track = if let Aim::Track(number) = aim { picture.tracks.iter().find(|track| track.number == number) } else { None };
        let aircraft = if is_live { None } else { self.aircraft_of(replay, picture, &aim) };
        let study = aircraft.map(|(id, number)| {
            let object = world.recording.object(id).expect("it was just found there");
            let truth = Truth { kind: object.kind.clone(), track: number, code: object.squawk_at(time_s) };
            (site.passages_over(id, TURNS_STUDIED, time_s), truth)
        });
        let study = study.filter(|(passages, _)| !passages.is_empty());
        let turn_s = status.turn_s;
        let bearing = match (&study, &aim) {
            (Some((passages, _)), _) => passages[passages.len() - 1].bearing_deg,
            (None, Aim::Bearing(bearing_deg)) => bearing_deg.rem_euclid(360.0),
            (None, Aim::Track(_)) => bearing_deg(status.position, track?.position),
            (None, Aim::Unseen { position, .. }) => bearing_deg(status.position, *position),
        };
        // the last time that the beam was there
        let mut turn = site.turn_at(time_s);
        let passed_s = |turn: i64| site.north_s(turn) + bearing / 360.0 * turn_s;
        if passed_s(turn) > time_s + 1e-6 {
            turn -= 1;
        }
        let around = site.passages(turn, time_s);
        Some(EchoQuestion { radar, status, number: site.number(), aim, bearing_deg: bearing, turn, time_s: passed_s(turn), around, study })
    }

    /// The truth behind what one looks at, and its track. Not to be called while a mission goes on.
    fn aircraft_of(&mut self, replay: &Replay, picture: &Picture, aim: &Aim) -> Option<(ObjectId, Option<u32>)> {
        let world = replay.world();
        match aim {
            Aim::Bearing(_) => None,
            Aim::Track(number) => {
                let track = picture.tracks.iter().find(|track| track.number == *number)?;
                Some((find_tracked(world, track, picture.time_s)?, Some(*number)))
            }
            Aim::Unseen { kind, position } => {
                let id = match &self.followed {
                    Some((followed, id)) if followed == aim => *id,
                    _ => find_unseen(world, kind, *position, picture.time_s)?,
                };
                self.followed = Some((aim.clone(), id));
                Some((id, replay.track_of(id, picture)))
            }
        }
    }

    fn attempts_question(&self, replay: &Replay, picture: &Picture) -> Option<AttemptsQuestion> {
        let explained = self.wishes.explained.clone()?;
        let world = replay.world();
        let id = find_unseen(world, &explained.0, explained.1, picture.time_s)?;
        let of_radar = |(radar, status): (usize, &RadarStatus)| {
            let site = Site::of_picture(world, self.side, radar, picture.time_s)?;
            let passages = if status.state == RadarState::Working { site.passages_over(id, TURNS_ATTEMPTED, picture.time_s) } else { Vec::new() };
            Some((as_known(status), site.number(), passages))
        };
        Some(AttemptsQuestion { explained, by_radar: picture.radars.iter().enumerate().filter_map(of_radar).collect() })
    }
}

/// Without what changes at each picture and matters to no drawing.
fn as_known(status: &RadarStatus) -> RadarStatus {
    RadarStatus { contacts: 0, ..status.clone() }
}

fn working_radar<'a>(world: &'a World, side: Side, picture: &Picture, radar: usize) -> Option<(Site<'a>, RadarStatus)> {
    let status = picture.radars.get(radar).filter(|status| status.state == RadarState::Working)?;
    Some((Site::of_picture(world, side, radar, picture.time_s)?, as_known(status)))
}

/// The aircraft that a track follows: the nearest of those that answer its code, else the nearest one.
fn find_tracked(world: &World, track: &Track, time_s: f64) -> Option<ObjectId> {
    let aircraft = world.recording.objects.iter().filter(|object| object.is_aircraft());
    let away = aircraft.filter_map(|object| {
        let has_other_code = track.code.is_some() && object.squawk_at(time_s) != track.code;
        Some((object.id, has_other_code, distance_m(object.state_at(time_s)?.position, track.position)))
    });
    let near = away.filter(|&(_, _, away_m)| away_m < TRACKED_WITHIN_M);
    near.min_by(|a, b| a.1.cmp(&b.1).then(a.2.total_cmp(&b.2))).map(|(id, ..)| id)
}

fn find_unseen(world: &World, kind: &str, position: Flat, time_s: f64) -> Option<ObjectId> {
    let aircraft = world.recording.objects.iter().filter(|object| object.is_aircraft() && object.kind == kind);
    let places = aircraft.filter_map(|object| Some((object.id, distance_m(object.state_at(time_s)?.position, position))));
    places.filter(|&(_, away_m)| away_m < SAME_AIRCRAFT_M).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(id, _)| id)
}

/// A turn that was worked out, and what for.
struct KeptTurn {
    number: usize,
    turn: i64,
    passages: Vec<Passage>,
    received: Arc<TurnOfVideo>,
}

fn answer_video(world: Arc<World>, giver: Giver) -> impl FnMut(VideoQuestion) {
    let mut ground = Ground::default();
    let mut around: Option<Arc<Surroundings>> = None;
    let mut kept: Vec<KeptTurn> = Vec::new();
    move |VideoQuestion { radar, status, number, turns }| {
        let now_around = ground.around(&world, &status);
        if around.as_ref().is_none_or(|before| !Arc::ptr_eq(before, &now_around)) {
            kept.clear();
        }
        let is_known = |(turn, _, passages): &(i64, f64, Vec<Passage>)| kept.iter().any(|known| known.number == number && known.turn == *turn && known.passages == *passages);
        // a radar that flies is asked for again at each picture, and nothing of its turns changed
        if turns.iter().all(is_known) && giver.holds(|moment| moment.video.first().is_some_and(|picture| picture.video.radar == radar && picture.video.north_s == turns[1].1)) {
            return;
        }
        let received: Vec<(f64, Arc<TurnOfVideo>)> = turns
            .into_iter()
            .map(|(turn, north_s, passages)| {
                if let Some(known) = kept.iter().find(|known| known.number == number && known.turn == turn && known.passages == passages) {
                    return (north_s, known.received.clone());
                }
                let received = Arc::new(draft::turn_of_video(&world.terrain, &now_around, number, turn, &passages));
                kept.retain(|known| known.turn != turn);
                kept.push(KeptTurn { number, turn, passages, received: received.clone() });
                (north_s, received)
            })
            .collect();
        kept.drain(..kept.len().saturating_sub(TURNS_KEPT));
        let pair = |pair: &[(f64, Arc<TurnOfVideo>)]| Arc::new(VideoPicture::new(draft::video(&now_around, radar, status.turn_s, pair[1].0, &pair[1].1, &pair[0].1)));
        let pictures: Vec<Arc<VideoPicture>> = received.windows(2).map(pair).collect();
        around = Some(now_around);
        giver.give(|moment| {
            let is_wanted = moment.wishes.watched == Some(radar);
            if is_wanted {
                moment.video = pictures;
            }
            is_wanted
        });
    }
}

fn answer_echo(world: Arc<World>, giver: Giver) -> impl FnMut(EchoQuestion) {
    let mut ground = Ground::default();
    move |EchoQuestion { radar, status, number, aim, bearing_deg, turn, time_s, around, study }| {
        let surroundings = ground.around(&world, &status);
        let beam: Beam = draft::beam(&world.terrain, &surroundings, number, radar, turn, time_s, bearing_deg, &around);
        let study: Option<EchoStudy> = study.and_then(|(passages, truth)| draft::study(&world.terrain, &status, radar, number, &passages, truth));
        giver.give(|moment| {
            // a bearing that is dragged goes on while this one was worked out: it is still nearer than the one on show
            let is_wanted = match (&moment.wishes.inspected, &aim) {
                (Some((wanted, Aim::Bearing(_))), Aim::Bearing(_)) => *wanted == radar,
                (Some((wanted, wanted_aim)), _) => *wanted == radar && *wanted_aim == aim,
                (None, _) => false,
            };
            if is_wanted {
                moment.beam = Some(Arc::new(beam));
                moment.study = study.filter(|_| moment.live.is_none()).map(Arc::new);
            }
            is_wanted
        });
    }
}

fn answer_attempts(world: Arc<World>, giver: Giver) -> impl FnMut(AttemptsQuestion) {
    move |AttemptsQuestion { explained, by_radar }| {
        let of_radar = |(status, number, passages): (RadarStatus, usize, Vec<Passage>)| Attempts { passes: draft::passes(&world.terrain, &status, number, &passages), radar: status.name };
        let attempts = Arc::new(by_radar.into_iter().map(of_radar).collect::<Vec<Attempts>>());
        giver.give(|moment| {
            let is_wanted = moment.wishes.explained == Some(explained) && moment.live.is_none();
            if is_wanted {
                moment.attempts = attempts;
            }
            is_wanted
        });
    }
}
