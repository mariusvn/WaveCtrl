//! The window: bars, menus, the views, and what joins them.

use crate::action::Action;
use crate::control::floating::FloatingWindow;
use crate::mode::{Mode, Panel};
use crate::player::Wishes;
use crate::saved_session::{self, Keeper};
use crate::session::{self, Session};
use crate::work::{Tool, WorkState};
use crate::{Args, approach, bars, connect, control, coverage, debrief, inspector, labels, practice, preferences, shared, title_bar, views, welcome};
use egui::containers::menu::{MenuButton, MenuConfig};
use egui::{Key, Rect, RichText, Ui};
use i18n::tr;
use picture::geometry::{METRES_PER_FOOT, distance_m};
use picture::{Chart, ControlState, Identity, Order, Procedures, Subject};
use scope::label::LabelProfile;
use scope::map::{Layers, MapShapes};
use scope::traffic::Traffic;
use scope::{PolarLayer, Theme, View};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use ui::automation::{Screenshot, Script};
use ui::dialog::{self, ButtonKind, DialogHeader};
use ui::keymap::{Action as _, Keymap};
use ui::panels::Panels;
use ui::theme;

const CHART: &str = include_str!("../data/georgia.ron");

/// A recording that was opened, with its first picture.
struct Ready {
    session: Session,
    /// At a moment that was chosen: it waits there. Otherwise it plays at once.
    is_paused: bool,
    /// What was done before is not taken back.
    is_anew: bool,
}

pub struct App {
    pub session: Option<Session>,
    opening: Option<Receiver<Result<Ready, String>>>,
    /// Where the recording has it.
    pub chart: Arc<Chart>,
    /// As its file gives it: each recording places it anew.
    pub published_chart: Arc<Chart>,
    pub map_shapes: MapShapes,

    /// The scope of Control and Debrief.
    pub view: View,
    /// `view` is placed on the position at the first frame, once the size of the scope is known.
    pub is_view_placed: bool,
    pub traffic: Traffic,
    /// What radars receive or see, on the ground of the next scope that is drawn, which takes them.
    pub polar_layers: Vec<PolarLayer>,
    /// Of the picture that was last drawn.
    pub drawn_time_s: f64,
    pub theme: Theme,
    /// Label profile in use.
    pub profile: LabelProfile,
    pub layers: Layers,
    pub views: views::State,
    pub selected: Option<Subject>,
    pub hovered: Option<Subject>,
    /// Floating panels drawn over the scope in the last frame: labels avoid them.
    pub obstacles: Vec<Rect>,

    pub mode: Mode,
    /// One arrangement for each mode.
    pub arrangements: [Panels; Mode::ALL.len()],
    pub panels_hidden: bool,
    pub work: WorkState,
    pub control: control::State,
    pub labels: labels::State,
    pub coverage: coverage::State,
    pub approach: approach::State,
    pub debrief: debrief::State,
    pub inspector: inspector::State,

    pub keymap: Keymap<Action>,
    /// Escape already closes something in this frame, or leaves a field: the scope must not take it as well.
    pub is_escape_taken: bool,
    /// At the end of the last frame: egui takes the focus away before anybody sees the Escape.
    had_focus: bool,
    /// Tab goes from one field to the next in a dialog or a form. Elsewhere it would give the keyboard to a button without a sign, and
    /// every shortcut would be dead.
    takes_tab: bool,
    /// Actions asked by a menu, a key or a button, run at the end of the frame.
    pub pending: Vec<Action>,
    shortcuts_open: bool,
    about_open: bool,
    pub missing_open: bool,
    /// Why the folder that was chosen there is not that of DCS.
    pub missing_problem: Option<String>,
    pub preferences_open: bool,
    pub preferences: preferences::Preferences,
    /// Of the user's group.
    pub procedures: Option<Procedures>,
    pub sectors: control::sectors::State,
    pub plugins: crate::plugins::State,
    pub language_at_next_start: i18n::Language,
    pub recent_recordings: Vec<PathBuf>,
    pub welcome: welcome::State,
    pub connect: connect::State,
    /// The controllers one works with.
    pub shared: shared::State,
    /// Writes what the user does on a recording, to give it back the next time.
    keeper: Keeper,
    /// Last message of the status bar, and whether it is an error.
    pub status: Option<(String, bool)>,
    /// Time the processor spent on the last frame.
    pub frame_ms: f32,
    /// Seconds after the start of the recording to open it at, paused; asked by the command line, or when it is opened again.
    at_s: Option<f64>,
    /// Airfields to which the user gave an approach radar, in the recording that is open.
    declared_radars: Vec<String>,
    script: Option<Script>,
    screenshot: Option<Screenshot>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, args: Args) -> App {
        theme::apply(&cc.egui_ctx);
        crate::fonts::add_system_fonts(&cc.egui_ctx);
        egui_extras::install_image_loaders(&cc.egui_ctx);
        scope::render::install(cc.wgpu_render_state.as_ref().expect("eframe is built with wgpu alone"));
        let automated = args.screenshot.is_some() || args.script.is_some();
        let refuse = |e: String| -> ! {
            eprintln!("wavectrl: {e}");
            std::process::exit(2);
        };
        let script = args.script.as_deref().map(|source| Script::parse(source).unwrap_or_else(|e| refuse(format!("--script: {e}"))));
        let find = |name: &String| Action::ALL.iter().copied().find(|action| action.id() == *name).unwrap_or_else(|| refuse(format!("--exec: unknown action {name}")));
        let chart = Arc::new(ron::from_str::<Chart>(CHART).expect("the chart is tested").from_nautical());
        let mut app = App {
            session: None,
            opening: None,
            map_shapes: MapShapes::new(&chart),
            published_chart: chart.clone(),
            chart,
            view: View::default(),
            is_view_placed: false,
            traffic: Traffic::default(),
            polar_layers: Vec::new(),
            drawn_time_s: 0.0,
            theme: Theme::night(),
            profile: LabelProfile::night(),
            layers: Layers::default(),
            views: Default::default(),
            selected: None,
            hovered: None,
            obstacles: Vec::new(),
            mode: Mode::Control,
            arrangements: Mode::ALL.map(Mode::panels),
            panels_hidden: false,
            work: WorkState::default(),
            control: Default::default(),
            labels: Default::default(),
            coverage: Default::default(),
            approach: Default::default(),
            debrief: Default::default(),
            inspector: Default::default(),
            // a check must not depend on the user's own keys
            keymap: if automated { Keymap::with_changes(None, "") } else { Keymap::load() },
            is_escape_taken: false,
            had_focus: false,
            takes_tab: false,
            pending: args.exec.iter().map(find).collect(),
            shortcuts_open: false,
            about_open: false,
            missing_open: false,
            missing_problem: None,
            preferences_open: false,
            preferences: Default::default(),
            procedures: None,
            sectors: Default::default(),
            plugins: Default::default(),
            language_at_next_start: i18n::language(),
            recent_recordings: Vec::new(),
            welcome: Default::default(),
            connect: Default::default(),
            shared: Default::default(),
            keeper: Keeper::new(saved_session::folder(automated)),
            status: None,
            frame_ms: 0.0,
            at_s: args.at_s,
            declared_radars: Vec::new(),
            script,
            screenshot: args.screenshot.map(Screenshot::new),
        };
        if let Some(storage) = cc.storage.filter(|_| !automated) {
            app.restore(storage);
        }
        // a disk that is away: DCS may be where it usually is
        let kept_folder = app.preferences.dcs_folder.clone().filter(|folder| folder.is_dir());
        control::dcs_towers::look_in(args.dcs.or(kept_folder));
        if let Some(path) = args.procedures.or(app.preferences.procedures.clone()) {
            app.take_procedures(Some(path));
        }
        control::sectors::load(&mut app);
        let plugins_folder = eframe::storage_dir(osm::program().name).filter(|_| !automated).map(|folder| folder.join("plugins"));
        crate::plugins::load(&mut app, &cc.egui_ctx, plugins_folder, args.plugins);
        args.maps.into_iter().rev().for_each(|path| control::sectors::add(&mut app, path));
        app.view.up_deg = app.preferences.north_deg(&app.chart);
        app.apply_preferences(&cc.egui_ctx);
        if !app.keymap.errors.is_empty() {
            app.status = Some((tr!("keymap.txt: {errors}", errors = app.keymap.errors.join("; ")), true));
        }
        if let Some(address) = &args.connect {
            connect::join(&mut app, address);
        } else if let Some(code) = &args.join {
            let code = code.parse().unwrap_or_else(|_| refuse(format!("--join: {code} is no code")));
            shared::join_as(&mut app, &cc.egui_ctx, code, args.name.as_deref().unwrap_or("WaveCtrl"), args.position.clone());
        } else if let Some(path) = &args.recording {
            app.open_file(&cc.egui_ctx, path);
        } else if app.preferences.reopens_last && let Some(last) = app.recent_recordings.first().filter(|last| last.exists() || practice::is_practice(last)).cloned() {
            app.open_file(&cc.egui_ctx, &last);
        } else if args.exec.is_empty() {
            app.welcome.open();
        }
        app
    }

    pub fn is_opening(&self) -> bool {
        self.opening.is_some()
    }

    /// Played by the command line: nothing of the user's is read or written.
    pub fn is_automated(&self) -> bool {
        self.script.is_some() || self.screenshot.is_some()
    }

    fn restore(&mut self, storage: &dyn eframe::Storage) {
        for (mode, panels) in Mode::ALL.into_iter().zip(&mut self.arrangements) {
            mode.restore(panels, &storage.get_string(&format!("panels_{mode:?}")).unwrap_or_default());
        }
        self.recent_recordings = storage.get_string("recent_recordings").unwrap_or_default().lines().map(PathBuf::from).collect();
        let read = |key: &str| storage.get_string(key).unwrap_or_default();
        self.preferences = preferences::Preferences::from_setting(&read("preferences"));
        self.layers = ron::from_str::<Layers>(&read("layers")).unwrap_or_default().within_limits();
        // chosen for the traffic of another day
        self.layers.levels.is_on = false;
        self.views = views::State::from_setting(&read("saved_views"));
        self.welcome.restore(storage);
        self.connect.restore(storage);
        self.shared.restore(storage);
        self.control.srs.restore(storage);
        labels::restore(self, storage);
    }

    /// The size of the interface and the colours of the scope, which the label profile and the brightness of the relief change too.
    fn apply_preferences(&mut self, ctx: &egui::Context) {
        // does nothing when it is the same
        ctx.set_zoom_factor(self.preferences.interface_size as f32 / 100.0);
        let theme = self.preferences.theme(self.profile.theme, &self.layers);
        if theme != self.theme {
            self.theme = theme;
            ctx.request_repaint();
        }
    }

    /// Code of the sector the controller holds; without a recording, the first one of the chart.
    pub fn own_sector(&self) -> &str {
        let held = self.session.as_ref().map(|session| session.exercise.position.as_str()).filter(|code| !code.is_empty());
        held.or(self.chart.sectors.first().map(|sector| sector.code.as_str())).unwrap_or_default()
    }

    /// All those that one holds: several, when one works with others.
    pub fn own_sectors(&self) -> Vec<&str> {
        shared::view(self).map_or_else(|| vec![self.own_sector()], |shared| shared.mine.iter().map(String::as_str).collect())
    }

    pub fn panels(&mut self) -> &mut Panels {
        &mut self.arrangements[self.mode as usize]
    }

    // ---------------- recordings ----------------

    pub fn open_file(&mut self, ctx: &egui::Context, path: &Path) {
        self.declared_radars.clear();
        self.open(ctx, path, true);
    }

    /// Opens the recording again, where it is, with or without an approach radar at that airfield: no recording says which have one, and
    /// what the radars see changes from the start.
    pub fn declare_radar(&mut self, ctx: &egui::Context, airfield: &str, is_there: bool) {
        let Some((path, time_s)) = self.session.as_ref().map(|session| (session.path.clone(), session.time_s())) else { return };
        self.declared_radars.retain(|declared| declared != airfield);
        if is_there {
            self.declared_radars.push(airfield.to_string());
        }
        self.at_s = Some(time_s);
        self.open(ctx, &path, true);
    }

    /// From its beginning; what was done the last time is still in the recent recordings.
    pub fn practise(&mut self, ctx: &egui::Context) {
        self.declared_radars.clear();
        self.open(ctx, &practice::path(), false);
    }

    fn open(&mut self, ctx: &egui::Context, path: &Path, takes_back: bool) {
        if let Some(session) = &self.session {
            self.keeper.keep(session);
        }
        self.welcome.close();
        // it is opened again from another folder, by the recent recordings
        let path = &if practice::is_practice(path) { path.to_path_buf() } else { std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()) };
        let reader = takes_back.then(|| self.keeper.reader());
        let (sender, receiver) = channel();
        let (path, chart, ctx) = (path.to_path_buf(), self.published_chart.clone(), ctx.clone());
        self.status = Some((tr!("Opening {file}…", file = path.file_name().unwrap_or_default().to_string_lossy()), false));
        // for the recording of the command line only
        let asked_s = self.at_s.take();
        let declared_radars = self.declared_radars.clone();
        std::thread::spawn(move || {
            let ready = session::open(&path, &chart).map(|mut opened| {
                opened.declare_radars(&declared_radars);
                opened.read_plans();
                if let Some(reader) = &reader {
                    reader.take_back(&mut opened);
                }
                let start_s = asked_s.or(opened.resumes_at_s());
                let repaint = ctx.clone();
                // here: the first picture may be an hour of radar later
                Ready { session: Session::new(opened, start_s.unwrap_or(0.0), move || repaint.request_repaint()), is_paused: start_s.is_some(), is_anew: !takes_back }
            });
            // the window may have been closed meanwhile
            let _ = sender.send(ready);
            ctx.request_repaint();
        });
        self.opening = Some(receiver);
    }

    fn receive_recording(&mut self) {
        let Some(result) = self.opening.as_ref().and_then(|receiver| receiver.try_recv().ok()) else { return };
        self.opening = None;
        match result {
            Ok(Ready { mut session, is_paused, is_anew }) => {
                self.recent_recordings.retain(|recent| *recent != session.path);
                self.recent_recordings.insert(0, session.path.clone());
                self.recent_recordings.truncate(8);
                self.status = session.take_opening_message();
                if !is_paused && !self.is_automated() {
                    session.player.play(true);
                }
                // orders given while the other one was being opened
                if let Some(former) = &self.session {
                    self.keeper.keep(former);
                    if !is_anew {
                        session.take_over(former);
                    }
                }
                self.keeper.begin(&session, is_anew);
                self.hold(Some(session));
            }
            Err(e) => {
                self.status = Some((tr!("The recording could not be opened: {error}", error = e), true));
                if self.session.is_none() {
                    self.welcome.open();
                }
            }
        }
    }

    /// Nothing is open any more, and nothing is asked: what was shared is over.
    pub fn close_session(&mut self) {
        self.hold(None);
    }

    /// A mission that was joined, in place of what was open. It is no file: it is not among the recent ones.
    pub fn receive_mission(&mut self, mut session: Session) {
        if let Some(former) = &self.session {
            self.keeper.keep(former);
        }
        // a recording that was being opened would take its place
        self.opening = None;
        self.welcome.close();
        self.status = session.take_opening_message();
        self.hold(Some(session));
    }

    /// Puts a recording in place of the one that was open, of which nothing stays; or none.
    fn hold(&mut self, mut session: Option<Session>) {
        if let (Some(session), Some(procedures)) = (&mut session, &self.procedures) {
            session.take_procedures(procedures);
        }
        let former_north_deg = self.preferences.north_deg(&self.chart);
        self.chart = session.as_ref().map_or_else(|| self.published_chart.clone(), |session| session.chart.clone());
        // each map has a north of its own: the scope keeps the rotation it was given
        self.view.turn(self.preferences.north_deg(&self.chart) - former_north_deg);
        self.map_shapes = MapShapes::new(&self.chart);
        if let Some(session) = session.as_ref().filter(|session| !session.is_live()) {
            self.welcome.remember(session, &self.chart);
        }
        self.map_shapes.rings_centre = session.as_ref().and_then(Session::suggested_centre).unwrap_or_default();
        self.is_view_placed = false;
        self.session = session;
        control::sectors::load(self);
        control::opened(self);
    }

    /// Reads the file of the user's group and keeps where it is; none: forgets it. What is already open takes it at once.
    pub fn take_procedures(&mut self, path: Option<PathBuf>) {
        let read = path.as_ref().map(|path| std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|text| Procedures::read(&text)));
        self.procedures = match read.transpose() {
            Ok(procedures) => procedures,
            Err(e) => {
                self.status = Some((tr!("The local procedures could not be read: {error}", error = e), true));
                return;
            }
        };
        self.preferences.procedures = path.map(|path| std::path::absolute(&path).unwrap_or(path));
        if let (Some(session), Some(procedures)) = (&mut self.session, &self.procedures) {
            session.take_procedures(procedures);
            self.follow_chart();
        }
    }

    /// Looks for the map of DCS again, for what is open.
    pub fn read_dcs(&mut self) {
        if let Some(session) = &mut self.session {
            session.read_dcs();
            self.follow_chart();
        }
    }

    /// The chart of the session was changed: what is drawn from it follows.
    fn follow_chart(&mut self) {
        let Some(session) = &self.session else { return };
        self.chart = session.chart.clone();
        let rings_centre = self.map_shapes.rings_centre;
        self.map_shapes = MapShapes::new(&self.chart);
        self.map_shapes.rings_centre = rings_centre;
        control::sectors::load(self);
    }

    /// Asks the radars for what this view shows, and for nothing else.
    fn wish(&mut self) {
        let wishes = match self.mode {
            Mode::Inspector => self.inspector.wishes(),
            Mode::Control => Wishes { watched: crate::raw_video::watched(self), ..Wishes::default() },
            // the truth: asked for once the mission is over
            Mode::Debrief => Wishes { explained: debrief::explained(self), ..Wishes::default() },
            _ => Wishes::default(),
        };
        if let Some(session) = &mut self.session {
            session.wish(wishes);
        }
    }

    /// Nothing that is on show is still being worked out: for the pictures of a check.
    fn are_pictures_ready(&self) -> bool {
        self.session.as_ref().is_none_or(Session::is_answered) && !(self.mode == Mode::Inspector && self.inspector.is_late()) && !(self.mode == Mode::Coverage && self.coverage.is_late())
    }

    // ---------------- actions ----------------

    /// The view of the scope that is shown, or of the one that Control will show.
    pub fn view_on_show(&self) -> &View {
        match self.mode {
            Mode::Coverage => self.coverage.view(),
            Mode::Inspector => self.inspector.view(),
            _ => &self.view,
        }
    }

    /// And whether it is placed.
    pub fn view_on_show_mut(&mut self) -> (&mut View, &mut bool) {
        if self.mode == Mode::Coverage { self.coverage.view_mut() } else { (&mut self.view, &mut self.is_view_placed) }
    }

    /// The airport nearest to the middle of the scope, its runway across it.
    fn show_airport(&mut self) {
        let chart = self.chart.clone();
        let view = self.view_on_show_mut().0;
        let nearest = chart.airfields.iter().min_by(|a, b| distance_m(a.position, view.centre).total_cmp(&distance_m(b.position, view.centre)));
        if let Some(airfield) = nearest {
            view.centre = airfield.position;
            view.metres_per_point = airfield.runway.length_ft * METRES_PER_FOOT * 1.2 / f64::from(view.rect.size().min_elem().max(100.0));
        }
    }

    /// Where the selected flight goes next, by its plan.
    fn next_sector_of_selected(&self) -> Option<String> {
        let contact = self.session.as_ref()?.contact(self.selected.as_ref()?)?;
        let plan = contact.plan.as_ref()?;
        // together, somebody must be there, who may be oneself with another position
        let is_there = |sector: &String| shared::view(self).is_none_or(|shared| shared.room.holder(sector).is_some() && contact.work.handover.holder.as_ref() != Some(sector));
        Some(plan.next_sector.clone()).filter(|sector| !sector.is_empty()).filter(is_there)
    }

    /// Whether it can run now.
    pub fn is_available(&self, action: Action) -> bool {
        use Action::*;
        let shared = shared::view(self);
        let selected = || self.session.as_ref().zip(self.selected.as_ref()).and_then(|(session, subject)| session.contact(subject));
        if action.declared_identity().is_some() {
            return selected().is_some();
        }
        let has_scope = matches!(self.mode, Mode::Control | Mode::Coverage | Mode::Debrief);
        match action {
            // one is always in the present, and nobody closes it by accident
            CloseRecording | PlayPause | Faster | Slower | JumpBack | JumpForward if shared.is_some() || self.shared.is_joining() => false,
            CloseRecording | PlayPause | Faster | Slower | JumpBack | JumpForward | CommandLine | SaveExercise => self.session.is_some(),
            WorkTogether => shared.is_none() && !self.shared.is_joining() || self.shared.is_hosting(),
            JoinSession => !self.shared.is_hosting(),
            ChoosePosition | LeaveSession | ToolDraw | WriteMessage | TellOfAirfield => shared.is_some(),
            PointOut => shared.is_some() && selected().is_some(),
            CheckIn => shared.is_some_and(|shared| !shared.room.areas.is_empty() && shared.own().is_some()) && selected().is_some(),
            CheckOut => shared.is_some() && selected().is_some_and(|contact| contact.work.handover.check_in.is_some()),
            OpenRecording | Connect | Practise if self.shared.is_hosting() && action != Connect => false,
            CentreOnPosition => has_scope && self.session.is_some(),
            // the pictures of a shared session come made: nothing of what the radars receive is with them
            InspectRadar | ToggleRawVideo if shared.is_some() => false,
            InspectRadar => self.session.as_ref().is_some_and(|session| !session.picture().radars.is_empty()),
            ShowAirport => has_scope && !self.chart.airfields.is_empty(),
            ZoomIn | ZoomOut | NorthUp | RotateLeft | RotateRight => has_scope,
            HidePanels => self.mode != Mode::Labels,
            ForgetOrders => self.session.as_ref().is_some_and(Session::has_orders),
            Assume => selected().is_some_and(|contact| contact.work.state != ControlState::Assumed),
            Release => selected().is_some_and(|contact| contact.work.state != ControlState::NotConcerned),
            Transfer => selected().is_some_and(|contact| !crate::work::sectors_to_transfer_to(self, contact).is_empty()),
            // the label editor has its own
            Undo | Redo if self.mode == Mode::Labels => true,
            Undo => self.session.as_ref().is_some_and(|session| session.last_step().is_some()),
            Redo => self.session.as_ref().is_some_and(|session| session.next_step().is_some()),
            // the box that says what one acknowledges is in Control
            AcknowledgeConflict if self.mode != Mode::Control => false,
            AcknowledgeConflict => self.session.as_ref().is_some_and(|session| session.alert().is_some()) || self.control.alerts.has_emergency(),
            SaveProfile => labels::is_changed(self),
            _ => true,
        }
    }

    fn run(&mut self, ctx: &egui::Context, action: Action) {
        use Action::*;
        if let Some(identity) = action.declared_identity() {
            return self.order(Order::declare(identity));
        }
        match action {
            OpenRecording => {
                let dialog = rfd::FileDialog::new().add_filter(tr!("Tacview recordings"), &["acmi", "zip", "txt"]);
                if let Some(path) = dialog.pick_file() {
                    self.open_file(ctx, &path);
                }
            }
            CloseRecording => {
                if let Some(session) = &self.session {
                    self.keeper.keep(session);
                }
                self.hold(None);
                self.welcome.open();
            }
            Practise => self.practise(ctx),
            Connect if self.shared.is_hosting() => shared::open_dialog(self),
            Connect if shared::view(self).is_some() => shared::leave_dialog(self),
            Connect => connect::open(self),
            WorkTogether => shared::open_dialog(self),
            JoinSession => shared::join_dialog(self),
            ChoosePosition => shared::positions_dialog(self),
            LeaveSession => shared::leave_dialog(self),
            PointOut => crate::work::ask_beside(self, crate::work::MenuKind::PointOut),
            CheckIn => {
                if let Some(subject) = self.selected.clone() {
                    shared::check_in::open(self, &subject);
                }
            }
            CheckOut => self.order(Order::CheckOut),
            WriteMessage => {
                self.mode = Mode::Control;
                self.panels_hidden = false;
                self.panels().show(Panel::Messages as usize);
                self.shared.messages.asks_focus = true;
            }
            TellOfAirfield => shared::fields::open(self, None),
            ConnectRadio => control::srs_radio::open(self, ctx),
            ShowWelcome => self.welcome.open(),
            SaveExercise => {
                if let Some(status) = self.session.as_ref().and_then(saved_session::save_exercise_as) {
                    self.status = Some(status);
                }
            }
            ForgetOrders => {
                if let Some(session) = &mut self.session {
                    session.forget_orders();
                    self.keeper.forget(session);
                    self.status = Some((tr!("What you did on this recording is forgotten").to_string(), false));
                }
            }
            SaveProfile => labels::save(self),
            Exit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            ZoomIn | ZoomOut => {
                let (view, _) = self.view_on_show_mut();
                view.zoom_at(if action == ZoomIn { 1.25 } else { 0.8 }, view.rect.center());
            }
            CentreOnPosition => *self.view_on_show_mut().1 = false,
            ShowAirport => self.show_airport(),
            NorthUp => {
                let north_deg = self.preferences.north_deg(&self.chart).rem_euclid(360.0);
                self.view_on_show_mut().0.up_deg = north_deg;
            }
            RotateLeft => self.view_on_show_mut().0.turn(-10.0),
            RotateRight => self.view_on_show_mut().0.turn(10.0),
            SaveView => views::ask_name(self),
            LargerInterface => self.preferences.enlarge(),
            SmallerInterface => self.preferences.reduce(),
            UsualInterfaceSize => self.preferences.interface_size = 100,
            HidePanels => self.panels_hidden = !self.panels_hidden,
            ToggleSectorInbound => self.control.floating.toggle(FloatingWindow::SectorInbound),
            ToggleFinal => self.control.floating.toggle(FloatingWindow::Final),
            ToggleAlerts => self.control.floating.toggle(FloatingWindow::Alerts),
            ToggleRawVideo => {
                // its window is over the scope of Control
                if self.mode != Mode::Control {
                    self.mode = Mode::Control;
                    if self.control.floating.is_open(FloatingWindow::RawVideo) {
                        return;
                    }
                }
                crate::raw_video::toggle(self);
            }
            ShowControl => self.mode = Mode::Control,
            ShowLabels => self.mode = Mode::Labels,
            ShowCoverage => self.mode = Mode::Coverage,
            ShowApproach => self.mode = Mode::Approach,
            ShowDebrief => self.mode = Mode::Debrief,
            InspectRadar if self.mode == Mode::Inspector => inspector::close(self),
            InspectRadar => inspector::open(self, None, None),
            ToolSelect => self.work.set_tool(Tool::Select),
            ToolMeasure => self.work.set_tool(Tool::Measure),
            ToolSeparation => self.work.set_tool(Tool::Separation),
            ToolCircle => self.work.set_tool(Tool::Circle),
            ToolDraw => self.work.set_tool(Tool::Draw),
            ToggleRelief => self.layers.relief = !self.layers.relief,
            ToggleRings => self.layers.rings = !self.layers.rings,
            ToggleBearings => self.layers.bearings = !self.layers.bearings,
            ToggleSectors => self.layers.sectors = !self.layers.sectors,
            TogglePoints => self.layers.points = !self.layers.points,
            ToggleRadars => self.layers.radars = Some(!self.layers.shows_radars(self.profile.symbols)),
            ToggleGround => self.layers.ground = !self.layers.ground,
            ToggleHistory => self.layers.history = !self.layers.history,
            ToggleVectors => self.layers.vectors = !self.layers.vectors,
            ToggleLevels => self.layers.levels.is_on = !self.layers.levels.is_on,
            ReplaceLabels => self.traffic.put_labels_back(),
            Assume => self.order(Order::Assume),
            Transfer => match self.next_sector_of_selected() {
                Some(sector) => self.order(Order::Transfer(sector)),
                None => crate::work::ask_sector(self),
            },
            Release => self.order(Order::Release),
            Undo | Redo if self.mode == Mode::Labels => labels::undo_or_redo(self, action == Redo),
            Undo | Redo => crate::work::undo_or_redo(self, action == Redo),
            AcknowledgeConflict => match &mut self.session {
                Some(session) if session.alert().is_some() => session.acknowledge(),
                _ => self.control.alerts.acknowledge(),
            },
            PlayPause | Faster | Slower | JumpBack | JumpForward => self.run_playback(action),
            CommandLine => {
                // the other views have none: the field would take the keyboard once one is back
                if !matches!(self.mode, Mode::Control | Mode::Approach) {
                    self.mode = Mode::Control;
                }
                self.work.focus_command_line();
            }
            CommandPalette => self.work.search.open(),
            Plugins => self.plugins.is_open = true,
            Preferences => self.preferences_open = true,
            Shortcuts => self.shortcuts_open = true,
            About => self.about_open = true,
            DeclarePending | DeclareUnknown | DeclareAssumedFriend | DeclareFriend | DeclareNeutral | DeclareSuspect | DeclareHostile => {}
        }
    }

    fn run_playback(&mut self, action: Action) {
        let Some(session) = &self.session else { return };
        let (player, moment) = (&session.player, &session.moment);
        match action {
            Action::PlayPause => player.play(!moment.is_playing),
            Action::Faster => player.set_speed((moment.speed * 2).min(32)),
            Action::Slower => player.set_speed((moment.speed / 2).max(1)),
            Action::JumpBack => player.jump(session.time_s() - 30.0),
            Action::JumpForward => player.jump(session.time_s() + 30.0),
            _ => {}
        }
    }

    /// Gives an order to the selected flight.
    fn order(&mut self, order: Order) {
        if let Some(subject) = self.selected.clone() {
            crate::work::give(self, &subject, order);
        }
    }

    // ---------------- bars ----------------

    fn menu_groups(&mut self, ui: &mut Ui, groups: &[&[Action]]) {
        for (i, group) in groups.iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            for &action in *group {
                let shortcut = self.keymap.text(ui.ctx(), action);
                if ui::bars::menu_line(ui, action.icon(), action.label(), shortcut, self.is_available(action), self.is_on(action)).clicked() {
                    self.pending.push(action);
                }
            }
        }
    }

    /// The order that would be taken back, or given again, in words.
    fn undo_lines(&mut self, ui: &mut Ui) {
        for action in [Action::Undo, Action::Redo] {
            let step = crate::work::step_text(self, action == Action::Redo).filter(|_| self.mode != Mode::Labels);
            let label = match step {
                Some(order) if action == Action::Undo => tr!("Undo: {order}", order = order),
                Some(order) => tr!("Redo: {order}", order = order),
                None => action.label().to_string(),
            };
            if ui::bars::menu_line(ui, action.icon(), &label, self.keymap.text(ui.ctx(), action), self.is_available(action), false).clicked() {
                self.pending.push(action);
            }
        }
        ui.separator();
    }

    /// Whether what it switches is on.
    pub fn is_on(&self, action: Action) -> bool {
        use Action::*;
        if let Some(identity) = action.declared_identity() {
            // the present one is marked
            let contact = self.session.as_ref().zip(self.selected.as_ref()).and_then(|(session, subject)| session.contact(subject));
            return contact.is_some_and(|contact| contact.work.declaration.as_ref().map_or(Identity::Pending, |declaration| declaration.identity) == identity);
        }
        match action {
            ShowControl => self.mode == Mode::Control,
            ShowLabels => self.mode == Mode::Labels,
            ShowCoverage => self.mode == Mode::Coverage,
            ShowApproach => self.mode == Mode::Approach,
            ShowDebrief => self.mode == Mode::Debrief,
            InspectRadar => self.mode == Mode::Inspector,
            ToolSelect => self.work.tool == Tool::Select,
            ToolMeasure => self.work.tool == Tool::Measure,
            ToolSeparation => self.work.tool == Tool::Separation,
            ToolCircle => self.work.tool == Tool::Circle,
            ToolDraw => self.work.tool == Tool::Draw,
            ToggleRelief => self.layers.relief,
            ToggleRings => self.layers.rings,
            ToggleBearings => self.layers.bearings,
            ToggleSectors => self.layers.sectors,
            TogglePoints => self.layers.points,
            ToggleRadars => self.layers.shows_radars(self.profile.symbols),
            ToggleGround => self.layers.ground,
            ToggleHistory => self.layers.history,
            ToggleVectors => self.layers.vectors,
            ToggleLevels => self.layers.levels.is_on,
            HidePanels => self.panels_hidden,
            ToggleSectorInbound => self.control.floating.is_open(FloatingWindow::SectorInbound),
            ToggleFinal => self.control.floating.is_open(FloatingWindow::Final),
            ToggleAlerts => self.control.floating.is_open(FloatingWindow::Alerts),
            ToggleRawVideo => self.control.floating.is_open(FloatingWindow::RawVideo),
            _ => false,
        }
    }

    /// And after them the notice of the missing layers. Returns the right end of the last title.
    fn menus(&mut self, ui: &mut Ui) -> f32 {
        use Action::*;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.spacing_mut().button_padding = egui::vec2(8.0, 3.0);
            let titles = [
                ui.menu_button(tr!("File"), |ui| self.file_menu(ui)).response,
                ui.menu_button(tr!("View"), |ui| {
                    self.menu_groups(ui, &[&[ShowControl, ShowLabels, ShowCoverage, ShowApproach, ShowDebrief], &[ZoomIn, ZoomOut, CentreOnPosition, ShowAirport], &[RotateLeft, RotateRight, NorthUp]]);
                    ui.separator();
                    ui.menu_button((ui::bars::menu_icon(None), tr!("Saved Views")), |ui| views::menu(self, ui));
                    ui.separator();
                    self.menu_groups(ui, &[&[ToggleSectorInbound, ToggleFinal, ToggleAlerts, ToggleRawVideo], &[LargerInterface, SmallerInterface, UsualInterfaceSize]]);
                    ui.separator();
                    // Labels has columns of its own
                    ui.add_enabled_ui(self.mode != Mode::Labels, |ui| ui.menu_button((ui::bars::menu_icon(None), tr!("Panels")), |ui| self.panels_menu(ui)));
                    self.menu_groups(ui, &[&[HidePanels]]);
                })
                .response,
                // it stays open while one tries
                MenuButton::new(tr!("Radar")).config(MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)).ui(ui, |ui| self.radar_menu(ui)).0,
                ui.menu_button(tr!("Traffic"), |ui| {
                    self.undo_lines(ui);
                    self.menu_groups(ui, &[&[Assume, Transfer, PointOut, Release], &[CheckIn, CheckOut]]);
                    ui.menu_button((ui::bars::menu_icon(None), tr!("Identity")), |ui| self.menu_groups(ui, &[&Action::DECLARE]));
                    ui.separator();
                    self.menu_groups(ui, &[&[AcknowledgeConflict], &[ToggleHistory, ToggleVectors, ToggleLevels, ReplaceLabels]]);
                })
                .response,
                ui.menu_button(tr!("Tools"), |ui| self.menu_groups(ui, &[&[ToolSelect, ToolMeasure, ToolSeparation, ToolCircle], &[CommandLine], &[Plugins]])).response,
                ui.menu_button(tr!("Session"), |ui| self.menu_groups(ui, &[&[WorkTogether, JoinSession], &[ChoosePosition, WriteMessage, TellOfAirfield, ToolDraw], &[LeaveSession], &[PlayPause, Slower, Faster], &[JumpBack, JumpForward], &[ForgetOrders]])).response,
                ui.menu_button(tr!("Help"), |ui| self.menu_groups(ui, &[&[ShowWelcome, CommandPalette, Shortcuts], &[About]])).response,
            ];
            ui::bars::open_menus_on_hover(ui, &titles);
            let menus_right = titles[titles.len() - 1].rect.right();
            crate::missing::notice(self, ui).unwrap_or(menus_right)
        })
        .inner
    }

    fn radar_menu(&mut self, ui: &mut Ui) {
        bars::layers(self, ui);
        ui.separator();
        let asked = self.pending.len();
        self.menu_groups(ui, &[&[Action::ToggleRawVideo, Action::InspectRadar]]);
        // the layers keep it open while one tries
        if self.pending.len() > asked {
            ui.close();
        }
    }

    /// Those of the view that is shown: one that was closed comes back from here.
    fn panels_menu(&mut self, ui: &mut Ui) {
        let mode = self.mode;
        for panel in Panel::ALL.into_iter().filter(|&panel| mode.has_panel(panel)) {
            let is_shown = !self.panels_hidden && self.panels().state(panel as usize).open;
            // one that has nothing to say of this recording is put aside
            let is_useful = crate::panels::has_something(self, panel);
            // an empty place for a plugin is nothing to choose
            if panel.plugin_slot().is_some() && !is_useful {
                continue;
            }
            let title = panel.plugin_slot().map_or_else(|| panel.title(), |slot| self.plugins.title(slot));
            if ui::bars::menu_line(ui, None, title, String::new(), is_useful, is_shown && is_useful).clicked() {
                if is_shown {
                    self.panels().toggle(panel as usize);
                } else {
                    self.panels_hidden = false;
                    self.panels().show(panel as usize);
                }
            }
        }
        ui.separator();
        if ui::bars::menu_line(ui, None, tr!("Put Panels Back"), String::new(), true, false).clicked() {
            self.panels_hidden = false;
            *self.panels() = mode.panels();
        }
    }

    fn file_menu(&mut self, ui: &mut Ui) {
        use Action::*;
        self.menu_groups(ui, &[&[OpenRecording, Connect, ConnectRadio, Practise], &[WorkTogether, JoinSession]]);
        ui.add_enabled_ui(!self.recent_recordings.is_empty(), |ui| {
            ui.menu_button((ui::bars::menu_icon(None), tr!("Open Recent")), |ui| {
                for recent in self.recent_recordings.clone() {
                    let name = recent.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    if ui::bars::menu_line(ui, None, &name, String::new(), true, false).on_hover_text(recent.display().to_string()).clicked() {
                        self.open_file(&ui.ctx().clone(), &recent);
                    }
                }
            });
        });
        self.menu_groups(ui, &[&[CloseRecording], &[SaveExercise, SaveProfile], &[Preferences], &[Exit]]);
    }

    fn title(&self) -> String {
        match (&self.session, self.mode) {
            (_, Mode::Labels) => format!("WaveCtrl — {}", tr!("{name} profile", name = self.profile.name)),
            (_, Mode::Coverage) => format!("WaveCtrl — {}", tr!("Radar coverage")),
            (_, Mode::Approach) => format!("WaveCtrl — {}", tr!("Precision approach")),
            (_, Mode::Inspector) => format!("WaveCtrl — {}", tr!("Radar inspector")),
            (Some(session), Mode::Debrief) => format!("WaveCtrl — {}", tr!("Debrief of {title}", title = session.title)),
            (Some(session), _) => {
                let title = session.shared.as_ref().map(|shared| shared.room.name.as_str()).filter(|name| !name.is_empty()).unwrap_or(&session.title);
                format!("WaveCtrl — {title}")
            }
            (None, _) => "WaveCtrl".into(),
        }
    }

    // ---------------- dialogs ----------------

    fn about(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let (close_clicked, x_clicked) = dialog::modal(ctx, "about", 380.0, DialogHeader::new(Action::About.label()), |ui| {
            dialog::body(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Image::new(title_bar::LOGO).fit_to_exact_size(egui::vec2(40.0, 40.0)));
                    ui.vertical(|ui| {
                        ui.label(RichText::new(format!("WaveCtrl {}", crate::VERSION)).font(theme::semibold(14.0)));
                        dialog::hint(ui, tr!("Air traffic control for DCS and other simulators"));
                    });
                });
                dialog::hint(ui, &tr!("{time} ms a frame", time = i18n::format_decimal(self.frame_ms as f64, 1)));
                ui.add_space(4.0);
                ui.label(tr!("Free software under the MIT licence."));
                ui.label(tr!("The labels use B612 Mono, under the SIL Open Font License."));
                ui.label(tr!("The mountains and coasts of the theatres are produced using Copernicus WorldDEM-90 © DLR e.V. 2010-2014 and © Airbus Defence and Space GmbH 2014-2018 provided under COPERNICUS by the European Union and ESA; all rights reserved. Airfields: OurAirports. The file NOTICE says more."));
                ui.hyperlink_to("github.com/mariusvn/WaveCtrl", "https://github.com/mariusvn/WaveCtrl");
            });
            dialog::footer(ui, |ui| dialog::button(ui, tr!("Close"), ButtonKind::Plain, true).clicked())
        });
        self.about_open = !(close_clicked || x_clicked || ctx.input(|input| input.key_pressed(Key::Escape)));
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ui::startup::begin_frame(&ctx);
        title_bar::resize_edges(&ctx);
        self.frame_ms = frame.info().cpu_usage.unwrap_or_default() * 1e3;
        self.receive_recording();
        shared::follow(self, &ctx);
        if let Some(session) = &mut self.session {
            session.update();
            // the runway in use may have changed
            if !Arc::ptr_eq(&self.chart, &session.chart) {
                self.chart = session.chart.clone();
            }
            // the inspector lists what no radar sees, to say why
            session.explain(matches!(self.mode, Mode::Debrief | Mode::Inspector));
            self.keeper.follow(session);
        }
        crate::work::follow_names(self);
        crate::plugins::follow(self);
        if let Some(message) = self.keeper.message() {
            self.status = Some(message);
        }
        let has_modal = ctx.memory(|memory| memory.top_modal_layer().is_some());
        let typing = ctx.egui_wants_keyboard_input() || self.work.search.is_open || has_modal;
        let closes_something = self.had_focus || has_modal || egui::Popup::is_any_open(&ctx) || self.work.search.is_open || self.shortcuts_open || self.work.identify.is_some();
        self.is_escape_taken = closes_something || self.welcome.is_open();
        if !typing && let Some(action) = self.keymap.pressed(&ctx) {
            self.pending.push(action);
        }
        if !typing {
            views::follow_keys(self, &ctx);
        }
        views::glide(self, &ctx);
        let bar = |fill| egui::Frame::NONE.fill(fill);
        let title = self.title();
        egui::Panel::top("title").exact_size(title_bar::HEIGHT).show_separator_line(false).frame(egui::Frame::NONE).show_inside(ui, |ui| title_bar::show(ui, &title, |ui| self.menus(ui)));
        egui::Panel::top("information").exact_size(bars::INFORMATION_HEIGHT).show_separator_line(false).frame(bar(theme::BAR)).show_inside(ui, |ui| bars::information(self, ui));
        egui::Panel::bottom("status").exact_size(24.0).show_separator_line(false).frame(bar(theme::STATUS)).show_inside(ui, |ui| bars::status(self, ui));
        self.obstacles.clear();
        egui::CentralPanel::default().frame(bar(theme::MAP_BG)).show_inside(ui, |ui| match self.mode {
            Mode::Control => control::show(self, ui),
            Mode::Labels => labels::show(self, ui),
            Mode::Coverage => coverage::show(self, ui),
            Mode::Approach => approach::show(self, ui),
            Mode::Debrief if self.session.as_ref().is_some_and(Session::is_live) => connect::closed_debrief(self, ui),
            Mode::Debrief => debrief::show(self, ui),
            Mode::Inspector => inspector::show(self, ui),
        });
        self.wish();
        ui::panels::drop_overlay(self, &ctx);
        welcome::show(self, &ctx, closes_something);
        connect::show(self, &ctx);
        shared::show(self, &ctx);
        control::srs_radio::show(self, &ctx);
        if let Some(path) = ctx.input(|input| input.raw.dropped_files.iter().find_map(|file| file.path.clone())).filter(|_| shared::view(self).is_none()) {
            self.open_file(&ctx, &path);
        }
        crate::work::search::show(self, &ctx);
        self.keymap.window(&ctx, &mut self.shortcuts_open);
        self.about(&ctx);
        preferences::show(self, &ctx);
        crate::missing::show(self, &ctx);
        crate::plugins::show(self, &ctx);
        views::save_dialog(self, &ctx);
        // those of the command line are for the recording that is being opened
        if !self.pending.is_empty() && !(self.is_automated() && (self.opening.is_some() || self.shared.is_joining())) {
            for action in std::mem::take(&mut self.pending) {
                if self.is_available(action) {
                    self.run(&ctx, action);
                }
            }
            ctx.request_repaint();
        }
        self.apply_preferences(&ctx);
        self.had_focus = ctx.egui_wants_keyboard_input();
        let is_in_command_line = std::mem::take(&mut self.work.command.has_focus);
        self.takes_tab = self.had_focus && !is_in_command_line || has_modal || self.welcome.is_open() || self.work.identify.is_some();
        // what no radar sees comes after Debrief asked for it
        let is_explained = !matches!(self.mode, Mode::Debrief | Mode::Inspector) || self.session.as_ref().is_none_or(|session| session.moment.is_explained);
        let is_computed = self.session.as_ref().is_none_or(|session| session.moment.computed_part.is_none());
        let script_done = is_computed && self.script.as_ref().is_none_or(Script::done) && self.opening.is_none() && !connect::is_joining(self) && !self.shared.is_joining() && is_explained && self.are_pictures_ready();
        if let Some(screenshot) = &mut self.screenshot {
            // a few frames first: icons load, panels and labels settle
            screenshot.end_frame(&ctx, script_done && ctx.cumulative_frame_nr() > 12);
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        crate::action::read_digits_by_place(&mut raw.events);
        // it plays on the recording of the command line, not while it is being opened
        let is_opening = self.opening.is_some() || connect::is_joining(self) || self.shared.is_joining();
        if let Some(script) = self.script.as_mut().filter(|_| !is_opening) {
            script.feed(raw);
            ctx.request_repaint();
        }
        if !self.takes_tab {
            raw.events.retain(|event| !matches!(event, egui::Event::Key { key: Key::Tab, .. }));
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        for (mode, panels) in Mode::ALL.into_iter().zip(&self.arrangements) {
            storage.set_string(&format!("panels_{mode:?}"), panels.to_setting());
        }
        let recent: Vec<String> = self.recent_recordings.iter().map(|path| path.display().to_string()).collect();
        storage.set_string("recent_recordings", recent.join("\n"));
        storage.set_string("language", self.language_at_next_start.code().into());
        storage.set_string("preferences", self.preferences.to_setting());
        storage.set_string("layers", ron::to_string(&self.layers).unwrap_or_default());
        storage.set_string("saved_views", self.views.to_setting());
        self.welcome.store(storage);
        self.connect.store(storage);
        self.shared.store(storage);
        self.control.srs.store(storage);
        labels::store(self, storage);
    }

    fn on_exit(&mut self) {
        self.shared.stop();
        if let Some(session) = &self.session {
            self.keeper.keep(session);
        }
        self.keeper.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chart_is_read() {
        let chart = ron::from_str::<Chart>(CHART).unwrap().from_nautical();
        for (from, to) in &chart.airways {
            assert!(chart.point(from).is_some() && chart.point(to).is_some(), "{from} {to}");
        }
        assert!(chart.sector("SA").is_some_and(|sector| sector.limits.len() > 2));
    }

    #[test]
    fn the_exercise_of_the_sample_is_read() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/senaki.exercise.ron")).unwrap();
        let exercise: picture::Exercise = ron::from_str(&text).unwrap();
        assert!(exercise.plans.len() == 15 && !exercise.commands.is_empty());
    }
}
