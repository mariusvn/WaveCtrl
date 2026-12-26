//! Labels: the editor of the label profiles, and the profiles saved on this computer.
//!
//! `App::profile` is the profile in use everywhere: what is changed here is seen at once on the radar. Saving writes it in the user's file.
//! A built-in profile never changes: the first change makes a copy of it.

mod drawing;
mod edit;
mod fields;
mod library;
mod lists;
pub mod pieces;
mod preview;
mod properties;
mod sample;

use crate::action::Action;
use crate::app::App;
use drawing::Drawing;
use edit::{Direction, Spot};
use egui::{Key, Rect, Sense, Stroke, Ui, pos2, vec2};
use i18n::tr;
use library::{Library, Own};
use lists::Renamed;
use pieces::ButtonLook;
use sample::Sample;
use scope::Theme;
use scope::label::{Composed, Field, FieldKind, LabelKind, LabelProfile, LabelSize};
use scope::symbol::SymbolSet;
use std::path::PathBuf;
use ui::dialog::{self, ButtonKind, DialogHeader};
use ui::icons::icon;
use ui::theme;

const LEFT_WIDTH: f32 = 250.0;
const RIGHT_WIDTH: f32 = 400.0;
/// Of the bar above the label.
const BAR_HEIGHT: f32 = 36.0;
/// Of the label, as a part of the height, at the size of the mock-up.
const LABEL_PART: f32 = 340.0 / 862.0;
const UNDO_STEPS: usize = 200;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum InUse {
    /// By its place in `State::built_in`.
    BuiltIn(usize),
    /// By its place in `Library::own`.
    Own(usize),
}

/// Parts of the window that fold.
#[derive(Clone, Copy)]
enum Section {
    Profile,
    Labels,
    Fields,
    Preview,
    Field,
    When,
    Mouse,
    Look,
    AlsoShown,
}

/// The question of "Copy to Other States…".
struct CopyDialog {
    kinds: Vec<(LabelKind, bool)>,
    has_all_sizes: bool,
}

pub struct State {
    /// Read from the user's file at the first need.
    library: Library,
    is_library_open: bool,
    built_in: [LabelProfile; 4],
    in_use: InUse,

    /// The label being edited.
    kind: LabelKind,
    size: LabelSize,
    selected: Option<Spot>,
    sample: Sample,
    drawing: Drawing,
    /// Memory of the previews.
    preview: Composed,
    folded: [bool; Section::AlsoShown as usize + 1],

    /// Former states of the profile in use, the last one at the end.
    undo: Vec<LabelProfile>,
    redo: Vec<LabelProfile>,
    /// The last change was typed: the next letter goes with it in one step of undo.
    was_typing: bool,

    copy_dialog: Option<CopyDialog>,
    renamed: Option<Renamed>,
    /// The profile whose deletion is to be confirmed, by its place in `Library::own`.
    deleted: Option<usize>,
}

impl Default for State {
    fn default() -> State {
        State {
            library: Library::default(),
            is_library_open: false,
            built_in: LabelProfile::built_in(),
            in_use: InUse::BuiltIn(0),
            kind: LabelKind::Assumed,
            size: LabelSize::Normal,
            // the cleared level, as in the mock-up
            selected: Some(Spot { line: 2, field: 0 }),
            sample: Sample::default(),
            drawing: Drawing::default(),
            preview: Composed::default(),
            folded: Default::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            was_typing: false,
            copy_dialog: None,
            renamed: None,
            deleted: None,
        }
    }
}

// ---------------- profiles ----------------

pub fn is_changed(app: &App) -> bool {
    match app.labels.in_use {
        InUse::BuiltIn(_) => false,
        InUse::Own(index) => app.labels.library.own.get(index).is_some_and(|own| own.saved.as_ref() != Some(&app.profile)),
    }
}

pub fn save(app: &mut App) {
    let InUse::Own(index) = app.labels.in_use else { return };
    app.status = Some(match app.labels.library.save(index) {
        Ok(()) => (tr!("Label profile saved: {name}", name = app.profile.name), false),
        Err(error) => (tr!("The label profile could not be saved: {error}", error = error), true),
    });
}

/// None: nothing of the user's may be read or written.
fn library_path(app: &App) -> Option<PathBuf> {
    if app.is_automated() {
        // a check that saves then reads again says where
        return std::env::var_os("WAVECTRL_PROFILES").map(PathBuf::from);
    }
    eframe::storage_dir(osm::program().name).map(|folder| folder.join(library::FILE_NAME))
}

fn open_library(app: &mut App) {
    if app.labels.is_library_open {
        return;
    }
    let (library, problem) = Library::open(library_path(app));
    (app.labels.library, app.labels.is_library_open) = (library, true);
    if let Some(problem) = problem {
        app.status = Some((problem, true));
    }
}

/// Reads the choice of profile and theme of the last run, and what was not saved then.
pub fn restore(app: &mut App, storage: &dyn eframe::Storage) {
    open_library(app);
    let library = &mut app.labels.library;
    let drafts = storage.get_string("label_drafts").and_then(|text| ron::from_str::<Vec<(Option<String>, String, LabelProfile)>>(&text).ok()).unwrap_or_default();
    for (saved_name, copied_from, now) in drafts {
        match saved_name.and_then(|name| library.find(&name)) {
            Some(index) => library.own[index].now = now,
            None => {
                let now = LabelProfile { name: library.free_name(&now.name), ..now };
                library.own.push(Own { now, saved: None, copied_from });
            }
        }
    }
    if let Some(in_use) = storage.get_string("label_profile").and_then(|name| find_profile(app, &name)) {
        use_profile(app, in_use);
    }
}

pub fn store(app: &App, storage: &mut dyn eframe::Storage) {
    storage.set_string("label_profile", app.profile.name.clone());
    let draft = |own: &Own| (own.saved.as_ref().map(|saved| saved.name.clone()), own.copied_from.clone(), own.now.clone());
    let drafts: Vec<_> = app.labels.library.own.iter().filter(|own| own.is_changed()).map(draft).collect();
    storage.set_string("label_drafts", ron::to_string(&drafts).unwrap_or_default());
}

fn find_profile(app: &App, name: &str) -> Option<InUse> {
    let built_in = app.labels.built_in.iter().position(|profile| profile.name == name).map(InUse::BuiltIn);
    built_in.or_else(|| app.labels.library.find(name).map(InUse::Own))
}

fn use_profile(app: &mut App, in_use: InUse) {
    let state = &mut app.labels;
    let profile = match in_use {
        InUse::BuiltIn(index) => &state.built_in[index],
        InUse::Own(index) => &state.library.own[index].now,
    };
    app.profile = profile.clone();
    app.theme = Theme::named(app.profile.theme);
    state.in_use = in_use;
    state.undo.clear();
    state.redo.clear();
    state.renamed = None;
    let (kind, size) = (state.kind, state.size);
    let in_the_air = LabelKind::in_the_air(app.profile.symbols);
    let has_kind = in_the_air.contains(&kind) || LabelKind::ON_THE_GROUND.contains(&kind);
    let usual_kind = if app.profile.symbols == SymbolSet::Identity { LabelKind::Friend } else { LabelKind::Assumed };
    show_label(app, if has_kind { kind } else { usual_kind }, size);
}

/// A new profile, not saved yet, the same as the one in use.
fn copy_profile(app: &mut App) {
    let copied_from = app.profile.name.clone();
    add_own(app, copied_from);
    let copy = app.labels.in_use;
    use_profile(app, copy);
}

/// The filter of the dialogs for a profile given to somebody else.
fn profile_dialog() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter(tr!("Label profiles"), &["ron"])
}

/// Writes the profile in use, as it is now, in a file that anybody can open.
fn export_profile(app: &mut App) {
    // some systems refuse these signs in a name
    let file_name: String = app.profile.name.chars().map(|letter| if letter.is_alphanumeric() || " -_,".contains(letter) { letter } else { '-' }).collect();
    let Some(path) = profile_dialog().set_file_name(format!("{file_name}.ron")).save_file() else { return };
    app.status = Some(match library::export(&app.profile, &path) {
        Ok(()) => (tr!("Label profile written: {file}", file = path.display()), false),
        Err(error) => (tr!("The label profile could not be written: {error}", error = error), true),
    });
}

/// Adds the profiles of a file to those of the user, and uses the first one.
fn import_profile(app: &mut App) {
    let Some(path) = profile_dialog().pick_file() else { return };
    match app.labels.library.import(&path) {
        Ok(first) => {
            use_profile(app, InUse::Own(first));
            app.status = Some((tr!("Label profile added: {name}", name = app.profile.name), false));
        }
        Err(error) => app.status = Some((tr!("This file holds no label profile that can be read: {error}", error = error), true)),
    }
}

/// Makes the profile in use one of the user's, under a free name.
fn add_own(app: &mut App, copied_from: String) {
    let is_built_in = app.labels.built_in.iter().any(|profile| profile.name == copied_from);
    let wanted = if is_built_in { tr!("{name}, mine", name = copied_from) } else { copied_from.clone() };
    let library = &mut app.labels.library;
    app.profile.name = library.free_name(&wanted);
    library.own.push(Own { now: app.profile.clone(), saved: None, copied_from });
    app.labels.in_use = InUse::Own(library.own.len() - 1);
}

fn rename_profile(app: &mut App, index: usize, name: &str) {
    let library = &mut app.labels.library;
    let Some(former) = library.own.get(index).map(|own| own.now.name.clone()) else { return };
    if name.is_empty() || name == former {
        return;
    }
    let name = if library.own[index].saved.as_ref().is_some_and(|saved| saved.name == name) { name.to_string() } else { library.free_name(name) };
    library.own[index].now.name.clone_from(&name);
    if app.labels.in_use == InUse::Own(index) {
        app.profile.name = name;
    }
}

fn delete_profile(app: &mut App, index: usize) {
    let Some(copied_from) = app.labels.library.own.get(index).map(|own| own.copied_from.clone()) else { return };
    if let Err(error) = app.labels.library.delete(index) {
        app.status = Some((tr!("The label profile could not be deleted: {error}", error = error), true));
        return;
    }
    app.labels.renamed = None;
    match app.labels.in_use {
        InUse::Own(in_use) if in_use == index => {
            let next = find_profile(app, &copied_from).unwrap_or(InUse::BuiltIn(0));
            use_profile(app, next);
        }
        InUse::Own(in_use) if in_use > index => app.labels.in_use = InUse::Own(in_use - 1),
        _ => {}
    }
}

/// Back to what the file holds; a profile never saved goes away.
fn discard(app: &mut App) {
    let InUse::Own(index) = app.labels.in_use else { return };
    match app.labels.library.own[index].saved.clone() {
        Some(saved) => app.profile = saved,
        None => delete_profile(app, index),
    }
}

/// Call it at the end of a frame: whatever changed the profile in use, this keeps it, and what it was before.
fn keep_change(app: &mut App, is_typing: bool) {
    let known = match app.labels.in_use {
        InUse::BuiltIn(index) => &app.labels.built_in[index],
        InUse::Own(index) => &app.labels.library.own[index].now,
    };
    if app.profile == *known {
        app.labels.was_typing &= is_typing;
        return;
    }
    let former = known.clone();
    match app.labels.in_use {
        InUse::BuiltIn(_) => add_own(app, former.name.clone()),
        InUse::Own(index) => app.labels.library.own[index].now = app.profile.clone(),
    }
    let state = &mut app.labels;
    if !(is_typing && state.was_typing) {
        if state.undo.len() == UNDO_STEPS {
            state.undo.remove(0);
        }
        state.undo.push(former);
    }
    state.was_typing = is_typing;
    state.redo.clear();
    if app.theme.name != app.profile.theme {
        app.theme = Theme::named(app.profile.theme);
    }
}

/// For Ctrl+Z and Ctrl+Y, which the window reads first.
pub fn undo_or_redo(app: &mut App, is_redo: bool) {
    let state = &mut app.labels;
    let InUse::Own(index) = state.in_use else { return };
    let (from, to) = if is_redo { (&mut state.redo, &mut state.undo) } else { (&mut state.undo, &mut state.redo) };
    let Some(mut profile) = from.pop() else { return };
    // giving a name is not a step: it stays
    profile.name.clone_from(&app.profile.name);
    to.push(std::mem::replace(&mut app.profile, profile));
    state.library.own[index].now = app.profile.clone();
    app.theme = Theme::named(app.profile.theme);
}

/// The built-in profile that the one in use looks like.
fn origin(app: &App) -> &LabelProfile {
    let built_in = &app.labels.built_in;
    // the others are in the order of their themes
    if app.profile.symbols == SymbolSet::Identity { &built_in[built_in.len() - 1] } else { &built_in[app.profile.theme as usize] }
}

/// What a field may show: ours, then those of the plugins that run.
fn offered(app: &App) -> Vec<FieldKind> {
    FieldKind::ALL.into_iter().chain(app.plugins.label_fields.iter().copied()).collect()
}

/// A field as the built-in profile writes it, with its prefix and its rules.
fn usual_field(app: &App, shows: FieldKind) -> Field {
    let built_in = origin(app);
    let same_kind = std::iter::once(built_in.style(app.labels.kind));
    let mut styles = same_kind.chain(&built_in.styles);
    let find = |style: &scope::label::LabelStyle| [&style.normal, &style.extended, &style.reduced].into_iter().find_map(|lines| edit::field(lines, edit::find(lines, shows)?).cloned());
    styles.find_map(find).unwrap_or_else(|| Field::new(shows))
}

// ---------------- the view ----------------

/// Shows the label of this kind and size, with the same field selected when it has it.
fn show_label(app: &mut App, kind: LabelKind, size: LabelSize) {
    let lines_of = |kind, size| app.profile.style(kind).lines(size);
    let former = app.labels.selected.and_then(|spot| edit::field(lines_of(app.labels.kind, app.labels.size), spot)).map(|field| field.shows);
    let lines = lines_of(kind, size);
    let same_field = former.and_then(|shows| edit::find(lines, shows));
    let selected = same_field.or((edit::count(lines) > 0).then_some(Spot { line: 0, field: 0 }));
    (app.labels.kind, app.labels.size, app.labels.selected) = (kind, size, selected);
}

/// Everything between the information bar and the status bar.
pub fn show(app: &mut App, ui: &mut Ui) {
    open_library(app);
    app.labels.sample.follow(app.labels.kind, app.profile.symbols, app.session.as_ref(), app.selected.as_ref());
    let is_typing = ui.ctx().text_edit_focused();
    // any of them, those of the whole window included
    let has_dialog = ui.ctx().memory(|memory| memory.top_modal_layer().is_some());
    if !is_typing && !has_dialog && !egui::Popup::is_any_open(ui.ctx()) {
        keyboard(app, ui);
    }
    let lines = app.profile.style(app.labels.kind).lines(app.labels.size);
    app.labels.selected = app.labels.selected.filter(|&spot| edit::field(lines, spot).is_some());

    let whole = ui.available_rect_before_wrap();
    // a small window keeps room for the label
    let shrink = (whole.width() / 1300.0).min(1.0);
    let left_edge = (whole.left() + LEFT_WIDTH * shrink.max(0.8)).round();
    let right_edge = (whole.right() - RIGHT_WIDTH * shrink.max(0.75)).round();
    for (name, rect) in [("left", whole.with_max_x(left_edge)), ("centre", whole.with_min_x(left_edge).with_max_x(right_edge)), ("right", whole.with_min_x(right_edge))] {
        ui.painter().rect_filled(rect, 0.0, theme::PANEL);
        let mut column = pieces::part(ui, name, rect);
        match name {
            "left" => lists::show(app, &mut column),
            "right" => properties::show(app, &mut column),
            _ => centre(app, &mut column),
        }
    }
    for x in [left_edge - 0.5, right_edge + 0.5] {
        ui.painter().vline(x, whole.y_range(), Stroke::new(1.0_f32, theme::BORDER));
    }
    copy_dialog(app, ui.ctx());
    delete_dialog(app, ui.ctx());
    keep_change(app, is_typing);
}

fn centre(app: &mut App, ui: &mut Ui) {
    let height = ui.available_height();
    bar(app, ui);
    drawing::show(app, ui, (height * LABEL_PART).round().clamp(180.0, 460.0));
    fields::show(app, ui);
    preview::show(app, ui);
}

/// Which size is edited, and what is done with the profile.
fn bar(app: &mut App, ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), BAR_HEIGHT), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme::BAR);
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0_f32, theme::BORDER));
    let is_narrow = rect.width() < 640.0;
    let line = Rect::from_min_max(rect.min + vec2(8.0, 7.0), rect.max - vec2(8.0, 7.0));

    let mut left = pieces::part(ui, "bar-left", line);
    left.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let mut chosen = LabelSize::ALL.iter().position(|&size| size == app.labels.size).unwrap_or_default();
        if dialog::segmented(ui, &mut chosen, &LabelSize::ALL.map(LabelSize::label)) {
            let kind = app.labels.kind;
            show_label(app, kind, LabelSize::ALL[chosen]);
        }
        ui.add_space(6.0);
        let name = tr!("Copy to Other States…");
        let button = pieces::button(ui, Some(icon!("copy")), if is_narrow { "" } else { name }, ButtonLook::Plain, true, Sense::click());
        if button.on_hover_text(tr!("Give this label to other kinds of flights")).clicked() {
            let kinds = LabelKind::in_the_air(app.profile.symbols).iter().copied().chain(LabelKind::ON_THE_GROUND);
            app.labels.copy_dialog = Some(CopyDialog { kinds: kinds.filter(|&kind| kind != app.labels.kind).map(|kind| (kind, false)).collect(), has_all_sizes: false });
        }
    });
    let left_end = left.min_rect().right();

    let is_changed = is_changed(app);
    let mut right = ui.new_child(egui::UiBuilder::new().id_salt("bar-right").max_rect(line).layout(egui::Layout::right_to_left(egui::Align::Center)));
    right.spacing_mut().item_spacing.x = 6.0;
    if pieces::button(&mut right, None, tr!("Save Profile"), ButtonLook::Primary, is_changed, Sense::click()).clicked() {
        app.pending.push(Action::SaveProfile);
    }
    if pieces::button(&mut right, None, tr!("Discard"), ButtonLook::Plain, is_changed, Sense::click()).clicked() {
        discard(app);
    }
    let mut right_end = right.min_rect().left();
    let write = |text: &str, color, from_right: bool, limits: [f32; 2]| {
        let galley = ui.painter().layout_no_wrap(text.to_string(), ui::panels::body_font(), color);
        let width = galley.size().x;
        if limits[0] + width > limits[1] {
            return limits[1];
        }
        let x = if from_right { limits[1] - width } else { limits[0] };
        ui.painter().galley(pos2(x, line.center().y - galley.size().y / 2.0), galley, color);
        x
    };
    if is_changed {
        right_end = write(tr!("Unsaved changes"), theme::WARN, true, [left_end + 8.0, right_end - 6.0]);
    }
    write(tr!("Drag a field to move it"), theme::WEAK, false, [left_end + 12.0, right_end - 12.0]);
}

fn keyboard(app: &mut App, ui: &Ui) {
    let ctx = ui.ctx();
    let Some(selected) = app.labels.selected else { return };
    // as it came from the window: the program's own shortcuts already took the arrows, which move in time in the other views
    let is_plain_press = |wanted: Key| ctx.input(|input| input.raw.events.iter().any(|event| matches!(event, egui::Event::Key { key, pressed: true, modifiers, .. } if *key == wanted && modifiers.is_none())));
    let arrows = [(Key::ArrowLeft, Direction::Left), (Key::ArrowRight, Direction::Right), (Key::ArrowUp, Direction::Up), (Key::ArrowDown, Direction::Down)];
    let direction = arrows.into_iter().find(|&(key, _)| is_plain_press(key)).map(|(_, direction)| direction);
    let is_removed = is_plain_press(Key::Delete) || is_plain_press(Key::Backspace);
    if direction.is_none() && !is_removed {
        return;
    }
    app.pending.retain(|action| !matches!(action, Action::JumpBack | Action::JumpForward));
    let (kind, size) = (app.labels.kind, app.labels.size);
    if edit::field(app.profile.style(kind).lines(size), selected).is_none() {
        return;
    }
    let lines = app.profile.style_mut(kind).lines_mut(size);
    app.labels.selected = match direction {
        Some(direction) => Some(edit::step(lines, selected, direction)),
        None => {
            edit::remove(lines, selected);
            None
        }
    };
}

// ---------------- questions ----------------

fn copy_dialog(app: &mut App, ctx: &egui::Context) {
    let (kind, size) = (app.labels.kind, app.labels.size);
    let Some(question) = &mut app.labels.copy_dialog else { return };
    let ((is_accepted, is_cancelled), is_closed) = dialog::modal(ctx, "copy-label", 340.0, DialogHeader::new(tr!("Copy to Other States")), |ui| {
        dialog::body(ui, |ui| {
            dialog::label(ui, tr!("“{state}” gives its label to:", state = kind.label()));
            for (kind, is_ticked) in &mut question.kinds {
                ui.checkbox(is_ticked, kind.label());
            }
            ui.add_space(6.0);
            ui.checkbox(&mut question.has_all_sizes, tr!("All three sizes, not only “{size}”", size = size.label()));
        });
        dialog::footer(ui, |ui| {
            let is_cancelled = dialog::button(ui, tr!("Cancel"), ButtonKind::Plain, true).clicked();
            let has_kinds = question.kinds.iter().any(|&(_, is_ticked)| is_ticked);
            (dialog::button(ui, tr!("Copy"), ButtonKind::Primary, has_kinds).clicked(), is_cancelled)
        })
    });
    if is_accepted {
        let to: Vec<LabelKind> = question.kinds.iter().filter(|(_, is_ticked)| *is_ticked).map(|&(kind, _)| kind).collect();
        let this_size = [size];
        let sizes: &[LabelSize] = if question.has_all_sizes { &LabelSize::ALL } else { &this_size };
        edit::copy(&mut app.profile, kind, sizes, &to);
    }
    if is_accepted || is_cancelled || is_closed || ctx.input(|input| input.key_pressed(Key::Escape)) {
        app.labels.copy_dialog = None;
    }
}

fn delete_dialog(app: &mut App, ctx: &egui::Context) {
    let Some(index) = app.labels.deleted else { return };
    let Some(name) = app.labels.library.own.get(index).map(|own| own.now.name.clone()) else {
        app.labels.deleted = None;
        return;
    };
    let ((is_accepted, is_cancelled), is_closed) = dialog::modal(ctx, "delete-label-profile", 340.0, DialogHeader::new(tr!("Delete the Profile")), |ui| {
        dialog::body(ui, |ui| ui.label(tr!("“{name}” will be deleted from this computer. This cannot be undone.", name = name)));
        dialog::footer(ui, |ui| {
            let is_cancelled = dialog::button(ui, tr!("Cancel"), ButtonKind::Plain, true).clicked();
            (dialog::button(ui, tr!("Delete"), ButtonKind::Danger, true).clicked(), is_cancelled)
        })
    });
    if is_accepted {
        delete_profile(app, index);
    }
    if is_accepted || is_cancelled || is_closed || ctx.input(|input| input.key_pressed(Key::Escape)) {
        app.labels.deleted = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_profiles_are_in_the_order_of_their_themes() {
        let state = State::default();
        let [of_themes @ .., of_air_defence] = &state.built_in;
        assert!(of_themes.iter().enumerate().all(|(index, profile)| profile.theme as usize == index && profile.symbols == SymbolSet::Control));
        assert_eq!(of_air_defence.symbols, SymbolSet::Identity);
        // and the field selected at first is the one of the mock-up
        let lines = state.built_in[0].style(state.kind).lines(state.size);
        assert_eq!(state.selected.and_then(|spot| edit::field(lines, spot)).map(|field| field.shows), Some(FieldKind::ClearedLevel));
    }
}
