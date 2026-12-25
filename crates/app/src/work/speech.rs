//! Orders in plain words: the command line says what it understood, the status bar and Debrief what was done.

use i18n::tr;
use picture::{Approach, BreakSide, Order};

/// "Clear ENFLD11 to flight level 160".
pub fn describe(name: &str, order: &Order) -> String {
    match order {
        Order::Approach(Approach::Straight) => tr!("Bring {name} straight in", name = name),
        Order::Approach(Approach::Break(BreakSide::Left)) => tr!("Bring {name} by the overhead, break left", name = name),
        Order::Approach(Approach::Break(BreakSide::Right)) => tr!("Bring {name} by the overhead, break right", name = name),
        Order::Announce => tr!("Announce {name}", name = name),
        Order::Assume => tr!("Assume {name}", name = name),
        Order::Transfer(sector) => tr!("Transfer {name} to {sector}", name = name, sector = sector),
        Order::Concern => tr!("Keep {name} in view", name = name),
        Order::Release => tr!("Release {name}", name = name),
        Order::Level(level) => tr!("Clear {name} to flight level {level}", name = name, level = format!("{level:03}")),
        Order::Heading(Some(heading)) => tr!("Turn {name} to heading {heading}", name = name, heading = format!("{heading:03}")),
        Order::Heading(None) => tr!("Give {name} own navigation", name = name),
        Order::Speed(Some(speed)) => tr!("Hold {name} at {speed} knots", name = name, speed = speed),
        Order::Speed(None) => tr!("Free the speed of {name}", name = name),
        Order::Direct(point) => tr!("Send {name} direct to {point}", name = name, point = point),
        Order::ExitLevel(level) => tr!("Agree on exit level {level} for {name}", name = name, level = format!("{level:03}")),
        Order::Ask { sector, level } => tr!("{sector} asks for {name} at flight level {level}", name = name, sector = sector, level = format!("{level:03}")),
        Order::AcceptAsk => tr!("Accept what is asked for {name}", name = name),
        Order::RefuseAsk => tr!("Refuse what is asked for {name}", name = name),
        Order::DeclareHostile => tr!("Declare {name} hostile", name = name),
        Order::DeclareFriend => tr!("Declare {name} friend", name = name),
        Order::DeclareUnknown => tr!("Declare {name} unknown", name = name),
        Order::DeclareNeutral => tr!("Declare {name} neutral", name = name),
        Order::MatchPlan(callsign) => tr!("Match {name} with the plan of {callsign}", name = name, callsign = callsign),
        Order::UnmatchPlan => tr!("Take the flight plan back from {name}", name = name),
        Order::Name(new_name) => tr!("Name {name} {new_name}", name = name, new_name = new_name),
        Order::Note(note) => tr!("Note on {name}: {note}", name = name, note = note),
    }
}
