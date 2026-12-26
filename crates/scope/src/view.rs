//! What part of the map is on screen: any centre, any rotation, a zoom around the cursor.

use egui::{Pos2, Rect, Vec2};
use picture::Flat;
use picture::geometry::METRES_PER_NM;

/// A fighter on its stand is then as long as a label is wide.
const NEAREST_METRES_PER_POINT: f64 = 0.25;
const FARTHEST_METRES_PER_POINT: f64 = 4000.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct View {
    /// Shown at the centre of `rect`.
    pub centre: Flat,
    pub metres_per_point: f64,
    /// The direction that is up on the screen, degrees from true north.
    pub up_deg: f64,
    /// Place of the scope in the window, in points.
    pub rect: Rect,
}

impl Default for View {
    /// 10 NM are 87 points, as in the mock-ups.
    fn default() -> View {
        View { centre: [0.0, 0.0], metres_per_point: METRES_PER_NM / 8.7, up_deg: 0.0, rect: Rect::from_min_size(Pos2::ZERO, egui::vec2(1244.0, 834.0)) }
    }
}

impl View {
    pub fn to_screen(&self, position: Flat) -> Pos2 {
        self.rect.center() + self.direction_to_screen([position[0] - self.centre[0], position[1] - self.centre[1]])
    }

    /// A displacement in metres, on screen.
    pub fn direction_to_screen(&self, metres: Flat) -> Vec2 {
        let (sine, cosine) = self.up_deg.to_radians().sin_cos();
        let right_m = metres[0] * cosine - metres[1] * sine;
        let up_m = metres[0] * sine + metres[1] * cosine;
        egui::vec2((right_m / self.metres_per_point) as f32, (-up_m / self.metres_per_point) as f32)
    }

    pub fn to_flat(&self, screen: Pos2) -> Flat {
        let from_centre = screen - self.rect.center();
        let (sine, cosine) = self.up_deg.to_radians().sin_cos();
        let (right_m, up_m) = (from_centre.x as f64 * self.metres_per_point, -from_centre.y as f64 * self.metres_per_point);
        [self.centre[0] + right_m * cosine + up_m * sine, self.centre[1] - right_m * sine + up_m * cosine]
    }

    pub fn points_per_nm(&self) -> f32 {
        (METRES_PER_NM / self.metres_per_point) as f32
    }

    /// Zooms by `factor` (above 1: closer), keeping what is under `anchor` in place.
    pub fn zoom_at(&mut self, factor: f64, anchor: Pos2) {
        let before = self.to_flat(anchor);
        self.metres_per_point = (self.metres_per_point / factor).clamp(NEAREST_METRES_PER_POINT, FARTHEST_METRES_PER_POINT);
        let after = self.to_flat(anchor);
        self.centre = [self.centre[0] + before[0] - after[0], self.centre[1] + before[1] - after[1]];
    }

    /// Moves the map with a drag of `delta` points.
    pub fn pan(&mut self, delta: Vec2) {
        self.centre = self.to_flat(self.rect.center() - delta);
    }

    pub fn turn(&mut self, degrees: f64) {
        self.up_deg = (self.up_deg + degrees).rem_euclid(360.0);
    }

    /// From the centre to the farthest visible corner.
    pub fn visible_radius_m(&self) -> f64 {
        self.rect.size().length() as f64 / 2.0 * self.metres_per_point
    }

    /// Whether something at `screen`, `margin` points around it, may be visible.
    pub fn is_visible(&self, screen: Pos2, margin: f32) -> bool {
        self.rect.expand(margin).contains(screen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turned() -> View {
        View { centre: [5000.0, -3000.0], up_deg: 37.0, ..View::default() }
    }

    #[test]
    fn screen_and_map_agree_at_any_rotation() {
        let view = turned();
        let there = [31000.0, 12500.0];
        let back = view.to_flat(view.to_screen(there));
        assert!((back[0] - there[0]).abs() < 0.1 && (back[1] - there[1]).abs() < 0.1);
        // east is on top when 90° is up
        let east_up = View { up_deg: 90.0, ..View::default() };
        let east = east_up.to_screen([10_000.0, 0.0]) - east_up.rect.center();
        assert!(east.x.abs() < 1e-3 && east.y < 0.0);
    }

    #[test]
    fn zoom_keeps_what_is_under_the_cursor() {
        let mut view = turned();
        let cursor = Pos2::new(200.0, 150.0);
        let there = view.to_flat(cursor);
        view.zoom_at(1.7, cursor);
        assert!((view.to_screen(there) - cursor).length() < 1e-2);
        view.zoom_at(1e9, cursor);
        assert_eq!(view.metres_per_point, NEAREST_METRES_PER_POINT);
    }

    #[test]
    fn a_drag_takes_the_map_along() {
        let mut view = turned();
        let there = view.to_flat(Pos2::new(300.0, 300.0));
        view.pan(egui::vec2(40.0, -25.0));
        assert!((view.to_screen(there) - Pos2::new(340.0, 275.0)).length() < 1e-2);
    }
}
