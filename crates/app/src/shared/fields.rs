//! What pilots are told of an airfield, written once for everybody: runway in use, wind, pressure, letter, a word.

use super::ask;
use crate::app::App;
use crate::connect::field;
use crate::control::draw;
use egui::{Key, Margin, RichText, Ui};
use i18n::tr;
use picture::exercise::Weather;
use together::{Ask, Field};
use ui::dialog::{self, ButtonKind, DialogHeader};

#[derive(Default)]
pub struct State {
    open: Option<Form>,
}

struct Form {
    airfield: String,
    runway: String,
    wind: String,
    pressure: String,
    letter: String,
    note: String,
    is_new: bool,
}

/// "110/08" or "110 8"; none when it is no wind.
fn read_wind(typed: &str) -> Option<(u16, u16)> {
    let mut numbers = typed.split(|letter: char| !letter.is_ascii_digit()).filter(|part| !part.is_empty()).map(str::parse::<u16>);
    let (from, speed) = (numbers.next()?.ok()?, numbers.next()?.ok()?);
    (from <= 360 && speed < 200 && numbers.next().is_none()).then_some((from, speed))
}

/// "1013" hectopascals, or "29.92" and "2992" inches of mercury.
fn read_pressure(typed: &str) -> Option<u16> {
    let typed = typed.trim().trim_start_matches(['Q', 'q', 'A', 'a']).replace(',', ".");
    let value = typed.parse::<f64>().ok()?;
    let inches = |inches: f64| (inches * 33.8639).round() as u16;
    match value {
        25.0..=32.0 => Some(inches(value)),
        2500.0..=3200.0 => Some(inches(value / 100.0)),
        850.0..=1085.0 => Some(value.round() as u16),
        _ => None,
    }
}

impl Form {
    fn of(app: &App, airfield: &str) -> Form {
        let known = super::view(app).and_then(|shared| shared.room.fields.iter().find(|field| field.weather.airfield == airfield).cloned()).unwrap_or_default();
        let runway = if known.runway.is_empty() { app.chart.airfields.iter().find(|other| other.name == airfield).map(|other| other.runway.name.clone()).unwrap_or_default() } else { known.runway };
        let weather = &known.weather;
        Form {
            airfield: airfield.to_string(),
            runway,
            wind: if weather.qnh_hpa == 0 { String::new() } else { format!("{:03}/{:02}", weather.wind_from_deg, weather.wind_kt) },
            pressure: if weather.qnh_hpa == 0 { String::new() } else { weather.qnh_hpa.to_string() },
            letter: weather.letter.clone(),
            note: weather.note.clone(),
            is_new: true,
        }
    }

    /// None while something typed is wrong.
    fn field(&self) -> Option<Field> {
        let (wind_from_deg, wind_kt) = if self.wind.trim().is_empty() { (0, 0) } else { read_wind(&self.wind)? };
        let qnh_hpa = read_pressure(&self.pressure)?;
        let letter = self.letter.trim().to_uppercase().chars().take(1).collect();
        let weather = Weather { airfield: self.airfield.clone(), wind_from_deg, wind_kt, qnh_hpa, is_new: false, letter, note: self.note.trim().to_string() };
        Some(Field { weather, runway: self.runway.clone(), by: String::new() })
    }
}

/// Opens the card of this airfield; none: that of the position one holds.
pub fn open(app: &mut App, airfield: Option<&str>) {
    let own = super::view(app).and_then(|shared| shared.room.position(shared.own()?)).map(|position| position.airfield.clone()).filter(|name| !name.is_empty());
    let first = || app.chart.airfields.first().map(|airfield| airfield.name.clone());
    if let Some(airfield) = airfield.map(str::to_string).or(own).or_else(first) {
        app.shared.fields.open = Some(Form::of(app, &airfield));
    }
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut form) = app.shared.fields.open.take() else { return };
    if super::view(app).is_none() {
        return;
    }
    let has_list = egui::Popup::is_any_open(ctx);
    let (mut other, mut is_done) = (None, false);
    let (asked, x_clicked) = dialog::modal(ctx, "airfield", 420.0, DialogHeader::new(tr!("Airfield")), |ui| {
        dialog::body(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            let place = field(ui, tr!("Airfield"));
            ui.put(place, |ui: &mut Ui| {
                egui::ComboBox::from_id_salt("which-airfield").width(place.width()).selected_text(form.airfield.as_str()).show_ui(ui, |ui| {
                    for airfield in &app.chart.airfields {
                        if ui.selectable_label(airfield.name == form.airfield, &airfield.name).clicked() {
                            other = Some(airfield.name.clone());
                        }
                    }
                }).response
            });
            if let Some(airfield) = app.chart.airfields.iter().find(|airfield| airfield.name == form.airfield) {
                let place = field(ui, tr!("Runway in use"));
                let mut line = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::left_to_right(egui::Align::Center)));
                line.spacing_mut().item_spacing.x = 4.0;
                let mut ends: Vec<&str> = airfield.runway_ends().map(|(_, runway)| runway.name.as_str()).collect();
                ends.sort();
                for end in ends {
                    if draw::button(&mut line, end, if end == form.runway { draw::ButtonKind::Primary } else { draw::ButtonKind::Plain }, 60.0).clicked() {
                        form.runway = end.to_string();
                    }
                }
            }
            let is_new = std::mem::take(&mut form.is_new);
            let is_wind_wrong = !form.wind.trim().is_empty() && read_wind(&form.wind).is_none();
            let is_pressure_wrong = !form.pressure.trim().is_empty() && read_pressure(&form.pressure).is_none();
            let texts = [
                (tr!("Wind"), &mut form.wind, "110/08", is_wind_wrong),
                (tr!("Pressure"), &mut form.pressure, "1013, 29.92", is_pressure_wrong),
                (tr!("Information"), &mut form.letter, "C", false),
                (tr!("Note"), &mut form.note, tr!("Closed until 10:30…"), false),
            ];
            for (index, (name, text, hint, is_wrong)) in texts.into_iter().enumerate() {
                let place = field(ui, name);
                let response = ui.put(place, egui::TextEdit::singleline(text).id_salt(name).hint_text(hint).margin(Margin::symmetric(7, 4)).desired_width(place.width()));
                if is_wrong && !response.has_focus() {
                    dialog::mark_invalid(ui, &response);
                }
                if index == 0 && is_new {
                    response.request_focus();
                }
                is_done |= response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            }
            ui.label(RichText::new(tr!("Everybody sees it at once, and is asked to read it.")).color(ui::theme::WEAK));
        });
        let is_ready = form.field().is_some();
        dialog::footer(ui, |ui| {
            let is_cancelled = dialog::button(ui, tr!("Cancel"), ButtonKind::Plain, true).clicked();
            let is_written = dialog::button(ui, tr!("Tell Everybody"), ButtonKind::Primary, is_ready).clicked() || is_done && is_ready;
            (is_cancelled, is_written)
        })
    });
    let (is_cancelled, is_written) = asked;
    if is_written {
        if let Some(field) = form.field() {
            ask(app, Ask::Field(field));
        }
        return;
    }
    if is_cancelled || x_clicked || ctx.input(|input| input.key_pressed(Key::Escape)) && !has_list {
        return;
    }
    app.shared.fields.open = Some(other.map_or(form, |airfield| Form::of(app, &airfield)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winds_and_pressures_are_read_as_they_are_said() {
        assert_eq!([read_wind("110/08"), read_wind(" 40 8 "), read_wind("400/10"), read_wind("110"), read_wind("")], [Some((110, 8)), Some((40, 8)), None, None, None]);
        assert_eq!([read_pressure("1013"), read_pressure("29.92"), read_pressure("2992"), read_pressure("Q1014"), read_pressure("29,92"), read_pressure("12"), read_pressure("high")], [Some(1013), Some(1013), Some(1013), Some(1014), Some(1013), None, None]);
    }
}
