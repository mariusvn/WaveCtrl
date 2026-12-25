//! The recording from end to end: play, jump, and what happened when.

use crate::app::App;
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use i18n::tr;
use picture::RadarState;
use ui::icons::{self, icon};
use ui::theme;

const LEFT: f32 = 96.0;
const RIGHT: f32 = 30.0;
const PAST: Color32 = Color32::from_rgb(0xc9, 0xcd, 0xd3);
const FUTURE: Color32 = Color32::from_rgb(0x4a, 0x50, 0x58);
const GRID: Color32 = Color32::from_rgb(0x2a, 0x2e, 0x34);
const LANE: Color32 = Color32::from_rgb(0x2f, 0x34, 0x3a);
const LANE_NAME: Color32 = Color32::from_rgb(0xae, 0xb3, 0xba);
const CONFLICT: Color32 = Color32::from_rgb(0xc1, 0x12, 0x1c);

struct Mark {
    time_s: f64,
    text: String,
    color: Color32,
}

pub fn show(app: &mut App, ui: &mut Ui) {
    playback(app, ui);
    let height = ui.available_height().max(108.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click_and_drag());
    let Some(session) = &app.session else { return };
    let duration_s = session.duration_s.max(1.0);
    let (left, right) = (rect.left() + LEFT, rect.right() - RIGHT);
    let x_of = |time_s: f64| left + (right - left) * (time_s / duration_s) as f32;
    let now_s = session.time_s();
    let color_at = |time_s: f64, past: Color32, future: Color32| if time_s <= now_s { past } else { future };
    let painter = ui.painter();
    let small = FontId::proportional(11.0);

    let step_s = [15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0].into_iter().find(|step_s| (right - left) as f64 * step_s / duration_s >= 90.0).unwrap_or(7200.0);
    // on round times of the day, not of the recording
    let first_s = step_s - session.start_unix_s.rem_euclid(step_s as i64) as f64;
    let mut line_s = if first_s == step_s { 0.0 } else { first_s };
    while line_s <= duration_s {
        painter.vline(x_of(line_s), rect.top() + 24.0..=rect.top() + 84.0, Stroke::new(1.0_f32, GRID));
        let text = if step_s < 60.0 { session.clock(line_s) } else { session.short_clock(line_s) };
        painter.text(egui::pos2(x_of(line_s), rect.top() + 96.0), Align2::CENTER_CENTER, text, small.clone(), theme::WEAK);
        line_s += step_s;
    }
    let radio_y = 56.0;
    for (name, y) in [(tr!("Conflicts"), 36.0), (tr!("Radio"), radio_y), (tr!("Commands"), 76.0)] {
        painter.text(egui::pos2(rect.left() + 14.0, rect.top() + y), Align2::LEFT_CENTER, name, FontId::proportional(11.5), LANE_NAME);
        painter.hline(left..=right, rect.top() + y, Stroke::new(1.0_f32, LANE));
    }
    if let Some(summary) = &app.debrief.summary {
        for &(from_s, to_s) in &summary.found.conflicts {
            let bar = Rect::from_min_max(egui::pos2(x_of(from_s), rect.top() + 31.0), egui::pos2(x_of(to_s).max(x_of(from_s) + 3.0), rect.top() + 41.0));
            painter.rect_filled(bar, 0.0, CONFLICT);
        }
    }
    for (from_s, to_s) in app.control.radio_calls(session) {
        let bar = Rect::from_min_max(egui::pos2(x_of(from_s), rect.top() + radio_y - 4.0), egui::pos2(x_of(to_s).max(x_of(from_s) + 2.0), rect.top() + radio_y + 4.0));
        painter.rect_filled(bar, 0.0, color_at(from_s, Color32::from_rgb(0x5e, 0x8d, 0xf6), Color32::from_rgb(0x3a, 0x46, 0x57)));
    }
    for command in session.board.all().iter().filter(|command| command.time_s > 0.0) {
        painter.vline(x_of(command.time_s), rect.top() + 71.0..=rect.top() + 81.0, Stroke::new(1.5_f32, color_at(command.time_s, PAST, FUTURE)));
    }
    for mark in marks(app) {
        let x = x_of(mark.time_s);
        let is_right = x + 130.0 < right;
        let turn = if is_right { 6.0 } else { -6.0 };
        painter.line(vec![egui::pos2(x, rect.top() + 84.0), egui::pos2(x, rect.top() + 13.0), egui::pos2(x + turn, rect.top() + 13.0)], Stroke::new(1.0_f32, mark.color));
        let align = if is_right { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER };
        painter.text(egui::pos2(x + turn * 5.0 / 3.0, rect.top() + 13.0), align, mark.text, FontId::proportional(11.5), mark.color);
    }
    let x = x_of(now_s);
    painter.vline(x, rect.top() + 20.0..=rect.top() + 86.0, Stroke::new(2.0_f32, Color32::WHITE));
    let head = [(-6.0, 12.0), (6.0, 12.0), (6.0, 17.0), (0.0, 23.0), (-6.0, 17.0)].map(|(across, down)| egui::pos2(x + across, rect.top() + down));
    painter.add(egui::Shape::convex_polygon(head.to_vec(), Color32::WHITE, Stroke::NONE));

    if let Some(pointer) = response.interact_pointer_pos().filter(|_| response.clicked() || response.dragged()) {
        session.player.jump(((pointer.x - left) / (right - left)).clamp(0.0, 1.0) as f64 * duration_s);
    }
    if let Some(pointer) = response.hover_pos().filter(|pointer| pointer.x >= left) {
        let time_s = ((pointer.x - left) / (right - left)).clamp(0.0, 1.0) as f64 * duration_s;
        response.on_hover_text_at_pointer(session.clock(time_s));
    }
}

/// Radars lost until now: what the controller knows, not what will happen.
fn marks(app: &App) -> Vec<Mark> {
    let Some(session) = &app.session else { return Vec::new() };
    let lost = session.picture().radars.iter().filter_map(|radar| match radar.state {
        RadarState::Lost { since_s } => Some(Mark { time_s: since_s, text: tr!("{radar} lost", radar = radar.name), color: app.theme.unseen }),
        RadarState::Working => None,
    });
    lost.collect()
}

/// The next moment worth seeing, forwards or backwards.
fn neighbour_event_s(app: &App, is_forwards: bool) -> Option<f64> {
    let session = app.session.as_ref()?;
    let now_s = session.time_s();
    let commands = session.board.all().iter().map(|command| command.time_s);
    let conflicts = app.debrief.summary.iter().flat_map(|summary| summary.found.conflicts.iter().map(|conflict| conflict.0));
    let events = commands.chain(conflicts).chain(marks(app).into_iter().map(|mark| mark.time_s));
    if is_forwards { events.filter(|&time_s| time_s > now_s + 0.5).min_by(f64::total_cmp) } else { events.filter(|&time_s| time_s < now_s - 0.5).max_by(f64::total_cmp) }
}

fn playback(app: &mut App, ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::hover());
    let mut line = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(8.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    line.spacing_mut().item_spacing.x = 4.0;
    let Some(session) = &app.session else { return };
    let (player, moment) = (&session.player, &session.moment);
    let mut jump_to_s = None;
    if icons::button(&mut line, 24.0, icon!("chevron-left"), tr!("Previous event"), true, false).clicked() {
        jump_to_s = Some(neighbour_event_s(app, false).unwrap_or(0.0));
    }
    let (place, _) = line.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
    if play_button(&mut line, place, moment.is_playing) {
        player.play(!moment.is_playing);
    }
    if icons::button(&mut line, 24.0, icon!("chevron-right"), tr!("Next event"), true, false).clicked() {
        jump_to_s = neighbour_event_s(app, true);
    }
    line.add_space(4.0);
    line.label(egui::RichText::new(session.clock(session.time_s())).font(theme::semibold(14.0)).color(Color32::from_rgb(0xf4, 0xf7, 0xf8)));
    line.add_space(4.0);
    const SPEEDS: [u32; 4] = [1, 2, 8, 32];
    let mut chosen = SPEEDS.iter().position(|&speed| speed == moment.speed).unwrap_or(SPEEDS.len());
    if ui::dialog::segmented(&mut line, &mut chosen, &["1×", "2×", "8×", "32×"]) {
        player.set_speed(SPEEDS[chosen]);
    }
    if let Some(time_s) = jump_to_s {
        player.jump(time_s);
    }
}

/// Play or pause, drawn here: Casing has neither icon. Returns true on a click.
pub fn play_button(ui: &mut Ui, rect: Rect, is_playing: bool) -> bool {
    let name = if is_playing { tr!("Pause") } else { tr!("Play") };
    let response = ui.interact(rect, ui.id().with("play-or-pause"), Sense::click());
    let (fill, border) = if is_playing { (theme::SEL_BG, theme::SEL_BORDER) } else if response.hovered() { (theme::HOVER, theme::HOVER_BORDER) } else { (Color32::TRANSPARENT, Color32::TRANSPARENT) };
    ui.painter().rect(rect, 3.0, fill, Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);
    let centre = rect.center();
    let stroke = Stroke::new(1.4_f32, if is_playing { theme::SEL_TEXT } else { theme::ICON });
    if is_playing {
        for x in [-2.5, 2.5] {
            ui.painter().vline(centre.x + x, centre.y - 5.0..=centre.y + 5.0, stroke);
        }
    } else {
        let corners: Vec<Pos2> = [(-3.5, -5.0), (5.0, 0.0), (-3.5, 5.0)].map(|(x, y)| centre + Vec2::new(x, y)).to_vec();
        ui.painter().add(egui::Shape::closed_line(corners, stroke));
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    response.on_hover_text(name).clicked()
}
