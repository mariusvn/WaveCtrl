//! Friend or foe: what a machine may say, what a controller says, and what to show when they disagree (docs/MILITARY.md, 4 and 6.1).
//!
//! It is not who controls the flight (`ControlState`). A machine only ever recognises friends: no answer to mode 4 proves nothing, and
//! suspect or hostile is always somebody's word.

use crate::{Contact, ControlState};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub enum Identity {
    /// Nobody looked yet.
    #[default]
    Pending,
    /// Somebody looked, and nothing says who it is.
    Unknown,
    AssumedFriend,
    Friend,
    Neutral,
    Suspect,
    /// An identity, not an order to fire.
    Hostile,
}

impl Identity {
    pub const ALL: [Identity; 7] =
        [Identity::Pending, Identity::Unknown, Identity::AssumedFriend, Identity::Friend, Identity::Neutral, Identity::Suspect, Identity::Hostile];

    pub fn is_friendly(self) -> bool {
        matches!(self, Identity::Friend | Identity::AssumedFriend)
    }

    /// Told in a picture: friends and neutrals are left out of it.
    pub fn is_of_the_picture(self) -> bool {
        !self.is_friendly() && self != Identity::Neutral
    }

    /// What can be said of two aircraft together: no more than what holds for both.
    pub fn of_both(self, other: Identity) -> Identity {
        let is_foe = |identity| matches!(identity, Identity::Suspect | Identity::Hostile);
        if self == other {
            self
        } else if self.is_friendly() && other.is_friendly() {
            Identity::AssumedFriend
        } else if is_foe(self) && is_foe(other) {
            Identity::Suspect
        } else {
            Identity::Unknown
        }
    }
}

/// A controller's word, kept with its author for the others and for Debrief.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Declaration {
    pub identity: Identity,
    pub author: String,
    /// Seconds since the start of the recording.
    pub time_s: f64,
}

/// Where an identity comes from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Basis {
    #[default]
    Nothing,
    /// A valid answer to an encrypted question.
    Mode4,
    /// A plan of our side, found by the code of the transponder.
    PlanByCode,
    /// A plan of our side, given to the echo by a controller.
    PlanByHand,
    Declared,
}

/// What is known without any declaration.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Evidence {
    pub is_mode_4_valid: bool,
    /// `PlanByCode`, `PlanByHand` or `Nothing`: the plan of a friend that this track is said to fly.
    pub friendly_plan: Basis,
}

impl Evidence {
    pub fn of(contact: &Contact) -> Evidence {
        let has_friendly_plan = contact.plan.as_ref().is_some_and(|plan| plan.is_friend);
        let friendly_plan = match (has_friendly_plan, contact.is_matched_by_hand()) {
            (false, _) => Basis::Nothing,
            (true, false) => Basis::PlanByCode,
            (true, true) => Basis::PlanByHand,
        };
        Evidence { is_mode_4_valid: contact.track.is_friend, friendly_plan }
    }

    fn says(self) -> (Identity, Basis) {
        if self.is_mode_4_valid {
            (Identity::Friend, Basis::Mode4)
        } else if self.friendly_plan != Basis::Nothing {
            (Identity::AssumedFriend, self.friendly_plan)
        } else {
            (Identity::Pending, Basis::Nothing)
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Known {
    pub identity: Identity,
    pub basis: Basis,
    /// This says a friend while the controller says something else: to be written beside the symbol, which follows the controller.
    pub contradicted_by: Option<Basis>,
}

/// `declared`: the controller's word; `Pending` takes it back.
pub fn resolve(evidence: Evidence, declared: Option<Identity>) -> Known {
    let (identity, basis) = evidence.says();
    let Some(declared) = declared.filter(|&declared| declared != Identity::Pending) else {
        return Known { identity, basis, contradicted_by: None };
    };
    // both say a friend, and one is sure of it
    if identity == Identity::Friend && declared.is_friendly() {
        return Known { identity, basis, contradicted_by: None };
    }
    let is_contradicted = identity.is_friendly() && !declared.is_friendly();
    Known { identity: declared, basis: Basis::Declared, contradicted_by: is_contradicted.then_some(basis) }
}

/// What the controller said of it.
fn declared_identity(contact: &Contact) -> Option<Identity> {
    let work = &contact.work;
    if work.state == ControlState::Hostile {
        Some(Identity::Hostile)
    } else if work.is_declared_neutral {
        Some(Identity::Neutral)
    } else {
        work.is_declared_friend.then_some(Identity::Friend)
    }
}

pub fn known(contact: &Contact) -> Known {
    resolve(Evidence::of(contact), declared_identity(contact))
}

pub fn of(contact: &Contact) -> Identity {
    known(contact).identity
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FlightPlan, Track, Work};
    use std::sync::Arc;

    const NOTHING: Evidence = Evidence { is_mode_4_valid: false, friendly_plan: Basis::Nothing };
    const MODE_4: Evidence = Evidence { is_mode_4_valid: true, friendly_plan: Basis::Nothing };
    const PLAN: Evidence = Evidence { is_mode_4_valid: false, friendly_plan: Basis::PlanByCode };

    /// Rule 1: whatever the machines give, none of them makes a foe, a neutral, or an unknown somebody looked at.
    #[test]
    fn a_machine_only_recognises_friends() {
        let says = |evidence| (resolve(evidence, None).identity, resolve(evidence, None).basis);
        assert_eq!(says(NOTHING), (Identity::Pending, Basis::Nothing));
        assert_eq!(says(MODE_4), (Identity::Friend, Basis::Mode4));
        assert_eq!(says(PLAN), (Identity::AssumedFriend, Basis::PlanByCode));
    }

    #[test]
    fn the_symbol_follows_the_controller_and_the_contradiction_is_kept() {
        for identity in Identity::ALL.into_iter().filter(|&identity| identity != Identity::Pending) {
            // no answer contradicts nobody
            assert_eq!(resolve(NOTHING, Some(identity)), Known { identity, basis: Basis::Declared, contradicted_by: None });
            assert_eq!(resolve(MODE_4, Some(identity)).contradicted_by, (!identity.is_friendly()).then_some(Basis::Mode4));
        }
        assert_eq!(resolve(MODE_4, Some(Identity::Hostile)).identity, Identity::Hostile);
        assert_eq!(resolve(PLAN, Some(Identity::Unknown)), Known { identity: Identity::Unknown, basis: Basis::Declared, contradicted_by: Some(Basis::PlanByCode) });
        // the surest of two that agree, and a word taken back
        assert_eq!(resolve(MODE_4, Some(Identity::AssumedFriend)), resolve(MODE_4, None));
        assert_eq!(resolve(PLAN, Some(Identity::Friend)).identity, Identity::Friend);
        assert_eq!(resolve(PLAN, Some(Identity::Pending)), resolve(PLAN, None));
    }

    #[test]
    fn a_plan_that_is_not_of_our_side_says_nothing_of_the_side() {
        let contact = |is_friend, plan_by_hand: Option<&str>| Contact {
            track: Track::default(),
            plan: Some(Arc::new(FlightPlan { callsign: "ENFLD11".into(), is_friend, ..FlightPlan::default() })),
            work: Work { plan_by_hand: plan_by_hand.map(String::from), ..Work::default() },
        };
        assert_eq!(known(&contact(false, None)), Known::default());
        assert_eq!(known(&contact(true, None)).basis, Basis::PlanByCode);
        assert_eq!(known(&contact(true, Some("ENFLD11"))).basis, Basis::PlanByHand);
    }

    #[test]
    fn a_group_is_no_more_hostile_than_its_least_certain_member() {
        use Identity::*;
        assert_eq!([Hostile.of_both(Hostile), Hostile.of_both(Suspect), Hostile.of_both(Pending), Friend.of_both(AssumedFriend)], [Hostile, Suspect, Unknown, AssumedFriend]);
        assert_eq!(Hostile.of_both(Friend), Unknown);
    }
}
