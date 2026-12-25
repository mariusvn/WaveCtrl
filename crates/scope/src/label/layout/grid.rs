//! Finds what is near a rectangle without looking at everything. Refilled at each frame, without allocating once it is large enough.

use egui::{Pos2, Rect};

const CELL: f32 = 64.0;
const NONE: u32 = u32::MAX;

#[derive(Clone, Copy)]
struct Node {
    id: u32,
    next: u32,
}

#[derive(Default)]
pub struct Grid {
    origin: Pos2,
    columns: usize,
    rows: usize,
    /// First node of each cell.
    heads: Vec<u32>,
    nodes: Vec<Node>,
    /// Last search that met each id, so that one in several cells is visited once.
    met_in: Vec<u32>,
    search: u32,
}

impl Grid {
    pub fn clear(&mut self, bounds: Rect) {
        self.origin = bounds.min;
        self.columns = ((bounds.width() / CELL).ceil() as usize).clamp(1, 512);
        self.rows = ((bounds.height() / CELL).ceil() as usize).clamp(1, 512);
        self.heads.clear();
        self.heads.resize(self.columns * self.rows, NONE);
        self.nodes.clear();
        self.met_in.clear();
        self.search = 0;
    }

    /// What is outside the bounds goes to the cells of the border: it is found by a search that goes there.
    fn cells(&self, rect: Rect) -> [usize; 4] {
        let cell = |distance: f32, count: usize| ((distance / CELL).max(0.0) as usize).min(count - 1);
        [
            cell(rect.left() - self.origin.x, self.columns),
            cell(rect.top() - self.origin.y, self.rows),
            cell(rect.right() - self.origin.x, self.columns),
            cell(rect.bottom() - self.origin.y, self.rows),
        ]
    }

    /// The same id may be inserted again elsewhere: the caller checks where it really is.
    pub fn insert(&mut self, rect: Rect, id: usize) {
        if id >= self.met_in.len() {
            self.met_in.resize(id + 1, 0);
        }
        let [left, top, right, bottom] = self.cells(rect);
        for row in top..=bottom {
            for column in left..=right {
                let head = &mut self.heads[row * self.columns + column];
                self.nodes.push(Node { id: id as u32, next: *head });
                *head = self.nodes.len() as u32 - 1;
            }
        }
    }

    /// Visits once each id that may touch `rect`, until `visit` returns false.
    pub fn each(&mut self, rect: Rect, mut visit: impl FnMut(usize) -> bool) {
        self.search += 1;
        let [left, top, right, bottom] = self.cells(rect);
        for row in top..=bottom {
            for column in left..=right {
                let mut next = self.heads[row * self.columns + column];
                while next != NONE {
                    let node = self.nodes[next as usize];
                    next = node.next;
                    if self.met_in[node.id as usize] != self.search {
                        self.met_in[node.id as usize] = self.search;
                        if !visit(node.id as usize) {
                            return;
                        }
                    }
                }
            }
        }
    }
}
