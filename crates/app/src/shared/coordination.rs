//! What waits for an answer between controllers: first what one is asked, then what one asked for.

use super::{Shared, ask, give};
use crate::app::App;
use crate::control::draw::{self, ButtonKind};
use crate::session::Session;
use crate::work::{duration_text, speech};
use egui::{Align2, Rect, Sense, Ui, Vec2, pos2};
use i18n::tr;
use picture::handover::PointAnswer;
use picture::{Area, Contact, ControlState, Order, Subject};
use together::{Ask, To};
use ui::theme;

/// What a button does.
#[derive(Clone)]
enum Answer {
    Orders(Subject, Vec<Order>),
    Area(Box<Area>),
    /// Opens the list of the neighbours, to give the flight to one.
    PassOn(Subject),
    /// The flight that this position points out: one would rather have it.
    Want(Subject, String),
    /// It was read: it goes away here alone.
    Read(Subject, u64),
}

struct Button {
    text: &'static str,
    kind: ButtonKind,
    answer: Answer,
}

struct Item {
    /// Selected by a click.
    subject: Option<Subject>,
    name: String,
    what: String,
    since_s: f64,
    /// Under it: a level, an area; and whether it is a warning.
    detail: Option<(String, bool)>,
    is_for_me: bool,
    buttons: Vec<Button>,
}

fn name_of<'a>(shared: &'a Shared, code: &'a str) -> &'a str {
    shared.room.position_name(code)
}

fn of_flight(app: &App, session: &Session, shared: &Shared, contact: &Contact, items: &mut Vec<Item>) {
    let (subject, handover) = (contact.subject(), &contact.work.handover);
    let button = |text, kind, orders| Button { text, kind, answer: Answer::Orders(subject.clone(), orders) };
    let item = |what: String, since_s, detail, is_for_me, buttons| Item { subject: Some(subject.clone()), name: contact.name(), what, since_s, detail, is_for_me, buttons };
    let is_mine = contact.work.state == ControlState::Assumed;
    if let Some(offer) = &handover.offer {
        if shared.is_mine(&offer.to) {
            let from = handover.holder.as_deref().map_or_else(|| tr!("offered to you").to_string(), |holder| match shared.mine.len() {
                // to which of one's positions: its pilot will call there
                2.. => tr!("from {position} to {own}", position = holder, own = name_of(shared, &offer.to)),
                _ => tr!("from {position}", position = name_of(shared, holder)),
            });
            let level = contact.track.flight_level().filter(|_| contact.track.coasting_s.is_none()).map(|level| tr!("FL{level}", level = format!("{level:03}")));
            let plan = contact.plan.as_ref().map(|plan| plan.aircraft_type.clone());
            let detail = [level, plan, contact.work.note.clone()].into_iter().flatten().filter(|text| !text.is_empty()).collect::<Vec<_>>().join("   ");
            let refuse = Order::RefuseOffer { by: String::new(), word: String::new() };
            let buttons = vec![
                button(tr!("Accept"), ButtonKind::Primary, vec![Order::Assume]),
                button(tr!("Refuse"), ButtonKind::Danger, vec![refuse]),
                Button { text: tr!("Pass On…"), kind: ButtonKind::Plain, answer: Answer::PassOn(subject.clone()) },
            ];
            items.push(item(from, offer.since_s, Some((detail, false)).filter(|(text, _)| !text.is_empty()), true, buttons));
        } else if is_mine {
            let what = tr!("offered to {position}", position = name_of(shared, &offer.to));
            items.push(item(what, offer.since_s, None, false, vec![button(tr!("Take Back"), ButtonKind::Plain, vec![Order::TakeBackOffer])]));
        }
    }
    let is_read = |since_s: f64| app.shared.read.contains(&(subject.clone(), since_s as u64));
    let read = |since_s: f64| Button { text: tr!("Read"), kind: ButtonKind::Plain, answer: Answer::Read(subject.clone(), since_s as u64) };
    if let Some(refusal) = handover.refusal.as_ref().filter(|refusal| is_mine && !is_read(refusal.time_s)) {
        let detail = Some((refusal.word.clone(), true)).filter(|(word, _)| !word.is_empty());
        items.push(item(tr!("{position} refuses it", position = name_of(shared, &refusal.by)), refusal.time_s, detail, true, vec![read(refusal.time_s)]));
    }
    if let Some(point_out) = &handover.point_out {
        if shared.is_mine(&point_out.to) && point_out.answer.is_none() {
            let holder = handover.holder.as_deref() == Some(point_out.by.as_str());
            let mut buttons = vec![
                button(tr!("Seen"), ButtonKind::Primary, vec![Order::AnswerPointOut(PointAnswer::Seen)]),
                button(tr!("Unable"), ButtonKind::Danger, vec![Order::AnswerPointOut(PointAnswer::Unable)]),
            ];
            if holder {
                buttons.push(Button { text: tr!("I Want It"), kind: ButtonKind::Plain, answer: Answer::Want(subject.clone(), point_out.by.clone()) });
            }
            // which of one's positions should look
            let detail = (shared.mine.len() > 1).then(|| (tr!("to {position}", position = name_of(shared, &point_out.to)), false));
            items.push(item(tr!("{position} points it out", position = name_of(shared, &point_out.by)), point_out.since_s, detail, true, buttons));
        } else if shared.is_mine(&point_out.by) && !is_read(point_out.since_s) {
            let to = name_of(shared, &point_out.to);
            let (what, buttons) = match point_out.answer {
                None => (tr!("pointed out to {position}", position = to), vec![button(tr!("Take Back"), ButtonKind::Plain, vec![Order::ForgetPointOut])]),
                Some(PointAnswer::Seen) => (tr!("{position} has seen it", position = to), vec![read(point_out.since_s)]),
                Some(PointAnswer::Unable) => (tr!("{position} is unable", position = to), vec![read(point_out.since_s)]),
            };
            items.push(item(what, point_out.since_s, None, false, buttons));
        }
    }
    if let Some(request) = &handover.request {
        let what_text = speech::value(&request.order);
        if shared.is_mine(&request.to) {
            let mut buttons = vec![button(tr!("Accept"), ButtonKind::Primary, vec![Order::AcceptRequest]), button(tr!("Refuse"), ButtonKind::Danger, vec![Order::RefuseRequest])];
            if let Order::Level(level) | Order::ExitLevel(level) = *request.order {
                // twenty more, as one says it most often; any other by the label
                let other = |level| if matches!(*request.order, Order::Level(_)) { Order::Level(level) } else { Order::ExitLevel(level) };
                buttons.push(button(tr!("+20"), ButtonKind::Plain, vec![Order::RequestOf { by: String::new(), to: request.by.clone(), order: Box::new(other(level + 20)) }]));
                buttons.push(button(tr!("−20"), ButtonKind::Plain, vec![Order::RequestOf { by: String::new(), to: request.by.clone(), order: Box::new(other(level.saturating_sub(20).max(10))) }]));
            }
            items.push(item(tr!("{position} asks", position = name_of(shared, &request.by)), request.since_s, Some((what_text, false)), true, buttons));
        } else if shared.is_mine(&request.by) {
            let what = tr!("asked to {position}", position = name_of(shared, &request.to));
            items.push(item(what, request.since_s, Some((what_text, false)), false, vec![button(tr!("Take Back"), ButtonKind::Plain, vec![Order::RefuseRequest])]));
        }
    }
    let _ = session;
}

fn of_area(shared: &Shared, session: &Session, area: &Area) -> Option<Item> {
    let asked_by = area.asked_by.as_deref()?;
    let there: Vec<String> = session.contacts.iter().filter(|contact| contact.work.handover.is_cleared_on(&area.name)).map(Contact::name).collect();
    let detail = (!there.is_empty()).then(|| (tr!("{flights} is there", flights = there.join(", ")), true));
    let change = |text, kind, area: Area| Button { text, kind, answer: Answer::Area(Box::new(area)) };
    let without = Area { asked_by: None, ..area.clone() };
    let item = |what, is_for_me, detail, buttons| Item { subject: None, name: area.name.clone(), what, since_s: f64::NAN, detail, is_for_me, buttons };
    if shared.is_mine(&area.holder) {
        let give = Area { holder: asked_by.to_string(), ..without.clone() };
        let is_back = area.owner == asked_by;
        let what = if is_back { tr!("{position} wants it back", position = name_of(shared, asked_by)) } else { tr!("{position} asks for it", position = name_of(shared, asked_by)) };
        let give_text = if is_back { tr!("Give Back") } else { tr!("Lend") };
        return Some(item(what, true, detail, vec![change(give_text, ButtonKind::Primary, give), change(tr!("Refuse"), ButtonKind::Danger, without)]));
    }
    shared.is_mine(asked_by).then(|| item(tr!("asked to {position}", position = name_of(shared, &area.holder)), false, None, vec![change(tr!("Take Back"), ButtonKind::Plain, without)]))
}

/// Those one must answer first, then the oldest first.
fn items(app: &App) -> Vec<Item> {
    let (Some(session), Some(shared)) = (&app.session, super::view(app)) else { return Vec::new() };
    let mut items: Vec<Item> = shared.room.areas.iter().filter_map(|area| of_area(shared, session, area)).collect();
    session.contacts.iter().for_each(|contact| of_flight(app, session, shared, contact, &mut items));
    items.sort_by(|a, b| b.is_for_me.cmp(&a.is_for_me).then(a.since_s.total_cmp(&b.since_s)));
    items
}

/// How many things one is asked.
pub fn count(app: &App) -> usize {
    items(app).iter().filter(|item| item.is_for_me).count()
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let items = items(app);
    if items.is_empty() {
        return ui::panels::message(ui, tr!("Nothing to answer"));
    }
    let now_s = app.session.as_ref().map_or(0.0, Session::time_s);
    let (mut answer, mut selected, mut hovered) = (None, None, None);
    for (index, item) in items.iter().enumerate() {
        let height = 34.0 + if item.detail.is_some() { 20.0 } else { 0.0 } + 28.0;
        // what one only waits for takes one line
        let is_short = !item.is_for_me && item.detail.is_none() && item.buttons.len() == 1;
        let (rect, _) = draw::row(ui, if is_short { 30.0 } else { height }, Sense::hover());
        if ui.rect_contains_pointer(rect) {
            hovered.clone_from(&item.subject);
        }
        if item.subject.is_some() && item.subject == app.hovered {
            ui.painter().rect_filled(rect, 0.0, theme::HOVER);
        }
        draw::underline(ui, rect);
        let middle = rect.top() + if is_short { 15.0 } else { 17.0 };
        let mut right = rect.right() - 8.0;
        if is_short {
            let place = Rect::from_min_max(pos2(rect.right() - 120.0, rect.top() + 4.0), pos2(rect.right() - 8.0, rect.bottom() - 4.0));
            let mut line = ui.new_child(egui::UiBuilder::new().max_rect(place).id_salt(("answer", index)).layout(egui::Layout::right_to_left(egui::Align::Center)));
            let button = &item.buttons[0];
            let response = draw::button(&mut line, button.text, button.kind, 112.0);
            right = response.rect.left() - 8.0;
            if response.clicked() {
                answer = Some(button.answer.clone());
            }
        } else if item.since_s.is_finite() {
            let since_s = (now_s - item.since_s).max(0.0);
            // what waits for long is told louder
            let color = if item.is_for_me && since_s > 60.0 { theme::WARN } else { theme::WEAK };
            let since = tr!("{time} ago", time = duration_text(since_s));
            right = draw::put(ui, pos2(right, middle), Align2::RIGHT_CENTER, draw::figures(ui, &since, draw::body(), color)).left() - 8.0;
        }
        let name = draw::put(ui, pos2(rect.left() + 8.0, middle), Align2::LEFT_CENTER, draw::figures(ui, &item.name, theme::semibold(12.0), if item.is_for_me { draw::BRIGHT } else { theme::TEXT }));
        let left = name.right() + 8.0;
        draw::put(ui, pos2(left, middle), Align2::LEFT_CENTER, draw::cut(ui, &item.what, draw::body(), if item.is_for_me { theme::TEXT } else { theme::WEAK }, right - left));
        let on_name = ui.interact(name.expand2(Vec2::new(2.0, 3.0)), ui.id().with(("asked", index)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if on_name.clicked() {
            selected.clone_from(&item.subject);
        }
        if is_short {
            continue;
        }
        let mut top = rect.top() + 28.0;
        if let Some((detail, is_warning)) = &item.detail {
            let color = if *is_warning { theme::WARN } else { app.theme.negotiation };
            draw::put(ui, pos2(rect.left() + 8.0, top + 9.0), Align2::LEFT_CENTER, draw::cut(ui, detail, draw::body(), color, rect.width() - 16.0));
            top += 20.0;
        }
        let place = Rect::from_min_size(pos2(rect.left() + 8.0, top + 2.0), Vec2::new(rect.width() - 16.0, 22.0));
        let mut line = ui.new_child(egui::UiBuilder::new().max_rect(place).id_salt(("answers", index)).layout(egui::Layout::left_to_right(egui::Align::Center)));
        line.spacing_mut().item_spacing.x = 4.0;
        for button in &item.buttons {
            if draw::button(&mut line, button.text, button.kind, 120.0).clicked() {
                answer = Some(button.answer.clone());
            }
        }
    }
    match answer {
        Some(Answer::Orders(subject, orders)) => give(app, &subject, orders),
        Some(Answer::Area(area)) => ask(app, Ask::Area(*area)),
        Some(Answer::Want(subject, by)) => {
            let name = app.session.as_ref().map(|session| crate::work::name_of(session, &subject)).unwrap_or_default();
            give(app, &subject, vec![Order::AnswerPointOut(PointAnswer::Seen)]);
            ask(app, Ask::Say { to: To::Position(by), about: Some((subject, name)), text: tr!("Send it to me").to_string() });
        }
        Some(Answer::Read(subject, second)) => app.shared.read.push((subject, second)),
        Some(Answer::PassOn(subject)) => {
            // taken, then offered: it never is without a holder
            give(app, &subject, vec![Order::Assume]);
            app.selected = Some(subject);
            crate::work::ask_sector(app);
        }
        None => {}
    }
    if hovered.is_some() {
        app.control.hovered_in_list = hovered;
    }
    if selected.is_some() {
        app.selected = selected;
    }
}
