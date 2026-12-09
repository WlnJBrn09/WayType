//! Table structure edits (rows, columns, merge, sort, distribute, pin).

use crate::actions::Action;
use crate::app::App;
use crate::editor::EditKind;
use crate::model::*;

fn new_cell_like(c: &Cell) -> Cell {
    Cell { bg: c.bg, v_align: c.v_align, ..Cell::default() }
}

/// A merged area: (row, col, row span, col span) of its top-left cell.
type Region = (usize, usize, usize, usize);

/// The merged areas of a table, clamped to its size.
pub fn regions(tb: &Table) -> Vec<Region> {
    let (nr, nc) = (tb.rows.len(), tb.ncols());
    let mut v = Vec::new();
    for (r, row) in tb.rows.iter().enumerate() {
        for (c, cell) in row.cells.iter().enumerate() {
            if cell.covered {
                continue;
            }
            let rs = (cell.row_span.max(1) as usize).min(nr - r);
            let cs = (cell.col_span.max(1) as usize).min(nc.saturating_sub(c).max(1));
            if rs > 1 || cs > 1 {
                v.push((r, c, rs, cs));
            }
        }
    }
    v
}

/// Rebuild every cell's span/covered flags from a list of merged areas. A cell that
/// stops being covered keeps (empty) content; one that becomes covered is emptied into
/// the area's top-left cell.
pub fn set_regions(tb: &mut Table, regs: &[Region]) {
    let (nr, nc) = (tb.rows.len(), tb.ncols());
    for row in &mut tb.rows {
        for cell in &mut row.cells {
            cell.covered = false;
            cell.row_span = 1;
            cell.col_span = 1;
        }
    }
    for &(r, c, rs, cs) in regs {
        if r >= nr || c >= nc {
            continue;
        }
        let rs = rs.min(nr - r).max(1);
        let cs = cs.min(nc - c).max(1);
        if rs == 1 && cs == 1 {
            continue;
        }
        let mut moved = Vec::new();
        for rr in r..r + rs {
            for cc in c..c + cs {
                if (rr, cc) == (r, c) {
                    continue;
                }
                let Some(cell) = tb.rows[rr].cells.get_mut(cc) else { continue };
                let nonempty = cell.blocks.iter().any(|bl| bl.as_para().map(|p| !p.is_empty()).unwrap_or(true));
                if nonempty {
                    moved.append(&mut cell.blocks);
                }
                cell.blocks = vec![Block::Para(Paragraph::new(StyleId::Normal))];
                cell.covered = true;
            }
        }
        let top = &mut tb.rows[r].cells[c];
        top.blocks.extend(moved);
        top.row_span = rs as u16;
        top.col_span = cs as u16;
    }
}

/// Shift merged areas for `n` rows (or columns) inserted before index `at`; an area
/// the insertion falls inside grows.
fn regions_insert(regs: &mut [Region], at: usize, n: usize, rows: bool) {
    for g in regs.iter_mut() {
        let (start, span) = if rows { (&mut g.0, &mut g.2) } else { (&mut g.1, &mut g.3) };
        if *start >= at {
            *start += n;
        } else if at < *start + *span {
            *span += n;
        }
    }
}

/// Adjust merged areas for rows (or columns) `a..=b` deleted.
fn regions_delete(regs: &mut Vec<Region>, a: usize, b: usize, rows: bool) {
    let n = b - a + 1;
    for g in regs.iter_mut() {
        let (start, span) = if rows { (&mut g.0, &mut g.2) } else { (&mut g.1, &mut g.3) };
        let end = *start + *span; // exclusive
        let overlap = end.min(b + 1).saturating_sub((*start).max(a));
        *span -= overlap;
        *start = if *start < a {
            *start
        } else if *start > b {
            *start - n
        } else {
            a
        };
    }
    regs.retain(|g| g.2 > 0 && g.3 > 0);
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
    if ed.readonly() {
        return;
    }
    // row heights as laid out (for Distribute rows)
    let ed_rows: Option<Vec<f32>> = ed.layout.tables.iter().filter(|pt| pt.story == story && pt.block == b).fold(None, |acc: Option<Vec<f32>>, pt| {
        let mut v = acc.unwrap_or_default();
        for &(ri, _, h) in &pt.rows {
            if v.len() <= ri {
                v.resize(ri + 1, 0.0);
            }
            v[ri] = v[ri].max(h);
        }
        Some(v)
    });
    ed.begin(EditKind::Other, t);
    let mut caret: Option<Pos> = None;
    let mut delete_table = false;
    {
        let Some(tb) = ed.table_mut(story, b) else { return };
        let ncols = tb.ncols();
        match a {
            Action::RowAbove | Action::RowBelow => {
                // insert outside the merged area the caret is in
                let mut regs = regions(tb);
                let area = regs.iter().find(|g| g.0 == r && g.1 == c).copied();
                let (top, bottom) = area.map(|g| (r0.min(g.0), r1.max(g.0 + g.2 - 1))).unwrap_or((r0, r1));
                let at = if a == Action::RowAbove { top } else { bottom + 1 };
                let tmpl = &tb.rows[r.min(tb.rows.len() - 1)];
                let row = TableRow { cells: tmpl.cells.iter().map(new_cell_like).collect(), min_height: tmpl.min_height };
                tb.rows.insert(at, row);
                regions_insert(&mut regs, at, 1, true);
                set_regions(tb, &regs);
                if at < tb.pinned_header_rows as usize {
                    tb.pinned_header_rows += 1;
                }
                let cc = (0..=c).rev().find(|cc| !tb.rows[at].cells[*cc].covered).unwrap_or(0);
                caret = Some(Pos { story, p: PIdx::in_cell(b, at, cc, 0), off: 0 });
            }
            Action::ColLeft | Action::ColRight => {
                let mut regs = regions(tb);
                let area = regs.iter().find(|g| g.0 == r && g.1 == c).copied();
                let (left, right) = area.map(|g| (c0.min(g.1), c1.max(g.1 + g.3 - 1))).unwrap_or((c0, c1));
                let at = if a == Action::ColLeft { left } else { right + 1 };
                let total = tb.width();
                for row in &mut tb.rows {
                    let src = row.cells[c.min(row.cells.len() - 1)].clone();
                    row.cells.insert(at.min(row.cells.len()), new_cell_like(&src));
                }
                regions_insert(&mut regs, at, 1, false);
                // regions are rebuilt once the column widths match the cells again
                tb.col_widths.insert(at, total / (ncols + 1) as f32);
                // keep the table width: scale all columns
                let sum: f32 = tb.col_widths.iter().sum();
                for w in &mut tb.col_widths {
                    *w *= total / sum;
                }
                set_regions(tb, &regs);
                let rr = (0..=r).rev().find(|rr| !tb.rows[*rr].cells[at].covered).unwrap_or(0);
                caret = Some(Pos { story, p: PIdx::in_cell(b, rr, at, 0), off: 0 });
            }
            Action::DeleteRow => {
                if r1 - r0 + 1 >= tb.rows.len() {
                    delete_table = true;
                } else {
                    let mut regs = regions(tb);
                    tb.rows.drain(r0..=r1);
                    regions_delete(&mut regs, r0, r1, true);
                    set_regions(tb, &regs);
                    // header rows that were deleted are no longer pinned
                    let ph = tb.pinned_header_rows as usize;
                    let gone = (r1 + 1).min(ph).saturating_sub(r0.min(ph));
                    tb.pinned_header_rows = (ph - gone).min(tb.rows.len()) as u16;
                    let nr = r0.min(tb.rows.len() - 1);
                    let cc = (0..=c.min(ncols - 1)).rev().find(|cc| !tb.rows[nr].cells[*cc].covered).unwrap_or(0);
                    let nr = (0..=nr).rev().find(|rr| !tb.rows[*rr].cells[cc].covered).unwrap_or(0);
                    caret = Some(Pos { story, p: PIdx::in_cell(b, nr, cc, 0), off: 0 });
                }
            }
            Action::DeleteCol => {
                if c1 - c0 + 1 >= ncols {
                    delete_table = true;
                } else {
                    let total = tb.width();
                    let mut regs = regions(tb);
                    for row in &mut tb.rows {
                        let hi = (c1 + 1).min(row.cells.len());
                        if c0 < hi {
                            row.cells.drain(c0..hi);
                        }
                    }
                    tb.col_widths.drain(c0..=c1);
                    let sum: f32 = tb.col_widths.iter().sum();
                    for w in &mut tb.col_widths {
                        *w *= total / sum;
                    }
                    regions_delete(&mut regs, c0, c1, false);
                    set_regions(tb, &regs);
                    let cc = c0.min(tb.ncols() - 1);
                    let rr = (0..=r).rev().find(|rr| !tb.rows[*rr].cells[cc].covered).unwrap_or(0);
                    let cc = (0..=cc).rev().find(|cc| !tb.rows[rr].cells[*cc].covered).unwrap_or(0);
                    caret = Some(Pos { story, p: PIdx::in_cell(b, rr, cc, 0), off: 0 });
                }
            }
            Action::DeleteTable => delete_table = true,
            Action::MergeCells => {
                // grow the rectangle until it contains every merged area it touches
                let mut regs = regions(tb);
                let (mut r0, mut c0, mut r1, mut c1) = (r0, c0, r1.min(tb.rows.len() - 1), c1.min(ncols - 1));
                loop {
                    let mut grew = false;
                    for g in &regs {
                        let (gr1, gc1) = (g.0 + g.2 - 1, g.1 + g.3 - 1);
                        let touches = g.0 <= r1 && gr1 >= r0 && g.1 <= c1 && gc1 >= c0;
                        if touches && (g.0 < r0 || g.1 < c0 || gr1 > r1 || gc1 > c1) {
                            (r0, c0, r1, c1) = (r0.min(g.0), c0.min(g.1), r1.max(gr1), c1.max(gc1));
                            grew = true;
                        }
                    }
                    if !grew {
                        break;
                    }
                }
                regs.retain(|g| !(g.0 >= r0 && g.0 <= r1 && g.1 >= c0 && g.1 <= c1));
                regs.push((r0, c0, r1 - r0 + 1, c1 - c0 + 1));
                set_regions(tb, &regs);
                caret = Some(Pos { story, p: PIdx::in_cell(b, r0, c0, 0), off: 0 });
            }
            Action::UnmergeCells => {
                let mut regs = regions(tb);
                regs.retain(|g| !(r >= g.0 && r < g.0 + g.2 && c >= g.1 && c < g.1 + g.3));
                set_regions(tb, &regs);
            }
            Action::DistributeRows => {
                // every row as tall as the tallest one (as laid out, content included)
                let laid = ed_rows.unwrap_or_default();
                let h = tb.rows.iter().enumerate().map(|(i, r)| r.min_height.max(laid.get(i).copied().unwrap_or(0.0))).fold(0.0, f32::max);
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
                let head = (tb.pinned_header_rows as usize).min(tb.rows.len());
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

#[cfg(test)]
mod tests {
    use super::*;

    fn merged(tb: &Table) -> Vec<Region> {
        regions(tb)
    }

    #[test]
    fn delete_row_keeps_other_merges() {
        let mut tb = Table::new(4, 3, 300.0);
        set_regions(&mut tb, &[(0, 0, 1, 2), (1, 2, 3, 1)]);
        let mut regs = regions(&tb);
        tb.rows.drain(2..=2);
        regions_delete(&mut regs, 2, 2, true);
        set_regions(&mut tb, &regs);
        assert_eq!(merged(&tb), vec![(0, 0, 1, 2), (1, 2, 2, 1)]);
        assert!(tb.rows[2].cells[2].covered);
        assert!(!tb.rows[2].cells[0].covered);
    }

    #[test]
    fn insert_inside_vertical_merge_grows_it() {
        let mut tb = Table::new(3, 2, 200.0);
        set_regions(&mut tb, &[(0, 0, 3, 1)]);
        let mut regs = regions(&tb);
        regions_insert(&mut regs, 1, 1, true);
        tb.rows.insert(1, TableRow { cells: vec![Cell::default(), Cell::default()], min_height: 0.0 });
        set_regions(&mut tb, &regs);
        assert_eq!(merged(&tb), vec![(0, 0, 4, 1)]);
        assert!(tb.rows[1].cells[0].covered);
    }

    #[test]
    fn delete_origin_column() {
        let mut regs = vec![(0, 1, 1, 3)];
        regions_delete(&mut regs, 1, 1, false);
        assert_eq!(regs, vec![(0, 1, 1, 2)]);
        let mut regs = vec![(0, 1, 1, 2)];
        regions_delete(&mut regs, 0, 2, false);
        assert!(regs.is_empty());
    }
}
