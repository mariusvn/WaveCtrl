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

#[derive(Clone, PartialEq, Debug)]
pub struct Theme {
    pub name: ThemeName,
    pub sea: Color32,
    /// Plains. Mountains go from `relief_shade`, on the side away from the light, to `relief_light` on the highest lit slopes (relief.wgsl).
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
            relief_light: hex(0x303940),
            relief_shade: hex(0x070b0d),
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
            label_size: 12.5,
        }
    }

    /// Grey, as Eurocontrol's reference display: colours are kept for what matters.
    pub fn eurocontrol() -> Theme {
        Theme {
            name: ThemeName::Eurocontrol,
            sea: hex(0x4c5458),
            land: hex(0x5b6163),
            relief_light: hex(0x6e7476),
            relief_shade: hex(0x464a4c),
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
            label_size: 12.5,
        }
    }

    /// Black and green, as American terminal displays.
    pub fn american() -> Theme {
        Theme {
            name: ThemeName::American,
            sea: hex(0x000000),
            land: hex(0x050805),
            relief_light: hex(0x142014),
            relief_shade: hex(0x000000),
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
            label_size: 12.5,
        }
    }

    pub fn state(&self, state: ControlState) -> Color32 {
        match state {
            ControlState::NotConcerned => self.not_concerned,
            ControlState::Announced => self.announced,
            ControlState::Assumed => self.assumed,
            ControlState::Concerned => self.concerned,
            ControlState::Hostile => self.hostile,
        }
    }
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

    #[test]
    fn traffic_is_readable_in_every_theme() {
        for theme in [Theme::night(), Theme::eurocontrol(), Theme::american()] {
            let colours = [theme.not_concerned, theme.announced, theme.assumed, theme.concerned, theme.hostile, theme.negotiation, theme.conflict, theme.caution];
            for (i, colour) in colours.into_iter().enumerate() {
                for ground in [theme.sea, theme.land] {
                    assert!(contrast(colour, ground) >= 3.0, "{:?}, colour {i}: {}", theme.name, contrast(colour, ground));
                }
            }
            assert!(contrast(theme.conflict_text, theme.conflict_label) >= 3.0 && contrast(theme.filled_label_text, theme.assumed) >= 3.0);
        }
    }
}
