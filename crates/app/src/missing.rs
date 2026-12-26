//! What the map cannot show because DCS, or its map, is not on this computer: a yellow notice after the menus, and a window that says
//! what is missing and what to do about it. Everything else of the program works without DCS.

use crate::airspace;
use crate::app::App;
use crate::control::dcs_towers;
use crate::control::sectors;
use egui::{RichText, Ui};
use i18n::tr;
use picture::Chart;
use std::path::{Path, PathBuf};
use ui::dialog::{self, ButtonKind, DialogHeader};
use ui::icons::icon;
use ui::theme;

/// Why the layers of DCS are not there.
#[derive(Clone, PartialEq, Debug)]
pub enum Reason {
    NoDcs,
    /// DCS is in this folder, but not the map, or the recording does not say where it is on it.
    NoMap(PathBuf),
}

/// `has_map`: that of this chart was found. None when nothing is missing, or for an invented chart, which DCS does not have.
pub fn reason(chart: &Chart, has_map: bool) -> Option<Reason> {
    let is_of_dcs = airspace::LAYERS.iter().any(|layer| layer.theatre == chart.name);
    if has_map || !is_of_dcs {
        return None;
    }
    Some(dcs_towers::installations().into_iter().next().map_or(Reason::NoDcs, Reason::NoMap))
}

fn is_told(app: &App) -> bool {
    app.session.as_ref().is_some_and(|session| session.missing.is_some()) || !sectors::unreadable(app).is_empty()
}

/// In yellow after the menus when the map lacks what DCS or a file of the user should give. A click says what to do. Returns its right end.
pub fn notice(app: &mut App, ui: &mut Ui) -> Option<f32> {
    if !is_told(app) {
        return None;
    }
    let text = RichText::new(tr!("Missing Layers")).font(theme::semibold(12.0)).color(theme::WARN);
    let response = ui.button(text).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tr!("Click to see what is missing, and what to do"));
    if response.clicked() {
        app.missing_open = true;
    }
    Some(response.rect.right())
}

/// The folder of DCS, from any folder inside it.
fn folder_of_dcs(chosen: &Path) -> Option<&Path> {
    chosen.ancestors().find(|folder| folder.join("Mods/terrains").is_dir())
}

const WIDTH: f32 = 520.0;

pub fn show(app: &mut App, ctx: &egui::Context) {
    if !app.missing_open {
        return;
    }
    let reason = app.session.as_ref().and_then(|session| session.missing.clone());
    let unreadable = sectors::unreadable(app);
    let header = DialogHeader::new(tr!("Missing Layers")).icon(icon!("warning"), theme::WARN);
    let ((wants_folder, is_closed), x_clicked) = dialog::modal(ctx, "missing-layers", WIDTH, header, |ui| {
        dialog::body(ui, |ui| {
            if let Some(reason) = &reason {
                dialog::label(ui, tr!("Some layers of {theatre} are read from the map of DCS, which was not found:", theatre = app.chart.name));
                dialog::list_box(ui, |ui| {
                    dialog::row(ui, true, None, tr!("Ground of the airports"), false, tr!("only the runway in use is drawn"));
                    dialog::row(ui, false, None, tr!("Frequencies of the airfields"), false, tr!("to be typed in Radio…"));
                    if app.chart.name == "Nevada" {
                        dialog::row(ui, false, None, tr!("Ranges of the NTTR"), false, tr!("restricted areas instead"));
                    }
                });
                ui.add_space(4.0);
                match reason {
                    Reason::NoDcs => {
                        dialog::label(ui, tr!("DCS was not found on this computer. If it is on another disk, or in a folder that this computer can open, choose that folder. DCS does not have to be running."));
                    }
                    Reason::NoMap(folder) => {
                        dialog::label(ui, tr!("DCS is in {folder}, without this map. Install it from the Module Manager of DCS, then open the mission again.", folder = folder.display()));
                        dialog::hint(ui, tr!("If the map is installed, this recording does not say where it is on it: take one that DCS made with Tacview."));
                    }
                }
                dialog::hint(ui, tr!("Without DCS, everything else works: radars, relief, sectors, labels, orders and the radio."));
            }
            if !unreadable.is_empty() {
                dialog::label(ui, tr!("These maps of yours could not be read. Put the file back in its place, or take it out of the Sectors panel:"));
                dialog::list_box(ui, |ui| {
                    for (index, (name, path)) in unreadable.iter().enumerate() {
                        let folder = path.parent().unwrap_or(path).display().to_string();
                        dialog::row(ui, index == 0, None, name, false, &folder);
                    }
                });
            }
            if let Some(problem) = &app.missing_problem {
                dialog::error_line(ui, problem);
            }
        });
        dialog::footer(ui, |ui| {
            let is_closed = dialog::button(ui, tr!("Close"), ButtonKind::Plain, true).clicked();
            let wants_folder = reason.is_some() && dialog::button(ui, tr!("Choose the Folder of DCS…"), ButtonKind::Primary, true).clicked();
            (wants_folder, is_closed)
        })
    });
    if wants_folder && let Some(chosen) = rfd::FileDialog::new().pick_folder() {
        take_folder(app, &chosen);
    }
    if is_closed || x_clicked || !is_told(app) || ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
        (app.missing_open, app.missing_problem) = (false, None);
    }
}

/// Looks for the map there at once, and keeps the folder for the next times.
fn take_folder(app: &mut App, chosen: &Path) {
    let Some(folder) = folder_of_dcs(chosen) else {
        app.missing_problem = Some(tr!("DCS is not in {folder}: its folder has one called Mods.", folder = chosen.display()));
        return;
    };
    app.missing_problem = None;
    dcs_towers::look_in(Some(folder.to_path_buf()));
    app.preferences.dcs_folder = Some(folder.to_path_buf());
    app.read_dcs();
    if app.session.as_ref().is_none_or(|session| session.missing.is_none()) {
        app.status = Some((tr!("The map of DCS was found: its layers are there").to_string(), false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_of_dcs_is_found_from_inside() {
        let root = std::env::temp_dir().join(format!("wavectrl-dcs-{}", std::process::id()));
        std::fs::create_dir_all(root.join("Mods/terrains/Nevada")).unwrap();
        let found = |inside: &str| folder_of_dcs(&root.join(inside)).map(Path::to_path_buf);
        assert_eq!([found(""), found("Mods"), found("Mods/terrains/Nevada")], [Some(root.clone()), Some(root.clone()), Some(root.clone())].map(|folder| folder.map(|folder| folder.components().collect())));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(found(""), None);
    }

    #[test]
    fn only_a_theatre_of_dcs_can_miss_its_map() {
        let chart = |name: &str| Chart { name: name.into(), ..Chart::default() };
        assert!(reason(&chart("Nevada"), false).is_some());
        assert_eq!((reason(&chart("Nevada"), true), reason(&chart("Invented"), false)), (None, None));
    }
}
