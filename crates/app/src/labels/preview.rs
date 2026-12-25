//! The label as the radar draws it: at rest, under the mouse and in conflict.

use super::drawing::context;
use super::{Section, pieces, sample};
use crate::app::App;
use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use i18n::tr;
use picture::{Contact, ControlState, Source};
use scope::label::{Composed, Ink, LabelSize, Look, compose_lines};
use scope::{Canvas, View};
use ui::panels::{body_font, fit_text};
use ui::theme;

/// Of the picture in each frame of the mock-up.
const DRAWN_WIDTH: f32 = 302.0;
const DRAWN_HEIGHT: f32 = 256.0;
const CAPTION_HEIGHT: f32 = 24.0;
const MARGIN: f32 = 10.0;
const GAP: f32 = 8.0;
/// Smaller, nothing would be read.
const LEAST_HEIGHT: f32 = 90.0;
/// Seconds between a field and the one it takes turns with, as on the radar.
const ALTERNATION_S: f64 = 3.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    let is_on_radar = app.labels.sample.contact(app.session.as_ref()).1;
    let note = if is_on_radar { tr!("with the traffic on the radar now") } else { tr!("with an invented flight") };
    let (_, is_open) = pieces::section(ui, tr!("Preview"), note, &mut app.labels.folded[Section::Preview as usize]);
    let room = ui.available_rect_before_wrap().shrink(MARGIN);
    let width = (room.width() - 2.0 * GAP) / 3.0;
    let height = room.height().min(width * (DRAWN_HEIGHT + CAPTION_HEIGHT) / DRAWN_WIDTH);
    if !is_open || height < LEAST_HEIGHT || width < LEAST_HEIGHT {
        return;
    }
    // the size one works on, unless it is only seen under the mouse
    let at_rest = match app.labels.size {
        LabelSize::Extended => app.profile.style(app.labels.kind).at_rest,
        size => size,
    };
    let captions = [(tr!("At rest"), at_rest, Look::Plain), (tr!("Under the mouse"), LabelSize::Extended, Look::Filled), (tr!("In conflict"), at_rest, Look::Conflict)];
    let time_s = ui.input(|input| input.time);
    let shows_alternate = !app.is_automated() && time_s.rem_euclid(2.0 * ALTERNATION_S) >= ALTERNATION_S;
    let mut composed = std::mem::take(&mut app.labels.preview);
    for (i, (caption, size, look)) in captions.into_iter().enumerate() {
        let frame = Rect::from_min_size(room.min + vec2(i as f32 * (width + GAP), 0.0), vec2(width, height));
        let response = ui.interact(frame, ui.id().with(("preview", i)), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, true, caption));
        let lines = app.profile.style(app.labels.kind).lines(size);
        let (contact, _) = app.labels.sample.contact(app.session.as_ref());
        compose_lines(&mut composed, lines, contact, &context(app, shows_alternate));
        let picture = Rect::from_min_max(frame.min + vec2(1.0, CAPTION_HEIGHT), frame.max - vec2(1.0, 1.0));
        draw(app, ui, picture, contact, &composed, look);
        if composed.alternates {
            let wait_s = ALTERNATION_S - time_s.rem_euclid(ALTERNATION_S);
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait_s));
        }
        let caption_place = pos2(frame.left() + 9.0, frame.top() + CAPTION_HEIGHT / 2.0);
        fit_text(ui, caption_place, caption, body_font(), theme::TEXT, width - 18.0);
        ui.painter().rect_stroke(frame, 0.0, Stroke::new(1.0_f32, theme::BORDER), egui::StrokeKind::Inside);
        ui.painter().hline(frame.x_range(), picture.top() - 0.5, Stroke::new(1.0_f32, theme::BORDER));
    }
    app.labels.preview = composed;
}

fn draw(app: &App, ui: &Ui, picture: Rect, contact: &Contact, composed: &Composed, look: Look) {
    let theme = &app.theme;
    let label_size = app.profile.label_size;
    let of_state = sample::color(theme, app.labels.kind);
    let color = if look == Look::Conflict { theme.conflict } else { of_state };
    let size = composed.size(label_size);
    let mut view = View { centre: contact.track.position, rect: picture, ..View::default() };
    let vector = if contact.track.has_velocity { view.direction_to_screen(contact.track.velocity_mps.map(|speed_mps| speed_mps * 60.0)) } else { vec2(0.0, 0.0) };
    // the label is on the right, on the side the vector leaves free, and all of it can be seen
    let is_above = vector.y > 0.0;
    let left = (picture.width() * 102.7 / DRAWN_WIDTH).min(picture.width() - size.x - 17.0 - 6.0).max(14.0);
    let below = if is_above { 14.0 } else { size.y + 6.5 + 6.0 };
    let above = if is_above { size.y + 11.3 + 6.0 } else { 14.0 };
    let top = (picture.height() * 158.7 / DRAWN_HEIGHT).min(picture.height() - below).max(above);
    let symbol = picture.min + vec2(left, top);
    view.pan(symbol - picture.center());
    let label = Rect::from_min_size(symbol + if is_above { vec2(17.0, -11.3 - size.y) } else { vec2(17.0, 6.5) }, size);

    let mut canvas = Canvas::new();
    let rings = symbol + vec2(-11.7, 20.3);
    for radius in [150.0, 240.0] {
        canvas.large_ring(rings, radius, 1.0, theme.rings, picture);
    }
    let history = &contact.track.history;
    for (i, &position) in history.iter().enumerate() {
        canvas.disc(view.to_screen(position), 1.6, color.gamma_multiply(0.68 - 0.12 * i.min(5) as f32));
    }
    canvas.line(symbol, symbol + vector, 1.4, color);
    let leader = label.clamp(symbol) - symbol;
    if composed.line_count() > 0 && leader.length() > 9.0 {
        canvas.line(symbol + leader.normalized() * 8.0, symbol + leader, 0.9, of_state.gamma_multiply(0.6));
    }
    draw_symbol(&mut canvas, contact, symbol, color);
    if composed.line_count() > 0 {
        match look {
            Look::Plain => {}
            Look::Filled => canvas.rect(label, of_state, Stroke::NONE),
            Look::Conflict => canvas.rect(label, theme.conflict_label, Stroke::new(1.0_f32, theme.conflict_text)),
        }
        composed.paint(&mut canvas, &Ink { theme, of_state, look, label_size }, label.min, usize::MAX);
    }
    scope::render::paint(ui.painter(), &view, None, theme, canvas);
}

/// As `scope::traffic` draws them.
fn draw_symbol(canvas: &mut Canvas, contact: &Contact, centre: Pos2, color: Color32) {
    if contact.work.state == ControlState::Hostile {
        canvas.polyline(&[centre + vec2(-6.0, 3.0), centre + vec2(0.0, -6.0), centre + vec2(6.0, 3.0)], 2.0, color);
        canvas.disc(centre + vec2(0.0, 1.0), 1.5, color);
    } else if contact.track.source == Source::Echo {
        canvas.line(centre + vec2(-5.0, 0.0), centre + vec2(5.0, 0.0), 1.7, color);
        canvas.line(centre + vec2(0.0, -5.0), centre + vec2(0.0, 5.0), 1.7, color);
    } else {
        canvas.disc(centre, 4.0, color);
    }
}
