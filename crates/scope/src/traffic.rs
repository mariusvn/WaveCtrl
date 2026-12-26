//! Aircraft on the scope: history, speed vectors, conflicts, leaders, symbols and labels, in that order.

use crate::canvas::Canvas;
use crate::label::layout::{Ground, Layout, Priority, Request, Shape, grown, part_inside, usual_offset};
use crate::label::{ClickActions, Composed, FieldKind, Ink, LabelContext, LabelKind, LabelProfile, LabelSize, Look, PluginTexts, compose_lines, is_about};
use crate::symbol::contact_symbol;
use crate::theme::at_brightness;
use crate::{Theme, View, map};
use egui::{Color32, Pos2, Rect, Stroke, Vec2, vec2};
use picture::identity::{self, Identity};
use picture::{Chart, Conflict, Contact, ControlState, Flat, Subject, Track};
use std::collections::HashMap;
use std::sync::Arc;

/// Between two graduations of a speed vector.
const GRADUATION_S: f64 = 60.0;
/// From a speed vector to the end of its graduations, in points.
const GRADUATION_REACH: f32 = 3.0;
/// Closer than this, in points, graduations would only thicken the vector.
const GRADUATIONS_APART: f32 = 5.0;
/// Of the history, the newest first.
const HISTORY_OPACITY: [f32; picture::HISTORY_LENGTH] = [0.68, 0.56, 0.44, 0.32, 0.20, 0.08];
const HISTORY_RADIUS: f32 = 1.6;
const LEADER_OPACITY: f32 = 0.6;
/// Of a symbol outside the levels that were chosen: still there, and never taken for one of the others.
const REDUCED_OPACITY: f32 = 0.55;
/// How far from a symbol the mouse still points at it.
const SYMBOL_REACH: f32 = 9.0;
const ALTERNATION_S: f64 = 3.0;
/// A flight that left the picture finds its label where it was if it comes back within this time.
const MEMORY_S: f32 = 30.0;

/// What is drawn in one frame.
pub struct Scene<'a> {
    pub view: &'a View,
    pub theme: &'a Theme,
    pub layers: &'a map::Layers,
    pub profile: &'a LabelProfile,
    pub contacts: &'a [Contact],
    /// Of the picture.
    pub time_s: f64,
    pub conflicts: &'a [Conflict],
    pub selected: Option<&'a Subject>,
    pub hovered: Option<&'a Subject>,
    pub speaking: Option<&'a Subject>,
    /// Panels that float over the scope: labels stay clear of them.
    pub obstacles: &'a [Rect],
    /// `map::quiet_areas`: a label that chooses a place leaves them free when it can.
    pub quiet_areas: &'a [Rect],
    pub variation_deg: f64,
    /// Seconds of the day at the start of the recording.
    pub day_start_s: f64,
    pub bullseye: Option<Flat>,
    pub chart: &'a Chart,
    /// Real time since the last frame.
    pub delta_s: f32,
}

/// One aircraft, from one frame to the next. Its label's place has the same index in `Layout`.
struct Flight {
    subject: Subject,
    track_number: u32,
    composed: Composed,
    unseen_s: f32,
    /// In `Scene::contacts`; none when it is not in the picture.
    contact: Option<usize>,
    symbol: Pos2,
    is_visible: bool,
    is_in_conflict: bool,
    /// Outside the levels that were chosen: only its symbol is drawn.
    is_reduced: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Hit {
    pub subject: Subject,
    pub part: Part,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Symbol,
    Label {
        /// None between two fields.
        field: Option<(FieldKind, ClickActions)>,
        /// Of the field, else of the label: a menu opens beside it.
        rect: Rect,
    },
}

/// A label as it was drawn.
struct DrawnLabel {
    flight: usize,
    rect: Rect,
}

/// Where a track is drawn: where it is expected now, or `at_last_plot`, as a display that moves at each turn of the antenna.
pub fn shown_position(track: &Track, at_last_plot: bool) -> Flat {
    track.plotted_position.filter(|_| at_last_plot).unwrap_or(track.position)
}

/// Keeps what lasts between frames: the places of labels, and memory to be used again.
#[derive(Default)]
pub struct Traffic {
    /// Each track stays where its last plot put it until the next one.
    pub moves_at_turns: bool,
    pub plugin_texts: Arc<PluginTexts>,
    flights: Vec<Flight>,
    layout: Layout,
    index_of: HashMap<Subject, usize>,
    /// Flight of each contact.
    flight_of: Vec<usize>,
    requests: Vec<Request>,
    /// In the order of drawing: the last one is on top.
    drawn: Vec<DrawnLabel>,
    hovered: Option<usize>,
    hovered_label: Composed,
    label_size: f32,
    clock_s: f64,
    /// When it was last drawn, as `catch_up` was told.
    last_draw_s: Option<f64>,
    alternates: bool,
    must_settle: bool,
}

/// `View::to_screen` with the sine and cosine computed once: there are thousands of positions.
struct Projection {
    centre: Flat,
    centre_on_screen: Pos2,
    /// Points per metre east, then north.
    east: [f64; 2],
    north: [f64; 2],
}

impl Projection {
    fn new(view: &View) -> Projection {
        let (sine, cosine) = view.up_deg.to_radians().sin_cos();
        let points_per_metre = 1.0 / view.metres_per_point;
        Projection {
            centre: view.centre,
            centre_on_screen: view.rect.center(),
            east: [cosine * points_per_metre, -sine * points_per_metre],
            north: [-sine * points_per_metre, -cosine * points_per_metre],
        }
    }

    fn direction(&self, metres: Flat) -> Vec2 {
        vec2((metres[0] * self.east[0] + metres[1] * self.north[0]) as f32, (metres[0] * self.east[1] + metres[1] * self.north[1]) as f32)
    }

    fn position(&self, position: Flat) -> Pos2 {
        self.centre_on_screen + self.direction([position[0] - self.centre[0], position[1] - self.centre[1]])
    }
}

fn priority_of(contact: &Contact, is_in_conflict: bool, is_selected: bool) -> Priority {
    match contact.work.state {
        _ if is_in_conflict => Priority::Conflict,
        _ if is_selected => Priority::Selected,
        ControlState::Assumed => Priority::Assumed,
        ControlState::Announced | ControlState::Concerned => Priority::Watched,
        _ if matches!(identity::of(contact), Identity::Hostile | Identity::Suspect) => Priority::Watched,
        ControlState::NotConcerned => Priority::Other,
    }
}

impl Traffic {
    /// Call it before `draw`. Between two frames the window may sleep for seconds: all of them count for the fields that take turns, for
    /// the rest of the labels and for the flights that left, but not for the glides, which `Scene::delta_s` moves.
    pub fn catch_up(&mut self, now_s: f64, delta_s: f32) {
        let idle_s = self.last_draw_s.map_or(0.0, |last_draw_s| now_s - last_draw_s - delta_s as f64).max(0.0);
        self.last_draw_s = Some(now_s);
        self.clock_s += idle_s;
        self.layout.wait(idle_s as f32);
        // those of the last frame were seen until now
        self.flights.iter_mut().filter(|flight| flight.contact.is_none()).for_each(|flight| flight.unseen_s += idle_s as f32);
    }

    pub fn draw(&mut self, canvas: &mut Canvas, scene: &Scene) {
        self.clock_s += scene.delta_s as f64;
        self.label_size = scene.profile.label_size;
        self.follow_flights(scene);
        let find = |index_of: &HashMap<Subject, usize>, subject: Option<&Subject>| subject.and_then(|subject| index_of.get(subject).copied());
        let selected = find(&self.index_of, scene.selected);
        let speaking = find(&self.index_of, scene.speaking);
        self.hovered = find(&self.index_of, scene.hovered).filter(|&hovered| self.flights[hovered].contact.is_some());
        for conflict in scene.conflicts {
            for subject in &conflict.between {
                if let Some(index) = find(&self.index_of, Some(subject)) {
                    self.flights[index].is_in_conflict = true;
                }
            }
        }

        let projection = Projection::new(scene.view);
        let bounds = scene.view.rect;
        self.locate_symbols(scene, &projection);
        self.reduce_by_level(scene, [selected, speaking, self.hovered]);
        self.place_labels(scene, &projection, selected);

        if scene.layers.history {
            self.draw_history(canvas, scene, &projection);
        }
        if scene.layers.vectors {
            for (contact, flight) in self.contacts(scene).filter(|(_, flight)| !flight.is_reduced) {
                draw_vector(canvas, scene, contact, flight, &projection);
            }
        }
        for conflict in scene.conflicts {
            let seen = |subject: &Subject| find(&self.index_of, Some(subject)).map(|index| &self.flights[index]).filter(|flight| flight.contact.is_some());
            let ends = [seen(&conflict.between[0]), seen(&conflict.between[1])];
            if let [Some(one), Some(other)] = ends
                && let Some([start, end]) = part_inside(one.symbol, other.symbol, bounds)
            {
                let along = other.symbol - one.symbol;
                canvas.dashed_line(one.symbol + along * start, one.symbol + along * end, 1.0, scene.theme.conflict, 3.0, 4.0);
            }
        }

        self.gather_drawn_labels(scene);
        let leader_start = scene.profile.symbols.around().leader_start;
        for label in &self.drawn {
            let flight = &self.flights[label.flight];
            let end = label.rect.clamp(flight.symbol);
            let leader = end - flight.symbol;
            if leader.length() > leader_start + 1.0 {
                let color = color_of(flight, scene).gamma_multiply(LEADER_OPACITY);
                canvas.line(flight.symbol + leader.normalized() * leader_start, end, 0.9, color);
            }
        }
        for (index, (contact, flight)) in self.flight_of.iter().zip(self.contacts(scene)) {
            if flight.is_visible {
                let is = |special: Option<usize>| special == Some(*index);
                draw_symbol(canvas, scene, contact, flight, is(selected), is(speaking));
            }
        }
        for label in &self.drawn {
            self.draw_label(canvas, scene, label);
        }
    }

    /// Whether the program must draw another frame at once, even if no aircraft moves: a label glides or looks for its place.
    pub fn is_moving(&self) -> bool {
        self.layout.is_moving()
    }

    /// Seconds until a label changes by itself, when the profile has fields that alternate.
    pub fn changes_in_s(&self) -> Option<f32> {
        self.alternates.then(|| (ALTERNATION_S - self.clock_s.rem_euclid(ALTERNATION_S)) as f32)
    }

    /// The next `draw` puts every label in its final place at once: for a picture, or after a jump in time.
    pub fn settle(&mut self) {
        self.must_settle = true;
    }

    /// What is under the mouse, from what was drawn last.
    pub fn hit(&self, pointer: Pos2) -> Option<Hit> {
        let label = self.drawn.iter().rev().find(|label| label.rect.contains(pointer));
        let distance_sq = |flight: &Flight| flight.symbol.distance_sq(pointer);
        let symbol = self.flights.iter().filter(|flight| flight.is_visible && distance_sq(flight) <= SYMBOL_REACH * SYMBOL_REACH).min_by(|a, b| distance_sq(a).total_cmp(&distance_sq(b)));
        let is_over_hovered = label.is_some_and(|label| self.hovered == Some(label.flight));
        match (label, symbol) {
            // the label under the mouse covers symbols, the others leave them free
            (Some(label), symbol) if is_over_hovered || symbol.is_none() => {
                let field = self.composed(label.flight).cell_at(pointer, label.rect.min, self.label_size);
                let (field, rect) = field.map_or((None, label.rect), |(cell, rect)| (Some((cell.shows, cell.clicks)), rect));
                Some(Hit { subject: self.flights[label.flight].subject.clone(), part: Part::Label { field, rect } })
            }
            (_, symbol) => symbol.map(|flight| Hit { subject: flight.subject.clone(), part: Part::Symbol }),
        }
    }

    /// Where its label was drawn last.
    pub fn label_rect(&self, subject: &Subject) -> Option<Rect> {
        let index = *self.index_of.get(subject)?;
        self.drawn.iter().find(|label| label.flight == index).map(|label| label.rect)
    }

    /// Whether a label was drawn there.
    pub fn is_under_label(&self, area: Rect) -> bool {
        self.drawn.iter().any(|label| label.rect.intersects(area))
    }

    /// Where its symbol was drawn last.
    pub fn symbol_position(&self, subject: &Subject) -> Option<Pos2> {
        let flight = &self.flights[*self.index_of.get(subject)?];
        flight.is_visible.then_some(flight.symbol)
    }

    /// The label then stays where the mouse left it, and the others give way.
    pub fn drag_label(&mut self, subject: &Subject, delta: Vec2) {
        if let Some(&index) = self.index_of.get(subject) {
            self.layout.drag(index, delta);
        }
    }

    pub fn put_labels_back(&mut self) {
        self.layout.put_back();
    }

    fn contacts<'a>(&'a self, scene: &'a Scene) -> impl Iterator<Item = (&'a Contact, &'a Flight)> {
        scene.contacts.iter().zip(&self.flight_of).map(move |(contact, &index)| (contact, &self.flights[index]))
    }

    /// The text that was drawn for this flight.
    fn composed(&self, flight: usize) -> &Composed {
        if self.hovered == Some(flight) { &self.hovered_label } else { &self.flights[flight].composed }
    }

    /// Finds the flight of each contact again. Pictures usually keep their order, so nothing is searched nor allocated.
    fn follow_flights(&mut self, scene: &Scene) {
        self.forget_old_flights();
        for flight in &mut self.flights {
            (flight.contact, flight.is_visible, flight.is_in_conflict) = (None, false, false);
            flight.unseen_s += scene.delta_s;
        }
        for (index, contact) in scene.contacts.iter().enumerate() {
            let same_place = self.flight_of.get(index).copied().filter(|&flight| is_about(&self.flights[flight].subject, contact));
            let flight = same_place.unwrap_or_else(|| self.find_or_add_flight(contact));
            if index < self.flight_of.len() {
                self.flight_of[index] = flight;
            } else {
                self.flight_of.push(flight);
            }
            let flight = &mut self.flights[flight];
            (flight.contact, flight.unseen_s, flight.track_number) = (Some(index), 0.0, contact.track.number);
        }
        self.flight_of.truncate(scene.contacts.len());
        self.keep_places_given_by_hand(scene);
    }

    /// A track that was joined to another, or that took a name which had a label elsewhere: the place that a hand gave goes with it.
    fn keep_places_given_by_hand(&mut self, scene: &Scene) {
        for left in 0..self.flights.len() {
            if self.flights[left].contact.is_some() || !self.layout.place(left).moved_by_hand {
                continue;
            }
            let number = self.flights[left].track_number;
            let is_same_track = |contact: &Contact| contact.track.number == number || contact.track.former_numbers.contains(&number);
            let heir = scene.contacts.iter().position(is_same_track).map(|contact| self.flight_of[contact]);
            if let Some(heir) = heir.filter(|&heir| !self.layout.place(heir).moved_by_hand) {
                self.layout.hand_over(left, heir);
            }
        }
    }

    fn find_or_add_flight(&mut self, contact: &Contact) -> usize {
        let subject = contact.subject();
        if let Some(&index) = self.index_of.get(&subject) {
            return index;
        }
        // an echo that was just identified, or lost its name, keeps its label where it is
        let same_track = |flight: &Flight| flight.track_number == contact.track.number && flight.contact.is_none();
        if let Some(index) = self.flights.iter().position(same_track) {
            let flight = &mut self.flights[index];
            let former = std::mem::replace(&mut flight.subject, subject.clone());
            self.index_of.remove(&former);
            self.index_of.insert(subject, index);
            return index;
        }
        let flight = Flight {
            subject: subject.clone(),
            track_number: contact.track.number,
            composed: Composed::default(),
            unseen_s: 0.0,
            contact: None,
            symbol: Pos2::ZERO,
            is_visible: false,
            is_in_conflict: false,
            is_reduced: false,
        };
        self.flights.push(flight);
        let place = self.layout.add();
        debug_assert_eq!(place + 1, self.flights.len());
        self.index_of.insert(subject, place);
        place
    }

    fn forget_old_flights(&mut self) {
        if self.flights.iter().all(|flight| flight.unseen_s <= MEMORY_S) {
            return;
        }
        let flights = &self.flights;
        self.layout.retain(|index| flights[index].unseen_s <= MEMORY_S);
        self.flights.retain(|flight| flight.unseen_s <= MEMORY_S);
        self.index_of = self.flights.iter().enumerate().map(|(index, flight)| (flight.subject.clone(), index)).collect();
        self.flight_of.clear();
        self.drawn.clear();
        self.hovered = None;
    }

    fn locate_symbols(&mut self, scene: &Scene, projection: &Projection) {
        for (contact, &index) in scene.contacts.iter().zip(&self.flight_of) {
            let flight = &mut self.flights[index];
            flight.symbol = projection.position(shown_position(&contact.track, self.moves_at_turns));
            flight.is_visible = scene.view.is_visible(flight.symbol, 6.0);
        }
    }

    /// Those one works with, or that something must be done about, stay whole at any level.
    fn reduce_by_level(&mut self, scene: &Scene, pointed_at: [Option<usize>; 3]) {
        for (contact, &index) in scene.contacts.iter().zip(&self.flight_of) {
            let is_ordinary = || {
                let is_threat = matches!(identity::of(contact), Identity::Hostile | Identity::Suspect);
                contact.work.state == ControlState::NotConcerned && !is_threat && !contact.track.code.is_some_and(picture::flight::is_emergency_code)
            };
            let flight = &mut self.flights[index];
            flight.is_reduced = scene.layers.levels.leaves_out(contact.track.flight_level()) && !flight.is_in_conflict && !pointed_at.contains(&Some(index)) && is_ordinary();
        }
    }

    /// How many aircraft on the scope are reduced to their symbol by the levels that were chosen.
    pub fn reduced_count(&self) -> usize {
        self.flights.iter().filter(|flight| flight.contact.is_some() && flight.is_visible && flight.is_reduced).count()
    }

    fn place_labels(&mut self, scene: &Scene, projection: &Projection, selected: Option<usize>) {
        let context = LabelContext {
            time_s: scene.time_s,
            variation_deg: scene.variation_deg,
            day_start_s: scene.day_start_s,
            bullseye: scene.bullseye,
            chart: scene.chart,
            shows_alternate: self.clock_s.rem_euclid(2.0 * ALTERNATION_S) >= ALTERNATION_S,
            plugin_texts: &self.plugin_texts,
        };
        self.requests.clear();
        self.alternates = false;
        for (contact, &index) in scene.contacts.iter().zip(&self.flight_of) {
            let flight = &mut self.flights[index];
            if !flight.is_visible || flight.is_reduced {
                continue;
            }
            let style = scene.profile.style(LabelKind::of(contact, scene.profile.symbols));
            compose_lines(&mut flight.composed, style.lines(style.at_rest), contact, &context);
            self.alternates |= flight.composed.alternates;
            if flight.composed.line_count() == 0 {
                continue;
            }
            self.requests.push(Request {
                place: index,
                symbol: flight.symbol,
                vector_end: scene.layers.vectors.then(|| vector_end(contact, flight.symbol, projection, scene.layers.vector_length_s)).flatten(),
                size: flight.composed.size(self.label_size),
                one_line_size: flight.composed.first_line_size(self.label_size),
                priority: priority_of(contact, flight.is_in_conflict, selected == Some(index)),
                is_held: self.hovered == Some(index),
            });
        }
        let ground = Ground { bounds: scene.view.rect, obstacles: scene.obstacles, quiet_areas: scene.quiet_areas };
        if std::mem::take(&mut self.must_settle) {
            self.layout.settle(&self.requests, &ground);
        } else {
            self.layout.arrange(&self.requests, &ground, scene.delta_s);
        }
        if let Some(contact) = self.hovered.and_then(|hovered| self.flights[hovered].contact).map(|index| &scene.contacts[index]) {
            let style = scene.profile.style(LabelKind::of(contact, scene.profile.symbols));
            compose_lines(&mut self.hovered_label, style.lines(LabelSize::Extended), contact, &context);
        }
    }

    fn gather_drawn_labels(&mut self, scene: &Scene) {
        self.drawn.clear();
        for request in self.layout.from_lowest_priority() {
            let place = self.layout.place(request.place);
            if place.shape != Shape::Hidden && self.hovered != Some(request.place) {
                self.drawn.push(DrawnLabel { flight: request.place, rect: place.drawn_rect(request.symbol) });
            }
        }
        let Some(hovered) = self.hovered.filter(|&hovered| self.flights[hovered].is_visible && self.hovered_label.line_count() > 0) else { return };
        // the label under the mouse is on top and may cover others: they need not move for a glance
        let place = self.layout.place(hovered);
        let size = self.hovered_label.size(self.label_size);
        let is_shown = place.shape != Shape::Hidden && place.size != Vec2::ZERO;
        let offset = if is_shown { grown(place.drawn_offset, place.size, size, true) } else { usual_offset(size) };
        let rect = Rect::from_min_size(self.flights[hovered].symbol + offset, size);
        let bounds = scene.view.rect;
        let inside = vec2(
            (bounds.left() - rect.left()).max(0.0) - (rect.right() - bounds.right()).max(0.0),
            (bounds.top() - rect.top()).max(0.0) - (rect.bottom() - bounds.bottom()).max(0.0),
        );
        self.drawn.push(DrawnLabel { flight: hovered, rect: rect.translate(inside) });
    }

    fn draw_history(&self, canvas: &mut Canvas, scene: &Scene, projection: &Projection) {
        for (contact, flight) in self.contacts(scene) {
            // a track nobody sees any more leaves no trail
            if contact.track.coasting_s.is_some() || flight.is_reduced {
                continue;
            }
            let color = at_brightness(symbol_color(scene, contact, flight), scene.layers.brightness.history);
            let shown = shown_position(&contact.track, self.moves_at_turns);
            // where the aircraft has been since its last plot is not known yet
            let is_past = |position: &&Flat| {
                let velocity_mps = contact.track.velocity_mps;
                !self.moves_at_turns || (position[0] - shown[0]) * velocity_mps[0] + (position[1] - shown[1]) * velocity_mps[1] <= 0.0
            };
            for (position, opacity) in contact.track.history.iter().filter(is_past).zip(HISTORY_OPACITY).take(scene.layers.history_dots as usize) {
                let dot = projection.position(*position);
                if scene.view.is_visible(dot, HISTORY_RADIUS) {
                    canvas.disc(dot, HISTORY_RADIUS, color.gamma_multiply(opacity));
                }
            }
        }
    }

    fn draw_label(&self, canvas: &mut Canvas, scene: &Scene, label: &DrawnLabel) {
        let theme = scene.theme;
        let flight = &self.flights[label.flight];
        let of_state = color_of(flight, scene);
        let is_hovered = self.hovered == Some(label.flight);
        let look = if flight.is_in_conflict {
            canvas.rect(label.rect, theme.conflict_label, Stroke::new(1.0_f32, theme.conflict_text));
            Look::Conflict
        } else if is_hovered {
            canvas.rect(label.rect, of_state, Stroke::NONE);
            Look::Filled
        } else {
            Look::Plain
        };
        let is_one_line = !is_hovered && self.layout.place(label.flight).shape == Shape::OneLine;
        let line_count = if is_one_line { 1 } else { usize::MAX };
        self.composed(label.flight).paint(canvas, &Ink { theme, of_state, look, label_size: self.label_size }, label.rect.min, line_count);
    }
}

fn vector_end(contact: &Contact, symbol: Pos2, projection: &Projection, length_s: u16) -> Option<Pos2> {
    let track = &contact.track;
    let ahead = track.has_velocity.then(|| projection.direction(track.velocity_mps.map(|speed_mps| speed_mps * length_s as f64)))?;
    (ahead.length_sq() > 1.0).then_some(symbol + ahead)
}

/// With a graduation at each minute before its end.
fn draw_vector(canvas: &mut Canvas, scene: &Scene, contact: &Contact, flight: &Flight, projection: &Projection) {
    let length_s = scene.layers.vector_length_s;
    let Some(end) = vector_end(contact, flight.symbol, projection, length_s) else { return };
    if part_inside(flight.symbol, end, scene.view.rect).is_none() {
        return;
    }
    let color = at_brightness(symbol_color(scene, contact, flight), scene.layers.brightness.vectors);
    if contact.track.coasting_s.is_some() {
        canvas.dashed_line(flight.symbol, end, 1.4, color, 4.0, 3.0);
    } else {
        canvas.line(flight.symbol, end, 1.4, color);
    }
    let one_minute = (end - flight.symbol) * (GRADUATION_S / length_s as f64) as f32;
    if one_minute.length() < GRADUATIONS_APART {
        return;
    }
    let across = one_minute.normalized().rot90() * GRADUATION_REACH;
    for minute in 1..=(length_s.saturating_sub(1) / GRADUATION_S as u16) {
        let there = flight.symbol + one_minute * minute as f32;
        if scene.view.is_visible(there, GRADUATION_REACH) {
            canvas.line(there - across, there + across, 1.2, color);
        }
    }
}

/// Of its label and leader. A flight drawn here has a contact.
fn color_of(flight: &Flight, scene: &Scene) -> Color32 {
    flight.contact.map_or(scene.theme.not_concerned, |contact| scene.profile.color_of(scene.theme, &scene.contacts[contact]))
}

fn symbol_color(scene: &Scene, contact: &Contact, flight: &Flight) -> Color32 {
    if flight.is_in_conflict { scene.theme.conflict } else { scene.profile.color_of(scene.theme, contact) }
}

fn draw_symbol(canvas: &mut Canvas, scene: &Scene, contact: &Contact, flight: &Flight, is_selected: bool, is_speaking: bool) {
    let centre = flight.symbol;
    let color = symbol_color(scene, contact, flight).gamma_multiply(if flight.is_reduced { REDUCED_OPACITY } else { 1.0 });
    let around = scene.profile.symbols.around();
    if is_speaking {
        canvas.ring(centre, around.speaking_radii[0], 2.0, scene.theme.speaking);
        canvas.ring(centre, around.speaking_radii[1], 1.0, scene.theme.speaking.gamma_multiply(0.5));
    }
    if is_selected {
        canvas.ring(centre, around.selected_radius, 1.2, color);
    }
    contact_symbol(canvas, scene.profile.symbols, contact, centre, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::kind;
    use crate::map::Layers;
    use picture::geometry::{METRES_PER_NM, MPS_PER_KNOT, offset};
    use picture::{FlightPlan, Source, Work};
    use std::sync::Arc;

    #[derive(Default)]
    struct Radar {
        view: View,
        layers: Layers,
        profile: LabelProfile,
        chart: Chart,
        conflicts: Vec<Conflict>,
        hovered: Option<Subject>,
        quiet_areas: Vec<Rect>,
        contacts: Vec<Contact>,
    }

    impl Radar {
        fn draw(&self, traffic: &mut Traffic, delta_s: f32) -> Canvas {
            let theme = Theme::night();
            let mut canvas = Canvas::new();
            let scene = Scene {
                view: &self.view,
                theme: &theme,
                layers: &self.layers,
                profile: &self.profile,
                contacts: &self.contacts,
                time_s: 0.0,
                conflicts: &self.conflicts,
                selected: None,
                hovered: self.hovered.as_ref(),
                speaking: None,
                obstacles: &[],
                quiet_areas: &self.quiet_areas,
                variation_deg: 0.0,
                day_start_s: 0.0,
                bullseye: None,
                chart: &self.chart,
                delta_s,
            };
            traffic.draw(&mut canvas, &scene);
            canvas
        }
    }

    fn assumed(callsign: &str, position_nm: Flat) -> Contact {
        let plan = FlightPlan { callsign: callsign.into(), next_sector: "KC".into(), exit_point: "KTS".into(), short_type: "F16C".into(), ..FlightPlan::default() };
        let track = Track { position: position_nm.map(|nm| nm * METRES_PER_NM), altitude_ft: Some(18000.0), source: Source::Both, ..Track::default() };
        Contact { track, plan: Some(Arc::new(plan)), work: Work { state: ControlState::Assumed, ..Work::default() } }
    }

    /// Aircraft all over the view, one in five turning, with the mix of states of a busy sector.
    fn crowd(count: usize, view: &View) -> Vec<Contact> {
        let mut seed = 7u32;
        let mut chance = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f64 / (1u32 << 24) as f64
        };
        (0..count)
            .map(|i| {
                let on_screen = view.rect.lerp_inside(vec2(chance() as f32, chance() as f32));
                let mut contact = assumed(&format!("CREW{i}"), [0.0, 0.0]);
                contact.track.position = view.to_flat(on_screen);
                contact.track.velocity_mps = offset([0.0, 0.0], chance() * 360.0, (150.0 + chance() * 330.0) * MPS_PER_KNOT);
                (contact.track.number, contact.track.has_velocity) = (i as u32, true);
                match i % 20 {
                    0..=2 => (contact.work.cleared_level, contact.work.heading) = (Some(240), Some(90)),
                    3..=6 => contact.work.state = ControlState::Announced,
                    7..=12 => contact.work.state = ControlState::NotConcerned,
                    _ => (contact.plan, contact.work.state) = (None, ControlState::NotConcerned),
                }
                contact
            })
            .collect()
    }

    fn fly(contacts: &mut [Contact], view: &View, seconds: f64) {
        for (i, contact) in contacts.iter_mut().enumerate() {
            let turn = if i % 5 == 0 { 1.0f64.to_radians() * seconds } else { 0.0 };
            let [east, north] = contact.track.velocity_mps;
            contact.track.velocity_mps = [east * turn.cos() + north * turn.sin(), north * turn.cos() - east * turn.sin()];
            for axis in 0..2 {
                contact.track.position[axis] += contact.track.velocity_mps[axis] * seconds;
            }
            // back in the view when it would leave it
            let on_screen = view.to_screen(contact.track.position);
            let half = view.rect.size() / 2.0;
            let from_centre = on_screen - view.rect.center();
            if from_centre.x.abs() > half.x || from_centre.y.abs() > half.y {
                contact.track.velocity_mps = contact.track.velocity_mps.map(|speed_mps| -speed_mps);
            }
        }
    }

    /// Plays `minutes` one second at a time and returns the points moved by a label in a minute, on average, and the longest move.
    fn play(count: usize, size: Vec2, minutes: f64) -> (f32, f32) {
        let view = View { rect: Rect::from_min_size(Pos2::ZERO, size), ..View::default() };
        // the names of a map, everywhere
        let name = |i: usize| Rect::from_min_size(Pos2::new((i % 6) as f32 / 6.0 * size.x + 30.0, (i / 6) as f32 / 6.0 * size.y + 40.0), vec2(55.0, 14.0));
        let mut radar = Radar { contacts: crowd(count, &view), quiet_areas: (0..36).map(name).collect(), view, ..Radar::default() };
        let mut traffic = Traffic::default();
        traffic.settle();
        radar.draw(&mut traffic, 1.0);
        let (mut moved, mut longest) = (0.0f32, 0.0f32);
        for second in 0..(minutes * 60.0) as usize {
            fly(&mut radar.contacts, &view, 1.0);
            let before: Vec<_> = (0..count).map(|index| *traffic.layout.place(index)).collect();
            radar.draw(&mut traffic, 1.0);
            for (index, before) in before.iter().enumerate() {
                let place = traffic.layout.place(index);
                if before.shape != Shape::Hidden && place.shape != Shape::Hidden {
                    let distance = (place.offset - before.offset).length();
                    moved += distance;
                    longest = longest.max(distance);
                }
            }
            for (i, one) in traffic.drawn.iter().enumerate() {
                for other in &traffic.drawn[i + 1..] {
                    let common = one.rect.intersect(other.rect);
                    assert!(common.width() <= 1.0 || common.height() <= 1.0, "{second} s: {:?} and {:?}", one.rect, other.rect);
                }
            }
            // those of flights that matter are always there, and whole
            for (contact, flight) in radar.contacts.iter().zip(&traffic.flights) {
                let is_whole = traffic.layout.place(contact.track.number as usize).shape == Shape::Whole;
                assert!(contact.work.state != ControlState::Assumed || !flight.is_visible || is_whole);
            }
        }
        (moved / count as f32 / minutes as f32, longest)
    }

    /// The bounds: with 60 aircraft a label moves less than its own width in a minute; with 500, a screen as full as it can be, less than
    /// three times that. The longest move is from one side of the symbol to the other.
    #[test]
    fn labels_neither_overlap_nor_jump() {
        let (moved_per_minute, longest) = play(60, vec2(1244.0, 834.0), 4.0);
        assert!(moved_per_minute < 90.0 && longest < 360.0, "60 aircraft: {moved_per_minute} points a minute, {longest} at most");
        let (moved_per_minute, longest) = play(500, vec2(2560.0, 1440.0), 1.0);
        assert!(moved_per_minute < 300.0 && longest < 360.0, "500 aircraft: {moved_per_minute} points a minute, {longest} at most");
    }

    #[test]
    fn a_click_finds_the_field_the_label_and_the_symbol() {
        let mut radar = Radar { contacts: vec![assumed("ENFLD11", [0.0, 0.0]), assumed("DODGE11", [20.0, 0.0])], ..Radar::default() };
        let mut traffic = Traffic::default();
        radar.draw(&mut traffic, 0.0);
        let enfield = Subject::Callsign("ENFLD11".into());
        let centre = radar.view.rect.center();
        assert_eq!(traffic.hit(centre + vec2(3.0, -3.0)), Some(Hit { subject: enfield.clone(), part: Part::Symbol }));
        assert_eq!(traffic.hit(centre + vec2(-40.0, 60.0)), None);
        let rect = traffic.label_rect(&enfield).unwrap();
        // on the callsign, then under the mouse on the assigned heading that only the extended label shows
        let field_at = |traffic: &Traffic, pointer| match traffic.hit(pointer) {
            Some(Hit { subject, part: Part::Label { field: Some((kind, _)), .. } }) if subject == enfield => Some(kind),
            _ => None,
        };
        let on_callsign = rect.min + vec2(20.0, 10.0);
        assert_eq!(field_at(&traffic, on_callsign), Some(FieldKind::Callsign));
        radar.hovered = Some(enfield.clone());
        radar.draw(&mut traffic, 0.0);
        let extended = traffic.label_rect(&enfield).unwrap();
        assert!(extended.min == rect.min && extended.height() > rect.height());
        assert_eq!(field_at(&traffic, extended.left_bottom() + vec2(20.0, -10.0)), Some(FieldKind::AssignedHeading));

        traffic.drag_label(&enfield, vec2(60.0, 40.0));
        radar.hovered = None;
        radar.draw(&mut traffic, 0.0);
        assert!(traffic.label_rect(&enfield).unwrap().min.distance(rect.min + vec2(60.0, 40.0)) < 0.01);
        traffic.put_labels_back();
        traffic.settle();
        radar.draw(&mut traffic, 0.0);
        assert_eq!(traffic.label_rect(&enfield).unwrap(), rect);
    }

    /// The window sleeps between two pictures: what depends on real time goes on.
    #[test]
    fn time_goes_by_while_nothing_is_drawn() {
        let radar = Radar { contacts: vec![assumed("ENFLD11", [0.0, 0.0])], profile: LabelProfile::american_terminal(), ..Radar::default() };
        let mut traffic = Traffic::default();
        let mut shown_at = |now_s: f64| {
            traffic.catch_up(now_s, 0.016);
            radar.draw(&mut traffic, 0.016);
            let shows = |kind: FieldKind| traffic.flights[0].composed.lines().flatten().any(|cell| cell.shows == kind);
            [shows(FieldKind::Level), shows(FieldKind::ExitPoint)]
        };
        assert_eq!([shown_at(100.0), shown_at(103.1), shown_at(106.2)], [[true, false], [false, true], [true, false]]);
        // a long time in another view does not forget the flights that were there
        traffic.drag_label(&Subject::Callsign("ENFLD11".into()), vec2(20.0, 10.0));
        traffic.catch_up(1000.0, 0.016);
        radar.draw(&mut traffic, 0.016);
        assert!(traffic.layout.place(0).moved_by_hand);
    }

    /// Its label must not jump when a track gets a name.
    #[test]
    fn an_identified_echo_keeps_the_place_of_its_label() {
        let mut echo = assumed("ENFLD11", [0.0, 0.0]);
        let plan = echo.plan.take();
        let mut radar = Radar { contacts: vec![echo], ..Radar::default() };
        let mut traffic = Traffic::default();
        radar.draw(&mut traffic, 0.0);
        traffic.drag_label(&Subject::Track(0), vec2(30.0, 30.0));
        radar.contacts[0].plan = plan;
        radar.draw(&mut traffic, 0.0);
        assert!(traffic.flights.len() == 1 && traffic.layout.place(0).moved_by_hand);
        assert!(traffic.label_rect(&Subject::Callsign("ENFLD11".into())).is_some());
    }

    #[test]
    fn a_label_placed_by_hand_follows_a_track_joined_to_another() {
        let echo = |number: u32, east_nm: f64| {
            let mut echo = assumed("", [east_nm, 0.0]);
            (echo.plan, echo.track.number) = (None, number);
            echo
        };
        let mut radar = Radar { contacts: vec![echo(1, 0.0), echo(2, 1.0)], ..Radar::default() };
        let mut traffic = Traffic::default();
        radar.draw(&mut traffic, 0.0);
        traffic.drag_label(&Subject::Track(2), vec2(80.0, 50.0));
        let by_hand = traffic.layout.place(1).offset;
        // the older track goes on for both
        radar.contacts.truncate(1);
        radar.contacts[0].track.former_numbers = vec![2];
        radar.draw(&mut traffic, 0.0);
        let place = traffic.layout.place(0);
        assert!(place.moved_by_hand && place.offset == by_hand);
        // one that was placed by hand itself stays
        radar.contacts.push(echo(3, 5.0));
        radar.draw(&mut traffic, 0.0);
        traffic.drag_label(&Subject::Track(3), vec2(9.0, 9.0));
        radar.contacts.truncate(1);
        radar.contacts[0].track.former_numbers = vec![2, 3];
        radar.draw(&mut traffic, 0.0);
        assert_eq!(traffic.layout.place(0).offset, by_hand);
    }

    #[test]
    fn a_track_stays_at_its_last_plot_when_asked() {
        let mut contact = assumed("ENFLD11", [2.0, 0.0]);
        (contact.track.velocity_mps, contact.track.has_velocity) = ([200.0, 0.0], true);
        contact.track.plotted_position = Some([0.0, 0.0]);
        // the newest dot was left after that plot
        contact.track.history = vec![[1000.0, 0.0], [-1000.0, 0.0]];
        let radar = Radar { contacts: vec![contact], ..Radar::default() };
        let drawn = |moves_at_turns: bool| {
            let mut traffic = Traffic { moves_at_turns, ..Traffic::default() };
            let canvas = radar.draw(&mut traffic, 0.0);
            let dots = canvas.instances.iter().filter(|instance| instance.kind == kind::DISC && instance.shape[0] == HISTORY_RADIUS).count();
            (traffic.flights[0].symbol, dots)
        };
        let (at_plot, dots) = drawn(true);
        assert!(at_plot.distance(radar.view.to_screen([0.0, 0.0])) < 0.01 && dots == 1);
        let (predicted, dots) = drawn(false);
        assert!(predicted.distance(radar.view.to_screen([2.0 * METRES_PER_NM, 0.0])) < 0.01 && dots == 2);
    }

    #[test]
    fn a_conflict_is_drawn_in_red_and_what_is_off_screen_is_not_drawn() {
        let mut radar = Radar { contacts: vec![assumed("ENFLD11", [0.0, 0.0]), assumed("DODGE11", [2000.0, 0.0])], ..Radar::default() };
        let mut traffic = Traffic::default();
        let calm = radar.draw(&mut traffic, 0.0);
        assert!(traffic.label_rect(&Subject::Callsign("DODGE11".into())).is_none());
        radar.contacts[1].track.position = [10_000.0, 0.0];
        let between = [radar.contacts[0].subject(), radar.contacts[1].subject()];
        radar.conflicts = vec![Conflict { between, in_s: 40.0, closest_nm: 1.0, vertical_ft: 0.0, is_now: false }];
        let alert = radar.draw(&mut traffic, 0.0);
        let filled = |canvas: &Canvas| canvas.instances.iter().filter(|instance| instance.color == Theme::night().conflict_label.to_array()).count();
        assert_eq!((filled(&calm), filled(&alert)), (0, 2));
    }

    #[test]
    fn a_flight_outside_the_levels_keeps_its_symbol_alone_unless_it_matters() {
        // all at level 180
        let mut contacts: Vec<Contact> = ["OTHER1", "MINE1", "MAYDAY1", "POINTED1", "SILENT1"].iter().enumerate().map(|(i, callsign)| assumed(callsign, [i as f64 * 10.0 - 20.0, 0.0])).collect();
        contacts.iter_mut().for_each(|contact| contact.work.state = ControlState::NotConcerned);
        contacts[1].work.state = ControlState::Assumed;
        contacts[2].track.code = Some(7700);
        contacts[4].track.altitude_ft = None;
        let mut radar = Radar { contacts, hovered: Some(Subject::Callsign("POINTED1".into())), ..Radar::default() };
        let labelled = |radar: &Radar| {
            let mut traffic = Traffic::default();
            traffic.settle();
            // the mouse finds what a first frame drew
            radar.draw(&mut traffic, 0.0);
            let canvas = radar.draw(&mut traffic, 0.0);
            let symbols = canvas.instances.iter().filter(|instance| instance.kind == kind::DISC && instance.shape[0] == 4.0).count();
            let labels = radar.contacts.iter().map(|contact| traffic.label_rect(&contact.subject()).is_some()).collect::<Vec<_>>();
            (symbols, labels, traffic.reduced_count())
        };
        assert_eq!(labelled(&radar), (5, vec![true; 5], 0));
        radar.layers.levels = map::LevelFilter { is_on: true, lowest: 0, highest: 100 };
        assert_eq!(labelled(&radar), (5, vec![false, true, true, true, true], 1));
    }

    #[test]
    fn vectors_and_history_are_as_long_as_asked() {
        let mut contact = assumed("ENFLD11", [0.0, 0.0]);
        // 480 kt to the east: 8 NM a minute, 69.6 points
        (contact.track.velocity_mps, contact.track.has_velocity) = ([480.0 * MPS_PER_KNOT, 0.0], true);
        contact.track.history = (1..=picture::HISTORY_LENGTH).map(|step| [-500.0 * step as f64, 0.0]).collect();
        let mut radar = Radar { contacts: vec![contact], ..Radar::default() };
        let centre_x = radar.view.rect.center().x;
        // where the vector ends and its graduations stand, from the symbol, and how many dots there are; each has a size of its own
        let drawn = |radar: &Radar| {
            let canvas = radar.draw(&mut Traffic::default(), 0.0);
            let of_size = |kind: u32, size: f32| canvas.instances.iter().filter(move |instance| instance.kind == kind && instance.shape[0] == size);
            let vector_end = of_size(kind::LINE, 1.4).map(|line| line.b[0] - centre_x).fold(0.0, f32::max);
            let graduations: Vec<f32> = of_size(kind::LINE, 1.2).map(|line| line.a[0] - centre_x).collect();
            (vector_end, graduations, of_size(kind::DISC, HISTORY_RADIUS).count())
        };
        let (end, graduations, dots) = drawn(&radar);
        assert!((end - 69.6).abs() < 0.1 && graduations.is_empty() && dots == 6, "{end} {graduations:?} {dots}");
        (radar.layers.vector_length_s, radar.layers.history_dots) = (180, 2);
        let (end, graduations, dots) = drawn(&radar);
        assert!((end - 208.8).abs() < 0.3 && dots == 2, "{end} {dots}");
        assert!(graduations.len() == 2 && (graduations[0] - 69.6).abs() < 0.1 && (graduations[1] - 139.2).abs() < 0.2, "{graduations:?}");
        // from far away they would touch each other
        radar.view.metres_per_point *= 20.0;
        assert!(drawn(&radar).1.is_empty());
    }
}
