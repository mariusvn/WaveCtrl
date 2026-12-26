//! A tool that says how a flight meets another one: click the interceptor, then its target. The heading, the distance and the time follow both
//! of them until the tool is put back.

use wavectrl_plugin::prelude::*;

const TOOL: &str = "intercept";
const DRAWING: &str = "intercept";
/// Slower, a target is a place.
const STANDS_STILL_KT: f64 = 1.0;

#[derive(Default)]
struct InterceptLine {
    interceptor: Option<Subject>,
    target: Option<End>,
    /// Chosen by a click: the mouse does not move it any more.
    is_chosen: bool,
}

#[derive(Clone)]
enum End {
    Contact(Subject),
    Place(Place),
}

#[derive(Debug, PartialEq)]
struct Meeting {
    at: Place,
    in_hours: f64,
    course_deg: f64,
}

/// Where an aircraft that turns now at this speed meets another one, if neither changes its speed and the other goes straight on. None: it
/// never catches it.
fn meet(from: Place, speed_kt: f64, target: Place, target_speed_kt: f64, target_course_deg: f64) -> Option<Meeting> {
    let away_nm = distance_nm(from, target);
    let away_deg = bearing_deg(from, target);
    let turned = (target_course_deg - away_deg).to_radians();
    // |away + target speed × t| = speed × t
    let (a, half_b) = (target_speed_kt * target_speed_kt - speed_kt * speed_kt, away_nm * target_speed_kt * turned.cos());
    let in_hours = if a.abs() < 1e-6 {
        (half_b < 0.0).then(|| -away_nm * away_nm / (2.0 * half_b))?
    } else {
        let root = half_b * half_b - a * away_nm * away_nm;
        if root < 0.0 {
            return None;
        }
        let times = [(-half_b - root.sqrt()) / a, (-half_b + root.sqrt()) / a];
        times.into_iter().filter(|time| *time >= 0.0).min_by(f64::total_cmp)?
    };
    let at = ahead(target, target_course_deg, target_speed_kt * in_hours);
    Some(Meeting { at, in_hours, course_deg: bearing_deg(from, at) })
}

/// "1:24".
fn time_text(hours: f64) -> String {
    let seconds = (hours * 3600.0).round() as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

impl InterceptLine {
    fn draw(&self) {
        let (Some(interceptor), Some(target)) = (&self.interceptor, &self.target) else { return Drawing::hide(DRAWING) };
        let contacts = picture::contacts();
        let find = |subject: &Subject| contacts.iter().find(|contact| contact.subject == *subject);
        let mut drawing = Drawing::new(DRAWING);
        // a radar that does not see it any more says nothing of it
        let Some(ours) = find(interceptor) else { return Drawing::hide(DRAWING) };
        let (end, place, speed_kt, course_deg) = match target {
            End::Place(place) => (Spot::from(*place), *place, 0.0, 0.0),
            End::Contact(subject) => {
                let Some(theirs) = find(subject) else { return Drawing::hide(DRAWING) };
                (Spot::from(subject.clone()), theirs.position, theirs.speed_kt.unwrap_or(0.0), theirs.course_deg.unwrap_or(0.0))
            }
        };
        drawing.circle(interceptor.clone(), 0.4, Tone::Accent);
        let meeting = ours.speed_kt.filter(|speed| *speed > STANDS_STILL_KT).and_then(|speed| meet(ours.position, speed, place, speed_kt, course_deg));
        match meeting {
            Some(meeting) => {
                let heading = (meeting.course_deg - chart::magnetic_variation_deg()).round().rem_euclid(360.0);
                let heading = if heading == 0.0 { 360.0 } else { heading };
                let text = format!("H{heading:03} {:.1} NM {}", distance_nm(ours.position, meeting.at), time_text(meeting.in_hours));
                drawing.dashed_line(interceptor.clone(), meeting.at, Tone::Accent);
                if speed_kt > STANDS_STILL_KT {
                    drawing.dashed_line(end, meeting.at, Tone::Caution);
                }
                drawing.text(meeting.at, &text, Tone::Accent);
            }
            None => {
                drawing.line(interceptor.clone(), end.clone(), Tone::Weak);
                let text = if language::current() == "fr" { "pas d'interception" } else { "no intercept" };
                drawing.text(end, text, Tone::Caution);
            }
        }
        drawing.show();
    }
}

impl Plugin for InterceptLine {
    const ABOUT: About = About::new("intercept-line", "Intercept line").version(env!("CARGO_PKG_VERSION")).author("WaveCtrl").summary("A tool: the heading, the distance and the time to meet another aircraft.");

    fn start(&mut self) {
        if language::current() == "fr" {
            tools::add(TOOL, "Ligne d'interception", "route", "Cliquez l'intercepteur, puis sa cible");
        } else {
            tools::add(TOOL, "Intercept line", "route", "Click the interceptor, then its target");
        }
    }

    fn handle(&mut self, event: Event) {
        let target_at = |at, on: Option<Subject>| on.map_or(End::Place(at), End::Contact);
        match event {
            Event::ToolClicked { is_secondary: true, .. } | Event::ToolEnded { .. } | Event::SessionClosed | Event::Jumped => *self = InterceptLine::default(),
            Event::ToolClicked { at, on, .. } => {
                if self.interceptor.is_none() || self.is_chosen {
                    *self = InterceptLine { interceptor: on, ..InterceptLine::default() };
                } else if on != self.interceptor {
                    (self.target, self.is_chosen) = (Some(target_at(at, on)), true);
                }
            }
            Event::ToolMoved { at, on, .. } if self.interceptor.is_some() && !self.is_chosen && on != self.interceptor => self.target = Some(target_at(at, on)),
            Event::PictureChanged => {}
            _ => return,
        }
        self.draw();
    }
}

wavectrl_plugin::export!(InterceptLine);

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Place = Place { east_m: 0.0, north_m: 0.0 };

    #[test]
    fn a_faster_aircraft_meets_one_that_crosses() {
        // 30 NM north, going east at 300 kt; ours at 500 kt: 3-4-5, met after 4.5 minutes
        let meeting = meet(HERE, 500.0, ahead(HERE, 0.0, 30.0), 300.0, 90.0).unwrap();
        assert!((meeting.in_hours - 30.0 / 400.0).abs() < 1e-9, "{meeting:?}");
        assert!((distance_nm(HERE, meeting.at) - 37.5).abs() < 1e-6 && (meeting.course_deg - 36.87).abs() < 0.01, "{meeting:?}");
    }

    #[test]
    fn a_slower_one_only_meets_what_comes_to_it() {
        let ahead_of_us = ahead(HERE, 0.0, 30.0);
        assert_eq!(meet(HERE, 300.0, ahead_of_us, 500.0, 0.0), None);
        assert!((meet(HERE, 300.0, ahead_of_us, 500.0, 180.0).unwrap().in_hours - 30.0 / 800.0).abs() < 1e-9);
        // as fast: head on, or never
        assert!((meet(HERE, 300.0, ahead_of_us, 300.0, 180.0).unwrap().in_hours - 0.05).abs() < 1e-9);
        assert_eq!(meet(HERE, 300.0, ahead_of_us, 300.0, 0.0), None);
        // a place waits
        assert!((meet(HERE, 300.0, ahead_of_us, 0.0, 0.0).unwrap().in_hours - 0.1).abs() < 1e-9);
    }

    #[test]
    fn times_are_minutes_and_seconds() {
        assert_eq!([time_text(84.0 / 3600.0), time_text(0.0)], ["1:24", "0:00"]);
    }
}
