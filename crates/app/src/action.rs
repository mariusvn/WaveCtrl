//! What menus, buttons, shortcuts and the command palette can do.

use egui::{Event, ImageSource, Key, KeyboardShortcut};
use ui::icons::icon;
use ui::keymap::parse_shortcut;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    OpenRecording,
    Practise,
    CloseRecording,
    SaveExercise,
    SaveProfile,
    Exit,
    ZoomIn,
    ZoomOut,
    CentreOnPosition,
    NorthUp,
    RotateLeft,
    RotateRight,
    SaveView,
    LargerInterface,
    SmallerInterface,
    UsualInterfaceSize,
    HidePanels,
    ToggleSectorInbound,
    ToggleFinal,
    ToggleAlerts,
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
    ForgetOrders,
    CommandLine,
    CommandPalette,
    Preferences,
    ShowWelcome,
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
            SaveView => icon!("pin"),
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
        Practise,
        CloseRecording,
        SaveExercise,
        SaveProfile,
        Exit,
        ZoomIn,
        ZoomOut,
        CentreOnPosition,
        NorthUp,
        RotateLeft,
        RotateRight,
        SaveView,
        LargerInterface,
        SmallerInterface,
        UsualInterfaceSize,
        HidePanels,
        ToggleSectorInbound,
        ToggleFinal,
        ToggleAlerts,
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
        ForgetOrders,
        CommandLine,
        CommandPalette,
        Preferences,
        ShowWelcome,
        Shortcuts,
        About,
    ];

    fn label(self) -> &'static str {
        i18n::translate(match self {
            OpenRecording => "Open Recording…",
            Practise => "Practise Without DCS",
            CloseRecording => "Close Recording",
            SaveExercise => "Save the Exercise As…",
            SaveProfile => "Save Label Profile",
            Exit => "Exit",
            ZoomIn => "Zoom In",
            ZoomOut => "Zoom Out",
            CentreOnPosition => "Centre on the Position",
            NorthUp => "North Up",
            RotateLeft => "Rotate Left",
            RotateRight => "Rotate Right",
            SaveView => "Save View…",
            LargerInterface => "Larger Interface",
            SmallerInterface => "Smaller Interface",
            UsualInterfaceSize => "Usual Interface Size",
            HidePanels => "Hide Panels",
            ToggleSectorInbound => "Sector Inbound",
            ToggleFinal => "Final from the Side",
            ToggleAlerts => "Alerts",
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
            ForgetOrders => "Forget What I Did",
            CommandLine => "Command Line",
            CommandPalette => "Search…",
            Preferences => "Preferences…",
            ShowWelcome => "Welcome Card",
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
            ("Ctrl+Plus", LargerInterface),
            ("Ctrl+Equals", LargerInterface),
            ("Ctrl+Minus", SmallerInterface),
            ("Ctrl+0", UsualInterfaceSize),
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
            ("Ctrl+F", CommandPalette),
            ("Ctrl+Shift+P", CommandPalette),
        ]
        .map(|(keys, action)| (parse_shortcut(keys).expect("a key egui knows"), action))
        .to_vec()
    }
}

/// The digits of the top row by their place, for the saved views: a French keyboard gives their signs without Shift, and one of them is
/// a key that egui knows by another name. Text that is typed is not changed.
pub fn read_digits_by_place(events: &mut [Event]) {
    for event in events {
        // a minus and a plus stay what they are: they zoom
        if let Event::Key { key, physical_key: Some(place), modifiers, .. } = event
            && !modifiers.shift
            && !modifiers.alt
            && (Key::Num0..=Key::Num9).contains(place)
            && matches!(key, Key::Quote | Key::Exclamationmark | Key::Questionmark | Key::Colon | Key::Semicolon | Key::Slash | Key::Backtick | Key::OpenBracket | Key::CloseBracket)
        {
            *key = *place;
        }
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

    #[test]
    fn a_french_keyboard_has_digits_too() {
        let key_after = |key, place, modifiers| {
            let mut events = [Event::Key { key, physical_key: Some(place), pressed: true, repeat: false, modifiers }];
            read_digits_by_place(&mut events);
            let [Event::Key { key, .. }] = events else { panic!() };
            key
        };
        use egui::Modifiers;
        assert_eq!(key_after(Key::Quote, Key::Num4, Modifiers::NONE), Key::Num4);
        assert_eq!(key_after(Key::Quote, Key::Num4, Modifiers::COMMAND), Key::Num4);
        // the 6 has the minus
        assert_eq!(key_after(Key::Minus, Key::Num6, Modifiers::NONE), Key::Minus);
        // the numeric keypad without its digits, and an exclamation mark that was meant
        assert_eq!(key_after(Key::ArrowRight, Key::Num6, Modifiers::NONE), Key::ArrowRight);
        assert_eq!(key_after(Key::Exclamationmark, Key::Num1, Modifiers::SHIFT), Key::Exclamationmark);
    }

    /// The saved views take the digits alone and with Ctrl (`views.rs`).
    #[test]
    fn digits_are_left_to_the_saved_views() {
        for (shortcut, action) in Action::default_shortcuts() {
            assert!(!(Key::Num1..=Key::Num9).contains(&shortcut.logical_key), "{action:?}");
        }
    }
}
