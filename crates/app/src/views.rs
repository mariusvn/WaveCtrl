//! Saved views: where one looks, how close, which way is up and what the scope shows, found again with a key. They are kept as places of the
//! chart, because each simulator has a flat map of its own: one saved on a recording shows the same land on another.

use crate::action::Action;
use crate::app::App;
use crate::mode::Mode;
use egui::{Key, KeyboardShortcut, Modifiers, Ui};
use i18n::tr;
use picture::{Flat, Placement};
use scope::View;
use scope::map::Layers;
use serde::{Deserialize, Serialize};
use ui::bars::{menu_icon, menu_line};
use ui::dialog::{self, ButtonKind, DialogHeader};
use ui::icons::icon;
use ui::keymap::Action as _;

/// Alone they go to a view, with Ctrl they save the present one.
const KEYS: [Key; 9] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
const GLIDE_S: f32 = 0.2;

/// What part of the map is shown, whatever the size of the window: of the chart once saved, of the map of the recording on the screen.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
struct Place {
    centre: Flat,
    metres_per_point: f64,
    up_deg: f64,
}

impl Place {
    fn of(view: &View) -> Place {
        Place { centre: view.centre, metres_per_point: view.metres_per_point, up_deg: view.up_deg }
    }

    fn show_in(self, view: &mut View) {
        (view.centre, view.metres_per_point, view.up_deg) = (self.centre, self.metres_per_point, self.up_deg);
    }

    fn on_chart(self, placement: &Placement) -> Place {
        let centre = placement.on_chart(self.centre);
        Place { centre, up_deg: (self.up_deg - placement.turn_deg(centre)).rem_euclid(360.0), ..self }
    }

    fn on_map(self, placement: &Placement) -> Place {
        Place { centre: placement.on_map(self.centre), up_deg: (self.up_deg + placement.turn_deg(self.centre)).rem_euclid(360.0), ..self }
    }

    fn is_usable(&self) -> bool {
        self.metres_per_point.is_finite() && self.metres_per_point > 0.0 && self.up_deg.is_finite() && self.centre.iter().all(|metres| metres.is_finite())
    }

    /// `progress` from 0, here, to 1, there. The zoom goes at a steady rate and the turn takes the shorter way.
    fn towards(&self, there: &Place, progress: f64) -> Place {
        if progress >= 1.0 {
            return *there;
        }
        let metres_per_point = self.metres_per_point * (there.metres_per_point / self.metres_per_point).powf(progress);
        // with the zoom, so that one point of the screen stays still instead of the map sliding away and back
        let zoomed = there.metres_per_point - self.metres_per_point;
        let moved = if (zoomed / self.metres_per_point).abs() < 1e-3 { progress } else { (metres_per_point - self.metres_per_point) / zoomed };
        let turn_deg = (there.up_deg - self.up_deg + 180.0).rem_euclid(360.0) - 180.0;
        Place {
            centre: std::array::from_fn(|axis| self.centre[axis] + (there.centre[axis] - self.centre[axis]) * moved),
            metres_per_point,
            up_deg: (self.up_deg + turn_deg * progress).rem_euclid(360.0),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
struct SavedView {
    name: String,
    /// Name of the chart it is a place of; empty: of a recording that no chart covers. None: saved before charts had names.
    #[serde(default)]
    chart: Option<String>,
    /// 1 to 9; none when all of them are taken.
    key: Option<u8>,
    place: Place,
    /// With their brightness, the length of the vectors and the history.
    layers: Layers,
}

impl SavedView {
    fn is_of(&self, chart: &str) -> bool {
        self.chart.as_deref().is_none_or(|name| name == chart)
    }
}

/// On the way to a saved view.
struct Glide {
    from: Place,
    to: Place,
    elapsed_s: f32,
    /// As the glide left it in the last frame: when it is not there any more, the user moved the map.
    left_at: Place,
}

impl Glide {
    /// Fast at first, then slower and slower. None once the view is there, or in the hands of the user.
    fn step(mut self, view: &mut View, delta_s: f32) -> Option<Glide> {
        if Place::of(view) != self.left_at {
            return None;
        }
        self.elapsed_s += delta_s;
        let left = 1.0 - (self.elapsed_s / GLIDE_S).min(1.0) as f64;
        self.left_at = self.from.towards(&self.to, 1.0 - left.powi(3));
        self.left_at.show_in(view);
        (self.elapsed_s < GLIDE_S).then_some(self)
    }
}

#[derive(Default)]
pub struct State {
    /// By key, those without one at the end.
    saved: Vec<SavedView>,
    glide: Option<Glide>,
    /// The dialog that asks for a name, while it is open.
    asked_name: Option<AskedName>,
}

struct AskedName {
    text: String,
    needs_focus: bool,
}

impl State {
    pub fn from_setting(text: &str) -> State {
        let mut saved: Vec<SavedView> = ron::from_str(text).unwrap_or_default();
        saved.retain(|view| view.place.is_usable());
        for view in &mut saved {
            view.layers = view.layers.within_limits();
            view.key = view.key.filter(|key| (1..=KEYS.len() as u8).contains(key));
        }
        State { saved, ..State::default() }
    }

    pub fn to_setting(&self) -> String {
        ron::to_string(&self.saved).unwrap_or_default()
    }

    // Each chart has its own keys and names: `chart` is the name of the one that is shown.

    fn of_chart<'a>(&'a self, chart: &'a str) -> impl Iterator<Item = (usize, &'a SavedView)> {
        self.saved.iter().enumerate().filter(move |(_, view)| view.is_of(chart))
    }

    fn position_of_key(&self, chart: &str, key: u8) -> Option<usize> {
        self.of_chart(chart).find(|(_, view)| view.key == Some(key)).map(|(index, _)| index)
    }

    fn free_key(&self, chart: &str) -> Option<u8> {
        (1..=KEYS.len() as u8).find(|&key| self.position_of_key(chart, key).is_none())
    }

    fn position_of_name(&self, chart: &str, name: &str) -> Option<usize> {
        self.of_chart(chart).find(|(_, view)| view.name == name).map(|(index, _)| index)
    }

    /// "View 3", with a number that no name has yet.
    fn free_name(&self, chart: &str, first_number: usize) -> String {
        (first_number..).map(|number| tr!("View {number}", number = number)).find(|name| self.position_of_name(chart, name).is_none()).expect("numbers do not end")
    }

    /// In place of the view that has this key, which keeps its name. Returns the name.
    fn save_under_key(&mut self, chart: &str, key: u8, place: Place, layers: Layers) -> String {
        if let Some(index) = self.position_of_key(chart, key) {
            self.replace(index, place, layers);
            return self.saved[index].name.clone();
        }
        let name = self.free_name(chart, key as usize);
        self.add(SavedView { name: name.clone(), chart: Some(chart.to_string()), key: Some(key), place, layers });
        name
    }

    /// In place of the view that has this name.
    fn save_under_name(&mut self, chart: &str, name: String, place: Place, layers: Layers) {
        match self.position_of_name(chart, &name) {
            Some(index) => self.replace(index, place, layers),
            None => self.add(SavedView { name, chart: Some(chart.to_string()), key: self.free_key(chart), place, layers }),
        }
    }

    fn replace(&mut self, index: usize, place: Place, layers: Layers) {
        (self.saved[index].place, self.saved[index].layers) = (place, layers);
    }

    fn add(&mut self, view: SavedView) {
        self.saved.push(view);
        self.saved.sort_by_key(|view| view.key.unwrap_or(u8::MAX));
    }
}

/// Modes that show the scope whose views are saved.
fn has_scope(mode: Mode) -> bool {
    matches!(mode, Mode::Control | Mode::Debrief)
}

/// The place that is shown now, as it is saved.
fn place_shown(app: &App) -> Place {
    Place::of(&app.view).on_chart(&app.chart.placement)
}

/// 1 to 9 go to a view, Ctrl+1 to Ctrl+9 save the present one. Call it when nothing else wants the keyboard.
pub fn follow_keys(app: &mut App, ctx: &egui::Context) {
    if !has_scope(app.mode) {
        return;
    }
    let pressed = |modifiers| ctx.input_mut(|input| KEYS.iter().position(|&key| input.consume_key(modifiers, key))).map(|index| index as u8 + 1);
    if let Some(key) = pressed(Modifiers::COMMAND) {
        let place = place_shown(app);
        let name = app.views.save_under_key(&app.chart.name, key, place, app.layers);
        app.status = Some((tr!("{name} is saved under the key {key}", name = name, key = key), false));
        ctx.request_repaint();
    }
    if let Some(index) = pressed(Modifiers::NONE).and_then(|key| app.views.position_of_key(&app.chart.name, key)) {
        go_to(app, index);
        ctx.request_repaint();
    }
}

/// Shows it at the end of a short glide; at once in an automated run, whose pictures must not depend on time.
fn go_to(app: &mut App, index: usize) {
    let Some(SavedView { place, layers, .. }) = app.views.saved.get(index).cloned() else { return };
    let place = place.on_map(&app.chart.placement);
    app.layers = layers;
    if !has_scope(app.mode) {
        app.mode = Mode::Control;
    }
    if app.is_automated() || !app.is_view_placed {
        app.is_view_placed = true;
        app.views.glide = None;
        place.show_in(&mut app.view);
    } else if app.views.glide.as_ref().is_none_or(|glide| glide.to != place) {
        let from = Place::of(&app.view);
        app.views.glide = Some(Glide { from, to: place, elapsed_s: 0.0, left_at: from });
    }
}

/// Moves the view on its way. Call it at the start of each frame.
pub fn glide(app: &mut App, ctx: &egui::Context) {
    if let Some(glide) = app.views.glide.take() {
        app.views.glide = glide.step(&mut app.view, ctx.input(|input| input.stable_dt.min(0.05)));
        ctx.request_repaint();
    }
}

/// The lines of View > Saved Views.
pub fn menu(app: &mut App, ui: &mut Ui) {
    if menu_line(ui, Action::SaveView.icon(), Action::SaveView.label(), app.keymap.text(ui.ctx(), Action::SaveView), true, false).clicked() {
        app.pending.push(Action::SaveView);
    }
    if app.views.of_chart(&app.chart.name).next().is_none() {
        return;
    }
    ui.separator();
    if let Some(index) = list(app, ui) {
        go_to(app, index);
        ui.ctx().request_repaint();
    }
    ui.separator();
    let replaced = ui.menu_button((menu_icon(None), tr!("Replace")), |ui| list(app, ui)).inner.flatten();
    if let Some(index) = replaced {
        let place = place_shown(app);
        app.views.replace(index, place, app.layers);
        app.status = Some((tr!("{name} is replaced by the present view", name = app.views.saved[index].name), false));
    }
    let deleted = ui.menu_button((menu_icon(Some(icon!("delete"))), tr!("Delete")), |ui| list(app, ui)).inner.flatten();
    if let Some(index) = deleted {
        app.views.saved.remove(index);
    }
}

/// One line for each view, with its key; returns the one that was clicked.
fn list(app: &App, ui: &mut Ui) -> Option<usize> {
    let mut clicked = None;
    for (index, view) in app.views.of_chart(&app.chart.name) {
        let key = view.key.map(|key| key.to_string()).unwrap_or_default();
        if menu_line(ui, None, &view.name, key, true, false).clicked() {
            clicked = Some(index);
        }
    }
    clicked
}

pub fn ask_name(app: &mut App) {
    let chart = &app.chart.name;
    let number = app.views.free_key(chart).map_or(app.views.saved.len() + 1, usize::from);
    app.views.asked_name = Some(AskedName { text: app.views.free_name(chart, number), needs_focus: true });
}

/// Asks the name of the view to save.
pub fn save_dialog(app: &mut App, ctx: &egui::Context) {
    let Some(mut asked) = app.views.asked_name.take() else { return };
    let ((is_saved, is_cancelled), x_clicked) = dialog::modal(ctx, "save_view", 340.0, DialogHeader::new(tr!("Save View")), |ui| {
        let is_known = app.views.position_of_name(&app.chart.name, asked.text.trim()).is_some();
        dialog::body(ui, |ui| {
            dialog::label(ui, tr!("Name"));
            let mut output = egui::TextEdit::singleline(&mut asked.text).id_salt("view_name").char_limit(40).desired_width(f32::INFINITY).show(ui);
            if std::mem::take(&mut asked.needs_focus) {
                output.response.request_focus();
                // typing replaces the proposed name
                let everything = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(asked.text.chars().count()));
                output.state.cursor.set_char_range(Some(everything));
                output.state.store(ui.ctx(), output.response.id);
            }
            let [first, last] = [KEYS[0], KEYS[8]].map(|key| ctx.format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, key)));
            let hint = tr!("The centre, the range, the rotation and the layers are kept. The keys 1 to 9 go to a view, {first} to {last} save one.", first = first, last = last);
            dialog::hint(ui, hint);
        });
        dialog::footer(ui, |ui| {
            let is_cancelled = dialog::button(ui, tr!("Cancel"), ButtonKind::Plain, true).clicked();
            let save = if is_known { tr!("Replace") } else { tr!("Save") };
            (dialog::button(ui, save, ButtonKind::Primary, !asked.text.trim().is_empty()).clicked(), is_cancelled)
        })
    });
    let (enter, escape) = ctx.input(|input| (input.key_pressed(Key::Enter), input.key_pressed(Key::Escape)));
    // first: Enter on Cancel is a cancel
    if is_cancelled || x_clicked || escape {
        return;
    }
    let name = asked.text.trim();
    if (is_saved || enter) && !name.is_empty() {
        let (name, place) = (name.to_string(), place_shown(app));
        app.views.save_under_name(&app.chart.name, name, place, app.layers);
    } else {
        app.views.asked_name = Some(asked);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Place = Place { centre: [0.0, 0.0], metres_per_point: 200.0, up_deg: 350.0 };
    const THERE: Place = Place { centre: [40_000.0, -10_000.0], metres_per_point: 50.0, up_deg: 20.0 };

    #[test]
    fn a_glide_ends_exactly_there_by_the_shorter_way() {
        let mut view = View::default();
        HERE.show_in(&mut view);
        let mut glide = Some(Glide { from: HERE, to: THERE, elapsed_s: 0.0, left_at: HERE });
        let mut former = HERE;
        let mut frames = 0;
        while let Some(moving) = glide.take() {
            glide = moving.step(&mut view, 0.016);
            let now = Place::of(&view);
            assert!(now.metres_per_point < former.metres_per_point && now.centre[0] > former.centre[0]);
            assert!(!(20.1..349.9).contains(&now.up_deg), "through north: {}", now.up_deg);
            (former, frames) = (now, frames + 1);
        }
        assert_eq!((Place::of(&view), frames), (THERE, 13));
    }

    /// What is under one point of the screen all along: seen from above, one flies straight towards it.
    #[test]
    fn a_zoom_keeps_one_point_still() {
        let there = Place { up_deg: HERE.up_deg, ..THERE };
        let mut view = View::default();
        // where both views have the same ground at the same distance from the middle
        let still: Flat = std::array::from_fn(|axis| (there.centre[axis] * HERE.metres_per_point - HERE.centre[axis] * there.metres_per_point) / (HERE.metres_per_point - there.metres_per_point));
        let mut on_screen = |progress| {
            HERE.towards(&there, progress).show_in(&mut view);
            view.to_screen(still)
        };
        let first = on_screen(0.0);
        assert!([0.2, 0.5, 0.9, 1.0].into_iter().all(|progress| on_screen(progress).distance(first) < 0.01));
    }

    #[test]
    fn a_place_of_the_chart_is_found_again() {
        let placement = Placement::default();
        assert_eq!(THERE.on_chart(&placement).on_map(&placement), THERE);
    }

    #[test]
    fn a_drag_takes_the_view_from_the_glide() {
        let mut view = View::default();
        HERE.show_in(&mut view);
        let glide = Glide { from: HERE, to: THERE, elapsed_s: 0.0, left_at: HERE }.step(&mut view, 0.016).unwrap();
        view.pan(egui::vec2(3.0, 0.0));
        let dragged = Place::of(&view);
        assert!(glide.step(&mut view, 0.016).is_none() && Place::of(&view) == dragged);
    }

    #[test]
    fn views_are_kept_with_their_keys_and_layers() {
        let mut state = State::default();
        let bare = Layers { rings: false, vector_length_s: 180, ..Layers::default() };
        const CHART: &str = "Georgia";
        assert_eq!(state.save_under_key(CHART, 3, HERE, Layers::default()), "View 3");
        state.save_under_name(CHART, "Final 09".into(), THERE, bare);
        // the key keeps its name, the name its key
        assert_eq!(state.save_under_key(CHART, 3, THERE, bare), "View 3");
        state.save_under_name(CHART, "Final 09".into(), HERE, bare);
        let summary: Vec<_> = state.saved.iter().map(|view| (view.name.as_str(), view.key, view.place, view.layers)).collect();
        assert_eq!(summary, [("Final 09", Some(1), HERE, bare), ("View 3", Some(3), THERE, bare)]);
        assert_eq!(State::from_setting(&state.to_setting()).saved, state.saved);
        // the tenth has no key, and a damaged file gives no view
        for number in 0..8 {
            state.save_under_name(CHART, format!("Other {number}"), HERE, bare);
        }
        assert!(state.saved.len() == 10 && state.saved[9].key.is_none() && state.free_key(CHART).is_none());
        // where no chart is, the keys are free, and a file of before charts had names is of any
        assert_eq!((state.free_key(""), state.position_of_name("", "View 3")), (Some(1), None));
        assert!(State::from_setting(&state.to_setting().replace("chart:Some(\"Georgia\"),", "")).position_of_name("Syria", "View 3").is_some());
        assert!(State::from_setting("[(name: 3").saved.is_empty());
    }
}
