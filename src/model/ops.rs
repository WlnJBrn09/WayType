//! Primitive editing operations on the model.

use super::*;

/// Ensure a run boundary at `off` and return the index of the run starting there.
pub fn split_runs_at(p: &mut Paragraph, off: usize) -> usize {
    let mut acc = 0;
    let mut i = 0;
    while i < p.runs.len() {
        let l = p.runs[i].len();
        if off == acc {
            return i;
        }
        if off < acc + l {
            let inner = off - acc;
            let r = &mut p.runs[i];
            let byte = r.text.char_indices().nth(inner).map(|(b, _)| b).unwrap_or(r.text.len());
            let tail = r.text.split_off(byte);
            let mut nr = r.clone();
            nr.text = tail;
            p.runs.insert(i + 1, nr);
            return i + 1;
        }
        acc += l;
        i += 1;
    }
    p.runs.len()
}

pub fn para_insert_runs(p: &mut Paragraph, off: usize, runs: Vec<Run>) -> usize {
    let n: usize = runs.iter().map(|r| r.len()).sum();
    let i = split_runs_at(p, off);
    for (k, r) in runs.into_iter().enumerate() {
        p.runs.insert(i + k, r);
    }
    p.normalize();
    off + n
}

pub fn para_delete(p: &mut Paragraph, a: usize, b: usize) {
    if b <= a {
        return;
    }
    let i = split_runs_at(p, a);
    let j = split_runs_at(p, b);
    if p.is_empty() || i >= j {
        p.normalize();
        return;
    }
    // Remember the formatting of the first deleted run so typing continues with it.
    if a == 0 && j >= p.runs.len() {
        if let Some(r) = p.runs.get(i) {
            if r.inline.is_none() {
                p.mark = r.props.clone();
            }
        }
    }
    p.runs.drain(i..j);
    p.normalize();
}

/// Copy of the runs in [a,b).
pub fn para_slice(p: &Paragraph, a: usize, b: usize) -> Vec<Run> {
    let mut q = p.clone();
    let i = split_runs_at(&mut q, a);
    let j = split_runs_at(&mut q, b);
    q.runs[i..j].to_vec()
}

/// Apply a function to char props in [a,b) of a paragraph.
pub fn para_apply_char(p: &mut Paragraph, a: usize, b: usize, f: &dyn Fn(&mut Run)) {
    if b <= a {
        return;
    }
    let i = split_runs_at(p, a);
    let j = split_runs_at(p, b);
    for r in &mut p.runs[i..j] {
        f(r);
    }
    p.normalize();
}

/// Identity of the block list holding `p`: `None` for the top level of the story,
/// or the table cell. Two positions with equal containers can be merged.
fn container(p: PIdx) -> Option<(u32, u16, u16)> {
    p.cell.map(|(r, c, _)| (p.block, r, c))
}

/// The block vector containing paragraph `p` and the index inside it.
pub fn container_mut(blocks: &mut [Block], p: PIdx) -> Option<(&mut Vec<Block>, usize)> {
    match p.cell {
        None => None,
        Some((r, c, bi)) => match blocks.get_mut(p.block as usize)? {
            Block::Table(t) => {
                let cell = t.rows.get_mut(r as usize)?.cells.get_mut(c as usize)?;
                Some((&mut cell.blocks, bi as usize))
            }
            _ => None,
        },
    }
}

fn with_container<R>(blocks: &mut Vec<Block>, p: PIdx, f: impl FnOnce(&mut Vec<Block>, usize) -> R) -> Option<R> {
    match p.cell {
        None => Some(f(blocks, p.block as usize)),
        Some(_) => {
            let (v, i) = container_mut(blocks, p)?;
            Some(f(v, i))
        }
    }
}

fn make_pidx(template: PIdx, idx: usize) -> PIdx {
    match template.cell {
        None => PIdx::top(idx),
        Some((r, c, _)) => PIdx { block: template.block, cell: Some((r, c, idx as u32)) },
    }
}

/// Delete everything between two positions in the same story. Returns the caret position.
pub fn delete_range(blocks: &mut Vec<Block>, start: Pos, end: Pos) -> Pos {
    if start.p == end.p {
        if let Some(p) = para_in_mut(blocks, start.p) {
            para_delete(p, start.off, end.off);
        }
        return start;
    }
    let all = paras_between(blocks, start.p, end.p);
    for pi in &all {
        if let Some(p) = para_in_mut(blocks, *pi) {
            let a = if *pi == start.p { start.off } else { 0 };
            let b = if *pi == end.p { end.off } else { p.len() };
            para_delete(p, a, b);
        }
    }
    let cs = container(start.p);
    let ce = container(end.p);
    if cs == ce {
        let si = match start.p.cell {
            None => start.p.block as usize,
            Some((_, _, b)) => b as usize,
        };
        let ei = match end.p.cell {
            None => end.p.block as usize,
            Some((_, _, b)) => b as usize,
        };
        with_container(blocks, start.p, |v, _| {
            if ei > si + 1 {
                v.drain(si + 1..ei);
            }
            // merge end paragraph into start
            if si + 1 < v.len() {
                if let (Block::Para(_), Block::Para(_)) = (&v[si], &v[si + 1]) {
                    if let Block::Para(endp) = v.remove(si + 1) {
                        if let Block::Para(sp) = &mut v[si] {
                            let off = sp.len();
                            para_insert_runs(sp, off, endp.runs);
                        }
                    }
                }
            }
        });
    } else if start.p.block != end.p.block {
        let sb = start.p.block as usize;
        let eb = end.p.block as usize;
        if eb > sb + 1 {
            blocks.drain(sb + 1..eb);
        }
        // start top-level paragraph + end top-level paragraph handled above (same container);
        // here at least one side is a table: merge if the end is a top-level paragraph following
        // the start paragraph directly.
        if start.p.cell.is_none() && end.p.cell.is_none() {
            // unreachable (same container) but kept for clarity
        }
    }
    start
}

/// Collect a copy of the content between two positions.
pub fn slice(blocks: &[Block], start: Pos, end: Pos) -> Vec<Block> {
    if start.p == end.p {
        if let Some(p) = para_in(blocks, start.p) {
            let mut q = p.clone();
            q.runs = para_slice(p, start.off, end.off);
            q.id = new_id();
            return vec![Block::Para(q)];
        }
        return vec![];
    }
    let mut out = Vec::new();
    let sb = start.p.block as usize;
    let eb = end.p.block as usize;
    for bi in sb..=eb.min(blocks.len().saturating_sub(1)) {
        match &blocks[bi] {
            Block::Para(p) => {
                let a = if bi == sb && start.p.cell.is_none() { start.off } else { 0 };
                let b = if bi == eb && end.p.cell.is_none() { end.off } else { p.len() };
                let mut q = p.clone();
                q.runs = para_slice(p, a, b);
                q.id = new_id();
                out.push(Block::Para(q));
            }
            Block::Table(t) => {
                let inside_start = bi == sb && start.p.cell.is_some();
                let inside_end = bi == eb && end.p.cell.is_some();
                if !inside_start && !inside_end {
                    out.push(Block::Table(t.clone()));
                } else {
                    for pi in paras_between(blocks, start.p, end.p) {
                        if pi.block as usize != bi {
                            continue;
                        }
                        if let Some(p) = para_in(blocks, pi) {
                            let a = if pi == start.p { start.off } else { 0 };
                            let b = if pi == end.p { end.off } else { p.len() };
                            let mut q = p.clone();
                            q.runs = para_slice(p, a, b);
                            q.id = new_id();
                            out.push(Block::Para(q));
                        }
                    }
                }
            }
            other => out.push(other.clone()),
        }
    }
    out
}

/// Split the paragraph at `pos`. Returns the start of the new paragraph.
pub fn split_para(blocks: &mut Vec<Block>, pos: Pos) -> Pos {
    let res = with_container(blocks, pos.p, |v, i| {
        let Some(Block::Para(p)) = v.get_mut(i) else { return None };
        let at_end = pos.off >= p.len();
        let k = split_runs_at(p, pos.off);
        let tail: Vec<Run> = p.runs.drain(k..).collect();
        let mut np = Paragraph::new(p.style);
        np.props = p.props.clone();
        np.props.page_break_before = None;
        np.list = p.list.clone().map(|mut l| {
            l.checked = false;
            l
        });
        np.mark = p.runs.last().map(|r| r.props.clone()).unwrap_or_else(|| p.mark.clone());
        if at_end && p.style != StyleId::Normal {
            np.style = StyleId::Normal;
            np.mark = CharProps::default();
        }
        // links must not continue into the next paragraph mark
        np.runs = tail;
        np.normalize();
        p.normalize();
        v.insert(i + 1, Block::Para(np));
        Some(i + 1)
    })
    .flatten();
    match res {
        Some(ni) => Pos { story: pos.story, p: make_pidx(pos.p, ni), off: 0 },
        None => pos,
    }
}

/// Insert a non-paragraph block (table, toc, section break) at the caret.
/// The paragraph is split; returns the position after the inserted block.
pub fn insert_block(blocks: &mut Vec<Block>, pos: Pos, block: Block) -> Pos {
    // Tables can't nest: insert after the containing table.
    let top = pos.p.cell.is_none();
    if !top {
        let bi = pos.p.block as usize + 1;
        blocks.insert(bi, block);
        if !matches!(blocks.get(bi + 1), Some(Block::Para(_))) {
            blocks.insert(bi + 1, Block::Para(Paragraph::new(StyleId::Normal)));
        }
        return Pos { story: pos.story, p: PIdx::top(bi + 1), off: 0 };
    }
    let bi = pos.p.block as usize;
    let empty = blocks.get(bi).and_then(|b| b.as_para()).map(|p| p.is_empty()).unwrap_or(false);
    let insert_at;
    if empty && !matches!(block, Block::SectionBreak(_)) {
        insert_at = bi;
    } else if pos.off == 0 && !matches!(block, Block::SectionBreak(_)) {
        insert_at = bi;
    } else {
        let np = split_para(blocks, pos);
        insert_at = np.p.block as usize;
    }
    blocks.insert(insert_at, block);
    if !matches!(blocks.get(insert_at + 1), Some(Block::Para(_))) {
        blocks.insert(insert_at + 1, Block::Para(Paragraph::new(StyleId::Normal)));
    }
    if empty && insert_at == bi {
        // the empty paragraph is now after the block; keep it as the caret target
    }
    Pos { story: pos.story, p: PIdx::top(insert_at + 1), off: 0 }
}

/// Insert copied blocks at a position. Returns the caret after the insertion.
pub fn insert_fragment(blocks: &mut Vec<Block>, pos: Pos, frag: Vec<Block>) -> Pos {
    if frag.is_empty() {
        return pos;
    }
    let in_cell = pos.p.cell.is_some();
    // Flatten tables if pasting inside a cell.
    let frag: Vec<Block> = if in_cell {
        let mut v = Vec::new();
        for b in frag {
            match b {
                Block::Table(t) => {
                    for r in t.rows {
                        for c in r.cells {
                            v.extend(c.blocks.into_iter().filter(|b| matches!(b, Block::Para(_))));
                        }
                    }
                }
                Block::Para(p) => v.push(Block::Para(p)),
                _ => {}
            }
        }
        v
    } else {
        frag
    };
    if frag.len() == 1 {
        if let Block::Para(fp) = &frag[0] {
            let Some(p) = para_in_mut(blocks, pos.p) else { return pos };
            if p.is_empty() {
                p.style = fp.style;
                p.list = fp.list.clone();
                p.props = fp.props.clone();
            }
            let off = para_insert_runs(p, pos.off, fp.runs.clone());
            return Pos { off, ..pos };
        }
    }
    // Multi-block paste: split, then splice.
    let second = split_para(blocks, pos);
    let mut first_runs = None;
    let mut rest = frag;
    if let Some(Block::Para(_)) = rest.first() {
        if let Block::Para(fp) = rest.remove(0) {
            first_runs = Some(fp);
        }
    }
    let mut last_runs = None;
    if let Some(Block::Para(_)) = rest.last() {
        if let Some(Block::Para(lp)) = rest.pop() {
            last_runs = Some(lp);
        }
    }
    if let Some(fp) = first_runs {
        if let Some(p) = para_in_mut(blocks, pos.p) {
            if p.is_empty() {
                p.style = fp.style;
                p.list = fp.list.clone();
                p.props = fp.props.clone();
            }
            let off = p.len();
            para_insert_runs(p, off, fp.runs);
        }
    }
    let n = rest.len();
    let ins_idx = match second.p.cell {
        None => second.p.block as usize,
        Some((_, _, b)) => b as usize,
    };
    with_container(blocks, second.p, |v, _| {
        for (k, b) in rest.into_iter().enumerate() {
            v.insert(ins_idx + k, b);
        }
    });
    let new_second = make_pidx(second.p, ins_idx + n);
    let mut caret = Pos { story: pos.story, p: new_second, off: 0 };
    if let Some(lp) = last_runs {
        if let Some(p) = para_in_mut(blocks, new_second) {
            let was_empty = p.is_empty();
            let n = lp.runs.iter().map(|r| r.len()).sum();
            para_insert_runs(p, 0, lp.runs);
            if was_empty {
                p.style = lp.style;
                p.list = lp.list.clone();
                p.props = lp.props.clone();
            }
            caret.off = n;
        }
    }
    caret
}

/// Apply a run mutator over a range spanning paragraphs.
pub fn apply_runs(blocks: &mut Vec<Block>, start: Pos, end: Pos, f: &dyn Fn(&mut Run)) {
    for pi in paras_between(blocks, start.p, end.p) {
        if let Some(p) = para_in_mut(blocks, pi) {
            let a = if pi == start.p { start.off } else { 0 };
            let b = if pi == end.p { end.off } else { p.len() };
            para_apply_char(p, a, b, f);
        }
    }
}

pub fn apply_paras(blocks: &mut Vec<Block>, start: Pos, end: Pos, f: &mut dyn FnMut(&mut Paragraph)) {
    for pi in paras_between(blocks, start.p, end.p) {
        if let Some(p) = para_in_mut(blocks, pi) {
            f(p);
        }
    }
}

/// Text between two positions (plain; suggested deletions and objects left out).
pub fn range_text(blocks: &[Block], start: Pos, end: Pos) -> String {
    let mut s = String::new();
    let ps = paras_between(blocks, start.p, end.p);
    for (k, pi) in ps.iter().enumerate() {
        if let Some(p) = para_in(blocks, *pi) {
            let a = if *pi == start.p { start.off } else { 0 };
            let b = if *pi == end.p { end.off } else { p.len() };
            for r in para_slice(p, a, b.max(a)) {
                if r.inline.is_some() || matches!(&r.rev, Some(rv) if rv.kind == RevKind::Delete) {
                    continue;
                }
                s.extend(r.text.chars().filter(|c| *c != OBJ));
            }
            if k + 1 < ps.len() {
                s.push('\n');
            }
        }
    }
    s
}

/// Remove a run-level comment id everywhere.
pub fn strip_comment(blocks: &mut [Block], id: u32) {
    for b in blocks.iter_mut() {
        match b {
            Block::Para(p) => {
                for r in &mut p.runs {
                    r.comments.retain(|c| *c != id);
                }
                p.normalize();
            }
            Block::Table(t) => {
                for r in &mut t.rows {
                    for c in &mut r.cells {
                        strip_comment(&mut c.blocks, id);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Visit every paragraph mutably.
pub fn for_each_para_mut(blocks: &mut [Block], f: &mut dyn FnMut(&mut Paragraph)) {
    for b in blocks.iter_mut() {
        match b {
            Block::Para(p) => f(p),
            Block::Table(t) => {
                for r in &mut t.rows {
                    for c in &mut r.cells {
                        for_each_para_mut(&mut c.blocks, f);
                    }
                }
            }
            _ => {}
        }
    }
}

pub fn for_each_para(blocks: &[Block], f: &mut dyn FnMut(&Paragraph)) {
    for b in blocks.iter() {
        match b {
            Block::Para(p) => f(p),
            Block::Table(t) => {
                for r in &t.rows {
                    for c in &r.cells {
                        for_each_para(&c.blocks, f);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Every paragraph id used anywhere in the document (all tabs and stories).
pub fn doc_para_ids(doc: &Document) -> std::collections::HashSet<u64> {
    let mut ids = std::collections::HashSet::new();
    for t in &doc.tabs {
        t.for_each_story(&mut |b| for_each_para(b, &mut |p| {
            ids.insert(p.id);
        }));
    }
    ids
}

/// Give copied blocks fresh paragraph/table ids where they collide with `taken` (ids of
/// content that was cut keep their id so links to it still work), and point `#heading=`
/// links inside the blocks at the renumbered headings.
pub fn renumber_ids(blocks: &mut [Block], taken: &std::collections::HashSet<u64>) {
    let mut map = std::collections::HashMap::new();
    for b in blocks.iter_mut() {
        if let Block::Table(t) = b {
            t.id = new_id();
        }
    }
    for_each_para_mut(blocks, &mut |p| {
        if taken.contains(&p.id) {
            let n = new_id();
            map.insert(p.id, n);
            p.id = n;
        }
    });
    remap_heading_links(blocks, &map);
}

/// Rewrite `#heading=<old>` links through `map`.
pub fn remap_heading_links(blocks: &mut [Block], map: &std::collections::HashMap<u64, u64>) {
    if map.is_empty() {
        return;
    }
    for_each_para_mut(blocks, &mut |p| {
        for r in &mut p.runs {
            if let Some(l) = &mut r.link {
                if let Some(n) = l.strip_prefix("#heading=").and_then(|s| s.parse::<u64>().ok()).and_then(|id| map.get(&id)) {
                    *l = format!("#heading={n}");
                }
            }
        }
    });
}

/// Footnote ids referenced in `blocks`, in order.
pub fn footnote_refs(blocks: &[Block]) -> Vec<u32> {
    let mut v = Vec::new();
    for_each_para(blocks, &mut |p| {
        for r in &p.runs {
            if let Some(Inline::FootnoteRef(id)) = r.inline.as_deref() {
                v.push(*id);
            }
        }
    });
    v
}

/// Rewrite footnote references through `map`.
pub fn remap_footnotes(blocks: &mut [Block], map: &std::collections::HashMap<u32, u32>) {
    for_each_para_mut(blocks, &mut |p| {
        for r in &mut p.runs {
            if let Some(i) = &mut r.inline {
                if let Inline::FootnoteRef(id) = &mut **i {
                    if let Some(n) = map.get(id) {
                        *id = *n;
                    }
                }
            }
        }
    });
}
