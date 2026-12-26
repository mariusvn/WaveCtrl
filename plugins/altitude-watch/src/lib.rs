//! Warns when a flight leaves the level it was cleared to, after it held it. Its label says by how much, and one click clears it to the level
//! where it is now. `BUST 400` in the command line changes how far is too far.

use std::collections::HashMap;
use wavectrl_plugin::prelude::*;

const PANEL: &str = "watch";
const FIELD: &str = "deviation";
/// Closer than that, a flight holds its level.
const HOLDS_WITHIN_FT: f64 = 200.0;
const USUAL_TOLERANCE_FT: f64 = 300.0;

struct AltitudeWatch {
    tolerance_ft: f64,
    /// The flights on the frequency that were given a level.
    watched: HashMap<Subject, Watch>,
}

impl Default for AltitudeWatch {
    fn default() -> AltitudeWatch {
        AltitudeWatch { tolerance_ft: USUAL_TOLERANCE_FT, watched: HashMap::new() }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Watch {
    /// Hundreds of feet.
    level: u16,
    /// It reached it: from then on it must stay there.
    has_held: bool,
    /// None: it stays there, or did not reach it yet.
    deviation_ft: Option<f64>,
}

impl Watch {
    /// After a new altitude, or a new level.
    fn then(self, level: u16, altitude_ft: f64, tolerance_ft: f64) -> Watch {
        let away_ft = altitude_ft - f64::from(level) * 100.0;
        let has_held = away_ft.abs() <= HOLDS_WITHIN_FT || self.has_held && self.level == level;
        Watch { level, has_held, deviation_ft: (has_held && away_ft.abs() > tolerance_ft).then_some(away_ft) }
    }
}

/// "+4": hundreds of feet, as levels are.
fn deviation_text(feet: f64) -> String {
    format!("{:+.0}", feet / 100.0)
}

fn key(subject: &Subject) -> String {
    match subject {
        Subject::Callsign(callsign) => callsign.clone(),
        Subject::Track(number) => number.to_string(),
    }
}

impl AltitudeWatch {
    fn look(&mut self) {
        let is_french = language::current() == "fr";
        let say = |english: &'static str, french: &'static str| if is_french { french } else { english };
        let mut watched = HashMap::new();
        let mut rows = Vec::new();
        for contact in picture::contacts() {
            let level = picture::clearance(&contact.subject).and_then(|clearance| clearance.level);
            let (ControlState::Assumed, Some(level)) = (contact.state, level) else { continue };
            let former = self.watched.get(&contact.subject).copied().unwrap_or_default();
            // without a plot nobody knows where it is: as it was
            let watch = match contact.altitude_ft.filter(|_| contact.coasting_s.is_none()) {
                Some(altitude_ft) => former.then(level, altitude_ft, self.tolerance_ft),
                None => former,
            };
            let id = key(&contact.subject);
            match watch.deviation_ft {
                Some(feet) => {
                    let text = deviation_text(feet);
                    labels::set(FIELD, &contact.subject, &text, Tone::Alert);
                    if former.deviation_ft.is_none() {
                        let words = format!("{} {level:03}, {text}", say("Cleared to", "Autorisé au"));
                        let _ = alerts::raise(&id, say("Level bust", "Niveau quitté"), &words, &[contact.subject.clone()]);
                    }
                    rows.push((contact.subject.clone(), contact.name.clone(), level, text));
                }
                None => {
                    labels::set(FIELD, &contact.subject, "", Tone::Normal);
                    alerts::clear(&id);
                }
            }
            watched.insert(contact.subject, watch);
        }
        for gone in self.watched.keys().filter(|subject| !watched.contains_key(*subject)) {
            labels::set(FIELD, gone, "", Tone::Normal);
            alerts::clear(&key(gone));
        }
        self.watched = watched;

        let mut panel = Panel::new(PANEL, say("Altitude watch", "Garde d'altitude"));
        panel.slider("tolerance", say("Tolerance (ft)", "Tolérance (ft)"), self.tolerance_ft, HOLDS_WITHIN_FT..=1000.0);
        if rows.is_empty() {
            panel.text(&format!("{} {}", self.watched.len(), say("watched, all at their level or on the way to it", "surveillés, tous à leur niveau ou en route")), Tone::Weak);
        } else {
            for (subject, name, ..) in &rows {
                panel.button(&key(subject), &format!("{name}: {}", say("clear it to where it is", "l'autoriser où il est")));
            }
            panel.table(&[say("Flight", "Vol"), say("Cleared", "Autorisé"), say("Away", "Écart")], rows.into_iter().map(|(subject, name, level, text)| Row::new([name, format!("{level:03}"), text]).about(subject)));
        }
        panel.show();
    }

    fn accept(&self, id: &str) {
        let Some(contact) = picture::contacts().into_iter().find(|contact| key(&contact.subject) == id) else { return };
        let Some(altitude_ft) = contact.altitude_ft else { return };
        if let Err(refusal) = Gesture::new(contact.subject).level((altitude_ft / 100.0).round() as u16).give() {
            log::write(&refusal);
        }
    }

    fn tolerate(&mut self, feet: f64) {
        self.tolerance_ft = feet.clamp(HOLDS_WITHIN_FT, 1000.0);
        let _ = store::set("tolerance", &self.tolerance_ft.to_string());
        self.look();
    }
}

impl Plugin for AltitudeWatch {
    const ABOUT: About = About::new("altitude-watch", "Altitude watch")
        .version(env!("CARGO_PKG_VERSION"))
        .author("WaveCtrl")
        .summary("Warns when a flight leaves the level it was cleared to.")
        .permissions(&["alerts", "orders"]);

    fn start(&mut self) {
        let is_french = language::current() == "fr";
        labels::add_field(FIELD, if is_french { "Écart au niveau" } else { "Level deviation" });
        let _ = commands::add("BUST", if is_french { "BUST 400 : prévient à 400 pieds du niveau autorisé" } else { "BUST 400: warns 400 feet away from the cleared level" });
        if let Some(kept) = store::get("tolerance").and_then(|kept| kept.parse().ok()) {
            self.tolerance_ft = kept;
        }
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::PictureChanged | Event::OrderGiven { .. } => self.look(),
            Event::Jumped | Event::SessionClosed => {
                self.watched.keys().for_each(|subject| {
                    labels::set(FIELD, subject, "", Tone::Normal);
                    alerts::clear(&key(subject));
                });
                self.watched.clear();
                if event == Event::SessionClosed { Panel::hide(PANEL) } else { self.look() }
            }
            Event::Clicked { id } => self.accept(&id),
            Event::Changed { value, .. } => self.tolerate(value.number()),
            Event::Command { rest, .. } => match rest.parse() {
                Ok(feet) => self.tolerate(feet),
                Err(_) => log::write("BUST 400"),
            },
            _ => {}
        }
    }
}

wavectrl_plugin::export!(AltitudeWatch);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flight_that_climbs_to_its_level_is_not_away_from_it() {
        let climbing = Watch::default().then(160, 9_000.0, 300.0);
        assert_eq!(climbing, Watch { level: 160, has_held: false, deviation_ft: None });
        let held = climbing.then(160, 15_900.0, 300.0);
        assert_eq!((held.has_held, held.deviation_ft), (true, None));
        // hundreds of feet jump: not every one is a bust
        assert_eq!(held.then(160, 16_300.0, 300.0).deviation_ft, None);
        assert_eq!(held.then(160, 16_400.0, 300.0).deviation_ft, Some(400.0));
        // it goes on until it comes back, and another level begins anew
        assert_eq!(held.then(160, 17_500.0, 300.0).then(160, 17_600.0, 300.0).deviation_ft, Some(1600.0));
        assert_eq!(held.then(200, 17_500.0, 300.0), Watch { level: 200, has_held: false, deviation_ft: None });
    }

    #[test]
    fn deviations_are_written_as_levels() {
        assert_eq!([deviation_text(400.0), deviation_text(-1230.0)], ["+4", "-12"]);
    }
}
