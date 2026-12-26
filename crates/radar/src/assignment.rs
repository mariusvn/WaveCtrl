//! Which plot refreshes which track: all of them together, not each at its best. Of two aircraft that follow one another, the track of the
//! first is often nearer to the plot of the second.

/// A plot that may belong to a track, and what it costs to believe it rather than to leave it alone: less than nothing when it is likely.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Edge {
    pub plot: usize,
    pub track: usize,
    pub cost: f64,
}

/// Far more than any sum of real costs.
const FORBIDDEN: f64 = 1e9;

/// The pairs `(plot, track)` whose costs have the smallest sum, each plot and each track at most once. A plot left alone costs nothing:
/// an edge that does not cost less than that is of no use.
pub(crate) fn cheapest(edges: &[Edge]) -> Vec<(usize, usize)> {
    let mut left: Vec<Edge> = edges.iter().copied().filter(|edge| edge.cost < 0.0).collect();
    let mut pairs = Vec::new();
    // each group that has something in common is a matter of its own, and nearly all are of one edge
    while let Some(edge) = left.pop() {
        let mut group = vec![edge];
        let mut done = 0;
        while let Some(known) = group.get(done).copied() {
            let mut index = 0;
            while index < left.len() {
                if left[index].plot == known.plot || left[index].track == known.track {
                    group.push(left.swap_remove(index));
                } else {
                    index += 1;
                }
            }
            done += 1;
        }
        if group.len() == 1 { pairs.push((edge.plot, edge.track)) } else { pairs.extend(cheapest_of_group(&group)) }
    }
    pairs
}

fn cheapest_of_group(edges: &[Edge]) -> impl Iterator<Item = (usize, usize)> {
    let plots = sorted(edges.iter().map(|edge| edge.plot));
    let tracks = sorted(edges.iter().map(|edge| edge.track));
    // after the tracks, one column for each plot, where it is alone
    let width = tracks.len() + plots.len();
    let mut costs = vec![FORBIDDEN; plots.len() * width];
    for row in 0..plots.len() {
        costs[row * width + tracks.len() + row] = 0.0;
    }
    for edge in edges {
        if let (Ok(row), Ok(column)) = (plots.binary_search(&edge.plot), tracks.binary_search(&edge.track)) {
            costs[row * width + column] = edge.cost;
        }
    }
    let chosen = columns_of_rows(&costs, plots.len(), width);
    chosen.into_iter().zip(plots).filter_map(move |(column, plot)| Some((plot, *tracks.get(column)?)))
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
        let edges: Vec<Edge> = edges.iter().map(|&(plot, track, cost)| Edge { plot, track, cost: cost - 16.0 }).collect();
        let mut pairs = cheapest(&edges);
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
        assert_eq!(sorted_pairs(&[(0, 7, 1.0), (1, 7, 2.0), (1, 8, 17.0)]), [(0, 7)]);
        assert!(sorted_pairs(&[]).is_empty());
    }
}
