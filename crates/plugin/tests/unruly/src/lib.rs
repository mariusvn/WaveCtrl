//! For the tests: it does whatever wrong thing it is asked by a click.

use wavectrl_plugin::prelude::*;

#[derive(Default)]
struct Unruly {
    event_count: u32,
}

impl Unruly {
    fn say(&self, text: &str) {
        let mut panel = Panel::new("said", "Unruly");
        panel.text(text, Tone::Normal);
        panel.pair("Events", &self.event_count.to_string(), Tone::Weak);
        panel.show();
    }
}

impl Plugin for Unruly {
    const ABOUT: About = About::new("unruly", "Unruly").permissions(&["network:localhost", "alerts", "orders"]);

    fn start(&mut self) {
        self.say(&format!("started, {} kept", store::get("kept").unwrap_or("nothing".into())));
    }

    fn handle(&mut self, event: Event) {
        self.event_count += 1;
        match event {
            Event::PictureChanged => {
                let names: Vec<String> = picture::contacts().into_iter().map(|contact| contact.name).collect();
                self.say(&names.join(" "));
            }
            Event::Clicked { id } => match id.as_str() {
                "panic" => panic!("asked to"),
                "loop" => loop {
                    std::hint::black_box(0);
                },
                "memory" => {
                    let mut all: Vec<Vec<u8>> = Vec::new();
                    loop {
                        all.push(vec![1; 1 << 20]);
                        std::hint::black_box(&all);
                    }
                }
                "keep" => {
                    store::set("kept", "a word").unwrap();
                    self.say(&store::set("large", &"x".repeat(2 << 20)).unwrap_err());
                }
                "panels" => (0..50).for_each(|index| Panel::new(&format!("{index}"), &"x".repeat(5000)).show()),
                "drafts" => {
                    let kept: Vec<Panel> = (0..5000).map(|_| Panel::new("draft", "Draft")).collect();
                    std::hint::black_box(kept);
                }
                "screen" => {
                    let mut screen = Screen::new("screen", "Screen", 640.0, 480.0);
                    screen.rectangle([0.0, 0.0, 640.0, 20.0], 0xff0010);
                    // nowhere: left out
                    screen.rectangle([f32::NAN, 0.0, 1.0, 1.0], 0);
                    screen.font("Tahoma", true);
                    screen.text([320.0, 10.0], "21L", 12.0, Side::Middle, 0xffffff);
                    screen.button("close", [600.0, 0.0, 40.0, 20.0]);
                    screen.field("wind", [0.0, 40.0, 90.0, 20.0], "174/06", 12.0, Side::Right);
                    screen.show();
                }
                "draw" => {
                    let place = |east_m| Place { east_m, north_m: 0.0 };
                    let mut drawing = Drawing::new("lines");
                    drawing.line(place(f64::INFINITY), Subject::Track(4001), Tone::Alert);
                    drawing.circle(place(5.0), f64::NAN, Tone::Weak);
                    drawing.area(&[place(1.0), place(2.0), place(3.0)], Tone::Good);
                    drawing.show();
                    (0..9).for_each(|index| tools::add(&format!("tool-{index}"), "Tool", "route", ""));
                }
                "work" => {
                    let flight = || Subject::Track(4001);
                    labels::add_field("note", "Note");
                    labels::set("note", &flight(), &format!("a\n{}", "b".repeat(50)), Tone::Alert);
                    alerts::raise("one", "Title", "Text", &[flight()]).unwrap();
                    alerts::conflict_minima(8.0, f64::NAN).unwrap_err();
                    alerts::conflict_minima(8.0, 0.0).unwrap();
                    commands::add("watch", "Watches").unwrap();
                    commands::add("C160", "").unwrap_err();
                    Gesture::new(flight()).level(160).heading(None).give().unwrap();
                    let refusals = [Gesture::new(flight()), Gesture::new(flight()).level(0), Gesture::new(flight()).direct("NOWHERE"), Gesture::new(Subject::Track(9)).assume()].map(|gesture| gesture.give().unwrap_err());
                    // this one was the first of the second
                    let given = (0..100).filter(|_| Gesture::new(flight()).assume().give().is_ok()).count();
                    self.say(&format!("{} {given}", refusals.join(", ")));
                }
                "listen" => {
                    messages::listen("unruly/news");
                    self.say("listens");
                }
                "tell" => {
                    messages::send("news", &"x".repeat(100_000)).unwrap_err();
                    messages::send("news", "old").unwrap();
                    messages::send("else", "nothing").unwrap();
                    messages::send("news", "new").unwrap();
                }
                "abroad" => self.say(&network::get("far", "https://example.org/").unwrap_err()),
                address => match network::post_json("home", address, "{}") {
                    Ok(()) => self.say("sent"),
                    Err(refusal) => self.say(&refusal),
                },
            },
            Event::ToolMoved { at, .. } => self.say(&format!("moved to {}", at.east_m)),
            Event::ToolClicked { id, on, is_secondary, .. } => self.say(&format!("{id} on {on:?}, secondary {is_secondary}")),
            Event::ToolStarted { id } => self.say(&format!("{id} in hand")),
            Event::ToolEnded { id } => self.say(&format!("{id} put back")),
            Event::OrderGiven { about, order, value } => self.say(&format!("{order} {} to {about:?}", value.text())),
            Event::Message { from, topic, text } => self.say(&format!("{from} says {text} of {topic}, after {}", self.event_count)),
            Event::Command { word, about, rest } => self.say(&format!("{word} {rest:?} {about:?}")),
            Event::Answered { id } => {
                let answer = network::take_answer(&id).unwrap();
                self.say(&answer.map(|answer| format!("{} {}", answer.status, String::from_utf8_lossy(&answer.body))).unwrap_or_else(|problem| format!("no answer: {problem}")));
            }
            _ => {}
        }
    }
}

wavectrl_plugin::export!(Unruly);
