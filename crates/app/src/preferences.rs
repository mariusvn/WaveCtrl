//! What the user chose once and for all, and the dialog where it is chosen. What the scope shows changes more often: it is in the layers
//! menu too.

use crate::control::sectors::MapChoice;
use crate::plugins::PluginChoice;
use crate::raw_video::RawVideo;
use crate::app::App;
use crate::control::draw;
use egui::{Align2, Key, Sense, Stroke, Ui, vec2};
use i18n::tr;
use picture::Chart;
use scope::Theme;
use scope::map::Layers;
use scope::theme::{ColourVision, ThemeName};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use ui::dialog::{self, ButtonKind, DialogHeader};
use ui::theme;

/// Percents of the usual size, from 80 to 200.
const INTERFACE_SIZES: [u16; 8] = [80, 90, 100, 110, 125, 150, 175, 200];
/// Names of the choices of the history: one more than the dots it can have.
const HISTORY_CHOICES: [&str; picture::HISTORY_LENGTH + 1] = ["0", "1", "2", "3", "4", "5", "6"];
/// Seconds of flight that speed vectors can show.
pub const VECTOR_LENGTHS_S: [u16; 5] = [30, 60, 120, 180, 300];

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// Percent of the usual size.
    pub interface_size: u16,
    pub colour_vision: ColourVision,
    /// "North up" puts magnetic north up, instead of true north.
    pub is_north_magnetic: bool,
    pub reopens_last: bool,
    /// Tracks stay where their last plot put them until the next turn of an antenna, instead of moving with their speed.
    pub moves_at_turns: bool,
    /// The file of the local procedures of the user's group (`picture::Procedures`).
    pub procedures: Option<PathBuf>,
    /// Those of the Sectors panel, from the highest.
    pub maps: Vec<MapChoice>,
    /// Where DCS is, when it was not found by itself.
    pub dcs_folder: Option<PathBuf>,
    /// Those that are on.
    pub plugins: Vec<PluginChoice>,
    pub raw_video: RawVideo,
}

impl Default for Preferences {
    fn default() -> Preferences {
        Preferences { interface_size: 100, colour_vision: ColourVision::Usual, is_north_magnetic: false, reopens_last: false, moves_at_turns: false, procedures: None, maps: Vec::new(), dcs_folder: None, plugins: Vec::new(), raw_video: RawVideo::default() }
    }
}

impl Preferences {
    pub fn from_setting(text: &str) -> Preferences {
        let mut read: Preferences = ron::from_str(text).unwrap_or_default();
        read.interface_size = read.interface_size.clamp(INTERFACE_SIZES[0], INTERFACE_SIZES[INTERFACE_SIZES.len() - 1]);
        read.raw_video = read.raw_video.within_limits();
        read
    }

    pub fn to_setting(&self) -> String {
        ron::to_string(self).unwrap_or_default()
    }

    pub fn enlarge(&mut self) {
        self.interface_size = INTERFACE_SIZES.into_iter().find(|&size| size > self.interface_size).unwrap_or(self.interface_size);
    }

    pub fn reduce(&mut self) {
        self.interface_size = INTERFACE_SIZES.into_iter().rev().find(|&size| size < self.interface_size).unwrap_or(self.interface_size);
    }

    /// The direction that "north up" puts up, in degrees from the north of the flat map: that of DCS is not the true one everywhere. As the
    /// variation, it is that of the first airfield, where one works.
    pub fn north_deg(&self, chart: &Chart) -> f64 {
        if self.is_north_magnetic {
            return chart.variation_deg;
        }
        let here = chart.airfields.first().map_or([0.0, 0.0], |airfield| chart.placement.on_chart(airfield.position));
        chart.placement.turn_deg(here)
    }

    /// The colours of the scope, for this user and these layers.
    pub fn theme(&self, name: ThemeName, layers: &Layers) -> Theme {
        Theme::named(name).for_vision(self.colour_vision).with_relief_at(layers.brightness.relief)
    }
}

/// One of `VECTOR_LENGTHS_S`.
pub fn vector_length_name(length_s: u16) -> &'static str {
    match length_s {
        30 => tr!("30 s"),
        60 => tr!("1 min"),
        120 => tr!("2 min"),
        180 => tr!("3 min"),
        _ => tr!("5 min"),
    }
}

/// The length of speed vectors, for the layers menu and the preferences.
pub fn vector_length(ui: &mut Ui, layers: &mut Layers) {
    // another length, from a settings file, has no segment
    let mut chosen = VECTOR_LENGTHS_S.iter().position(|&length_s| length_s == layers.vector_length_s).unwrap_or(usize::MAX);
    if dialog::segmented(ui, &mut chosen, &VECTOR_LENGTHS_S.map(vector_length_name)) {
        layers.vector_length_s = VECTOR_LENGTHS_S[chosen];
    }
}

/// How many former positions are drawn.
pub fn history_dots(ui: &mut Ui, layers: &mut Layers) {
    let mut chosen = layers.history_dots as usize;
    if dialog::segmented(ui, &mut chosen, &HISTORY_CHOICES) {
        layers.history_dots = chosen as u8;
    }
}

const NAME_WIDTH: f32 = 130.0;

/// The name of a group of choices, with a line up to the right edge.
pub fn section(ui: &mut Ui, name: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let name_rect = draw::put(ui, rect.left_center(), Align2::LEFT_CENTER, draw::cut(ui, name, theme::semibold(12.0), dialog::TITLE, rect.width()));
    ui.painter().hline(name_rect.right() + 8.0..=rect.right(), rect.center().y.floor() + 0.5, Stroke::new(1.0_f32, dialog::BOX_LINE));
}

/// One choice: its name, and what `add` draws on its right.
pub fn choice(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(NAME_WIDTH, 22.0), Sense::hover());
        draw::put(ui, rect.left_center(), Align2::LEFT_CENTER, draw::cut(ui, name, draw::body(), dialog::LABEL, rect.width()));
        ui.vertical(add);
    });
}

/// The colours of the traffic as they are now, on the ground of the scope.
fn colours_of_traffic(ui: &mut Ui, theme: &Theme) {
    let samples = [
        (tr!("Announced"), theme.announced),
        (tr!("Assumed"), theme.assumed),
        (tr!("Concerned"), theme.concerned),
        (tr!("Hostile"), theme.hostile),
        (tr!("In conflict"), theme.conflict),
        (tr!("Not concerned"), theme.not_concerned),
    ];
    const COLUMNS: usize = 3;
    const ROW_HEIGHT: f32 = 20.0;
    let height = ROW_HEIGHT * samples.len().div_ceil(COLUMNS) as f32 + 6.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(rect, 2.0, theme.land);
    let column_width = (rect.width() - 10.0) / COLUMNS as f32;
    for (i, (name, color)) in samples.into_iter().enumerate() {
        let left = rect.left() + 12.0 + column_width * (i % COLUMNS) as f32;
        let middle = rect.top() + 3.0 + ROW_HEIGHT * ((i / COLUMNS) as f32 + 0.5);
        ui.painter().circle_filled(egui::pos2(left, middle), 4.0, color);
        draw::put(ui, egui::pos2(left + 9.0, middle), Align2::LEFT_CENTER, draw::cut(ui, name, draw::small(), color, column_width - 17.0));
    }
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    if !app.preferences_open {
        return;
    }
    let (close_clicked, x_clicked) = dialog::modal(ctx, "preferences", 480.0, DialogHeader::new(tr!("Preferences")), |ui| {
        // with a large interface on a small screen, the button stays within reach
        let room = (ctx.content_rect().height() - 110.0).max(80.0);
        egui::ScrollArea::vertical().max_height(room).show(ui, |ui| dialog::body(ui, |ui| choices(app, ui)));
        dialog::footer(ui, |ui| dialog::button(ui, tr!("Close"), ButtonKind::Plain, true).clicked())
    });
    app.preferences_open = !(close_clicked || x_clicked || ctx.input(|input| input.key_pressed(Key::Escape)));
}

fn choices(app: &mut App, ui: &mut Ui) {
    section(ui, tr!("Interface"));
    choice(ui, tr!("Language"), |ui| {
        let mut chosen = i18n::Language::ALL.iter().position(|&language| language == app.language_at_next_start).unwrap_or(0);
        if dialog::segmented(ui, &mut chosen, &i18n::Language::ALL.map(i18n::Language::native_name)) {
            app.language_at_next_start = i18n::Language::ALL[chosen];
        }
        if app.language_at_next_start != i18n::language() {
            dialog::hint(ui, tr!("Applied at the next start"));
        }
    });
    choice(ui, tr!("Size of the interface"), |ui| interface_size(app, ui));

    section(ui, tr!("Scope"));
    choice(ui, tr!("Speed Vectors"), |ui| vector_length(ui, &mut app.layers));
    choice(ui, tr!("History"), |ui| history_dots(ui, &mut app.layers));
    choice(ui, tr!("North Up"), |ui| {
        let former_deg = app.preferences.north_deg(&app.chart);
        if dialog::segmented_switch(ui, &mut app.preferences.is_north_magnetic, [tr!("True north"), tr!("Magnetic north")]) {
            // the map keeps the rotation it was given
            app.view.turn(app.preferences.north_deg(&app.chart) - former_deg);
        }
    });
    choice(ui, tr!("Tracks move"), |ui| {
        dialog::segmented_switch(ui, &mut app.preferences.moves_at_turns, [tr!("Smoothly"), tr!("At each turn of the antenna")]);
        if app.preferences.moves_at_turns {
            dialog::hint(ui, tr!("Each track waits where it was last seen"));
        }
    });
    choice(ui, tr!("Colour vision"), |ui| {
        const VISIONS: [ColourVision; 3] = [ColourVision::Usual, ColourVision::RedGreen, ColourVision::BlueYellow];
        let mut chosen = VISIONS.iter().position(|&vision| vision == app.preferences.colour_vision).unwrap_or(0);
        if dialog::segmented(ui, &mut chosen, &[tr!("Usual"), tr!("Red-green"), tr!("Blue-yellow")]) {
            app.preferences.colour_vision = VISIONS[chosen];
        }
        colours_of_traffic(ui, &app.theme);
        if app.preferences.colour_vision != ColourVision::Usual {
            dialog::hint(ui, tr!("For an eye that does not tell these two colours apart"));
        }
    });

    section(ui, tr!("Local procedures"));
    procedures(app, ui);

    section(ui, tr!("At the start"));
    ui.checkbox(&mut app.preferences.reopens_last, tr!("Open the last recording again"));
}

/// The file of the group one flies with: its points, its circuits and its channels.
fn procedures(app: &mut App, ui: &mut Ui) {
    let name = app.procedures.as_ref().map(|procedures| procedures.name.clone());
    choice(ui, name.as_deref().unwrap_or(tr!("None")), |ui| {
        ui.horizontal(|ui| {
            if dialog::button(ui, tr!("Choose…"), ButtonKind::Plain, true).clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter(tr!("Local procedures"), &["ron"]).pick_file()
            {
                app.take_procedures(Some(path));
            }
            if dialog::button(ui, tr!("Remove"), ButtonKind::Plain, name.is_some()).clicked() {
                app.take_procedures(None);
            }
        });
        dialog::hint(ui, tr!("The points, circuits and radio channels of your group, from its file. Removing it holds from the next opening."));
    });
}

fn interface_size(app: &mut App, ui: &mut Ui) {
    let size = app.preferences.interface_size;
    ui.horizontal(|ui| {
        if dialog::button(ui, "−", ButtonKind::Plain, size > INTERFACE_SIZES[0]).clicked() {
            app.preferences.reduce();
        }
        let (rect, _) = ui.allocate_exact_size(vec2(48.0, 24.0), Sense::hover());
        draw::put(ui, rect.center(), Align2::CENTER_CENTER, draw::figures(ui, &tr!("{percent}%", percent = size), draw::body(), theme::TEXT));
        if dialog::button(ui, "+", ButtonKind::Plain, size < INTERFACE_SIZES[INTERFACE_SIZES.len() - 1]).clicked() {
            app.preferences.enlarge();
        }
        if dialog::button(ui, tr!("Usual size"), ButtonKind::Plain, size != 100).clicked() {
            app.preferences.interface_size = 100;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_of_the_interface_stay_within_limits() {
        let mut preferences = Preferences::default();
        preferences.enlarge();
        assert_eq!(preferences.interface_size, 110);
        (0..20).for_each(|_| preferences.enlarge());
        assert_eq!(preferences.interface_size, 200);
        (0..20).for_each(|_| preferences.reduce());
        assert_eq!(preferences.interface_size, 80);
        assert_eq!(Preferences::from_setting("(interface_size: 9000)").interface_size, 200);
    }

    #[test]
    fn preferences_come_back_and_a_damaged_file_gives_the_usual_ones() {
        let chosen = Preferences { interface_size: 125, colour_vision: ColourVision::RedGreen, is_north_magnetic: true, reopens_last: true, moves_at_turns: true, procedures: Some("group.ron".into()), maps: vec![MapChoice { path: "maps/class-b.geojson".into(), is_shown: false }], dcs_folder: Some("D:/DCS World".into()), plugins: vec![PluginChoice { file: "pairs.wasm".into(), permissions: vec!["network:example.org".into()] }], raw_video: RawVideo { radar: "Kobuleti".into(), brightness: 80, ..RawVideo::default() } };
        assert_eq!(Preferences::from_setting(&chosen.to_setting()), chosen);
        let chart = Chart { variation_deg: 6.5, ..Chart::default() };
        assert_eq!((chosen.north_deg(&chart), Preferences::default().north_deg(&chart)), (6.5, 0.0));
        assert_eq!(Preferences::from_setting("(interface"), Preferences::default());
    }

    #[test]
    fn nothing_changes_the_colours_unless_it_was_asked() {
        let layers = Layers::default();
        assert_eq!(Preferences::default().theme(ThemeName::Night, &layers), Theme::night());
    }
}
