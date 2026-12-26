//! Colours and sizes of the scope, all of them adjustable. Three themes are built in.

use egui::Color32;
use picture::ControlState;
use serde::{Deserialize, Serialize};

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum ThemeName {
    #[default]
    Night,
    Eurocontrol,
    American,
}

/// Which colours the eye of the controller tells apart. The colours of the traffic change with it, those of the map do not.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum ColourVision {
    #[default]
    Usual,
    /// Protanopia and deuteranopia: red and green look the same.
    RedGreen,
    /// Tritanopia: blue and green, yellow and pink look the same.
    BlueYellow,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Theme {
    pub name: ThemeName,
    pub sea: Color32,
    /// Plains. Mountains go from `relief_shade`, on the side away from the light, to `relief_light` on the highest lit slopes (relief.wgsl).
    /// Both stay close to the plains: the ground is there to be known, not to be looked at.
    pub land: Color32,
    pub relief_light: Color32,
    pub relief_shade: Color32,
    pub coast: Color32,
    pub rings: Color32,
    pub ring_text: Color32,
    /// Laid over the sector of the controller, with its transparency.
    pub own_sector: Color32,
    pub sector_line: Color32,
    pub area_line: Color32,
    pub area_text: Color32,
    pub airway: Color32,
    pub sector_name: Color32,
    /// Points, beacons, names of airfields, final axes.
    pub map_text: Color32,
    pub runway: Color32,

    pub not_concerned: Color32,
    pub announced: Color32,
    pub assumed: Color32,
    pub concerned: Color32,
    pub hostile: Color32,
    /// What another sector asks.
    pub negotiation: Color32,
    /// Symbol, history and vector of a flight in conflict.
    pub conflict: Color32,
    pub conflict_label: Color32,
    pub conflict_text: Color32,
    /// Caution: coasting, separation lost between two on a final, measures.
    pub caution: Color32,
    /// Text on a label filled with the colour of its state.
    pub filled_label_text: Color32,
    /// Around the aircraft that speaks on the radio.
    pub speaking: Color32,
    /// Debrief only: what no radar saw.
    pub unseen: Color32,
    /// What a radar receives, under the traffic.
    pub video: Color32,

    /// Points; the mock-ups have 12.5.
    pub label_size: f32,
}

impl Theme {
    pub fn named(name: ThemeName) -> Theme {
        match name {
            ThemeName::Night => Theme::night(),
            ThemeName::Eurocontrol => Theme::eurocontrol(),
            ThemeName::American => Theme::american(),
        }
    }

    pub fn night() -> Theme {
        Theme {
            name: ThemeName::Night,
            sea: hex(0x0b1115),
            land: hex(0x10191c),
            relief_light: hex(0x20292e),
            relief_shade: hex(0x0c1316),
            coast: hex(0x4f636c),
            rings: hex(0x2b3a42),
            ring_text: hex(0x6f7f87),
            own_sector: Color32::from_rgba_unmultiplied_const(0xa9, 0xcb, 0xd6, 13),
            sector_line: Color32::from_rgba_unmultiplied_const(0x8d, 0x9b, 0xa2, 140),
            area_line: Color32::from_rgba_unmultiplied_const(0x4a, 0x5d, 0x66, 140),
            area_text: hex(0x6f828b),
            airway: Color32::from_rgba_unmultiplied_const(0x5b, 0x70, 0x79, 140),
            sector_name: hex(0x5d717a),
            map_text: hex(0x8d9ba2),
            runway: hex(0xc9d2d6),
            not_concerned: hex(0x8a979d),
            announced: hex(0xf2aea6),
            assumed: hex(0xf4f7f8),
            concerned: hex(0xd8b14e),
            hostile: hex(0xff9a55),
            negotiation: hex(0xff6999),
            conflict: hex(0xff4a52),
            conflict_label: hex(0xc1121c),
            conflict_text: hex(0xffffff),
            caution: hex(0xffd84a),
            filled_label_text: hex(0x0b1115),
            speaking: hex(0x6fb4ff),
            unseen: hex(0xb48ae0),
            video: hex(0x8fb4c4),
            label_size: 12.5,
        }
    }

    /// Grey, as Eurocontrol's reference display: colours are kept for what matters.
    pub fn eurocontrol() -> Theme {
        Theme {
            name: ThemeName::Eurocontrol,
            sea: hex(0x4c5458),
            land: hex(0x5b6163),
            relief_light: hex(0x636a6c),
            relief_shade: hex(0x54595b),
            coast: hex(0x848d91),
            rings: hex(0x6c7376),
            ring_text: hex(0xb6bcbf),
            own_sector: Color32::from_rgba_unmultiplied_const(0xff, 0xff, 0xff, 16),
            sector_line: Color32::from_rgba_unmultiplied_const(0xd6, 0xdb, 0xdd, 150),
            area_line: Color32::from_rgba_unmultiplied_const(0x9b, 0xa3, 0xa6, 150),
            area_text: hex(0xb9c0c3),
            airway: Color32::from_rgba_unmultiplied_const(0x9b, 0xa3, 0xa6, 140),
            sector_name: hex(0xa9b1b4),
            map_text: hex(0xc9cfd2),
            runway: hex(0xf0f2f3),
            not_concerned: hex(0xc2c8cb),
            announced: hex(0xffc9c0),
            assumed: hex(0xffffff),
            concerned: hex(0xffd77a),
            hostile: hex(0xffb27f),
            negotiation: hex(0xffb3cc),
            conflict: hex(0xffd0d0),
            conflict_label: hex(0xb00e17),
            conflict_text: hex(0xffffff),
            caution: hex(0xffe678),
            filled_label_text: hex(0x20272b),
            speaking: hex(0xbfe0ff),
            unseen: hex(0xe3c9ff),
            // darker than the ground: every label is lighter
            video: hex(0x141c22),
            label_size: 12.5,
        }
    }

    /// Black and green, as American terminal displays.
    pub fn american() -> Theme {
        Theme {
            name: ThemeName::American,
            sea: hex(0x000000),
            land: hex(0x050805),
            relief_light: hex(0x0c140d),
            relief_shade: hex(0x020302),
            coast: hex(0x2f5a3a),
            rings: hex(0x1d3a26),
            ring_text: hex(0x4f8a60),
            own_sector: Color32::from_rgba_unmultiplied_const(0x40, 0xff, 0x80, 8),
            sector_line: Color32::from_rgba_unmultiplied_const(0x5a, 0xa8, 0x70, 150),
            area_line: Color32::from_rgba_unmultiplied_const(0x35, 0x66, 0x44, 140),
            area_text: hex(0x4f8a60),
            airway: Color32::from_rgba_unmultiplied_const(0x35, 0x66, 0x44, 150),
            sector_name: hex(0x3f7550),
            map_text: hex(0x5fa274),
            runway: hex(0xb8e6c6),
            not_concerned: hex(0x35b85a),
            announced: hex(0xf2d06b),
            assumed: hex(0xffffff),
            concerned: hex(0x7fe39b),
            hostile: hex(0xff9a55),
            negotiation: hex(0xff7fd0),
            conflict: hex(0xff4a52),
            conflict_label: hex(0xc1121c),
            conflict_text: hex(0xffffff),
            caution: hex(0xffe04a),
            filled_label_text: hex(0x000000),
            speaking: hex(0x6fd0ff),
            unseen: hex(0xc79bff),
            video: hex(0x3f9a5c),
            label_size: 12.5,
        }
    }

    /// The same theme with colours of traffic that this eye tells apart. They were searched for the greatest distance between any two of
    /// them as this eye sees them, in the family of colours each one has in the usual themes: caution stays yellow, conflicts stay red.
    pub fn for_vision(self, vision: ColourVision) -> Theme {
        // not concerned, announced, assumed, concerned, hostile, negotiation, conflict, caution
        let colours = match (vision, self.name) {
            (ColourVision::Usual, _) => return self,
            (ColourVision::RedGreen, ThemeName::Night) => [0x829395, 0xa4cccf, 0xf4f7f8, 0x92a3fa, 0xffa257, 0x985cfe, 0xf5391c, 0xfff14a],
            (ColourVision::RedGreen, ThemeName::Eurocontrol) => [0xe0e6d0, 0x8bcaca, 0xffffff, 0x87bfff, 0xfcb446, 0xdcd5ff, 0xfca493, 0xf9e50a],
            (ColourVision::RedGreen, ThemeName::American) => [0x2f9e60, 0x9fd8f5, 0xffffff, 0x92a3fa, 0xffa257, 0x985cfe, 0xff3a20, 0xfff14a],
            (ColourVision::BlueYellow, ThemeName::Night) => [0x91908f, 0x45bdaa, 0xf4f7f8, 0x7ff3c3, 0xf89d48, 0xd615f8, 0xff1c12, 0xd6d48e],
            (ColourVision::BlueYellow, ThemeName::Eurocontrol) => [0xc2d7ce, 0x97f6ee, 0xffffff, 0x7cd934, 0xffa654, 0xfeb1f1, 0xfedde1, 0xc0c053],
            (ColourVision::BlueYellow, ThemeName::American) => [0x44911c, 0x13faf5, 0xffffff, 0x52cc45, 0xff9659, 0xc452d8, 0xff041c, 0xcfd076],
        };
        let [not_concerned, announced, assumed, concerned, hostile, negotiation, conflict, caution] = colours.map(hex);
        Theme { not_concerned, announced, assumed, concerned, hostile, negotiation, conflict, caution, ..self }
    }

    /// The mountains stand out more or less from the plains, which keep their colour.
    pub fn with_relief_at(self, brightness_percent: u8) -> Theme {
        if brightness_percent == 100 {
            return self;
        }
        let from_land = |color: Color32| {
            let channel = |i: usize| {
                let (land, full) = (self.land[i] as f32, color[i] as f32);
                (land + (full - land) * brightness_percent as f32 / 100.0).round() as u8
            };
            Color32::from_rgb(channel(0), channel(1), channel(2))
        };
        Theme { relief_light: from_land(self.relief_light), relief_shade: from_land(self.relief_shade), ..self }
    }

    pub fn state(&self, state: ControlState) -> Color32 {
        match state {
            ControlState::NotConcerned => self.not_concerned,
            ControlState::Announced => self.announced,
            ControlState::Assumed => self.assumed,
            ControlState::Concerned => self.concerned,
        }
    }
}

/// The colour at this brightness, in percent: below 100 it fades into what is under it, above it shines more.
pub fn at_brightness(color: Color32, percent: u8) -> Color32 {
    if percent == 100 { color } else { color.gamma_multiply(percent as f32 / 100.0) }
}

/// Contrast between two opaque colours, 1 to 21 (WCAG): alerts and labels need 3 at least.
pub fn contrast(one: Color32, other: Color32) -> f32 {
    let luminance = |color: Color32| {
        let linear = |channel: u8| {
            let value = channel as f32 / 255.0;
            if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
    };
    let (one, other) = (luminance(one), luminance(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [ThemeName; 3] = [ThemeName::Night, ThemeName::Eurocontrol, ThemeName::American];

    fn traffic_colours(theme: &Theme) -> [Color32; 8] {
        [theme.not_concerned, theme.announced, theme.assumed, theme.concerned, theme.hostile, theme.negotiation, theme.conflict, theme.caution]
    }

    #[test]
    fn traffic_is_readable_in_every_theme() {
        for (name, vision) in NAMES.into_iter().flat_map(|name| [ColourVision::Usual, ColourVision::RedGreen, ColourVision::BlueYellow].map(|vision| (name, vision))) {
            let theme = Theme::named(name).for_vision(vision);
            for (i, colour) in traffic_colours(&theme).into_iter().enumerate() {
                for ground in [theme.sea, theme.land] {
                    assert!(contrast(colour, ground) >= 3.0, "{name:?}, {vision:?}, colour {i}: {}", contrast(colour, ground));
                }
            }
            assert!(contrast(theme.conflict_text, theme.conflict_label) >= 3.0);
            for state in [theme.not_concerned, theme.announced, theme.assumed, theme.concerned, theme.hostile] {
                assert!(contrast(theme.filled_label_text, state) >= 3.0, "{name:?}, {vision:?}: {state:?}");
            }
        }
    }

    type Matrix = [[f32; 3]; 3];

    // How dichromats see linear red, green and blue: Machado, Oliveira and Fernandes, 2009, severity 1.
    const PROTANOPIA: Matrix = [[0.152286, 1.052583, -0.204868], [0.114503, 0.786281, 0.099216], [-0.003882, -0.048116, 1.051998]];
    const DEUTERANOPIA: Matrix = [[0.367322, 0.860646, -0.227968], [0.280085, 0.672501, 0.047413], [-0.011820, 0.042940, 0.968881]];
    const TRITANOPIA: Matrix = [[1.255528, -0.076749, -0.178779], [-0.078411, 0.930809, 0.147602], [0.004733, 0.691367, 0.303900]];

    fn times(matrix: &Matrix, vector: [f32; 3]) -> [f32; 3] {
        matrix.map(|row| row.iter().zip(vector).map(|(factor, value)| factor * value).sum())
    }

    /// In OKLab, where equal distances look equally far apart: 0.02 is just seen side by side.
    fn as_seen(color: Color32, eye: &Matrix) -> [f32; 3] {
        let linear = [color.r(), color.g(), color.b()].map(|channel| {
            let value = channel as f32 / 255.0;
            if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        });
        let seen = times(eye, linear).map(|value| value.clamp(0.0, 1.0));
        let cones = times(&[[0.41222147, 0.53633254, 0.05144599], [0.2119035, 0.6806995, 0.10739696], [0.08830246, 0.28171884, 0.6299787]], seen);
        times(&[[0.21045426, 0.7936178, -0.00407205], [1.9779985, -2.4285922, 0.45059371], [0.02590404, 0.78277177, -0.80867577]], cones.map(f32::cbrt))
    }

    /// Between the two colours of traffic that look the most alike.
    fn least_distance(theme: &Theme, eye: &Matrix) -> f32 {
        let seen = traffic_colours(theme).map(|color| as_seen(color, eye));
        let distance = |one: &[f32; 3], other: &[f32; 3]| one.iter().zip(other).map(|(a, b)| (a - b).powi(2)).sum::<f32>().sqrt();
        let pairs = seen.iter().enumerate().flat_map(|(i, one)| seen[i + 1..].iter().map(move |other| distance(one, other)));
        pairs.fold(f32::MAX, f32::min)
    }

    #[test]
    fn who_does_not_see_every_colour_tells_the_traffic_apart() {
        for (vision, eye) in [(ColourVision::RedGreen, &PROTANOPIA), (ColourVision::RedGreen, &DEUTERANOPIA), (ColourVision::BlueYellow, &TRITANOPIA)] {
            for name in NAMES {
                let (usual, theirs) = (least_distance(&Theme::named(name), eye), least_distance(&Theme::named(name).for_vision(vision), eye));
                assert!(usual < 0.06 && theirs > 0.08, "{name:?}, {vision:?}: {usual} before, {theirs} after");
            }
        }
    }

    #[test]
    fn brightness_is_exact_at_the_usual_value_and_never_overflows() {
        let theme = Theme::night();
        assert_eq!(theme.clone().with_relief_at(100), theme);
        assert_eq!(at_brightness(theme.rings, 100), theme.rings);
        assert_eq!(at_brightness(Color32::WHITE, 150), Color32::WHITE);
        assert!(at_brightness(theme.rings, 20).a() < 60 && at_brightness(theme.rings, 150).g() > theme.rings.g());
        let (faint, strong) = (theme.clone().with_relief_at(20), theme.clone().with_relief_at(150));
        assert!(contrast(faint.relief_light, theme.land) < contrast(theme.relief_light, theme.land));
        assert!(contrast(strong.relief_light, theme.land) > contrast(theme.relief_light, theme.land));
        assert_eq!(strong.land, theme.land);
    }
}
