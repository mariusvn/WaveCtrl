//! The right column: everything about the field that is selected.

use super::pieces::{self, ButtonLook, named, select};
use super::{Section, drawing::lower_first, edit, sample};
use crate::app::App;
use crate::widgets::GOOD;
use egui::{Color32, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use i18n::tr;
use scope::Theme;
use scope::label::{ClickAction, ClickActions, ColorRule, Condition, Field, FieldColor, FieldKind, LabelKind, LabelSize, Scale, Visible};
use scope::theme::contrast;
use ui::icons::{self, icon};
use ui::panels::{body_font, fit_text};
use ui::theme;

/// Below it, a text is hard to read.
const LEAST_CONTRAST: f32 = 3.0;
const MOST_COLUMNS: u8 = 12;
const PREFIX_LENGTH: usize = 6;
/// Where the columns of the last table start, as parts of its width.
const SIZE_COLUMNS: [f32; 3] = [0.335, 0.563, 0.758];

pub fn show(app: &mut App, ui: &mut Ui) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let (kind, size) = (app.labels.kind, app.labels.size);
        let Some(spot) = app.labels.selected else {
            return ui::panels::message(ui, tr!("Click a field of the label to change it"));
        };
        let Some(mut field) = edit::field(app.profile.style(kind).lines(size), spot).cloned() else { return };
        let of_state = sample::color_now(app);
        let offered = super::offered(app);
        let folded = &mut app.labels.folded;
        if pieces::section(ui, tr!("Field"), field.shows.label(), &mut folded[Section::Field as usize]).1 {
            content(ui, &mut field, &offered);
        }
        if pieces::section(ui, tr!("When"), "", &mut folded[Section::When as usize]).1 {
            when(ui, &mut field, &app.theme, of_state);
        }
        if pieces::section(ui, tr!("Mouse"), "", &mut folded[Section::Mouse as usize]).1 {
            mouse(ui, &mut field.clicks);
        }
        if pieces::section(ui, tr!("Look"), "", &mut folded[Section::Look as usize]).1 {
            look(ui, &mut field, &app.theme, of_state);
        }
        let is_changed = edit::field(app.profile.style(kind).lines(size), spot) != Some(&field);
        if is_changed && let Some(edited) = app.profile.style_mut(kind).lines_mut(size).get_mut(spot.line).and_then(|line| line.get_mut(spot.field)) {
            edited.clone_from(&field);
        }
        also_shown(app, ui, &field);
    });
}

fn content(ui: &mut Ui, field: &mut Field, offered: &[FieldKind]) {
    ui.add_space(8.0);
    let former = field.shows;
    let place = named(ui, tr!("Shows"));
    if select(ui, place, tr!("Shows"), &mut field.shows, offered, |kind| kind.label().into()) && field.clicks == ClickActions::usual(former) {
        field.clicks = ClickActions::usual(field.shows);
    }
    let place = named(ui, tr!("Prefix"));
    let prefix = egui::TextEdit::singleline(&mut field.prefix).char_limit(PREFIX_LENGTH).margin(egui::Margin::symmetric(7, 4)).desired_width(place.width()).id_salt("prefix");
    ui.put(place, prefix);
    let place = named(ui, tr!("Width"));
    let widths: [u8; MOST_COLUMNS as usize + 1] = std::array::from_fn(|columns| columns as u8);
    select(ui, place, tr!("Width"), &mut field.width, &widths, |columns| match columns {
        0 => tr!("As long as needed").into(),
        1 => tr!("1 character").into(),
        columns => tr!("{count} characters", count = columns).into(),
    });
    let scales = Scale::choices(field.shows);
    if !scales.is_empty() {
        let place = named(ui, tr!("Format"));
        let mut scale = field.format.scale.of(field.shows);
        if select(ui, place, tr!("Format"), &mut scale, scales, |scale| scale.label().into()) {
            field.format.scale = scale;
        }
        let place = named(ui, tr!("Unit letter"));
        let mut bar = pieces::part(ui, "unit", place);
        ui::dialog::segmented_switch(&mut bar, &mut field.format.has_unit, [tr!("Without"), tr!("With: F180, N430")]);
    }
    let place = named(ui, tr!("Alternates with"));
    let others: Vec<Option<FieldKind>> = std::iter::once(None).chain(offered.iter().copied().map(Some)).collect();
    select(ui, place, tr!("Alternates with"), &mut field.alternates_with, &others, |kind| kind.map_or(tr!("Nothing"), FieldKind::label).into());
    ui.add_space(3.0);
}

/// The conditions that mean something for this field.
fn conditions_to_show(kind: FieldKind) -> &'static [Visible] {
    match kind {
        FieldKind::ExitLevel => &[Visible::Always, Visible::WhenAssigned, Visible::WhenDifferentFromLevel, Visible::WhenAskedOrAgreed],
        FieldKind::ClearedLevel => &[Visible::Always, Visible::WhenAssigned, Visible::WhenDifferentFromLevel],
        FieldKind::IdentityBasis | FieldKind::Mode4 => &[Visible::Always, Visible::WhenContradicted],
        _ => &[Visible::Always, Visible::WhenAssigned],
    }
}

fn when(ui: &mut Ui, field: &mut Field, theme: &Theme, of_state: Color32) {
    ui.add_space(8.0);
    let place = named(ui, tr!("Visible"));
    select(ui, place, tr!("Visible"), &mut field.visible, conditions_to_show(field.shows), |visible| visible.label().into());
    ui.add_space(3.0);
    rules(ui, &mut field.rules, theme, of_state);
    let unused = Condition::ALL.into_iter().find(|condition| field.rules.iter().all(|rule| rule.when != *condition));
    let mut bar = pieces::part(ui, "rules", Rect::from_min_size(ui.cursor().min + vec2(8.0, 10.0), vec2(ui.available_width() - 16.0, 22.0)));
    if pieces::button(&mut bar, Some(icon!("add")), tr!("Add a Rule"), ButtonLook::Plain, unused.is_some(), Sense::click()).clicked()
        && let Some(when) = unused
    {
        field.rules.push(ColorRule { when, color: FieldColor::Yellow });
    }
    ui.add_space(42.0);
}

/// The first rule that holds gives its colour to the field.
fn rules(ui: &mut Ui, rules: &mut Vec<ColorRule>, scope_theme: &Theme, of_state: Color32) {
    let row_count = rules.len().max(1) + 1;
    let (whole, _) = ui.allocate_exact_size(vec2(ui.available_width(), row_count as f32 * pieces::ROW_HEIGHT), Sense::hover());
    let table = whole.shrink2(vec2(8.0, 0.0));
    let split = table.left() + (table.width() * 0.72).round();
    let row = |index: usize| Rect::from_min_size(table.min + vec2(0.0, index as f32 * pieces::ROW_HEIGHT), vec2(table.width(), pieces::ROW_HEIGHT));
    let head = row(0);
    ui.painter().rect_filled(head, 0.0, theme::TABLE_HEAD);
    ui.painter().hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0_f32, theme::TABLE_HEAD_LINE));
    fit_text(ui, head.left_center() + vec2(8.0, 0.0), tr!("If"), body_font(), theme::WEAK, 100.0);
    fit_text(ui, pos2(split + 8.0, head.center().y), tr!("Then"), body_font(), theme::WEAK, table.right() - split - 16.0);
    if rules.is_empty() {
        fit_text(ui, row(1).left_center() + vec2(8.0, 0.0), tr!("Always the colour below"), body_font(), theme::WEAK, table.width() - 16.0);
    }
    let mut removed = None;
    let rule_count = rules.len();
    // the rule that is dragged, and before which one it would go
    let mut dragged = None;
    for (index, rule) in rules.iter_mut().enumerate() {
        let row = row(index + 1);
        let (if_place, then_place) = (row.with_max_x(split), row.with_min_x(split));
        let text_width = |place: Rect| place.width() - 16.0;
        let id = ui.id().with(("rule", index));
        let condition = ui.interact(if_place, id.with("if"), if rule_count > 1 { Sense::click_and_drag() } else { Sense::click() });
        let color = ui.interact(then_place, id.with("then"), Sense::click());
        for (response, place) in [(&condition, if_place), (&color, then_place)] {
            if response.hovered() {
                ui.painter().rect_filled(place, 0.0, theme::HOVER);
            }
        }
        fit_text(ui, if_place.left_center() + vec2(8.0, 0.0), rule.when.label(), body_font(), theme::TEXT, text_width(if_place));
        let shown_color = rule.color.in_theme(scope_theme, of_state);
        fit_text(ui, then_place.left_center() + vec2(8.0, 0.0), rule.color.label(), body_font(), shown_color, text_width(then_place) - 16.0);
        condition.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, rule.when.label()));
        color.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, rule.color.label()));
        pieces::choose(&condition, if_place.width(), &mut rule.when, &Condition::ALL, |when| when.label().into());
        pieces::choose(&color, then_place.width().max(150.0), &mut rule.color, &FieldColor::ALL, |color| color.label().into());
        let remove_place = Rect::from_center_size(pos2(row.right() - 12.0, row.center().y), Vec2::splat(20.0));
        if icons::button_at(ui, remove_place, id.with("remove"), icon!("close"), tr!("Remove the rule"), true, false).clicked() {
            removed = Some(index);
        }
        ui.painter().hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0_f32, theme::BORDER));
        if (condition.dragged() || condition.drag_stopped())
            && let Some(pointer) = condition.interact_pointer_pos()
        {
            let gap = ((pointer.y - head.bottom()) / pieces::ROW_HEIGHT).round().clamp(0.0, rule_count as f32) as usize;
            dragged = Some((index, gap, condition.drag_stopped()));
        }
        if rule_count > 1 {
            condition.on_hover_text(tr!("Drag it to change the order: the first rule that holds decides"));
        }
    }
    if let Some((index, gap, is_dropped)) = dragged {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        ui.painter().hline(table.x_range(), row(gap + 1).top(), Stroke::new(2.5_f32, theme::FOCUS));
        if is_dropped {
            edit::reorder(rules, index, gap);
        }
    }
    if let Some(removed) = removed {
        rules.remove(removed);
    }
    ui.painter().rect_stroke(table, 0.0, Stroke::new(1.0_f32, theme::BORDER), StrokeKind::Inside);
}

fn mouse(ui: &mut Ui, clicks: &mut ClickActions) {
    ui.add_space(8.0);
    // the last one is for the wheel alone
    let of_buttons = &ClickAction::ALL[..ClickAction::ALL.len() - 1];
    let of_wheel = &[ClickAction::Nothing, ClickAction::UpOrDown10][..];
    let ClickActions { left, middle, right, wheel } = clicks;
    for (name, action, actions) in [(tr!("Left click"), left, of_buttons), (tr!("Middle click"), middle, of_buttons), (tr!("Right click"), right, of_buttons), (tr!("Wheel"), wheel, of_wheel)] {
        let place = named(ui, name);
        select(ui, place, name, action, actions, |action| action.label().into());
    }
    ui.add_space(3.0);
}

fn look(ui: &mut Ui, field: &mut Field, scope_theme: &Theme, of_state: Color32) {
    ui.add_space(8.0);
    let place = named(ui, tr!("Colour"));
    select(ui, place, tr!("Colour"), &mut field.color, &FieldColor::ALL, |color| color.label().into());
    let place = named(ui, tr!("Weight"));
    let mut bar = pieces::part(ui, "weight", place);
    ui::dialog::segmented_switch(&mut bar, &mut field.is_bold, [tr!("Regular"), tr!("Bold")]);
    let place = named(ui, tr!("Contrast"));
    let color = field.color.in_theme(scope_theme, of_state);
    let ratio = contrast(color, scope_theme.sea).min(contrast(color, scope_theme.land));
    let shown_ratio = i18n::format_decimal(ratio as f64, 1);
    let (text, text_color) = if ratio >= LEAST_CONTRAST {
        (tr!("{ratio}:1, above the 3:1 minimum", ratio = shown_ratio), GOOD)
    } else {
        (tr!("{ratio}:1, below the 3:1 minimum", ratio = shown_ratio), theme::WARN)
    };
    fit_text(ui, place.left_center(), &text, body_font(), text_color, place.width());
    ui.add_space(3.0);
}

/// In which labels the same field is, each one a box to tick.
fn also_shown(app: &mut App, ui: &mut Ui, field: &Field) {
    let name = lower_first(field.shows.label());
    if !pieces::section(ui, tr!("Also shown in"), &name, &mut app.labels.folded[Section::AlsoShown as usize]).1 {
        return;
    }
    let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), pieces::ROW_HEIGHT), Sense::hover());
    ui.painter().rect_filled(head, 0.0, theme::TABLE_HEAD);
    ui.painter().hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0_f32, theme::TABLE_HEAD_LINE));
    let left_of = |column: usize| head.left() + SIZE_COLUMNS.get(column).map_or(head.width(), |part| (part * head.width()).round());
    fit_text(ui, head.left_center() + vec2(7.0, 0.0), tr!("State"), body_font(), theme::WEAK, left_of(0) - head.left() - 14.0);
    for (column, size) in LabelSize::ALL.into_iter().enumerate() {
        fit_text(ui, pos2(left_of(column) + 7.0, head.center().y), size.label(), body_font(), theme::WEAK, left_of(column + 1) - left_of(column) - 10.0);
    }
    let in_the_air = LabelKind::in_the_air(app.profile.symbols);
    let kinds = if in_the_air.contains(&app.labels.kind) { in_the_air } else { &LabelKind::ON_THE_GROUND[..] };
    for &kind in kinds {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), pieces::ROW_HEIGHT), Sense::hover());
        ui.painter().hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0_f32, theme::BORDER));
        ui.painter().rect_filled(Rect::from_center_size(pos2(row.left() + 11.0, row.center().y), Vec2::splat(8.0)), 0.0, sample::color(&app.theme, &app.profile, kind));
        fit_text(ui, pos2(row.left() + 23.0, row.center().y), kind.label(), body_font(), theme::TEXT, left_of(0) - row.left() - 28.0);
        for (column, size) in LabelSize::ALL.into_iter().enumerate() {
            let place = Rect::from_x_y_ranges(left_of(column)..=left_of(column + 1), row.y_range());
            let response = ui.interact(place, ui.id().with(("shown", kind, size)), Sense::click());
            let is_shown = edit::find(app.profile.style(kind).lines(size), field.shows).is_some();
            if response.hovered() {
                ui.painter().rect_filled(place.shrink2(vec2(0.0, 1.0)), 0.0, theme::HOVER);
            }
            if is_shown || response.hovered() {
                let color = if is_shown { GOOD } else { theme::DISABLED };
                icons::paint(ui, icon!("check"), pos2(place.left() + 14.0, place.center().y), 12.0, color);
            }
            response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, is_shown, tr!("{state}, {size}", state = kind.label(), size = size.label())));
            if response.clicked() {
                edit::tick(app.profile.style_mut(kind).lines_mut(size), field.clone());
                if (kind, size) == (app.labels.kind, app.labels.size) {
                    app.labels.selected = None;
                }
            }
        }
    }
}
