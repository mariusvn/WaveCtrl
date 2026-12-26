//! The airspace of the theatre and the maps of the user, as the layers of a drawing program: the first of the list is above the others. Each
//! can be hidden and moved by its grip, and those of the user taken out. They are drawn with the sectors, whose switch and brightness are
//! theirs too.

use super::draw;
use crate::airspace::{self, Kind, Layer};
use crate::app::App;
use crate::widgets;
use egui::{Align2, Color32, Rect, Sense, Ui, Vec2, pos2};
use i18n::tr;
use picture::MapFile;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use ui::{icon, icons, theme};

/// What `Preferences` keeps of a map.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct MapChoice {
    /// Of a file, absolute. One of the program's is its key (`Layer::key`), never absolute.
    pub path: PathBuf,
    pub is_shown: bool,
}

impl MapChoice {
    fn layer(&self) -> Option<&'static Layer> {
        airspace::LAYERS.iter().find(|layer| *self.path == *layer.key())
    }

    /// "Class B" for "Class B.geojson".
    fn name(&self) -> String {
        self.layer().map_or_else(|| self.path.file_stem().unwrap_or_default().to_string_lossy().into_owned(), |layer| layer.kind.title().to_string())
    }
}

#[derive(Default)]
pub struct State {
    /// What each of `Preferences::maps` holds, in the same order: empty for a file that could not be read, none for the airspace of another
    /// theatre, which the list leaves out.
    files: Vec<Option<MapFile>>,
    dragged: Option<usize>,
}

/// Reads those that the preferences keep, and the airspace of the theatre that was opened. A file that cannot be read stays in the list: it
/// may be on a disk that is away.
pub fn load(app: &mut App) {
    let has_ranges = app.session.as_ref().is_some_and(|session| session.ranges.is_some());
    let mut maps = std::mem::take(&mut app.preferences.maps);
    for layer in airspace::LAYERS.iter().filter(|layer| layer.theatre == app.chart.name) {
        if maps.iter().all(|map| *map.path != *layer.key()) && (layer.kind != Kind::Ranges || has_ranges) {
            maps.push(MapChoice { path: layer.key().into(), is_shown: layer.kind.is_shown_at_first(has_ranges) });
        }
    }
    app.sectors.files = maps.iter().map(|map| read(app, map)).collect();
    app.preferences.maps = maps;
    place(app);
}

/// Puts one above the others. One that is there already is read again.
pub fn add(app: &mut App, path: PathBuf) {
    // it is found again from any folder
    let map = MapChoice { path: std::path::absolute(&path).unwrap_or(path), is_shown: true };
    if let Some(index) = app.preferences.maps.iter().position(|known| known.path == map.path) {
        remove(app, index);
    }
    let file = read(app, &map);
    app.sectors.files.insert(0, file);
    app.preferences.maps.insert(0, map);
    place(app);
}

/// By longitudes and latitudes, but for the ranges, whose lines `place` adds.
fn read(app: &mut App, map: &MapChoice) -> Option<MapFile> {
    if !map.path.is_absolute() {
        let layer = map.layer().filter(|layer| layer.theatre == app.chart.name)?;
        let is_here = layer.kind != Kind::Ranges || app.session.as_ref().is_some_and(|session| session.ranges.is_some());
        return is_here.then(|| MapFile::read(layer.text).unwrap_or_default());
    }
    let read = std::fs::read_to_string(&map.path).map_err(|e| e.to_string()).and_then(|text| MapFile::read(&text));
    Some(read.unwrap_or_else(|e| {
        app.status = Some((tr!("The map {name} could not be read: {error}", name = map.name(), error = e), true));
        MapFile::default()
    }))
}

/// The files of the user that gave nothing: their names and where they should be.
pub fn unreadable(app: &App) -> Vec<(String, PathBuf)> {
    let is_empty = |file: &Option<MapFile>| file.as_ref().is_some_and(|file| file.lines.is_empty() && file.names.is_empty());
    let empty = app.sectors.files.iter().zip(&app.preferences.maps).filter(|(file, map)| map.path.is_absolute() && is_empty(file));
    empty.map(|(_, map)| (map.name(), map.path.clone())).collect()
}

fn remove(app: &mut App, index: usize) {
    app.preferences.maps.remove(index);
    app.sectors.files.remove(index);
    place(app);
}

/// Gives the scope those that are shown, on the chart that is open, the lowest first.
pub fn place(app: &mut App) {
    // together, the areas have their names and their states: those of the map would lie on them
    let has_areas = crate::shared::view(app).is_some_and(|shared| !shared.guest.room().1.areas.is_empty());
    let shown = app.sectors.files.iter().zip(&app.preferences.maps).filter(|(_, map)| map.is_shown);
    let placed = shown.rev().filter_map(|(file, map)| {
        let mut placed = file.as_ref()?.on(&app.chart);
        if map.layer().is_some_and(|layer| layer.kind == Kind::Ranges)
            && let Some(ranges) = app.session.as_ref().and_then(|session| session.ranges.as_ref())
        {
            placed.lines.extend(ranges.lines.iter().cloned());
        }
        if has_areas && map.layer().is_some_and(|layer| matches!(layer.kind, Kind::Ranges | Kind::Restricted)) {
            placed.names.clear();
        }
        Some(placed)
    });
    app.map_shapes.files = placed.collect();
}

/// Those of the list, by their number in the preferences.
fn listed(app: &App) -> Vec<usize> {
    (0..app.sectors.files.len()).filter(|&index| app.sectors.files[index].is_some()).collect()
}

pub fn note(app: &App) -> String {
    let listed = listed(app);
    let shown = if app.layers.sectors { listed.iter().filter(|&&index| app.preferences.maps[index].is_shown).count() } else { 0 };
    if listed.is_empty() { String::new() } else { tr!("{shown} of {all} shown", shown = shown, all = listed.len()) }
}

const ROW_HEIGHT: f32 = 26.0;

fn grip_id(index: usize) -> egui::Id {
    egui::Id::new(("sector-grip", index))
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let listed = listed(app);
    let count = listed.len();
    if count == 0 {
        ui::panels::message(ui, tr!("Airspace or ranges, from GeoJSON files"));
    }
    let (mut switched, mut removed, mut moved) = (None, None, None);
    let mut lines = Vec::with_capacity(count);
    for (index, &number) in listed.iter().enumerate() {
        let map = &app.preferences.maps[number];
        let is_file = map.path.is_absolute();
        let (name, is_dragged) = (map.name(), app.sectors.dragged == Some(index));
        let is_shown = map.is_shown && app.layers.sectors;
        let (rect, row) = draw::row(ui, ROW_HEIGHT, Sense::hover());
        if is_dragged || row.contains_pointer() {
            ui.painter().rect_filled(rect, 0.0, if is_dragged { theme::SEL_BG } else { theme::HOVER });
        }
        let at = |x: f32| Rect::from_center_size(pos2(x, rect.center().y), Vec2::splat(22.0));
        let (is_taken, step) = widgets::grip(ui, at(rect.left() + 13.0), grip_id(index), tr!("Move this layer"), is_dragged);
        if is_taken {
            app.sectors.dragged = Some(index);
        }
        if let Some(to) = index.checked_add_signed(step).filter(|&to| step != 0 && to < count) {
            moved = Some((index, to));
            ui.memory_mut(|memory| memory.request_focus(grip_id(to)));
        }
        let (eye, tip) = if is_shown { (icon!("eye"), tr!("Hide this layer")) } else { (icon!("eye-off"), tr!("Show this layer")) };
        if icons::button_at(ui, at(rect.left() + 36.0).expand(1.0), ui.id().with(("eye", index)), eye, tip, true, false).clicked() {
            switched = Some((number, !is_shown));
        }
        let file = app.sectors.files[number].as_ref();
        let color = file.and_then(|file| file.lines.iter().find_map(|line| line.color).or(file.names.first()?.color)).map_or(app.theme.sector_line, |[red, green, blue]| Color32::from_rgb(red, green, blue));
        ui.painter().rect_filled(Rect::from_center_size(pos2(rect.left() + 58.0, rect.center().y), Vec2::splat(9.0)), 2.0, if is_shown { color } else { color.gamma_multiply(0.35) });
        let left = rect.left() + 70.0;
        draw::put(ui, pos2(left, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, &name, draw::body(), if is_shown { theme::TEXT } else { theme::WEAK }, rect.right() - 28.0 - left));
        if is_file && icons::button_at(ui, at(rect.right() - 15.0), ui.id().with(("remove", index)), icon!("close"), tr!("Remove"), true, false).clicked() {
            removed = Some(number);
        }
        lines.push(rect);
    }
    moved = widgets::dragged_line(ui, &mut app.sectors.dragged, &lines).or(moved);
    if let Some((from, to)) = moved.map(|(from, to)| (listed[from], listed[to])) {
        widgets::move_line(&mut app.preferences.maps, from, to);
        widgets::move_line(&mut app.sectors.files, from, to);
        place(app);
    }
    if let Some((index, is_shown)) = switched {
        app.preferences.maps[index].is_shown = is_shown;
        // hidden with all the sectors, it comes back alone
        if is_shown && !app.layers.sectors {
            app.preferences.maps.iter_mut().enumerate().filter(|(other, _)| listed.contains(other)).for_each(|(other, map)| map.is_shown = other == index);
            app.layers.sectors = true;
        }
        place(app);
    }
    if let Some(index) = removed {
        remove(app, index);
    }
    ui::panels::button_bar(ui, |ui| {
        if icons::button(ui, 24.0, icon!("add"), tr!("Add maps…"), true, false).clicked() {
            let chosen = rfd::FileDialog::new().add_filter("GeoJSON", &["geojson", "json"]).pick_files();
            chosen.into_iter().flatten().rev().for_each(|path| add(app, path));
        }
    });
}
