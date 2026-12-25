//! Which plot refreshes which track: all of them together, not each at its best. Of two aircraft that follow one another, the track of the
//! first is often nearer to the plot of the second.

/// A plot that may belong to a track, and what it costs to believe it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Edge {
    pub plot: usize,
    pub track: usize,
    pub cost: f64,
}

/// Far more than any sum of real costs.
const FORBIDDEN: f64 = 1e9;

/// The pairs `(plot, track)` whose costs have the smallest sum, each plot and each track at most once; a plot left alone costs
/// `alone_cost`, and no edge may cost more.
pub(crate) fn cheapest(edges: &[Edge], alone_cost: f64) -> Vec<(usize, usize)> {
    // nearly all of them are alone with one another
    let is_disputed = |edge: &Edge| edges.iter().filter(|other| other.plot == edge.plot || other.track == edge.track).count() > 1;
    let (disputed, plain): (Vec<Edge>, Vec<Edge>) = edges.iter().copied().partition(|edge| is_disputed(edge));
    let mut pairs: Vec<(usize, usize)> = plain.iter().map(|edge| (edge.plot, edge.track)).collect();
    if disputed.is_empty() {
        return pairs;
    }
    let plots = sorted(disputed.iter().map(|edge| edge.plot));
    let tracks = sorted(disputed.iter().map(|edge| edge.track));
    // after the tracks, one column for each plot, where it is alone
    let width = tracks.len() + plots.len();
    let mut costs = vec![FORBIDDEN; plots.len() * width];
    for row in 0..plots.len() {
        costs[row * width + tracks.len() + row] = alone_cost;
    }
    for edge in &disputed {
        if let (Ok(row), Ok(column)) = (plots.binary_search(&edge.plot), tracks.binary_search(&edge.track)) {
            costs[row * width + column] = edge.cost;
        }
    }
    let chosen = columns_of_rows(&costs, plots.len(), width);
    pairs.extend(chosen.into_iter().zip(&plots).filter_map(|(column, &plot)| Some((plot, *tracks.get(column)?))));
    pairs
}

/// Each once.
fn sorted(numbers: impl Iterator<Item = usize>) -> Vec<usize> {
    let mut numbers: Vec<usize> = numbers.collect();
    numbers.sort_unstable();
    numbers.dedup();
    numbers
}

/// The Hungarian method: the column of each row for which the sum of `costs`, row by row, is the smallest. No fewer columns than rows.
fn columns_of_rows(costs: &[f64], height: usize, width: usize) -> Vec<usize> {
    // row and column 0 are where each search starts from; the real ones count from 1
    let mut row_prices = vec![0.0; height + 1];
    let mut column_prices = vec![0.0; width + 1];
    let mut row_of = vec![0; width + 1];
    let mut came_from = vec![0; width + 1];
    for row in 1..=height {
        row_of[0] = row;
        let mut column = 0;
        let mut slacks = vec![f64::INFINITY; width + 1];
        let mut is_reached = vec![false; width + 1];
        while row_of[column] != 0 {
            is_reached[column] = true;
            let from_row = row_of[column];
            let (mut least_slack, mut next_column) = (f64::INFINITY, 0);
            for other in (1..=width).filter(|&other| !is_reached[other]) {
                let slack = costs[(from_row - 1) * width + other - 1] - row_prices[from_row] - column_prices[other];
                if slack < slacks[other] {
                    slacks[other] = slack;
                    came_from[other] = column;
                }
                if slacks[other] < least_slack {
                    (least_slack, next_column) = (slacks[other], other);
                }
            }
            for other in 0..=width {
                if is_reached[other] {
                    row_prices[row_of[other]] += least_slack;
                    column_prices[other] -= least_slack;
                } else {
                    slacks[other] -= least_slack;
                }
            }
            column = next_column;
        }
        while column != 0 {
            row_of[column] = row_of[came_from[column]];
            column = came_from[column];
        }
    }
    let mut columns = vec![0; height];
    for column in 1..=width {
        if row_of[column] != 0 {
            columns[row_of[column] - 1] = column - 1;
        }
    }
    columns
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted_pairs(edges: &[(usize, usize, f64)]) -> Vec<(usize, usize)> {
        let edges: Vec<Edge> = edges.iter().map(|&(plot, track, cost)| Edge { plot, track, cost }).collect();
        let mut pairs = cheapest(&edges, 16.0);
        pairs.sort_unstable();
        pairs
    }

    #[test]
    fn four_in_a_line_each_keep_their_track() {
        // each track is exactly where the next aircraft now is
        let edges: Vec<_> = (0..4).flat_map(|plot| (0..4).map(move |track| (plot, track, (plot as f64 - track as f64 + 1.0).powi(2)))).collect();
        assert_eq!(sorted_pairs(&edges), [(0, 0), (1, 1), (2, 2), (3, 3)]);
    }

    #[test]
    fn a_plot_stays_alone_rather_than_push_another_away() {
        assert_eq!(sorted_pairs(&[(0, 7, 1.0), (1, 7, 2.0), (5, 3, 15.0)]), [(0, 7), (5, 3)]);
        assert_eq!(sorted_pairs(&[(0, 7, 1.0), (1, 7, 2.0), (0, 8, 4.0)]), [(0, 8), (1, 7)]);
        assert!(sorted_pairs(&[]).is_empty());
    }
}
