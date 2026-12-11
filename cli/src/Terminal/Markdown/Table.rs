use crate::Present::{Dim, Row, Width, Wrap};
use pulldown_cmark::Alignment;
use std::mem;

pub(super) struct Grid {
    Alignment: Vec<Alignment>,
    Widths: Vec<usize>,
    Cells: Vec<Row>,
    Rows: Vec<Vec<Row>>,
}
impl Grid {
    pub(super) fn New(Alignment: Vec<Alignment>) -> Self {
        Self {
            Widths: vec![0; Alignment.len()],
            Alignment,
            Cells: Vec::new(),
            Rows: Vec::new(),
        }
    }
    pub(super) fn Cell(&mut self, Cell: Row) {
        // Limit generated padding when one cell contains a very long literal.
        let Index = self.Cells.len();
        self.Widths[Index] = self.Widths[Index].max(Width(&Cell).min(48));
        self.Cells.push(Cell);
    }
    pub(super) fn EndRow(&mut self) {
        self.Rows.push(mem::take(&mut self.Cells));
    }
    pub(super) fn Rows(self) -> impl Iterator<Item = Row> {
        self.Rows.into_iter().flat_map(move |Cells| {
            let Columns: Vec<_> = Cells
                .into_iter()
                .zip(&self.Widths)
                .map(|(Cell, &Limit)| Wrap(&Cell, Limit))
                .collect();
            let Height = Columns
                .iter()
                .map(Vec::len)
                .max()
                .expect("table has columns");
            let mut Lines = Vec::with_capacity(Height);
            for Index in 0..Height {
                let mut Line = Vec::new();
                for (Column, Rows) in Columns.iter().enumerate() {
                    if Column != 0 {
                        Line.push(Dim(" │ "));
                    }
                    let Cell = Rows.get(Index).map_or(&[][..], Vec::as_slice);
                    let Padding = self.Widths[Column].saturating_sub(Width(Cell));
                    let Before = match self.Alignment[Column] {
                        Alignment::Right => Padding,
                        Alignment::Center => Padding / 2,
                        _ => 0,
                    };
                    if Before > 0 {
                        Line.push(Dim(" ".repeat(Before)));
                    }
                    Line.extend_from_slice(Cell);
                    if Column + 1 < Columns.len() && Before < Padding {
                        Line.push(Dim(" ".repeat(Padding - Before)));
                    }
                }
                Lines.push(Line);
            }
            Lines
        })
    }
}
