//! Symbols of the traffic. Those of air traffic control say what the radars gave, and who is hostile. Those of air defence say the identity
//! with a half shape, and what the radars gave in its centre (docs/MILITARY.md, 6.2). Half shapes are those of aircraft, always upright.
//! Colour never decides alone: the seven differ in black and white.

use crate::theme::{Theme, ThemeName};
use crate::Canvas;
use egui::{Color32, Pos2, Vec2, vec2};
use picture::identity::{self, Identity};
use picture::{Contact, Source};
use serde::{Deserialize, Serialize};

/// What the shapes and the colours of the traffic say.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum SymbolSet {
    /// Who controls the flight.
    #[default]
    Control,
    /// Friend or foe.
    Identity,
}

/// What stands around a symbol, in points from its centre.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Around {
    pub selected_radius: f32,
    pub speaking_radii: [f32; 2],
    pub leader_start: f32,
}

impl SymbolSet {
    pub fn around(self) -> Around {
        match self {
            SymbolSet::Control => Around { selected_radius: 9.0, speaking_radii: [13.0, 18.0], leader_start: 8.0 },
            SymbolSet::Identity => Around { selected_radius: 12.0, speaking_radii: [15.0, 20.0], leader_start: 11.0 },
        }
    }
}

const LINE_WIDTH: f32 = 2.0;
const FRIEND_RADIUS: f32 = 8.0;

const UNKNOWN: [Vec2; 4] = [vec2(-7.0, 1.0), vec2(-7.0, -7.0), vec2(7.0, -7.0), vec2(7.0, 1.0)];
const NEUTRAL: [Vec2; 2] = [vec2(-8.0, -7.0), vec2(8.0, -7.0)];
const HOSTILE: [Vec2; 3] = [vec2(-8.0, 3.0), vec2(0.0, -8.0), vec2(8.0, 3.0)];
// Pieces with their own places: dashes of the renderer start anywhere, and at this size they break the shape.
const SUSPECT_FEET: [[Vec2; 2]; 2] = [[vec2(-8.0, 3.0), vec2(-5.8, 0.0)], [vec2(5.8, 0.0), vec2(8.0, 3.0)]];
const SUSPECT_TIP: [Vec2; 3] = [vec2(-3.6, -3.0), vec2(0.0, -8.0), vec2(3.6, -3.0)];
/// Degrees from the right, counterclockwise.
const ASSUMED_FRIEND_ARCS: [[f32; 2]; 3] = [[0.0, 40.0], [65.0, 115.0], [140.0, 180.0]];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct IdentityColors {
    pub pending: Color32,
    pub unknown: Color32,
    pub friend: Color32,
    pub neutral: Color32,
    /// Also suspect: the shape tells them apart.
    pub hostile: Color32,
}

impl IdentityColors {
    /// Hostile is orange, because red says that something must be done now; `is_hostile_red` for those used to it.
    pub fn of(theme: &Theme, is_hostile_red: bool) -> IdentityColors {
        let hex = |rgb: u32| Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
        let [pending, unknown, friend, neutral, red] = match theme.name {
            ThemeName::Night => [0xc3ccd1, 0xf0e2a0, 0x7fd4ff, 0x7be08e, 0xff6b6b],
            ThemeName::Eurocontrol => [0xe3e8ea, 0xfff2b0, 0xb4e8ff, 0xaef7bd, 0xffb8b8],
            ThemeName::American => [0xa9c9b2, 0xf0e2a0, 0x7fd4ff, 0x5fe07a, 0xff6b6b],
        }
        .map(hex);
        IdentityColors { pending, unknown, friend, neutral, hostile: if is_hostile_red { red } else { theme.hostile } }
    }

    pub fn color(&self, identity: Identity) -> Color32 {
        match identity {
            Identity::Pending => self.pending,
            Identity::Unknown => self.unknown,
            Identity::AssumedFriend | Identity::Friend => self.friend,
            Identity::Neutral => self.neutral,
            Identity::Suspect | Identity::Hostile => self.hostile,
        }
    }
}

/// The symbol of a contact, without the rings around it.
pub fn contact_symbol(canvas: &mut Canvas, symbols: SymbolSet, contact: &Contact, centre: Pos2, color: Color32) {
    let is_coasting = contact.track.coasting_s.is_some();
    if symbols == SymbolSet::Identity {
        identity_symbol(canvas, centre, identity::of(contact), contact.track.source, is_coasting, color);
    } else if is_coasting {
        canvas.dashed_line(centre + vec2(-5.0, -5.0), centre + vec2(5.0, 5.0), 1.3, color, 2.5, 2.0);
        canvas.dashed_line(centre + vec2(5.0, -5.0), centre + vec2(-5.0, 5.0), 1.3, color, 2.5, 2.0);
    } else if identity::of(contact) == Identity::Hostile {
        canvas.polyline(&[centre + vec2(-6.0, 3.0), centre + vec2(0.0, -6.0), centre + vec2(6.0, 3.0)], 2.0, color);
        canvas.disc(centre + vec2(0.0, 1.0), 1.5, color);
    } else if contact.track.source == Source::Echo {
        canvas.line(centre + vec2(-5.0, 0.0), centre + vec2(5.0, 0.0), 1.7, color);
        canvas.line(centre + vec2(0.0, -5.0), centre + vec2(0.0, 5.0), 1.7, color);
    } else {
        canvas.disc(centre, 4.0, color);
    }
}

pub fn identity_symbol(canvas: &mut Canvas, centre: Pos2, identity: Identity, source: Source, is_coasting: bool, color: Color32) {
    match identity {
        Identity::Pending => {}
        Identity::Unknown => shape(canvas, centre, &UNKNOWN, color),
        Identity::Friend => arc(canvas, centre, FRIEND_RADIUS, [0.0, 180.0], LINE_WIDTH, color),
        Identity::AssumedFriend => ASSUMED_FRIEND_ARCS.iter().for_each(|&degrees| arc(canvas, centre, FRIEND_RADIUS, degrees, LINE_WIDTH, color)),
        Identity::Neutral => shape(canvas, centre, &NEUTRAL, color),
        Identity::Hostile => shape(canvas, centre, &HOSTILE, color),
        Identity::Suspect => {
            shape(canvas, centre, &SUSPECT_TIP, color);
            SUSPECT_FEET.iter().for_each(|foot| shape(canvas, centre, foot, color));
        }
    }
    let is_alone = identity == Identity::Pending;
    if is_coasting {
        // dashes would leave nothing of a cross this small
        let (reach, dash, gap) = if is_alone { (5.0, 2.5, 2.0) } else { (3.0, 0.0, 0.0) };
        canvas.dashed_line(centre + vec2(-reach, -reach), centre + vec2(reach, reach), 1.3, color, dash, gap);
        canvas.dashed_line(centre + vec2(reach, -reach), centre + vec2(-reach, reach), 1.3, color, dash, gap);
    } else if source == Source::Echo {
        let (reach, width) = if is_alone { (5.0, 1.7) } else { (3.0, 1.5) };
        canvas.line(centre + vec2(-reach, 0.0), centre + vec2(reach, 0.0), width, color);
        canvas.line(centre + vec2(0.0, -reach), centre + vec2(0.0, reach), width, color);
    } else {
        canvas.disc(centre, if is_alone { 4.0 } else { 2.2 }, color);
    }
}

/// A radar of the controller's side: a mast and its antenna.
pub fn own_radar(canvas: &mut Canvas, centre: Pos2, is_working: bool, color: Color32) {
    canvas.line(centre + vec2(0.0, 5.0), centre + vec2(0.0, -3.0), 1.3, color);
    canvas.line(centre + vec2(-3.0, 5.0), centre + vec2(3.0, 5.0), 1.3, color);
    arc(canvas, centre + vec2(0.0, -8.0), 5.0, [200.0, 340.0], 1.3, color);
    if !is_working {
        canvas.line(centre + vec2(-7.0, -8.0), centre + vec2(7.0, 6.0), 1.3, color);
        canvas.line(centre + vec2(7.0, -8.0), centre + vec2(-7.0, 6.0), 1.3, color);
    }
}

/// The double circle of docs/mockups/control.png.
pub fn bullseye(canvas: &mut Canvas, centre: Pos2, color: Color32) {
    canvas.ring(centre, 6.0, 1.0, color);
    canvas.ring(centre, 1.5, 1.0, color);
}

fn shape<const POINTS: usize>(canvas: &mut Canvas, centre: Pos2, points: &[Vec2; POINTS], color: Color32) {
    canvas.polyline(&points.map(|point| centre + point), LINE_WIDTH, color);
}

/// `degrees` from the right, counterclockwise on the screen.
fn arc(canvas: &mut Canvas, centre: Pos2, radius: f32, degrees: [f32; 2], width: f32, color: Color32) {
    // a chord this short stays within a tenth of a point of so small a circle
    const DEGREES_PER_CHORD: f32 = 15.0;
    let chords = ((degrees[1] - degrees[0]) / DEGREES_PER_CHORD).ceil().max(1.0) as u32;
    let point = |step: u32| centre + Vec2::angled(-(degrees[0] + (degrees[1] - degrees[0]) * step as f32 / chords as f32).to_radians()) * radius;
    for step in 0..chords {
        canvas.line(point(step), point(step + 1), width, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::contrast;

    fn drawn(identity: Identity, source: Source, is_coasting: bool) -> Canvas {
        let mut canvas = Canvas { instances: Vec::new() };
        identity_symbol(&mut canvas, Pos2::ZERO, identity, source, is_coasting, Color32::WHITE);
        canvas
    }

    /// Never colour alone: all are drawn here in white.
    #[test]
    fn every_identity_and_every_source_has_its_own_shape() {
        let mut shapes = Vec::new();
        for identity in Identity::ALL {
            for (source, is_coasting) in [(Source::Echo, false), (Source::Both, false), (Source::Both, true)] {
                shapes.push(drawn(identity, source, is_coasting).instances);
            }
        }
        for (i, shape) in shapes.iter().enumerate() {
            assert!(shapes[i + 1..].iter().all(|other| other != shape), "{i}");
        }
    }

    /// So that the rings and the leader never touch it.
    #[test]
    fn a_symbol_stays_within_what_stands_around_it() {
        let reach = SymbolSet::Identity.around().leader_start;
        for identity in Identity::ALL {
            for instance in drawn(identity, Source::Echo, false).instances {
                let is_near = |[x, y]: [f32; 2]| x.hypot(y) <= reach;
                assert!(is_near(instance.a) && is_near(instance.b), "{identity:?}");
            }
        }
        // the half circle is above the centre
        assert!(drawn(Identity::Friend, Source::Both, false).instances.iter().all(|instance| instance.a[1] <= 0.01));
    }

    #[test]
    fn colours_stand_out_from_the_ground() {
        for theme in [Theme::night(), Theme::eurocontrol(), Theme::american()] {
            for is_hostile_red in [false, true] {
                let colors = IdentityColors::of(&theme, is_hostile_red);
                for (identity, ground) in Identity::ALL.into_iter().flat_map(|identity| [(identity, theme.sea), (identity, theme.land)]) {
                    assert!(contrast(colors.color(identity), ground) >= 3.0, "{:?} {identity:?}", theme.name);
                }
            }
        }
    }
}
