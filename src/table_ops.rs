//! Table structure edits (rows, columns, merge, sort, distribute, pin).

use crate::actions::Action;
use crate::app::App;
use crate::editor::EditKind;
use crate::model::*;

fn new_cell_like(c: &Cell) -> Cell {
    Cell { bg: c.bg, v_align: c.v_align, ..Cell::default() }
}

pub fn run(app: &mut App, a: Action, t: f64) {
    let ed = &mut app.ed;
    let Some((b, r, c)) = ed.cur_cell() else { return };
    let story = ed.sel.head.story;
    // selection range of cells
    let (r0, c0, r1, c1) = {
        let (s, e) = ed.sel.ordered();
        match (s.p.cell, e.p.cell) {
            (Some((ra, ca, _)), Some((rb, cb, _))) if s.p.block == e.p.block => (ra.min(rb) as usize, ca.min(cb) as usize, ra.max(rb) as usize, ca.max(cb) as usize),
            _ => (r, c, r, c),
        }
    };
    ed.begin(EditKind::Other, t);
    let mut caret: Option<Pos> = None;
    let mut delete_table = false;
    {
        let Some(tb) = ed.table_mut(story, b) else { return };
        let ncols = tb.ncols();
        match a {
            Action::RowAbove | Action::RowBelow => {
                let at = if a == Action::RowAbove { r0 } else { r1 + 1 };
                let tmpl = &tb.rows[r.min(tb.rows.len() - 1)];
                let row = TableRow { cells: tmpl.cells.iter().map(new_cell_like).collect(), min_height: tmpl.min_height };
                tb.rows.insert(at, row);
                caret = Some(Pos { story, p: PIdx::in_cell(b, at, c, 0), off: 0 });
            }
            Action::ColLeft | Action::ColRight => {
                let at = if a == Action::ColLeft { c0 } else { c1 + 1 };
                let total = tb.width();
                for row in &mut tb.rows {
                    let src = row.cells[c.min(row.cells.len() - 1)].clone();
                    row.cells.insert(at, new_cell_like(&src));
                }
                tb.col_widths.insert(at, total / (ncols + 1) as f32);
                // keep the table width: scale all columns
                let sum: f32 = tb.col_widths.iter().sum();
                for w in &mut tb.col_widths {
                    *w *= total / sum;
                }
                caret = Some(Pos { story, p: PIdx::in_cell(b, r, at, 0), off: 0 });
            }
            Action::DeleteRow => {
                if r1 - r0 + 1 >= tb.rows.len() {
                    delete_table = true;
                } else {
                    tb.rows.drain(r0..=r1);
                    let nr = r0.min(tb.rows.len() - 1);
                    for row in &mut tb.rows {
                        for cell in &mut row.cells {
                            cell.covered = false;
                            cell.row_span = 1;
                        }
                    }
                    caret = Some(Pos { story, p: PIdx::in_cell(b, nr, c.min(ncols - 1), 0), off: 0 });
                }
            }
            Action::DeleteCol => {
                if c1 - c0 + 1 >= ncols {
                    delete_table = true;
                } else {
                    let total = tb.width();
                    for row in &mut tb.rows {
                        row.cells.drain(c0..=c1);
                        for cell in &mut row.cells {
                            cell.covered = false;
                            cell.col_span = 1;
                        }
                    }
                    tb.col_widths.drain(c0..=c1);
                    let sum: f32 = tb.col_widths.iter().sum();
                    for w in &mut tb.col_widths {
                        *w *= total / sum;
                    }
                    caret = Some(Pos { story, p: PIdx::in_cell(b, r, c0.min(tb.ncols() - 1), 0), off: 0 });
                }
            }
            Action::DeleteTable => delete_table = true,
            Action::MergeCells => {
                let mut blocks = Vec::new();
                for rr in r0..=r1 {
                    for cc in c0..=c1 {
                        let cell = &mut tb.rows[rr][cc];
                        let nonempty = cell.blocks.iter().any(|bl| bl.as_para().map(|p| !p.is_empty()).unwrap_or(true));
                        if (rr, cc) != (r0, c0) {
                            if nonempty {
                                blocks.append(&mut cell.blocks);
                            }
                            cell.blocks = vec![Block::Para(Paragraph::new(StyleId::Normal))];
                            cell.covered = true;
                        }
                    }
                }
                let top = &mut tb.rows[r0][c0];
                top.blocks.extend(blocks);
                top.col_span = (c1 - c0 + 1) as u16;
                top.row_span = (r1 - r0 + 1) as u16;
                caret = Some(Pos { story, p: PIdx::in_cell(b, r0, c0, 0), off: 0 });
            }
            Action::UnmergeCells => {
                let cell = &mut tb.rows[r][c];
                let (cs, rs) = (cell.col_span as usize, cell.row_span as usize);
                cell.col_span = 1;
                cell.row_span = 1;
                for rr in r..(r + rs).min(tb.rows.len()) {
                    for cc in c..(c + cs).min(ncols) {
                        tb.rows[rr][cc].covered = false;
                    }
                }
            }
            Action::DistributeRows => {
                let h = tb.rows.iter().map(|r| r.min_height).fold(0.0, f32::max);
                for row in &mut tb.rows {
                    row.min_height = h;
                }
            }
            Action::DistributeCols => {
                let w = tb.width() / ncols as f32;
                for cw in &mut tb.col_widths {
                    *cw = w;
                }
            }
            Action::SortAsc | Action::SortDesc => {
                let head = tb.pinned_header_rows as usize;
                if tb.rows.iter().all(|r| r.cells.iter().all(|c| !c.covered && c.col_span == 1 && c.row_span == 1)) {
                    let mut body: Vec<TableRow> = tb.rows.drain(head..).collect();
                    body.sort_by(|x, y| {
                        let a = x.cells[c].plain_text().to_lowercase();
                        let bb = y.cells[c].plain_text().to_lowercase();
                        let ord = match (a.trim().parse::<f64>(), bb.trim().parse::<f64>()) {
                            (Ok(na), Ok(nb)) => na.partial_cmp(&nb).unwrap_or(std::cmp::Ordering::Equal),
                            _ => a.cmp(&bb),
                        };
                        if a.is_empty() != bb.is_empty() {
                            return if a.is_empty() { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Less };
                        }
                        ord
                    });
                    if a == Action::SortDesc {
                        // keep empty rows last
                        let (mut full, empty): (Vec<_>, Vec<_>) = body.into_iter().partition(|r| !r.cells[c].plain_text().is_empty());
                        full.reverse();
                        body = full.into_iter().chain(empty).collect();
                    }
                    tb.rows.extend(body);
                }
            }
            Action::PinHeader => {
                tb.pinned_header_rows = if tb.pinned_header_rows > 0 { 0 } else { (r + 1) as u16 };
            }
            _ => {}
        }
    }
    if delete_table {
        if let Some(blocks) = ed.blocks_mut(story) {
            blocks.remove(b);
            if blocks.is_empty() || b >= blocks.len() || !matches!(blocks.get(b), Some(Block::Para(_))) {
                blocks.insert(b.min(blocks.len()), Block::Para(Paragraph::new(StyleId::Normal)));
            }
        }
        caret = Some(Pos { story, p: PIdx::top(b), off: 0 });
    }
    ed.changed();
    if let Some(p) = caret {
        ed.set_caret(p);
    }
}

impl std::ops::Index<usize> for TableRow {
    type Output = Cell;
    fn index(&self, i: usize) -> &Cell {
        &self.cells[i]
    }
}
impl std::ops::IndexMut<usize> for TableRow {
    fn index_mut(&mut self, i: usize) -> &mut Cell {
        &mut self.cells[i]
    }
}

/// Table operations available from the cell context menu (Docs order).
pub const CELL_MENU: &[Action] = &[
    Action::RowAbove,
    Action::RowBelow,
    Action::ColLeft,
    Action::ColRight,
    Action::DeleteRow,
    Action::DeleteCol,
    Action::DeleteTable,
    Action::DistributeRows,
    Action::DistributeCols,
    Action::MergeCells,
    Action::UnmergeCells,
    Action::SortAsc,
    Action::SortDesc,
    Action::PinHeader,
    Action::TableProperties,
];
