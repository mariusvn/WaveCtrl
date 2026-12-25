//! Menus opened by the fields of a label: each value says what it would lead to before it is given.

use crate::app::App;
use egui::{Color32, FontId, Pos2, Rect, Sense, Ui, Vec2};
use i18n::tr;
use picture::{Contact, Order, Subject, conflict, geometry};
use ui::theme;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuKind {
    Level,
    ExitLevel,
    Heading,
    Speed,
    Direct,
    /// What an echo is, according to the controller.
    Identity,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Menu {
    pub subject: Subject,
    pub kind: MenuKind,
    pub at: Pos2,
}

const WIDTH: f32 = 236.0;
const ROW_HEIGHT: f32 = 24.0;
const VISIBLE_ROWS: f32 = 11.0;
const FREE: Color32 = Color32::from_rgb(0x7c, 0xc0, 0x8a);
/// Below this a level is refused in red, below the minimum it is a caution.
const TOO_CLOSE_NM: f64 = 3.0;

struct Row {
    value: String,
    note: String,
    note_color: Color32,
    is_current: bool,
    order: Order,
}

impl Row {
    fn plain(value: String, order: Order) -> Row {
        Row { value, note: String::new(), note_color: theme::WEAK, is_current: false, order }
    }

    fn noted(self, note: impl Into<String>, note_color: Color32) -> Row {
        Row { note: note.into(), note_color, ..self }
    }

    fn current(self, is_current: bool) -> Row {
        Row { is_current, ..self }
    }
}

fn title(kind: MenuKind) -> &'static str {
    match kind {
        MenuKind::Level => tr!("Cleared level"),
        MenuKind::ExitLevel => tr!("Exit level"),
        MenuKind::Heading => tr!("Heading"),
        MenuKind::Speed => tr!("Speed"),
        MenuKind::Direct => tr!("Direct to"),
        MenuKind::Identity => tr!("What it is"),
    }
}

fn level_rows(contact: &Contact, contacts: &[Contact], is_exit: bool) -> Vec<Row> {
    let level_now = contact.track.flight_level().unwrap_or(100).clamp(0, 600) as u16;
    let current = if is_exit { contact.exit_level() } else { contact.work.cleared_level }.unwrap_or(level_now / 10 * 10);
    let centre = current / 10;
    let levels = (centre.saturating_sub(10).max(1)..=(centre + 10).min(60)).rev().map(|tens| tens * 10);
    let row = |level: u16| {
        let row = Row::plain(format!("{level:03}"), if is_exit { Order::ExitLevel(level) } else { Order::Level(level) }).current(level == current);
        if is_exit {
            return if level == current { row.noted(tr!("Now"), theme::WEAK) } else { row };
        }
        match conflict::closest_if_cleared(contact, level, contacts).filter(|closest| closest.1 < conflict::MINIMUM_NM) {
            Some((other, distance_nm)) if distance_nm < TOO_CLOSE_NM => row.noted(tr!("Conflict with {name}", name = other.name()), theme::ERROR),
            Some((other, distance_nm)) => row.noted(tr!("{distance} NM from {name}", distance = i18n::format_decimal(distance_nm, 1), name = other.name()), theme::WARN),
            None if level == current => row.noted(tr!("Now"), theme::WEAK),
            None if contact.exit_level() == Some(level) => row.noted(tr!("Exit level"), theme::WEAK),
            None => row.noted(tr!("Free"), FREE),
        }
    };
    levels.map(row).collect()
}

fn heading_rows(contact: &Contact, variation_deg: f64) -> Vec<Row> {
    let course = contact.track.course_deg() - variation_deg;
    let current = contact.work.heading.unwrap_or(((course / 10.0).round() as i32 * 10).rem_euclid(360) as u16);
    let own = Row::plain(tr!("Own navigation").into(), Order::Heading(None)).current(contact.work.heading.is_none());
    let turns = (-9..=9).map(|tens: i32| {
        let heading = (current as i32 + tens * 10).rem_euclid(360) as u16;
        let heading = if heading == 0 { 360 } else { heading };
        let row = Row::plain(format!("{heading:03}"), Order::Heading(Some(heading))).current(tens == 0 && contact.work.heading.is_some());
        match tens {
            0 => row.noted(tr!("Now"), theme::WEAK),
            ..0 => row.noted(tr!("Left {degrees}°", degrees = -tens * 10), theme::WEAK),
            _ => row.noted(tr!("Right {degrees}°", degrees = tens * 10), theme::WEAK),
        }
    });
    std::iter::once(own).chain(turns).collect()
}

fn speed_rows(contact: &Contact) -> Vec<Row> {
    let free = Row::plain(tr!("Free speed").into(), Order::Speed(None)).current(contact.work.speed.is_none());
    let now = (contact.track.speed_kt() / 20.0).round() as u16 * 20;
    let speeds = (6..=26).rev().map(|step| step * 20).map(|speed: u16| {
        let row = Row::plain(format!("{speed}"), Order::Speed(Some(speed))).current(contact.work.speed == Some(speed));
        if speed == now { row.noted(tr!("Speed over the ground now"), theme::WEAK) } else { row }
    });
    std::iter::once(free).chain(speeds).collect()
}

fn direct_rows(contact: &Contact, chart: &picture::Chart) -> Vec<Row> {
    let exit_point = contact.plan.as_ref().map(|plan| plan.exit_point.as_str()).unwrap_or_default();
    let names = chart.points.iter().map(|point| (point.name.as_str(), point.position)).chain(chart.airfields.iter().map(|airfield| (airfield.code.as_str(), airfield.position)));
    let mut places: Vec<_> = names.collect();
    places.sort_by(|a, b| geometry::distance_m(contact.track.position, a.1).total_cmp(&geometry::distance_m(contact.track.position, b.1)));
    // the exit point first: it is the usual one
    places.sort_by_key(|place| place.0 != exit_point);
    let row = |(name, position): (&str, picture::Flat)| {
        let note = geometry::bearing_and_range_text(contact.track.position, position, chart.variation_deg);
        Row::plain(name.to_string(), Order::Direct(name.to_string())).noted(note, theme::WEAK).current(contact.work.direct.as_deref() == Some(name))
    };
    places.into_iter().map(row).collect()
}

fn identity_rows(contact: &Contact) -> Vec<Row> {
    let is_hostile = contact.work.state == picture::ControlState::Hostile;
    vec![
        Row::plain(tr!("Unknown").into(), Order::DeclareUnknown).current(!is_hostile && !contact.work.is_declared_friend),
        Row::plain(tr!("Friend").into(), Order::DeclareFriend).current(contact.work.is_declared_friend),
        Row::plain(tr!("Hostile").into(), Order::DeclareHostile).current(is_hostile),
    ]
}

/// The menu that is open, if any; a choice or a click elsewhere closes it.
pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(menu) = app.work.menu.clone() else { return };
    let Some(session) = &app.session else { return };
    // lost by the radars meanwhile: nothing can be given any more
    let Some(contact) = session.contact(&menu.subject) else { return app.work.menu = None };
    let rows = match menu.kind {
        MenuKind::Level => level_rows(contact, &session.contacts, false),
        MenuKind::ExitLevel => level_rows(contact, &session.contacts, true),
        MenuKind::Heading => heading_rows(contact, app.chart.variation_deg),
        MenuKind::Speed => speed_rows(contact),
        MenuKind::Direct => direct_rows(contact, &app.chart),
        MenuKind::Identity => identity_rows(contact),
    };
    let name = contact.name();
    let height = ROW_HEIGHT * (rows.len() as f32).min(VISIBLE_ROWS) + ROW_HEIGHT + 2.0;
    // beside the label, or it could not be read; never outside the window
    let window = ctx.content_rect();
    let label = app.traffic.label_rect(&menu.subject).filter(|label| label.expand(4.0).contains(menu.at)).unwrap_or(Rect::from_min_size(menu.at, Vec2::ZERO));
    let left = if label.left() - 6.0 - WIDTH > window.left() + 40.0 { label.left() - 6.0 - WIDTH } else { label.right() + 6.0 };
    let top = (menu.at.y - height / 2.0).clamp(window.top() + 80.0, (window.bottom() - 60.0 - height).max(window.top() + 80.0));
    let mut chosen = None;
    let area = egui::Area::new(egui::Id::new("clearance-menu")).order(egui::Order::Foreground).fixed_pos(egui::pos2(left, top)).show(ctx, |ui| {
        let frame = egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(0x38, 0x3c, 0x43))).corner_radius(3).shadow(ctx.global_style().visuals.window_shadow);
        frame.show(ui, |ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            header(ui, title(menu.kind), &name);
            // opens at the current value
            let current = rows.iter().position(|row| row.is_current).unwrap_or(0) as f32;
            let first_offset = ((current - (VISIBLE_ROWS / 2.0).floor()) * ROW_HEIGHT).max(0.0);
            let is_new = ctx.data_mut(|data| data.get_temp::<Pos2>(egui::Id::new("clearance-menu-at")).replace_if_new(data, menu.at));
            let mut list = egui::ScrollArea::vertical().id_salt(("clearance", menu.kind as u8)).max_height(ROW_HEIGHT * VISIBLE_ROWS);
            if is_new {
                list = list.vertical_scroll_offset(first_offset);
            }
            list.show(ui, |ui| {
                for row in &rows {
                    if show_row(ui, row) {
                        chosen = Some(row.order.clone());
                    }
                }
            });
        });
    });
    if let Some(order) = chosen {
        super::give(app, &menu.subject, order);
        close(app, ctx);
    } else if area.response.clicked_elsewhere() && ctx.input(|input| input.pointer.any_click()) && ctx.input(|input| input.pointer.interact_pos()) != Some(menu.at) {
        close(app, ctx);
    }
}

fn close(app: &mut App, ctx: &egui::Context) {
    app.work.menu = None;
    ctx.data_mut(|data| data.remove::<Pos2>(egui::Id::new("clearance-menu-at")));
}

/// Remembers for which click the menu was last opened.
trait ReplaceIfNew {
    fn replace_if_new(self, data: &mut egui::util::IdTypeMap, at: Pos2) -> bool;
}

impl ReplaceIfNew for Option<Pos2> {
    fn replace_if_new(self, data: &mut egui::util::IdTypeMap, at: Pos2) -> bool {
        data.insert_temp(egui::Id::new("clearance-menu-at"), at);
        self != Some(at)
    }
}

fn header(ui: &mut Ui, title: &str, name: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(WIDTH, ROW_HEIGHT), Sense::hover());
    ui.painter().rect_filled(rect, egui::CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 }, theme::HEADER);
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, egui::Stroke::new(1.0_f32, theme::BORDER));
    let title_rect = ui::panels::fit_text(ui, egui::pos2(rect.left() + 6.0, rect.center().y), title, theme::semibold(12.0), theme::MENU_TEXT, 150.0);
    ui::panels::fit_text(ui, egui::pos2(title_rect.right() + 6.0, rect.center().y), name, FontId::proportional(12.0), theme::WEAK, rect.right() - title_rect.right() - 12.0);
}

fn show_row(ui: &mut Ui, row: &Row) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(WIDTH, ROW_HEIGHT), Sense::click());
    if row.is_current {
        ui.painter().rect_filled(rect, 0.0, theme::SEL_BG);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, theme::HOVER);
    }
    let (font, color) = if row.is_current { (theme::semibold(13.0), theme::SEL_TEXT) } else { (FontId::proportional(13.0), theme::TEXT) };
    let value_rect: Rect = ui::panels::fit_text(ui, egui::pos2(rect.left() + 10.0, rect.center().y), &row.value, font, color, WIDTH - 20.0);
    let note_left = value_rect.right().max(rect.left() + 44.0) + 8.0;
    let note_color = if row.is_current && row.note_color == theme::WEAK { theme::SEL_NOTE } else { row.note_color };
    ui::panels::fit_text(ui, egui::pos2(note_left, rect.center().y), &row.note, FontId::proportional(12.0), note_color, rect.right() - note_left - 6.0);
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, row.is_current, format!("{} {}", row.value, row.note)));
    response.clicked()
}
