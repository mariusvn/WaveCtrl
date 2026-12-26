//! The screen of the conditions of a military tower: winds, runways, altimeter, ATIS, weather and equipment, in the look of the Windows of its
//! time. Its buttons change what they show; numbers are set in a dialog. The runways follow the radar until the controller chooses.

use std::collections::BTreeMap;
use wavectrl_plugin::prelude::*;

const PATTERNS: [&str; 2] = ["Overhead pattern", "SFO pattern"];
const BIRDS: [&str; 3] = ["LOW", "MODERATE", "SEVERE"];
const EQUIPMENT: [&str; 8] = ["ILS", "TACAN", "PAPI", "App lights", "Rwy lights", "Twy lights", "App cable", "Dep cable"];
/// What a switch keeps when it is not in its usual state: runway closed, equipment out, departures held.
const OFF: &str = "off";

#[derive(Default)]
struct TowerConditions {
    /// What was set, by name: "atis", "runway-03R". Empty: never set, or cleared.
    kept: BTreeMap<String, String>,
    dialog: Option<Dialog>,
}

/// Numbers being set: nothing changes on the screen until OK.
struct Dialog {
    title: String,
    numbers: Vec<Number>,
}

struct Number {
    name: String,
    label: &'static str,
    minimum: f64,
    maximum: f64,
    step: f64,
    /// The first value that the arrows give.
    usual: f64,
    /// Digits before and after the point.
    digits: (usize, usize),
    text: String,
}

impl Number {
    fn written(&self, value: f64) -> String {
        let (before, after) = self.digits;
        let width = if after == 0 { before } else { before + 1 + after };
        format!("{value:0width$.after$}")
    }

    /// What was typed, brought within its limits; None when it is not a number. "2997" is 29.97, as controllers say it.
    fn read(&self, typed: &str) -> Option<String> {
        let typed = typed.trim().replace(',', ".");
        let mut value = typed.parse::<f64>().ok().filter(|value| value.is_finite())?;
        if self.digits.1 > 0 && !typed.contains('.') && value > self.maximum {
            value /= 10_f64.powi(self.digits.1 as i32);
        }
        Some(self.written(value.clamp(self.minimum, self.maximum)))
    }

    fn turn(&mut self, steps: f64) {
        let Ok(value) = self.text.parse::<f64>() else { return self.text = self.written(self.usual) };
        let next = value + steps * self.step;
        // a heading goes round
        let next = if self.maximum == 360.0 { (next - 1.0).rem_euclid(360.0) + 1.0 } else { next.clamp(self.minimum, self.maximum) };
        self.text = self.written(next);
    }
}

/// "03" for "21", from the other end.
fn opposite(number: &str) -> String {
    number.parse::<u32>().map(|number| format!("{:02}", (number + 17) % 36 + 1)).unwrap_or_default()
}

/// 21L and 03R are the same concrete: what is said of one stays true when the traffic turns round.
fn pavement(runway: &str) -> String {
    let number = runway.trim_end_matches(['L', 'R', 'C']);
    if number.parse::<u32>().is_ok_and(|number| number <= 18) {
        return runway.to_string();
    }
    let side = match &runway[number.len()..] {
        "L" => "R",
        "R" => "L",
        side => side,
    };
    opposite(number) + side
}

/// "V" after "U", "A" after "Z", and the way back.
fn turned_letter(letter: &str, steps: i32) -> String {
    let Some(letter @ b'A'..=b'Z') = letter.bytes().next() else { return "A".to_string() };
    char::from(b'A' + (i32::from(letter - b'A') + steps).rem_euclid(26) as u8).to_string()
}

/// A ceiling that was not set is a clear sky.
fn flight_rules(ceiling_ft: Option<f64>, visibility_sm: Option<f64>) -> &'static str {
    let Some(visibility_sm) = visibility_sm else { return "---" };
    let ceiling_ft = ceiling_ft.unwrap_or(f64::INFINITY);
    if ceiling_ft < 1000.0 || visibility_sm < 3.0 {
        "IFR"
    } else if ceiling_ft <= 3000.0 || visibility_sm <= 5.0 {
        "MVFR"
    } else {
        "VFR"
    }
}

/// The runway in use where the first airfield works: its number, and whether another one lies beside it.
fn runway_of_the_radar() -> Option<(String, bool)> {
    let runway = chart::airfields().into_iter().next()?.runway;
    let number = runway.trim_end_matches(['L', 'R', 'C']);
    Some((number.to_string(), number.len() < runway.len()))
}

/// Its two numbers, the lower first.
fn ends() -> Option<[String; 2]> {
    let (number, _) = runway_of_the_radar()?;
    let mut ends = [opposite(&number), number];
    ends.sort();
    Some(ends)
}

fn or<'a>(value: &'a str, empty: &'a str) -> &'a str {
    if value.is_empty() { empty } else { value }
}

impl TowerConditions {
    fn value(&self, name: &str) -> &str {
        self.kept.get(name).map_or("", String::as_str)
    }

    fn is_off(&self, name: &str) -> bool {
        self.value(name) == OFF
    }

    fn keep(&mut self, name: &str, value: String) {
        // more than 1 MB would be refused: a screen never holds that much
        let _ = store::set(name, &value);
        // for the other plugins: "tower-conditions/altimeter"
        let _ = messages::send(name, &value);
        self.kept.insert(name.to_string(), value);
    }

    /// "21L" and "21R"; the second is empty where there is only one.
    fn runways(&self) -> [String; 2] {
        let Some((number, is_double)) = runway_of_the_radar() else { return Default::default() };
        let number = or(self.value("runway"), &number).to_string();
        if is_double { [format!("{number}L"), format!("{number}R")] } else { [number, String::new()] }
    }

    fn wind(&self, runway: &str) -> [&str; 3] {
        ["direction", "speed", "gusts"].map(|part| self.value(&format!("{part}-{}", pavement(runway))))
    }

    fn number(&self, name: impl Into<String>, label: &'static str, limits: [f64; 2], step: f64, usual: f64, digits: (usize, usize)) -> Number {
        let name = name.into();
        let text = self.value(&name).to_string();
        Number { name, label, minimum: limits[0], maximum: limits[1], step, usual, digits, text }
    }

    fn dialog_of(&self, subject: &str) -> Option<Dialog> {
        let (title, numbers) = match subject {
            "altimeter" => ("Altimeter".to_string(), vec![self.number("altimeter", "Setting (inHg)", [27.0, 32.0], 0.01, 29.92, (2, 2))]),
            "weather" => (
                "Weather".to_string(),
                vec![
                    self.number("ceiling", "Ceiling (ft)", [0.0, 50_000.0], 100.0, 10_000.0, (1, 0)),
                    self.number("visibility", "Visibility (SM)", [0.0, 10.0], 1.0, 10.0, (1, 0)),
                ],
            ),
            _ => {
                let runway = &self.runways()[usize::from(subject == "wind-right")];
                if runway.is_empty() {
                    return None;
                }
                let of = |part: &str| format!("{part}-{}", pavement(runway));
                let numbers = vec![
                    self.number(of("direction"), "Direction", [1.0, 360.0], 10.0, 360.0, (3, 0)),
                    self.number(of("speed"), "Speed (kt)", [0.0, 99.0], 1.0, 5.0, (2, 0)),
                    self.number(of("gusts"), "Gusts (kt)", [0.0, 99.0], 1.0, 15.0, (2, 0)),
                ];
                (format!("Wind {runway}"), numbers)
            }
        };
        Some(Dialog { title, numbers })
    }

    fn click(&mut self, id: &str) {
        let (what, which) = id.split_once(':').unwrap_or((id, ""));
        match what {
            "open" => self.dialog = self.dialog_of(which),
            "ok" => {
                for number in self.dialog.take().map(|dialog| dialog.numbers).unwrap_or_default() {
                    self.keep(&number.name, number.text);
                }
            }
            "cancel" => self.dialog = None,
            "clear" => self.numbers().for_each(|number| number.text.clear()),
            "more" | "less" => {
                if let Some(number) = self.numbers().find(|number| number.name == which) {
                    number.turn(if what == "more" { 1.0 } else { -1.0 });
                }
            }
            "runway" => self.keep("runway", which.to_string()),
            "atis" => self.keep("atis", turned_letter(self.value("atis"), if which == "next" { 1 } else { -1 })),
            "birds" => {
                let now = BIRDS.iter().position(|birds| *birds == self.value("birds")).unwrap_or(0);
                self.keep("birds", BIRDS[(now + 1) % BIRDS.len()].to_string());
            }
            _ => self.keep(which, if self.is_off(which) { String::new() } else { OFF.to_string() }),
        }
    }

    fn numbers(&mut self) -> impl Iterator<Item = &mut Number> {
        self.dialog.iter_mut().flat_map(|dialog| &mut dialog.numbers)
    }

    /// An area that a click works on; not while a dialog waits for its answer.
    fn hot(&self, screen: &mut Screen, id: &str, place: [f32; 4]) {
        if self.dialog.is_none() {
            screen.button(id, place);
        }
    }

    fn show(&self) {
        let mut screen = Screen::new("screen", "Tower conditions", WIDTH, HEIGHT);
        let runways = self.runways();
        screen.rectangle([0.0, 0.0, WIDTH, HEIGHT], FACE);
        self.toolbar(&mut screen);
        self.runway(&mut screen, &runways[0], "open:wind-left", 26.0, [8.0, 98.0, 204.0, 112.0]);
        self.runway(&mut screen, &runways[1], "open:wind-right", 436.0, [497.0, 98.0, 215.0, 112.0]);
        self.middle(&mut screen, &runways[0]);
        self.settings(&mut screen);
        self.weather(&mut screen, &runways);
        self.equipment(&mut screen);
        if let Some(dialog) = &self.dialog {
            show_dialog(&mut screen, dialog);
        }
        screen.show();
    }

    fn toolbar(&self, screen: &mut Screen) {
        screen.rectangle([0.0, 0.0, WIDTH, 50.0], 0x6b6b68);
        screen.rectangle([0.0, 50.0, WIDTH, 2.0], 0x3f3f3d);
        raised(screen, [5.0, 9.0, 560.0, 32.0], FACE);
        screen.font("Tahoma", false);
        screen.text([14.0, 25.0], "Runway", 11.0, Side::Left, BLACK);
        let [low, high] = ends().unwrap_or_default();
        for (index, (label, choice)) in [("Radar", ""), (or(&low, "--"), &low), (or(&high, "--"), &high)].into_iter().enumerate() {
            let place = [58.0 + index as f32 * 48.0, 14.0, 46.0, 22.0];
            let is_chosen = self.value("runway") == choice && (index == 0 || !choice.is_empty());
            if is_chosen { sunken(screen, place, 0xfbfaf5) } else { raised(screen, place, FACE) }
            centred(screen, place, label, 11.0, BLACK);
            self.hot(screen, &format!("runway:{choice}"), place);
        }
        screen.rectangle([211.0, 14.0, 1.0, 22.0], 0xaca899);
        for (index, (label, subject)) in [("Left wind...", "wind-left"), ("Right wind...", "wind-right"), ("Altimeter...", "altimeter"), ("Weather...", "weather")].into_iter().enumerate() {
            let place = [221.0 + index as f32 * 85.0, 14.0, 82.0, 22.0];
            raised(screen, place, FACE);
            centred(screen, place, label, 11.0, BLACK);
            self.hot(screen, &format!("open:{subject}"), place);
        }
        let place = [607.0, 15.0, 100.0, 20.0];
        sunken(screen, place, 0x101810);
        screen.font("Courier New", true);
        centred(screen, place, if picture::is_live() { "LIVE" } else { "RECORDING" }, 13.0, 0x56e060);
    }

    fn runway(&self, screen: &mut Screen, runway: &str, wind_id: &str, wind_left: f32, place: [f32; 4]) {
        let [direction, speed, gusts] = self.wind(runway);
        let gusts = if gusts == "00" { "" } else { gusts };
        screen.font("Arial", false);
        screen.text([wind_left, 77.0], &format!("{} / {}  G{gusts}", or(direction, "---"), or(speed, "--")), 29.0, Side::Left, BLACK);
        self.hot(screen, wind_id, [wind_left - 6.0, 59.0, 190.0, 36.0]);
        let id = format!("runway-{}", pavement(runway));
        let is_closed = self.is_off(&id);
        screen.rectangle(place, if runway.is_empty() { GREY } else if is_closed { RED } else { GREEN });
        let [left, top, width, height] = place;
        let middle = left + width / 2.0;
        screen.font("Arial", false);
        screen.text([middle, top + height / 2.0 - if is_closed { 10.0 } else { 0.0 }], runway, 44.0, Side::Middle, BLACK);
        if is_closed {
            screen.font("Arial", true);
            screen.text([middle, top + 88.0], "CLOSED", 17.0, Side::Middle, BLACK);
        }
        if !runway.is_empty() {
            self.hot(screen, &format!("switch:{id}"), place);
        }
    }

    fn middle(&self, screen: &mut Screen, runway: &str) {
        screen.rectangle([298.0, 58.0, 108.0, 38.0], NAVY);
        screen.font("Tahoma", true);
        screen.text([352.0, 69.0], &format!("LANDING {}", or(runway.trim_end_matches(['L', 'R', 'C']), "--")), 12.0, Side::Middle, WHITE);
        screen.text([352.0, 85.0], if self.value("runway").is_empty() { "BY RADAR" } else { "BY TOWER" }, 12.0, Side::Middle, WHITE);
        for (label, seconds, top) in [("ZULU", clock::unix_s() as u64 % 86_400, 118.0), ("MISSION TIME", picture::time_s().max(0.0) as u64, 163.0)] {
            screen.font("Arial", true);
            screen.text([352.0, top], &format!("{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60), 22.0, Side::Middle, CLOCK);
            screen.font("Tahoma", false);
            screen.text([352.0, top + 18.0], label, 10.0, Side::Middle, SMALL);
        }
        let number = |name: &str| self.value(name).parse().ok();
        sunken(screen, [316.0, 199.0, 72.0, 24.0], WHITE);
        screen.font("Tahoma", true);
        centred(screen, [316.0, 199.0, 72.0, 24.0], flight_rules(number("ceiling"), number("visibility")), 13.0, BLACK);
        for (index, name) in PATTERNS.into_iter().enumerate() {
            let place = [222.0 + index as f32 * 140.0, 254.0, 126.0, 30.0];
            screen.font("Tahoma", false);
            screen.text([place[0] + place[2] / 2.0, 244.0], name, 11.0, Side::Middle, SMALL);
            screen.rounded(place, 9.0, if self.is_off(name) { RED } else { GREEN });
            screen.font("Tahoma", true);
            centred(screen, place, if self.is_off(name) { "CLOSED" } else { "OPEN" }, 12.0, BLACK);
            self.hot(screen, &format!("switch:{name}"), place);
        }
    }

    /// Altimeter and ATIS on the left, departures on the right.
    fn settings(&self, screen: &mut Screen) {
        let place = [10.0, 220.0, 98.0, 44.0];
        screen.rectangle(place, 0x1c1c22);
        screen.font("Arial", true);
        centred(screen, place, or(self.value("altimeter"), "--.--"), 30.0, WHITE);
        self.hot(screen, "open:altimeter", place);
        screen.font("Tahoma", false);
        screen.text([59.0, 274.0], "ALTIMETER", 10.0, Side::Middle, SMALL);

        screen.rectangle([118.0, 220.0, 94.0, 64.0], BLUE);
        screen.font("Arial", true);
        screen.text([154.0, 244.0], or(self.value("atis"), "-"), 34.0, Side::Middle, WHITE);
        screen.font("Tahoma", false);
        screen.text([154.0, 274.0], "ATIS", 10.0, Side::Middle, WHITE);
        for (id, top, is_up) in [("atis:next", 223.0, true), ("atis:previous", 253.0, false)] {
            let place = [189.0, top, 20.0, 28.0];
            arrow(screen, place, is_up);
            self.hot(screen, id, place);
        }

        let is_held = self.is_off("departures");
        screen.rectangle([500.0, 222.0, 70.0, 66.0], 0xc9c5bb);
        screen.font("Tahoma", false);
        screen.text([535.0, 255.0], "Departures", 11.0, Side::Middle, SMALL);
        let place = [576.0, 222.0, 136.0, 66.0];
        raised(screen, place, if is_held { RED } else { BLUE });
        screen.font("Arial", true);
        centred(screen, place, if is_held { "Dep Hold" } else { "Dep Roll" }, 21.0, WHITE);
        self.hot(screen, "switch:departures", place);
    }

    fn weather(&self, screen: &mut Screen, runways: &[String; 2]) {
        let ceiling = if self.value("ceiling").is_empty() { "CLEAR".to_string() } else { format!("{} ft", self.value("ceiling")) };
        let visibility = match self.value("visibility") {
            "" => "---".to_string(),
            "10" => "10+ SM".to_string(),
            visibility => format!("{visibility} SM"),
        };
        let birds = or(self.value("birds"), BIRDS[0]);
        for (left, label, value, id) in [(10.0, "Ceiling", ceiling.as_str(), "open:weather"), (190.0, "Visibility", &visibility, "open:weather"), (370.0, "Bird condition", birds, "birds")] {
            let place = [left, 312.0, 172.0, 44.0];
            screen.font("Tahoma", false);
            screen.text([left + 1.0, 302.0], label, 11.0, Side::Left, SMALL);
            screen.rectangle(place, if value == "SEVERE" { RED } else { BLUE });
            screen.font("Arial", true);
            centred(screen, place, value, 20.0, WHITE);
            self.hot(screen, id, place);
        }
        // what the controller says to those who call without the ATIS
        let second = clock::unix_s() as u64 % 86_400;
        let [direction, speed, _] = self.wind(&runways[0]);
        let text = format!(
            "INFO {}   {:02}{:02}Z   WIND {}/{}   ALT {}   LANDING {}   BIRDS {birds}",
            or(self.value("atis"), "-"),
            second / 3600,
            second / 60 % 60,
            or(direction, "---"),
            or(speed, "--"),
            or(self.value("altimeter"), "--.--"),
            or(runways[0].trim_end_matches(['L', 'R', 'C']), "--"),
        );
        let place = [10.0, 368.0, 532.0, 30.0];
        screen.rectangle(place, BLUE);
        screen.font("Tahoma", true);
        centred(screen, place, &text, 12.0, WHITE);
    }

    fn equipment(&self, screen: &mut Screen) {
        for (index, name) in EQUIPMENT.into_iter().enumerate() {
            let place = [554.0 + (index % 2) as f32 * 80.0, 302.0 + (index / 2) as f32 * 24.5, 78.0, 22.5];
            let is_out = self.is_off(name);
            raised(screen, place, if is_out { AMBER } else { LAVENDER });
            screen.font("Tahoma", is_out);
            centred(screen, place, &if is_out { format!("{name} OUT") } else { name.to_string() }, if is_out { 9.0 } else { 11.0 }, BLACK);
            self.hot(screen, &format!("switch:{name}"), place);
        }
    }
}

fn show_dialog(screen: &mut Screen, dialog: &Dialog) {
    let height = 86.0 + dialog.numbers.len() as f32 * 34.0;
    let (left, top) = ((WIDTH - 270.0) / 2.0, (HEIGHT - height) / 2.0);
    screen.rectangle([left + 4.0, top + 4.0, 270.0, height], 0x5e5c54);
    raised(screen, [left, top, 270.0, height], FACE);
    screen.gradient([left + 3.0, top + 3.0, 264.0, 23.0], 0x8b8b86, 0x5f5f5b);
    screen.font("Tahoma", true);
    screen.text([left + 11.0, top + 14.5], &dialog.title, 13.0, Side::Left, WHITE);
    for (index, number) in dialog.numbers.iter().enumerate() {
        let middle = top + 50.0 + index as f32 * 34.0;
        screen.font("Tahoma", false);
        screen.text([left + 16.0, middle], number.label, 12.0, Side::Left, BLACK);
        let place = [left + 130.0, middle - 13.0, 96.0, 26.0];
        sunken(screen, place, WHITE);
        screen.text([place[0] + 88.0, middle], &number.text, 15.0, Side::Right, BLACK);
        screen.field(&number.name, [place[0] + 2.0, place[1] + 2.0, 92.0, 22.0], &number.text, 15.0, Side::Right);
        for (what, top, is_up) in [("more", middle - 13.0, true), ("less", middle, false)] {
            let place = [left + 227.0, top, 22.0, 13.0];
            arrow(screen, place, is_up);
            screen.button(&format!("{what}:{}", number.name), place);
        }
    }
    screen.font("Tahoma", false);
    for (index, (id, label)) in [("ok", "OK"), ("cancel", "Cancel"), ("clear", "Clear")].into_iter().enumerate() {
        let place = [left + 14.0 + index as f32 * 82.0, top + height - 36.0, 76.0, 24.0];
        raised(screen, place, 0xf6f5ee);
        centred(screen, place, label, 12.0, BLACK);
        screen.button(id, place);
    }
}

impl Plugin for TowerConditions {
    const ABOUT: About = About::new("tower-conditions", "Tower conditions")
        .version(env!("CARGO_PKG_VERSION"))
        .author("WaveCtrl")
        .summary("Winds, runways, altimeter, ATIS, weather and equipment on the screen of an old tower.");

    fn handle(&mut self, event: Event) {
        match event {
            Event::Changed { id, value } => {
                if let Some(number) = self.numbers().find(|number| number.name == id)
                    && let Some(text) = number.read(value.text())
                {
                    number.text = text;
                }
            }
            Event::Clicked { id } => self.click(&id),
            // the clocks, and the runway that the traffic chose
            Event::Tick | Event::SessionOpened | Event::SessionClosed => {}
            _ => return,
        }
        self.recall();
        self.show();
    }

    fn start(&mut self) {
        self.recall();
        self.show();
    }
}

impl TowerConditions {
    /// What was kept the last time; that of a runway only once a map says that there is one.
    fn recall(&mut self) {
        let of_runways = self.runways().into_iter().filter(|runway| !runway.is_empty()).flat_map(|runway| ["runway", "direction", "speed", "gusts"].map(|what| format!("{what}-{}", pavement(&runway))));
        let others = ["runway", "altimeter", "atis", "departures", "ceiling", "visibility", "birds"].into_iter().chain(PATTERNS).chain(EQUIPMENT).map(str::to_string);
        for name in of_runways.chain(others).collect::<Vec<_>>() {
            if !self.kept.contains_key(&name) {
                let value = store::get(&name).unwrap_or_default();
                if !value.is_empty() {
                    let _ = messages::send(&name, &value);
                }
                self.kept.insert(name, value);
            }
        }
    }
}

// ---------------- the look of Windows XP ----------------

const WIDTH: f32 = 720.0;
const HEIGHT: f32 = 408.0;

const FACE: u32 = 0xece9d8;
const BLACK: u32 = 0x000000;
const WHITE: u32 = 0xffffff;
const SMALL: u32 = 0x55524a;
const GREEN: u32 = 0x4ee63a;
const RED: u32 = 0xe0503c;
const AMBER: u32 = 0xffc64a;
const GREY: u32 = 0xb5b2a5;
const BLUE: u32 = 0x5560ac;
const NAVY: u32 = 0x1d2350;
const CLOCK: u32 = 0x3a4fc0;
const LAVENDER: u32 = 0xc3c6e6;

fn centred(screen: &mut Screen, [left, top, width, height]: [f32; 4], text: &str, size: f32, color: u32) {
    screen.text([left + width / 2.0, top + height / 2.0], text, size, Side::Middle, color);
}

/// A light and a dark edge make a box go in or out.
fn bevel(screen: &mut Screen, [left, top, width, height]: [f32; 4], fill: u32, above: u32, below: u32) {
    screen.rectangle([left, top, width, height], below);
    screen.rectangle([left, top, width - 1.5, height - 1.5], above);
    screen.rectangle([left + 1.5, top + 1.5, width - 3.0, height - 3.0], fill);
}

fn sunken(screen: &mut Screen, place: [f32; 4], fill: u32) {
    bevel(screen, place, fill, 0x7d7a6c, WHITE);
}

fn raised(screen: &mut Screen, place: [f32; 4], fill: u32) {
    bevel(screen, place, fill, WHITE, 0x716f64);
}

fn arrow(screen: &mut Screen, place: [f32; 4], is_up: bool) {
    raised(screen, place, FACE);
    let [left, top, width, height] = place;
    let (middle, tip) = ([left + width / 2.0, top + height / 2.0], if is_up { -2.0 } else { 2.0 });
    for side in [-4.0, 4.0] {
        screen.line([middle[0] + side, middle[1] - tip], [middle[0], middle[1] + tip], 1.6, BLACK);
    }
}

wavectrl_plugin::export!(TowerConditions);

#[cfg(test)]
mod tests {
    use super::*;

    fn number(maximum: f64, step: f64, digits: (usize, usize)) -> Number {
        Number { name: String::new(), label: "", minimum: 0.0, maximum, step, usual: 5.0, digits, text: String::new() }
    }

    #[test]
    fn a_runway_has_another_number_from_its_other_end() {
        assert_eq!(["21", "03", "36", "18", ""].map(opposite), ["03", "21", "18", "36", ""]);
        assert_eq!(["21L", "21R", "03R", "36C", "27", ""].map(pavement), ["03R", "03L", "03R", "18C", "09", ""]);
    }

    #[test]
    fn the_letters_of_the_atis_follow_each_other() {
        assert_eq!([("U", 1), ("Z", 1), ("A", -1), ("", 1), ("é", 1)].map(|(letter, steps)| turned_letter(letter, steps)), ["V", "A", "Z", "A", "A"]);
    }

    #[test]
    fn a_typed_number_is_brought_within_its_limits() {
        let altimeter = number(32.0, 0.01, (2, 2));
        assert_eq!(["2997", "29.97", "29,97", "30", "99.0", "NaN", "fog"].map(|typed| altimeter.read(typed)), [Some("29.97"), Some("29.97"), Some("29.97"), Some("30.00"), Some("32.00"), None, None].map(|text| text.map(str::to_string)));
        assert_eq!(number(99.0, 1.0, (2, 0)).read("6").as_deref(), Some("06"));
    }

    #[test]
    fn arrows_start_from_the_usual_value_and_a_heading_goes_round() {
        let mut heading = number(360.0, 10.0, (3, 0));
        heading.turn(1.0);
        assert_eq!(heading.text, "005");
        heading.turn(-1.0);
        assert_eq!(heading.text, "355");
        heading.turn(1.0);
        assert_eq!(heading.text, "005");
    }

    #[test]
    fn the_worst_of_ceiling_and_visibility_makes_the_rules() {
        assert_eq!([(None, Some(10.0)), (Some(800.0), Some(10.0)), (Some(2500.0), Some(10.0)), (None, Some(2.0)), (None, None)].map(|(ceiling, visibility)| flight_rules(ceiling, visibility)), ["VFR", "IFR", "MVFR", "IFR", "---"]);
    }
}
