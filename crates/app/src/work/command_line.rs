//! `ENFLD11 C160 S250`: a flight, then orders. The flight may be left out when one is selected, or shortened when only one fits.
//! What was understood is said as it is typed.

use super::speech;
use crate::app::App;
use egui::{Color32, FontId, Key, Ui};
use i18n::tr;
use picture::{Approach, BreakSide, Chart, Contact, ControlState, Identity, Order, Subject};
use ui::theme;

#[derive(Default)]
pub struct CommandLine {
    pub text: String,
    pub asks_focus: bool,
    /// In this frame.
    pub has_focus: bool,
    /// Those sent before, for the up arrow.
    sent: Vec<String>,
    /// How many steps back in `sent`.
    recalled: usize,
}

#[derive(Debug, PartialEq)]
pub struct Understood {
    pub subject: Subject,
    pub name: String,
    pub orders: Vec<Order>,
}

/// That an echo may be said to be.
pub const MOST_AIRCRAFT: u8 = 99;

/// Orders that could be taken for the beginning of a callsign.
const LONG_ORDERS: [&str; 3] = ["BL", "BR", "SI"];

/// The flight that `word` names: all of it, else the only one that begins with it.
fn find<'a>(word: &str, contacts: &'a [Contact]) -> Option<&'a Contact> {
    let is = |contact: &&Contact| contact.name().eq_ignore_ascii_case(word);
    let begins = |contact: &&Contact| contact.name().get(..word.len()).is_some_and(|start| start.eq_ignore_ascii_case(word));
    contacts.iter().find(is).or_else(|| {
        let mut fitting = contacts.iter().filter(begins).filter(|_| word.len() >= 2 && !LONG_ORDERS.iter().any(|order| order.eq_ignore_ascii_case(word)));
        fitting.next().filter(|_| fitting.next().is_none())
    })
}

/// The controller's word on an echo.
fn declared(word: &str) -> Option<Identity> {
    Some(match word {
        "PENDING" => Identity::Pending,
        "UNKNOWN" => Identity::Unknown,
        "AFRIEND" => Identity::AssumedFriend,
        "FRIEND" => Identity::Friend,
        "NEUTRAL" => Identity::Neutral,
        "SUSPECT" => Identity::Suspect,
        "HOSTILE" => Identity::Hostile,
        _ => return None,
    })
}

/// "C160", "H120", "S180", "X", "D KTS"…; `rest` gives the words after it to the orders that need one.
fn order<'a>(word: &str, rest: &mut impl Iterator<Item = &'a str>, contact: &Contact, chart: &Chart) -> Result<Order, String> {
    let upper = word.to_uppercase();
    let value = |text: &str, greatest: u16| text.parse::<u16>().ok().filter(|&value| value <= greatest);
    let not_understood = || tr!("“{word}” is not an order", word = word);
    let is_echo = contact.plan.is_none();
    let identity = declared(&upper);
    if !is_echo && (identity.is_some() || ["COUNT", "TYPE"].contains(&upper.as_str())) {
        return Err(tr!("{name} is identified by its transponder", name = contact.name()));
    }
    if let Some(identity) = identity {
        return Ok(Order::declare(identity));
    }
    match upper.as_str() {
        "A" => return Ok(Order::Assume),
        "R" => return Ok(Order::Release),
        "SI" | "BL" | "BR" if is_echo => return Err(tr!("{name} has no flight plan", name = contact.name())),
        "SI" => return Ok(Order::Approach(Approach::Straight)),
        "BL" => return Ok(Order::Approach(Approach::Break(BreakSide::Left))),
        "BR" => return Ok(Order::Approach(Approach::Break(BreakSide::Right))),
        "COUNT" => {
            let count = rest.next().and_then(|count| count.parse::<u8>().ok()).filter(|&count| count <= MOST_AIRCRAFT);
            return count.map(Order::DeclareCount).ok_or_else(|| tr!("How many aircraft?").to_string());
        }
        // none: it is taken back
        "TYPE" => return Ok(Order::DeclareType(rest.next().map(super::identify::type_text).unwrap_or_default())),
        "H" => return Ok(Order::Heading(None)),
        "S" => return Ok(Order::Speed(None)),
        "T" => {
            let next = contact.plan.as_ref().map(|plan| plan.next_sector.clone()).unwrap_or_default();
            let sector = rest.next().map(str::to_uppercase).unwrap_or(next);
            return if chart.sector(&sector).is_some() { Ok(Order::Transfer(sector)) } else { Err(tr!("No sector “{name}”", name = sector)) };
        }
        "D" => {
            let point = rest.next().ok_or_else(|| tr!("Direct to which point?").to_string())?.to_uppercase();
            return if chart.point(&point).is_some() { Ok(Order::Direct(point)) } else { Err(tr!("No point “{name}”", name = point)) };
        }
        "N" => return Ok(Order::Note(rest.collect::<Vec<_>>().join(" "))),
        _ => {}
    }
    let (letter, digits) = upper.split_at(upper.chars().next().map_or(0, char::len_utf8));
    match letter {
        "C" => value(digits, 600).map(Order::Level),
        "X" => value(digits, 600).map(Order::ExitLevel),
        "H" => value(digits, 360).map(|heading| Order::Heading(Some(if heading == 0 { 360 } else { heading }))),
        "S" => value(digits, 1500).filter(|&speed| speed >= 60).map(|speed| Order::Speed(Some(speed))),
        _ => None,
    }
    .ok_or_else(not_understood)
}

pub fn parse(text: &str, contacts: &[Contact], selected: Option<&Subject>, chart: &Chart) -> Result<Understood, String> {
    let mut words = text.split_whitespace().peekable();
    let Some(first) = words.peek().copied() else { return Err(String::new()) };
    let named = find(first, contacts);
    if named.is_some() {
        words.next();
    }
    let selected = || contacts.iter().find(|contact| Some(&contact.subject()) == selected);
    let Some(contact) = named.or_else(selected) else { return Err(tr!("No flight “{name}” on the radar", name = first)) };
    let mut orders = Vec::new();
    while let Some(word) = words.next() {
        orders.push(order(word, &mut words, contact, chart)?);
    }
    Ok(Understood { subject: contact.subject(), name: contact.name(), orders })
}

/// The bar under the scope.
pub fn command_line(app: &mut App, ui: &mut Ui) {
    let frame = egui::Frame::NONE.fill(Color32::from_rgb(0x14, 0x16, 0x19)).inner_margin(egui::Margin::symmetric(10, 0));
    egui::Panel::bottom("command-line").exact_size(28.0).show_separator_line(false).frame(frame).show_inside(ui, |ui| {
        let bar = ui.max_rect().expand2(egui::vec2(10.0, 0.0));
        ui.painter().hline(bar.x_range(), bar.top() + 0.5, egui::Stroke::new(1.0_f32, theme::BORDER));
        ui.horizontal_centered(|ui| contents(app, ui));
    });
}

fn contents(app: &mut App, ui: &mut Ui) {
    ui.spacing_mut().item_spacing.x = 10.0;
    ui.label(egui::RichText::new(">").color(theme::WEAK));
    let font = FontId::proportional(13.0);
    let line = &mut app.work.command;
    // as wide as what is typed: the explanation follows it
    let typed_width = ui.fonts_mut(|fonts| fonts.layout_no_wrap(line.text.clone(), font.clone(), theme::TEXT).size().x);
    let width = if line.text.is_empty() { 240.0 } else { typed_width + 14.0 };
    let field = egui::TextEdit::singleline(&mut line.text).id_salt("command").frame(egui::Frame::NONE).font(font).text_color(theme::SEL_TEXT).hint_text(tr!("Type a callsign or a command")).desired_width(width);
    let field = ui.add(field);
    if std::mem::take(&mut line.asks_focus) {
        field.request_focus();
    }
    line.has_focus = field.has_focus();
    if line.has_focus {
        let (up, down) = ui.input(|input| (input.key_pressed(Key::ArrowUp), input.key_pressed(Key::ArrowDown)));
        if up || down {
            line.recalled = if up { (line.recalled + 1).min(line.sent.len()) } else { line.recalled.saturating_sub(1) };
            line.text = line.recalled.checked_sub(1).and_then(|back| line.sent.iter().rev().nth(back)).cloned().unwrap_or_default();
        }
    }
    let is_sent = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
    let Some(session) = &app.session else { return };
    if app.work.command.text.trim().is_empty() {
        return;
    }
    let understood = parse(&app.work.command.text, &session.contacts, app.selected.as_ref(), &app.chart);
    match &understood {
        Ok(understood) if understood.orders.is_empty() => {
            let state = session.contact(&understood.subject).map_or(ControlState::NotConcerned, |contact| contact.work.state);
            let hint = if state == ControlState::Assumed { tr!("C level, H heading, S speed, D point, SI straight in, BL or BR break, T transfer") } else { tr!("A to assume it") };
            ui.label(egui::RichText::new(hint).color(theme::WEAK));
        }
        Ok(understood) => {
            let said: Vec<String> = understood.orders.iter().map(|order| speech::describe(&understood.name, order)).collect();
            ui.label(egui::RichText::new(said.join(", ")).color(theme::WEAK));
            ui.label(egui::RichText::new(tr!("Enter to send")).color(Color32::from_rgb(0x6f, 0x76, 0x7f)));
        }
        Err(e) => {
            ui.label(egui::RichText::new(e).color(theme::WARN));
        }
    }
    if !is_sent {
        return;
    }
    match understood {
        Ok(understood) => {
            app.selected = Some(understood.subject.clone());
            for order in understood.orders {
                super::give(app, &understood.subject, order);
            }
            let line = &mut app.work.command;
            line.sent.push(std::mem::take(&mut line.text));
            line.recalled = 0;
        }
        // kept, to be corrected
        Err(_) => app.work.command.asks_focus = true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use picture::chart::{Point, Sector};
    use picture::{FlightPlan, Track};
    use std::sync::Arc;

    fn contacts() -> Vec<Contact> {
        let flight = |callsign: &str| Contact { plan: Some(Arc::new(FlightPlan { callsign: callsign.into(), next_sector: "KC".into(), ..FlightPlan::default() })), ..Contact::default() };
        vec![flight("ENFLD11"), flight("HAWG41"), flight("HERKY51"), Contact { track: Track { number: 4033, ..Track::default() }, ..Contact::default() }]
    }

    fn read(text: &str, selected: Option<&str>) -> Result<(String, Vec<Order>), String> {
        let chart = Chart {
            points: vec![Point { name: "VEKTA".into(), position: [0.0, 0.0] }],
            sectors: vec![Sector { name: "Kutaisi Centre".into(), code: "KC".into(), frequency: "134.000".into(), limits: vec![], name_position: [0.0, 0.0] }],
            ..Chart::default()
        };
        parse(text, &contacts(), selected.map(|name| Subject::Callsign(name.into())).as_ref(), &chart).map(|understood| (understood.name, understood.orders))
    }

    #[test]
    fn reads_orders() {
        assert_eq!(read("ENFLD11 C160", None), Ok(("ENFLD11".into(), vec![Order::Level(160)])));
        assert_eq!(read("enf h070 s250 d vekta", None), Ok(("ENFLD11".into(), vec![Order::Heading(Some(70)), Order::Speed(Some(250)), Order::Direct("VEKTA".into())])));
        assert_eq!(read("T", Some("HAWG41")), Ok(("HAWG41".into(), vec![Order::Transfer("KC".into())])));
        assert_eq!(read("P4033 hostile count 2 type su-27", None), Ok(("P4033".into(), vec![Order::declare(Identity::Hostile), Order::DeclareCount(2), Order::DeclareType("SU-27".into())])));
        assert_eq!(read("HAWG41 bl", None), Ok(("HAWG41".into(), vec![Order::Approach(Approach::Break(BreakSide::Left))])));
        // no flight is called so, even if one began with these letters
        assert_eq!(read("SI", Some("HAWG41")), read("HAWG41 SI", None));
        assert_eq!(read("HAWG41 SI", None), Ok(("HAWG41".into(), vec![Order::Approach(Approach::Straight)])));
        assert_eq!(read("HAWG41", None), Ok(("HAWG41".into(), vec![])));
    }

    #[test]
    fn refuses_what_it_does_not_understand() {
        // two flights begin with an H; no such point; no such level; a plan already says who it is
        for wrong in ["H C160", "ENFLD11 D NOWHERE", "ENFLD11 C9000", "ENFLD11 HOSTILE", "ENFLD11 COUNT 2", "P4033 COUNT many", "P4033 BR", "ENFLD11 é", "C160"] {
            assert!(read(wrong, None).is_err(), "{wrong}");
        }
    }
}
