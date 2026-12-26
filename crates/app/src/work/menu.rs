//! Menus opened by the fields of a label: each value says what it would lead to before it is given.

use crate::app::App;
use egui::{Color32, FontId, Pos2, Rect, Sense, Ui, Vec2};
use i18n::tr;
use picture::conflict::{LevelProbe, Minima, Near};
use picture::{Contact, Identity, Order, Subject, geometry};
use ui::theme;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuKind {
    Level,
    ExitLevel,
    Heading,
    Speed,
    Direct,
    /// Which sector takes it.
    Transfer,
    /// Who should look at it.
    PointOut,
    /// What an echo is, according to the controller.
    Identity,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Menu {
    pub subject: Subject,
    pub kind: MenuKind,
    /// The click that opened it.
    pub at: Pos2,
    /// What it must not cover: the label as it was then, for a label changes size with the mouse.
    beside: Rect,
    /// Nor the aircraft itself, as it was then.
    symbol: Option<Rect>,
}

impl Menu {
    pub fn new(app: &App, subject: Subject, kind: MenuKind, at: Pos2) -> Menu {
        let label = app.traffic.label_rect(&subject).filter(|label| label.expand(4.0).contains(at));
        let symbol = app.traffic.symbol_position(&subject).map(|centre| Rect::from_center_size(centre, Vec2::splat(SYMBOL_ROOM)));
        Menu { subject, kind, at, beside: label.unwrap_or(Rect::from_min_size(at, Vec2::ZERO)), symbol }
    }
}

const WIDTH: f32 = 236.0;
const ROW_HEIGHT: f32 = 24.0;
const VISIBLE_ROWS: f32 = 11.0;
/// Around the centre of a symbol: that of a selected aircraft, with its ring.
const SYMBOL_ROOM: f32 = 24.0;
/// Between the menu and what it leaves free.
const GAP: f32 = 6.0;
const FREE: Color32 = Color32::from_rgb(0x7c, 0xc0, 0x8a);
/// Below this a level is refused in red, below the minimum it is a caution.
const TOO_CLOSE_NM: f64 = 3.0;

struct Row {
    value: String,
    note: String,
    note_color: Color32,
    is_current: bool,
    choice: Choice,
}

#[derive(Clone)]
enum Choice {
    Order(Order),
    /// The dialog that says who an echo is.
    Identify,
}

impl Row {
    fn plain(value: String, order: Order) -> Row {
        Row { value, note: String::new(), note_color: theme::WEAK, is_current: false, choice: Choice::Order(order) }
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
        MenuKind::Transfer => tr!("Transfer to"),
        MenuKind::PointOut => tr!("Point out to"),
        MenuKind::Identity => tr!("What it is"),
    }
}

fn level_rows(contact: &Contact, contacts: &[Contact], minima: Minima, is_exit: bool) -> Vec<Row> {
    // around the middle of the list when nobody ever gave it a level
    const USUAL_LEVEL: u16 = 100;
    let measured = contact.track.flight_level().filter(|_| contact.track.coasting_s.is_none()).map(|level| level.clamp(0, 600) as u16 / 10 * 10);
    let current = if is_exit { contact.exit_level() } else { contact.work.cleared_level }.or(measured);
    let centre = current.unwrap_or(USUAL_LEVEL) / 10;
    let levels = (centre.saturating_sub(10).max(1)..=(centre + 10).min(60)).rev().map(|tens| tens * 10);
    let probe = LevelProbe::new(contact, contacts, minima);
    let row = |level: u16| {
        let is_current = current == Some(level);
        let row = Row::plain(format!("{level:03}"), if is_exit { Order::ExitLevel(level) } else { Order::Level(level) }).current(is_current);
        if is_exit {
            return if is_current { row.noted(tr!("Now"), theme::WEAK) } else { row };
        }
        match probe.at(level) {
            Near::Flight(other, distance_nm) if distance_nm < TOO_CLOSE_NM => row.noted(tr!("Conflict with {name}", name = other.name()), theme::ERROR),
            Near::Flight(other, distance_nm) => row.noted(tr!("{distance} NM from {name}", distance = i18n::format_decimal(distance_nm, 1), name = other.name()), theme::WARN),
            Near::UnknownLevel(other, _) => row.noted(tr!("{name}, level unknown", name = other.name()), theme::WARN),
            Near::NotKnown | Near::Nobody if is_current => row.noted(tr!("Now"), theme::WEAK),
            Near::NotKnown | Near::Nobody if contact.exit_level() == Some(level) => row.noted(tr!("Exit level"), theme::WEAK),
            Near::Nobody => row.noted(tr!("Free"), FREE),
            Near::NotKnown => row,
        }
    };
    levels.map(row).collect()
}

fn heading_rows(contact: &Contact, variation_deg: f64) -> Vec<Row> {
    let measured = contact.track.has_velocity.then(|| (((contact.track.course_deg() - variation_deg) / 10.0).round() as i32 * 10).rem_euclid(360) as u16);
    let own = Row::plain(tr!("Own navigation").into(), Order::Heading(None)).current(contact.work.heading.is_none());
    let plain = |heading: i32| {
        let heading = (heading - 1).rem_euclid(360) as u16 + 1;
        Row::plain(format!("{heading:03}"), Order::Heading(Some(heading)))
    };
    let Some(current) = contact.work.heading.or(measured) else {
        // no radar has given its course yet: there is no left nor right
        return std::iter::once(own).chain((1..=36).map(|tens| plain(tens * 10))).collect();
    };
    let turns = (-9..=9).map(|tens: i32| {
        let row = plain(i32::from(current) + tens * 10).current(tens == 0 && contact.work.heading.is_some());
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
    let now = contact.track.has_velocity.then(|| (contact.track.speed_kt() / 20.0).round() as u16 * 20);
    let speeds = (6..=26).rev().map(|step| step * 20).map(|speed: u16| {
        let row = Row::plain(format!("{speed}"), Order::Speed(Some(speed))).current(contact.work.speed == Some(speed));
        if Some(speed) == now { row.noted(tr!("Speed over the ground now"), theme::WEAK) } else { row }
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
    // back on the approach of its plan, which is not a point of the map
    let approach = Some(exit_point).filter(|point| point.starts_with("ILS")).map(|point| {
        Row::plain(point.to_string(), Order::Direct(point.to_string())).noted(tr!("The approach of its plan"), theme::WEAK).current(contact.next_point() == Some(point))
    });
    approach.into_iter().chain(places.into_iter().map(row)).collect()
}

fn transfer_rows(contact: &Contact, sectors: &[&picture::chart::Sector]) -> Vec<Row> {
    let row = |sector: &&picture::chart::Sector| {
        let is_there = contact.work.transferred_to.as_deref() == Some(sector.code.as_str());
        Row::plain(sector.name.clone(), Order::Transfer(sector.code.clone())).noted(sector.frequency.as_str(), theme::WEAK).current(is_there)
    };
    sectors.iter().map(row).collect()
}

fn point_out_rows(sectors: &[&picture::chart::Sector]) -> Vec<Row> {
    let row = |sector: &&picture::chart::Sector| Row::plain(sector.name.clone(), Order::PointOut { by: String::new(), to: sector.code.clone() }).noted(sector.frequency.as_str(), theme::WEAK);
    sectors.iter().map(row).collect()
}

fn identity_rows(contact: &Contact) -> Vec<Row> {
    let declared = contact.work.declaration.as_ref().map_or(Identity::Pending, |declaration| declaration.identity);
    let row = |identity| {
        let row = Row::plain(super::speech::identity(identity).into(), Order::declare(identity)).current(identity == declared);
        if identity == Identity::Pending { row.noted(tr!("Nobody says"), theme::WEAK) } else { row }
    };
    let identify = Row { value: tr!("Identify…").into(), note: tr!("Name, note, flight plan").into(), note_color: theme::WEAK, is_current: false, choice: Choice::Identify };
    Identity::ALL.into_iter().map(row).chain([identify]).collect()
}

/// On the left of the label if there is room, else on its right, or on a side of the symbol: where it covers neither.
fn left_edge(label: Rect, symbol: Option<Rect>, rows: egui::Rangef, window: Rect) -> f32 {
    // the tool palette is on the left
    let is_inside = |left: f32| left > window.left() + 40.0 && left + WIDTH <= window.right();
    let is_free = |left: f32| {
        let menu = Rect::from_x_y_ranges(left..=left + WIDTH, rows);
        !menu.intersects(label) && !symbol.is_some_and(|symbol| menu.intersects(symbol))
    };
    let sides = |rect: Rect| [rect.left() - GAP - WIDTH, rect.right() + GAP];
    let of_label = sides(label);
    let places = of_label.into_iter().chain(symbol.into_iter().flat_map(sides));
    places.into_iter().find(|&left| is_inside(left) && is_free(left)).unwrap_or(if is_inside(of_label[0]) { of_label[0] } else { of_label[1] })
}

/// The menu that is open, if any; a choice or a click elsewhere closes it.
pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(menu) = app.work.menu.clone() else { return };
    let Some(session) = &app.session else { return };
    // lost by the radars meanwhile: nothing can be given any more
    let Some(contact) = session.contact(&menu.subject) else { return app.work.menu = None };
    let rows = match menu.kind {
        MenuKind::Level => level_rows(contact, &session.contacts, session.minima, false),
        MenuKind::ExitLevel => level_rows(contact, &session.contacts, session.minima, true),
        MenuKind::Heading => heading_rows(contact, app.chart.variation_deg),
        MenuKind::Speed => speed_rows(contact),
        MenuKind::Direct => direct_rows(contact, &app.chart),
        MenuKind::Transfer => transfer_rows(contact, &super::sectors_to_transfer_to(app, contact)),
        MenuKind::PointOut => {
            let is_neighbour = |sector: &&picture::chart::Sector| crate::shared::view(app).is_none_or(|shared| !shared.is_mine(&sector.code));
            point_out_rows(&super::sectors_to_transfer_to(app, contact).into_iter().filter(is_neighbour).collect::<Vec<_>>())
        }
        MenuKind::Identity => identity_rows(contact),
    };
    let name = contact.name();
    if rows.is_empty() {
        let message = if matches!(menu.kind, MenuKind::Transfer | MenuKind::PointOut) { if crate::shared::view(app).is_some() { tr!("Nobody else is there") } else { tr!("This map has no sector to transfer to") } } else { tr!("This map has no point to go to") };
        app.status = Some((message.to_string(), true));
        return app.work.menu = None;
    }
    let height = ROW_HEIGHT * (rows.len() as f32).min(VISIBLE_ROWS) + ROW_HEIGHT + 2.0;
    // beside the label, or it could not be read; never outside the window
    let window = ctx.content_rect();
    let top = (menu.at.y - height / 2.0).clamp(window.top() + 80.0, (window.bottom() - 60.0 - height).max(window.top() + 80.0));
    let left = left_edge(menu.beside, menu.symbol, egui::Rangef::new(top, top + height), window);
    let mut chosen = None;
    let area = egui::Area::new(egui::Id::new("clearance-menu")).order(egui::Order::Foreground).fixed_pos(egui::pos2(left, top)).show(ctx, |ui| {
        let frame = egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(0x38, 0x3c, 0x43))).corner_radius(3).shadow(ctx.global_style().visuals.window_shadow);
        frame.show(ui, |ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            header(ui, title(menu.kind), &name);
            // opens at the current value
            let middle = if menu.kind == MenuKind::Level { rows.len() / 2 } else { 0 };
            let current = rows.iter().position(|row| row.is_current).unwrap_or(middle) as f32;
            let first_offset = ((current - (VISIBLE_ROWS / 2.0).floor()) * ROW_HEIGHT).max(0.0);
            let is_new = ctx.data_mut(|data| data.get_temp::<Pos2>(egui::Id::new("clearance-menu-at")).replace_if_new(data, menu.at));
            let mut list = egui::ScrollArea::vertical().id_salt(("clearance", menu.kind as u8)).max_height(ROW_HEIGHT * VISIBLE_ROWS);
            if is_new {
                list = list.vertical_scroll_offset(first_offset);
            }
            list.show(ui, |ui| {
                for row in &rows {
                    if show_row(ui, row) {
                        chosen = Some(row.choice.clone());
                    }
                }
            });
        });
    });
    if let Some(choice) = chosen {
        match choice {
            Choice::Order(order) => super::give(app, &menu.subject, order),
            Choice::Identify => super::identify::open(app, &menu.subject),
        }
        // the scope and the dialogs are drawn already
        ctx.request_repaint();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_covers_neither_the_label_nor_the_aircraft() {
        let window = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1600.0, 960.0));
        let rows = egui::Rangef::new(300.0, 590.0);
        let label_at = |left: f32| Rect::from_min_size(egui::pos2(left, 385.0), Vec2::new(105.0, 70.0));
        let symbol_at = |x: f32| Some(Rect::from_center_size(egui::pos2(x, 371.0), Vec2::splat(SYMBOL_ROOM)));
        // as in control.png: the aircraft is on the right of its label
        assert_eq!(left_edge(label_at(394.0), symbol_at(521.0), rows, window), 152.0);
        // on the left, where the menu would open: it goes to the right
        assert_eq!(left_edge(label_at(539.0), symbol_at(521.0), rows, window), 650.0);
        // no room on the left, and the aircraft on the right
        assert_eq!(left_edge(label_at(60.0), symbol_at(190.0), rows, window), 208.0);
        assert_eq!(left_edge(label_at(539.0), None, rows, window), 297.0);
    }
}
