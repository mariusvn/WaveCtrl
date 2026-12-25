//! What menus, buttons, shortcuts and the command palette can do.

use egui::{ImageSource, KeyboardShortcut};
use ui::icons::icon;
use ui::keymap::parse_shortcut;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    OpenRecording,
    CloseRecording,
    SaveProfile,
    Exit,
    ZoomIn,
    ZoomOut,
    CentreOnPosition,
    NorthUp,
    RotateLeft,
    RotateRight,
    HidePanels,
    ToggleSectorInbound,
    ToggleFinal,
    ShowControl,
    ShowLabels,
    ShowCoverage,
    ShowApproach,
    ShowDebrief,
    ToolSelect,
    ToolMeasure,
    ToolSeparation,
    ToolCircle,
    ToggleRelief,
    ToggleRings,
    ToggleSectors,
    TogglePoints,
    ToggleHistory,
    ToggleVectors,
    ReplaceLabels,
    Assume,
    Transfer,
    DeclareHostile,
    DeclareUnknown,
    AcknowledgeConflict,
    PlayPause,
    Faster,
    Slower,
    JumpBack,
    JumpForward,
    CommandLine,
    CommandPalette,
    Preferences,
    Shortcuts,
    About,
}

use Action::*;

impl Action {
    pub fn icon(self) -> Option<ImageSource<'static>> {
        Some(match self {
            OpenRecording => icon!("open"),
            SaveProfile => icon!("save"),
            ZoomIn => icon!("zoom-in"),
            ZoomOut => icon!("zoom-out"),
            CentreOnPosition => icon!("zoom-fit"),
            NorthUp => icon!("north"),
            HidePanels => icon!("fullscreen"),
            ToolSelect => icon!("select"),
            ToolMeasure => icon!("measure"),
            ToggleRelief => icon!("peak"),
            Preferences => icon!("preferences"),
            Shortcuts => icon!("keyboard"),
            About => icon!("info"),
            _ => return None,
        })
    }
}

impl ui::keymap::Action for Action {
    const ALL: &'static [Action] = &[
        OpenRecording,
        CloseRecording,
        SaveProfile,
        Exit,
        ZoomIn,
        ZoomOut,
        CentreOnPosition,
        NorthUp,
        RotateLeft,
        RotateRight,
        HidePanels,
        ToggleSectorInbound,
        ToggleFinal,
        ShowControl,
        ShowLabels,
        ShowCoverage,
        ShowApproach,
        ShowDebrief,
        ToolSelect,
        ToolMeasure,
        ToolSeparation,
        ToolCircle,
        ToggleRelief,
        ToggleRings,
        ToggleSectors,
        TogglePoints,
        ToggleHistory,
        ToggleVectors,
        ReplaceLabels,
        Assume,
        Transfer,
        DeclareHostile,
        DeclareUnknown,
        AcknowledgeConflict,
        PlayPause,
        Faster,
        Slower,
        JumpBack,
        JumpForward,
        CommandLine,
        CommandPalette,
        Preferences,
        Shortcuts,
        About,
    ];

    fn label(self) -> &'static str {
        i18n::translate(match self {
            OpenRecording => "Open Recording…",
            CloseRecording => "Close Recording",
            SaveProfile => "Save Label Profile",
            Exit => "Exit",
            ZoomIn => "Zoom In",
            ZoomOut => "Zoom Out",
            CentreOnPosition => "Centre on the Position",
            NorthUp => "North Up",
            RotateLeft => "Rotate Left",
            RotateRight => "Rotate Right",
            HidePanels => "Hide Panels",
            ToggleSectorInbound => "Sector Inbound",
            ToggleFinal => "Final from the Side",
            ShowControl => "Control",
            ShowLabels => "Labels",
            ShowCoverage => "Coverage",
            ShowApproach => "Approach",
            ShowDebrief => "Debrief",
            ToolSelect => "Select",
            ToolMeasure => "Range and Bearing",
            ToolSeparation => "Minimum Separation",
            ToolCircle => "Separation Circle",
            ToggleRelief => "Relief",
            ToggleRings => "Range Rings",
            ToggleSectors => "Sectors",
            TogglePoints => "Points and Airways",
            ToggleHistory => "History",
            ToggleVectors => "Speed Vectors",
            ReplaceLabels => "Put Labels Back",
            Assume => "Assume",
            Transfer => "Transfer",
            DeclareHostile => "Declare Hostile",
            DeclareUnknown => "Declare Unknown",
            AcknowledgeConflict => "Acknowledge the Conflict",
            PlayPause => "Play or Pause",
            Faster => "Faster",
            Slower => "Slower",
            JumpBack => "Back 30 s",
            JumpForward => "Forward 30 s",
            CommandLine => "Command Line",
            CommandPalette => "Command Palette…",
            Preferences => "Preferences…",
            Shortcuts => "Keyboard Shortcuts…",
            About => "About WaveCtrl",
        })
    }

    fn default_shortcuts() -> Vec<(KeyboardShortcut, Action)> {
        [
            ("Ctrl+O", OpenRecording),
            ("Ctrl+S", SaveProfile),
            ("Ctrl+Q", Exit),
            ("Plus", ZoomIn),
            ("Minus", ZoomOut),
            ("Home", CentreOnPosition),
            ("Ctrl+Home", NorthUp),
            ("Ctrl+ArrowLeft", RotateLeft),
            ("Ctrl+ArrowRight", RotateRight),
            ("F11", HidePanels),
            ("F1", ShowControl),
            ("F2", ShowLabels),
            ("F3", ShowCoverage),
            ("F4", ShowApproach),
            ("F5", ShowDebrief),
            ("S", ToolSelect),
            ("M", ToolMeasure),
            ("P", ToolSeparation),
            ("H", ToolCircle),
            ("F6", Assume),
            ("F7", Transfer),
            ("F8", AcknowledgeConflict),
            ("Space", PlayPause),
            ("Period", Faster),
            ("Comma", Slower),
            ("ArrowLeft", JumpBack),
            ("ArrowRight", JumpForward),
            ("Enter", CommandLine),
            ("Ctrl+Shift+P", CommandPalette),
        ]
        .map(|(keys, action)| (parse_shortcut(keys).expect("a key egui knows"), action))
        .to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui::keymap::Action as _;

    /// Labels reach the screen through `translate`, out of sight of the test that reads the `tr!`.
    #[test]
    fn every_action_has_a_name_in_french_and_keys_of_its_own() {
        let french: Vec<&str> = crate::french::CATALOGS.iter().copied().flatten().map(|entry| entry.0).collect();
        for action in Action::ALL {
            assert!(french.contains(&action.label()), "{action:?}");
        }
        let shortcuts = Action::default_shortcuts();
        for (i, (shortcut, action)) in shortcuts.iter().enumerate() {
            assert!(shortcuts[i + 1..].iter().all(|other| other.0 != *shortcut), "{action:?}");
        }
    }
}
