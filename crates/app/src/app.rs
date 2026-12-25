//! The window: bars, menus, the five views, and what joins them.

use crate::action::Action;
use crate::control::floating::FloatingWindow;
use crate::mode::Mode;
use crate::session::{self, Opened, Session};
use crate::work::{Tool, WorkState};
use crate::{Args, approach, bars, control, coverage, debrief, labels, title_bar};
use egui::{Key, Rect, RichText, Ui};
use i18n::tr;
use picture::{Chart, Order, Subject};
use scope::label::LabelProfile;
use scope::map::{Layers, MapShapes};
use scope::traffic::Traffic;
use scope::{Theme, View};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use ui::automation::{Screenshot, Script};
use ui::dialog::{self, ButtonKind, DialogHeader};
use ui::keymap::{Action as _, Keymap};
use ui::palette::Palette;
use ui::panels::Panels;
use ui::theme;

const CHART: &str = include_str!("../data/georgia.ron");

pub struct App {
    pub session: Option<Session>,
    opening: Option<Receiver<Result<Opened, String>>>,
    pub chart: Arc<Chart>,
    pub map_shapes: MapShapes,

    /// The scope of Control and Debrief.
    pub view: View,
    /// `view` is placed on the position at the first frame, once the size of the scope is known.
    pub is_view_placed: bool,
    pub traffic: Traffic,
    /// Of the picture that was last drawn.
    pub drawn_time_s: f64,
    pub theme: Theme,
    /// Label profile in use.
    pub profile: LabelProfile,
    pub layers: Layers,
    pub selected: Option<Subject>,
    pub hovered: Option<Subject>,
    /// Floating panels drawn over the scope in the last frame: labels avoid them.
    pub obstacles: Vec<Rect>,

    pub mode: Mode,
    /// One arrangement for each mode.
    pub arrangements: [Panels; 5],
    pub panels_hidden: bool,
    pub work: WorkState,
    pub control: control::State,
    pub labels: labels::State,
    pub coverage: coverage::State,
    pub approach: approach::State,
    pub debrief: debrief::State,

    pub keymap: Keymap<Action>,
    /// Actions asked by a menu, a key or a button, run at the end of the frame.
    pub pending: Vec<Action>,
    command_palette: Option<Palette>,
    shortcuts_open: bool,
    about_open: bool,
    preferences_open: bool,
    language_at_next_start: i18n::Language,
    recent_recordings: Vec<PathBuf>,
    /// Last message of the status bar, and whether it is an error.
    pub status: Option<(String, bool)>,
    /// Time the processor spent on the last frame.
    pub frame_ms: f32,
    /// Seconds after the start of the recording to open it at, paused; asked by the command line.
    at_s: Option<f64>,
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
            chart,
            view: View::default(),
            is_view_placed: false,
            traffic: Traffic::default(),
            drawn_time_s: 0.0,
            theme: Theme::night(),
            profile: LabelProfile::night(),
            layers: Layers::default(),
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
            // a check must not depend on the user's own keys
            keymap: if automated { Keymap::with_changes(None, "") } else { Keymap::load() },
            pending: args.exec.iter().map(find).collect(),
            command_palette: None,
            shortcuts_open: false,
            about_open: false,
            preferences_open: false,
            language_at_next_start: i18n::language(),
            recent_recordings: Vec::new(),
            status: None,
            frame_ms: 0.0,
            at_s: args.at_s,
            script,
            screenshot: args.screenshot.map(Screenshot::new),
        };
        if let Some(storage) = cc.storage.filter(|_| !automated) {
            app.restore(storage);
        }
        if !app.keymap.errors.is_empty() {
            app.status = Some((tr!("keymap.txt: {errors}", errors = app.keymap.errors.join("; ")), true));
        }
        if let Some(path) = &args.recording {
            app.open_file(&cc.egui_ctx, path);
        }
        app
    }

    /// Played by the command line: nothing of the user's is read or written.
    pub fn is_automated(&self) -> bool {
        self.script.is_some() || self.screenshot.is_some()
    }

    fn restore(&mut self, storage: &dyn eframe::Storage) {
        for (mode, panels) in Mode::ALL.into_iter().zip(&mut self.arrangements) {
            panels.restore(&storage.get_string(&format!("panels_{mode:?}")).unwrap_or_default());
        }
        self.recent_recordings = storage.get_string("recent_recordings").unwrap_or_default().lines().map(PathBuf::from).collect();
        labels::restore(self, storage);
    }

    /// Code of the sector the controller holds; without a recording, the first one of the chart.
    pub fn own_sector(&self) -> &str {
        let held = self.session.as_ref().map(|session| session.exercise.position.as_str()).filter(|code| !code.is_empty());
        held.or(self.chart.sectors.first().map(|sector| sector.code.as_str())).unwrap_or_default()
    }

    pub fn panels(&mut self) -> &mut Panels {
        &mut self.arrangements[self.mode as usize]
    }

    // ---------------- recordings ----------------

    pub fn open_file(&mut self, ctx: &egui::Context, path: &Path) {
        let (sender, receiver) = channel();
        let (path, chart, ctx) = (path.to_path_buf(), self.chart.clone(), ctx.clone());
        self.status = Some((tr!("Opening {file}…", file = path.file_name().unwrap_or_default().to_string_lossy()), false));
        std::thread::spawn(move || {
            // the window may have been closed meanwhile
            let _ = sender.send(session::open(&path, &chart));
            ctx.request_repaint();
        });
        self.opening = Some(receiver);
    }

    fn receive_recording(&mut self, ctx: &egui::Context) {
        let Some(result) = self.opening.as_ref().and_then(|receiver| receiver.try_recv().ok()) else { return };
        self.opening = None;
        match result {
            Ok(opened) => {
                self.recent_recordings.retain(|recent| *recent != opened.path);
                self.recent_recordings.insert(0, opened.path.clone());
                self.recent_recordings.truncate(8);
                self.status = (opened.damaged_lines > 0).then(|| (tr!("{count} damaged lines were skipped", count = opened.damaged_lines), true));
                let repaint = ctx.clone();
                let session = Session::new(opened, self.at_s.unwrap_or(0.0), move || repaint.request_repaint());
                if self.at_s.is_none() && !self.is_automated() {
                    session.player.play(true);
                }
                self.traffic = Traffic::default();
                self.selected = None;
                self.hovered = None;
                self.session = Some(session);
                control::opened(self);
            }
            Err(e) => self.status = Some((tr!("The recording could not be opened: {error}", error = e), true)),
        }
    }

    // ---------------- actions ----------------

    /// Whether it can run now.
    pub fn is_available(&self, action: Action) -> bool {
        use Action::*;
        let selected = || self.session.as_ref().zip(self.selected.as_ref()).and_then(|(session, subject)| session.contact(subject));
        match action {
            CloseRecording | PlayPause | Faster | Slower | JumpBack | JumpForward | CentreOnPosition | CommandLine => self.session.is_some(),
            Assume | Transfer => selected().is_some_and(|contact| contact.plan.is_some()),
            DeclareHostile | DeclareUnknown => selected().is_some_and(|contact| contact.plan.is_none()),
            AcknowledgeConflict => self.session.as_ref().is_some_and(|session| session.alert().is_some()),
            SaveProfile => labels::is_changed(self),
            _ => true,
        }
    }

    fn run(&mut self, ctx: &egui::Context, action: Action) {
        use Action::*;
        let scope_centre = self.view.rect.center();
        match action {
            OpenRecording => {
                let dialog = rfd::FileDialog::new().add_filter(tr!("Tacview recordings"), &["acmi", "zip", "txt"]);
                if let Some(path) = dialog.pick_file() {
                    self.open_file(ctx, &path);
                }
            }
            CloseRecording => self.session = None,
            SaveProfile => labels::save(self),
            Exit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            ZoomIn => self.view.zoom_at(1.25, scope_centre),
            ZoomOut => self.view.zoom_at(0.8, scope_centre),
            CentreOnPosition => self.is_view_placed = false,
            NorthUp => self.view.up_deg = 0.0,
            RotateLeft => self.view.turn(-10.0),
            RotateRight => self.view.turn(10.0),
            HidePanels => self.panels_hidden = !self.panels_hidden,
            ToggleSectorInbound => self.control.floating.toggle(FloatingWindow::SectorInbound),
            ToggleFinal => self.control.floating.toggle(FloatingWindow::Final),
            ShowControl => self.mode = Mode::Control,
            ShowLabels => self.mode = Mode::Labels,
            ShowCoverage => self.mode = Mode::Coverage,
            ShowApproach => self.mode = Mode::Approach,
            ShowDebrief => self.mode = Mode::Debrief,
            ToolSelect => self.work.set_tool(Tool::Select),
            ToolMeasure => self.work.set_tool(Tool::Measure),
            ToolSeparation => self.work.set_tool(Tool::Separation),
            ToolCircle => self.work.set_tool(Tool::Circle),
            ToggleRelief => self.layers.relief = !self.layers.relief,
            ToggleRings => self.layers.rings = !self.layers.rings,
            ToggleSectors => self.layers.sectors = !self.layers.sectors,
            TogglePoints => self.layers.points = !self.layers.points,
            ToggleHistory => self.layers.history = !self.layers.history,
            ToggleVectors => self.layers.vectors = !self.layers.vectors,
            ReplaceLabels => self.traffic.put_labels_back(),
            Assume => self.order(Order::Assume),
            Transfer => {
                let next_sector = self.session.as_ref().zip(self.selected.as_ref()).and_then(|(session, subject)| session.contact(subject)?.plan.as_ref().map(|plan| plan.next_sector.clone()));
                if let Some(sector) = next_sector {
                    self.order(Order::Transfer(sector));
                }
            }
            DeclareHostile => self.order(Order::DeclareHostile),
            DeclareUnknown => self.order(Order::DeclareUnknown),
            AcknowledgeConflict => {
                if let Some(session) = &mut self.session {
                    session.acknowledge();
                }
            }
            PlayPause | Faster | Slower | JumpBack | JumpForward => self.run_playback(action),
            CommandLine => self.work.focus_command_line(),
            CommandPalette => self.command_palette = Some(Palette::default()),
            Preferences => self.preferences_open = true,
            Shortcuts => self.shortcuts_open = true,
            About => self.about_open = true,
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
    pub fn order(&mut self, order: Order) {
        if let (Some(session), Some(subject)) = (&mut self.session, &self.selected) {
            session.give(subject, order);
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

    /// Whether what it switches is on.
    pub fn is_on(&self, action: Action) -> bool {
        use Action::*;
        match action {
            ShowControl => self.mode == Mode::Control,
            ShowLabels => self.mode == Mode::Labels,
            ShowCoverage => self.mode == Mode::Coverage,
            ShowApproach => self.mode == Mode::Approach,
            ShowDebrief => self.mode == Mode::Debrief,
            ToolSelect => self.work.tool == Tool::Select,
            ToolMeasure => self.work.tool == Tool::Measure,
            ToolSeparation => self.work.tool == Tool::Separation,
            ToolCircle => self.work.tool == Tool::Circle,
            ToggleRelief => self.layers.relief,
            ToggleRings => self.layers.rings,
            ToggleSectors => self.layers.sectors,
            TogglePoints => self.layers.points,
            ToggleHistory => self.layers.history,
            ToggleVectors => self.layers.vectors,
            HidePanels => self.panels_hidden,
            ToggleSectorInbound => self.control.floating.is_open(FloatingWindow::SectorInbound),
            ToggleFinal => self.control.floating.is_open(FloatingWindow::Final),
            _ => false,
        }
    }

    /// Returns the right end of the last title.
    fn menus(&mut self, ui: &mut Ui) -> f32 {
        use Action::*;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.spacing_mut().button_padding = egui::vec2(8.0, 3.0);
            let titles = [
                ui.menu_button(tr!("File"), |ui| self.file_menu(ui)).response,
                ui.menu_button(tr!("View"), |ui| {
                    self.menu_groups(ui, &[&[ShowControl, ShowLabels, ShowCoverage, ShowApproach, ShowDebrief], &[ZoomIn, ZoomOut, CentreOnPosition], &[RotateLeft, RotateRight, NorthUp], &[ToggleSectorInbound, ToggleFinal], &[HidePanels]]);
                })
                .response,
                ui.menu_button(tr!("Radar"), |ui| self.menu_groups(ui, &[&[ToggleRelief, ToggleRings, ToggleSectors, TogglePoints]])).response,
                ui.menu_button(tr!("Traffic"), |ui| {
                    self.menu_groups(ui, &[&[Assume, Transfer], &[DeclareHostile, DeclareUnknown], &[AcknowledgeConflict], &[ToggleHistory, ToggleVectors, ReplaceLabels]]);
                })
                .response,
                ui.menu_button(tr!("Tools"), |ui| self.menu_groups(ui, &[&[ToolSelect, ToolMeasure, ToolSeparation, ToolCircle], &[CommandLine]])).response,
                ui.menu_button(tr!("Session"), |ui| self.menu_groups(ui, &[&[PlayPause, Slower, Faster], &[JumpBack, JumpForward]])).response,
                ui.menu_button(tr!("Help"), |ui| self.menu_groups(ui, &[&[CommandPalette, Shortcuts], &[About]])).response,
            ];
            ui::bars::open_menus_on_hover(ui, &titles);
            titles[titles.len() - 1].rect.right()
        })
        .inner
    }

    fn file_menu(&mut self, ui: &mut Ui) {
        use Action::*;
        self.menu_groups(ui, &[&[OpenRecording]]);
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
        self.menu_groups(ui, &[&[CloseRecording], &[SaveProfile], &[Preferences], &[Exit]]);
    }

    fn title(&self) -> String {
        match (&self.session, self.mode) {
            (_, Mode::Labels) => format!("WaveCtrl — {}", tr!("{name} profile", name = self.profile.name)),
            (_, Mode::Coverage) => format!("WaveCtrl — {}", tr!("Radar coverage")),
            (_, Mode::Approach) => format!("WaveCtrl — {}", tr!("Precision approach")),
            (Some(session), Mode::Debrief) => format!("WaveCtrl — {}", tr!("Debrief of {title}", title = session.title)),
            (Some(session), _) => format!("WaveCtrl — {}", session.title),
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
                ui.add_space(4.0);
                ui.label(tr!("Free software under the MIT licence."));
                ui.label(tr!("The labels use B612 Mono, under the SIL Open Font License."));
                ui.hyperlink_to("github.com/mariusvn/WaveCtrl", "https://github.com/mariusvn/WaveCtrl");
            });
            dialog::footer(ui, |ui| dialog::button(ui, tr!("Close"), ButtonKind::Plain, true).clicked())
        });
        self.about_open = !(close_clicked || x_clicked || ctx.input(|input| input.key_pressed(Key::Escape)));
    }

    fn preferences(&mut self, ctx: &egui::Context) {
        if !self.preferences_open {
            return;
        }
        let (close_clicked, x_clicked) = dialog::modal(ctx, "preferences", 450.0, DialogHeader::new(Action::Preferences.label().trim_end_matches('…')), |ui| {
            dialog::body(ui, |ui| {
                egui::Grid::new("preferences").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                    dialog::label(ui, tr!("Language"));
                    ui.vertical(|ui| {
                        let mut chosen = i18n::Language::ALL.iter().position(|&language| language == self.language_at_next_start).unwrap_or(0);
                        if dialog::segmented(ui, &mut chosen, &i18n::Language::ALL.map(i18n::Language::native_name)) {
                            self.language_at_next_start = i18n::Language::ALL[chosen];
                        }
                        if self.language_at_next_start != i18n::language() {
                            dialog::hint(ui, tr!("Applied at the next start"));
                        }
                    });
                    ui.end_row();
                });
            });
            dialog::footer(ui, |ui| dialog::button(ui, tr!("Close"), ButtonKind::Plain, true).clicked())
        });
        self.preferences_open = !(close_clicked || x_clicked || ctx.input(|input| input.key_pressed(Key::Escape)));
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ui::startup::begin_frame(&ctx);
        title_bar::resize_edges(&ctx);
        self.frame_ms = frame.info().cpu_usage.unwrap_or_default() * 1e3;
        self.receive_recording(&ctx);
        if let Some(session) = &mut self.session {
            session.update();
        }
        let typing = ctx.egui_wants_keyboard_input() || self.command_palette.is_some() || ctx.memory(|memory| memory.top_modal_layer().is_some());
        if !typing && let Some(action) = self.keymap.pressed(&ctx) {
            self.pending.push(action);
        }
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
            Mode::Debrief => debrief::show(self, ui),
        });
        ui::panels::drop_overlay(self, &ctx);
        if let Some(path) = ctx.input(|input| input.raw.dropped_files.iter().find_map(|file| file.path.clone())) {
            self.open_file(&ctx, &path);
        }
        let mut palette = self.command_palette.take();
        self.pending.extend(ui::palette::show(&ctx, &mut palette, &self.keymap, |action: Action| (action.icon(), self.is_available(action))));
        self.command_palette = palette;
        self.keymap.window(&ctx, &mut self.shortcuts_open);
        self.about(&ctx);
        self.preferences(&ctx);
        // those of the command line are for the recording that is being opened
        if !self.pending.is_empty() && !(self.is_automated() && self.opening.is_some()) {
            for action in std::mem::take(&mut self.pending) {
                if self.is_available(action) {
                    self.run(&ctx, action);
                }
            }
            ctx.request_repaint();
        }
        let script_done = self.script.as_ref().is_none_or(Script::done) && self.opening.is_none();
        if let Some(screenshot) = &mut self.screenshot {
            // a few frames first: icons load, panels and labels settle
            screenshot.end_frame(&ctx, script_done && ctx.cumulative_frame_nr() > 12);
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // it plays on the recording of the command line, not while it is being opened
        let is_opening = self.opening.is_some();
        if let Some(script) = self.script.as_mut().filter(|_| !is_opening) {
            script.feed(raw);
            ctx.request_repaint();
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        for (mode, panels) in Mode::ALL.into_iter().zip(&self.arrangements) {
            storage.set_string(&format!("panels_{mode:?}"), panels.to_setting());
        }
        let recent: Vec<String> = self.recent_recordings.iter().map(|path| path.display().to_string()).collect();
        storage.set_string("recent_recordings", recent.join("\n"));
        storage.set_string("language", self.language_at_next_start.code().into());
        labels::store(self, storage);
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
