//! The column of the precision approach: what to say, who comes, the settings, and what to do when the approach is broken off.

use super::talkdown::{self, Phraseology, Progress};
use super::{Follows, leg_text, name_text, runway_name, short_decimal};
use crate::app::App;
use crate::widgets::{self, Cell, Column};
use egui::{Align, Color32, Frame, ImageSource, Label, Layout, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2, pos2, vec2};
use i18n::tr;
use picture::{Approach, BreakSide, Order};
use ui::dialog::{self, ButtonKind};
use ui::panels::{body_font, fit_text, message};
use ui::theme;

const BRIGHT: Color32 = Color32::from_rgb(0xf4, 0xf7, 0xf8);
const FIELD: Color32 = Color32::from_rgb(0x14, 0x16, 0x19);
const FIELD_LINE: Color32 = Color32::from_rgb(0x34, 0x38, 0x3f);
const FIELD_TEXT: Color32 = Color32::from_rgb(0xe0, 0xe3, 0xe7);
const MICROPHONE: ImageSource<'static> = ImageSource::Bytes {
    uri: std::borrow::Cow::Borrowed("bytes://wavectrl-icons/microphone.svg"),
    bytes: egui::load::Bytes::Static(include_bytes!("../../assets/icons/microphone.svg")),
};
const LABEL_WIDTH: f32 = 92.0;

// ---------------- say now ----------------

pub fn say_now(app: &mut App, ui: &mut Ui) {
    let state = &app.approach;
    let phrase = state.path(app).and_then(|path| state.phrase(&path));
    let mut is_said = false;
    let mut is_next = false;
    match (&phrase, state.followed()) {
        (Some(phrase), Some(inbound)) => {
            Frame::NONE.inner_margin(12).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = vec2(6.0, 10.0);
                // once said it fades: a bright phrase is one that waits
                let color = if state.is_said && state.other_phrase.is_none() { theme::WEAK } else { BRIGHT };
                ui.add(Label::new(RichText::new(format!("“{}”", phrase.text)).size(19.0).line_height(Some(26.6)).color(color)).wrap().selectable(false));
                ui.horizontal(|ui| {
                    is_said = said_button(ui);
                    is_next = dialog::button(ui, tr!("Next Phrase"), ButtonKind::Plain, true).clicked();
                    let miles = inbound.to_go_nm.round().max(0.0) as u32;
                    let distance = if inbound.is_lost() { tr!("Lost").to_string() } else if miles == 1 { tr!("1 mile from touchdown").to_string() } else { tr!("{count} miles from touchdown", count = miles) };
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.add(Label::new(RichText::new(distance).color(theme::WEAK)).truncate().selectable(false)));
                });
            });
        }
        (_, Some(inbound)) if inbound.is_lost() => message(ui, &tr!("No radar sees {callsign} any more", callsign = name_text(inbound))),
        (_, Some(inbound)) => message(ui, &tr!("{callsign} is not on final yet", callsign = name_text(inbound))),
        _ => message(ui, tr!("Nobody is on final")),
    }
    if let Some(session) = &app.session {
        for said in &state.log {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
            if !ui.is_rect_visible(rect) {
                continue;
            }
            if said.time_s == state.log[0].time_s {
                ui.painter().hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0_f32, theme::BORDER));
            }
            let time = fit_text(ui, pos2(rect.left() + 8.0, rect.center().y), &session.clock(said.time_s), body_font(), theme::WEAK, 80.0);
            fit_text(ui, pos2(time.right() + 8.0, rect.center().y), &said.text, body_font(), theme::TEXT, rect.right() - time.right() - 16.0);
        }
    }
    let state = &mut app.approach;
    if let Some(phrase) = phrase.filter(|_| is_said) {
        state.say(phrase.short);
    }
    if is_next {
        // through the phrases for quiet moments, then back to where the aircraft is
        let next = state.other_phrase.map_or(0, |shown| shown + 1);
        state.other_phrase = Some(next).filter(|&next| next < talkdown::OTHER_PHRASES);
    }
}

/// Casing's primary button, with a microphone.
fn said_button(ui: &mut Ui) -> bool {
    let galley = ui.painter().layout_no_wrap(tr!("Said").to_string(), body_font(), Color32::WHITE);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 45.0, 24.0), Sense::click());
    let fill = if response.is_pointer_button_down_on() {
        Color32::from_rgb(0x28, 0x4f, 0x80)
    } else if response.hovered() {
        Color32::from_rgb(0x34, 0x67, 0xa7)
    } else {
        Color32::from_rgb(0x2d, 0x5b, 0x94)
    };
    let line = if response.has_focus() { theme::FOCUS } else { Color32::from_rgb(0x3f, 0x74, 0xb6) };
    ui.painter().rect(rect, 3.0, fill, Stroke::new(1.0_f32, line), StrokeKind::Inside);
    ui::icons::paint(ui, MICROPHONE, pos2(rect.left() + 19.5, rect.center().y), 13.0, Color32::WHITE);
    ui.painter().galley(pos2(rect.left() + 33.0, rect.center().y - galley.size().y / 2.0), galley, Color32::WHITE);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr!("Said")));
    response.on_hover_text(tr!("Write in the list that it was said, with the time")).clicked()
}

// ---------------- sequence ----------------

pub fn sequence(app: &mut App, ui: &mut Ui) {
    let state = &app.approach;
    if state.sequence.is_empty() {
        message(ui, tr!("Nobody is coming to this runway"));
        return;
    }
    let miles = |nm: f64| tr!("{distance} NM", distance = i18n::format_decimal(nm.max(0.0), if nm < 20.0 { 1 } else { 0 }));
    let columns = [
        Column::left(tr!("Callsign"), 72.0),
        Column::left(tr!("Type"), 76.0),
        Column::right(tr!("To go"), 60.0),
        Column::right(tr!("Behind"), 62.0),
        Column::left(tr!("State"), 84.0),
    ];
    let rows: Vec<Vec<Cell>> = state
        .sequence
        .iter()
        .enumerate()
        .map(|(index, inbound)| {
            let progress = match inbound.progress {
                Progress::OnFinal if state.followed == Some(index) => tr!("Talkdown"),
                Progress::OnFinal => tr!("On final"),
                Progress::Overhead(leg) => leg_text(leg),
                Progress::Vectors => tr!("Vectors"),
                Progress::Expected => tr!("Expected"),
                Progress::Lost => tr!("Lost"),
            };
            let behind_color = if inbound.behind_nm.is_some_and(|gap_nm| gap_nm < state.wanted_nm(index)) { theme::WARN } else { theme::TEXT };
            // the other aircraft of a flight: its words go over the empty column of the type
            let [name, aircraft_type] = if inbound.companion.is_some() { [Cell::weak(name_text(inbound)), Cell::new("")] } else { [Cell::new(inbound.name.as_str()).strong(), Cell::new(inbound.aircraft_type.as_str())] };
            vec![
                name,
                aircraft_type,
                Cell::new(if inbound.is_lost() { String::new() } else { miles(inbound.to_go_nm) }),
                Cell::colored(inbound.behind_nm.map(miles).unwrap_or_default(), behind_color),
                if inbound.is_lost() { Cell::colored(progress, theme::WARN) } else { Cell::new(progress) },
            ]
        })
        .collect();
    let subject_of = |index: usize| state.sequence.get(index).map(|inbound| inbound.companion.as_ref().map_or(&inbound.subject, |companion| &companion.leader).clone());
    let menus: Vec<Option<RowMenu>> = state.sequence.iter().map(|inbound| RowMenu::of(app, inbound)).collect();
    let mut asked = None;
    let clicked = widgets::table_with_menus(ui, &columns, &rows, state.followed, |ui, index| {
        if let Some(choice) = menus[index].as_ref().and_then(|menu| menu.show(ui)) {
            asked = Some((index, choice));
        }
    });
    let clicked = clicked.and_then(subject_of);
    let asked = asked.and_then(|(index, choice)| Some((subject_of(index)?, choice)));
    match asked {
        Some((subject, Some(order))) => crate::work::give(app, &subject, order),
        Some((subject, None)) => super::select(app, subject),
        None => {}
    }
    if let Some(subject) = clicked {
        super::select(app, subject);
    }
}

/// What the right button offers for a line of the sequence. For the other aircraft of a flight, that of its leader.
struct RowMenu {
    approach: Approach,
    usual_side: BreakSide,
    /// The tower of the airfield and whether the flight is there already; none when the chart has none.
    tower: Option<(String, String, bool)>,
}

impl RowMenu {
    fn of(app: &App, inbound: &talkdown::Inbound) -> Option<RowMenu> {
        let subject = inbound.companion.as_ref().map_or(&inbound.subject, |companion| &companion.leader);
        let contact = app.session.as_ref()?.contact(subject)?;
        let airfield = app.chart.airfields.get(app.approach.airfield)?;
        // sectors are named after their airfield: "Kobuleti Tower"
        let tower = app.chart.sectors.iter().find(|sector| sector.name.starts_with(&airfield.name) && sector.name.ends_with("Tower"));
        let is_there = |code: &str| contact.work.transferred_to.as_deref() == Some(code);
        Some(RowMenu { approach: contact.approach(), usual_side: airfield.pattern.side, tower: tower.map(|tower| (tower.name.clone(), tower.code.clone(), is_there(&tower.code))) })
    }

    /// Some(None): the line is only selected.
    fn show(&self, ui: &mut Ui) -> Option<Option<Order>> {
        let mut chosen = None;
        if ui.button(tr!("Select")).clicked() {
            chosen = Some(None);
        }
        ui.separator();
        for approach in approaches(self.usual_side) {
            if ui.add_enabled(approach != self.approach, egui::Button::new(approach_text(approach)).selected(approach == self.approach)).clicked() {
                chosen = Some(Some(Order::Approach(approach)));
            }
        }
        if let Some((name, code, is_there)) = &self.tower {
            ui.separator();
            if ui.add_enabled(!is_there, egui::Button::new(tr!("Transfer to {sector}", sector = name))).clicked() {
                chosen = Some(Some(Order::Transfer(code.clone())));
            }
        }
        chosen
    }
}

/// The usual break first.
fn approaches(usual_side: BreakSide) -> [Approach; 3] {
    let other_side = if usual_side == BreakSide::Left { BreakSide::Right } else { BreakSide::Left };
    [Approach::Straight, Approach::Break(usual_side), Approach::Break(other_side)]
}

fn approach_text(approach: Approach) -> &'static str {
    match approach {
        Approach::Straight => tr!("Straight in"),
        Approach::Break(BreakSide::Left) => tr!("Overhead, break left"),
        Approach::Break(BreakSide::Right) => tr!("Overhead, break right"),
    }
}

// ---------------- settings ----------------

pub fn settings(app: &mut App, ui: &mut Ui) {
    let Some(path) = app.approach.path(app) else { return };
    let (glide_path_deg, decision_altitude_ft, wind) = (path.glide_path_deg, path.decision_altitude_ft, path.wind);
    let runways: Vec<String> = (0..app.chart.airfields.len()).map(|index| runway_name(app, index)).collect();
    let shown = runways.get(app.approach.airfield).cloned().unwrap_or_default();
    // how the flight that is talked to comes: only for one that is bound for this runway
    let contacts = app.session.as_ref().map(|session| session.contacts.as_slice()).unwrap_or_default();
    let contact = app.approach.followed().and_then(|inbound| contacts.iter().find(|contact| inbound.is_of(contact)));
    let coming = contact.filter(|contact| path.is_bound_here(contact)).map(|contact| (contact.subject(), contact.name(), contact.approach()));
    let usual_side = path.airfield.pattern.side;
    let ends: Vec<String> = if path.airfield.other_runways.is_empty() { Vec::new() } else { path.airfield.runway_ends().map(|(_, runway)| runway.name.clone()).collect() };
    let airfield_name = path.airfield.name.clone();
    let radar = app.session.as_ref().map(|session| (session.has_radar(&airfield_name), session.is_live()));
    let (mut chosen_end, mut wanted_radar) = (None, None);
    let settings = &mut app.approach.settings;
    let degrees = |deg: f64| format!("{}°", i18n::format_decimal(deg, 1));
    ui.add_space(5.0);

    let place = value_place(ui, tr!("Runway"));
    choice(ui, place, "runway", &shown, |ui| {
        ui.selectable_value(&mut settings.airfield, None, tr!("As the traffic comes"));
        for (index, runway) in runways.iter().enumerate() {
            ui.selectable_value(&mut settings.airfield, Some(index), runway.as_str());
        }
    });
    // a real airfield: each of its runways has two ends, and nobody said whether it has a radar
    if let Some(in_use) = ends.first() {
        let place = value_place(ui, tr!("In use"));
        choice(ui, place, "runway-end", in_use, |ui| {
            for end in &ends {
                if ui.selectable_label(end == in_use, end.as_str()).clicked() {
                    chosen_end = Some(end.clone());
                }
            }
        });
        if let Some((has_radar, is_live)) = radar {
            let place = value_place(ui, tr!("Radar"));
            let words = |has_radar: bool| if has_radar { tr!("Approach radar, 60 NM") } else { tr!("None known") };
            if is_live {
                fit_text(ui, place.left_center(), words(has_radar), body_font(), theme::TEXT, place.width());
            } else {
                choice(ui, place, "airfield-radar", words(has_radar), |ui| {
                    for possible in [false, true] {
                        let response = ui.selectable_label(possible == has_radar, words(possible));
                        if response.on_hover_text(tr!("A recording does not say which airfields have a radar. The one you add here sees as our model does; the recording is then opened again.")).clicked() {
                            wanted_radar = Some(possible);
                        }
                    }
                });
            }
        }
    }
    if let Some(typed) = field(ui, tr!("Glide path"), degrees(glide_path_deg)) {
        settings.glide_path_deg = Some(typed[0].clamp(1.5, 10.0));
    }
    if let Some(typed) = field(ui, tr!("Decision"), tr!("{height} ft", height = format!("{decision_altitude_ft:.0}"))) {
        settings.decision_altitude_ft = Some(typed[0].clamp(0.0, 15_000.0));
    }
    if let Some(typed) = field(ui, tr!("Limits"), format!("{}, {}", degrees(settings.glide_limit_deg), degrees(settings.course_limit_deg))) {
        settings.glide_limit_deg = typed[0].clamp(0.1, 1.4);
        if let Some(course_limit_deg) = typed.get(1) {
            settings.course_limit_deg = course_limit_deg.clamp(0.5, 10.0);
        }
    }
    if let Some(typed) = field(ui, tr!("Spacing"), tr!("{distance} NM", distance = short_decimal(settings.spacing_nm))) {
        settings.spacing_nm = typed[0].clamp(1.0, 20.0);
    }
    let place = value_place(ui, tr!("Wind"));
    let wind = match wind {
        Some(wind) => tr!("{direction} at {speed} kt", direction = format!("{:03.0}", wind.from_deg), speed = format!("{:.0}", wind.speed_kt)),
        None => tr!("not given").to_string(),
    };
    fit_text(ui, place.left_center(), &wind, body_font(), theme::TEXT, place.width());
    let place = value_place(ui, tr!("Follows"));
    let follows = |follows: Follows| match follows {
        Follows::Selected => tr!("Selected aircraft"),
        Follows::First => tr!("The first to land"),
    };
    choice(ui, place, "follows", follows(settings.follows), |ui| {
        for possible in [Follows::Selected, Follows::First] {
            ui.selectable_value(&mut settings.follows, possible, follows(possible));
        }
    });
    let place = value_place(ui, tr!("Words"));
    let words = |phraseology: Phraseology| match phraseology {
        Phraseology::American => tr!("American"),
        Phraseology::Icao => tr!("ICAO"),
    };
    choice(ui, place, "words", words(settings.phraseology), |ui| {
        for possible in [Phraseology::American, Phraseology::Icao] {
            ui.selectable_value(&mut settings.phraseology, possible, words(possible));
        }
    });
    if let (Some(end), Some(session)) = (chosen_end, &mut app.session) {
        // those typed were for the other one
        (settings.glide_path_deg, settings.decision_altitude_ft) = (None, None);
        session.use_runway(app.approach.airfield, &end);
    }
    if let Some(is_there) = wanted_radar {
        let ctx = ui.ctx().clone();
        app.declare_radar(&ctx, &airfield_name, is_there);
    }
    if let Some((subject, name, approach)) = coming {
        let place = value_place(ui, &name);
        let mut chosen = approach;
        choice(ui, place, "approach", approach_text(approach), |ui| {
            for possible in approaches(usual_side) {
                ui.selectable_value(&mut chosen, possible, approach_text(possible));
            }
        });
        if chosen != approach {
            crate::work::give(app, &subject, Order::Approach(chosen));
        }
    }
    ui.add_space(3.0);
}

/// Writes the name of a setting; returns the place of its value.
fn value_place(ui: &mut Ui, name: &str) -> Rect {
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 29.0), Sense::hover());
    fit_text(ui, pos2(row.left() + 8.0, row.center().y), name, body_font(), theme::WEAK, LABEL_WIDTH);
    Rect::from_min_max(pos2(row.left() + 16.0 + LABEL_WIDTH, row.top() + 2.0), pos2(row.right() - 8.0, row.top() + 26.0))
}

/// A list to choose from, drawn as the fields.
fn choice(ui: &mut Ui, place: Rect, id: &str, shown: &str, list: impl FnOnce(&mut Ui)) {
    let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(place).layout(Layout::left_to_right(Align::Center)));
    let ui = &mut child;
    ui.spacing_mut().interact_size.y = place.height();
    ui.spacing_mut().button_padding = vec2(7.0, 2.0);
    let widgets = &mut ui.visuals_mut().widgets;
    widgets.inactive.weak_bg_fill = FIELD;
    widgets.inactive.bg_stroke = Stroke::new(1.0_f32, FIELD_LINE);
    widgets.inactive.fg_stroke = Stroke::new(1.0_f32, FIELD_TEXT);
    let chevron = |ui: &Ui, rect: Rect, _: &egui::style::WidgetVisuals, _: bool| ui::icons::paint(ui, ui::icons::icon!("chevron-down"), rect.center(), 12.0, theme::WEAK);
    egui::ComboBox::from_id_salt(id).width(place.width()).truncate().icon(chevron).selected_text(shown).show_ui(ui, list);
}

/// A value to type over. Returns the numbers that were typed, at least one, once they are sent.
fn field(ui: &mut Ui, name: &'static str, shown: String) -> Option<Vec<f64>> {
    let place = value_place(ui, name);
    let id = egui::Id::new(("approach-setting", name));
    // what is being typed; between two times, what is set
    let mut text = ui.data(|data| data.get_temp::<String>(id)).unwrap_or(shown);
    let inner = place.shrink2(vec2(7.0, 3.0));
    ui.painter().rect(place, 2.0, FIELD, Stroke::new(1.0_f32, FIELD_LINE), StrokeKind::Inside);
    let mut child = ui.new_child(UiBuilder::new().id_salt(name).max_rect(inner).layout(Layout::left_to_right(Align::Center)));
    let response = child.add(TextEdit::singleline(&mut text).id(id).frame(Frame::NONE).font(body_font()).text_color(FIELD_TEXT).desired_width(inner.width()).vertical_align(Align::Center));
    if response.has_focus() {
        ui.painter().rect_stroke(place, 2.0, Stroke::new(1.0_f32, theme::FOCUS), StrokeKind::Inside);
        ui.data_mut(|data| data.insert_temp(id, text));
        return None;
    }
    if !response.lost_focus() {
        return None;
    }
    ui.data_mut(|data| data.remove::<String>(id));
    let is_given_up = ui.input(|input| input.key_pressed(egui::Key::Escape));
    Some(numbers(&text)).filter(|typed| !typed.is_empty() && !is_given_up)
}

/// The numbers of "0.5°, 2.5°", also with decimal commas.
fn numbers(text: &str) -> Vec<f64> {
    let words = text.split(|character: char| character.is_whitespace() || character == '°' || character == ';');
    words.filter_map(|word| word.trim_matches(|character: char| !character.is_ascii_digit()).replace(',', ".").parse().ok()).collect()
}

// ---------------- broken off ----------------

pub fn broken_off(app: &mut App, ui: &mut Ui) {
    let Some(path) = app.approach.path(app) else { return };
    let altitude = i18n::group_digits(path.missed_approach_ft as i64);
    let heading = format!("{:03}", talkdown::whole_heading(path.course_deg()));
    let point = &path.airfield.code;
    let words = match app.chart.sector(app.own_sector()) {
        Some(sector) if talkdown::is_sector_on_the_left(path.airfield, sector) => tr!(
            "Climb to {altitude} ft on heading {heading}, then left to {point}. {sector} takes the aircraft back on {frequency}.",
            altitude = altitude,
            heading = heading,
            point = point,
            sector = sector.name,
            frequency = sector.frequency
        ),
        Some(sector) => tr!(
            "Climb to {altitude} ft on heading {heading}, then right to {point}. {sector} takes the aircraft back on {frequency}.",
            altitude = altitude,
            heading = heading,
            point = point,
            sector = sector.name,
            frequency = sector.frequency
        ),
        None => tr!("Climb to {altitude} ft on heading {heading}, then back to {point}.", altitude = altitude, heading = heading, point = point),
    };
    Frame::NONE.inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(Label::new(RichText::new(words).line_height(Some(18.0)).color(theme::TEXT)).wrap().selectable(false));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_is_typed_over_a_setting() {
        assert_eq!(numbers("0.5°, 2.5°"), [0.5, 2.5]);
        assert_eq!(numbers("0,5°, 2,5°"), [0.5, 2.5]);
        assert_eq!(numbers("245 ft"), [245.0]);
        assert_eq!(numbers("3"), [3.0]);
        assert!(numbers("as published").is_empty());
    }
}
