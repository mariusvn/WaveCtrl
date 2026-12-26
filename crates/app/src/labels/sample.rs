//! The flight whose label is edited: one of the radar when there is one of that kind, else an invented one.

use crate::app::App;
use crate::session::Session;
use picture::flight::{Ask, FlightPlan, Work};
use picture::geometry::MPS_PER_KNOT;
use picture::identity::{Declaration, Identity};
use picture::{Contact, ControlState, HISTORY_LENGTH, HISTORY_STEP_S, Source, Subject, Track};
use scope::Theme;
use scope::label::{FieldKind, LabelKind, LabelProfile};
use scope::symbol::{IdentityColors, SymbolSet};
use std::sync::Arc;

pub struct Sample {
    kind: LabelKind,
    /// A flight of the session, kept as long as it stays of this kind.
    subject: Option<Subject>,
    invented: Contact,
}

impl Default for Sample {
    fn default() -> Sample {
        Sample { kind: LabelKind::Assumed, subject: None, invented: invented(LabelKind::Assumed) }
    }
}

impl Sample {
    /// Call it at each frame, before `contact`.
    pub fn follow(&mut self, kind: LabelKind, symbols: SymbolSet, session: Option<&Session>, selected: Option<&Subject>) {
        if self.kind != kind {
            *self = Sample { kind, subject: None, invented: invented(kind) };
        }
        let contacts: &[Contact] = session.map_or(&[], |session| &session.contacts);
        let is_fit = |contact: &&Contact| LabelKind::of(contact, symbols) == kind && contact.track.coasting_s.is_none();
        let find = |subject: &Subject| contacts.iter().find(|contact| is_about(subject, contact)).filter(is_fit);
        if let Some(selected) = selected.filter(|selected| find(selected).is_some()) {
            if self.subject.as_ref() != Some(selected) {
                self.subject = Some(selected.clone());
            }
        } else if self.subject.as_ref().is_none_or(|subject| find(subject).is_none()) {
            // the one that has the most to say
            self.subject = contacts.iter().filter(is_fit).max_by_key(|contact| values_given(contact)).map(Contact::subject);
        }
    }

    /// The contact, and whether it is on the radar.
    pub fn contact<'a>(&'a self, session: Option<&'a Session>) -> (&'a Contact, bool) {
        let subject = self.subject.as_ref();
        let on_radar = session.zip(subject).and_then(|(session, subject)| session.contacts.iter().find(|contact| is_about(subject, contact)));
        on_radar.map_or((&self.invented, false), |contact| (contact, true))
    }
}

fn is_about(subject: &Subject, contact: &Contact) -> bool {
    scope::label::is_about(subject, contact)
}

fn values_given(contact: &Contact) -> usize {
    let work = &contact.work;
    let is_climbing = contact.track.climb_fpm.is_some_and(|climb_fpm| climb_fpm.abs() >= 300.0);
    [work.cleared_level.is_some(), work.heading.is_some(), work.speed.is_some(), work.exit_level.is_some(), work.ask.is_some(), is_climbing].into_iter().filter(|&is_given| is_given).count()
}

/// HERKY51, as in the mock-ups. It only holds what a flight of this kind may have.
fn invented(kind: LabelKind) -> Contact {
    let state = match kind {
        LabelKind::NotConcerned | LabelKind::Unknown | LabelKind::Departure => ControlState::NotConcerned,
        LabelKind::Neutral | LabelKind::Suspect | LabelKind::Hostile => ControlState::NotConcerned,
        LabelKind::Announced => ControlState::Announced,
        LabelKind::Assumed | LabelKind::Friend => ControlState::Assumed,
        LabelKind::Concerned | LabelKind::Arrival => ControlState::Concerned,
    };
    let declared = match kind {
        LabelKind::Neutral => Some(Identity::Neutral),
        LabelKind::Suspect => Some(Identity::Suspect),
        LabelKind::Hostile => Some(Identity::Hostile),
        _ => None,
    };
    let has_plan = declared.is_none() && kind != LabelKind::Unknown;
    let is_ours = matches!(kind, LabelKind::Assumed | LabelKind::Friend | LabelKind::Concerned);
    let velocity_mps = [234.0 * MPS_PER_KNOT, 135.0 * MPS_PER_KNOT];
    let history = (1..=HISTORY_LENGTH).map(|step| velocity_mps.map(|speed_mps| -speed_mps * HISTORY_STEP_S * step as f64)).collect();
    let track = Track {
        number: 4041,
        velocity_mps,
        has_velocity: true,
        altitude_ft: Some(14_000.0),
        climb_fpm: Some(900.0),
        code: has_plan.then_some(4251),
        is_friend: kind == LabelKind::Friend,
        source: if has_plan { Source::Both } else { Source::Echo },
        seen_by: vec![0, 1],
        history,
        ..Track::default()
    };
    let plan = FlightPlan {
        callsign: "HERKY51".into(),
        spoken: "Herky 5-1".into(),
        short_type: "C130".into(),
        aircraft_type: "C-130".into(),
        aircraft_count: 1,
        wake: "M".into(),
        code: Some(4251),
        next_sector: "SU".into(),
        exit_point: "RIKSO".into(),
        entry_level: Some(160),
        exit_level: Some(180),
        ..FlightPlan::default()
    };
    let work = Work {
        state,
        cleared_level: is_ours.then_some(160),
        // never late in reaching it
        cleared_level_since_s: f64::INFINITY,
        heading: is_ours.then_some(300),
        speed: is_ours.then_some(250),
        declaration: declared.map(|identity| Declaration { identity, author: "SA".into(), time_s: 0.0 }),
        declared_count: declared.map(|_| 2),
        declared_type: declared.map(|_| "SU27".into()),
        ask: (kind == LabelKind::Assumed).then(|| Ask { sector: "SU".into(), level: 180, since_s: 0.0 }),
        ..Work::default()
    };
    Contact { track, plan: has_plan.then(|| Arc::new(plan)), work }
}

/// Written dimly in the editor for a field that has nothing to say now.
pub fn example(kind: FieldKind) -> &'static str {
    match kind {
        FieldKind::Callsign => "HERKY51",
        FieldKind::NextSector => "SU",
        FieldKind::Level => "140",
        // drawn, not written
        FieldKind::ClimbArrow => " ",
        FieldKind::ClearedLevel => "160",
        FieldKind::ExitLevel => "180",
        FieldKind::ExitPoint => "RIKSO",
        FieldKind::GroundSpeed => "27",
        FieldKind::AssignedHeading => "300",
        FieldKind::AssignedSpeed => "250",
        FieldKind::Type => "C130",
        FieldKind::Squawk => "4251",
        FieldKind::Wake => "M",
        FieldKind::FlightSize => "x2",
        FieldKind::ClimbRate => "+09",
        FieldKind::MagneticHeading => "054",
        FieldKind::Bullseye => "104/33",
        FieldKind::FuelState => "BINGO",
        FieldKind::FreeText => "NOTE",
        FieldKind::TimeToPoint => "6min",
        FieldKind::RadarSource => "PS/2",
        FieldKind::Alert => "EMG",
        FieldKind::Mode4 => "M4",
        FieldKind::IdentityBasis => "SA 09:41",
        FieldKind::DeclaredCount => "x2",
        FieldKind::DeclaredType => "SU27",
        FieldKind::OfPlugin(_) => "PLUGIN",
    }
}

pub fn color(theme: &Theme, profile: &LabelProfile, kind: LabelKind) -> egui::Color32 {
    let colors = IdentityColors::of(theme, profile.is_hostile_red);
    match kind {
        LabelKind::Unknown if profile.symbols == SymbolSet::Identity => colors.unknown,
        LabelKind::Friend => colors.friend,
        LabelKind::Neutral => colors.neutral,
        LabelKind::Suspect => colors.hostile,
        LabelKind::Hostile if profile.symbols == SymbolSet::Identity => colors.hostile,
        LabelKind::NotConcerned | LabelKind::Unknown => theme.not_concerned,
        LabelKind::Announced => theme.announced,
        LabelKind::Assumed => theme.assumed,
        LabelKind::Concerned | LabelKind::Arrival => theme.concerned,
        LabelKind::Hostile => theme.hostile,
        LabelKind::Departure => theme.speaking,
    }
}

/// Of the flight whose label is edited: its own, for one kind of air defence may have two.
pub fn color_now(app: &App) -> egui::Color32 {
    let (profile, kind) = (&app.profile, app.labels.kind);
    if profile.symbols == SymbolSet::Identity && LabelKind::IDENTITIES.contains(&kind) {
        return profile.color_of(&app.theme, app.labels.sample.contact(app.session.as_ref()).0);
    }
    color(&app.theme, profile, kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invented_flights_are_of_their_kind() {
        for symbols in [SymbolSet::Control, SymbolSet::Identity] {
            for &kind in LabelKind::in_the_air(symbols) {
                assert_eq!(LabelKind::of(&invented(kind), symbols), kind);
            }
        }
    }
}
