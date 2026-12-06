//! # AETHER Widgets
//!
//! A data-driven registry of all 72 widgets plus the polling scheduler that keeps
//! idle cost near zero. Widgets are declared once (id, category, required
//! capabilities, poll interval, sizes, allowed surfaces) and rendered by the shared
//! glass renderer, so a widget looks identical on the desktop, in the dock and inside
//! the notch.

pub mod registry;
pub mod scheduler;

pub use registry::{by_category, for_surface, get, Category, Surface, WidgetDef, WIDGETS};
pub use scheduler::{Scheduler, WidgetState, WidgetValue};

/// Grid placement for desktop widgets, with collision handling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridCell {
    pub column: u32,
    pub row: u32,
    pub column_span: u32,
    pub row_span: u32,
}

impl GridCell {
    pub fn overlaps(&self, other: &GridCell) -> bool {
        let a_right = self.column + self.column_span;
        let b_right = other.column + other.column_span;
        let a_bottom = self.row + self.row_span;
        let b_bottom = other.row + other.row_span;
        self.column < b_right
            && other.column < a_right
            && self.row < b_bottom
            && other.row < a_bottom
    }
}

/// Find the first free cell for a widget of `cols` x `rows` on a `width`-column grid.
pub fn find_free_cell(occupied: &[GridCell], width: u32, cols: u32, rows: u32) -> GridCell {
    for row in 0..1024 {
        for column in 0..width.saturating_sub(cols - 1).max(1) {
            let candidate = GridCell {
                column,
                row,
                column_span: cols,
                row_span: rows,
            };
            if !occupied.iter().any(|c| c.overlaps(&candidate)) {
                return candidate;
            }
        }
    }
    GridCell {
        column: 0,
        row: 0,
        column_span: cols,
        row_span: rows,
    }
}

/// Convert a pixel size to a grid span, rounded up.
pub fn span_for(size: (f32, f32), cell: (f32, f32), min: (f32, f32)) -> (u32, u32) {
    let w = (size.0.max(min.0) / cell.0).ceil().max(1.0) as u32;
    let h = (size.1.max(min.1) / cell.1).ceil().max(1.0) as u32;
    (w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap_detection_is_inclusive_of_edges() {
        let a = GridCell {
            column: 0,
            row: 0,
            column_span: 2,
            row_span: 2,
        };
        let b = GridCell {
            column: 2,
            row: 0,
            column_span: 2,
            row_span: 2,
        };
        let c = GridCell {
            column: 1,
            row: 1,
            column_span: 2,
            row_span: 2,
        };
        assert!(!a.overlaps(&b), "adjacent cells do not overlap");
        assert!(a.overlaps(&c));
    }

    #[test]
    fn free_cell_avoids_occupied_space() {
        let occupied = vec![
            GridCell {
                column: 0,
                row: 0,
                column_span: 2,
                row_span: 2,
            },
            GridCell {
                column: 2,
                row: 0,
                column_span: 2,
                row_span: 2,
            },
        ];
        let cell = find_free_cell(&occupied, 4, 2, 2);
        assert_eq!((cell.column, cell.row), (0, 2));
    }

    #[test]
    fn span_rounds_up_and_respects_minimum() {
        assert_eq!(span_for((100.0, 50.0), (80.0, 40.0), (80.0, 40.0)), (2, 2));
        assert_eq!(span_for((10.0, 10.0), (80.0, 40.0), (80.0, 40.0)), (1, 1));
    }
}
