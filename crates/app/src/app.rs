//! The window: bars, menus, panels, and what joins them.

use crate::action::Action;
use crate::{Args, title_bar};
use egui::{Key, RichText, Ui};
use i18n::tr;
use ui::automation::{Screenshot, Script};
use ui::bars;
use ui::dialog::{self, ButtonKind, DialogHeader};
use ui::keymap::{Action as _, Keymap};
use ui::palette::Palette;
use ui::theme;

pub struct App {
    keymap: Keymap<Action>,
    /// Actions asked by a menu, a key or a button, run at the end of the frame.
    pending: Vec<Action>,
    command_palette: Option<Palette>,
    shortcuts_open: bool,
    about_open: bool,
    script: Option<Script>,
    screenshot: Option<Screenshot>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, args: Args) -> App {
        theme::apply(&cc.egui_ctx);
        crate::fonts::add_system_fonts(&cc.egui_ctx);
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let automated = args.screenshot.is_some() || args.script.is_some();
        let refuse = |e: String| -> ! {
            eprintln!("wavectrl: {e}");
            std::process::exit(2);
        };
        let script = args.script.as_deref().map(|source| Script::parse(source).unwrap_or_else(|e| refuse(format!("--script: {e}"))));
        let find = |name: &String| Action::ALL.iter().copied().find(|action| action.id() == *name).unwrap_or_else(|| refuse(format!("--exec: unknown action {name}")));
        App {
            // a check must not depend on the user's own keys
            keymap: if automated { Keymap::with_changes(None, "") } else { Keymap::load() },
            pending: args.exec.iter().map(find).collect(),
            command_palette: None,
            shortcuts_open: false,
            about_open: false,
            script,
            screenshot: args.screenshot.map(Screenshot::new),
        }
    }

    fn run(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::Exit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Action::CommandPalette => self.command_palette = Some(Palette::default()),
            Action::Shortcuts => self.shortcuts_open = true,
            Action::About => self.about_open = true,
            _ => {}
        }
    }

    fn menu_groups(&mut self, ui: &mut Ui, groups: &[&[Action]]) {
        for (i, group) in groups.iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            for &action in *group {
                let shortcut = self.keymap.text(ui.ctx(), action);
                if bars::menu_line(ui, action.icon(), action.label(), shortcut, true, false).clicked() {
                    self.pending.push(action);
                }
            }
        }
    }

    /// Returns the right end of the last title.
    fn menus(&mut self, ui: &mut Ui) -> f32 {
        use Action::*;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.spacing_mut().button_padding = egui::vec2(8.0, 3.0);
            let titles = [
                ui.menu_button(tr!("File"), |ui| self.menu_groups(ui, &[&[OpenRecording, CloseRecording], &[Preferences], &[Exit]])).response,
                ui.menu_button(tr!("View"), |ui| self.menu_groups(ui, &[&[ZoomIn, ZoomOut, CentreOnPosition], &[HidePanels]])).response,
                ui.menu_button(tr!("Help"), |ui| self.menu_groups(ui, &[&[CommandPalette, Shortcuts], &[About]])).response,
            ];
            bars::open_menus_on_hover(ui, &titles);
            titles[titles.len() - 1].rect.right()
        })
        .inner
    }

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
                ui.hyperlink_to("github.com/mariusvn/WaveCtrl", "https://github.com/mariusvn/WaveCtrl");
            });
            dialog::footer(ui, |ui| dialog::button(ui, tr!("Close"), ButtonKind::Plain, true).clicked())
        });
        self.about_open = !(close_clicked || x_clicked || ctx.input(|input| input.key_pressed(Key::Escape)));
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ui::startup::begin_frame(&ctx);
        title_bar::resize_edges(&ctx);
        let typing = ctx.egui_wants_keyboard_input() || self.command_palette.is_some() || ctx.memory(|memory| memory.top_modal_layer().is_some());
        if !typing && let Some(action) = self.keymap.pressed(&ctx) {
            self.pending.push(action);
        }
        egui::Panel::top("title").exact_size(title_bar::HEIGHT).show_separator_line(false).frame(egui::Frame::NONE).show_inside(ui, |ui| title_bar::show(ui, "WaveCtrl", |ui| self.menus(ui)));
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(theme::MAP_BG)).show_inside(ui, |_| {});
        let mut palette = self.command_palette.take();
        self.pending.extend(ui::palette::show(&ctx, &mut palette, &self.keymap, |action: Action| (action.icon(), true)));
        self.command_palette = palette;
        self.keymap.window(&ctx, &mut self.shortcuts_open);
        self.about(&ctx);
        if !self.pending.is_empty() {
            for action in std::mem::take(&mut self.pending) {
                self.run(&ctx, action);
            }
            ctx.request_repaint();
        }
        let script_done = self.script.as_ref().is_none_or(Script::done);
        if let Some(screenshot) = &mut self.screenshot {
            // a few frames first: icons load and panels settle
            screenshot.end_frame(&ctx, script_done && ctx.cumulative_frame_nr() > 8);
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Some(script) = self.script.as_mut() {
            script.feed(raw);
            ctx.request_repaint();
        }
    }
}
