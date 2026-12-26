//! The five views of the window, one tab each, the inspector that opens from them, and the panels of each one.

use i18n::tr;
use ui::panels::{Dock, PanelState, Panels};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Control,
    Labels,
    Coverage,
    Approach,
    Debrief,
    /// No tab: opened for one radar, then left for the view one came from.
    Inspector,
}

impl Mode {
    pub const TABS: [Mode; 5] = [Mode::Control, Mode::Labels, Mode::Coverage, Mode::Approach, Mode::Debrief];
    pub const ALL: [Mode; 6] = [Mode::Control, Mode::Labels, Mode::Coverage, Mode::Approach, Mode::Debrief, Mode::Inspector];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Control => tr!("Control"),
            Mode::Labels => tr!("Labels"),
            Mode::Coverage => tr!("Coverage"),
            Mode::Approach => tr!("Approach"),
            Mode::Debrief => tr!("Debrief"),
            Mode::Inspector => tr!("Inspector"),
        }
    }

    /// Widths of the right and left columns and height of the bottom band, as in the mock-ups.
    fn sizes(self) -> [f32; 3] {
        match self {
            Mode::Control => [320.0, 250.0, 200.0],
            Mode::Labels => [400.0, 250.0, 200.0],
            Mode::Coverage => [380.0, 250.0, 221.0],
            Mode::Approach => [344.0, 250.0, 193.0],
            Mode::Debrief => [380.0, 250.0, 172.0],
            Mode::Inspector => [380.0, 250.0, 200.0],
        }
    }

    /// Which panels it opens, where, and their greatest height.
    fn place(self, panel: Panel) -> Option<(Dock, f32)> {
        use Panel::*;
        let in_column = |height| Some((Dock::Right, height));
        match (self, panel) {
            (Mode::Control, Flight) => in_column(340.0),
            (Mode::Control | Mode::Approach, Radio) => in_column(240.0),
            (Mode::Control, Coordination) => in_column(200.0),
            (Mode::Control, Radars) => in_column(200.0),
            (Mode::Control, Controllers) => in_column(240.0),
            (Mode::Control, Sectors) => in_column(260.0),
            (Mode::Control, Messages) => in_column(180.0),
            (Mode::Control, Areas) => in_column(230.0),
            // a screen is as high as it is wide, or so
            (Mode::Control | Mode::Approach, Plugin1 | Plugin2 | Plugin3 | Plugin4) => in_column(360.0),
            (Mode::Coverage, Detection) => in_column(130.0),
            (Mode::Coverage, CoverageRadars) => in_column(200.0),
            (Mode::Coverage, ChosenPoint) => in_column(170.0),
            (Mode::Coverage, RadarDetails) => in_column(180.0),
            (Mode::Coverage, Answers) => in_column(180.0),
            (Mode::Coverage, LineOfSight) => Some((Dock::Bottom, 221.0)),
            (Mode::Approach, Sequence) => in_column(180.0),
            (Mode::Approach, ApproachSettings) => in_column(270.0),
            (Mode::Approach, BrokenOff) => in_column(100.0),
            (Mode::Approach, Spacing) => Some((Dock::Bottom, 193.0)),
            (Mode::Debrief, Unseen) => in_column(170.0),
            (Mode::Debrief, Why) => in_column(360.0),
            (Mode::Debrief, Check) => in_column(130.0),
            (Mode::Debrief, Done) => in_column(400.0),
            (Mode::Debrief, Timeline) => Some((Dock::Bottom, 172.0)),
            (Mode::Inspector, InspectedRadar) => in_column(190.0),
            (Mode::Inspector, AircraftInRange) => in_column(600.0),
            (Mode::Inspector, EchoStrength) => in_column(290.0),
            (Mode::Inspector, TurnAfterTurn) => in_column(110.0),
            (Mode::Inspector, Measures) => in_column(170.0),
            _ => None,
        }
    }

    /// Whether this panel is one of its own.
    pub fn has_panel(self, panel: Panel) -> bool {
        self.place(panel).is_some()
    }

    /// As they were saved, but for those that are no longer in this view.
    pub fn restore(self, panels: &mut Panels, setting: &str) {
        panels.restore(setting);
        for panel in Panel::ALL.into_iter().filter(|&panel| !self.has_panel(panel)) {
            panels.state_mut(panel as usize).open = false;
        }
    }

    pub fn panels(self) -> Panels {
        let state = |&panel: &Panel| match self.place(panel) {
            Some((dock, height)) => PanelState::new(true, dock, height),
            None => PanelState::new(false, Dock::Right, 200.0),
        };
        Panels::new(Panel::ALL.iter().map(state).collect(), self.sizes())
    }
}

/// `panel as usize` is its `PanelId`, also in the saved settings: new panels go at the end.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Panel {
    // Control
    Flight,
    /// In no view since the owner took it out: the phrases of a precision approach. Its number stays, for the saved settings.
    SayNow,
    Sequence,
    Radio,
    Coordination,
    Radars,
    Controllers,
    // Coverage
    Detection,
    CoverageRadars,
    ChosenPoint,
    RadarDetails,
    Answers,
    LineOfSight,
    // Approach
    ApproachSettings,
    BrokenOff,
    Spacing,
    // Debrief
    Unseen,
    Why,
    Check,
    Done,
    Timeline,
    // Control
    Sectors,
    // Those of plugins, which are not known here: `plugins` says what each one holds.
    Plugin1,
    Plugin2,
    Plugin3,
    Plugin4,
    // Control, with other controllers
    Messages,
    Areas,
    // Inspector
    InspectedRadar,
    EchoStrength,
    TurnAfterTurn,
    Measures,
    AircraftInRange,
}

impl Panel {
    pub const ALL: [Panel; 33] = [
        Panel::Flight, Panel::SayNow, Panel::Sequence, Panel::Radio, Panel::Coordination, Panel::Radars, Panel::Controllers, Panel::Detection, Panel::CoverageRadars, Panel::ChosenPoint,
        Panel::RadarDetails, Panel::Answers, Panel::LineOfSight, Panel::ApproachSettings, Panel::BrokenOff, Panel::Spacing, Panel::Unseen, Panel::Why, Panel::Check, Panel::Done, Panel::Timeline, Panel::Sectors,
        Panel::Plugin1, Panel::Plugin2, Panel::Plugin3, Panel::Plugin4, Panel::Messages, Panel::Areas, Panel::InspectedRadar, Panel::EchoStrength, Panel::TurnAfterTurn, Panel::Measures, Panel::AircraftInRange,
    ];

    /// Which of those that plugins fill it is.
    pub fn plugin_slot(self) -> Option<usize> {
        (self as usize).checked_sub(Panel::Plugin1 as usize).filter(|&slot| slot <= Panel::Plugin4 as usize - Panel::Plugin1 as usize)
    }

    pub fn title(self) -> &'static str {
        match self {
            Panel::Flight => tr!("Flight"),
            Panel::Radio => tr!("Radio"),
            Panel::Coordination => tr!("Coordination"),
            Panel::Radars | Panel::CoverageRadars => tr!("Radars"),
            Panel::Controllers => tr!("Controllers"),
            Panel::Detection => tr!("Detection"),
            Panel::ChosenPoint => tr!("Chosen point"),
            Panel::RadarDetails | Panel::InspectedRadar => tr!("Radar"),
            Panel::AircraftInRange => tr!("Aircraft in range"),
            Panel::EchoStrength => tr!("Strength of the echo"),
            Panel::TurnAfterTurn => tr!("Turn after turn"),
            Panel::Measures => tr!("What the radar measures"),
            Panel::Answers => tr!("What an answer tells you"),
            Panel::LineOfSight => tr!("Seen above the terrain"),
            Panel::SayNow => tr!("Say now"),
            Panel::Sequence => tr!("Sequence"),
            Panel::ApproachSettings => tr!("Settings"),
            Panel::BrokenOff => tr!("If the approach is broken off"),
            Panel::Spacing => tr!("Spacing on final"),
            Panel::Unseen => tr!("Not seen by any radar"),
            Panel::Why => tr!("Why"),
            Panel::Check => tr!("Check against DCS"),
            Panel::Done => tr!("What you did"),
            Panel::Timeline => tr!("Recording"),
            Panel::Sectors => tr!("Sectors"),
            Panel::Plugin1 | Panel::Plugin2 | Panel::Plugin3 | Panel::Plugin4 => tr!("Plugin"),
            Panel::Messages => tr!("Messages"),
            Panel::Areas => tr!("Areas"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panel_taken_out_does_not_come_back_from_the_settings() {
        let mut panels = Mode::Approach.panels();
        panels.show(Panel::SayNow as usize);
        let saved = panels.to_setting();
        let mut restored = Mode::Approach.panels();
        Mode::Approach.restore(&mut restored, &saved);
        assert!(!restored.state(Panel::SayNow as usize).open && restored.state(Panel::Sequence as usize).open);
    }

    #[test]
    fn only_the_panels_of_plugins_are_theirs() {
        let slots: Vec<usize> = Panel::ALL.iter().filter_map(|panel| panel.plugin_slot()).collect();
        assert_eq!(slots, [0, 1, 2, 3]);
        assert_eq!((Panel::Plugin1.plugin_slot(), Panel::Sectors.plugin_slot(), Panel::InspectedRadar.plugin_slot()), (Some(0), None, None));
    }

    #[test]
    fn panels_are_listed_in_the_order_of_their_numbers() {
        assert!(Panel::ALL.iter().enumerate().all(|(i, &panel)| panel as usize == i));
    }
}
