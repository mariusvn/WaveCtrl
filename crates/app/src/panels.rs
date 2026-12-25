//! The docked panels: which module draws each one.

use crate::app::App;
use crate::control::{controllers, coordination, flight, radars, radio};
use crate::mode::Panel;
use crate::{approach, coverage, debrief};
use egui::Ui;
use ui::panels::{PanelHost, PanelId, Panels};

impl PanelHost for App {
    fn panels(&mut self) -> &mut Panels {
        App::panels(self)
    }
    fn panel_title(&self, panel: PanelId) -> &'static str {
        Panel::ALL[panel].title()
    }
    fn panel_note(&self, panel: PanelId) -> String {
        use Panel::*;
        let panel = Panel::ALL[panel];
        match panel {
            Flight => String::new(),
            Radio => radio::note(self),
            Coordination => coordination::note(self),
            Radars => radars::note(self),
            Controllers => controllers::note(self),
            Detection | CoverageRadars | ChosenPoint | RadarDetails | Answers | LineOfSight => coverage::panel_note(self, panel),
            SayNow | Sequence | ApproachSettings | BrokenOff | Spacing => approach::panel_note(self, panel),
            Unseen | Why | Check | Done | Timeline => debrief::panel_note(self, panel),
        }
    }
    fn panel_body(&mut self, ui: &mut Ui, panel: PanelId) {
        use Panel::*;
        let panel = Panel::ALL[panel];
        match panel {
            Flight => flight::panel(self, ui),
            Radio => radio::panel(self, ui),
            Coordination => coordination::panel(self, ui),
            Radars => radars::panel(self, ui),
            Controllers => controllers::panel(self, ui),
            Detection | CoverageRadars | ChosenPoint | RadarDetails | Answers | LineOfSight => coverage::panel(self, ui, panel),
            SayNow | Sequence | ApproachSettings | BrokenOff | Spacing => approach::panel(self, ui, panel),
            Unseen | Why | Check | Done | Timeline => debrief::panel(self, ui, panel),
        }
    }
}
