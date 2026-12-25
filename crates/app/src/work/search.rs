//! One field that finds everything: flights, points, airfields, sectors, radars, commands.

use crate::action::Action;
use crate::app::App;
use crate::control::draw::own_icon;
use crate::mode::Mode;
use egui::{ImageSource, Key, Modifiers};
use i18n::tr;
use picture::{Chart, Flat, Subject};
use std::collections::HashSet;
use ui::icons::icon;
use ui::keymap::Action as _;

/// Nobody reads farther: they type another letter.
const MOST_SHOWN: usize = 50;

/// How well a name answers, the best first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Rank {
    Exact,
    Start,
    Inside,
}

/// In the order they are listed when they answer as well.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Kind {
    Flight,
    Echo,
    /// Of a flight that no radar sees.
    Plan,
    Point,
    Airfield,
    Sector,
    Radar,
    Command,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Flight => tr!("Flight"),
            Kind::Echo => tr!("Echo"),
            Kind::Plan => tr!("Flight plan"),
            Kind::Point => tr!("Point"),
            Kind::Airfield => tr!("Airfield"),
            Kind::Sector => tr!("Sector"),
            Kind::Radar => tr!("Radar"),
            Kind::Command => tr!("Command"),
        }
    }

    fn icon(self) -> ImageSource<'static> {
        match self {
            Kind::Flight => icon!("node"),
            // as it is drawn: a cross
            Kind::Echo => icon!("add"),
            Kind::Plan => icon!("list"),
            Kind::Point => icon!("pin"),
            Kind::Airfield => icon!("road"),
            Kind::Sector => icon!("area"),
            Kind::Radar => own_icon!("radar"),
            Kind::Command => icon!("chevron-right"),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
enum Target {
    Flight(Subject, Option<Flat>),
    Place(Flat),
    Run(Action),
}

impl Target {
    /// Flights move from one picture to the next.
    fn is_same_as(&self, other: &Target) -> bool {
        match (self, other) {
            (Target::Flight(one, _), Target::Flight(other, _)) => one == other,
            _ => self == other,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
struct Found {
    rank: Rank,
    kind: Kind,
    label: String,
    /// Shown on the right; empty: its kind.
    note: String,
    target: Target,
}

#[derive(Default)]
pub struct Search {
    pub is_open: bool,
    query: String,
    selected: usize,
    /// What was looked for, and in which picture.
    key: Option<(String, Option<u64>)>,
    found: Vec<Found>,
}

impl Search {
    pub fn open(&mut self) {
        *self = Search { is_open: true, ..Search::default() };
    }
}

/// `query` in small letters.
fn rank(query: &str, name: &str) -> Option<Rank> {
    let name = name.to_lowercase();
    match name.find(query)? {
        0 if name.len() == query.len() => Some(Rank::Exact),
        0 => Some(Rank::Start),
        _ => Some(Rank::Inside),
    }
}

/// Gathers what answers, by any of its names.
struct Finder<'a> {
    query: &'a str,
    found: Vec<Found>,
}

impl Finder<'_> {
    fn add(&mut self, kind: Kind, names: &[&str], label: impl FnOnce() -> String, target: impl FnOnce() -> Target) {
        if let Some(rank) = names.iter().filter_map(|name| rank(self.query, name)).min() {
            self.found.push(Found { rank, kind, label: label(), note: String::new(), target: target() });
        }
    }

    fn into_sorted(mut self) -> Vec<Found> {
        self.found.sort_by(|a, b| (a.rank, a.kind).cmp(&(b.rank, b.kind)).then_with(|| a.label.cmp(&b.label)));
        self.found.truncate(MOST_SHOWN);
        self.found
    }
}

fn find(app: &App, query: &str) -> Vec<Found> {
    let mut finder = Finder { query, found: Vec::new() };
    // traffic is on the scope already: without a word, the list is that of the commands
    if !query.is_empty() {
        traffic(app, &mut finder);
        places(&app.chart, &mut finder);
    }
    for action in Action::ALL.iter().copied().filter(|&action| action != Action::CommandPalette && app.is_available(action)) {
        finder.add(Kind::Command, &[action.label()], || action.label().to_string(), || Target::Run(action));
    }
    finder.into_sorted()
}

fn traffic(app: &App, finder: &mut Finder) {
    let Some(session) = &app.session else { return };
    let mut on_radar: HashSet<&str> = HashSet::new();
    for contact in &session.contacts {
        let name = contact.name();
        let code = contact.track.code.map(|code| format!("{code:04}")).unwrap_or_default();
        let target = || Target::Flight(contact.subject(), Some(contact.track.position));
        match &contact.plan {
            Some(plan) => {
                on_radar.insert(&plan.callsign);
                finder.add(Kind::Flight, &[&name, &plan.spoken, &code], || format!("{name}, {}", plan.spoken), target);
            }
            None => {
                // declared hostile meanwhile, it is still found by the name one read
                let [pending, hostile] = ['P', 'H'].map(|letter| format!("{letter}{}", contact.track.number));
                finder.add(Kind::Echo, &[&name, &code, &pending, &hostile], || name.clone(), target);
            }
        }
    }
    for plan in session.plans.iter().filter(|plan| !on_radar.contains(plan.callsign.as_str())) {
        let target = || Target::Flight(Subject::Callsign(plan.callsign.clone()), None);
        finder.add(Kind::Plan, &[&plan.callsign, &plan.spoken], || format!("{}, {}", plan.callsign, plan.spoken), target);
    }
    for radar in &session.picture().radars {
        let kind = crate::control::radars::kind_text(radar);
        finder.add(Kind::Radar, &[&radar.name, kind], || format!("{}, {kind}", radar.name), || Target::Place(radar.position));
    }
}

fn places(chart: &Chart, finder: &mut Finder) {
    for point in &chart.points {
        finder.add(Kind::Point, &[&point.name], || point.name.clone(), || Target::Place(point.position));
    }
    for airfield in &chart.airfields {
        finder.add(Kind::Airfield, &[&airfield.name, &airfield.code], || format!("{}, {}", airfield.name, airfield.code), || Target::Place(airfield.position));
    }
    for sector in &chart.sectors {
        // a neighbour that is not drawn has no place of its own: that of the airfield it is named after
        let is_drawn = !sector.limits.is_empty() || sector.name_position != [0.0, 0.0];
        let airfield = chart.airfields.iter().find(|airfield| sector.name.starts_with(&airfield.name)).map(|airfield| airfield.position);
        if let Some(position) = if is_drawn { Some(sector.name_position) } else { airfield } {
            finder.add(Kind::Sector, &[&sector.name, &sector.code, &sector.frequency], || format!("{}, {}", sector.name, sector.frequency), || Target::Place(position));
        }
    }
}

/// The window, while it is open.
pub fn show(app: &mut App, ctx: &egui::Context) {
    if !app.work.search.is_open {
        return;
    }
    // taken out while the rest of the app is read
    let mut search = std::mem::take(&mut app.work.search);
    let picture_number = app.session.as_ref().map(|session| session.moment.number);
    if search.key.as_ref().is_none_or(|key| key.0 != search.query || key.1 != picture_number) {
        let has_new_words = search.key.as_ref().is_some_and(|key| key.0 != search.query);
        let former = search.found.get(search.selected).map(|found| (found.kind, found.target.clone()));
        search.found = find(app, &search.query.trim().to_lowercase());
        for found in &mut search.found {
            if let Target::Run(action) = found.target {
                found.note = app.keymap.text(ctx, action);
            }
        }
        search.key = Some((search.query.clone(), picture_number));
        // another picture may add lines above: Enter must go where one was about to
        let is_former = |found: &Found| former.as_ref().is_some_and(|(kind, target)| *kind == found.kind && target.is_same_as(&found.target));
        search.selected = if has_new_words { 0 } else { search.found.iter().position(is_former).unwrap_or(0) };
    }
    let [down, up, enter, escape] = [Key::ArrowDown, Key::ArrowUp, Key::Enter, Key::Escape].map(|key| ctx.input_mut(|input| input.consume_key(Modifiers::NONE, key)));
    search.selected = (search.selected + usize::from(down)).saturating_sub(usize::from(up)).min(search.found.len().saturating_sub(1));
    let mut chosen = Some(search.selected).filter(|_| enter);
    let Search { query, selected, found, .. } = &mut search;
    ui::palette::search_window(ctx, "global-search", query, tr!("Flight, point, radar, command…"), |ui| {
        for (i, line) in found.iter().enumerate() {
            let icon = match line.target {
                Target::Run(action) => action.icon(),
                _ => None,
            };
            let note = if line.note.is_empty() { line.kind.name() } else { line.note.as_str() };
            let row = ui::panels::list_row(ui, i == *selected, Some(icon.unwrap_or_else(|| line.kind.icon())), &line.label, note);
            if i == *selected && (down || up) {
                row.scroll_to_me(None);
            }
            if row.clicked() {
                chosen = Some(i);
            }
        }
        if found.is_empty() {
            ui::panels::message(ui, tr!("Nothing by that name"));
        }
    });
    // typed since the list was made: it is made again
    if search.key.as_ref().is_none_or(|key| key.0 != search.query) {
        ctx.request_repaint();
    }
    let target = chosen.filter(|&chosen| chosen < search.found.len()).map(|chosen| search.found.swap_remove(chosen).target);
    if let Some(target) = target {
        go_to(app, target);
        ctx.request_repaint();
    } else if !escape {
        app.work.search = search;
    }
}

fn go_to(app: &mut App, target: Target) {
    // the views without a scope have nowhere to show it
    let has_scope = matches!(app.mode, Mode::Control | Mode::Debrief) || app.mode == Mode::Coverage && matches!(target, Target::Place(_));
    if !matches!(target, Target::Run(_)) && !has_scope {
        app.mode = Mode::Control;
    }
    match target {
        Target::Flight(subject, position) => {
            app.selected = Some(subject);
            if let Some(position) = position {
                super::centre_on(app, position);
            }
        }
        Target::Place(position) => super::centre_on(app, position),
        Target::Run(action) => app.pending.push(action),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(query: &str) -> Vec<String> {
        let chart = ron::from_str::<Chart>(include_str!("../../data/georgia.ron")).unwrap().from_nautical();
        let mut finder = Finder { query, found: Vec::new() };
        finder.add(Kind::Flight, &["KOB11"], || "KOB11".into(), || Target::Flight(Subject::Track(1), None));
        finder.add(Kind::Echo, &["P4001"], || "P4001".into(), || Target::Flight(Subject::Track(4001), None));
        places(&chart, &mut finder);
        finder.into_sorted().into_iter().map(|found| found.label).collect()
    }

    #[test]
    fn the_whole_name_comes_first_then_its_beginning_then_the_inside() {
        assert_eq!([rank("kbl", "KBL"), rank("kob", "Kobuleti"), rank("tower", "Kobuleti Tower"), rank("x", "KBL")], [Some(Rank::Exact), Some(Rank::Start), Some(Rank::Inside), None]);
        assert_eq!(labels("kobuleti").first().map(String::as_str), Some("Kobuleti, KBL"));
        let found = labels("kob");
        assert_eq!(found[..2], ["KOB11", "Kobuleti, KBL"]);
        assert!(found.iter().any(|label| label == "Kobuleti Tower, 124.000"));
        assert_eq!(labels("4001"), ["P4001"]);
        assert!(labels("nowhere").is_empty());
    }
}
