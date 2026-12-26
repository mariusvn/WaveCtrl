//! The docked panels: which module draws each one, and which have nothing to say.

use crate::app::App;
use crate::control::{controllers, coordination, flight, radars, radio, sectors};
use crate::mode::Panel;
use crate::{approach, coverage, debrief, inspector};
use egui::Ui;
use i18n::tr;
use ui::panels::{Dock, PanelHost, PanelId, Panels};

/// Whether this panel can say anything of what is open. A DCS recording has no radio, no neighbour and no flight plan: a panel that would
/// only repeat it leaves its room to the others.
pub fn has_something(app: &App, panel: Panel) -> bool {
    use Panel::*;
    if let Some(slot) = panel.plugin_slot() {
        return app.plugins.has(slot);
    }
    // each would only say that nothing is open: the scope says it once
    let Some(session) = &app.session else { return matches!(panel, Sectors | Answers) };
    let is_shared = session.shared.is_some();
    match panel {
        Radio => !session.exercise.channels.is_empty() || session.is_live() || app.control.srs.is_connected(),
        Messages => is_shared,
        Areas => session.shared.as_ref().is_some_and(|shared| !shared.room.areas.is_empty()),
        Controllers | Coordination if is_shared => true,
        Controllers => !session.exercise.controllers.is_empty() || !session.exercise.messages.is_empty(),
        // only a flight plan is discussed with a neighbour
        Coordination => !session.plans.is_empty() && !app.chart.sectors.is_empty(),
        ChosenPoint | RadarDetails | LineOfSight => !session.picture().radars.is_empty(),
        SayNow | Sequence | ApproachSettings | BrokenOff | Spacing => !app.chart.airfields.is_empty(),
        InspectedRadar => !session.picture().radars.is_empty(),
        AircraftInRange => inspector::lists_aircraft(app),
        // the strength of one aircraft is the truth: of a recording alone
        EchoStrength | TurnAfterTurn => inspector::studies_aircraft(app) && !session.is_live(),
        Measures => inspector::studies_aircraft(app),
        // until DCS is asked
        Check => false,
        _ => true,
    }
}

/// Casing draws the columns and the bottom band at once, and every open panel. Here only those of the docks one asks for, and that have
/// something to say: the others count as closed meanwhile.
pub fn docks_where(app: &mut App, ui: &mut Ui, arrangement: &str, is_drawn: impl Fn(Dock) -> bool) {
    let has_something: Vec<bool> = Panel::ALL.into_iter().map(|panel| has_something(app, panel)).collect();
    let panels = app.panels();
    let set_aside: Vec<PanelId> = (0..Panel::ALL.len()).filter(|&panel| panels.state(panel).open && !(has_something[panel] && is_drawn(panels.state(panel).dock))).collect();
    for &panel in &set_aside {
        panels.state_mut(panel).open = false;
    }
    ui::panels::docks(app, ui, arrangement);
    let panels = app.panels();
    for panel in set_aside {
        panels.state_mut(panel).open = true;
    }
}

pub fn docks(app: &mut App, ui: &mut Ui, arrangement: &str) {
    docks_where(app, ui, arrangement, |_| true);
}

impl PanelHost for App {
    fn panels(&mut self) -> &mut Panels {
        App::panels(self)
    }
    fn panel_title(&self, panel: PanelId) -> &'static str {
        let panel = Panel::ALL[panel];
        panel.plugin_slot().map_or_else(|| panel.title(), |slot| self.plugins.title(slot))
    }
    fn panel_note(&self, panel: PanelId) -> String {
        use Panel::*;
        let panel = Panel::ALL[panel];
        match panel {
            Flight | Plugin1 | Plugin2 | Plugin3 | Plugin4 => String::new(),
            Radio => radio::note(self),
            Messages => match crate::shared::messages::unread_count(self) {
                0 => String::new(),
                count => tr!("{count} new", count = count),
            },
            Areas => crate::shared::areas::note(self),
            Controllers if crate::shared::view(self).is_some() => crate::shared::people::note(self),
            Coordination => coordination::note(self),
            Radars => radars::note(self),
            Controllers => controllers::note(self),
            Sectors => sectors::note(self),
            Detection | CoverageRadars | ChosenPoint | RadarDetails | Answers | LineOfSight => coverage::panel_note(self, panel),
            SayNow | Sequence | ApproachSettings | BrokenOff | Spacing => approach::panel_note(self, panel),
            Unseen | Why | Check | Done | Timeline => debrief::panel_note(self, panel),
            InspectedRadar | EchoStrength | TurnAfterTurn | Measures | AircraftInRange => inspector::panel_note(self, panel),
        }
    }
    fn panel_body(&mut self, ui: &mut Ui, panel: PanelId) {
        use Panel::*;
        let panel = Panel::ALL[panel];
        match panel {
            Flight => flight::panel(self, ui),
            Plugin1 | Plugin2 | Plugin3 | Plugin4 => crate::plugins::panel(self, ui, panel.plugin_slot().unwrap_or_default()),
            Radio => radio::panel(self, ui),
            Coordination if crate::shared::view(self).is_some() => crate::shared::coordination::panel(self, ui),
            Controllers if crate::shared::view(self).is_some() => crate::shared::people::panel(self, ui),
            Messages => crate::shared::messages::panel(self, ui),
            Areas => crate::shared::areas::panel(self, ui),
            Coordination => coordination::panel(self, ui),
            Radars => radars::panel(self, ui),
            Controllers => controllers::panel(self, ui),
            Sectors => sectors::panel(self, ui),
            Detection | CoverageRadars | ChosenPoint | RadarDetails | Answers | LineOfSight => coverage::panel(self, ui, panel),
            SayNow | Sequence | ApproachSettings | BrokenOff | Spacing => approach::panel(self, ui, panel),
            Unseen | Why | Check | Done | Timeline => debrief::panel(self, ui, panel),
            InspectedRadar | EchoStrength | TurnAfterTurn | Measures | AircraftInRange => inspector::panel(self, ui, panel),
        }
    }
    fn panel_footer(&mut self, ui: &mut Ui, panel: PanelId) {
        if panel == Panel::Messages as usize {
            crate::shared::messages::footer(self, ui);
        }
    }
    fn panel_footer_height(&self, panel: PanelId) -> f32 {
        if panel == Panel::Messages as usize { crate::shared::messages::FOOTER_HEIGHT } else { 0.0 }
    }
}
