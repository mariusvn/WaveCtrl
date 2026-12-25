//! Every field a label can hold. A click adds it or takes it out; it can also be dragged to its place.

use super::drawing::Dragged;
use super::pieces::{self, ButtonLook};
use super::{Section, edit, usual_field};
use crate::app::App;
use egui::{Margin, Sense, Ui, Vec2};
use i18n::tr;
use scope::label::FieldKind;
use ui::icons::icon;

pub fn show(app: &mut App, ui: &mut Ui) {
    let (kind, size) = (app.labels.kind, app.labels.size);
    let place_of = |app: &App, field| edit::find(app.profile.style(kind).lines(size), field);
    let used = FieldKind::ALL.into_iter().filter(|&field| place_of(app, field).is_some()).count();
    let note = tr!("{used} of {count} used", used = used, count = FieldKind::ALL.len());
    if !pieces::section(ui, tr!("Fields"), &note, &mut app.labels.folded[Section::Fields as usize]).1 {
        return;
    }
    let mut ticked = None;
    egui::Frame::NONE.inner_margin(Margin::same(10)).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
            for field in FieldKind::ALL {
                let place = place_of(app, field);
                let (icon, look) = if place.is_some() { (icon!("check"), ButtonLook::Used) } else { (icon!("add"), ButtonLook::Plain) };
                let response = pieces::button(ui, Some(icon), field.label(), look, true, Sense::click_and_drag());
                if response.clicked() {
                    ticked = Some(field);
                }
                if response.drag_started_by(egui::PointerButton::Primary) {
                    app.labels.drawing.dragged = Some(place.map_or(Dragged::Chip(field), Dragged::Field));
                }
            }
        });
    });
    if let Some(field) = ticked {
        let field = usual_field(app, field);
        app.labels.selected = edit::tick(app.profile.style_mut(kind).lines_mut(size), field);
    }
}
