//! Pieces that the charts share: round steps, surfaces under a line, pictures of the radar engine on a coloured ground.

use egui::{Align2, Color32, ColorImage, FontId, Mesh, Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2};
use i18n::tr;
use picture::geometry::{METRES_PER_FOOT, METRES_PER_NM};
use radar::inspection::Cut;
use ui::theme;

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

pub const BLUE: Color32 = hex(0x5e8df6);
/// What the radar does not keep, what weakens an echo.
pub const GREY: Color32 = hex(0x56636c);
pub const PLOT_GROUND: Color32 = hex(0x0f1316);
pub const SCOPE_GROUND: Color32 = hex(0x0b1115);
pub const GRID: Color32 = hex(0x2a2e34);
pub const LAND: Color32 = hex(0x2b343a);
pub const LAND_LINE: Color32 = hex(0x71828a);
pub const BRIGHT: Color32 = hex(0xe4e7eb);

pub fn small() -> FontId {
    FontId::proportional(11.0)
}

/// A line of text with its `anchor` at `at`. Figures keep their places.
pub fn text(ui: &Ui, at: Pos2, anchor: Align2, text: &str, size: f32, color: Color32) -> Rect {
    crate::control::draw::put(ui, at, anchor, crate::control::draw::figures(ui, text, FontId::proportional(size), color))
}

/// The area between two lines that have the same x.
pub fn band(upper: &[Pos2], lower: &[Pos2], color: Color32) -> Shape {
    let mut mesh = Mesh::default();
    for (above, below) in upper.iter().zip(lower) {
        let first = mesh.vertices.len() as u32;
        mesh.colored_vertex(*above, color);
        mesh.colored_vertex(*below, color);
        if first >= 2 {
            mesh.add_triangle(first - 2, first - 1, first);
            mesh.add_triangle(first - 1, first, first + 1);
        }
    }
    Shape::mesh(mesh)
}

/// The first of 1, 2, 5, 10… times `unit` that gives at most `most` steps.
pub fn round_step(whole: f64, unit: f64, most: f64) -> f64 {
    let mut step = unit;
    for factor in [2.0, 2.5, 2.0].into_iter().cycle() {
        if whole / step <= most {
            break;
        }
        step *= factor;
    }
    step
}

/// "−45" and "+5": with the sign of a printed text.
pub fn signed(value: f64, decimals: usize) -> String {
    let digits = i18n::format_decimal(value.abs(), decimals);
    let is_zero = !digits.bytes().any(|byte| (b'1'..=b'9').contains(&byte));
    if is_zero { digits } else { format!("{}{digits}", if value < 0.0 { '−' } else { '+' }) }
}

/// Of a colour scale: where each colour stands, from 0 to 1.
pub type Ramp = [(f32, Color32)];

/// From nothing to more than empty space gives, as light.
pub const WAVE_RAMP: [(f32, Color32); 6] = [(0.0, hex(0x0b1115)), (0.22, hex(0x10263a)), (0.45, hex(0x1c4a7c)), (0.68, hex(0x3d7fd0)), (0.86, hex(0x8fbcf5)), (1.0, hex(0xf1f7ff))];

pub fn color_at(ramp: &Ramp, part: f32) -> Color32 {
    let Some(index) = ramp.iter().position(|&(place, _)| part <= place) else { return ramp[ramp.len() - 1].1 };
    if index == 0 {
        return ramp[0].1;
    }
    let ((from, first), (to, second)) = (ramp[index - 1], ramp[index]);
    first.lerp_to_gamma(second, (part - from) / (to - from))
}

/// The colours of a scale, from left to right.
pub fn ramp_bar(ui: &Ui, bar: Rect, ramp: &Ramp) {
    let mut mesh = Mesh::default();
    for (i, &(part, color)) in ramp.iter().enumerate() {
        let x = bar.left() + part * bar.width();
        mesh.colored_vertex(pos2(x, bar.top()), color);
        mesh.colored_vertex(pos2(x, bar.bottom()), color);
        if i > 0 {
            let first = 2 * i as u32;
            mesh.add_triangle(first - 2, first - 1, first);
            mesh.add_triangle(first - 1, first, first + 1);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
}

/// The values of a cut as a picture, the highest row on top. `part_of` places a value on the ramp.
pub fn picture_of(cut: &Cut, ramp: &Ramp, part_of: impl Fn(f32) -> f32) -> ColorImage {
    let table: Vec<Color32> = (0..=255).map(|step| color_at(ramp, step as f32 / 255.0)).collect();
    let pixels = (0..cut.rows).rev().flat_map(|row| &cut.values[row * cut.columns..(row + 1) * cut.columns]);
    let pixels = pixels.map(|&value| table[(part_of(value).clamp(0.0, 1.0) * 255.0) as usize]).collect();
    ColorImage::new([cut.columns, cut.rows], pixels)
}

/// Distances from the left, heights from the bottom: the frame of every vertical cut.
#[derive(Clone, Copy)]
pub struct Axes {
    pub plot: Rect,
    pub range_m: f64,
    pub ceiling_m: f64,
}

impl Axes {
    pub fn x(&self, distance_m: f64) -> f32 {
        self.plot.left() + self.plot.width() * (distance_m / self.range_m) as f32
    }

    pub fn y(&self, altitude_m: f64) -> f32 {
        self.plot.bottom() - self.plot.height() * (altitude_m / self.ceiling_m) as f32
    }

    /// Distance and altitude there.
    pub fn at(&self, place: Pos2) -> (f64, f64) {
        (f64::from((place.x - self.plot.left()) / self.plot.width()) * self.range_m, f64::from((self.plot.bottom() - place.y) / self.plot.height()) * self.ceiling_m)
    }

    /// Feet on the left, nautical miles under it.
    pub fn draw_scales(&self, ui: &Ui, line: Color32) {
        let ceiling_ft = self.ceiling_m / METRES_PER_FOOT;
        let step_ft = round_step(ceiling_ft, 500.0, f64::from(self.plot.height() / 40.0).clamp(2.0, 6.0));
        for i in 1..=(ceiling_ft / step_ft + 1e-6) as u32 {
            let height_ft = f64::from(i) * step_ft;
            let y = self.y(height_ft * METRES_PER_FOOT);
            ui.painter().hline(self.plot.x_range(), y, Stroke::new(1.0_f32, line));
            text(ui, pos2(self.plot.left() - 7.0, y.max(self.plot.top() + 5.0)), Align2::RIGHT_CENTER, &i18n::group_digits(height_ft as i64), 11.0, theme::WEAK);
        }
        self.draw_distances(ui);
    }

    pub fn draw_distances(&self, ui: &Ui) {
        let range_nm = self.range_m / METRES_PER_NM;
        let step_nm = round_step(range_nm, 1.0, f64::from(self.plot.width() / 70.0).clamp(3.0, 9.0));
        for i in 0..=(range_nm / step_nm + 1e-6) as u32 {
            let distance_nm = f64::from(i) * step_nm;
            text(ui, pos2(self.x(distance_nm * METRES_PER_NM), self.plot.bottom() + 14.0), Align2::CENTER_CENTER, &distance_nm.to_string(), 11.0, theme::WEAK);
        }
    }

    /// The ground of a cut, and a line on it.
    pub fn draw_ground(&self, ui: &Ui, ground_m: &[f32]) {
        let painter = ui.painter().with_clip_rect(self.plot);
        let count = ground_m.len() as f64;
        let line: Vec<Pos2> = ground_m.iter().enumerate().map(|(column, &ground_m)| pos2(self.x((column as f64 + 0.5) / count * self.range_m), self.y(ground_m.into()))).collect();
        // to both edges: the columns stop half of one before
        let ends = |line: &mut Vec<Pos2>| {
            if let (Some(first), Some(last)) = (line.first().copied(), line.last().copied()) {
                line.insert(0, pos2(self.plot.left(), first.y));
                line.push(pos2(self.plot.right(), last.y));
            }
        };
        let mut line = line;
        ends(&mut line);
        let sea: Vec<Pos2> = line.iter().map(|place| pos2(place.x, self.plot.bottom())).collect();
        painter.add(band(&line, &sea, LAND));
        painter.line(line, Stroke::new(1.0_f32, LAND_LINE.gamma_multiply(0.55)));
    }
}

/// A few lines beside a place, kept inside `bounds`.
pub fn note_box(ui: &Ui, at: Pos2, bounds: Rect, lines: &[(String, Color32)]) {
    const LINE_HEIGHT: f32 = 15.0;
    let galleys: Vec<_> = lines.iter().enumerate().map(|(i, (line, color))| ui.painter().layout_no_wrap(line.clone(), FontId::proportional(if i == 0 { 12.0 } else { 11.0 }), *color)).collect();
    let width = galleys.iter().map(|galley| galley.size().x).fold(0.0, f32::max) + 20.0;
    let size = Vec2::new(width.ceil(), LINE_HEIGHT * lines.len() as f32 + 11.0);
    let left = if at.x + 16.0 + size.x > bounds.right() { at.x - 16.0 - size.x } else { at.x + 16.0 };
    let top = if at.y - 14.0 - size.y < bounds.top() { at.y + 14.0 } else { at.y - 14.0 - size.y };
    let rect = Rect::from_min_size(pos2(left, top).round(), size);
    ui.painter().rect(rect, 3.0, theme::PANEL, Stroke::new(1.0_f32, crate::control::draw::OUTLINE), egui::StrokeKind::Inside);
    for (i, galley) in galleys.into_iter().enumerate() {
        let middle = rect.top() + 13.0 + LINE_HEIGHT * i as f32;
        ui.painter().galley(pos2(rect.left() + 10.0, middle - galley.size().y / 2.0), galley, theme::TEXT);
    }
}

/// "33.2 NM".
pub fn miles(distance_m: f64) -> String {
    tr!("{distance} NM", distance = i18n::format_decimal(distance_m / METRES_PER_NM, 1))
}

/// In the middle of a chart that has nothing to draw.
pub fn message(ui: &Ui, rect: Rect, message: &str) {
    let galley = ui.painter().layout(message.to_string(), FontId::proportional(12.0), theme::WEAK, rect.width() - 40.0);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, theme::WEAK);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_round() {
        assert_eq!([4.0, 40.0, 90.0, 250.0].map(|whole| round_step(whole, 1.0, 9.0)), [1.0, 5.0, 10.0, 50.0]);
    }

    #[test]
    fn numbers_have_the_sign_of_a_printed_text() {
        assert_eq!([signed(-244.2, 0), signed(68.0, 0), signed(-0.04, 1), signed(-1.14, 1)], ["−244", "+68", "0.0", "−1.1"]);
    }

    #[test]
    fn a_ramp_goes_through_its_colours() {
        assert_eq!((color_at(&WAVE_RAMP, -1.0), color_at(&WAVE_RAMP, 0.45), color_at(&WAVE_RAMP, 2.0)), (hex(0x0b1115), hex(0x1c4a7c), hex(0xf1f7ff)));
        let cut = Cut { columns: 2, rows: 2, range_m: 1.0, ceiling_m: 1.0, values: vec![0.0, 0.0, 1.0, 0.0], ground_m: vec![0.0; 2] };
        // the second row is the higher one: it comes first
        assert_eq!(picture_of(&cut, &WAVE_RAMP, |value| value).pixels, [hex(0xf1f7ff), hex(0x0b1115), hex(0x0b1115), hex(0x0b1115)]);
    }
}
