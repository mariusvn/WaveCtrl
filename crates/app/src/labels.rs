//! Labels: the editor of the label profiles, and the profiles saved on this computer.

use crate::app::App;
use egui::Ui;

#[derive(Default)]
pub struct State {}

/// Everything between the information bar and the status bar.
pub fn show(app: &mut App, ui: &mut Ui) {
    let State {} = app.labels;
    ui::panels::message(ui, "");
}

pub fn is_changed(_app: &App) -> bool {
    false
}
pub fn save(_app: &mut App) {}
/// Reads the choice of profile and theme of the last run.
pub fn restore(_app: &mut App, _storage: &dyn eframe::Storage) {}
pub fn store(_app: &App, _storage: &mut dyn eframe::Storage) {}
