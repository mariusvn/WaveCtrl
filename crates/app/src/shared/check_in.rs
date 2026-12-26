//! The card of a flight that comes on the ranges: what its leader says, filled in as far as the plan knows it (AFMAN 13-212, NTTR addendum A,
//! A10.4.1).

use super::areas::{clock_text, read_clock, state_text, users};
use super::give;
use crate::app::App;
use crate::connect::field;
use crate::control::draw;
use egui::{Align2, Key, Margin, RichText, Sense, Ui, Vec2, pos2};
use i18n::tr;
use picture::{Area, AreaState, CheckIn, Contact, Order, Subject};
use ui::dialog::{self, ButtonKind, DialogHeader};
use ui::theme;

const WIDTH: f32 = 460.0;
/// Flights usually have half an hour or more.
const USUAL_STAY_MIN: u32 = 45;

pub struct CheckInForm {
    subject: Subject,
    count: String,
    areas: Vec<String>,
    until: String,
    /// As typed; empty: that of the area.
    frequency: String,
    remarks: String,
    search: String,
    is_new: bool,
}

/// Opens the card for this flight, if the session has areas.
pub fn open(app: &mut App, subject: &Subject) {
    let (Some(session), Some(shared)) = (&app.session, super::view(app)) else { return };
    if shared.room.areas.is_empty() {
        app.status = Some((tr!("This session has no area: draw a zone and make it one").to_string(), true));
        return;
    }
    let Some(contact) = session.contact(subject) else { return };
    let now_s = session.second_of_day(session.time_s());
    let known = contact.work.handover.check_in.clone();
    let planned = contact.plan.as_ref().map(|plan| plan.aircraft_count).or(contact.work.declared_count).unwrap_or(1).max(1);
    let ahead = |seconds: f64| [contact.track.position[0] + contact.track.velocity_mps[0] * seconds, contact.track.position[1] + contact.track.velocity_mps[1] * seconds];
    // where it is, else where it goes: a guess that one sees and changes
    let guessed = || [0.0, 120.0, 300.0].into_iter().find_map(|seconds| shared.room.areas.iter().filter(|area| shared.is_mine(&area.holder)).find(|area| area.contains(ahead(seconds), contact.track.altitude_ft))).map(|area| area.name.clone());
    let form = match known {
        Some(known) => CheckInForm { subject: subject.clone(), count: known.aircraft_count.to_string(), areas: known.areas, until: known.until_s.map(clock_text).unwrap_or_default(), frequency: known.frequency, remarks: known.remarks, search: String::new(), is_new: true },
        None => CheckInForm {
            subject: subject.clone(),
            count: planned.to_string(),
            areas: guessed().into_iter().collect(),
            until: clock_text((now_s / 300 * 300 + USUAL_STAY_MIN * 60) % 86_400),
            frequency: String::new(),
            remarks: String::new(),
            search: String::new(),
            is_new: true,
        },
    };
    app.shared.check_in = Some(form);
}

/// "Viper 2-1" when the plan says it, else its name.
fn spoken(contact: &Contact) -> String {
    contact.plan.as_ref().map(|plan| plan.spoken.clone()).filter(|spoken| !spoken.is_empty()).unwrap_or_else(|| contact.name())
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut form) = app.shared.check_in.take() else { return };
    let (Some(session), Some(shared)) = (&app.session, super::view(app)) else { return };
    let Some(contact) = session.contact(&form.subject) else {
        app.status = Some((tr!("No radar sees it any more").to_string(), true));
        return;
    };
    let now_s = session.second_of_day(session.time_s());
    let areas: Vec<&Area> = form.areas.iter().filter_map(|name| shared.room.areas.iter().find(|area| area.name == *name)).collect();
    let usual_frequency = areas.iter().map(|area| area.frequency.clone()).find(|frequency| !frequency.is_empty()).unwrap_or_default();
    let has_list = egui::Popup::is_any_open(ctx);
    let (mut is_open, mut is_cleared) = (true, None);
    let mut removed = None;
    let mut added = None;
    dialog::window(ctx, "check-in", WIDTH, DialogHeader::new(tr!("Check In")), &mut is_open, |ui| {
        dialog::body(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            let (row, _) = draw::row(ui, 20.0, Sense::hover());
            let name = draw::put(ui, row.left_center(), Align2::LEFT_CENTER, draw::figures(ui, &contact.name(), theme::semibold(15.0), draw::BRIGHT));
            let what = contact.plan.as_ref().map(|plan| plan.aircraft_type.clone()).or(contact.work.declared_type.clone()).unwrap_or_default();
            draw::put(ui, pos2(name.right() + 8.0, row.center().y), Align2::LEFT_CENTER, draw::cut(ui, &what, draw::body(), theme::TEXT, 200.0));
            let line = |ui: &mut Ui, name: &str, text: &mut String, hint: &str, width: f32| {
                let place = field(ui, name);
                let place = place.with_max_x((place.left() + width).min(place.right()));
                (ui.put(place, egui::TextEdit::singleline(text).id_salt(name).hint_text(hint).margin(Margin::symmetric(7, 4)).desired_width(place.width())), place)
            };
            line(ui, tr!("Aircraft"), &mut form.count, "2", 60.0);
            // those that are chosen, then the way to choose another one
            let place = field(ui, tr!("Areas"));
            let mut chosen = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::left_to_right(egui::Align::Center)));
            chosen.spacing_mut().item_spacing.x = 4.0;
            for (index, name) in form.areas.iter().enumerate() {
                if draw::button(&mut chosen, &format!("{name}  ×"), draw::ButtonKind::Plain, 130.0).on_hover_text(tr!("Take it out")).clicked() {
                    removed = Some(index);
                }
            }
            let more = draw::button(&mut chosen, if form.areas.is_empty() { tr!("Choose…") } else { tr!("Add…") }, draw::ButtonKind::Plain, 90.0);
            draw::popup(&more).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                const LIST: f32 = 240.0;
                draw::menu_title(ui, LIST, tr!("Areas"));
                let (rect, _) = ui.allocate_exact_size(Vec2::new(LIST, 30.0), Sense::hover());
                let search = ui.put(rect.shrink2(Vec2::new(8.0, 3.0)), egui::TextEdit::singleline(&mut form.search).hint_text(tr!("Search…")).margin(Margin::symmetric(7, 4)));
                search.request_focus();
                let wanted = form.search.to_uppercase().replace([' ', '-'], "");
                egui::ScrollArea::vertical().max_height(216.0).show(ui, |ui| {
                    for area in shared.room.areas.iter().filter(|area| !form.areas.contains(&area.name) && area.name.replace([' ', '-'], "").contains(&wanted)) {
                        if draw::menu_row(ui, LIST, &area.name, state_text(area).0, false) {
                            added = Some(area.name.clone());
                            ui.close();
                        }
                    }
                });
            });
            let (until, _) = line(ui, tr!("Until"), &mut form.until, "10:30, +45", 100.0);
            if !form.until.trim().is_empty() && read_clock(&form.until, now_s).is_none() && !until.has_focus() {
                dialog::mark_invalid(ui, &until);
            }
            let hint = if usual_frequency.is_empty() { "228.000" } else { &usual_frequency };
            let (_, place) = line(ui, tr!("Frequency"), &mut form.frequency, hint, 100.0);
            if form.frequency.is_empty() && !usual_frequency.is_empty() {
                draw::put(ui, pos2(place.right() + 8.0, place.center().y), Align2::LEFT_CENTER, draw::cut(ui, tr!("that of the area"), draw::body(), theme::WEAK, 160.0));
            }
            line(ui, tr!("Remarks"), &mut form.remarks, tr!("Lights out, low level…"), f32::INFINITY);
            for area in &areas {
                let (state, color) = state_text(area);
                let others: Vec<String> = users(session, &area.name).filter(|other| other.subject() != form.subject).map(Contact::name).collect();
                let mut text = format!("{}: {}", area.name, state.to_lowercase());
                if !others.is_empty() {
                    text = tr!("{area}, with {flights}", area = text, flights = others.join(", "));
                }
                if !area.note.is_empty() {
                    text = format!("{text}. {}", area.note);
                }
                if !shared.is_mine(&area.holder) {
                    text = tr!("{area}. It is kept by {position}: ask for it first", area = text, position = shared.room.position_name(&area.holder));
                }
                ui.label(RichText::new(text).color(if area.state == AreaState::Cold && shared.is_mine(&area.holder) { theme::WEAK } else { color }));
            }
        });
        let is_ready = !form.areas.is_empty() && (form.until.trim().is_empty() || read_clock(&form.until, now_s).is_some());
        let is_barred = areas.iter().any(|area| area.state == AreaState::Closed);
        dialog::footer(ui, |ui| {
            if dialog::button(ui, tr!("Only Check In"), ButtonKind::Plain, is_ready).clicked() {
                is_cleared = Some(false);
            }
            if dialog::button(ui, tr!("Cleared Tactical"), ButtonKind::Primary, is_ready && !is_barred).clicked() {
                is_cleared = Some(true);
            }
            let frequency = if form.frequency.trim().is_empty() { &usual_frequency } else { &form.frequency };
            let said = if is_barred { tr!("An area is closed").to_string() } else { format!("“{}”", tr!("{flight}, cleared tactical {frequency}", flight = spoken(contact), frequency = frequency.trim()).trim()) };
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(RichText::new(said).color(theme::WEAK)).truncate()));
        });
    });
    form.is_new = false;
    if let Some(index) = removed {
        form.areas.remove(index);
    }
    if let Some(name) = added {
        form.areas.push(name);
        form.search.clear();
    }
    if let Some(is_cleared) = is_cleared {
        let check_in = CheckIn {
            aircraft_count: form.count.trim().parse().unwrap_or(1),
            areas: form.areas.clone(),
            until_s: read_clock(&form.until, now_s),
            frequency: if form.frequency.trim().is_empty() { usual_frequency.clone() } else { form.frequency.trim().to_string() },
            remarks: form.remarks.trim().to_string(),
            is_cleared,
            time_s: 0.0,
        };
        give(app, &form.subject, vec![Order::CheckIn(check_in)]);
        return;
    }
    let has_escaped = ctx.input(|input| input.key_pressed(Key::Escape)) && !has_list;
    if is_open && !has_escaped {
        app.shared.check_in = Some(form);
    }
}
