//! Addressing positions inside a document.

use serde::{Deserialize, Serialize};

use super::*;

/// A "story" is an independent flow of blocks: the body, a header/footer or a footnote.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Story {
    Body,
    Header { section: u16, kind: HfKind },
    Footer { section: u16, kind: HfKind },
    Footnote(u32),
}

/// Address of a paragraph within a story.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PIdx {
    pub block: u32,
    /// (row, col, block-inside-cell) for paragraphs inside table cells.
    pub cell: Option<(u16, u16, u32)>,
}

impl PIdx {
    pub fn top(block: usize) -> PIdx {
        PIdx { block: block as u32, cell: None }
    }
    pub fn in_cell(block: usize, r: usize, c: usize, b: usize) -> PIdx {
        PIdx { block: block as u32, cell: Some((r as u16, c as u16, b as u32)) }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Pos {
    pub story: Story,
    pub p: PIdx,
    pub off: usize,
}

impl Pos {
    pub fn new(story: Story, p: PIdx, off: usize) -> Pos {
        Pos { story, p, off }
    }
    pub fn body(block: usize, off: usize) -> Pos {
        Pos { story: Story::Body, p: PIdx::top(block), off }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Selection {
    pub anchor: Pos,
    pub head: Pos,
}

impl Selection {
    pub fn caret(p: Pos) -> Selection {
        Selection { anchor: p, head: p }
    }
    pub fn is_caret(&self) -> bool {
        self.anchor == self.head
    }
    pub fn ordered(&self) -> (Pos, Pos) {
        if self.anchor <= self.head { (self.anchor, self.head) } else { (self.head, self.anchor) }
    }
    pub fn start(&self) -> Pos {
        self.ordered().0
    }
    pub fn end(&self) -> Pos {
        self.ordered().1
    }
}

impl DocTab {
    pub fn story_blocks(&self, s: Story) -> Option<&Vec<Block>> {
        match s {
            Story::Body => Some(&self.blocks),
            Story::Header { section, kind } => {
                let secs = self.sections();
                let sec = secs.get(section as usize)?.1;
                sec.hf(true, kind).map(|h| &h.blocks)
            }
            Story::Footer { section, kind } => {
                let secs = self.sections();
                let sec = secs.get(section as usize)?.1;
                sec.hf(false, kind).map(|h| &h.blocks)
            }
            Story::Footnote(id) => self.footnotes.get(&id),
        }
    }
    pub fn story_blocks_mut(&mut self, s: Story) -> Option<&mut Vec<Block>> {
        match s {
            Story::Body => Some(&mut self.blocks),
            Story::Header { section, kind } => {
                let sec = self.section_mut(section as usize);
                sec.hf_mut(true, kind).as_mut().map(|h| &mut h.blocks)
            }
            Story::Footer { section, kind } => {
                let sec = self.section_mut(section as usize);
                sec.hf_mut(false, kind).as_mut().map(|h| &mut h.blocks)
            }
            Story::Footnote(id) => self.footnotes.get_mut(&id),
        }
    }
    /// Every story of this tab that has content: body, headers/footers of each
    /// section, then footnotes.
    pub fn stories(&self) -> Vec<Story> {
        let mut v = vec![Story::Body];
        for (si, (_, sec)) in self.sections().into_iter().enumerate() {
            for kind in [HfKind::Default, HfKind::First] {
                if sec.hf(true, kind).is_some() {
                    v.push(Story::Header { section: si as u16, kind });
                }
                if sec.hf(false, kind).is_some() {
                    v.push(Story::Footer { section: si as u16, kind });
                }
            }
        }
        v.extend(self.footnotes.keys().map(|id| Story::Footnote(*id)));
        v
    }
    /// Visit the block list of every story (body, headers/footers, footnotes).
    pub fn for_each_story(&self, f: &mut dyn FnMut(&[Block])) {
        for s in self.stories() {
            if let Some(b) = self.story_blocks(s) {
                f(b);
            }
        }
    }
    /// Visit the block list of every story mutably.
    pub fn for_each_story_mut(&mut self, f: &mut dyn FnMut(&mut Vec<Block>)) {
        for s in self.stories() {
            if let Some(b) = self.story_blocks_mut(s) {
                f(b);
            }
        }
    }
    pub fn para(&self, s: Story, p: PIdx) -> Option<&Paragraph> {
        para_in(self.story_blocks(s)?, p)
    }
    pub fn para_mut(&mut self, s: Story, p: PIdx) -> Option<&mut Paragraph> {
        para_in_mut(self.story_blocks_mut(s)?, p)
    }
}

pub fn para_in(blocks: &[Block], p: PIdx) -> Option<&Paragraph> {
    let b = blocks.get(p.block as usize)?;
    match (b, p.cell) {
        (Block::Para(para), None) => Some(para),
        (Block::Table(t), Some((r, c, bi))) => {
            t.rows.get(r as usize)?.cells.get(c as usize)?.blocks.get(bi as usize)?.as_para()
        }
        _ => None,
    }
}

pub fn para_in_mut(blocks: &mut [Block], p: PIdx) -> Option<&mut Paragraph> {
    let b = blocks.get_mut(p.block as usize)?;
    match (b, p.cell) {
        (Block::Para(para), None) => Some(para),
        (Block::Table(t), Some((r, c, bi))) => t
            .rows
            .get_mut(r as usize)?
            .cells
            .get_mut(c as usize)?
            .blocks
            .get_mut(bi as usize)?
            .as_para_mut(),
        _ => None,
    }
}

/// Every paragraph address in reading order.
pub fn all_paras(blocks: &[Block]) -> Vec<PIdx> {
    let mut v = Vec::new();
    for (i, b) in blocks.iter().enumerate() {
        match b {
            Block::Para(_) => v.push(PIdx::top(i)),
            Block::Table(t) => {
                for (r, row) in t.rows.iter().enumerate() {
                    for (c, cell) in row.cells.iter().enumerate() {
                        if cell.covered {
                            continue;
                        }
                        for (bi, cb) in cell.blocks.iter().enumerate() {
                            if matches!(cb, Block::Para(_)) {
                                v.push(PIdx::in_cell(i, r, c, bi));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    v
}

pub fn next_para(blocks: &[Block], p: PIdx) -> Option<PIdx> {
    let all = all_paras(blocks);
    let i = all.iter().position(|x| *x == p)?;
    all.get(i + 1).copied()
}

pub fn prev_para(blocks: &[Block], p: PIdx) -> Option<PIdx> {
    let all = all_paras(blocks);
    let i = all.iter().position(|x| *x == p)?;
    if i == 0 { None } else { all.get(i - 1).copied() }
}

pub fn first_para(blocks: &[Block]) -> Option<PIdx> {
    all_paras(blocks).first().copied()
}

pub fn last_para(blocks: &[Block]) -> Option<PIdx> {
    all_paras(blocks).last().copied()
}

/// Paragraph addresses between two positions (inclusive), same story.
pub fn paras_between(blocks: &[Block], a: PIdx, b: PIdx) -> Vec<PIdx> {
    let all = all_paras(blocks);
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    all.into_iter().filter(|p| *p >= a && *p <= b).collect()
}
