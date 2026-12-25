//! Spacing on final: the last 30 NM on one line, with the distance wanted behind each flight.

use super::radar::{CAUTION, RUNWAY};
use super::talkdown::{self, Advice};
use crate::app::App;
use egui::{Align2, Color32, FontId, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use i18n::tr;
use ui::theme;

const LENGTH_NM: f64 = 30.0;
/// Of what is drawn, centred in a higher panel.
const HEIGHT: f32 = 164.0;
const AXIS: Color32 = Color32::from_rgb(0x3a, 0x3f, 0x46);
const TICK: Color32 = Color32::from_rgb(0x4a, 0x50, 0x58);
const NAME: Color32 = Color32::from_rgb(0xf4, 0xf7, 0xf8);

pub fn show(app: &mut App, ui: &mut Ui) {
    // four points less than what is left: a scroll bar would come and go
    let size = vec2(ui.available_width(), (ui.available_height() - 4.0).clamp(130.0, 400.0));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter_at(rect);
    let top = rect.top() + (rect.height() - HEIGHT).max(0.0) / 2.0;
    let (left, touchdown) = (rect.left() + 35.0, (rect.right() - 90.0).max(rect.left() + 100.0));
    let x = |to_go_nm: f64| touchdown - (to_go_nm / LENGTH_NM) as f32 * (touchdown - left);
    let (axis, line, names) = (top + 92.0, top + 78.0, top + 43.0);

    for nm in (0..=LENGTH_NM as u32).step_by(5) {
        let at = x(nm as f64);
        painter.vline(at.round() + 0.5, axis..=axis + 8.0, Stroke::new(1.0_f32, TICK));
        let name = if nm == 0 { tr!("TD").to_string() } else { nm.to_string() };
        painter.text(pos2(at, axis + 22.0), Align2::CENTER_CENTER, name, FontId::proportional(11.0), theme::WEAK);
    }
    painter.hline(left..=touchdown, axis, Stroke::new(1.0_f32, AXIS));
    painter.hline(touchdown..=touchdown + 40.0, axis, Stroke::new(5.0_f32, RUNWAY));

    let state = &app.approach;
    let wanted_nm = state.settings.spacing_nm;
    let shown = state.sequence.iter().take_while(|inbound| inbound.to_go_nm <= LENGTH_NM).count();
    for (index, inbound) in state.sequence[..shown].iter().enumerate().filter(|(_, inbound)| inbound.fix.is_some()) {
        let is_too_close = state.sequence.get(index + 1).and_then(|next| next.behind_nm).is_some_and(|gap_nm| gap_nm < wanted_nm);
        let (color, opacity, half_height) = if is_too_close { (CAUTION, 0.22, 14.0) } else { (theme::ACCENT, 0.18, 12.0) };
        let (tip, back) = (x(inbound.to_go_nm), x(inbound.to_go_nm + wanted_nm).max(left));
        let corners = vec![pos2(tip, line), pos2(back, line - half_height), pos2(back, line + half_height)];
        painter.add(Shape::convex_polygon(corners, color.gamma_multiply(opacity), Stroke::new(1.0_f32, color)));
    }
    let mut last_name: Option<Rect> = None;
    let mut clicked = None;
    for inbound in &state.sequence[..shown] {
        let at = pos2(x(inbound.to_go_nm), line);
        painter.circle_filled(at, 5.0, NAME);
        // two flights very close: the second name goes above the first
        let galley = painter.layout_no_wrap(inbound.name.clone(), theme::semibold(13.0), NAME);
        let mut name = Align2::CENTER_CENTER.anchor_size(pos2(at.x, names), galley.size());
        if let Some(last) = last_name.filter(|last| last.expand2(vec2(6.0, 0.0)).intersects(name)) {
            name = name.translate(vec2(0.0, last.top() - name.bottom()));
        }
        painter.galley(name.min, galley, NAME);
        last_name = Some(name);
        if response.hover_pos().is_some_and(|pointer| pointer.distance(at) < 12.0 || name.contains(pointer)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            clicked = response.clicked().then(|| inbound.subject.clone());
        }
    }
    let advice = state.sequence.windows(2).find_map(|pair| Some((pair, talkdown::spacing_advice(&pair[0], &pair[1], wanted_nm)?)));
    if let Some((pair, advice)) = advice {
        let words = advice_words(&advice, &pair[0].name, &pair[1].name, wanted_nm);
        let galley = painter.layout_no_wrap(words, FontId::proportional(12.5), CAUTION);
        let right = x(pair[1].to_go_nm + wanted_nm) - 24.0;
        let beside = Align2::RIGHT_CENTER.anchor_size(pos2(right, line), galley.size());
        let is_free = beside.left() > rect.left() + 8.0 && !state.sequence[..shown].iter().any(|inbound| (beside.left() - 10.0..=beside.right() + 10.0).contains(&x(inbound.to_go_nm)));
        let place = if is_free { beside.min } else { pos2((right - galley.size().x).max(rect.left() + 8.0), top + 8.0) };
        painter.galley(place, galley, CAUTION);
    }
    if let Some(subject) = clicked {
        super::select(app, subject);
    }
}

fn advice_words(advice: &Advice, leader: &str, follower: &str, wanted_nm: f64) -> String {
    let miles = |nm: f64| i18n::format_decimal(nm, 1);
    let wanted = super::short_decimal(wanted_nm);
    let gap = miles(advice.gap_nm);
    match advice.speed_kt {
        Some(speed_kt) if advice.gap_nm < wanted_nm => tr!("{gap} NM, {wanted} wanted: slow {callsign} to {speed} kt", gap = gap, wanted = wanted, callsign = follower, speed = speed_kt),
        Some(speed_kt) => {
            let later = miles(advice.gap_at_landing_nm);
            tr!("{gap} NM, {later} when {leader} lands, {wanted} wanted: slow {callsign} to {speed} kt", gap = gap, later = later, leader = leader, wanted = wanted, callsign = follower, speed = speed_kt)
        }
        None => tr!("{gap} NM, {wanted} wanted: {callsign} cannot slow down enough", gap = gap, wanted = wanted, callsign = follower),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_to_do_about_the_spacing() {
        let advice = Advice { gap_nm: 4.9, gap_at_landing_nm: 3.8, speed_kt: Some(160) };
        assert_eq!(advice_words(&advice, "HAWG41", "UZI31", 5.0), "4.9 NM, 5 wanted: slow UZI31 to 160 kt");
        let later = Advice { gap_nm: 5.6, gap_at_landing_nm: 3.5, speed_kt: Some(170) };
        assert_eq!(advice_words(&later, "HAWG41", "UZI31", 5.0), "5.6 NM, 3.5 when HAWG41 lands, 5 wanted: slow UZI31 to 170 kt");
    }
}
