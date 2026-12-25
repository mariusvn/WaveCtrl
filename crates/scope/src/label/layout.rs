//! Where labels go: they never overlap, keep their place until they must move, then move as little as possible.
//!
//! Each label keeps, from one frame to the next, its offset from its symbol in points, so that it follows the aircraft whatever the zoom.
//! Labels are looked at one after the other, by priority: each avoids those already settled, and only a label in trouble searches.
//! A search compares places by a cost in points: length of the leader, side of the symbol, distance to move, and what would be covered.

mod grid;

use egui::{Pos2, Rect, Vec2, vec2};
use grid::Grid;

/// Who keeps its place when two labels want the same, the first one first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub enum Priority {
    Conflict,
    Selected,
    Assumed,
    /// Announced, concerned or hostile.
    Watched,
    #[default]
    Other,
}

impl Priority {
    /// Its label is never reduced to a line nor hidden.
    fn is_always_whole(self) -> bool {
        self <= Priority::Assumed
    }
}

/// The label one aircraft wants in this frame. Everything is in window points.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Request {
    /// From `Layout::add`.
    pub place: usize,
    pub symbol: Pos2,
    /// End of its speed vector, which labels avoid.
    pub vector_end: Option<Pos2>,
    pub size: Vec2,
    /// When there is no room for the whole: its first line.
    pub one_line_size: Vec2,
    pub priority: Priority,
    /// Under the mouse: it does not move.
    pub is_held: bool,
}

/// Where labels may go, in window points.
#[derive(Clone, Copy, Debug)]
pub struct Ground<'a> {
    pub bounds: Rect,
    /// Never covered.
    pub obstacles: &'a [Rect],
    /// Better left free. Only a label that looks for a place anyway takes them into account: none leaves because of them.
    pub quiet_areas: &'a [Rect],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Shape {
    #[default]
    Whole,
    OneLine,
    Hidden,
}

/// What is remembered of a label between frames.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Place {
    /// Of the top left corner of the label, from its symbol.
    pub offset: Vec2,
    /// Glides towards `offset`.
    pub drawn_offset: Vec2,
    pub size: Vec2,
    pub shape: Shape,
    pub moved_by_hand: bool,
    is_placed: bool,
    since_move_s: f32,
    since_shape_s: f32,
}

impl Place {
    pub fn drawn_rect(&self, symbol: Pos2) -> Rect {
        Rect::from_min_size(symbol + self.drawn_offset, self.size)
    }

    pub fn settled_rect(&self, symbol: Pos2) -> Rect {
        Rect::from_min_size(symbol + self.offset, self.size)
    }

    fn resize(&mut self, size: Vec2) {
        if self.size != size {
            let shift = grown(self.offset, self.size, size, false) - self.offset;
            self.offset += shift;
            self.drawn_offset += shift;
            self.size = size;
        }
    }

    fn move_to(&mut self, offset: Vec2) {
        self.offset = offset;
        self.since_move_s = 0.0;
    }

    fn take_shape(&mut self, shape: Shape, size: Vec2, offset: Vec2) {
        if self.shape == Shape::Hidden {
            // it appears where it belongs, it does not fly in
            self.drawn_offset = offset;
        }
        (self.shape, self.size) = (shape, size);
        self.since_shape_s = 0.0;
        self.move_to(offset);
    }
}

/// Offset of a label of size `old` at `offset` once it has the size `new`. The corner near the symbol stays; with `keeps_top`, the first
/// line stays as well when it can, so that what is under the mouse does not slip away.
pub fn grown(offset: Vec2, old: Vec2, new: Vec2, keeps_top: bool) -> Vec2 {
    let is_left = offset.x + old.x <= 0.0;
    let is_beside = is_left || offset.x >= 0.0;
    let is_above = offset.y + old.y <= 0.0;
    vec2(
        if is_left { offset.x + old.x - new.x } else { offset.x },
        if is_above && !(keeps_top && is_beside) { offset.y + old.y - new.y } else { offset.y },
    )
}

/// Usual place of a label, to the right and up.
pub fn usual_offset(size: Vec2) -> Vec2 {
    vec2(SIDE_GAP, -RISE - size.y)
}

/// From the symbol to the near corner of a label in its usual place: that of the mock-ups.
const SIDE_GAP: f32 = 17.0;
const RISE: f32 = 11.3;
/// Free around a symbol: its own label comes no closer.
const SYMBOL_CLEARANCE: f32 = 11.0;
const OTHER_SYMBOL_RADIUS: f32 = 6.0;
/// Farther, nobody knows whose label it is.
const LONGEST_LEADER: f32 = 110.0;
/// Of the leader of a label in its usual place, which costs nothing.
const USUAL_LEADER: f32 = 21.0;
/// Left between labels by one that moves, so that it does not have to move again in the next frame.
const GAP: f32 = 3.0;
/// Labels may touch by this much before one moves.
const TOLERANCE: f32 = 0.5;
/// Room that a reduced or hidden label needs around it to come back.
const ROOM_TO_COME_BACK: f32 = 8.0;

// costs, in points of leader
const COST_OF_MOVING: f32 = 10.0;
const COST_PER_POINT_MOVED: f32 = 0.5;
/// More than all the rest of an ordinary place together: a limit of this cost means "without covering an aircraft".
const COST_OF_SYMBOL: f32 = 190.0;
const COST_OF_LINE: f32 = 30.0;
const COST_PER_POINT_OF_LINE: f32 = 0.3;
const COST_OF_PUSHING: f32 = 30.0;
const COST_OF_LEADER_ACROSS_LABEL: f32 = 50.0;
const COST_OUTSIDE: f32 = 40.0;
/// Names of the map: covering one is worth less than any fault with the traffic, and several hardly more.
const COST_OF_QUIET_AREA: f32 = 25.0;
const COST_OF_ONE_MORE_QUIET_AREA: f32 = 5.0;
const HIGHEST_COST_OF_QUIET_AREAS: f32 = 40.0;
/// A label that costs less stays without looking for better.
const BEARABLE_COST: f32 = 16.0;
/// What a better place must save.
const WORTH_MOVING: f32 = 8.0;

/// A label that is only uncomfortable looks for better one frame in this many, and not soon after it moved.
const TURNS: usize = 8;
const REST_AFTER_MOVE_S: f32 = 2.0;
const REST_AFTER_SHAPE_S: f32 = 1.0;
/// Of the exponential approach: 97 % of the way in 120 ms.
const GLIDE_S: f32 = 0.034;

#[derive(Clone, Copy)]
struct Segment {
    from: Pos2,
    to: Pos2,
}

/// What a label must avoid in this frame. `labels`, `symbols`: by index of request.
#[derive(Default)]
struct Surroundings {
    bounds: Option<Rect>,
    obstacles: Vec<Rect>,
    symbols: Grid,
    symbol_of: Vec<Pos2>,
    labels: Grid,
    /// Where each label is, `Rect::NOTHING` when it has no place.
    rect_of: Vec<Rect>,
    priority_of: Vec<Priority>,
    /// Those that moved or stayed already in this frame: the others give way to them.
    is_settled: Vec<bool>,
    lines: Grid,
    segments: Vec<Segment>,
    quiet: Grid,
    quiet_areas: Vec<Rect>,
}

/// Places of all labels. Its results depend on nothing but its calls.
#[derive(Default)]
pub struct Layout {
    places: Vec<Place>,
    around: Surroundings,
    /// Indexes of requests, by priority.
    order: Vec<usize>,
    candidates: Vec<(f32, Vec2)>,
    blockers: Vec<Rect>,
    previous: Vec<Request>,
    frame: usize,
    /// Frames since something changed.
    calm_frames: usize,
    is_gliding: bool,
    is_settling: bool,
    /// While it searches for a label that starts afresh: how far it goes costs nothing.
    is_moving_free: bool,
}

impl Layout {
    pub fn add(&mut self) -> usize {
        self.places.push(Place::default());
        self.places.len() - 1
    }

    pub fn place(&self, place: usize) -> &Place {
        &self.places[place]
    }

    /// Forgets the places for which `is_kept` is false; the others are renumbered in the same order.
    pub fn retain(&mut self, mut is_kept: impl FnMut(usize) -> bool) {
        let mut place = 0;
        self.places.retain(|_| {
            place += 1;
            is_kept(place - 1)
        });
        self.previous.clear();
        self.order.clear();
    }

    /// Moves a label with the mouse; it then stays there and the others give way.
    pub fn drag(&mut self, place: usize, delta: Vec2) {
        let place = &mut self.places[place];
        (place.moved_by_hand, place.is_placed, place.shape) = (true, true, Shape::Whole);
        place.offset += delta;
        place.drawn_offset = place.offset;
        self.calm_frames = 0;
    }

    /// The label of `to` goes on where that of `from` was: they are the same aircraft. The one of `from` starts afresh.
    pub fn hand_over(&mut self, from: usize, to: usize) {
        self.places[to] = std::mem::take(&mut self.places[from]);
        self.calm_frames = 0;
    }

    /// Every label forgets where it was and takes the best place it finds.
    pub fn put_back(&mut self) {
        for place in &mut self.places {
            (place.moved_by_hand, place.is_placed) = (false, false);
        }
        self.calm_frames = 0;
    }

    /// Whether the next frame would differ from this one, even if no aircraft moves.
    pub fn is_moving(&self) -> bool {
        self.is_gliding || self.calm_frames < TURNS
    }

    /// Requests of the last frame, those that gave way last.
    pub fn from_lowest_priority(&self) -> impl Iterator<Item = &Request> {
        self.order.iter().rev().map(move |&index| &self.previous[index])
    }

    /// Time went by without a frame: labels are rested, and none glides.
    pub fn wait(&mut self, idle_s: f32) {
        for place in &mut self.places {
            place.since_move_s += idle_s;
            place.since_shape_s += idle_s;
        }
    }

    /// Finds a place for every label of `requests`. `delta_s` is real time.
    pub fn arrange(&mut self, requests: &[Request], ground: &Ground, delta_s: f32) {
        let is_unchanged = self.previous == requests && self.around.obstacles == ground.obstacles && self.around.bounds == Some(ground.bounds);
        self.calm_frames = if is_unchanged { self.calm_frames.saturating_add(1) } else { 0 };
        // nobody has anything left to look for
        if self.calm_frames <= TURNS {
            self.place_all(requests, ground, delta_s);
            self.previous.clear();
            self.previous.extend_from_slice(requests);
        }
        self.glide(requests, delta_s);
    }

    /// As `arrange`, and at once as if time had passed: for a picture, or a jump to another moment. Labels also leave the quiet areas.
    pub fn settle(&mut self, requests: &[Request], ground: &Ground) {
        self.is_settling = true;
        // labels push one another: three passes are usual with 500 of them
        for _ in 0..8 {
            if !self.place_all(requests, ground, REST_AFTER_MOVE_S) {
                break;
            }
        }
        self.is_settling = false;
        self.previous.clear();
        self.previous.extend_from_slice(requests);
        self.calm_frames = TURNS;
        self.glide(requests, f32::INFINITY);
    }

    fn glide(&mut self, requests: &[Request], delta_s: f32) {
        let share = 1.0 - (-delta_s / GLIDE_S).exp();
        self.is_gliding = false;
        for request in requests {
            let place = &mut self.places[request.place];
            let left = place.offset - place.drawn_offset;
            if left.length_sq() * (1.0 - share).powi(2) < 0.1 {
                place.drawn_offset = place.offset;
            } else {
                place.drawn_offset += left * share;
                self.is_gliding = true;
            }
        }
    }

    /// Returns whether a label moved or changed its shape.
    fn place_all(&mut self, requests: &[Request], ground: &Ground, delta_s: f32) -> bool {
        self.frame = self.frame.wrapping_add(1);
        for request in requests {
            let place = &mut self.places[request.place];
            place.since_move_s += delta_s;
            place.since_shape_s += delta_s;
            match place.shape {
                Shape::Whole if place.is_placed => place.resize(request.size),
                Shape::OneLine if place.is_placed => place.resize(request.one_line_size),
                _ => {}
            }
        }
        let places = &self.places;
        self.order.clear();
        self.order.extend(0..requests.len());
        self.order.sort_unstable_by_key(|&index| {
            let request = &requests[index];
            (!(places[request.place].moved_by_hand || request.is_held), request.priority, request.place)
        });
        self.around.look(requests, places, ground);
        let mut has_changed = false;
        for turn in 0..self.order.len() {
            let index = self.order[turn];
            let request = &requests[index];
            let is_its_turn = self.is_settling || (request.place + self.frame).is_multiple_of(TURNS);
            let before = self.places[request.place];
            self.place_one(index, request, is_its_turn);
            let place = &self.places[request.place];
            has_changed |= !before.is_placed || before.shape != place.shape || before.offset != place.offset;
            let rect = if place.shape == Shape::Hidden { Rect::NOTHING } else { place.settled_rect(request.symbol) };
            self.around.settle(index, request.symbol, rect);
        }
        has_changed
    }

    fn place_one(&mut self, index: usize, request: &Request, is_its_turn: bool) {
        let place = self.places[request.place];
        if !place.is_placed {
            self.give_first_place(index, request);
            return;
        }
        if place.moved_by_hand || request.is_held {
            return;
        }
        if place.shape != Shape::Whole && request.priority.is_always_whole() {
            let offset = self.search_whole_at_any_cost(index, request);
            self.places[request.place].take_shape(Shape::Whole, request.size, offset);
            return;
        }
        let is_rested = place.since_shape_s >= REST_AFTER_SHAPE_S;
        if place.shape == Shape::Hidden {
            if is_its_turn && is_rested && let Some(offset) = self.search(index, request, request.one_line_size, ROOM_TO_COME_BACK, COST_OF_SYMBOL) {
                self.places[request.place].take_shape(Shape::OneLine, request.one_line_size, offset);
            }
            return;
        }
        match self.around.cost_of(index, request.symbol, place.settled_rect(request.symbol).expand(-TOLERANCE), 0.0, f32::INFINITY) {
            None => self.leave(index, request),
            Some(covered) => {
                if !is_its_turn {
                    return;
                }
                if place.shape == Shape::OneLine
                    && is_rested
                    && let Some(offset) = self.search(index, request, request.size, ROOM_TO_COME_BACK, COST_OF_SYMBOL)
                {
                    self.places[request.place].take_shape(Shape::Whole, request.size, offset);
                    return;
                }
                let quiet = if self.is_settling { self.around.cost_of_quiet_areas(place.settled_rect(request.symbol)) } else { 0.0 };
                let cost = covered + quiet + cost_of_place(place.offset, place.size).unwrap_or(LONGEST_LEADER);
                let may_move = place.since_move_s >= REST_AFTER_MOVE_S || covered >= COST_OF_SYMBOL;
                if cost <= BEARABLE_COST || !may_move {
                    return;
                }
                self.is_moving_free = quiet > 0.0;
                let better = self.search(index, request, place.size, GAP, cost - WORTH_MOVING);
                self.is_moving_free = false;
                if let Some(offset) = better {
                    self.places[request.place].move_to(offset);
                } else if covered >= COST_OF_SYMBOL
                    && place.shape == Shape::Whole
                    && is_rested
                    && !request.priority.is_always_whole()
                    && let Some(offset) = self.search(index, request, request.one_line_size, GAP, COST_OF_SYMBOL)
                {
                    // a line that hides no aircraft is better than a whole label over one
                    self.places[request.place].take_shape(Shape::OneLine, request.one_line_size, offset);
                }
            }
        }
    }

    fn give_first_place(&mut self, index: usize, request: &Request) {
        let (shape, size, offset) = if request.priority.is_always_whole() {
            (Shape::Whole, request.size, self.search_whole_at_any_cost(index, request))
        } else if let Some(offset) = self.search(index, request, request.size, GAP, COST_OF_SYMBOL) {
            (Shape::Whole, request.size, offset)
        } else if let Some(offset) = self.search(index, request, request.one_line_size, GAP, f32::INFINITY) {
            (Shape::OneLine, request.one_line_size, offset)
        } else {
            (Shape::Hidden, request.one_line_size, usual_offset(request.one_line_size))
        };
        let place = &mut self.places[request.place];
        if place.size == Vec2::ZERO {
            place.drawn_offset = offset;
        }
        place.take_shape(shape, size, offset);
        place.is_placed = true;
    }

    /// Its place was taken by a label of a higher priority or by an obstacle.
    fn leave(&mut self, index: usize, request: &Request) {
        let place = self.places[request.place];
        if let Some(offset) = self.search(index, request, place.size, GAP, f32::INFINITY) {
            self.places[request.place].move_to(offset);
        } else if request.priority.is_always_whole() {
            let offset = self.least_covered(index, request, place.size);
            if offset != place.offset {
                self.places[request.place].move_to(offset);
            }
        } else if place.shape == Shape::Whole && let Some(offset) = self.search(index, request, request.one_line_size, GAP, f32::INFINITY) {
            self.places[request.place].take_shape(Shape::OneLine, request.one_line_size, offset);
        } else {
            let place = &mut self.places[request.place];
            (place.shape, place.since_shape_s) = (Shape::Hidden, 0.0);
        }
    }

    /// The cheapest free place for a label of this size, if it costs less than `limit`. `room` must be free around it: `GAP`, or
    /// `ROOM_TO_COME_BACK`.
    fn search(&mut self, index: usize, request: &Request, size: Vec2, room: f32, mut limit: f32) -> Option<Vec2> {
        self.gather_candidates(index, request, size);
        let mut best = None;
        for &(cost, offset) in &self.candidates {
            if cost >= limit {
                // sorted, and what is covered only adds to the cost
                break;
            }
            let rect = Rect::from_min_size(request.symbol + offset, size);
            if let Some(covered) = self.around.cost_of(index, request.symbol, rect, room, limit - cost) {
                (best, limit) = (Some(offset), cost + covered);
            }
        }
        best
    }

    fn search_whole_at_any_cost(&mut self, index: usize, request: &Request) -> Vec2 {
        self.search(index, request, request.size, GAP, f32::INFINITY).unwrap_or_else(|| self.least_covered(index, request, request.size))
    }

    /// For a label that must be shown whole although every place is taken. It changes its mind only for a much better one.
    fn least_covered(&mut self, index: usize, request: &Request, size: Vec2) -> Vec2 {
        let place = self.places[request.place];
        let current = grown(place.offset, place.size, size, false);
        self.gather_candidates(index, request, size);
        let mut best = (if place.is_placed { self.around.covered_area(index, request.symbol, current, size) * 0.6 } else { f32::INFINITY }, current);
        for &(cost, offset) in &self.candidates {
            let covered = self.around.covered_area(index, request.symbol, offset, size) + cost;
            if covered < best.0 {
                best = (covered, offset);
            }
        }
        best.1
    }

    /// Fills `candidates`, the cheapest first, with places next to what blocks the label where it is, then around the symbol.
    fn gather_candidates(&mut self, index: usize, request: &Request, size: Vec2) {
        let place = self.places[request.place];
        let current = place.is_placed.then(|| grown(place.offset, place.size, size, false));
        let is_moving_free = self.is_moving_free;
        self.candidates.clear();
        let candidates = &mut self.candidates;
        let mut propose = |offset: Vec2| {
            let moving = match current {
                Some(current) if !is_moving_free && (offset - current).length_sq() > 0.25 => COST_OF_MOVING + COST_PER_POINT_MOVED * (offset - current).length(),
                _ => 0.0,
            };
            if let Some(cost) = cost_of_place(offset, size) {
                candidates.push((cost + moving, offset));
            }
        };
        if let Some(current) = current {
            propose(current);
            let rect = Rect::from_min_size(request.symbol + current, size);
            self.around.blockers(index, request.symbol, rect, &mut self.blockers);
            let all = self.blockers.iter().fold(Rect::NOTHING, |all, blocker| all.union(*blocker));
            for blocker in self.blockers.iter().chain(&[all]).filter(|blocker| blocker.is_positive()) {
                let blocker = blocker.translate(-request.symbol.to_vec2()).expand(GAP + 0.1);
                propose(vec2(blocker.left() - size.x, current.y));
                propose(vec2(blocker.right(), current.y));
                propose(vec2(current.x, blocker.top() - size.y));
                propose(vec2(current.x, blocker.bottom()));
            }
        }
        for farther in [0.0, 14.0, 30.0, 50.0, 74.0] {
            let (side, rise) = (SIDE_GAP + farther * 0.7, RISE + farther * 0.7);
            let (right, left) = (side, -side - size.x);
            let (up, down) = (-rise - size.y, rise);
            for x in [right, left] {
                propose(vec2(x, up));
                propose(vec2(x, down));
                propose(vec2(x, -size.y / 2.0));
            }
            for share_to_the_left in [0.5, 0.2, 0.8] {
                propose(vec2(-size.x * share_to_the_left, up - 6.0));
                propose(vec2(-size.x * share_to_the_left, down + 6.0));
            }
        }
        self.candidates.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.x.total_cmp(&b.1.x)).then(a.1.y.total_cmp(&b.1.y)));
    }
}

/// Cost of a label there if it were alone; none if it covers its own symbol or is too far from it.
fn cost_of_place(offset: Vec2, size: Vec2) -> Option<f32> {
    let label = Rect::from_min_size(offset.to_pos2(), size);
    let leader = label.clamp(Pos2::ZERO).to_vec2().length();
    if !(SYMBOL_CLEARANCE..=LONGEST_LEADER).contains(&leader) {
        return None;
    }
    let is_above = label.bottom() <= 0.0;
    let is_below = label.top() >= 0.0;
    let side = if label.left() >= 0.0 {
        if is_above { 0.0 } else if is_below { 3.0 } else { 5.0 }
    } else if label.right() <= 0.0 {
        if is_above { 8.0 } else if is_below { 9.0 } else { 11.0 }
    } else if is_above {
        11.0
    } else {
        12.0
    };
    Some(side + (leader - USUAL_LEADER).max(0.0))
}

impl Surroundings {
    fn look(&mut self, requests: &[Request], places: &[Place], ground: &Ground) {
        let bounds = ground.bounds;
        self.bounds = Some(bounds);
        self.obstacles.clear();
        self.obstacles.extend_from_slice(ground.obstacles);
        self.quiet_areas.clear();
        self.quiet_areas.extend_from_slice(ground.quiet_areas);
        self.quiet.clear(bounds);
        for (index, area) in ground.quiet_areas.iter().enumerate() {
            self.quiet.insert(*area, index);
        }
        self.symbol_of.clear();
        self.symbol_of.extend(requests.iter().map(|request| request.symbol));
        self.priority_of.clear();
        self.priority_of.extend(requests.iter().map(|request| request.priority));
        self.is_settled.clear();
        self.is_settled.resize(requests.len(), false);
        self.rect_of.clear();
        self.rect_of.extend(requests.iter().map(|request| {
            let place = &places[request.place];
            if place.is_placed && place.shape != Shape::Hidden { place.settled_rect(request.symbol) } else { Rect::NOTHING }
        }));
        self.symbols.clear(bounds);
        self.labels.clear(bounds);
        self.lines.clear(bounds);
        self.segments.clear();
        for (index, request) in requests.iter().enumerate() {
            self.symbols.insert(Rect::from_pos(request.symbol), index);
            if self.rect_of[index].is_positive() {
                self.labels.insert(self.rect_of[index], index);
            }
            if let Some(end) = request.vector_end {
                self.add_line(request.symbol, end);
            }
        }
    }

    /// In short pieces: the grid would look everywhere for a long one, and each piece covered counts.
    fn add_line(&mut self, from: Pos2, to: Pos2) {
        const PIECE: f32 = 48.0;
        let Some([start, end]) = self.bounds.and_then(|bounds| part_inside(from, to, bounds)) else { return };
        let (from, to) = (from + (to - from) * start, from + (to - from) * end);
        let pieces = (from.distance(to) / PIECE).ceil().max(1.0) as usize;
        let step = (to - from) / pieces as f32;
        for piece in 0..pieces {
            let segment = Segment { from: from + step * piece as f32, to: from + step * (piece + 1) as f32 };
            self.lines.insert(Rect::from_two_pos(segment.from, segment.to), self.segments.len());
            self.segments.push(segment);
        }
    }

    /// The label `index` stays in `rect` for this frame.
    fn settle(&mut self, index: usize, symbol: Pos2, rect: Rect) {
        self.is_settled[index] = true;
        if self.rect_of[index] != rect {
            self.rect_of[index] = rect;
            if rect.is_positive() {
                self.labels.insert(rect, index);
            }
        }
        if rect.is_positive() {
            self.add_line(symbol, rect.clamp(symbol));
        }
    }

    /// What the label `index` would cover in `rect`; none if the place is taken or if it costs `limit` or more. `room` must
    /// be free around it.
    fn cost_of(&mut self, index: usize, symbol: Pos2, rect: Rect, room: f32, limit: f32) -> Option<f32> {
        let claimed = rect.expand(room);
        if self.obstacles.iter().any(|obstacle| !obstacle.contains(symbol) && overlaps(*obstacle, claimed)) {
            return None;
        }
        let (mut cost, mut is_taken) = (0.0, false);
        // where it already is, the others give way in this very frame; one that comes back pushes nobody of its own importance
        let (is_there, is_coming_back) = (room == 0.0, room > GAP);
        self.labels.each(claimed, |other| {
            if other != index && overlaps(self.rect_of[other], claimed) {
                if self.is_settled[other] || (is_coming_back && self.priority_of[other] <= self.priority_of[index]) {
                    is_taken = true;
                } else if !is_there {
                    cost += COST_OF_PUSHING;
                }
            }
            !is_taken && cost < limit
        });
        if is_taken || cost >= limit {
            return None;
        }
        if let Some(bounds) = self.bounds {
            let outside = (bounds.left() - rect.left()).max(0.0) + (rect.right() - bounds.right()).max(0.0) + (bounds.top() - rect.top()).max(0.0) + (rect.bottom() - bounds.bottom()).max(0.0);
            if outside > 0.0 {
                cost += COST_OUTSIDE + outside;
            }
        }
        let near = rect.expand(OTHER_SYMBOL_RADIUS);
        self.symbols.each(near, |other| {
            if other != index && near.contains(self.symbol_of[other]) {
                cost += COST_OF_SYMBOL;
            }
            cost < limit
        });
        if cost >= limit {
            return None;
        }
        self.lines.each(rect, |line| {
            let Segment { from, to } = self.segments[line];
            if let Some([start, end]) = part_inside(from, to, rect) {
                let covered = from.distance(to) * (end - start);
                if covered > 3.0 {
                    cost += COST_OF_LINE + COST_PER_POINT_OF_LINE * covered;
                }
            }
            cost < limit
        });
        if !is_there && cost < limit {
            cost += self.cost_of_quiet_areas(rect);
        }
        let leader_end = rect.clamp(symbol);
        if cost < limit && symbol.distance(leader_end) > USUAL_LEADER {
            self.labels.each(Rect::from_two_pos(symbol, leader_end), |other| {
                let label = self.rect_of[other];
                if other != index && self.is_settled[other] && label.is_positive() && part_inside(symbol, leader_end, label).is_some() {
                    cost += COST_OF_LEADER_ACROSS_LABEL;
                }
                cost < limit
            });
        }
        (cost < limit).then_some(cost)
    }

    fn cost_of_quiet_areas(&mut self, rect: Rect) -> f32 {
        let mut covered = 0;
        self.quiet.each(rect, |area| {
            covered += usize::from(overlaps(self.quiet_areas[area], rect));
            true
        });
        match covered {
            0 => 0.0,
            _ => (COST_OF_QUIET_AREA + COST_OF_ONE_MORE_QUIET_AREA * (covered - 1) as f32).min(HIGHEST_COST_OF_QUIET_AREAS),
        }
    }

    /// Rectangles that make `rect` a bad place for the label `index`.
    fn blockers(&mut self, index: usize, symbol: Pos2, rect: Rect, blockers: &mut Vec<Rect>) {
        blockers.clear();
        blockers.extend(self.obstacles.iter().filter(|obstacle| !obstacle.contains(symbol) && overlaps(**obstacle, rect)));
        self.labels.each(rect, |other| {
            if other != index && self.is_settled[other] && overlaps(self.rect_of[other], rect) {
                blockers.push(self.rect_of[other]);
            }
            true
        });
        let near = rect.expand(OTHER_SYMBOL_RADIUS);
        self.symbols.each(near, |other| {
            if other != index && near.contains(self.symbol_of[other]) {
                blockers.push(Rect::from_center_size(self.symbol_of[other], Vec2::splat(2.0 * OTHER_SYMBOL_RADIUS)));
            }
            true
        });
    }

    fn covered_area(&mut self, index: usize, symbol: Pos2, offset: Vec2, size: Vec2) -> f32 {
        let rect = Rect::from_min_size(symbol + offset, size);
        let common_area = |other: Rect| if overlaps(other, rect) { other.intersect(rect).area() } else { 0.0 };
        let mut area: f32 = self.obstacles.iter().filter(|obstacle| !obstacle.contains(symbol)).map(|obstacle| common_area(*obstacle)).sum();
        self.labels.each(rect, |other| {
            if other != index && self.is_settled[other] {
                area += common_area(self.rect_of[other]);
            }
            true
        });
        area
    }
}

fn overlaps(one: Rect, other: Rect) -> bool {
    one.min.x < other.max.x && other.min.x < one.max.x && one.min.y < other.max.y && other.min.y < one.max.y
}

/// The part of a segment inside `rect`, as shares of its length from `from`.
pub fn part_inside(from: Pos2, to: Pos2, rect: Rect) -> Option<[f32; 2]> {
    let direction = to - from;
    let (mut start, mut end) = (0.0f32, 1.0f32);
    for (from, direction, low, high) in [(from.x, direction.x, rect.min.x, rect.max.x), (from.y, direction.y, rect.min.y, rect.max.y)] {
        if direction == 0.0 {
            if from < low || from > high {
                return None;
            }
        } else {
            let (one, other) = ((low - from) / direction, (high - from) / direction);
            start = start.max(one.min(other));
            end = end.min(one.max(other));
        }
    }
    (start <= end).then_some([start, end])
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOUNDS: Rect = Rect { min: Pos2::ZERO, max: Pos2 { x: 1244.0, y: 834.0 } };
    const FREE: Ground = Ground { bounds: BOUNDS, obstacles: &[], quiet_areas: &[] };
    const FRAME_S: f32 = 1.0 / 60.0;

    fn request(layout: &mut Layout, symbol: [f32; 2], priority: Priority) -> Request {
        Request { place: layout.add(), symbol: symbol.into(), vector_end: None, size: vec2(105.0, 54.0), one_line_size: vec2(80.0, 22.0), priority, is_held: false }
    }

    fn rect(layout: &Layout, request: &Request) -> Rect {
        layout.place(request.place).settled_rect(request.symbol)
    }

    #[test]
    fn alone_it_goes_up_right_and_follows_its_symbol() {
        let mut layout = Layout::default();
        let mut requests = [request(&mut layout, [600.0, 400.0], Priority::Other)];
        for _ in 0..50 {
            layout.arrange(&requests, &FREE, FRAME_S);
            assert_eq!(layout.place(0).offset, usual_offset(requests[0].size));
            requests[0].symbol.x += 3.0;
        }
    }

    #[test]
    fn the_lower_priority_gives_way_and_the_other_keeps_its_place() {
        let mut layout = Layout::default();
        let mut requests = [request(&mut layout, [600.0, 400.0], Priority::Other), request(&mut layout, [900.0, 400.0], Priority::Assumed)];
        for _ in 0..300 {
            layout.arrange(&requests, &FREE, FRAME_S);
            assert_eq!(layout.place(1).offset, usual_offset(requests[1].size));
            assert!(!overlaps(rect(&layout, &requests[0]).expand(-TOLERANCE), rect(&layout, &requests[1])));
            requests[1].symbol.x -= 1.5;
        }
        assert_ne!(layout.place(0).offset, usual_offset(requests[0].size));
    }

    #[test]
    fn an_obstacle_or_a_label_moved_by_hand_is_avoided() {
        let mut layout = Layout::default();
        let requests = [request(&mut layout, [600.0, 400.0], Priority::Conflict), request(&mut layout, [640.0, 500.0], Priority::Other)];
        layout.settle(&requests, &FREE);
        layout.drag(1, rect(&layout, &requests[0]).min - rect(&layout, &requests[1]).min);
        layout.settle(&requests, &FREE);
        let by_hand = rect(&layout, &requests[1]);
        assert!(layout.place(1).moved_by_hand && !overlaps(rect(&layout, &requests[0]), by_hand));
        let panel = rect(&layout, &requests[0]).translate(vec2(5.0, 5.0));
        layout.settle(&requests, &Ground { obstacles: &[panel], ..FREE });
        assert!(!overlaps(rect(&layout, &requests[0]), panel) && rect(&layout, &requests[1]) == by_hand);
    }

    #[test]
    fn names_of_the_map_are_left_free_but_nobody_leaves_because_of_them() {
        let mut layout = Layout::default();
        let mut requests = vec![request(&mut layout, [600.0, 400.0], Priority::Other)];
        layout.arrange(&requests, &FREE, FRAME_S);
        let first = rect(&layout, &requests[0]);
        let name = [Rect::from_min_size(first.min + vec2(20.0, 10.0), vec2(40.0, 12.0))];
        let ground = Ground { quiet_areas: &name, ..FREE };
        for _ in 0..200 {
            layout.arrange(&requests, &ground, FRAME_S);
        }
        assert_eq!(rect(&layout, &requests[0]), first);
        // a fresh look finds a place as near
        layout.settle(&requests, &ground);
        let free = rect(&layout, &requests[0]);
        assert!(!overlaps(free, name[0]) && layout.place(0).offset == vec2(SIDE_GAP, RISE));
        // when traffic takes that one, a name is covered rather than an aircraft
        requests.push(request(&mut layout, [free.center().x, free.center().y], Priority::Conflict));
        let everywhere: Vec<Rect> = (0..60).map(|i| Rect::from_min_size(Pos2::new(400.0 + (i % 6) as f32 * 70.0, 250.0 + (i / 6) as f32 * 30.0), vec2(60.0, 14.0))).collect();
        layout.settle(&requests, &Ground { quiet_areas: &everywhere, ..FREE });
        let [one, other] = [rect(&layout, &requests[0]), rect(&layout, &requests[1])];
        assert!(!overlaps(one, other) && !one.contains(requests[1].symbol) && !other.contains(requests[0].symbol));
        assert_eq!(layout.place(0).shape, Shape::Whole);
    }

    #[test]
    fn without_room_the_least_important_shrink_and_come_back_later() {
        let mut layout = Layout::default();
        let mut requests: Vec<Request> = (0..40).map(|i| request(&mut layout, [600.0 + (i % 8) as f32 * 14.0, 400.0 + (i / 8) as f32 * 14.0], if i < 4 { Priority::Assumed } else { Priority::Other })).collect();
        layout.settle(&requests, &FREE);
        let shapes = |layout: &Layout| -> Vec<Shape> { (0..40).map(|place| layout.place(place).shape).collect() };
        assert!(shapes(&layout)[..4].iter().all(|shape| *shape == Shape::Whole) && shapes(&layout).contains(&Shape::Hidden));
        // they part
        for (i, request) in requests.iter_mut().enumerate() {
            request.symbol = Pos2::new(80.0 + (i % 8) as f32 * 145.0, 120.0 + (i / 8) as f32 * 150.0);
        }
        layout.settle(&requests, &FREE);
        assert!(shapes(&layout).iter().all(|shape| *shape == Shape::Whole));
    }

    #[test]
    fn it_glides_then_nothing_moves_any_more() {
        let mut layout = Layout::default();
        let requests = [request(&mut layout, [600.0, 400.0], Priority::Other)];
        layout.settle(&requests, &FREE);
        assert!(!layout.is_moving());
        let panel = [rect(&layout, &requests[0])];
        let ground = Ground { obstacles: &panel, ..FREE };
        layout.arrange(&requests, &ground, FRAME_S);
        let place = layout.place(0);
        assert!(layout.is_moving() && place.drawn_offset != place.offset);
        for _ in 0..12 {
            layout.arrange(&requests, &ground, FRAME_S);
        }
        assert!(!layout.is_moving() && layout.place(0).drawn_offset == layout.place(0).offset);
    }

    #[test]
    fn a_label_grows_from_the_corner_near_its_symbol() {
        let (small, large) = (vec2(80.0, 38.0), vec2(100.0, 70.0));
        assert_eq!(grown(vec2(17.0, -50.0), small, large, false), vec2(17.0, -82.0));
        // under the mouse the first line does not move
        assert_eq!(grown(vec2(17.0, -50.0), small, large, true), vec2(17.0, -50.0));
        assert_eq!(grown(vec2(-97.0, 12.0), small, large, true), vec2(-117.0, 12.0));
        // above its symbol it cannot grow down
        assert_eq!(grown(vec2(-40.0, -50.0), small, large, true), vec2(-40.0, -82.0));
    }
}
