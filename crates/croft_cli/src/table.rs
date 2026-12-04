//! Tables printed as lined-up columns under a bold header row, as `cargo`
//! and `docker ps` print them, with no borders.

use crate::style::Style;

/// The space between two columns.
const GAP: &str = "   ";

/// Which side of its column a cell sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    /// For numbers, so their digits line up.
    Right,
}

/// A table: a header row and rows of cells, one per column.
pub struct Table {
    columns: Vec<(String, Align)>,
    rows: Vec<Vec<String>>,
}

impl Table {
    /// A table with these column headers, each with how its cells line up.
    pub fn new(columns: &[(&str, Align)]) -> Table {
        Table {
            columns: (columns.iter())
                .map(|(header, align)| (header.to_string(), *align))
                .collect(),
            rows: Vec::new(),
        }
    }

    /// Adds a row. A row with fewer cells than columns leaves the rest empty.
    pub fn row(&mut self, cells: Vec<String>) {
        self.rows.push(cells);
    }

    /// The table as lines of text, the header in bold, each ending in a
    /// line break.
    pub fn render(&self, style: Style) -> String {
        let widths: Vec<usize> = (self.columns.iter().enumerate())
            .map(|(index, (header, _))| {
                let cells = self.rows.iter().filter_map(|row| row.get(index));

                (cells.map(|cell| cell.chars().count()))
                    .chain([header.chars().count()])
                    .max()
                    .unwrap_or(0)
            })
            .collect();

        let headers: Vec<&str> = self
            .columns
            .iter()
            .map(|(header, _)| header.as_str())
            .collect();
        let mut out = style.bold(&self.line(&headers, &widths));
        out.push('\n');

        for row in &self.rows {
            let cells: Vec<&str> = (0..self.columns.len())
                .map(|index| row.get(index).map_or("", String::as_str))
                .collect();

            out.push_str(&self.line(&cells, &widths));
            out.push('\n');
        }

        out
    }

    /// One row's cells padded to their columns' widths, without trailing
    /// spaces.
    fn line(&self, cells: &[&str], widths: &[usize]) -> String {
        let padded: Vec<String> = (cells.iter().zip(widths).zip(&self.columns))
            .map(|((cell, width), (_, align))| match align {
                Align::Left => format!("{cell:<width$}"),
                Align::Right => format!("{cell:>width$}"),
            })
            .collect();

        padded.join(GAP).trim_end().to_string()
    }
}

/// Tests for laying out tables.
#[cfg(test)]
mod tests {
    use super::{Align, Table};
    use crate::style::Style;

    /// Each column is as wide as its widest cell, numbers sit on the right,
    /// and no line ends in spaces.
    #[test]
    fn lines_up_columns_and_numbers() {
        let mut table = Table::new(&[
            ("Types", Align::Left),
            ("Bytes", Align::Right),
            ("Note", Align::Left),
        ]);
        table.row(vec!["Shop.Shelf".to_string(), "1200".to_string()]);
        table.row(vec![
            "Shop.Till".to_string(),
            "8".to_string(),
            "small".to_string(),
        ]);

        assert_eq!(
            table.render(Style::plain()),
            "Types        Bytes   Note\nShop.Shelf    1200\nShop.Till        8   small\n"
        );
    }
}
