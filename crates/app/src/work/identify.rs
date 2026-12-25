//! "Identify a Contact": what a controller says an echo is, and the flight plan they give it. Nothing here is filled in from the
//! simulator, nor suggested by it.

use super::command_line::MOST_AIRCRAFT;
use super::speech;
use crate::app::App;
use crate::control::draw;
use crate::control::flight::{seen_by_text, source_text};
use egui::{Align2, Key, Modifiers, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use i18n::tr;
use picture::{Contact, FlightPlan, Identity, Order, Subject};
use std::collections::HashSet;
use ui::dialog::{self, ButtonKind, DialogHeader};
use ui::icons::{self, icon};
use ui::theme;

const WIDTH: f32 = 460.0;
const LABEL_WIDTH: f32 = 120.0;
const FIELD_HEIGHT: f32 = 24.0;
const PLAN_ROWS_SHOWN: f32 = 9.0;

/// What is being typed.
#[derive(Clone, PartialEq, Debug)]
pub struct Identify {
    track: u32,
    declared: Identity,
    /// How many aircraft, as typed; empty: not said.
    count: String,
    aircraft_type: String,
    name: String,
    /// What `name` was when the dialog opened: declared hostile meanwhile, an echo is called otherwise by itself.
    first_name: String,
    note: String,
    /// Callsign of the plan to be given to it.
    plan: Option<String>,
    is_new: bool,
}

/// The choices, on two lines.
const IDENTITIES: [&[Identity]; 2] = [&[Identity::Unknown, Identity::Neutral, Identity::Suspect, Identity::Hostile], &[Identity::Pending, Identity::AssumedFriend, Identity::Friend]];
const TYPE_LENGTH: usize = 8;

/// A type as a label writes it.
pub fn type_text(typed: &str) -> String {
    typed.trim().to_uppercase().chars().take(TYPE_LENGTH).collect()
}

fn declared(contact: &Contact) -> Identity {
    contact.work.declaration.as_ref().map_or(Identity::Pending, |declaration| declaration.identity)
}

impl Identify {
    /// None for a flight: its plan says who it is.
    pub fn of(contact: &Contact) -> Option<Identify> {
        let work = &contact.work;
        contact.plan.is_none().then(|| Identify {
            track: contact.track.number,
            declared: declared(contact),
            count: work.declared_count.map(|count| count.to_string()).unwrap_or_default(),
            aircraft_type: work.declared_type.clone().unwrap_or_default(),
            name: contact.name(),
            first_name: contact.name(),
            note: work.note.clone().unwrap_or_default(),
            plan: None,
            is_new: true,
        })
    }

    /// Only what was changed.
    fn orders(&self, contact: &Contact) -> Vec<Order> {
        let mut orders = Vec::new();
        if self.declared != declared(contact) {
            orders.push(Order::declare(self.declared));
        }
        let count = match self.count.trim() {
            "" => Some(0),
            typed => typed.parse::<u8>().ok().filter(|&count| count <= MOST_AIRCRAFT),
        };
        // what is not a number changes nothing
        orders.extend(count.filter(|&count| count != contact.work.declared_count.unwrap_or(0)).map(Order::DeclareCount));
        let aircraft_type = type_text(&self.aircraft_type);
        if aircraft_type != contact.work.declared_type.as_deref().unwrap_or_default() {
            orders.push(Order::DeclareType(aircraft_type));
        }
        let (name, note) = (self.name.trim(), self.note.trim());
        if name != self.first_name {
            orders.push(Order::Name(name.to_string()));
        }
        if note != contact.work.note.as_deref().unwrap_or_default() {
            orders.push(Order::Note(note.to_string()));
        }
        // the last one: the echo then answers to the callsign
        orders.extend(self.plan.clone().map(Order::MatchPlan));
        orders
    }
}

/// Opens the dialog for the echo, if it is one.
pub fn open(app: &mut App, subject: &Subject) {
    app.work.identify = app.session.as_ref().and_then(|session| session.contact(subject)).and_then(Identify::of);
}

/// The dialog, while it is open. The scope stays alive beside it.
pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut form) = app.work.identify.take() else { return };
    let subject = Subject::Track(form.track);
    let Some(session) = &app.session else { return };
    let Some(contact) = session.contact(&subject) else {
        // lost, or recognised by its code meanwhile
        app.status = Some((tr!("{name} is not an unknown echo any more", name = form.name), true));
        return;
    };
    // Escape then closes the list, not the dialog
    let has_list = egui::Popup::is_any_open(ctx);
    let mut is_open = true;
    let mut is_saved = false;
    let mut is_cancelled = false;
    dialog::window(ctx, "identify-contact", WIDTH, DialogHeader::new(tr!("Identify a Contact")), &mut is_open, |ui| {
        dialog::body(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            who(ui, contact, &session.picture().radars);
            for (line, identities) in IDENTITIES.into_iter().enumerate() {
                let place = field(ui, if line == 0 { tr!("Declare") } else { "" });
                let mut segments = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::left_to_right(egui::Align::Center)));
                // on the other line: none of these
                let mut chosen = identities.iter().position(|&identity| identity == form.declared).unwrap_or(usize::MAX);
                let names: Vec<&str> = identities.iter().map(|&identity| speech::identity(identity)).collect();
                if dialog::segmented(&mut segments, &mut chosen, &names) {
                    form.declared = identities[chosen];
                }
            }
            let texts = [(tr!("Name"), &mut form.name), (tr!("Number of aircraft"), &mut form.count), (tr!("Type"), &mut form.aircraft_type), (tr!("Note"), &mut form.note)];
            let typed = texts.map(|(name, text)| {
                let place = field(ui, name);
                ui.put(place, egui::TextEdit::singleline(text).id_salt(name).margin(egui::Margin::symmetric(7, 4)).desired_width(place.width()))
            });
            if std::mem::take(&mut form.is_new) {
                typed[0].request_focus();
            }
            is_saved = typed.iter().any(egui::Response::lost_focus) && ui.input(|input| input.key_pressed(Key::Enter));
            let former_callsign = app.control.alerts.former_callsign(form.track);
            choose_plan(ui, &mut form, contact, &session.contacts, &session.plans, former_callsign);
            if form.plan.is_some() {
                dialog::hint(ui, tr!("Your word, not that of a radar: it holds until the echo is lost."));
            }
        });
        dialog::footer(ui, |ui| {
            is_cancelled = dialog::button(ui, tr!("Cancel"), ButtonKind::Plain, true).clicked();
            is_saved |= dialog::button(ui, tr!("Save"), ButtonKind::Primary, true).clicked();
            dialog::spacer(ui, 210.0);
            ui.label(RichText::new(tr!("Never filled in from the simulator")).color(theme::WEAK));
        });
    });
    let has_escaped = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) && !has_list;
    if is_saved {
        let orders = form.orders(contact);
        if !orders.is_empty() {
            super::give_together(app, &subject, orders);
        }
        app.selected = Some(form.plan.map_or(subject, Subject::Callsign));
        ctx.request_repaint();
    } else if is_open && !is_cancelled && !has_escaped {
        app.work.identify = Some(form);
    }
}

/// "P4041  Echo only, seen by Kobuleti and EWR Zugdidi".
fn who(ui: &mut Ui, contact: &Contact, radars: &[picture::RadarStatus]) {
    let (row, _) = draw::row(ui, 20.0, Sense::hover());
    let name = draw::put(ui, row.left_center(), Align2::LEFT_CENTER, draw::figures(ui, &contact.name(), theme::semibold(15.0), draw::BRIGHT));
    let what = tr!("{what}, seen by {radars}", what = source_text(contact.track.source), radars = seen_by_text(&contact.track, radars));
    let left = name.right() + 8.0;
    draw::put(ui, egui::pos2(left, row.center().y), Align2::LEFT_CENTER, draw::cut(ui, &what, draw::body(), theme::TEXT, row.right() - left));
}

/// Writes the name of a field; returns its place.
fn field(ui: &mut Ui, name: &str) -> Rect {
    let (row, _) = draw::row(ui, FIELD_HEIGHT, Sense::hover());
    draw::put(ui, row.left_center(), Align2::LEFT_CENTER, draw::cut(ui, name, draw::body(), theme::WEAK, LABEL_WIDTH));
    row.with_min_x(row.left() + LABEL_WIDTH + 10.0)
}

/// Plans that no contact has: those that go with what the echo said first, then by callsign.
fn free_plans<'a>(contact: &Contact, contacts: &[Contact], plans: &'a [std::sync::Arc<FlightPlan>], former_callsign: Option<&str>) -> Vec<&'a FlightPlan> {
    let taken: HashSet<&str> = contacts.iter().filter_map(|contact| contact.plan.as_ref()).map(|plan| plan.callsign.as_str()).collect();
    let mut free: Vec<&FlightPlan> = plans.iter().map(|plan| &**plan).filter(|plan| !taken.contains(plan.callsign.as_str())).collect();
    let is_likely = |plan: &FlightPlan| former_callsign == Some(plan.callsign.as_str()) || plan.code.is_some() && plan.code == contact.track.code;
    free.sort_by(|a, b| is_likely(b).cmp(&is_likely(a)).then_with(|| a.callsign.cmp(&b.callsign)));
    free
}

fn choose_plan(ui: &mut Ui, form: &mut Identify, contact: &Contact, contacts: &[Contact], plans: &[std::sync::Arc<FlightPlan>], former_callsign: Option<&str>) {
    let place = field(ui, tr!("Flight plan"));
    let response = ui.interact(place, ui.id().with("plan"), Sense::click());
    let border = if response.has_focus() { theme::FOCUS } else if response.hovered() { theme::DISABLED } else { draw::FIELD_LINE };
    ui.painter().rect(place, 2.0, draw::FIELD, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    let (shown, color) = form.plan.as_deref().map_or((tr!("None"), theme::WEAK), |callsign| (callsign, draw::VALUE));
    draw::put(ui, place.left_center() + Vec2::new(8.0, 0.0), Align2::LEFT_CENTER, draw::cut(ui, shown, draw::body(), color, place.width() - 32.0));
    icons::paint(ui, icon!("chevron-down"), egui::pos2(place.right() - 13.0, place.center().y), 12.0, theme::WEAK);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, tr!("Flight plan")));
    draw::popup(&response).show(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        egui::ScrollArea::vertical().max_height(24.0 * PLAN_ROWS_SHOWN).show(ui, |ui| {
            if draw::menu_row(ui, place.width(), tr!("None"), "", form.plan.is_none()) {
                form.plan = None;
            }
            for plan in free_plans(contact, contacts, plans, former_callsign) {
                let note = if former_callsign == Some(plan.callsign.as_str()) {
                    tr!("its last callsign")
                } else if plan.code.is_some() && plan.code == contact.track.code {
                    tr!("same code")
                } else {
                    plan.aircraft_type.as_str()
                };
                if draw::menu_row(ui, place.width(), &plan.callsign, note, form.plan.as_deref() == Some(plan.callsign.as_str())) {
                    form.plan = Some(plan.callsign.clone());
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use picture::Track;
    use std::sync::Arc;

    fn echo() -> Contact {
        Contact { track: Track { number: 4041, code: Some(4212), ..Track::default() }, ..Contact::default() }
    }

    #[test]
    fn only_what_was_changed_is_said() {
        let contact = echo();
        let form = Identify::of(&contact).unwrap();
        assert!(form.name == "P4041" && form.orders(&contact).is_empty());
        let form = Identify { declared: Identity::Neutral, count: "2".into(), aircraft_type: "c-130".into(), note: "No answer on guard ".into(), plan: Some("DODGE11".into()), ..form };
        let expected = [
            Order::declare(Identity::Neutral),
            Order::DeclareCount(2),
            Order::DeclareType("C-130".into()),
            Order::Note("No answer on guard".into()),
            Order::MatchPlan("DODGE11".into()),
        ];
        assert_eq!(form.orders(&contact), expected);
        assert!(Identify { count: "many".into(), ..Identify::of(&contact).unwrap() }.orders(&contact).is_empty());
        // a name is taken back by leaving none
        let mut named = echo();
        named.work.name = Some("Bandit".into());
        assert_eq!(Identify { name: String::new(), ..Identify::of(&named).unwrap() }.orders(&named), [Order::Name(String::new())]);
        let flight = Contact { plan: Some(Arc::default()), ..echo() };
        assert!(Identify::of(&flight).is_none());
    }

    #[test]
    fn free_plans_begin_with_the_likely_ones() {
        let plan = |callsign: &str, code| Arc::new(FlightPlan { callsign: callsign.into(), code: Some(code), ..FlightPlan::default() });
        let plans = [plan("CHEVY41", 4267), plan("DODGE11", 4212), plan("ENFLD11", 4201), plan("HAWG41", 4234)];
        let seen = Contact { plan: Some(plans[0].clone()), ..Contact::default() };
        let free = free_plans(&echo(), &[seen, echo()], &plans, Some("HAWG41"));
        assert_eq!(free.iter().map(|plan| plan.callsign.as_str()).collect::<Vec<_>>(), ["DODGE11", "HAWG41", "ENFLD11"]);
    }
}
