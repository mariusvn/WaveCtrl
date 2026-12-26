//! The controller's hands: tools of the scope, menus of the labels, command line.

pub mod command_line;
pub mod identify;
pub mod measure;
mod menu;
mod names;
pub mod search;
pub mod speech;
pub mod vectoring;

use crate::action::Action;
use crate::app::App;
use crate::mode::Mode;
use crate::scope_area::{Click, Wheel};
use egui::{Key, Modifiers, Ui};
use i18n::tr;
use picture::geometry::{self, METRES_PER_NM};
use picture::{ControlState, Flat, Order, Subject};
use scope::Canvas;
use scope::label::{ClickAction, FieldKind};
pub use command_line::command_line;
pub use menu::{Menu, MenuKind};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tool {
    #[default]
    Select,
    /// Range and bearing between two places or flights.
    Measure,
    /// How close two flights will pass.
    Separation,
    /// The separation minimum around a flight.
    Circle,
    /// A line or a zone that everybody of a shared session sees.
    Draw,
    /// That of a plugin: which one, and which of its tools.
    OfPlugin(usize, usize),
}

#[derive(Default)]
pub struct WorkState {
    pub tool: Tool,
    /// The label that follows the mouse.
    pub dragged_label: Option<Subject>,
    pub menu: Option<Menu>,
    pub command: command_line::CommandLine,
    /// The last one may still be drawn by the mouse.
    pub measures: Vec<[measure::End; 2]>,
    is_measuring: bool,
    /// The one under the mouse in their list, drawn thicker.
    pub pointed_measure: Option<usize>,
    /// The flight that the mouse turns.
    pub vectoring: Option<vectoring::Vectoring>,
    pub search: search::Search,
    pub identify: Option<identify::Identify>,
    /// A place that was just searched for, and since when.
    found: Option<Found>,
    pub wheel: Wheel,
    /// The first flight of the separation tool, then both.
    pub separation: Vec<Subject>,
    pub circles: Vec<Subject>,
    names: names::Names,
}

/// Shown by a ring that closes on it.
struct Found {
    position: Flat,
    since: std::time::Instant,
}

const FOUND_SHOWN_S: f32 = 1.6;

impl WorkState {
    pub fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.menu = None;
        if tool != Tool::Separation {
            self.separation.clear();
        }
    }

    /// Another recording: the tool stays, without what it held.
    pub fn forget(&mut self) {
        self.clear_measures();
        self.let_go();
        (self.menu, self.identify, self.found) = (None, None, None);
        self.wheel = Wheel::default();
        self.names = names::Names::default();
    }

    /// The mouse holds nothing any more, whatever it was doing: no order is given.
    pub fn let_go(&mut self) {
        (self.dragged_label, self.vectoring, self.is_measuring) = (None, None, false);
    }

    pub fn focus_command_line(&mut self) {
        self.command.asks_focus = true;
    }

    pub fn clear_measures(&mut self) {
        self.measures.clear();
        self.separation.clear();
        self.circles.clear();
    }

    pub fn has_measures(&self) -> bool {
        !(self.measures.is_empty() && self.separation.is_empty() && self.circles.is_empty())
    }
}

/// Whatever is attached to an aircraft follows it under its new name. Call it at each frame, after the session was updated.
pub fn follow_names(app: &mut App) {
    let App { session: Some(session), work, selected, hovered, approach, .. } = app else { return };
    let WorkState { names, measures, separation, circles, menu, vectoring, dragged_label, .. } = work;
    let of_measures = measures.iter_mut().flatten().filter_map(|end| if let measure::End::Flight(subject) = end { Some(subject) } else { None });
    let of_mouse = menu.iter_mut().map(|menu| &mut menu.subject).chain(vectoring.iter_mut().map(|vectoring| &mut vectoring.subject)).chain(dragged_label);
    let held = selected.iter_mut().chain(hovered).chain(of_measures).chain(separation).chain(circles).chain(of_mouse).chain(approach.subjects_mut());
    names.follow((session.moment.number, session.change_number), &session.contacts, held);
}

/// Where the scope draws a track.
pub fn shown_position(app: &App, track: &picture::Track) -> Flat {
    scope::traffic::shown_position(track, app.preferences.moves_at_turns)
}

/// "1 min 24 s".
pub fn duration_text(seconds: f64) -> String {
    let seconds = seconds.max(0.0).round() as u64;
    if seconds < 60 {
        tr!("{seconds} s", seconds = seconds)
    } else if seconds % 60 == 0 {
        tr!("{minutes} min", minutes = seconds / 60)
    } else {
        tr!("{minutes} min {seconds} s", minutes = seconds / 60, seconds = seconds % 60)
    }
}

/// Measures and circles, above the traffic.
pub fn draw_tools(app: &App, canvas: &mut Canvas) {
    let Some(session) = &app.session else { return };
    let (theme, view) = (&app.theme, &app.view);
    let size = theme.label_size - 0.5;
    measure::draw(app, canvas);
    vectoring::draw(app, canvas);
    if let Some(found) = &app.work.found {
        let left = 1.0 - (found.since.elapsed().as_secs_f32() / FOUND_SHOWN_S).min(1.0);
        canvas.ring(view.to_screen(found.position), 12.0 + 40.0 * left * left, 1.8, theme.speaking.gamma_multiply(left.sqrt()));
    }
    for subject in &app.work.circles {
        if let Some(contact) = session.contact(subject) {
            let radius = session.minima.distance_nm as f32 * view.points_per_nm();
            canvas.large_ring(view.to_screen(shown_position(app, &contact.track)), radius, 1.2, theme.caution, view.rect);
        }
    }
    if let [one, other] = &app.work.separation[..]
        && let (Some(one), Some(other)) = (session.contact(one), session.contact(other))
    {
        let (in_s, distance_nm, places) = closest_point(&one.track, &other.track);
        let [one_there, other_there] = places.map(|place| view.to_screen(place));
        canvas.dashed_line(view.to_screen(shown_position(app, &one.track)), one_there, 1.0, theme.caution, 5.0, 4.0);
        canvas.dashed_line(view.to_screen(shown_position(app, &other.track)), other_there, 1.0, theme.caution, 5.0, 4.0);
        canvas.line(one_there, other_there, 1.6, theme.caution);
        canvas.ring(one_there, 4.0, 1.2, theme.caution);
        canvas.ring(other_there, 4.0, 1.2, theme.caution);
        let distance = i18n::format_decimal(distance_nm, 1);
        let text = match in_s {
            Some(in_s) if in_s > 0.0 => tr!("{distance} NM in {time}", distance = distance, time = duration_text(in_s)),
            Some(_) => tr!("{distance} NM, moving apart", distance = distance),
            None => tr!("{distance} NM", distance = distance),
        };
        canvas.text(one_there.lerp(other_there, 0.5) + egui::vec2(9.0, -7.0), &text, size, true, theme.caution);
    }
}

/// In how many seconds two tracks are closest and how near, in NM; and where both are then. None: they stay as far from each other, or no
/// radar has given the speed of one yet; then it is said of now.
fn closest_point(one: &picture::Track, other: &picture::Track) -> (Option<f64>, f64, [Flat; 2]) {
    /// Less is the error of the measure: two flights in line at the same speed.
    const LEAST_CLOSING_MPS: f64 = 5.0;
    let relative = [other.position[0] - one.position[0], other.position[1] - one.position[1]];
    let closing = [other.velocity_mps[0] - one.velocity_mps[0], other.velocity_mps[1] - one.velocity_mps[1]];
    let closing_squared = closing[0] * closing[0] + closing[1] * closing[1];
    let is_told = one.has_velocity && other.has_velocity && closing_squared >= LEAST_CLOSING_MPS * LEAST_CLOSING_MPS;
    let closest_in_s = is_told.then(|| (-(relative[0] * closing[0] + relative[1] * closing[1]) / closing_squared).max(0.0));
    let in_s = closest_in_s.unwrap_or(0.0);
    let after = |track: &picture::Track| [track.position[0] + track.velocity_mps[0] * in_s, track.position[1] + track.velocity_mps[1] * in_s];
    let places = [after(one), after(other)];
    (closest_in_s, geometry::distance_m(places[0], places[1]) / METRES_PER_NM, places)
}

/// What the mouse asked on the scope, and the menu that is open. Call it after the scope is drawn.
pub fn follow(app: &mut App, ui: &mut Ui, response: &egui::Response, click: Option<Click>) {
    measure::forget_lost(app);
    if let Some(found) = &app.work.found {
        if found.since.elapsed().as_secs_f32() < FOUND_SHOWN_S { ui.ctx().request_repaint() } else { app.work.found = None }
    }
    match app.work.tool {
        Tool::Select => {}
        Tool::Measure => measure::follow(app, ui, response),
        Tool::Separation | Tool::Circle | Tool::Draw => {}
        Tool::OfPlugin(..) => {
            if let Some(at) = response.hover_pos() {
                crate::plugins::on_scope::point(app, at, None);
            }
        }
    }
    if let Some(click) = click {
        app.work.menu = None;
        if app.work.tool == Tool::Draw {
            if let Some(at) = response.interact_pointer_pos().filter(|_| !response.secondary_clicked()) {
                crate::shared::on_map::draw_corner(app, at);
            }
            return;
        }
        if matches!(app.work.tool, Tool::OfPlugin(..)) {
            if let Some(at) = response.interact_pointer_pos() {
                crate::plugins::on_scope::point(app, at, Some(response.secondary_clicked()));
            }
            return;
        }
        let on_measure = matches!(click, Click::Map { is_secondary: true }).then(|| response.interact_pointer_pos().and_then(|at| measure::under(app, at))).flatten();
        match on_measure {
            Some(index) => {
                app.work.measures.remove(index);
                ui.ctx().request_repaint();
            }
            None => {
                match (&click, response.interact_pointer_pos()) {
                    (Click::Map { is_secondary: true }, Some(at)) => crate::shared::on_map::open_menu(app, at),
                    (Click::Map { is_secondary: false }, Some(at)) if app.work.tool == Tool::Select && crate::shared::on_map::open_area_at(app, at) => return,
                    _ => {}
                }
                take_click(app, click);
            }
        }
    }
    if ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::F)) {
        app.work.search.open();
    }
    // before the rest: they take the Escape that closes them
    crate::shared::on_map::follow(app, ui.ctx());
    identify::show(app, ui.ctx());
    if ui.input(|input| input.key_pressed(Key::Escape)) && !app.is_escape_taken {
        if app.work.menu.take().is_none() {
            if app.work.has_measures() {
                app.work.clear_measures();
            } else if app.work.tool != Tool::Select {
                app.work.set_tool(Tool::Select);
            } else {
                app.selected = None;
            }
        }
    }
    menu::show(app, ui.ctx());
}

fn take_click(app: &mut App, click: Click) {
    let (subject, at, is_secondary, field_action) = match click {
        Click::Map { is_secondary } => {
            if !is_secondary && app.work.tool == Tool::Select {
                app.selected = None;
            }
            return;
        }
        Click::Symbol { subject, at, is_secondary } => (subject, at, is_secondary, None),
        Click::Label { subject, action, at } => (subject, at, false, Some(action)),
    };
    match app.work.tool {
        Tool::Circle => {
            let circles = &mut app.work.circles;
            match circles.iter().position(|circle| *circle == subject) {
                Some(there) => drop(circles.remove(there)),
                None => circles.push(subject),
            }
            return;
        }
        Tool::Separation => {
            let pair = &mut app.work.separation;
            if pair.len() == 2 {
                pair.clear();
            }
            if !pair.contains(&subject) {
                pair.push(subject);
            }
            return;
        }
        Tool::Select | Tool::Measure | Tool::Draw | Tool::OfPlugin(..) => {}
    }
    app.selected = Some(subject.clone());
    let has_plan = matches!(subject, Subject::Callsign(_));
    let is_assumed = app.session.as_ref().and_then(|session| session.contact(&subject)).is_some_and(|contact| contact.work.state == ControlState::Assumed);
    let mut open = |kind| app.work.menu = Some(Menu::new(app, subject.clone(), kind, at));
    match field_action {
        // of an echo one first says what it is
        None if is_secondary => open(if has_plan { MenuKind::Level } else { MenuKind::Identity }),
        None | Some(ClickAction::Nothing | ClickAction::OpenFlight) => {}
        Some(ClickAction::LevelMenu) if !has_plan && !is_assumed => open(MenuKind::Identity),
        Some(ClickAction::LevelMenu | ClickAction::UpOrDown10) => open(MenuKind::Level),
        Some(ClickAction::HeadingMenu) => open(MenuKind::Heading),
        Some(ClickAction::SpeedMenu) => open(MenuKind::Speed),
        Some(ClickAction::DirectMenu) => open(MenuKind::Direct),
        Some(ClickAction::Assume) => app.pending.push(Action::Assume),
        Some(ClickAction::Transfer) => app.pending.push(Action::Transfer),
        Some(ClickAction::ConfirmLevel) => {
            // what the aircraft holds now becomes its clearance
            let measured = |track: &picture::Track| track.flight_level().filter(|_| track.coasting_s.is_none());
            let level = app.session.as_ref().and_then(|session| measured(&session.contact(&subject)?.track));
            if let Some(level) = level.and_then(|level| u16::try_from(level).ok()) {
                give(app, &subject, Order::Level(level / 10 * 10));
            }
        }
        // without a plan it goes to nobody: only its level can be given
        Some(ClickAction::AskNextSector) => open(if has_plan { MenuKind::ExitLevel } else { MenuKind::Level }),
    }
}

/// Whether `turn_value` would do anything.
pub fn can_turn(app: &App, subject: &Subject, field: FieldKind) -> bool {
    turned(app, subject, field, 0).is_some()
}

/// Tens up or down of a cleared level, a heading or a speed, of a flight one has assumed.
pub fn turn_value(app: &mut App, subject: &Subject, field: FieldKind, steps: i32) {
    if let Some(order) = turned(app, subject, field, steps) {
        give(app, subject, order);
    }
}

/// None when there is nothing to start from: neither an order nor a measure.
fn turned(app: &App, subject: &Subject, field: FieldKind, steps: i32) -> Option<Order> {
    let contact = app.session.as_ref()?.contact(subject).filter(|contact| contact.work.state == ControlState::Assumed)?;
    let track = &contact.track;
    let tens = |value: f64| (value / 10.0).round() as i32 * 10;
    Some(match field {
        FieldKind::AssignedHeading | FieldKind::MagneticHeading => {
            let heading = contact.work.heading.map(i32::from).or_else(|| track.has_velocity.then(|| tens(track.course_deg() - app.chart.variation_deg)))?;
            Order::Heading(Some((heading + steps * 10 - 1).rem_euclid(360) as u16 + 1))
        }
        FieldKind::AssignedSpeed | FieldKind::GroundSpeed => {
            let speed = contact.work.speed.map(i32::from).or_else(|| track.has_velocity.then(|| tens(track.speed_kt())))?;
            Order::Speed(Some((speed + steps * 10).clamp(60, 1500) as u16))
        }
        _ => {
            let measured_ft = track.altitude_ft.filter(|_| track.coasting_s.is_none());
            let level = contact.work.cleared_level.map(i32::from).or(measured_ft.map(|altitude_ft| tens(altitude_ft / 100.0)))?;
            Order::Level((level + steps * 10).clamp(10, 600) as u16)
        }
    })
}

/// Puts a place in the middle of the scope and shows where it is.
pub fn centre_on(app: &mut App, position: Flat) {
    let (view, is_view_placed) = app.view_on_show_mut();
    view.centre = position;
    // it would be put back on the position at the first frame
    *is_view_placed = true;
    // nothing draws the ring in Coverage
    if app.mode == Mode::Coverage {
        return;
    }
    app.work.found = Some(Found { position, since: std::time::Instant::now() });
}

/// Gives an order and says it in the status bar.
pub fn give(app: &mut App, subject: &Subject, order: Order) {
    give_together(app, subject, vec![order]);
}

/// Said to the pilot: only who has the flight on the frequency can.
fn is_for_the_pilot(order: &Order) -> bool {
    matches!(order, Order::Level(_) | Order::Heading(_) | Order::Speed(_) | Order::Direct(_) | Order::Approach(_))
}

/// An order to a flight that nobody assumed takes it at the same time, unless the same line says who has it.
fn with_assume(orders: Vec<Order>, state: ControlState) -> Vec<Order> {
    let says_who_has_it = orders.iter().any(|order| matches!(order, Order::Announce | Order::Assume | Order::Transfer(_) | Order::Concern | Order::Release));
    if state == ControlState::Assumed || says_who_has_it || !orders.iter().any(is_for_the_pilot) {
        return orders;
    }
    std::iter::once(Order::Assume).chain(orders).collect()
}

/// Name of a flight or an echo, on the radar or not.
pub fn name_of(session: &crate::session::Session, subject: &Subject) -> String {
    session.contact(subject).map(picture::Contact::name).unwrap_or_else(|| match subject {
        Subject::Callsign(callsign) => callsign.clone(),
        Subject::Track(number) => format!("P{number}"),
    })
}

/// "Assume ENFLD11, clear it to…": each order in words, one after the other.
pub fn words_of<'a>(name: &str, orders: impl Iterator<Item = &'a Order>) -> String {
    orders.map(|order| speech::describe(name, order)).collect::<Vec<_>>().join(", ")
}

/// The orders of one gesture: they are said and taken back together.
pub fn give_together(app: &mut App, subject: &Subject, orders: Vec<Order>) {
    give_as(app, subject, orders, None);
}

/// `plugin`: the one that gives them in the name of the user, by its index.
pub fn give_as(app: &mut App, subject: &Subject, mut orders: Vec<Order>, plugin: Option<usize>) {
    // a recording of elsewhere has no position, only a dash in its place
    let author: String = app.own_sector().chars().filter(|letter| letter.is_alphanumeric()).collect();
    for order in &mut orders {
        if let Order::Declare { by, .. } = order {
            by.clone_from(&author);
        }
    }
    if crate::shared::view(app).is_some() {
        return give_shared(app, subject, orders, plugin);
    }
    let Some(session) = &mut app.session else { return };
    let state = session.contact(subject).map_or(ControlState::NotConcerned, |contact| contact.work.state);
    let orders = with_assume(orders, state);
    let words = words_of(&name_of(session, subject), orders.iter());
    let words = match plugin {
        Some(plugin) => tr!("{plugin}: {orders}", plugin = app.plugins.name(plugin), orders = words),
        None => words,
    };
    // the neighbour is not a person yet
    let is_to_be_asked = orders.iter().any(|order| matches!(order, Order::ExitLevel(_)));
    app.status = Some((if is_to_be_asked { tr!("{orders}: nobody is there to be asked, it is agreed at once", orders = words) } else { words }, false));
    session.give_together(subject, orders.clone());
    crate::plugins::tell_orders(app, subject, orders, plugin);
}

/// With other controllers the host decides: it takes a free flight for who gives it an order, and refuses that of a neighbour.
fn give_shared(app: &mut App, subject: &Subject, mut orders: Vec<Order>, plugin: Option<usize>) {
    let next = app.session.as_ref().and_then(|session| session.contact(subject)).and_then(|contact| crate::shared::next_positions(app, Some(contact)).into_iter().next());
    for order in &mut orders {
        // the level at which one hands a flight over is asked to whoever takes it
        if let (Order::ExitLevel(level), Some(to)) = (&order, &next) {
            *order = Order::RequestOf { by: String::new(), to: to.clone(), order: Box::new(Order::ExitLevel(*level)) };
        }
    }
    let Some(session) = &app.session else { return };
    let words = words_of(&name_of(session, subject), orders.iter());
    app.status = Some((match plugin {
        Some(plugin) => tr!("{plugin}: {orders}", plugin = app.plugins.name(plugin), orders = words),
        None => words,
    }, false));
    crate::shared::give(app, subject, orders.clone());
    crate::plugins::tell_orders(app, subject, orders, plugin);
}

/// "Clear ENFLD11 to flight level 160": what Undo takes back, or Redo gives again.
pub fn step_text(app: &App, is_redo: bool) -> Option<String> {
    let session = app.session.as_ref()?;
    let step = if is_redo { session.next_step() } else { session.last_step() }?;
    Some(words_of(&name_of(session, &step.first()?.subject), step.iter().map(|command| &command.order)))
}

pub fn undo_or_redo(app: &mut App, is_redo: bool) {
    let Some(words) = step_text(app, is_redo) else { return };
    let Some(session) = &mut app.session else { return };
    if is_redo {
        session.redo();
        app.status = Some((words, false));
    } else {
        session.undo();
        app.status = Some((tr!("Taken back: {order}", order = words), false));
    }
}

/// Every sector a flight may be given to, the planned one first.
pub fn sectors_to_transfer_to<'a>(app: &'a App, contact: &picture::Contact) -> Vec<&'a picture::chart::Sector> {
    if crate::shared::view(app).is_some() {
        // those who are there, the likely one first
        let own = crate::shared::own_others(app, contact);
        let next = crate::shared::next_positions(app, Some(contact));
        let (first, own) = own.split_at(usize::from(crate::shared::next_own(app, contact).is_some()));
        return first.iter().chain(&next).chain(own).filter_map(|code| app.chart.sectors.iter().find(|sector| sector.code == *code)).collect();
    }
    let planned = contact.plan.as_ref().map(|plan| plan.next_sector.as_str()).unwrap_or_default();
    let mut sectors: Vec<_> = app.chart.sectors.iter().filter(|sector| sector.code != app.own_sector()).collect();
    sectors.sort_by_key(|sector| sector.code != planned);
    sectors
}

/// Asks to whom the selected flight goes, beside it on the scope.
pub fn ask_sector(app: &mut App) {
    ask_beside(app, MenuKind::Transfer);
}

/// Opens this menu beside the selected flight.
pub fn ask_beside(app: &mut App, kind: MenuKind) {
    let Some(subject) = app.selected.clone() else { return };
    let Some(position) = app.session.as_ref().and_then(|session| session.contact(&subject)).map(|contact| shown_position(app, &contact.track)) else { return };
    if !matches!(app.mode, Mode::Control | Mode::Debrief) {
        app.mode = Mode::Control;
    }
    let at = app.view.rect.shrink(40.0).clamp(app.view.to_screen(position));
    app.work.menu = Some(Menu::new(app, subject, kind, at));
}

#[cfg(test)]
mod tests {
    use super::*;
    use picture::Track;

    #[test]
    fn the_closest_point_of_two_tracks() {
        let track = |position: Flat, velocity_mps: Flat| Track { position, velocity_mps, has_velocity: true, ..Track::default() };
        let (in_s, distance_nm, _) = closest_point(&track([0.0, 0.0], [100.0, 0.0]), &track([20_000.0, 1852.0], [-100.0, 0.0]));
        assert!((in_s.unwrap() - 100.0).abs() < 1e-6 && (distance_nm - 1.0).abs() < 1e-6);
        // already moving apart: now
        assert_eq!(closest_point(&track([0.0, 0.0], [-100.0, 0.0]), &track([1000.0, 0.0], [100.0, 0.0])).0, Some(0.0));
        // in line at the same speed, or seen once only: nobody knows that they move apart
        assert_eq!(closest_point(&track([0.0, 0.0], [100.0, 0.0]), &track([9000.0, 0.0], [101.0, 0.0])).0, None);
        let seen_once = Track { has_velocity: false, ..track([1000.0, 0.0], [0.0, 0.0]) };
        assert_eq!(closest_point(&track([0.0, 0.0], [-100.0, 0.0]), &seen_once).0, None);
    }

    #[test]
    fn an_order_to_the_pilot_assumes_the_flight() {
        let level = Order::Level(160);
        assert_eq!(with_assume(vec![level.clone()], ControlState::Announced), [Order::Assume, level.clone()]);
        assert_eq!(with_assume(vec![level.clone()], ControlState::Assumed), [level.clone()]);
        // the line says it already; a word between controllers is not for the pilot
        assert_eq!(with_assume(vec![level.clone(), Order::Transfer("TW".into())], ControlState::Announced).len(), 2);
        assert_eq!(with_assume(vec![Order::ExitLevel(110)], ControlState::Concerned).len(), 1);
    }

    #[test]
    fn durations_are_said_in_minutes() {
        assert_eq!((duration_text(42.4), duration_text(84.0)), ("42 s".to_string(), "1 min 24 s".to_string()));
        assert_eq!(duration_text(600.0), "10 min");
    }
}
