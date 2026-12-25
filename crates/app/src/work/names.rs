//! What is attached to an aircraft stays on it when its name changes: an echo is identified, a flight loses its code, two tracks are found
//! to be one. The track says that it is the same aircraft; once it is lost, nothing does.

use crate::control::find_contact;
use picture::{Contact, Subject};
use std::collections::HashMap;

#[derive(Default)]
pub struct Names {
    /// Number of the track of each subject that something holds, when it was last seen.
    track_of: HashMap<Subject, u32>,
    /// `Moment::number` and `Session::change_number` of the contacts that were last read.
    key: (u64, u64),
}

impl Names {
    /// Gives each of `held` the name that its aircraft has now. Call it at each frame: what was taken since the last picture is learnt.
    pub fn follow<'a>(&mut self, key: (u64, u64), contacts: &[Contact], held: impl Iterator<Item = &'a mut Subject>) {
        let former = if self.key == key { HashMap::new() } else { std::mem::take(&mut self.track_of) };
        self.key = key;
        for subject in held {
            if self.track_of.contains_key(&*subject) {
                continue;
            }
            let number = match find_contact(contacts, &*subject) {
                Some(contact) => Some(contact.track.number),
                None => {
                    let number = if let Subject::Track(number) = subject { Some(*number) } else { former.get(&*subject).copied() };
                    let heir = number.and_then(|number| contacts.iter().find(|contact| contact.track.number == number || contact.track.former_numbers.contains(&number)));
                    if let Some(heir) = heir {
                        *subject = heir.subject();
                    }
                    heir.map(|heir| heir.track.number).or(number)
                }
            };
            if let Some(number) = number {
                self.track_of.insert(subject.clone(), number);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use picture::{FlightPlan, Track};
    use std::sync::Arc;

    fn contact(number: u32, former_numbers: &[u32], callsign: Option<&str>) -> Contact {
        let plan = callsign.map(|callsign| Arc::new(FlightPlan { callsign: callsign.into(), ..FlightPlan::default() }));
        Contact { track: Track { number, former_numbers: former_numbers.to_vec(), ..Track::default() }, plan, ..Contact::default() }
    }

    #[test]
    fn what_is_held_follows_the_aircraft() {
        let mut names = Names::default();
        // two hold the same echo, one a flight
        let mut held = [Subject::Track(1), Subject::Track(1), Subject::Callsign("HAWG41".into())];
        let mut look = |key: u64, contacts: &[Contact]| {
            names.follow((key, 0), contacts, held.iter_mut());
            held.clone()
        };
        let enfield = Subject::Callsign("ENFLD11".into());
        look(1, &[contact(1, &[], None), contact(2, &[], Some("HAWG41"))]);
        // the echo is identified while the flight loses its code
        assert_eq!(look(2, &[contact(1, &[], Some("ENFLD11")), contact(2, &[], None)]), [enfield.clone(), enfield, Subject::Track(2)]);
        // both tracks are the same aircraft
        assert_eq!(look(3, &[contact(1, &[2], None)]), [Subject::Track(1), Subject::Track(1), Subject::Track(1)]);
        // lost: another track with that name is another aircraft
        assert_eq!(look(4, &[contact(9, &[], None)]), [Subject::Track(1), Subject::Track(1), Subject::Track(1)]);
    }
}
