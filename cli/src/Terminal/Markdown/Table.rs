use crate::Present::{Row, dim, width, wrap};
use pulldown_cmark::Alignment;
use std::mem;

pub(super) struct Grid {
    alignment: Vec<Alignment>,
    widths: Vec<usize>,
    cells: Vec<Row>,
    rows: Vec<Vec<Row>>,
}
impl Grid {
    pub(super) fn new(alignment: Vec<Alignment>) -> Self {
        Self {
            widths: vec![0; alignment.len()],
            alignment,
            cells: Vec::new(),
            rows: Vec::new(),
        }
    }
    pub(super) fn cell(&mut self, cell: Row) {
        // Limit generated padding when one cell contains a very long literal.
        let index = self.cells.len();
        self.widths[index] = self.widths[index].max(width(&cell).min(48));
        self.cells.push(cell);
    }
    pub(super) fn endRow(&mut self) {
        self.rows.push(mem::take(&mut self.cells));
    }
    pub(super) fn rows(self) -> impl Iterator<Item = Row> {
        self.rows.into_iter().flat_map(move |cells| {
            let columns: Vec<_> = cells
                .into_iter()
                .zip(&self.widths)
                .map(|(cell, &limit)| wrap(&cell, limit))
                .collect();
            let height = columns
                .iter()
                .map(Vec::len)
                .max()
                .expect("table has columns");
            let mut lines = Vec::with_capacity(height);
            for index in 0..height {
                let mut line = Vec::new();
                for (column, rows) in columns.iter().enumerate() {
                    if column != 0 {
                        line.push(dim(" │ "));
                    }
                    let cell = rows.get(index).map_or(&[][..], Vec::as_slice);
                    let padding = self.widths[column].saturating_sub(width(cell));
                    let before = match self.alignment[column] {
                        Alignment::Right => padding,
                        Alignment::Center => padding / 2,
                        _ => 0,
                    };
                    if before > 0 {
                        line.push(dim(" ".repeat(before)));
                    }
                    line.extend_from_slice(cell);
                    if column + 1 < columns.len() && before < padding {
                        line.push(dim(" ".repeat(padding - before)));
                    }
                }
                lines.push(line);
            }
            lines
        })
    }
}
