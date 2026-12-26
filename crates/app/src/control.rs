//! Control: the working view, and what its panels and windows remember.

pub mod alerts;
pub mod controllers;
pub mod coordination;
pub mod dcs_towers;
pub mod draw;
pub mod flight;
pub mod floating;
pub mod playback;
pub mod radars;
pub mod radio;
pub mod sectors;
pub mod srs_radio;

use alerts::Alerts;
use crate::app::App;
use crate::session::Session;
use egui::Ui;
use floating::Floating;
use picture::{Contact, Subject};
use radio::{PractiseRadio, Radio};

#[derive(Default)]
pub struct State {
    pub floating: Floating,
    pub alerts: Alerts,
    /// The flight under the mouse in a panel or a window: the scope shows it as if the mouse were on it, then forgets it.
    pub hovered_in_list: Option<Subject>,
    /// None until a recording is open.
    practice: Option<PractiseRadio>,
    /// The real one, which goes first.
    pub srs: srs_radio::State,
    /// The row that one holds to speak was drawn in this frame.
    is_talk_row_shown: bool,
}

impl State {
    /// The flight that speaks on the radio now.
    pub fn speaking(&self, session: &Session) -> Option<&Subject> {
        self.radio()?.speaking(session.time_s())
    }

    fn radio(&self) -> Option<&dyn Radio> {
        self.srs.radio().or(self.practice.as_ref().map(|radio| radio as &dyn Radio))
    }

    fn radio_mut(&mut self) -> Option<&mut dyn Radio> {
        self.srs.radio_mut().or(self.practice.as_mut().map(|radio| radio as &mut dyn Radio))
    }

    /// Start and end, in seconds, of every call of the recording.
    pub fn radio_calls(&self, _session: &Session) -> Vec<(f64, f64)> {
        self.radio().map(|radio| radio.calls()).unwrap_or_default()
    }

    /// Lets the pilots answer to the orders given since the last frame, and keeps the alerts. Whatever the view, at each frame.
    pub fn follow(&mut self, session: &Session, of_plugins: &alerts::OfPlugins) {
        self.alerts.follow(session, of_plugins);
        let was_talk_row_shown = std::mem::take(&mut self.is_talk_row_shown);
        if let Some(radio) = self.radio_mut() {
            radio.follow(session.board.all());
            // the panel was hidden while the row was held: nobody would ever release it
            if !was_talk_row_shown {
                radio.hold_to_talk(false);
            }
        }
    }
}

/// A recording was just opened, or closed: nothing of the former one stays.
pub fn opened(app: &mut App) {
    (app.selected, app.hovered) = (None, None);
    app.traffic = scope::traffic::Traffic::default();
    app.control.floating.forget();
    if let Some(session) = &app.session {
        // without any time of entry nobody will ever be in it
        app.control.floating.let_inbound(session.plans.iter().any(|plan| plan.entry_time_s.is_some()));
    }
    app.approach.forget();
    app.control.alerts = Alerts::default();
    app.work.forget();
    app.control.srs.session_opened();
    app.control.practice = app.session.as_ref().map(|session| PractiseRadio::new(&session.exercise, &app.chart, session.duration_s));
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
    app.control.hovered_in_list = None;
    crate::bars::tool_palette(app, ui);
    if !app.panels_hidden {
        crate::panels::docks(app, ui, "Control");
    }
    crate::work::command_line(app, ui);
    // before the scope, whose labels avoid them; they are in layers above it, so they are drawn over it and take the mouse first
    floating::show(app, ui.ctx(), ui.available_rect_before_wrap());
    crate::shared::notices(app, ui.ctx(), ui.available_rect_before_wrap());
    app.polar_layers = crate::raw_video::layer(app, ui.ctx()).into_iter().collect();
    let (response, click) = crate::scope_area::show(app, ui, None, |app, canvas| {
        crate::approach::draw_pattern(app, canvas);
        crate::plugins::on_scope::draw(app, canvas);
    }, crate::work::draw_tools);
    crate::work::follow(app, ui, &response, click);
}
