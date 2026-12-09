//! Document templates (home screen gallery) and Building blocks (Insert menu).

use tiny_skia::{PathBuilder, Pixmap};

use crate::model::*;
use crate::raster::*;

type BlockFn = fn(&mut Document) -> Vec<Block>;
type TemplateFn = fn(&mut Document);

fn p(style: StyleId, text: &str) -> Block {
    Block::Para(Paragraph::with_text(style, text))
}

fn styled(style: StyleId, text: &str, f: impl FnOnce(&mut CharProps), pf: impl FnOnce(&mut ParaProps)) -> Block {
    let mut para = Paragraph::new(style);
    let mut cp = CharProps::default();
    f(&mut cp);
    if !text.is_empty() {
        para.runs.push(Run::text(text, cp.clone()));
    }
    para.mark = cp;
    pf(&mut para.props);
    Block::Para(para)
}

fn rich(style: StyleId, parts: &[(&str, bool)]) -> Block {
    let mut para = Paragraph::new(style);
    for (t, b) in parts {
        para.runs.push(Run::text(*t, CharProps { bold: Some(*b), ..Default::default() }));
    }
    Block::Para(para)
}

fn list(doc: &mut Document, kind: ListKind, items: &[&str]) -> Vec<Block> {
    let id = doc.new_list(kind, 0);
    items
        .iter()
        .map(|t| {
            let mut para = Paragraph::with_text(StyleId::Normal, t);
            para.list = Some(ListItem { list: id, level: 0, checked: false });
            Block::Para(para)
        })
        .collect()
}

fn table(rows: &[&[&str]], header_bg: Option<Rgb>, width: f32) -> Block {
    let ncols = rows.first().map(|r| r.len()).unwrap_or(1);
    let mut t = Table::new(rows.len(), ncols, width);
    t.border_color = Rgb(0xBF, 0xBF, 0xBF);
    for (r, row) in rows.iter().enumerate() {
        for (c, txt) in row.iter().enumerate() {
            let cell = &mut t.rows[r].cells[c];
            let mut para = Paragraph::with_text(StyleId::Normal, txt);
            if r == 0 && header_bg.is_some() {
                for run in &mut para.runs {
                    run.props.bold = Some(true);
                }
                cell.bg = header_bg;
            }
            cell.blocks = vec![Block::Para(para)];
        }
    }
    if header_bg.is_some() {
        t.pinned_header_rows = 1;
    }
    Block::Table(t)
}

pub const BLOCKS: &[(&str, &str, BlockFn)] = &[
    ("Meeting notes", "event_note", block_meeting_notes),
    ("Email draft", "mail", block_email_draft),
    ("Review tracker", "fact_check", block_review_tracker),
    ("Project assets", "inventory_2", block_project_assets),
    ("Content launch tracker", "rocket_launch", block_launch_tracker),
    ("Product roadmap", "map", block_roadmap),
    ("Project assignments", "assignment_ind", block_assignments),
    ("Team directory", "groups", block_directory),
    ("Decision log", "gavel", block_decision_log),
];

fn today() -> String {
    chrono::Local::now().format("%b %-d, %Y").to_string()
}

fn block_meeting_notes(doc: &mut Document) -> Vec<Block> {
    let mut v = vec![
        styled(StyleId::Normal, &format!("{} | Meeting title", today()), |c| { c.size = Some(14.0); c.bold = Some(true); }, |_| {}),
        rich(StyleId::Normal, &[("Attendees: ", true), ("Add names", false)]),
        Block::Para(Paragraph::new(StyleId::Normal)),
        styled(StyleId::H3, "Notes", |_| {}, |_| {}),
    ];
    v.extend(list(doc, ListKind::Bullet, &["", ""]));
    v.push(styled(StyleId::H3, "Action items", |_| {}, |_| {}));
    v.extend(list(doc, ListKind::Check, &["", ""]));
    v.push(Block::Para(Paragraph::new(StyleId::Normal)));
    v
}

fn block_email_draft(_doc: &mut Document) -> Vec<Block> {
    let mut t = Table::new(4, 2, 468.0);
    t.col_widths = vec![60.0, 408.0];
    t.border_color = Rgb(0xDA, 0xDC, 0xE0);
    for (i, lab) in ["To", "Cc", "Bcc", "Subject"].iter().enumerate() {
        t.rows[i].cells[0].blocks = vec![styled(StyleId::Normal, lab, |c| c.color = Some(Rgb(0x5F, 0x63, 0x68)), |_| {})];
    }
    vec![Block::Table(t), Block::Para(Paragraph::new(StyleId::Normal)), p(StyleId::Normal, "Hi,"), Block::Para(Paragraph::new(StyleId::Normal)), Block::Para(Paragraph::new(StyleId::Normal))]
}

fn block_review_tracker(_doc: &mut Document) -> Vec<Block> {
    vec![
        table(&[&["Reviewer", "Team", "Status", "Notes"], &["", "", "Not started", ""], &["", "", "Not started", ""], &["", "", "Not started", ""]], Some(Rgb(0xEF, 0xED, 0xFE)), 468.0),
        Block::Para(Paragraph::new(StyleId::Normal)),
    ]
}

fn block_project_assets(_doc: &mut Document) -> Vec<Block> {
    vec![
        table(&[&["Asset", "Owner", "Link", "Due date"], &["", "", "", ""], &["", "", "", ""], &["", "", "", ""]], Some(Rgb(0xE6, 0xF4, 0xEA)), 468.0),
        Block::Para(Paragraph::new(StyleId::Normal)),
    ]
}

fn block_launch_tracker(_doc: &mut Document) -> Vec<Block> {
    vec![
        table(&[&["Content", "Channel", "Publish date", "Status"], &["", "", "", "Draft"], &["", "", "", "Draft"], &["", "", "", "Draft"]], Some(Rgb(0xFE, 0xF7, 0xE0)), 468.0),
        Block::Para(Paragraph::new(StyleId::Normal)),
    ]
}

fn block_roadmap(_doc: &mut Document) -> Vec<Block> {
    vec![
        table(&[&["Feature", "Milestone", "Owner", "Status"], &["", "Q1", "", "Planned"], &["", "Q2", "", "Planned"], &["", "Q3", "", "Planned"]], Some(Rgb(0xE8, 0xF0, 0xFE)), 468.0),
        Block::Para(Paragraph::new(StyleId::Normal)),
    ]
}

fn block_assignments(_doc: &mut Document) -> Vec<Block> {
    vec![
        styled(StyleId::Normal, "Project assignments", |c| { c.size = Some(14.0); c.bold = Some(true); }, |pp| pp.space_after = Some(6.0)),
        table(
            &[
                &["Name", "Role", "Projects", "Contributions"],
                &["Person", "Project manager", "Research", "Prototyping"],
                &["Person", "Engineering", "Planning", "Specifications"],
                &["Person", "Design", "Implementation", "Research"],
                &["Person", "Sales", "Marketing", "Project planning"],
            ],
            Some(Rgb(0xF1, 0xF3, 0xF4)),
            468.0,
        ),
        Block::Para(Paragraph::new(StyleId::Normal)),
    ]
}

fn block_directory(_doc: &mut Document) -> Vec<Block> {
    vec![
        table(&[&["Name", "Title", "Email", "Location"], &["", "", "", ""], &["", "", "", ""], &["", "", "", ""]], Some(Rgb(0xF3, 0xE8, 0xFD)), 468.0),
        Block::Para(Paragraph::new(StyleId::Normal)),
    ]
}

fn block_decision_log(_doc: &mut Document) -> Vec<Block> {
    vec![
        table(&[&["Decision", "Date", "Owner", "Rationale"], &["", &today(), "", ""], &["", "", "", ""]], Some(Rgb(0xFC, 0xE8, 0xE6)), 468.0),
        Block::Para(Paragraph::new(StyleId::Normal)),
    ]
}

// ------------------------------------------------------------ artwork

/// Original geometric artwork (overlapping triangles) used by templates.
pub fn geometric_art(w: u32, h: u32, palette: &[Rgb]) -> Vec<u8> {
    let mut pm = Pixmap::new(w.max(1), h.max(1)).unwrap();
    let (wf, hf) = (w as f32, h as f32);
    let Some(&bg) = palette.first() else { return to_png(&pm) };
    fill_rect(&mut pm, 0.0, 0.0, wf, hf, bg, 1.0);
    // a one-colour palette draws the triangles in that colour too
    let shades = if palette.len() > 1 { &palette[1..] } else { palette };
    let tris: [[(f32, f32); 3]; 6] = [
        [(0.0, 0.0), (0.55, 0.0), (0.0, 0.75)],
        [(0.0, 0.35), (0.42, 1.0), (0.0, 1.0)],
        [(0.3, 1.0), (1.0, 0.18), (1.0, 1.0)],
        [(0.62, 0.0), (1.0, 0.0), (1.0, 0.42)],
        [(0.18, 0.0), (0.62, 0.0), (0.0, 0.5)],
        [(0.48, 1.0), (1.0, 0.45), (1.0, 0.62)],
    ];
    for (i, t) in tris.iter().enumerate() {
        let mut pb = PathBuilder::new();
        pb.move_to(t[0].0 * wf, t[0].1 * hf);
        pb.line_to(t[1].0 * wf, t[1].1 * hf);
        pb.line_to(t[2].0 * wf, t[2].1 * hf);
        pb.close();
        fill_path(&mut pm, pb, shades[i % shades.len()], 0.92);
    }
    to_png(&pm)
}

/// Thin multi-colour bar used as a template header accent.
pub fn color_bar(w: u32, h: u32, palette: &[Rgb]) -> Vec<u8> {
    let mut pm = Pixmap::new(w.max(1), h.max(1)).unwrap();
    if palette.is_empty() {
        return to_png(&pm);
    }
    let seg = w as f32 / palette.len() as f32;
    for (i, c) in palette.iter().enumerate() {
        fill_rect(&mut pm, i as f32 * seg, 0.0, seg + 1.0, h as f32, *c, 1.0);
    }
    to_png(&pm)
}

fn image_block(doc: &mut Document, png: Vec<u8>, width: f32) -> Option<Block> {
    let (key, w, h) = doc.add_image(png)?;
    let mut para = Paragraph::new(StyleId::Normal);
    let obj = ImageObj::new(key, width, width * h as f32 / w.max(1) as f32);
    para.runs.push(Run::object(Inline::Image(obj), CharProps::default()));
    Some(Block::Para(para))
}

// ------------------------------------------------------------ templates

pub struct Template {
    pub name: &'static str,
    pub variant: &'static str,
    pub category: &'static str,
    pub build: TemplateFn,
    pub thumb: [u8; 3],
}

pub const TEMPLATES: &[Template] = &[
    Template { name: "Project proposal", variant: "Tropic", category: "Work", build: t_project_proposal, thumb: [0x7f, 0xd8, 0xc6] },
    Template { name: "Brochure", variant: "Geometric", category: "Work", build: t_brochure, thumb: [0xd8, 0x1b, 0x60] },
    Template { name: "Training proposal", variant: "Classic", category: "Work", build: t_training, thumb: [0x20, 0x20, 0x20] },
    Template { name: "Resume", variant: "Serif", category: "Resumes", build: t_resume_serif, thumb: [0x3c, 0x78, 0xd8] },
    Template { name: "Resume", variant: "Coral", category: "Resumes", build: t_resume_coral, thumb: [0xff, 0x6f, 0x5e] },
    Template { name: "Resume", variant: "Swiss", category: "Resumes", build: t_resume_swiss, thumb: [0xf2, 0x5c, 0x3c] },
    Template { name: "Meeting notes", variant: "Modern", category: "Work", build: t_meeting, thumb: [0x5a, 0x4f, 0xe0] },
    Template { name: "Newsletter", variant: "Lively", category: "Work", build: t_newsletter, thumb: [0x8e, 0x24, 0xaa] },
    Template { name: "Business letter", variant: "Spearmint", category: "Letters", build: t_letter, thumb: [0x2b, 0xb3, 0x9a] },
    Template { name: "Report", variant: "Luxe", category: "Education", build: t_report, thumb: [0x1c, 0x45, 0x87] },
    Template { name: "Lesson plan", variant: "Playful", category: "Education", build: t_lesson, thumb: [0xf6, 0xb2, 0x6b] },
    Template { name: "Project tracking", variant: "Plain", category: "Work", build: t_tracking, thumb: [0xe6, 0x91, 0x38] },
];

pub fn build_template(i: usize) -> Document {
    let mut doc = Document::new();
    if let Some(t) = TEMPLATES.get(i) {
        (t.build)(&mut doc);
        doc.title = format!("{}", t.name);
    }
    if doc.tabs[0].blocks.is_empty() {
        doc.tabs[0].blocks.push(Block::Para(Paragraph::new(StyleId::Normal)));
    }
    doc
}

fn set_blocks(doc: &mut Document, blocks: Vec<Block>) {
    doc.tabs[0].blocks = blocks;
}

fn heading_style(doc: &mut Document, id: StyleId, font: &str, size: f32, color: Rgb, bold: bool) {
    let d = doc.styles.defs.get_mut(&id).unwrap();
    d.char.font = Some(font.into());
    d.char.size = Some(size);
    d.char.color = Some(color);
    d.char.bold = Some(bold);
}

const LOREM: &str = "Lorem ipsum dolor sit amet, consectetuer adipiscing elit, sed diam nonummy nibh euismod tincidunt ut laoreet dolore magna aliquam erat volutpat. Ut wisi enim ad minim veniam, quis nostrud exerci tation ullamcorper.";

fn t_project_proposal(doc: &mut Document) {
    let pal = [Rgb(0xA6, 0xE6, 0xDB), Rgb(0xD9, 0xC5, 0x9A), Rgb(0xF3, 0x6D, 0x3A), Rgb(0x6B, 0x5A, 0x44), Rgb(0x7C, 0xD8, 0xC6), Rgb(0x58, 0x4A, 0x3A), Rgb(0xEE, 0xE4, 0xCC)];
    heading_style(doc, StyleId::Title, "Lato", 30.0, Rgb(0x5A, 0x4A, 0x3A), true);
    heading_style(doc, StyleId::H1, "Lato", 16.0, Rgb(0xF3, 0x6D, 0x3A), true);
    heading_style(doc, StyleId::H2, "Lato", 12.0, Rgb(0x2B, 0x9C, 0x86), false);
    doc.styles.defs.get_mut(&StyleId::Normal).unwrap().char.font = Some("Open Sans".into());
    doc.styles.defs.get_mut(&StyleId::Normal).unwrap().char.color = Some(Rgb(0x66, 0x66, 0x66));
    doc.styles.defs.get_mut(&StyleId::Normal).unwrap().char.size = Some(10.0);
    let mut v = Vec::new();
    if let Some(b) = image_block(doc, color_bar(1200, 12, &[pal[2], pal[1], pal[4], pal[3]]), 468.0) {
        v.push(b);
    }
    if let Some(b) = image_block(doc, geometric_art(1200, 800, &pal), 468.0) {
        v.push(b);
    }
    v.push(p(StyleId::Title, "Project Name"));
    v.push(styled(StyleId::Normal, "09.04.20XX", |c| c.color = Some(Rgb(0x99, 0x99, 0x99)), |_| {}));
    v.push(Block::Para(Paragraph::new(StyleId::Normal)));
    v.push(rich(StyleId::Normal, &[("Your Name", true)]));
    v.push(p(StyleId::Normal, "123 Your Street"));
    v.push(p(StyleId::Normal, "Your City, ST 12345"));
    v.push(Block::Para(Paragraph { props: ParaProps { page_break_before: Some(true), ..Default::default() }, ..Paragraph::with_text(StyleId::H1, "Overview") }));
    v.push(p(StyleId::Normal, LOREM));
    v.push(p(StyleId::H1, "Goals"));
    let id = doc.new_list(ListKind::Numbered, 0);
    for t in ["Lorem ipsum dolor sit amet, consectetuer adipiscing elit", "Sed diam nonummy nibh euismod tincidunt ut laoreet dolore magna aliquam erat volutpat."] {
        let mut q = Paragraph::with_text(StyleId::Normal, t);
        q.list = Some(ListItem { list: id, level: 0, checked: false });
        v.push(Block::Para(q));
    }
    v.push(p(StyleId::H1, "Specifications"));
    v.push(p(StyleId::Normal, "Nam liber tempor cum soluta nobis eleifend option congue nihil imperdiet doming id quod mazim placerat facer possim assum. Typi non habent claritatem insitam; est usus legentis in iis qui facit eorum claritatem."));
    v.push(p(StyleId::H2, "Lorem Ipsum"));
    v.push(p(StyleId::Normal, "Duis autem vel eum iriure dolor in hendrerit in vulputate velit esse molestie consequat, vel illum dolore eu feugiat nulla facilisis at vero eros et accumsan."));
    v.push(p(StyleId::H1, "Milestones"));
    let id = doc.new_list(ListKind::Numbered, 4);
    for t in ["Lorem ipsum", "Dolor sit amet"] {
        let mut q = Paragraph::with_text(StyleId::H2, t);
        q.list = Some(ListItem { list: id, level: 0, checked: false });
        v.push(Block::Para(q));
        v.push(Block::Para(Paragraph { props: ParaProps { indent_left: Some(36.0), ..Default::default() }, ..Paragraph::with_text(StyleId::Normal, "Lorem ipsum dolor sit amet, consectetuer adipiscing elit, sed diam nonummy nibh euismod tincidunt ut laoreet dolore magna aliquam erat volutpat.") }));
    }
    set_blocks(doc, v);
}

fn t_brochure(doc: &mut Document) {
    let pal = [Rgb(0xFF, 0xFF, 0xFF), Rgb(0xD8, 0x1B, 0x60), Rgb(0x26, 0x26, 0x26), Rgb(0xF4, 0x8F, 0xB1), Rgb(0x88, 0x0E, 0x4F)];
    heading_style(doc, StyleId::Title, "Roboto", 34.0, Rgb(0x26, 0x26, 0x26), true);
    heading_style(doc, StyleId::H1, "Roboto", 18.0, Rgb(0xD8, 0x1B, 0x60), true);
    let mut v = vec![p(StyleId::Normal, "Company Name"), p(StyleId::Title, "Product Brochure"), styled(StyleId::Subtitle, "09.04.20XX", |_| {}, |_| {})];
    if let Some(b) = image_block(doc, geometric_art(1000, 1000, &pal), 300.0) {
        v.push(b);
    }
    v.push(p(StyleId::H1, "Lorem Ipsum Dolor"));
    v.push(p(StyleId::Normal, LOREM));
    v.push(p(StyleId::H1, "Sit Amet"));
    v.push(p(StyleId::Normal, "Duis autem vel eum iriure dolor in hendrerit in vulputate velit esse molestie consequat."));
    set_blocks(doc, v);
}

fn t_training(doc: &mut Document) {
    heading_style(doc, StyleId::Title, "STIX Two Text", 32.0, Rgb::BLACK, true);
    heading_style(doc, StyleId::H1, "STIX Two Text", 16.0, Rgb::BLACK, true);
    let mut v = vec![
        styled(StyleId::Title, "TRAINING PROPOSAL", |_| {}, |pp| pp.align = Some(Align::Center)),
        styled(StyleId::Subtitle, "Prepared for: Client name", |_| {}, |pp| pp.align = Some(Align::Center)),
        p(StyleId::H1, "Overview"),
        p(StyleId::Normal, LOREM),
        p(StyleId::H1, "Objectives"),
    ];
    v.extend(list(doc, ListKind::Bullet, &["Objective one", "Objective two", "Objective three"]));
    v.push(p(StyleId::H1, "Schedule"));
    v.push(table(&[&["Session", "Topic", "Duration"], &["1", "Introduction", "1 hr"], &["2", "Deep dive", "2 hr"], &["3", "Workshop", "3 hr"]], Some(Rgb(0xEE, 0xEE, 0xEE)), 468.0));
    v.push(Block::Para(Paragraph::new(StyleId::Normal)));
    set_blocks(doc, v);
}

fn resume(doc: &mut Document, font: &str, accent: Rgb, name_size: f32) {
    heading_style(doc, StyleId::Title, font, name_size, Rgb(0x26, 0x26, 0x26), true);
    heading_style(doc, StyleId::H1, font, 12.0, accent, true);
    heading_style(doc, StyleId::H2, font, 11.0, Rgb::BLACK, true);
    doc.styles.defs.get_mut(&StyleId::Normal).unwrap().char.font = Some(font.into());
    let mut v = vec![
        p(StyleId::Title, "Your Name"),
        styled(StyleId::Normal, "123 Your Street, Your City, ST 12345 \u{00B7} (123) 456-7890 \u{00B7} no_reply@example.com", |c| c.color = Some(Rgb(0x66, 0x66, 0x66)), |_| {}),
        p(StyleId::H1, "SKILLS"),
        p(StyleId::Normal, "Lorem ipsum dolor sit amet, consectetuer adipiscing elit, sed diam nonummy nibh euismod tincidunt."),
        p(StyleId::H1, "EXPERIENCE"),
        rich(StyleId::H2, &[("Company, ", true), ("Location \u{2014} Job Title", false)]),
        styled(StyleId::Normal, "MONTH 20XX - PRESENT", |c| c.color = Some(Rgb(0x66, 0x66, 0x66)), |_| {}),
    ];
    v.extend(list(doc, ListKind::Bullet, &["Lorem ipsum dolor sit amet, consectetuer adipiscing elit.", "Aenean ac interdum nisi. Sed in consequat mi."]));
    v.push(rich(StyleId::H2, &[("Company, ", true), ("Location \u{2014} Job Title", false)]));
    v.push(styled(StyleId::Normal, "MONTH 20XX - MONTH 20XX", |c| c.color = Some(Rgb(0x66, 0x66, 0x66)), |_| {}));
    v.extend(list(doc, ListKind::Bullet, &["Sed ut perspiciatis unde omnis iste natus error sit voluptatem."]));
    v.push(p(StyleId::H1, "EDUCATION"));
    v.push(rich(StyleId::H2, &[("School Name, ", true), ("Location \u{2014} Degree", false)]));
    v.push(p(StyleId::Normal, "Lorem ipsum dolor sit amet, consectetuer adipiscing elit, sed diam nonummy nibh euismod tincidunt ut laoreet dolore."));
    v.push(p(StyleId::H1, "AWARDS"));
    v.push(p(StyleId::Normal, "Lorem ipsum dolor sit amet, consectetuer adipiscing elit."));
    set_blocks(doc, v);
}

fn t_resume_serif(doc: &mut Document) {
    resume(doc, "STIX Two Text", Rgb(0x3C, 0x78, 0xD8), 28.0);
}
fn t_resume_coral(doc: &mut Document) {
    resume(doc, "Open Sans", Rgb(0xFF, 0x6F, 0x5E), 30.0);
}
fn t_resume_swiss(doc: &mut Document) {
    resume(doc, "Roboto", Rgb(0xF2, 0x5C, 0x3C), 34.0);
}

fn t_meeting(doc: &mut Document) {
    heading_style(doc, StyleId::Title, "Roboto", 26.0, Rgb(0x5A, 0x4F, 0xE0), true);
    let mut v = vec![p(StyleId::Title, "Meeting name"), styled(StyleId::Subtitle, &today(), |_| {}, |_| {})];
    v.extend(block_meeting_notes(doc));
    set_blocks(doc, v);
}

fn t_newsletter(doc: &mut Document) {
    let pal = [Rgb(0xF3, 0xE5, 0xF5), Rgb(0x8E, 0x24, 0xAA), Rgb(0xFF, 0xB3, 0x00), Rgb(0x4A, 0x14, 0x8C), Rgb(0xCE, 0x93, 0xD8)];
    heading_style(doc, StyleId::Title, "Lato", 36.0, Rgb(0x4A, 0x14, 0x8C), true);
    heading_style(doc, StyleId::H1, "Lato", 18.0, Rgb(0x8E, 0x24, 0xAA), true);
    let mut v = vec![styled(StyleId::Normal, "COMPANY NAME \u{00B7} ISSUE #1", |c| { c.bold = Some(true); c.color = Some(Rgb(0x8E, 0x24, 0xAA)); }, |_| {}), p(StyleId::Title, "Newsletter")];
    if let Some(b) = image_block(doc, geometric_art(1200, 500, &pal), 468.0) {
        v.push(b);
    }
    v.push(p(StyleId::H1, "We have a surprise"));
    v.push(p(StyleId::Normal, LOREM));
    v.push(p(StyleId::H1, "Upcoming events"));
    v.extend(list(doc, ListKind::Bullet, &["Event one \u{2014} Date", "Event two \u{2014} Date"]));
    set_blocks(doc, v);
}

fn t_letter(doc: &mut Document) {
    heading_style(doc, StyleId::Title, "Open Sans", 22.0, Rgb(0x2B, 0xB3, 0x9A), true);
    let v = vec![
        p(StyleId::Title, "Your Company"),
        p(StyleId::Normal, "123 Your Street"),
        p(StyleId::Normal, "Your City, ST 12345"),
        Block::Para(Paragraph::new(StyleId::Normal)),
        p(StyleId::Normal, &today()),
        Block::Para(Paragraph::new(StyleId::Normal)),
        p(StyleId::Normal, "Recipient Name"),
        p(StyleId::Normal, "Company Address"),
        Block::Para(Paragraph::new(StyleId::Normal)),
        p(StyleId::Normal, "Dear Recipient,"),
        Block::Para(Paragraph::new(StyleId::Normal)),
        p(StyleId::Normal, LOREM),
        Block::Para(Paragraph::new(StyleId::Normal)),
        p(StyleId::Normal, "Sincerely,"),
        Block::Para(Paragraph::new(StyleId::Normal)),
        rich(StyleId::Normal, &[("Your Name", true)]),
    ];
    set_blocks(doc, v);
}

fn t_report(doc: &mut Document) {
    heading_style(doc, StyleId::Title, "STIX Two Text", 30.0, Rgb(0x1C, 0x45, 0x87), true);
    heading_style(doc, StyleId::H1, "STIX Two Text", 18.0, Rgb(0x1C, 0x45, 0x87), true);
    let v = vec![
        p(StyleId::Title, "Report Title"),
        styled(StyleId::Subtitle, "Course name \u{00B7} Instructor \u{00B7} Date", |_| {}, |_| {}),
        Block::Toc(Toc { id: new_id(), style: TocStyle::Dotted, show_numbers: true, show_links: true, levels: 3 }),
        p(StyleId::H1, "Introduction"),
        p(StyleId::Normal, LOREM),
        p(StyleId::H1, "Methods"),
        p(StyleId::Normal, LOREM),
        p(StyleId::H1, "Results"),
        p(StyleId::Normal, LOREM),
        p(StyleId::H1, "Conclusion"),
        p(StyleId::Normal, LOREM),
    ];
    set_blocks(doc, v);
}

fn t_lesson(doc: &mut Document) {
    heading_style(doc, StyleId::Title, "Lato", 30.0, Rgb(0xE6, 0x91, 0x38), true);
    heading_style(doc, StyleId::H1, "Lato", 16.0, Rgb(0x38, 0x76, 0x1D), true);
    let mut v = vec![p(StyleId::Title, "Lesson Plan"), styled(StyleId::Subtitle, "Subject \u{00B7} Grade", |_| {}, |_| {}), p(StyleId::H1, "Objectives")];
    v.extend(list(doc, ListKind::Check, &["Students will be able to\u{2026}", "Students will understand\u{2026}"]));
    v.push(p(StyleId::H1, "Materials"));
    v.extend(list(doc, ListKind::Bullet, &["Item", "Item"]));
    v.push(p(StyleId::H1, "Activities"));
    v.push(table(&[&["Time", "Activity", "Notes"], &["10 min", "Warm-up", ""], &["25 min", "Lesson", ""], &["10 min", "Wrap-up", ""]], Some(Rgb(0xFC, 0xE5, 0xCD)), 468.0));
    v.push(Block::Para(Paragraph::new(StyleId::Normal)));
    set_blocks(doc, v);
}

fn t_tracking(doc: &mut Document) {
    let mut v = vec![
        p(StyleId::Title, "Project Tracking"),
        rich(StyleId::Normal, &[("Project Name", true), (": ", false)]),
        rich(StyleId::Normal, &[("Company Name", true), (": ", false)]),
        rich(StyleId::Normal, &[("Presenter Name", true), (": ", false)]),
        p(StyleId::H1, "Description"),
        p(StyleId::Normal, "Describe the project in non-technical terms."),
        p(StyleId::H1, "Project Goals"),
    ];
    v.extend(list(doc, ListKind::Bullet, &["Ultimate goal of project", "Relationship to other projects", "High-level timing goals"]));
    v.push(p(StyleId::H1, "Tables"));
    v.push(table(&[&["Owner", "Project", "Status", "Due Date"], &["", "", "Not Started", ""], &["", "", "Not Started", ""], &["", "", "Not Started", ""]], Some(Rgb(0xC9, 0xDA, 0xF8)), 468.0));
    v.push(Block::Para(Paragraph::new(StyleId::Normal)));
    set_blocks(doc, v);
}
