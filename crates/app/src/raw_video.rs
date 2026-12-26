//! Raw video on the scope of Control: what one radar receives, under the traffic. Off until the controller asks for it.

use crate::app::App;
use crate::charts;
use crate::control::draw;
use crate::control::floating::FloatingWindow;
use crate::control::radars::kind_text;
use egui::{Align2, Rect, Sense, Ui, Vec2, pos2, vec2};
use i18n::tr;
use picture::{RadarState, RadarStatus};
use scope::{PolarLayer, PolarLook};
use serde::{Deserialize, Serialize};
use ui::icons::{self, icon};
use ui::theme;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Stage {
    #[default]
    Off,
    Raw,
    /// Once still echoes are taken away.
    Filtered,
}

/// Kept with the preferences.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct RawVideo {
    /// Its name; empty, or of a radar that is not there: the first one that works.
    pub radar: String,
    pub stage: Stage,
    /// In percent.
    pub brightness: u8,
    /// What is left of an echo after a turn, in percent.
    pub afterglow: u8,
}

impl Default for RawVideo {
    fn default() -> RawVideo {
        RawVideo { radar: String::new(), stage: Stage::Off, brightness: 50, afterglow: 50 }
    }
}

/// More would hide the labels: the brightest echo covers less than half of the ground.
const STRONGEST: f32 = 0.45;
/// Once filtered, echoes are few and small: they may be brighter.
const STRONGEST_FILTERED: f32 = 1.2;

impl RawVideo {
    pub fn within_limits(self) -> RawVideo {
        RawVideo { brightness: self.brightness.min(100), afterglow: self.afterglow.min(100), ..self }
    }

    /// How much of the ground a full echo covers. The eye sees small differences better in the dark.
    fn strength(&self) -> f32 {
        let strongest = if self.stage == Stage::Filtered { STRONGEST_FILTERED } else { STRONGEST };
        strongest * (f32::from(self.brightness) / 100.0).sqrt()
    }

    /// Index in the picture of the radar that it shows.
    pub fn radar_in(&self, radars: &[RadarStatus]) -> Option<usize> {
        let is_working = |radar: &&RadarStatus| radar.state == RadarState::Working;
        radars.iter().position(|radar| radar.name == self.radar && is_working(&radar)).or_else(|| radars.iter().position(|radar| is_working(&radar)))
    }
}

/// Opens its window, or closes it. Whoever opens it wants to see something: it starts on what comes back.
pub fn toggle(app: &mut App) {
    app.control.floating.toggle(FloatingWindow::RawVideo);
    app.preferences.raw_video.stage = if app.control.floating.is_open(FloatingWindow::RawVideo) { Stage::Raw } else { Stage::Off };
}

/// The radar whose video this view needs: none once the window is closed, which alone can switch it off.
pub fn watched(app: &App) -> Option<usize> {
    if !app.control.floating.is_open(FloatingWindow::RawVideo) {
        return None;
    }
    let settings = &app.preferences.raw_video;
    (settings.stage != Stage::Off).then(|| settings.radar_in(&app.session.as_ref()?.picture().radars)).flatten()
}

/// Under the traffic. The window is drawn again as long as the beam turns, and only then.
pub fn layer(app: &mut App, ctx: &egui::Context) -> Option<PolarLayer> {
    let radar = watched(app).filter(|_| crate::shared::view(app).is_none())?;
    let settings = app.preferences.raw_video.clone();
    let color = app.theme.video;
    let session = app.session.as_mut()?;
    let beam_s = session.follow_beam();
    if session.moment.is_playing {
        ctx.request_repaint();
    }
    let (picture, beam_deg) = session.video_at(beam_s).filter(|(picture, _)| picture.video.radar == radar)?;
    let image = if settings.stage == Stage::Filtered { &picture.filtered } else { &picture.raw };
    let look = PolarLook::Video { color, strongest: color, strength: settings.strength(), beam_deg, afterglow: f32::from(settings.afterglow) / 100.0 };
    Some(PolarLayer { image: image.clone(), centre: picture.video.centre, range_m: picture.video.range_m, look })
}

pub const WINDOW_SIZE: Vec2 = Vec2::new(236.0, 122.0);

/// The content of its window.
pub fn controls(ui: &mut Ui, place: Rect, settings: &mut RawVideo, radars: &[RadarStatus]) {
    let place = place.shrink2(vec2(10.0, 8.0));
    let row = |top: f32, height: f32| Rect::from_min_size(pos2(place.left(), place.top() + top), Vec2::new(place.width(), height));
    choose_radar(ui, row(0.0, 24.0), settings, radars);
    let stages = [(tr!("Off"), Stage::Off), (tr!("Raw"), Stage::Raw), (tr!("Filtered"), Stage::Filtered)];
    let segments = stages.map(|(name, stage)| (name, settings.stage == stage));
    if let Some(chosen) = draw::wide_segments(ui, row(32.0, 24.0), ui.id().with("video-stage"), &segments) {
        settings.stage = stages[chosen].1;
        ui.ctx().request_repaint();
    }
    // both sliders start at the same place, whatever the language
    let names = [tr!("Brightness"), tr!("Afterglow")].map(|name| ui.painter().layout_no_wrap(name.to_string(), draw::body(), theme::WEAK));
    let left = names.iter().map(|name| name.size().x).fold(0.0, f32::max) + 10.0;
    let is_on = settings.stage != Stage::Off;
    for ((i, name), value) in names.into_iter().enumerate().zip([&mut settings.brightness, &mut settings.afterglow]) {
        let line = row(64.0 + 22.0 * i as f32, 20.0);
        draw::put(ui, line.left_center(), Align2::LEFT_CENTER, name);
        let mut slider_ui = ui.new_child(egui::UiBuilder::new().id_salt(("video-slider", i)).max_rect(line.with_min_x(line.left() + left)).layout(egui::Layout::left_to_right(egui::Align::Center)));
        slider_ui.spacing_mut().slider_width = line.width() - left;
        slider_ui.spacing_mut().slider_rail_height = 4.0;
        slider_ui.spacing_mut().interact_size.y = 14.0;
        let slider = egui::Slider::new(value, if i == 0 { 10..=100 } else { 0..=100 }).show_value(false).trailing_fill(true);
        let response = slider_ui.add_enabled(is_on, slider);
        response.on_hover_text(if i == 0 { tr!("Brightness of the echoes") } else { tr!("How long an echo stays after the beam") });
    }
}

fn choose_radar(ui: &mut Ui, rect: Rect, settings: &mut RawVideo, radars: &[RadarStatus]) {
    let response = ui.interact(rect, ui.id().with("video-radar"), Sense::click());
    let is_open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
    let border = if is_open || response.has_focus() { theme::FOCUS } else if response.hovered() { theme::DISABLED } else { draw::FIELD_LINE };
    ui.painter().rect(rect, 2.0, draw::FIELD, egui::Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);
    icons::paint(ui, icon!("chevron-down"), pos2(rect.right() - 12.0, rect.center().y), 10.0, theme::WEAK);
    let shown = settings.radar_in(radars);
    if let Some((index, radar)) = shown.and_then(|index| Some((index, radars.get(index)?))) {
        ui.painter().rect_filled(Rect::from_center_size(pos2(rect.left() + 12.0, rect.center().y), Vec2::splat(9.0)), 0.0, crate::coverage::color(index));
        let name = draw::put(ui, pos2(rect.left() + 24.0, rect.center().y), Align2::LEFT_CENTER, draw::cut(ui, &radar.name, draw::body(), charts::BRIGHT, rect.width() - 48.0));
        let room = rect.right() - 26.0 - name.right() - 8.0;
        if room > 30.0 {
            draw::put(ui, pos2(rect.right() - 24.0, rect.center().y), Align2::RIGHT_CENTER, draw::cut(ui, kind_text(radar), draw::body(), theme::WEAK, room));
        }
    }
    let name = shown.map(|index| radars[index].name.as_str()).unwrap_or_default();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, format!("{}: {name}", tr!("Radar"))));
    draw::popup(&response).show(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        for (index, radar) in radars.iter().enumerate().filter(|(_, radar)| radar.state == RadarState::Working) {
            if draw::menu_row(ui, rect.width(), &radar.name, kind_text(radar), shown == Some(index)) {
                settings.radar.clone_from(&radar.name);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Color32;
    use scope::Theme;
    use scope::theme::{ThemeName, contrast};

    /// The ground under the strongest echo, at the greatest brightness.
    fn brightest_ground(theme: &Theme, ground: Color32) -> Color32 {
        ground.lerp_to_gamma(theme.video, RawVideo { brightness: 100, ..RawVideo::default() }.strength())
    }

    #[test]
    fn labels_stay_readable_above_the_brightest_echo() {
        for name in [ThemeName::Night, ThemeName::Eurocontrol, ThemeName::American] {
            let theme = Theme::named(name);
            for ground in [theme.sea, theme.land] {
                let ground = brightest_ground(&theme, ground);
                for color in [theme.assumed, theme.announced, theme.concerned, theme.caution, theme.hostile] {
                    assert!(contrast(color, ground) >= 3.0, "{name:?}, {color:?}: {}", contrast(color, ground));
                }
                assert!(contrast(theme.not_concerned, ground) >= 2.2, "{name:?}: {}", contrast(theme.not_concerned, ground));
            }
        }
    }

    #[test]
    fn it_shows_the_chosen_radar_while_that_one_works() {
        let radar = |name: &str, state| RadarStatus { name: name.into(), state, ..RadarStatus::default() };
        let lost = RadarState::Lost { since_s: 1.0 };
        let video = RawVideo { radar: "Kobuleti".into(), ..RawVideo::default() };
        assert_eq!(video.radar_in(&[radar("Senaki", RadarState::Working), radar("Kobuleti", RadarState::Working)]), Some(1));
        assert_eq!(video.radar_in(&[radar("Gudauta", lost), radar("Senaki", RadarState::Working), radar("Kobuleti", lost)]), Some(1));
        assert_eq!(video.radar_in(&[radar("Kobuleti", lost)]), None);
        // nothing is shown before one asks
        assert_eq!(RawVideo::default().stage, Stage::Off);
    }
}
