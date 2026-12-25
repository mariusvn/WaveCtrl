//! What the editor does to the lines of a label, apart from the window.

use scope::label::{Field, FieldKind, LabelKind, LabelProfile, LabelSize, Line};

/// A field of a label: its line, and its place in the line.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Spot {
    pub line: usize,
    pub field: usize,
}

/// Where a field is dropped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    /// Before the field that is there now.
    Before(Spot),
    /// On a line of its own, before this line.
    NewLine(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

pub fn field(lines: &[Line], spot: Spot) -> Option<&Field> {
    lines.get(spot.line)?.get(spot.field)
}

pub fn count(lines: &[Line]) -> usize {
    lines.iter().map(Vec::len).sum()
}

pub fn find(lines: &[Line], kind: FieldKind) -> Option<Spot> {
    lines.iter().enumerate().find_map(|(line, fields)| Some(Spot { line, field: fields.iter().position(|field| field.shows == kind)? }))
}

/// Returns where the field is now.
pub fn insert(lines: &mut Vec<Line>, place: Place, field: Field) -> Spot {
    match place {
        Place::Before(spot) if spot.line < lines.len() => {
            let line = &mut lines[spot.line];
            let index = spot.field.min(line.len());
            line.insert(index, field);
            Spot { line: spot.line, field: index }
        }
        Place::Before(Spot { line, .. }) | Place::NewLine(line) => {
            let line = line.min(lines.len());
            lines.insert(line, vec![field]);
            Spot { line, field: 0 }
        }
    }
}

/// A line that loses its last field goes with it.
pub fn remove(lines: &mut Vec<Line>, spot: Spot) -> Option<Field> {
    let line = lines.get_mut(spot.line).filter(|line| spot.field < line.len())?;
    let field = line.remove(spot.field);
    if line.is_empty() {
        lines.remove(spot.line);
    }
    Some(field)
}

/// `place` is said of the lines as they are before the move. Returns where the field is now.
pub fn move_to(lines: &mut Vec<Line>, from: Spot, place: Place) -> Spot {
    let line_count = lines.len();
    let Some(field) = remove(lines, from) else { return from };
    let is_line_gone = lines.len() < line_count;
    let place = match place {
        Place::Before(to) if to.line == from.line && is_line_gone => Place::NewLine(from.line),
        Place::Before(to) if to.line == from.line && to.field > from.field => Place::Before(Spot { field: to.field - 1, ..to }),
        Place::Before(to) if to.line > from.line && is_line_gone => Place::Before(Spot { line: to.line - 1, ..to }),
        Place::NewLine(line) if line > from.line && is_line_gone => Place::NewLine(line - 1),
        place => place,
    };
    insert(lines, place, field)
}

/// One step of the keyboard. Above the first line and under the last one, the field gets a line of its own.
pub fn step(lines: &mut Vec<Line>, spot: Spot, direction: Direction) -> Spot {
    let Spot { line, field } = spot;
    let Some(field_count) = lines.get(line).map(Vec::len) else { return spot };
    let place = match direction {
        Direction::Left if field > 0 => Place::Before(Spot { line, field: field - 1 }),
        Direction::Right if field + 1 < field_count => Place::Before(Spot { line, field: field + 2 }),
        Direction::Up if line > 0 => Place::Before(Spot { line: line - 1, field }),
        Direction::Down if line + 1 < lines.len() => Place::Before(Spot { line: line + 1, field }),
        Direction::Up if field_count > 1 => Place::NewLine(0),
        Direction::Down if field_count > 1 => Place::NewLine(line + 1),
        _ => return spot,
    };
    move_to(lines, spot, place)
}

/// Adds a field where one expects it: at the end of the label, but the climb arrow beside its level. Returns where.
pub fn add(lines: &mut Vec<Line>, field: Field) -> Spot {
    let level = find(lines, FieldKind::Level).filter(|_| field.shows == FieldKind::ClimbArrow);
    let place = match level {
        Some(level) => Place::Before(Spot { field: level.field + 1, ..level }),
        None => Place::Before(Spot { line: lines.len().saturating_sub(1), field: usize::MAX }),
    };
    insert(lines, place, field)
}

/// Takes every field of this kind out, or adds this one when there is none; returns where it was added.
pub fn tick(lines: &mut Vec<Line>, field: Field) -> Option<Spot> {
    if find(lines, field.shows).is_none() {
        return Some(add(lines, field));
    }
    for line in lines.iter_mut() {
        line.retain(|other| other.shows != field.shows);
    }
    lines.retain(|line| !line.is_empty());
    None
}

/// Moves what is at `from` before what is at `gap` now: the first rule that holds decides, so their order matters.
pub fn reorder<T>(list: &mut Vec<T>, from: usize, gap: usize) {
    if from < list.len() {
        let moved = list.remove(from);
        list.insert((if gap > from { gap - 1 } else { gap }).min(list.len()), moved);
    }
}

/// Gives the label of a kind of flight to others, in these sizes.
pub fn copy(profile: &mut LabelProfile, from: LabelKind, sizes: &[LabelSize], to: &[LabelKind]) {
    for &size in sizes {
        let lines = profile.style(from).lines(size).clone();
        for &kind in to {
            *profile.style_mut(kind).lines_mut(size) = lines.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use FieldKind::*;

    fn lines(kinds: &[&[FieldKind]]) -> Vec<Line> {
        kinds.iter().map(|line| line.iter().map(|&kind| Field::new(kind)).collect()).collect()
    }

    fn at(line: usize, field: usize) -> Spot {
        Spot { line, field }
    }

    #[test]
    fn a_field_moves_in_its_line_and_to_others() {
        let mut label = lines(&[&[Callsign, NextSector, Type], &[Level]]);
        // dropped before the third field, it stays second
        assert_eq!(move_to(&mut label, at(0, 0), Place::Before(at(0, 2))), at(0, 1));
        assert_eq!(label, lines(&[&[NextSector, Callsign, Type], &[Level]]));
        assert_eq!(move_to(&mut label, at(0, 2), Place::Before(at(1, 0))), at(1, 0));
        assert_eq!(label, lines(&[&[NextSector, Callsign], &[Type, Level]]));
        assert_eq!(move_to(&mut label, at(0, 1), Place::NewLine(1)), at(1, 0));
        assert_eq!(label, lines(&[&[NextSector], &[Callsign], &[Type, Level]]));
    }

    #[test]
    fn a_line_left_empty_goes_away() {
        let mut label = lines(&[&[Callsign], &[Level], &[Type]]);
        assert_eq!(move_to(&mut label, at(0, 0), Place::Before(at(2, 1))), at(1, 1));
        assert_eq!(label, lines(&[&[Level], &[Type, Callsign]]));
        // alone on its line and dropped on it, or just after it: nothing changes
        assert_eq!(move_to(&mut label, at(0, 0), Place::Before(at(0, 1))), at(0, 0));
        assert_eq!(move_to(&mut label, at(0, 0), Place::NewLine(1)), at(0, 0));
        assert_eq!(label, lines(&[&[Level], &[Type, Callsign]]));
        assert_eq!(remove(&mut label, at(0, 0)).map(|field| field.shows), Some(Level));
        assert_eq!(remove(&mut label, at(0, 7)), None);
        assert_eq!(label, lines(&[&[Type, Callsign]]));
    }

    #[test]
    fn the_keyboard_moves_a_field() {
        let mut label = lines(&[&[Callsign, NextSector], &[Level]]);
        assert_eq!(step(&mut label, at(0, 0), Direction::Right), at(0, 1));
        assert_eq!(step(&mut label, at(0, 1), Direction::Right), at(0, 1));
        assert_eq!(step(&mut label, at(0, 1), Direction::Down), at(1, 1));
        assert_eq!(step(&mut label, at(1, 1), Direction::Down), at(2, 0));
        assert_eq!(step(&mut label, at(2, 0), Direction::Down), at(2, 0));
        assert_eq!(label, lines(&[&[NextSector], &[Level], &[Callsign]]));
        assert_eq!(step(&mut label, at(1, 0), Direction::Up), at(0, 0));
        assert_eq!(label, lines(&[&[Level, NextSector], &[Callsign]]));
    }

    #[test]
    fn ticking_adds_then_removes() {
        let mut label = Vec::new();
        assert_eq!(tick(&mut label, Field::new(Level)), Some(at(0, 0)));
        assert_eq!(tick(&mut label, Field::new(Type)), Some(at(0, 1)));
        assert_eq!(tick(&mut label, Field::new(ClimbArrow)), Some(at(0, 1)));
        assert_eq!(label, lines(&[&[Level, ClimbArrow, Type]]));
        label.push(vec![Field::new(Type)]);
        assert_eq!(tick(&mut label, Field::new(Type)), None);
        assert_eq!(label, lines(&[&[Level, ClimbArrow]]));
    }

    #[test]
    fn a_rule_goes_where_it_is_dropped() {
        let reordered = |from, gap| {
            let mut list = vec!['a', 'b', 'c'];
            reorder(&mut list, from, gap);
            list.into_iter().collect::<String>()
        };
        // on either side of itself nothing changes
        assert_eq!([reordered(0, 0), reordered(0, 1), reordered(0, 2), reordered(0, 3), reordered(2, 0), reordered(5, 0)], ["abc", "abc", "bac", "bca", "cab", "abc"]);
    }

    #[test]
    fn a_label_is_copied_to_other_states() {
        let mut profile = LabelProfile::night();
        let former = profile.clone();
        copy(&mut profile, LabelKind::Assumed, &[LabelSize::Normal], &[LabelKind::Hostile, LabelKind::Unknown]);
        assert_eq!(profile.style(LabelKind::Hostile).normal, former.style(LabelKind::Assumed).normal);
        assert_eq!(profile.style(LabelKind::Hostile).extended, former.style(LabelKind::Hostile).extended);
        assert_eq!(profile.style(LabelKind::Announced), former.style(LabelKind::Announced));
    }
}
