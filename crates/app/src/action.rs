//! What menus, buttons, shortcuts and the command palette can do.

use egui::{Event, ImageSource, Key, KeyboardShortcut};
use picture::Identity;
use ui::icons::icon;
use ui::keymap::parse_shortcut;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    OpenRecording,
    Connect,
    ConnectRadio,
    WorkTogether,
    JoinSession,
    ChoosePosition,
    LeaveSession,
    Practise,
    CloseRecording,
    SaveExercise,
    SaveProfile,
    Exit,
    ZoomIn,
    ZoomOut,
    CentreOnPosition,
    ShowAirport,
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
    ToggleRawVideo,
    ShowControl,
    ShowLabels,
    ShowCoverage,
    ShowApproach,
    ShowDebrief,
    InspectRadar,
    ToolSelect,
    ToolMeasure,
    ToolSeparation,
    ToolCircle,
    /// For everybody of a shared session.
    ToolDraw,
    ToggleRelief,
    ToggleRings,
    ToggleBearings,
    ToggleSectors,
    TogglePoints,
    ToggleRadars,
    ToggleGround,
    ToggleHistory,
    ToggleVectors,
    ToggleLevels,
    ReplaceLabels,
    Undo,
    Redo,
    Assume,
    Transfer,
    Release,
    /// To a neighbour, who then looks at the flight.
    PointOut,
    CheckIn,
    CheckOut,
    WriteMessage,
    TellOfAirfield,
    DeclarePending,
    DeclareUnknown,
    DeclareAssumedFriend,
    DeclareFriend,
    DeclareNeutral,
    DeclareSuspect,
    DeclareHostile,
    AcknowledgeConflict,
    PlayPause,
    Faster,
    Slower,
    JumpBack,
    JumpForward,
    ForgetOrders,
    CommandLine,
    CommandPalette,
    Plugins,
    Preferences,
    ShowWelcome,
    Shortcuts,
    About,
}

use Action::*;

impl Action {
    /// One for each identity, in the order of `Identity::ALL`. They have no key: `keymap.txt` gives them one.
    pub const DECLARE: [Action; 7] = [DeclarePending, DeclareUnknown, DeclareAssumedFriend, DeclareFriend, DeclareNeutral, DeclareSuspect, DeclareHostile];

    /// What it declares, if that is what it does.
    pub fn declared_identity(self) -> Option<Identity> {
        Action::DECLARE.iter().position(|&action| action == self).map(|index| Identity::ALL[index])
    }

    pub fn icon(self) -> Option<ImageSource<'static>> {
        Some(match self {
            OpenRecording => icon!("open"),
            Connect => crate::control::draw::own_icon!("plug"),
            ConnectRadio => crate::control::draw::own_icon!("microphone"),
            WorkTogether => icon!("members"),
            JoinSession => icon!("import"),
            WriteMessage => icon!("note"),
            ToolDraw => icon!("draw-area"),
            SaveProfile => icon!("save"),
            ZoomIn => icon!("zoom-in"),
            ZoomOut => icon!("zoom-out"),
            CentreOnPosition => icon!("zoom-fit"),
            NorthUp => icon!("north"),
            SaveView => icon!("pin"),
            HidePanels => icon!("fullscreen"),
            InspectRadar => crate::control::draw::own_icon!("radar"),
            Undo => icon!("undo"),
            Redo => icon!("redo"),
            ToolSelect => icon!("select"),
            ToolMeasure => icon!("measure"),
            ToggleRelief => icon!("peak"),
            Plugins => icon!("plugin"),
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
        Connect,
        ConnectRadio,
        WorkTogether,
        JoinSession,
        ChoosePosition,
        LeaveSession,
        Practise,
        CloseRecording,
        SaveExercise,
        SaveProfile,
        Exit,
        ZoomIn,
        ZoomOut,
        CentreOnPosition,
        ShowAirport,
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
        ToggleRawVideo,
        ShowControl,
        ShowLabels,
        ShowCoverage,
        ShowApproach,
        ShowDebrief,
        InspectRadar,
        ToolSelect,
        ToolMeasure,
        ToolSeparation,
        ToolCircle,
        ToolDraw,
        ToggleRelief,
        ToggleRings,
        ToggleBearings,
        ToggleSectors,
        TogglePoints,
        ToggleRadars,
        ToggleGround,
        ToggleHistory,
        ToggleVectors,
        ToggleLevels,
        ReplaceLabels,
        Undo,
        Redo,
        Assume,
        Transfer,
        Release,
        PointOut,
        CheckIn,
        CheckOut,
        WriteMessage,
        TellOfAirfield,
        DeclarePending,
        DeclareUnknown,
        DeclareAssumedFriend,
        DeclareFriend,
        DeclareNeutral,
        DeclareSuspect,
        DeclareHostile,
        AcknowledgeConflict,
        PlayPause,
        Faster,
        Slower,
        JumpBack,
        JumpForward,
        ForgetOrders,
        CommandLine,
        CommandPalette,
        Plugins,
        Preferences,
        ShowWelcome,
        Shortcuts,
        About,
    ];

    fn label(self) -> &'static str {
        i18n::translate(match self {
            OpenRecording => "Open Recording…",
            Connect => "Connect to a Server…",
            ConnectRadio => "Radio…",
            WorkTogether => "Work Together…",
            JoinSession => "Join a Session…",
            ChoosePosition => "Choose a Position…",
            LeaveSession => "Leave the Session…",
            Practise => "Practise Without DCS",
            CloseRecording => "Close Recording",
            SaveExercise => "Save the Exercise As…",
            SaveProfile => "Save Label Profile",
            Exit => "Exit",
            ZoomIn => "Zoom In",
            ZoomOut => "Zoom Out",
            CentreOnPosition => "Centre on the Position",
            ShowAirport => "The Airport from Close",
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
            ToggleRawVideo => "Raw Video",
            ShowControl => "Control",
            ShowLabels => "Labels",
            ShowCoverage => "Coverage",
            ShowApproach => "Approach",
            ShowDebrief => "Debrief",
            InspectRadar => "Inspect a Radar…",
            ToolSelect => "Select",
            ToolMeasure => "Range and Bearing",
            ToolSeparation => "Minimum Separation",
            ToolCircle => "Separation Circle",
            ToolDraw => "Draw for Everybody",
            ToggleRelief => "Relief",
            ToggleRings => "Range Rings",
            ToggleBearings => "Bearing Scale",
            ToggleSectors => "Sectors",
            TogglePoints => "Points and Airways",
            ToggleRadars => "Radars",
            ToggleGround => "Airport Ground",
            ToggleHistory => "History",
            ToggleVectors => "Speed Vectors",
            ToggleLevels => "Level Filter",
            ReplaceLabels => "Put Labels Back",
            Undo => "Undo",
            Redo => "Redo",
            Assume => "Assume",
            Transfer => "Transfer",
            Release => "Release",
            PointOut => "Point Out…",
            CheckIn => "Check In…",
            CheckOut => "Check Out",
            WriteMessage => "Write a Message",
            TellOfAirfield => "Tell of an Airfield…",
            DeclarePending => "Declare Pending",
            DeclareUnknown => "Declare Unknown",
            DeclareAssumedFriend => "Declare Assumed Friend",
            DeclareFriend => "Declare Friend",
            DeclareNeutral => "Declare Neutral",
            DeclareSuspect => "Declare Suspect",
            DeclareHostile => "Declare Hostile",
            AcknowledgeConflict => "Acknowledge the Conflict",
            PlayPause => "Play or Pause",
            Faster => "Faster",
            Slower => "Slower",
            JumpBack => "Back 30 s",
            JumpForward => "Forward 30 s",
            ForgetOrders => "Forget What I Did",
            CommandLine => "Command Line",
            CommandPalette => "Search…",
            Plugins => "Plugins…",
            Preferences => "Preferences…",
            ShowWelcome => "Welcome Card",
            Shortcuts => "Keyboard Shortcuts…",
            About => "About WaveCtrl",
        })
    }

    fn default_shortcuts() -> Vec<(KeyboardShortcut, Action)> {
        [
            ("Ctrl+O", OpenRecording),
            ("Ctrl+Z", Undo),
            ("Ctrl+Y", Redo),
            ("Ctrl+Shift+Z", Redo),
            ("Ctrl+S", SaveProfile),
            ("Ctrl+Q", Exit),
            ("Plus", ZoomIn),
            ("Minus", ZoomOut),
            ("Home", CentreOnPosition),
            ("End", ShowAirport),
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
            ("I", InspectRadar),
            ("R", ToggleRawVideo),
            ("S", ToolSelect),
            ("M", ToolMeasure),
            ("P", ToolSeparation),
            ("H", ToolCircle),
            ("V", ToggleVectors),
            ("L", ToggleLevels),
            ("D", ToolDraw),
            ("F6", Assume),
            ("F7", Transfer),
            ("F8", AcknowledgeConflict),
            ("F9", CheckIn),
            ("Ctrl+M", WriteMessage),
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

/// The digits of the top row by their place, for the saved views: a French keyboard gives their signs without Shift, and some of them are
/// keys that egui knows by another name. Text that is typed is not changed.
pub fn read_digits_by_place(events: &mut [Event]) {
    for event in events {
        // there the 6 has the minus: it is the 6. Elsewhere the minus has a key of its own, and so has the numeric pad: they zoom
        let is_french_six = matches!(event, Event::Key { key: Key::Minus, physical_key: Some(Key::Num6), .. });
        if let Event::Key { key, physical_key: Some(place), modifiers, .. } = event
            && !modifiers.shift
            && !modifiers.alt
            && (Key::Num0..=Key::Num9).contains(place)
            && (is_french_six || matches!(key, Key::Quote | Key::Exclamationmark | Key::Questionmark | Key::Colon | Key::Semicolon | Key::Slash | Key::Backtick | Key::OpenBracket | Key::CloseBracket))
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
    fn each_identity_has_its_action() {
        assert_eq!((DeclareHostile.declared_identity(), DeclarePending.declared_identity(), Assume.declared_identity()), (Some(Identity::Hostile), Some(Identity::Pending), None));
        assert!(Action::default_shortcuts().iter().all(|(_, action)| action.declared_identity().is_none()));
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
        // the 6 has the minus; a minus elsewhere is one, and so is that of the numeric pad
        assert_eq!([Modifiers::NONE, Modifiers::COMMAND].map(|modifiers| key_after(Key::Minus, Key::Num6, modifiers)), [Key::Num6; 2]);
        assert_eq!(key_after(Key::Minus, Key::Minus, Modifiers::COMMAND), Key::Minus);
        assert_eq!(key_after(Key::Plus, Key::Num1, Modifiers::NONE), Key::Plus);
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
