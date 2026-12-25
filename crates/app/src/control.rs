//! Control: the working view, and what its panels and windows remember.

pub mod controllers;
pub mod coordination;
pub mod draw;
pub mod flight;
pub mod floating;
pub mod playback;
pub mod radars;
pub mod radio;

use crate::app::App;
use crate::session::Session;
use egui::Ui;
use floating::Floating;
use picture::{Contact, Subject};
use radio::{PractiseRadio, Radio};

#[derive(Default)]
pub struct State {
    pub floating: Floating,
    /// None until a recording is open.
    radio: Option<Box<dyn Radio>>,
}

impl State {
    /// The flight that speaks on the radio now.
    pub fn speaking(&self, session: &Session) -> Option<&Subject> {
        self.radio.as_ref()?.speaking(session.time_s())
    }

    /// Start and end, in seconds, of every call of the recording.
    pub fn radio_calls(&self, _session: &Session) -> Vec<(f64, f64)> {
        self.radio.as_ref().map(|radio| radio.calls()).unwrap_or_default()
    }

    /// Lets the pilots answer to the orders given since the last frame.
    pub fn follow(&mut self, session: &Session) {
        if let Some(radio) = &mut self.radio {
            radio.follow(session.board.all());
        }
    }
}

/// A recording was just opened.
pub fn opened(app: &mut App) {
    app.selected = None;
    app.control.floating.forget();
    app.control.radio = app.session.as_ref().map(|session| Box::new(PractiseRadio::new(&session.exercise, &app.chart, session.duration_s)) as Box<dyn Radio>);
}

/// As `Session::contact`, without building the subject of every contact: it is asked at each frame.
pub fn find_contact<'a>(contacts: &'a [Contact], subject: &Subject) -> Option<&'a Contact> {
    contacts.iter().find(|contact| match (subject, &contact.plan) {
        (Subject::Callsign(callsign), Some(plan)) => plan.callsign == *callsign,
        (Subject::Track(number), None) => contact.track.number == *number,
        _ => false,
    })
}

/// Name of a sector by its code; the code itself when the chart does not know it.
pub fn sector_name<'a>(chart: &'a picture::Chart, code: &'a str) -> &'a str {
    chart.sector(code).map_or(code, |sector| sector.name.as_str())
}

/// "2 aircraft".
pub fn aircraft_text(count: usize) -> String {
    if count == 1 { i18n::tr!("1 aircraft").to_string() } else { i18n::tr!("{count} aircraft", count = count) }
}

/// Everything between the information bar and the status bar.
pub fn show(app: &mut App, ui: &mut Ui) {
    crate::bars::tool_palette(app, ui);
    if !app.panels_hidden {
        ui::panels::docks(app, ui, "Control");
    }
    crate::work::command_line(app, ui);
    // before the scope, whose labels avoid them; they are in layers above it, so they are drawn over it and take the mouse first
    floating::show(app, ui.ctx(), ui.available_rect_before_wrap());
    let (response, click) = crate::scope_area::show(app, ui, None, |_, _| {}, crate::work::draw_tools);
    crate::work::follow(app, ui, &response, click);
}
