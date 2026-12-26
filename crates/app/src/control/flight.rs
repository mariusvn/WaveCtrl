//! The selected flight or echo: what is known of it, what it was told, and the orders one gives most.

use super::draw::{self, ButtonKind, Segment};
use crate::app::App;
use crate::session::Session;
use crate::widgets::GOOD;
use crate::work::{Menu, MenuKind, speech};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use i18n::tr;
use picture::identity::Basis;
use picture::{Approach, BreakSide, Chart, Contact, ControlState, FlightPlan, Identity, Order, RadarStatus, Source, Subject, Track, Work};
use scope::Theme;
use ui::icons::icon;
use ui::theme;

const LABEL_WIDTH: f32 = 92.0;
/// A slower climb or descent is the error of the measure.
const LEVEL_FLIGHT_FPM: f64 = 300.0;

enum Asked {
    Order(Order),
    /// The same menus as those of the labels, opened at the click.
    Menu(MenuKind, Pos2),
    /// The dialog that says who an echo is.
    Identify,
    /// The plan was given by hand to this track: take it back.
    Unmatch(u32),
    CheckIn,
    /// The flight of the neighbour who holds it.
    WantIt(String),
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let Some(session) = &app.session else { return ui::panels::message(ui, tr!("No recording is open")) };
    let Some(subject) = &app.selected else { return ui::panels::message(ui, tr!("Click an aircraft or its label")) };
    let contact = super::find_contact(&session.contacts, subject);
    let plan = match (contact, subject) {
        (Some(contact), _) => contact.plan.as_deref(),
        (None, Subject::Callsign(callsign)) => session.plans.iter().map(|plan| &**plan).find(|plan| plan.callsign == *callsign),
        (None, Subject::Track(_)) => None,
    };
    let untouched = Work::default();
    let work = contact.map(|contact| &contact.work).or(session.works.get(subject)).unwrap_or(&untouched);
    let team = crate::shared::view(app).map(|shared| Team { shared, next: crate::shared::next_positions(app, contact), own_others: contact.map(|contact| crate::shared::own_others(app, contact)).unwrap_or_default(), next_own: contact.and_then(|contact| crate::shared::next_own(app, contact)), taker: contact.and_then(|contact| crate::shared::taker(app, contact)).filter(|_| shared.mine.len() > 1) });
    let looks = Looks { chart: &app.chart, theme: &app.theme, own_sector: app.own_sector(), team };
    let asked = match (plan, contact) {
        (Some(plan), _) => flight(ui, &looks, session, plan, contact, work),
        (None, Some(contact)) => echo(ui, &looks, session, contact),
        (None, None) => return ui::panels::message(ui, tr!("No radar sees it any more")),
    };
    let subject = subject.clone();
    match asked {
        Some(Asked::Order(order)) => crate::work::give(app, &subject, order),
        Some(Asked::Identify) => crate::work::identify::open(app, &subject),
        Some(Asked::Unmatch(number)) => {
            let echo = Subject::Track(number);
            crate::work::give(app, &echo, Order::UnmatchPlan);
            app.selected = Some(echo);
        }
        Some(Asked::CheckIn) => crate::shared::check_in::open(app, &subject),
        Some(Asked::WantIt(holder)) => crate::shared::want(app, &subject, holder),
        Some(Asked::Menu(kind, at)) => app.work.menu = Some(Menu::new(app, subject, kind, at)),
        None => {}
    }
}

/// What the panel reads besides the flight.
struct Looks<'a> {
    chart: &'a Chart,
    theme: &'a Theme,
    own_sector: &'a str,
    /// None when one is alone.
    team: Option<Team<'a>>,
}

struct Team<'a> {
    shared: &'a crate::session::Shared,
    /// To whom the flight goes, the likely one first.
    next: Vec<String>,
    /// One's own positions that do not have it.
    own_others: Vec<String>,
    /// The one of them where it goes now, before any neighbour.
    next_own: Option<String>,
    /// Which of one's several positions takes it, if it is free.
    taker: Option<&'a str>,
}

fn flight(ui: &mut Ui, looks: &Looks, session: &Session, plan: &FlightPlan, contact: Option<&Contact>, work: &Work) -> Option<Asked> {
    let count = super::aircraft_text(plan.aircraft_count.max(1) as usize);
    let (state, state_color) = state_text(work, looks);
    header(ui, &plan.callsign, &plan.aircraft_type, &count, &state, state_color);
    let unknown = || ("---".to_string(), String::new(), theme::WEAK);
    pair(ui, tr!("Route"), &tr!("{from} to {to}", from = plan.from, to = plan.to), "", theme::WEAK);
    let code_text = |code: Option<u16>| code.map_or_else(|| "---".to_string(), |code| format!("{code:04}"));
    let code = code_text(plan.code);
    let mut unmatched = None;
    if let Some(contact) = contact.filter(|contact| contact.is_matched_by_hand()) {
        // what the radars hear, not what the plan says
        pair(ui, tr!("Squawk"), &code_text(contact.track.code), &tr!("the plan says {code}", code = &code), theme::WEAK);
        if by_hand(ui) {
            unmatched = Some(Asked::Unmatch(contact.track.number));
        }
    } else {
        match contact.map(|contact| (contact.track.coasting_s, contact.track.code_age_s)) {
            // it called for help, and is still the same track
            Some((None, _)) if contact.is_some_and(|contact| contact.track.code != plan.code) => {
                pair(ui, tr!("Squawk"), &code_text(contact.and_then(|contact| contact.track.code)), &tr!("the plan says {code}", code = &code), theme::ERROR);
            }
            // an echo keeps the track alive, and nobody has said the code for a while
            Some((None, age_s)) if age_s > 30.0 => pair(ui, tr!("Squawk"), &code, &tr!("no answer for {seconds} s", seconds = age_s as u32), theme::WARN),
            Some((None, _)) => pair(ui, tr!("Squawk"), &code, tr!("matches"), GOOD),
            Some((Some(coasting_s), _)) => pair(ui, tr!("Squawk"), &code, &tr!("no answer for {seconds} s", seconds = coasting_s as u32), theme::WARN),
            None => pair(ui, tr!("Squawk"), &code, tr!("not on the radar"), theme::WEAK),
        }
    }
    let (level, trend, trend_color) = contact.map_or_else(unknown, |contact| level_now(&contact.track));
    pair(ui, tr!("Level now"), &level, &trend, trend_color);
    if let Some(team) = &looks.team {
        with_others(ui, team, session, work);
    }
    let taken_back = contact.and_then(|contact| declared(ui, session, contact));
    ui.add_space(6.0);
    let menu = clearances(ui, work, contact.is_some());
    let approach = if is_arriving(looks.chart, &plan.exit_point, work) { approach_choice(ui, work.approach.unwrap_or(plan.approach)) } else { None };
    let asked = match &looks.team {
        Some(team) => team_buttons(ui, team, work, contact.is_some()),
        None => buttons(ui, looks, &plan.next_sector, work.state).map(Asked::Order),
    };
    menu.or(unmatched).or(taken_back).or(approach.map(Asked::Order)).or(asked)
}

/// Of a flight whose plan already says a side: what a controller says it is all the same, and what contradicts them.
fn declared(ui: &mut Ui, session: &Session, contact: &Contact) -> Option<Asked> {
    let declaration = contact.work.declaration.as_ref()?;
    let known = picture::identity::known(contact);
    if let Some(friend) = known.contradicted_by {
        let says = if friend == Basis::Mode4 { tr!("its mode 4 says a friend") } else { tr!("its plan says a friend") };
        pair(ui, tr!("Contradicted"), says, "", theme::WARN);
    }
    let who = tr!("{identity}, by {author} at {time}", identity = speech::identity(declaration.identity), author = author_text(&declaration.author), time = session.short_clock(declaration.time_s));
    said_by_hand(ui, tr!("Declared"), &who).then(|| Asked::Order(Order::declare(Identity::Pending)))
}

fn author_text(author: &str) -> &str {
    if author.is_empty() { "---" } else { author }
}

/// A line that says whose word the plan is; returns whether it is taken back.
fn by_hand(ui: &mut Ui) -> bool {
    said_by_hand(ui, tr!("Flight plan"), tr!("matched by hand"))
}

/// The word of a controller, and the button that takes it back.
fn said_by_hand(ui: &mut Ui, label: &str, text: &str) -> bool {
    let (rect, _) = draw::row(ui, 24.0, Sense::hover());
    let middle = rect.center().y;
    draw::put(ui, egui::pos2(rect.left() + 8.0, middle), Align2::LEFT_CENTER, draw::cut(ui, label, draw::body(), theme::WEAK, LABEL_WIDTH));
    let place = rect.with_min_x(rect.left() + 16.0 + LABEL_WIDTH).shrink2(Vec2::new(0.0, 1.0));
    let mut line = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::left_to_right(egui::Align::Center)));
    line.spacing_mut().item_spacing.x = 8.0;
    let (text_rect, _) = line.allocate_exact_size(Vec2::new(place.width() - 88.0, 22.0), Sense::hover());
    draw::put(ui, text_rect.left_center(), Align2::LEFT_CENTER, draw::cut(ui, text, draw::body(), theme::WARN, text_rect.width()));
    line.push_id(label, |ui| draw::button(ui, tr!("Undo"), ButtonKind::Plain, 72.0).clicked()).inner
}

/// Whether it is on its way to a runway of the chart. `exit_point`: that of its plan.
fn is_arriving(chart: &Chart, exit_point: &str, work: &Work) -> bool {
    let next = work.direct.as_deref().unwrap_or(exit_point);
    next.starts_with("ILS") || chart.airfields.iter().any(|airfield| airfield.code == next || airfield.name == next)
}

/// Straight in, or by the military overhead.
fn approach_choice(ui: &mut Ui, now: Approach) -> Option<Order> {
    let choice = |text, approach| (Segment { text, is_on: now == approach, fill_on: theme::SEL_BG, tooltip: "" }, approach);
    let choices = [choice(tr!("Straight in"), Approach::Straight), choice(tr!("Break left"), Approach::Break(BreakSide::Left)), choice(tr!("Break right"), Approach::Break(BreakSide::Right))];
    let (rect, _) = draw::row(ui, 32.0, Sense::hover());
    let approaches = choices.each_ref().map(|(_, approach)| *approach);
    let segments = choices.map(|(segment, _)| segment);
    let (frame, clicked) = draw::segments(ui, egui::pos2(rect.right() - 8.0, rect.center().y - 2.0), ui.id().with("approach"), &segments);
    draw::put(ui, egui::pos2(rect.left() + 8.0, frame.center().y), Align2::LEFT_CENTER, draw::cut(ui, tr!("Arrives"), draw::body(), theme::WEAK, frame.left() - rect.left() - 14.0));
    clicked.map(|choice| approaches[choice]).filter(|&approach| approach != now).map(Order::Approach)
}

pub fn source_text(source: Source) -> &'static str {
    match source {
        Source::Echo => tr!("Echo only"),
        Source::Transponder => tr!("Transponder only"),
        Source::Both => tr!("Echo and transponder"),
    }
}

/// "Kobuleti and EWR Zugdidi".
pub fn seen_by_text(track: &Track, radars: &[RadarStatus]) -> String {
    let names: Vec<&str> = track.seen_by.iter().filter_map(|&radar| radars.get(radar)).map(|radar| radar.name.as_str()).collect();
    list_text(&names)
}

fn echo(ui: &mut Ui, looks: &Looks, session: &Session, contact: &Contact) -> Option<Asked> {
    let Looks { chart, theme, team, .. } = looks;
    let track = &contact.track;
    let known = picture::identity::known(contact);
    let state_color = match known.identity {
        Identity::Pending | Identity::Unknown => theme::WEAK,
        Identity::AssumedFriend | Identity::Friend => GOOD,
        Identity::Neutral => theme::TEXT,
        Identity::Suspect | Identity::Hostile => theme.hostile,
    };
    // who controls it comes first once somebody does
    let (state, state_color) = if contact.work.state == ControlState::NotConcerned { (speech::identity(known.identity).to_string(), state_color) } else { state_text(&contact.work, looks) };
    header(ui, &contact.name(), source_text(track.source), "", &state, state_color);
    match track.coasting_s {
        Some(coasting_s) => pair(ui, tr!("Seen by"), tr!("nobody"), &tr!("for {seconds} s", seconds = coasting_s as u32), theme::WARN),
        None => pair(ui, tr!("Seen by"), &seen_by_text(track, &session.picture().radars), "", theme::WEAK),
    }
    let has_code = |code: u16| session.plans.iter().filter(|plan| plan.code == Some(code)).count();
    match track.code {
        Some(code) if has_code(code) > 1 => pair(ui, tr!("Squawk"), &format!("{code:04}"), tr!("in several flight plans"), theme::WARN),
        Some(code) if has_code(code) == 1 => pair(ui, tr!("Squawk"), &format!("{code:04}"), tr!("also given by another aircraft"), theme::WARN),
        Some(code) => pair(ui, tr!("Squawk"), &format!("{code:04}"), tr!("no flight plan"), theme::WEAK),
        None => pair(ui, tr!("Squawk"), "---", tr!("no answer"), theme::WEAK),
    }
    if track.is_friend {
        pair(ui, tr!("Mode 4"), tr!("valid"), tr!("a friend"), if known.contradicted_by.is_some() { theme::WARN } else { GOOD });
    }
    let declaration = contact.work.declaration.as_ref();
    if let Some(declaration) = declaration {
        pair(ui, tr!("Declared by"), author_text(&declaration.author), &session.clock(declaration.time_s), theme::WEAK);
    }
    let count = contact.work.declared_count.map(|count| super::aircraft_text(count.into()));
    if let Some(what) = contact.work.declared_type.clone().or_else(|| count.clone()) {
        let note = count.filter(|_| contact.work.declared_type.is_some()).unwrap_or_default();
        pair(ui, tr!("Declared as"), &what, &note, theme::WEAK);
    }
    let (level, trend, trend_color) = level_now(track);
    pair(ui, tr!("Level now"), &level, &trend, trend_color);
    if let Some(note) = &contact.work.note {
        pair(ui, tr!("Note"), note, "", theme::WEAK);
    }
    if let Some(team) = team {
        with_others(ui, team, session, &contact.work);
    }
    ui.add_space(6.0);
    let menu = clearances(ui, &contact.work, true);
    let approach = if is_arriving(chart, "", &contact.work) { approach_choice(ui, contact.approach()) } else { None };
    let order = match team {
        Some(team) => team_buttons(ui, team, &contact.work, true).or(approach.map(Asked::Order)),
        None => approach.or(buttons(ui, looks, "", contact.work.state)).map(Asked::Order),
    };
    let (rect, _) = draw::row(ui, 36.0, Sense::hover());
    ui.painter().hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0_f32, theme::BORDER));
    let now = declaration.map_or(Identity::Pending, |declaration| declaration.identity);
    let first = declare(ui, rect, now, &[Identity::Unknown, Identity::Neutral, Identity::Suspect, Identity::Hostile]);
    draw::put(ui, egui::pos2(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, tr!("It is"), draw::body(), theme::WEAK, first.0.left() - rect.left() - 14.0));
    let (rect, _) = draw::row(ui, 30.0, Sense::hover());
    let second = declare(ui, rect, now, &[Identity::Pending, Identity::AssumedFriend, Identity::Friend]);
    let declared = first.1.or(second.1).map(|identity| Asked::Order(Order::declare(identity)));
    let (rect, _) = draw::row(ui, 30.0, Sense::hover());
    let mut line = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(8.0, 3.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let identify = draw::button(&mut line, tr!("Identify…"), ButtonKind::Plain, 160.0).clicked().then_some(Asked::Identify);
    identify.or(menu).or(order).or(declared)
}

/// Some of the identities, at the right end of a row; returns where they are and the one that was chosen.
fn declare(ui: &mut Ui, row: Rect, now: Identity, identities: &[Identity]) -> (Rect, Option<Identity>) {
    let segments: Vec<Segment> = identities.iter().map(|&identity| Segment { text: speech::identity(identity), is_on: identity == now, fill_on: theme::SEL_BG, tooltip: "" }).collect();
    let (frame, clicked) = draw::segments(ui, egui::pos2(row.right() - 8.0, row.center().y), ui.id().with(("declare", identities.len())), &segments);
    (frame, clicked.map(|choice| identities[choice]).filter(|&identity| identity != now))
}

fn state_text(work: &Work, looks: &Looks) -> (String, Color32) {
    let theme = looks.theme;
    if let Some(team) = &looks.team {
        let name = |code: &str| team.shared.room.position_name(code).to_string();
        let handover = &work.handover;
        return match (work.state, &handover.holder) {
            (ControlState::Announced, _) => (tr!("Offered to you").to_string(), theme.announced),
            (ControlState::Assumed, _) if handover.offer.is_some() => (tr!("Offered").to_string(), theme.negotiation),
            (ControlState::Assumed, _) if handover.check_in.as_ref().is_some_and(|check_in| check_in.is_cleared) => (tr!("On the range").to_string(), GOOD),
            // which one of one's positions has it
            (ControlState::Assumed, Some(holder)) if team.shared.mine.len() > 1 => (name(holder), GOOD),
            (ControlState::Assumed, _) => (tr!("Yours").to_string(), GOOD),
            (_, Some(holder)) => (name(holder), if work.state == ControlState::Concerned { theme.concerned } else { theme::WEAK }),
            (_, None) => (tr!("Free").to_string(), theme::WEAK),
        };
    }
    let (text, color) = match work.state {
        ControlState::NotConcerned => (tr!("Not concerned"), theme::WEAK),
        ControlState::Announced => (tr!("Announced"), theme.announced),
        ControlState::Assumed => (tr!("Assumed"), GOOD),
        ControlState::Concerned if work.transferred_to.is_some() => (tr!("Transferred"), theme.concerned),
        ControlState::Concerned => (tr!("In view"), theme.concerned),
    };
    (text.to_string(), color)
}

/// What the others have to do with it: who holds it and how to reach them, its stay on the ranges.
fn with_others(ui: &mut Ui, team: &Team, session: &Session, work: &Work) {
    let (room, handover) = (&team.shared.room, &work.handover);
    if let Some(holder) = handover.holder.as_deref().filter(|_| work.state != ControlState::Assumed) {
        let frequency = room.position(holder).map(|position| position.frequency.as_str()).filter(|frequency| !frequency.is_empty()).unwrap_or("---");
        // one tells the pilot to call there, then sees that they did
        let (note, color) = if handover.is_on_frequency { (tr!("is heard there"), GOOD) } else { ("", theme::WEAK) };
        pair(ui, tr!("Contact"), &format!("{} {frequency}", room.position_name(holder)), note, color);
    }
    if let Some(check_in) = &handover.check_in {
        let until = check_in.until_s.map(|until_s| tr!("until {time}", time = crate::shared::areas::clock_text(until_s))).unwrap_or_default();
        pair(ui, if check_in.is_cleared { tr!("Cleared in") } else { tr!("Expected in") }, &check_in.areas.join(", "), &until, theme::WEAK);
        let since = tr!("since {time}", time = session.short_clock(check_in.time_s));
        pair(ui, tr!("Working on"), if check_in.frequency.is_empty() { "---" } else { &check_in.frequency }, &since, theme::WEAK);
        if !check_in.remarks.is_empty() {
            pair(ui, tr!("Remarks"), &check_in.remarks, "", theme::WEAK);
        }
    }
}

/// What one does most with a flight when there are others: what comes next is first, the rest is behind the three dots.
fn team_buttons(ui: &mut Ui, team: &Team, work: &Work, is_seen: bool) -> Option<Asked> {
    const MENU: f32 = 240.0;
    let room = &team.shared.room;
    let handover = &work.handover;
    let (rect, _) = draw::row(ui, 34.0, Sense::hover());
    ui.painter().hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0_f32, theme::BORDER));
    let mut line = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(6.0, 5.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    line.spacing_mut().item_spacing.x = 4.0;
    let mut asked = None;
    if team.shared.own().is_none() {
        draw::put(ui, egui::pos2(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, tr!("You only watch"), draw::body(), theme::WEAK, rect.width() - 16.0));
        return None;
    }
    let is_mine = work.state == ControlState::Assumed;
    let keeps_ranges = handover.holder.as_deref().and_then(|code| room.position(code)).is_some_and(|position| position.kind == picture::PositionKind::Range);
    let next = team.next.first();
    let width = rect.width();
    let mut give = |line: &mut Ui, text: &str, kind, width: f32, order: Order| {
        if draw::button(line, text, kind, width).clicked() {
            asked = Some(Asked::Order(order));
        }
    };
    match (work.state, &handover.offer) {
        (ControlState::Announced, _) => {
            give(&mut line, tr!("Accept"), ButtonKind::Primary, 130.0, Order::Assume);
            give(&mut line, tr!("Refuse"), ButtonKind::Danger, 110.0, Order::RefuseOffer { by: String::new(), word: String::new() });
        }
        (ControlState::Assumed, Some(offer)) => {
            let text = tr!("Take Back from {position}", position = room.position_name(&offer.to));
            give(&mut line, &text, ButtonKind::Primary, width - 50.0, Order::TakeBackOffer);
        }
        (ControlState::Assumed, None) if handover.check_in.as_ref().is_some_and(|check_in| check_in.is_cleared) => {
            give(&mut line, tr!("Check Out"), ButtonKind::Primary, 130.0, Order::CheckOut);
        }
        (ControlState::Assumed, None) if keeps_ranges && handover.check_in.is_none() && !handover.is_done_there => {
            if is_seen && draw::button(&mut line, tr!("Check In…"), ButtonKind::Primary, 130.0).clicked() {
                asked = Some(Asked::CheckIn);
            }
        }
        (ControlState::Assumed, None) => match next.filter(|_| team.next_own.is_none()) {
            Some(next) => give(&mut line, &tr!("Transfer to {sector}", sector = room.position_name(next)), ButtonKind::Primary, width - 120.0, Order::Offer { to: next.clone() }),
            None => match team.own_others.first() {
                Some(own) => give(&mut line, &tr!("Move to {position}", position = room.position_name(own)), ButtonKind::Primary, width - 120.0, Order::Offer { to: own.clone() }),
                None => give(&mut line, tr!("Release"), ButtonKind::Plain, 110.0, Order::LetGo),
            },
        },
        // a neighbour's: one looks, asks, or does it anyway once it is refused
        (_, _) if handover.holder.is_some() => {
            let holder = handover.holder.clone().unwrap_or_default();
            let text = tr!("Ask {position} for It", position = room.position_name(&holder));
            if is_seen && draw::button(&mut line, &text, ButtonKind::Plain, width - 50.0).clicked() {
                asked = Some(Asked::WantIt(holder));
            }
        }
        (_, _) => match team.taker {
            Some(taker) => give(&mut line, &tr!("Assume for {position}", position = room.position_name(taker)), ButtonKind::Primary, width - 50.0, Order::Hold { by: taker.to_string() }),
            None => give(&mut line, tr!("Assume"), ButtonKind::Primary, 160.0, Order::Assume),
        },
    }
    let more_rect = Rect::from_center_size(egui::pos2(rect.right() - 18.0, rect.center().y), Vec2::splat(24.0));
    let more = ui::icons::button_at(ui, more_rect, ui.id().with("more-of-team"), icon!("more"), tr!("More"), true, false);
    draw::popup(&more).align(egui::RectAlign::BOTTOM_END).show(|ui| {
        if is_mine && handover.offer.is_none() {
            draw::menu_title(ui, MENU, tr!("Transfer to"));
            for code in &team.next {
                let frequency = room.position(code).map(|position| position.frequency.clone()).unwrap_or_default();
                if draw::menu_row(ui, MENU, room.position_name(code), &frequency, false) {
                    asked = Some(Asked::Order(Order::Offer { to: code.clone() }));
                }
            }
            for code in &team.own_others {
                if draw::menu_row(ui, MENU, room.position_name(code), tr!("yours too"), false) {
                    asked = Some(Asked::Order(Order::Offer { to: code.clone() }));
                }
            }
            if team.next.is_empty() && team.own_others.is_empty() {
                draw::menu_row(ui, MENU, tr!("Nobody else is there"), "", false);
            }
            if draw::menu_row(ui, MENU, tr!("Release"), "", false) {
                asked = Some(Asked::Order(Order::LetGo));
            }
        }
        if handover.holder.is_none() && handover.offer.is_none() && team.shared.mine.len() > 1 {
            draw::menu_title(ui, MENU, tr!("Assume for"));
            for code in &team.shared.mine {
                let frequency = room.position(code).map(|position| position.frequency.clone()).unwrap_or_default();
                if draw::menu_row(ui, MENU, room.position_name(code), &frequency, team.taker == Some(code.as_str())) {
                    asked = Some(Asked::Order(Order::Hold { by: code.clone() }));
                }
            }
        }
        if !team.next.is_empty() {
            draw::menu_title(ui, MENU, tr!("Point out to"));
            for code in &team.next {
                if draw::menu_row(ui, MENU, room.position_name(code), "", false) {
                    asked = Some(Asked::Order(Order::PointOut { by: String::new(), to: code.clone() }));
                }
            }
        }
        if !room.areas.is_empty() && is_seen && (is_mine || handover.holder.is_none()) {
            draw::menu_title(ui, MENU, tr!("Areas"));
            let name = if handover.check_in.is_some() { tr!("Change the Check-In…") } else { tr!("Check In…") };
            if draw::menu_row(ui, MENU, name, "F9", false) {
                asked = Some(Asked::CheckIn);
            }
            if handover.check_in.is_some() && draw::menu_row(ui, MENU, tr!("Check Out"), "", false) {
                asked = Some(Asked::Order(Order::CheckOut));
            }
        }
    });
    asked
}

/// "180", and "climbing, 1,200 ft/min".
fn level_now(track: &Track) -> (String, String, Color32) {
    // without a plot it would be a guess
    let Some(level) = track.flight_level().filter(|_| track.coasting_s.is_none()) else { return ("---".into(), tr!("not measured").into(), theme::WEAK) };
    let rate_fpm = track.climb_fpm.filter(|climb_fpm| climb_fpm.abs() >= LEVEL_FLIGHT_FPM).map(|climb_fpm| (climb_fpm / 100.0).round() as i64 * 100);
    let trend = match rate_fpm {
        Some(rate @ 0..) => tr!("climbing, {rate} ft/min", rate = i18n::group_digits(rate)),
        Some(rate) => tr!("descending, {rate} ft/min", rate = i18n::group_digits(-rate)),
        None => String::new(),
    };
    (format!("{level:03}"), trend, theme::WEAK)
}

/// "Senaki, Kobuleti and EWR Zugdidi".
fn list_text(names: &[&str]) -> String {
    match names {
        [] => "---".into(),
        [only] => only.to_string(),
        [first @ .., last] => tr!("{first} and {last}", first = first.join(", "), last = last),
    }
}

fn header(ui: &mut Ui, name: &str, kind: &str, note: &str, state: &str, state_color: Color32) {
    let (rect, _) = draw::row(ui, 34.0, Sense::hover());
    let middle = rect.center().y;
    let state_rect = draw::put(ui, egui::pos2(rect.right() - 8.0, middle), Align2::RIGHT_CENTER, draw::cut(ui, state, draw::body(), state_color, 140.0));
    let mut left = rect.left() + 8.0;
    for (text, font, color) in [(name, theme::semibold(16.0), draw::BRIGHT), (kind, draw::body(), theme::TEXT), (note, draw::body(), theme::WEAK)] {
        let room = state_rect.left() - 10.0 - left;
        if !text.is_empty() && room > 16.0 {
            left = draw::put(ui, egui::pos2(left, middle), Align2::LEFT_CENTER, draw::cut(ui, text, font, color, room)).right() + 10.0;
        }
    }
}

/// A line "Squawk  4201 matches".
fn pair(ui: &mut Ui, label: &str, value: &str, note: &str, note_color: Color32) {
    let (rect, _) = draw::row(ui, 21.0, Sense::hover());
    let middle = rect.center().y;
    draw::put(ui, egui::pos2(rect.left() + 8.0, middle), Align2::LEFT_CENTER, draw::cut(ui, label, draw::body(), theme::WEAK, LABEL_WIDTH));
    let left = rect.left() + 8.0 + LABEL_WIDTH + 8.0;
    let room = rect.right() - 8.0 - left;
    let value = if note.is_empty() { draw::cut(ui, value, draw::body(), theme::TEXT, room) } else { draw::figures(ui, value, draw::body(), theme::TEXT) };
    let value_rect = draw::put(ui, egui::pos2(left, middle), Align2::LEFT_CENTER, value);
    if !note.is_empty() {
        draw::put(ui, egui::pos2(value_rect.right() + 5.0, middle), Align2::LEFT_CENTER, draw::cut(ui, note, draw::body(), note_color, left + room - value_rect.right() - 5.0));
    }
}

/// The four fields: what the flight was cleared to. A click opens the menu that changes it.
/// `can_change`: a radar sees it.
fn clearances(ui: &mut Ui, work: &Work, can_change: bool) -> Option<Asked> {
    const GAP: f32 = 6.0;
    let (rect, _) = draw::row(ui, 54.0, Sense::hover());
    let none = || "---".to_string();
    let fields = [
        (tr!("Level"), work.cleared_level.map_or_else(none, |level| format!("{level:03}")), MenuKind::Level),
        (tr!("Heading"), work.heading.map_or_else(none, |heading| format!("{heading:03}")), MenuKind::Heading),
        (tr!("Speed"), work.speed.map_or_else(none, |speed| speed.to_string()), MenuKind::Speed),
        (tr!("Direct"), work.direct.clone().unwrap_or_else(none), MenuKind::Direct),
    ];
    let width = (rect.width() - 16.0 - 3.0 * GAP) / 4.0;
    let mut asked = None;
    for (i, (label, value, kind)) in fields.into_iter().enumerate() {
        let left = rect.left() + 8.0 + (width + GAP) * i as f32;
        draw::put(ui, egui::pos2(left, rect.top() + 9.0), Align2::LEFT_CENTER, draw::cut(ui, label, draw::small(), theme::WEAK, width));
        let field = Rect::from_min_size(egui::pos2(left, rect.top() + 20.0), Vec2::new(width, 24.0));
        let response = ui.interact(field, ui.id().with(("clearance", i)), if can_change { Sense::click() } else { Sense::hover() });
        let line = if can_change && (response.hovered() || response.has_focus()) { theme::SEL_BORDER } else { draw::FIELD_LINE };
        ui.painter().rect(field, 2.0, draw::FIELD, Stroke::new(1.0_f32, line), StrokeKind::Inside);
        let color = if can_change { draw::VALUE } else { theme::WEAK };
        draw::put(ui, egui::pos2(left + 7.0, field.center().y), Align2::LEFT_CENTER, value_text(ui, &value, color, width - 12.0));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, can_change, format!("{label} {value}")));
        if response.clicked() {
            asked = Some(Asked::Menu(kind, response.interact_pointer_pos().unwrap_or(field.left_center())));
        }
        if can_change && work.state != ControlState::Assumed {
            response.on_hover_text(tr!("An order assumes the flight too"));
        }
    }
    asked
}

fn value_text(ui: &Ui, value: &str, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let font = FontId::proportional(12.0);
    // a name may be long, figures never are
    if value.bytes().all(|byte| byte.is_ascii_digit()) { draw::figures(ui, value, font, color) } else { draw::cut(ui, value, font, color, width) }
}

/// `planned_sector`: the next one of its plan; empty: none.
fn buttons(ui: &mut Ui, looks: &Looks, planned_sector: &str, state: ControlState) -> Option<Order> {
    let chart = looks.chart;
    let mut order = None;
    let (rect, _) = draw::row(ui, 34.0, Sense::hover());
    ui.painter().hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0_f32, theme::BORDER));
    let line = rect.shrink2(Vec2::new(6.0, 5.0));
    let mut line = ui.new_child(egui::UiBuilder::new().max_rect(line).layout(egui::Layout::left_to_right(egui::Align::Center)));
    line.spacing_mut().item_spacing.x = 4.0;
    if state != ControlState::Assumed {
        if draw::button(&mut line, tr!("Assume"), ButtonKind::Primary, 160.0).clicked() {
            order = Some(Order::Assume);
        }
        let (second, second_order) = if state == ControlState::NotConcerned { (tr!("Keep in View"), Order::Concern) } else { (tr!("Release"), Order::Release) };
        if draw::button(&mut line, second, ButtonKind::Plain, 130.0).clicked() {
            order = Some(second_order);
        }
        return order;
    }
    let next = Some(planned_sector).filter(|code| !code.is_empty());
    if let Some(code) = next
        && draw::button(&mut line, &tr!("Transfer to {sector}", sector = super::sector_name(chart, code)), ButtonKind::Primary, rect.width() - 120.0).clicked()
    {
        order = Some(Order::Transfer(code.to_string()));
    }
    if draw::button(&mut line, tr!("Release"), ButtonKind::Plain, 80.0).clicked() {
        order = Some(Order::Release);
    }
    let others = || chart.sectors.iter().filter(|sector| Some(sector.code.as_str()) != next && sector.code != looks.own_sector);
    if others().next().is_none() {
        return order;
    }
    let more_rect = Rect::from_center_size(egui::pos2(rect.right() - 18.0, rect.center().y), Vec2::splat(24.0));
    let more = ui::icons::button_at(ui, more_rect, ui.id().with("more-transfers"), icon!("more"), tr!("Transfer to another sector"), true, false);
    let menu = draw::popup(&more).align(egui::RectAlign::BOTTOM_END).show(|ui| {
        draw::menu_title(ui, 220.0, tr!("Transfer to another sector"));
        let mut chosen = None;
        for sector in others() {
            if draw::menu_row(ui, 220.0, &sector.name, &sector.frequency, false) {
                chosen = Some(Order::Transfer(sector.code.clone()));
            }
        }
        chosen
    });
    order.or(menu.and_then(|menu| menu.inner))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radars_are_listed_as_one_says_them() {
        assert_eq!((list_text(&["Kobuleti"]), list_text(&["Senaki", "Kobuleti", "EWR Zugdidi"])), ("Kobuleti".to_string(), "Senaki, Kobuleti and EWR Zugdidi".to_string()));
    }

    #[test]
    fn who_goes_to_an_airfield_arrives() {
        let runway = picture::chart::Runway { name: "07".into(), true_heading_deg: 69.0, length_ft: 7870.0, glide_path_deg: 3.0, decision_altitude_ft: 245.0 };
        let airfield = picture::chart::Airfield { name: "Kobuleti".into(), code: "KBL".into(), position: [0.0, 0.0], elevation_ft: 45.0, runway, other_runways: Vec::new(), pattern: Default::default() };
        let chart = Chart { airfields: vec![airfield], ..Chart::default() };
        let arrives = |exit_point: &str, direct: Option<&str>| is_arriving(&chart, exit_point, &Work { direct: direct.map(String::from), ..Work::default() });
        assert_eq!([arrives("ILS07", None), arrives("KBL", None), arrives("KTS", None), arrives("KTS", Some("KBL")), arrives("KBL", Some("OSTIR"))], [true, true, false, true, false]);
    }

    #[test]
    fn a_level_without_a_measure_is_not_invented() {
        let track = Track { altitude_ft: Some(4320.0), climb_fpm: Some(-1180.0), ..Track::default() };
        assert_eq!(level_now(&track).0, "043");
        assert_eq!(level_now(&track).1, "descending, 1,200 ft/min");
        assert_eq!(level_now(&Track::default()).0, "---");
        assert_eq!(level_now(&Track { coasting_s: Some(9.0), ..track }).0, "---");
    }
}
