//! For the tests: it did not say what it does. It also hears what the unruly one says.

use wavectrl_plugin::prelude::*;

#[derive(Default)]
struct Intruder;

impl Plugin for Intruder {
    const ABOUT: About = About::new("intruder", "Intruder");

    fn start(&mut self) {
        let flight = || Subject::Track(4001);
        for result in [Gesture::new(flight()).assume().give(), alerts::raise("one", "Title", "Text", &[flight()]), alerts::conflict_minima(9.0, 2000.0)] {
            log::write(&result.unwrap_err());
        }
        messages::listen("*/news");
    }

    fn handle(&mut self, event: Event) {
        if let Event::Message { from, topic, text } = event {
            log::write(&format!("{from} says {text} of {topic}"));
        }
    }
}

wavectrl_plugin::export!(Intruder);
