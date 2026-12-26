//! Somebody else in the room, to try a shared session alone:
//!
//!     cargo run -p together --example robot -- WC-… iris KE "offer VIPER21 BJ; say BJ VIPER21 wants Coyote A; wait 60"
//!
//! Orders, separated by `;`: `assume F`, `offer F TO`, `level F 220`, `ask F TO 220`, `point F TO`, `refuse F why`, `release F`, `say TO|all words`,
//! `want-area NAME`, `hot NAME`, `close NAME`, `lend NAME TO`, `here`, `speak TO|all seconds`, `wait seconds`, and `again`, alone at the end, to begin anew for ever. A flight is its callsign, or the number of a track.

use picture::{Area, AreaState, Order, Subject};
use std::time::Duration;
use together::{Ask, Code, Guest, Introduction, Link, MarkKind, Then, To};

fn subject(word: &str) -> Subject {
    word.trim_start_matches(['P', 'H']).parse().map_or_else(|_| Subject::Callsign(word.into()), Subject::Track)
}

fn to(word: &str) -> To {
    if word == "all" { To::Everybody } else { To::Position(word.into()) }
}

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let [code, name, position, script] = &words[..] else { panic!("robot CODE NAME POSITION \"orders\"") };
    let code: Code = code.parse().expect("a code");
    let guest = Guest::join(Introduction { addresses: code.addresses(), key: code.key, token: together::random(), name: name.clone() }, || {});
    while guest.link() != Link::Joined {
        assert!(!matches!(guest.link(), Link::Ended(_)), "{:?}", guest.link());
        std::thread::sleep(Duration::from_millis(50));
    }
    if position != "-" {
        guest.ask(Ask::Work { positions: position.split(',').map(str::to_string).collect(), then: Then::KeepThem });
    }
    let area = |name: &str| guest.room().1.areas.iter().find(|area| area.name == name.replace('_', " ")).cloned().expect("an area of this name");
    let lines: Vec<&str> = script.split(';').map(str::trim).filter(|line| !line.is_empty()).collect();
    let turns = if lines.last() == Some(&"again") { usize::MAX } else { 1 };
    for line in std::iter::repeat_n(&lines, turns).flatten().copied().filter(|line| *line != "again") {
        assert!(!matches!(guest.link(), Link::Ended(_)), "{:?}", guest.link());
        std::thread::sleep(Duration::from_millis(300));
        let words: Vec<&str> = line.split_whitespace().collect();
        let word = |index: usize| words.get(index).copied().unwrap_or_default();
        let rest = |from: usize| words.get(from..).unwrap_or_default().join(" ");
        let give = |order| guest.ask(Ask::Orders { subject: subject(word(1)), orders: vec![order], anyway: false });
        match word(0) {
            "assume" => give(Order::Assume),
            "release" => give(Order::Release),
            "offer" => give(Order::Offer { to: word(2).into() }),
            "level" => give(Order::Level(word(2).parse().expect("a level"))),
            "ask" => give(Order::RequestOf { by: String::new(), to: word(2).into(), order: Box::new(Order::Level(word(3).parse().expect("a level"))) }),
            "point" => give(Order::PointOut { by: String::new(), to: word(2).into() }),
            "refuse" => give(Order::RefuseOffer { by: String::new(), word: rest(2) }),
            "say" => guest.ask(Ask::Say { to: to(word(1)), about: None, text: rest(2) }),
            "want-area" => guest.ask(Ask::Area(Area { asked_by: Some(position.split(',').next().unwrap_or_default().into()), ..area(word(1)) })),
            "hot" => guest.ask(Ask::Area(Area { state: AreaState::Hot, ..area(word(1)) })),
            "close" => guest.ask(Ask::Area(Area { state: AreaState::Closed, ..area(word(1)) })),
            "lend" => guest.ask(Ask::Area(Area { holder: word(2).into(), ..area(word(1)) })),
            "here" => {
                let place = guest.snapshot().1.and_then(|snapshot| snapshot.picture.tracks.first().map(|track| track.position)).unwrap_or_default();
                guest.ask(Ask::Draw { kind: MarkKind::Here, places: vec![place], text: String::new() });
            }
            // silence, but somebody speaks
            "speak" => {
                let mouth = guest.mouth();
                for number in 0..word(2).parse::<u64>().unwrap_or(1) * 25 {
                    mouth.say(to(word(1)), number, vec![0xf8, 0xff, 0xfe]);
                    std::thread::sleep(Duration::from_millis(40));
                }
            }
            "wait" => std::thread::sleep(Duration::from_secs_f64(word(1).parse().unwrap_or(1.0))),
            other => panic!("{other} is not an order"),
        }
        for refusal in guest.take_refusals() {
            println!("{name}: {line}: {refusal:?}");
        }
    }
    std::thread::sleep(Duration::from_millis(500));
    println!("{name}: {:?}, {} orders in the room, refused: {:?}", guest.link(), guest.room().1.steps.len(), guest.take_refusals());
}
