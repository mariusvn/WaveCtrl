//! The left column: the profiles, and the kinds of flights of the one in use.

use super::pieces::{self, list_row, list_title};
use super::{InUse, Section, edit, sample};
use crate::app::App;
use crate::control::draw;
use egui::{Sense, Stroke, Ui, pos2};
use i18n::tr;
use scope::label::{LabelKind, LabelSize};
use scope::symbol::SymbolSet;
use scope::theme::ThemeName;
use std::borrow::Cow;
use ui::icons::icon;
use ui::theme;

const LABEL_SIZES: [f32; 9] = [10.0, 11.0, 12.0, 12.5, 13.0, 14.0, 15.0, 16.0, 18.0];
const MENU_WIDTH: f32 = 190.0;
const FILE_MENU_WIDTH: f32 = 240.0;

/// The name of a profile being typed in its row.
pub struct Renamed {
    index: usize,
    text: String,
    has_focus: bool,
}

pub fn show(app: &mut App, ui: &mut Ui) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        profiles(app, ui);
        kinds(app, ui);
    });
}

fn built_in_name(index: usize) -> &'static str {
    [tr!("Night"), tr!("Eurocontrol"), tr!("American terminal"), tr!("Air defence")][index]
}

fn profiles(app: &mut App, ui: &mut Ui) {
    let (strip, is_open) = pieces::section(ui, tr!("Profile"), "", &mut app.labels.folded[Section::Profile as usize]);
    if pieces::strip_button(ui, strip, 1, icon!("add"), tr!("Copy this profile")).clicked() {
        super::copy_profile(app);
    }
    let more = pieces::strip_button(ui, strip, 0, icon!("more"), tr!("Give a profile, or take one"));
    draw::popup(&more).show(|ui| {
        draw::menu_title(ui, FILE_MENU_WIDTH, tr!("Profile"));
        if draw::menu_row(ui, FILE_MENU_WIDTH, tr!("Write This Profile in a File…"), "", false) {
            super::export_profile(app);
        }
        if draw::menu_row(ui, FILE_MENU_WIDTH, tr!("Add a Profile From a File…"), "", false) {
            super::import_profile(app);
        }
    });
    if !is_open {
        return;
    }
    let in_use = app.labels.in_use;
    let mut chosen = None;
    for index in 0..app.labels.built_in.len() {
        let is_in_use = in_use == InUse::BuiltIn(index);
        if list_row(ui, is_in_use, None, built_in_name(index), if is_in_use { tr!("in use") } else { tr!("built in") }).clicked() {
            chosen = Some(InUse::BuiltIn(index));
        }
    }
    for index in 0..app.labels.library.own.len() {
        if app.labels.renamed.as_ref().is_some_and(|renamed| renamed.index == index) {
            rename(app, ui);
            continue;
        }
        let own = &app.labels.library.own[index];
        let is_in_use = in_use == InUse::Own(index);
        let note = match (is_in_use, own.is_changed()) {
            (true, _) => tr!("in use"),
            (false, true) => tr!("not saved"),
            (false, false) => tr!("yours"),
        };
        let response = list_row(ui, is_in_use, None, &own.now.name, note).on_hover_text(tr!("Double-click: rename · right-click: rename or delete"));
        let mut is_renaming = response.double_clicked();
        if response.clicked() {
            chosen = Some(InUse::Own(index));
        }
        let mut is_deleting = false;
        response.context_menu(|ui| {
            is_renaming |= ui.button(tr!("Rename…")).clicked();
            is_deleting = ui.button(tr!("Delete…")).clicked();
        });
        if is_renaming {
            app.labels.renamed = Some(Renamed { index, text: app.labels.library.own[index].now.name.clone(), has_focus: false });
        }
        if is_deleting {
            app.labels.deleted = Some(index);
        }
    }
    if let Some(chosen) = chosen.filter(|&chosen| chosen != in_use) {
        super::use_profile(app, chosen);
    }
    ui.add_space(8.0);
    let theme_name = |name: ThemeName| {
        Cow::Borrowed(match name {
            ThemeName::Night => tr!("Night"),
            ThemeName::Eurocontrol => tr!("Eurocontrol grey"),
            ThemeName::American => tr!("American green"),
        })
    };
    let place = pieces::named(ui, tr!("Theme"));
    pieces::select(ui, place, tr!("Theme"), &mut app.profile.theme, &[ThemeName::Night, ThemeName::Eurocontrol, ThemeName::American], theme_name);
    let place = pieces::named(ui, tr!("Letter size"));
    let size_name = |size: f32| Cow::Owned(i18n::format_decimal(size as f64, usize::from(size.fract() != 0.0)));
    pieces::select(ui, place, tr!("Letter size"), &mut app.profile.label_size, &LABEL_SIZES, size_name);
    if app.profile.symbols == SymbolSet::Identity {
        let place = pieces::named(ui, tr!("Hostile"));
        let color_name = |is_red: bool| Cow::Borrowed(if is_red { tr!("Red") } else { tr!("Orange") });
        pieces::select(ui, place, tr!("Hostile"), &mut app.profile.is_hostile_red, &[false, true], color_name);
    }
    ui.add_space(3.0);
}

fn rename(app: &mut App, ui: &mut Ui) {
    let Some(renamed) = &mut app.labels.renamed else { return };
    let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), pieces::ROW_HEIGHT), Sense::hover());
    let field = egui::TextEdit::singleline(&mut renamed.text).char_limit(32).margin(egui::Margin::symmetric(4, 3)).desired_width(row.width() - 8.0);
    let response = ui.put(row.shrink2(egui::vec2(3.0, 1.0)), field);
    if !renamed.has_focus {
        response.request_focus();
        renamed.has_focus = true;
        return;
    }
    if !response.lost_focus() {
        return;
    }
    let is_cancelled = ui.input(|input| input.key_pressed(egui::Key::Escape));
    if let Some(Renamed { index, text, .. }) = app.labels.renamed.take()
        && !is_cancelled
    {
        super::rename_profile(app, index, text.trim());
    }
}

fn kinds(app: &mut App, ui: &mut Ui) {
    let (strip, is_open) = pieces::section(ui, tr!("Labels"), "", &mut app.labels.folded[Section::Labels as usize]);
    let more = pieces::strip_button(ui, strip, 0, icon!("more"), tr!("More about this label"));
    draw::popup(&more).show(|ui| more_menu(app, ui));
    if !is_open {
        return;
    }
    for (title, kinds) in [(tr!("In the air"), LabelKind::in_the_air(app.profile.symbols)), (tr!("On the ground"), &LabelKind::ON_THE_GROUND[..])] {
        list_title(ui, title);
        for &kind in kinds {
            let count = edit::count(app.profile.style(kind).lines(app.labels.size));
            let note = if count == 1 { tr!("1 field").to_string() } else { tr!("{count} fields", count = count) };
            if list_row(ui, app.labels.kind == kind, Some(sample::color(&app.theme, &app.profile, kind)), kind.label(), &note).clicked() {
                let size = app.labels.size;
                super::show_label(app, kind, size);
            }
        }
    }
}

fn more_menu(app: &mut App, ui: &mut Ui) {
    let kind = app.labels.kind;
    draw::menu_title(ui, MENU_WIDTH, tr!("Shown when the mouse is elsewhere"));
    let at_rest = app.profile.style(kind).at_rest;
    for size in LabelSize::ALL {
        if draw::menu_row(ui, MENU_WIDTH, size.label(), "", size == at_rest) && size != at_rest {
            app.profile.style_mut(kind).at_rest = size;
        }
    }
    let top = ui.cursor().top();
    let left = ui.cursor().left();
    if draw::menu_row(ui, MENU_WIDTH, tr!("Put back as built in"), "", false) {
        let built_in = super::origin(app).style(kind).clone();
        *app.profile.style_mut(kind) = built_in;
    }
    ui.painter().line_segment([pos2(left, top), pos2(left + MENU_WIDTH, top)], Stroke::new(1.0_f32, theme::BORDER));
}
