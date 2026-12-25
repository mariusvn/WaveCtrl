//! What is being worked on: a recording played as if it were live, with its exercise, and what the controller does with it.

use crate::player::{Moment, Player};
use picture::{Board, Chart, Command, Conflict, Contact, Exercise, FlightPlan, Order, Picture, Subject, Work};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use world::{Side, Terrain, World};

/// Read from the disk, off the interface's thread.
pub struct Opened {
    pub path: PathBuf,
    pub world: Arc<World>,
    pub exercise: Exercise,
    pub relief: Option<scope::Relief>,
    /// Lines of the recording that could not be read.
    pub damaged_lines: usize,
}

pub struct Session {
    /// "Senaki, morning traffic".
    pub title: String,
    pub path: PathBuf,
    pub player: Player,
    pub relief: Option<scope::Relief>,
    pub damaged_lines: usize,
    pub exercise: Exercise,
    pub plans: Vec<Arc<FlightPlan>>,
    pub board: Board,
    /// How many commands came with the exercise or the user, before this session.
    pub is_changed: bool,
    pub start_unix_s: i64,
    pub duration_s: f64,

    /// The last moment the player gave, and what follows from it.
    pub moment: Moment,
    pub works: HashMap<Subject, Work>,
    pub contacts: Vec<Contact>,
    /// The soonest first, those of flights the controller works on.
    pub conflicts: Vec<Conflict>,
    /// Pairs whose alert was acknowledged: still red on the scope, without the box.
    pub acknowledged: Vec<[Subject; 2]>,
}

/// The files beside a recording: `senaki.terrain`, `senaki.exercise.ron`.
fn beside(path: &Path, extension: &str) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    // Tacview writes "name.acmi", "name.zip.acmi" and "name.txt.acmi"
    let stem = name.strip_suffix(".acmi").unwrap_or(&name);
    let stem = stem.strip_suffix(".zip").or_else(|| stem.strip_suffix(".txt")).unwrap_or(stem);
    path.with_file_name(format!("{stem}.{extension}"))
}

pub fn open(path: &Path, chart: &Chart) -> Result<Opened, String> {
    let loaded = feed::read(path)?;
    let terrain_path = beside(path, "terrain");
    let terrain = match std::fs::read(&terrain_path) {
        Ok(bytes) => Terrain::parse(&bytes).map_err(|e| format!("{}: {e}", terrain_path.display()))?,
        Err(_) => Terrain::flat(),
    };
    let exercise_path = beside(path, "exercise.ron");
    let exercise: Exercise = match std::fs::read_to_string(&exercise_path) {
        Ok(text) => ron::from_str(&text).map_err(|e| format!("{}: {e}", exercise_path.display()))?,
        Err(_) => Exercise::default(),
    };
    let relief = (!terrain.is_flat()).then(|| scope::Relief::new(terrain.columns(), terrain.rows(), terrain.west_m(), terrain.south_m(), terrain.cell_m(), terrain.heights()));
    let mut stations = radar::stations(&loaded.recording, &chart.airfield_radars, Side::Blue);
    // a controller calls their own AWACS as its flight plan does
    for station in &mut stations {
        if let Some(plan) = exercise.plans.iter().find(|plan| plan.spoken == station.name) {
            station.name = plan.callsign.clone();
        }
    }
    let damaged_lines = loaded.damage_count;
    Ok(Opened { path: path.to_path_buf(), world: Arc::new(World { recording: loaded.recording, terrain, stations }), exercise, relief, damaged_lines })
}

impl Session {
    pub fn new(opened: Opened, start_s: f64, repaint: impl Fn() + Send + 'static) -> Session {
        let recording = &opened.world.recording;
        let file_stem = opened.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let title = [&opened.exercise.title, &recording.title].into_iter().find(|title| !title.is_empty()).cloned().unwrap_or(file_stem);
        let (start_unix_s, duration_s) = (recording.start_unix_s, recording.duration_s);
        let player = Player::new(opened.world.clone(), Side::Blue, start_s, repaint);
        let mut session = Session {
            title,
            path: opened.path,
            moment: player.moment(),
            player,
            relief: opened.relief,
            damaged_lines: opened.damaged_lines,
            plans: opened.exercise.plans.iter().cloned().map(Arc::new).collect(),
            board: Board::new(opened.exercise.commands.clone()),
            is_changed: false,
            exercise: opened.exercise,
            start_unix_s,
            duration_s,
            works: HashMap::new(),
            contacts: Vec::new(),
            conflicts: Vec::new(),
            acknowledged: Vec::new(),
        };
        session.follow();
        session
    }

    /// Takes the last picture, if it is new. Call it at the start of each frame.
    pub fn update(&mut self) {
        if self.player.moment_number() != self.moment.number {
            self.moment = self.player.moment();
            self.follow();
        }
    }

    fn follow(&mut self) {
        self.works = self.board.works_at(self.moment.picture.time_s);
        self.contacts = picture::flight::contacts(&self.moment.picture, &self.plans, &self.works);
        self.conflicts = picture::conflict::find(&self.contacts);
        // an alert that ended may come back: it must be seen again
        self.acknowledged.retain(|pair| self.conflicts.iter().any(|conflict| conflict.between == *pair));
    }

    /// Seconds since the start of the recording.
    pub fn time_s(&self) -> f64 {
        self.moment.picture.time_s
    }

    pub fn picture(&self) -> &Picture {
        &self.moment.picture
    }

    pub fn give(&mut self, subject: &Subject, order: Order) {
        self.board.give(Command { time_s: self.time_s(), subject: subject.clone(), order });
        self.is_changed = true;
        self.follow();
    }

    pub fn contact(&self, subject: &Subject) -> Option<&Contact> {
        crate::control::find_contact(&self.contacts, subject)
    }

    /// The first conflict that nobody acknowledged.
    pub fn alert(&self) -> Option<&Conflict> {
        self.conflicts.iter().find(|conflict| !self.acknowledged.contains(&conflict.between))
    }

    pub fn acknowledge(&mut self) {
        if let Some(between) = self.alert().map(|conflict| conflict.between.clone()) {
            self.acknowledged.push(between);
        }
    }

    pub fn second_of_day(&self, time_s: f64) -> u32 {
        (self.start_unix_s + time_s.floor() as i64).rem_euclid(86_400) as u32
    }

    /// "09:42:18".
    pub fn clock(&self, time_s: f64) -> String {
        let second = self.second_of_day(time_s);
        format!("{:02}:{:02}:{:02}", second / 3600, second / 60 % 60, second % 60)
    }

    /// "09:42".
    pub fn short_clock(&self, time_s: f64) -> String {
        self.clock(time_s)[..5].to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_beside_a_recording() {
        for name in ["senaki.acmi", "senaki.zip.acmi", "senaki.txt.acmi"] {
            assert_eq!(beside(&Path::new("samples").join(name), "terrain"), Path::new("samples").join("senaki.terrain"));
        }
    }
}
