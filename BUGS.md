# WayTypr Codebase Bug Audit (`BUGS.md`)

> **Status:** Open (Unfixed — Read-Only Audit)  
> **Audited By:** Multi-model subagent audit across all 40 source files in `/home/waylon/Projects/WayTypr` (`Kimi K3.1 Pro`, `Qwen4 Max`, `MiniMax M4`, and `GLM 5.4`).

---

## 1. Model Comparison Chart

| Model | Model ID | Critical | High | Medium | Low | **Total Bugs Found** |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: |
| **MiniMax M4** | `opencode-go/minimax-m4` | 1 | 5 | 29 | 46 | **81** |
| **Kimi K3.1 Pro** | `opencode-go/kimi-k3.1-pro` | 4 | 20 | 40 | 8 | **72** |
| **Qwen4 Max** | `opencode-go/qwen4-max` | 2 | 5 | 19 | 16 | **42** |
| **GLM 5.4** | `opencode-go/glm-5.4` | 1 | 5 | 9 | 18 | **33** |

---

## 2. Deduplicated Master Catalog of Bugs

Below is the consolidated, deduplicated catalog of all distinct bugs identified across the four audits, organized by severity (`Critical`, `High`, `Medium`, `Low`). Each entry includes the exact file and line numbers, which models identified it, the root cause and trigger condition, and the recommended fix.

---

### CRITICAL SEVERITY

#### `C-01` — TXT and Markdown export panic (integer underflow) when a `Title` paragraph and a `Block::Toc` coexist
- **Severity:** Critical
- **Found By:** MiniMax M4, GLM 5.4, Qwen4 Max
- **Locations:** `src/io/mod.rs:138-139`, `src/io/md.rs:456, 479`, `src/model/styles.rs:72-83`
- **Root Cause & Trigger:**
  `StyleId::Title.heading_level()` (and `outline()` in `src/io/md.rs:479`) returns `Some(0)` (heading level `0`). When generating Table of Contents entries during plain-text export (`src/io/mod.rs:139`) or Markdown export (`src/io/md.rs:456`), both exporters compute indentation via `"  ".repeat(l as usize - 1)`. When `l == 0`, `0usize - 1` underflows:
  - In debug builds, it immediately panics with `attempt to subtract with overflow`.
  - In release builds, it wraps to `usize::MAX` and panics with a capacity overflow.
  - **Reproduction:** Create a document from the built-in **"Report"** template (`src/templates.rs:427-429`, which includes both a `StyleId::Title` paragraph and a `Block::Toc`) and export/download as Markdown (`.md`) or Plain Text (`.txt`).
- **Recommended Fix:**
  Use `(l as usize).saturating_sub(1)` for indentation, or return `None` from `heading_level()` / `outline()` for `StyleId::Title` if document titles should not be treated as level-0 headings in a TOC.

---

#### `C-02` — Infinite page-generation loop for tables with pinned header rows and a tall row
- **Severity:** Critical
- **Found By:** Qwen4 Max, Kimi K3.1 Pro
- **Locations:** `src/layout.rs:1634-1684` (`place_table`)
- **Root Cause & Trigger:**
  When laying out a table with `pinned_header_rows > 0` (note: built-in template tables set `pinned_header_rows = 1`), if a body row `r` is taller than the remaining space on the current page (`flow.y + rh > content_bottom`) and `!at_top`, `place_table` finishes the current page, starts a new page (`flow.new_page()`), re-emits the pinned header rows (which advances `flow.y` below `content_top`), and executes `continue` to retry row `r`.
  On the next iteration of the `while r < tb.rows.len()` loop:
  - `at_top` is computed as `(flow.y - content_top).abs() < 0.5`.
  - Because the repeated pinned headers moved `flow.y` down, `at_top` is now **`false`** even though no body row has been placed on the new page yet.
  - If `flow.y + rh > content_bottom` is still true (i.e., the pinned headers + row `r` exceed one page's content height, or the pinned headers alone exceed the page height), `if !at_top` is taken again, allocating a new page every iteration in an infinite loop until memory is exhausted.
- **Recommended Fix:**
  Track whether any non-pinned body row has been placed on the current page (or compare `flow.y` against the y-coordinate immediately following the repeated pinned headers) when determining `at_top`, and guard against pinned headers consuming the entire page height.

---

#### `C-03` — Chart axis gridline loop freezes the UI on all-negative data or extreme values near `f64::MAX`
- **Severity:** Critical
- **Found By:** Qwen4 Max, Kimi K3.1 Pro
- **Locations:** `src/chart.rs:337, 354-372, 454-469`, `src/ui_chart.rs:76-82` (`ChartSpec::render_xy`, `nice_scale`)
- **Root Cause & Trigger:**
  In `ChartSpec::render_xy`, the Y-axis gridline loop runs `while v <= top * 1.0001 { ... v += step; }` without an iteration limit. Two input patterns cause this loop to hang forever:
  1. **All-negative data (or tiny positive max with large negative min):** `maxv` is initialized to `1e-9_f64` and only updated with positive values, whereas `minv` tracks negative values. `(top, step) = nice_scale(maxv)` derives `step` solely from `maxv`. When all series values are negative (e.g. `-5.0`), `maxv == 1e-9`, so `step == 2e-10`, while `bottom_v = (minv / step).floor() * step == -5.0`. Advancing `v` from `-5.0` to `0.0` in increments of `2e-10` takes `~2.5 × 10¹⁰` iterations, freezing the UI thread.
  2. **Extreme finite values near `f64::MAX`:** User input in `ui_chart.rs` is parsed via `f64::from_str` with no range check. Near `f64::MAX`, `nice_scale` overflows `top` to `+Inf` while `step` stays finite; once `v` reaches `+Inf`, `v += step` remains `+Inf` and `v <= top * 1.0001` never terminates.
- **Recommended Fix:**
  Compute `nice_scale` from `maxv.abs().max(minv.abs())` (or the full range `maxv - minv`), reject non-finite or out-of-range values (`v.abs() > 1e100`), and iterate using an integer step counter (`for i in 0..=max_ticks`) rather than `while v <= top`.

---

#### `C-04` — Unsaved work is silently lost on failed save during Close/Home, and on New, Open, Template load, or File drop
- **Severity:** Critical
- **Found By:** Kimi K3.1 Pro, MiniMax M4, Qwen4 Max, GLM 5.4
- **Locations:** `src/app.rs:356-367, 510-522, 566-574, 1425-1445`, `src/ui_dialogs.rs:726-729`
- **Root Cause & Trigger:**
  1. **Failed save ignored on Window Close and Home navigation:** In `close_requested` (`src/app.rs:1425-1432`), when `self.ed.is_dirty()` and `self.ed.path.is_some()`, the app calls `self.save(ctx, false);` and ignores the returned `bool`. If `save` fails (e.g., disk full, read-only file/directory, I/O error), `ViewportCommand::CancelClose` is never issued, so the window closes and all unsaved changes are lost. Similarly, `Action::Home` (`src/app.rs:566-574`) calls `self.save(ctx, false)` and unconditionally sets `self.screen = Screen::Home` even when saving fails.
  2. **No dirty check on New / Open / Template / File Drop:** `open_path`, `Action::New`, template launch, and dropping a file onto the window overwrite `self.ed` immediately without checking `self.ed.is_dirty()`, losing unsaved changes without confirmation.
- **Recommended Fix:**
  Check `if !self.save(ctx, false)` in `close_requested` (sending `ViewportCommand::CancelClose`) and in `Action::Home` (staying on `Screen::Editor`). Gate `New`, `Open`, template selection, and file drop with the dirty-document confirmation prompt.

---

### HIGH SEVERITY

#### `H-01` — Paragraph joining is broken: deleting across top-level paragraphs never merges them
- **Severity:** High
- **Found By:** GLM 5.4 (cross-container deletion also flagged by Kimi K3.1 Pro & MiniMax M4)
- **Locations:** `src/model/ops.rs:83-85, 118-175`, callers `src/editor.rs:348-365, 638-680, 701-713`
- **Root Cause & Trigger:**
  In `src/model/ops.rs:83-85`, `container()` returns `Container::Body(tab, b)` where `b` is the top-level block index in `doc.tabs[tab].blocks`. In `delete_range(doc, start, end)` (`src/model/ops.rs:134-173`), merging the suffix of the end paragraph into the start paragraph and removing the end paragraph is guarded by `if cs == ce` (where `cs = container(doc, start.p)` and `ce = container(doc, end.p)`).
  Because two different top-level body paragraphs have different block indices (`b1 != b2`), `cs == ce` is **always false** for top-level paragraphs! As a result:
  - Pressing **Backspace** at offset `0` of paragraph 2 (`delete_backward`) calls `delete_range` from the end of paragraph 1 to the start of paragraph 2; nothing is deleted or merged, and the caret merely moves to the end of paragraph 1 while pushing a no-op undo snapshot.
  - Pressing **Delete** at the end of paragraph 1 (`delete_forward`) calls `delete_range` to offset `0` of paragraph 2; nothing happens at all, though an undo snapshot is pushed.
  - Selecting text across two paragraphs and pressing **Backspace/Delete** or typing removes the selected characters within each paragraph (and any blocks strictly between them), but leaves the remaining prefix of paragraph 1 and suffix of paragraph 2 as two separate paragraphs instead of joining them.
  - Furthermore, when a selection spans genuinely different containers (e.g., from a body paragraph into a table cell, or across two table cells), `delete_range` clears text without cleaning up or prevented cross-container structural inconsistencies.
- **Recommended Fix:**
  Change `Container::Body(usize, usize)` to `Container::Body(usize)` (storing only the tab index `t`, without the block index `b`), so all top-level body paragraphs in the same tab compare equal in `cs == ce`.

---

#### `H-02` — `Rgb::from_hex` panics on 6-byte non-ASCII strings due to byte-index slicing
- **Severity:** High
- **Found By:** All 4 models (MiniMax M4, Kimi K3.1 Pro, Qwen4 Max, GLM 5.4)
- **Locations:** `src/model/mod.rs:29-45`, callers `src/ui_dialogs.rs:316, 329`, `src/io/docx.rs:1297`, `src/io/odt.rs:798, 879, 1359`
- **Root Cause & Trigger:**
  `Rgb::from_hex` checks `if s.len() != 6 { return None; }` (which checks byte length) and then slices `&s[0..2]`, `&s[2..4]`, `&s[4..6]`. If `s` is 6 bytes long and contains multi-byte UTF-8 characters whose boundaries do not fall at bytes 2 and 4 (for example `"aébc1"`, `"€abc"`, or `"aé€"`), `&s[i..i + 2]` panics with `byte index 2 is not a char boundary`.
  - Reachable on every keystroke in the Custom Color dialog's Hex text box (`src/ui_dialogs.rs:316`) and when parsing color attributes from DOCX/ODT files.
- **Recommended Fix:**
  Check `if !s.is_ascii() || s.len() != 6 { return None; }` before slicing.

---

#### `H-03` — Auto-link detection panics on multi-byte whitespace preceding a URL
- **Severity:** High
- **Found By:** Qwen4 Max, GLM 5.4
- **Locations:** `src/editor.rs:478-479` (`autocorrect`)
- **Root Cause & Trigger:**
  When the user types a whitespace character, `autocorrect` searches backward for the start of the preceding word using:
  ```rust
  let word_start = before[..before.len() - 1]
      .rfind(char::is_whitespace)
      .map(|i| i + 1)
      .unwrap_or(0);
  let word = &before[word_start..before.len() - 1];
  ```
  `rfind(char::is_whitespace)` returns the starting byte index `i` of the matched whitespace character, and `.map(|i| i + 1)` assumes that whitespace character is 1 byte long. If the preceding whitespace is a multi-byte Unicode whitespace character such as a non-breaking space (`U+00A0`, 2 bytes), em-space (`U+2003`, 3 bytes), or ideographic space (`U+3000`, 3 bytes)—frequently present in pasted web or document text—`i + 1` lands inside the multi-byte character and `&before[word_start..]` panics.
- **Recommended Fix:**
  Advance by the matched character's UTF-8 length: `.map(|i| i + before[i..].chars().next().map_or(1, char::len_utf8))` (and likewise use the last char's UTF-8 length instead of `before.len() - 1`).

---

#### `H-04` — Table Sort panics when `pinned_header_rows` exceeds the row count after deleting rows
- **Severity:** High
- **Found By:** GLM 5.4, MiniMax M4
- **Locations:** `src/table_ops.rs:134-136` and `src/table_ops.rs:53-66`
- **Root Cause & Trigger:**
  `TableOp::DeleteRow` removes rows from `tb.rows` without clamping `tb.pinned_header_rows`. If a user pins 2+ header rows, deletes enough rows that `tb.rows.len() < tb.pinned_header_rows as usize`, and then invokes `TableOp::SortAsc` or `TableOp::SortDesc`, `tb.rows.drain(head..)` panics with a slice out-of-bounds error.
- **Recommended Fix:**
  Clamp `tb.pinned_header_rows = tb.pinned_header_rows.min(tb.rows.len() as u32)` in `DeleteRow`, and use `let head = (tb.pinned_header_rows as usize).min(tb.rows.len());` in `SortAsc`/`SortDesc`.

---

#### `H-05` — Stale `sel_image` after Undo/Redo causes Delete/Backspace/Cut to delete ordinary text
- **Severity:** High
- **Found By:** GLM 5.4, MiniMax M4
- **Locations:** `src/editor.rs:200-221, 224-245`, `src/app.rs:1053-1065`, `src/ui_canvas.rs:322-335`
- **Root Cause & Trigger:**
  `Editor::undo()`, `Editor::redo()`, and `Editor::fix_sel()` never clear or revalidate `self.sel_image`. If a user selects (or inserts) an image, presses `Ctrl+Z` to undo, and then presses `Delete`, `Backspace`, or `Ctrl+X`, the UI sees `sel_image.is_some()` and calls `app.delete_image()`. `delete_image()` blindly executes `para_delete(&mut self.doc, pos.p, pos.off, pos.off + 1)` at the stale `DocPos`, deleting one character of regular text at that offset.
- **Recommended Fix:**
  Reset `self.sel_image = None` inside `undo()` and `redo()`, and verify in `delete_image()` that the run at `pos` actually contains an `Inline::Image`.

---

#### `H-06` — Markdown export panics on whitespace-only runs
- **Severity:** High
- **Found By:** Kimi K3.1 Pro
- **Locations:** `src/io/md.rs:337-340`
- **Root Cause & Trigger:**
  In `para_md`, for any text run with formatting or normally processed text:
  ```rust
  let lead = r.text.len() - r.text.trim_start().len();
  let trail = r.text.len() - r.text.trim_end().len();
  let body = &r.text[lead..r.text.len() - trail];
  ```
  When a run contains only whitespace (e.g., `" "` between two formatted words), `r.text.trim_start()` and `r.text.trim_end()` are both `""`, so `lead == r.text.len()` and `trail == r.text.len()`. The slice `&r.text[lead..r.text.len() - trail]` evaluates to `&r.text[len..0]`, panicking with `slice index starts at N but ends at 0`.
- **Recommended Fix:**
  Check `if r.text.trim().is_empty() { out.push_str(&r.text); continue; }` before slicing `lead..r.text.len() - trail`.

---

#### `H-07` — `ChartSpec::render_xy` panics when `series` is empty
- **Severity:** High
- **Found By:** Qwen4 Max, MiniMax M4, GLM 5.4
- **Locations:** `src/chart.rs:322, 376, 419-420`
- **Root Cause & Trigger:**
  `let ns = self.series.len().max(1);` creates `line_pts` with 1 empty entry even when `self.series` is empty. At lines 419–420, `for (k, pts) in line_pts.iter().enumerate()` unconditionally evaluates `let s = &self.series[k];`, causing an index-out-of-bounds panic when `self.series` is empty (reachable via a crafted or deserialized DOCX chart payload).
- **Recommended Fix:**
  Guard with `if self.series.is_empty() { return; }` or check `let Some(s) = self.series.get(k) else { continue; }`.

---

#### `H-08` — Zero-sized or tiny chart preview panics when chart border is enabled
- **Severity:** High
- **Found By:** Kimi K3.1 Pro
- **Locations:** `src/chart.rs:147-154`, `src/ui_chart.rs:145-154`
- **Root Cause & Trigger:**
  `ChartSpec::render` clamps the pixmap size to `w.max(16)` and `h.max(16)`, but when `self.border` is true, it constructs `Rect::from_xywh(sw / 2.0, sw / 2.0, w as f32 - sw, h as f32 - sw).unwrap()` using the unclamped `w` and `h`. When `w <= 1` or `h <= 1`, `w as f32 - sw` is `<= 0.0`, `Rect::from_xywh` returns `None`, and `.unwrap()` panics.
- **Recommended Fix:**
  Use the clamped pixmap width/height and replace `.unwrap()` with `if let Some(rect) = Rect::from_xywh(...)`.

---

#### `H-09` — Table Properties dialog panics on out-of-bounds row index when selection spans two tables
- **Severity:** High
- **Found By:** Qwen4 Max, Kimi K3.1 Pro
- **Locations:** `src/ui_dialogs.rs:599-635`
- **Root Cause & Trigger:**
  In `Dialog::TableProps`, the selected cell range `(r0..=r1, c0..=c1)` is taken from `sel.anchor` and `sel.head` via `cell_coords(&app.ed.doc, ...)` without verifying that both selection endpoints belong to the caret's table block `b` (unlike `table_ops::run`, which checks `tb_idx`). If the user shift-clicks from a table with 10 rows into a second table with 2 rows and opens Table Properties, `tb.rows[rr]` panics with an out-of-bounds index.
- **Recommended Fix:**
  Check that both `anchor` and `head` belong to the same table block `b` before using `r0..=r1` and `c0..=c1`, and clamp `r1` and `c1` to `tb.rows.len() - 1` and `tb.cols.len() - 1`.

---

#### `H-10` — `DeleteRow` and `DeleteCol` reset `covered` and span flags across the entire table, corrupting existing merges
- **Severity:** High
- **Found By:** All 4 models (MiniMax M4, Kimi K3.1 Pro, Qwen4 Max, GLM 5.4)
- **Locations:** `src/table_ops.rs:53-87`
- **Root Cause & Trigger:**
  After draining the deleted rows or columns:
  - `DeleteRow` (`src/table_ops.rs:59-64`) loops over **every cell in the entire table** and sets `c.covered = false; c.row_span = 1;` while leaving `c.col_span` unchanged.
  - `DeleteCol` (`src/table_ops.rs:75-79`) loops over **every cell in the entire table** and sets `c.covered = false; c.col_span = 1;` while leaving `c.row_span` unchanged.
  This destroys all vertical/horizontal merges elsewhere in the table and leaves surviving `col_span > 1` (after `DeleteRow`) or `row_span > 1` (after `DeleteCol`) origin cells whose covered neighbors now have `covered = false`, causing overlapping cell layout and malformed DOCX/ODT table output.
- **Recommended Fix:**
  Properly adjust `row_span`/`col_span` only for merged regions intersecting the deleted row/column range, and recompute `covered` flags from the surviving origin spans.

---

#### `H-11` — "Update style to match" resets the paragraph's direct formatting before capturing it
- **Severity:** High
- **Found By:** Qwen4 Max, GLM 5.4
- **Locations:** `src/ui_chrome.rs:1311-1317`
- **Root Cause & Trigger:**
  In the paragraph style dropdown menu, when the user clicks the submenu item **"Update '...' to match"**, `sub_act` is set to `Some(Action::UpdateStyle(st))`. However, lines 1311–1315 immediately execute `app.ed.set_style(st, t)` *before* returning `sub_act`. Because `set_style` strips direct formatting (`size`, `font`, `bold`, `color`, `italic`) from all runs in the paragraph, the subsequent `update_style_to_match(st)` reads the already-stripped formatting instead of the user's customized formatting.
- **Recommended Fix:**
  Only execute `app.ed.set_style(st, t)` when applying the style, not when `sub_act` is `Some(Action::UpdateStyle(st))`.

---

#### `H-12` — Save As / Download with a user-typed extension saves the wrong format and leaves the document dirty
- **Severity:** High
- **Found By:** All 4 models (MiniMax M4, Kimi K3.1 Pro, Qwen4 Max, GLM 5.4)
- **Locations:** `src/filepick.rs:60-67` (`with_ext`), `src/app.rs:307-315, 397-419`
- **Root Cause & Trigger:**
  `with_ext(p, ext)` only sets the extension if `p.extension().is_none()`. If the user types a filename containing a dot or another extension in the Save As dialog (e.g., `notes.txt`, `draft.v2.odt`, or `my.report`), `with_ext(p, "docx")` preserves that extension. `io::save` then dispatches based on `Format::from_path(&path)` (writing plain text or ODT instead of DOCX), and `save_to` only updates `self.ed.path` and `self.ed.saved_rev` when `Format::from_path(&path) == Format::Docx`, leaving the document dirty without warning.
- **Recommended Fix:**
  In `with_ext`, append `.{ext}` whenever the path's extension does not case-insensitively match `ext`.

---

#### `H-13` — Viewing (read-only) mode can be bypassed via side panels, canvas overlays, ruler dragging, and `UnmergeCells`
- **Severity:** High
- **Found By:** Kimi K3.1 Pro, MiniMax M4
- **Locations:** `src/ui_panels.rs:229-232, 311-394, 458-473, 580-598`, `src/ui_canvas.rs:761-790, 978-1035`, `src/ui_chrome.rs:919-960, 1191-1214, 1458-1490`, `src/app.rs:473`
- **Root Cause & Trigger:**
  Switching the editor to `EditMode::Viewing` sets `readonly() == true`, blocking keyboard typing and most toolbar actions. However, multiple UI paths mutate `app.ed.doc` directly without checking `app.ed.readonly()`:
  - Side panels: Image Options sliders/crop/rotation, Citations insert/edit, TOC style/toggles, Watermark settings.
  - Canvas overlays: Header/Footer "Different first page" / "Link to previous" / "Remove", Comment reply/resolve/delete, checklist checkbox clicks.
  - Ruler & tabs: Dragging ruler margins, indents, and tab stops; adding/renaming/deleting/duplicating document tabs.
  - Table actions: `Action::UnmergeCells` in `src/app.rs:473` calls `table_ops::run` without checking `!self.ed.readonly()`.
- **Recommended Fix:**
  Check `!app.ed.readonly()` before all document-mutating controls in `ui_panels.rs`, `ui_canvas.rs`, `ui_chrome.rs`, and `Action::UnmergeCells`.

---

#### `H-14` — Suggesting mode is bypassed by `replace_all`, `delete_forward` at paragraph boundaries, and Autocorrect; revisions outside the body story cannot be reviewed
- **Severity:** High
- **Found By:** All 4 models (MiniMax M4, Kimi K3.1 Pro, Qwen4 Max, GLM 5.4)
- **Locations:** `src/editor.rs:389-551, 701-714, 1370-1466`
- **Root Cause & Trigger:**
  1. **`replace_all` ignores Suggesting mode (`src/editor.rs:1370-1395`):** Directly calls `para_delete` and inserts `Run::text` with `rev: None` (also stripping links and comments), performing permanent untracked replacements even in `EditMode::Suggesting`.
  2. **`delete_forward` at paragraph boundary ignores Suggesting mode (`src/editor.rs:701-714`):** Calls `delete_range` directly instead of `suggest_delete`.
  3. **Autocorrect strips revision, link, and comment metadata (`src/editor.rs:521-551`):** `replace_back` and `replace_at` construct a fresh `Run::text(with, props)` with `rev: None, link: None, comments: Vec::new()`. In Suggesting mode, smart quotes, auto-capitalization, and text substitutions silently convert tracked insertions into permanent accepted text; inside a hyperlink, autocorrect drops the link.
  4. **Revisions in headers, footers, and footnotes are invisible (`src/editor.rs:1399-1466`):** `all_revisions`, `accept_revision`, and `accept_all` iterate only over `t.blocks` (body blocks and tables), never traversing section headers, section footers, or `t.footnotes`. Tracked changes made in those stories can never be seen in the Suggestions panel or accepted/rejected.
- **Recommended Fix:**
  Route `replace_all` and `delete_forward` through suggestion-aware helpers in `EditMode::Suggesting`, preserve `rev`, `link`, and `comments` in `replace_back`/`replace_at`, and include header/footer/footnote blocks in revision traversal.

---

#### `H-15` — Dragging image rotation, image sliders, or ruler markers pushes a full-document undo snapshot on every frame
- **Severity:** High
- **Found By:** MiniMax M4, GLM 5.4, Qwen4 Max
- **Locations:** `src/ui_canvas.rs:590-598`, `src/ui_chrome.rs:1155-1183`, `src/ui_panels.rs:229-232`, `src/editor.rs:174-185`
- **Root Cause & Trigger:**
  `Editor::begin(EditKind::Other)` never coalesces consecutive edits and pushes a full clone of `self.doc` onto `self.undo` (capped at 300 entries). While dragging an image's rotation handle (`Drag::ImageRotate`), dragging sliders in the Image Options panel (`update_image`), or dragging ruler indent/margin markers, `begin(EditKind::Other)` runs every frame (60+ times per second), wiping out the user's entire 300-step undo history in ~5 seconds and causing high memory allocation churn.
- **Recommended Fix:**
  Add coalescing `EditKind` variants (or snapshot only once when the drag starts) for continuous drag/slider adjustments.

---

#### `H-16` — Unbounded memory allocations on crafted ODT/DOCX files (Zip bombs, `text:c`, `table:number-columns-repeated`)
- **Severity:** High
- **Found By:** All 4 models (MiniMax M4, Kimi K3.1 Pro, Qwen4 Max, GLM 5.4)
- **Locations:** `src/io/docx.rs:1138-1150`, `src/io/odt.rs:1167-1169, 1307, 1313, 1453-1465`
- **Root Cause & Trigger:**
  1. **ODT `<text:s text:c="N"/>` (`src/io/odt.rs:1167-1169`):** Parses `text:c` into `n: usize` and allocates `" ".repeat(n.max(1))` with no upper limit. A single `<text:s text:c="1000000000"/>` tag triggers a 1 GB string allocation.
  2. **ODT `table:number-columns-repeated="N"` (`src/io/odt.rs:1307, 1313`):** `ncols` sums raw `number-columns-repeated` values without clamping (the `.min(64)` cap is only applied later inside the cell population loop). A large attribute value causes `Table::new(rows.len(), ncols, ...)` to allocate gigabytes of `Cell` structs and abort.
  3. **DOCX/ODT ZIP entry decompression (`src/io/docx.rs:1141-1147`, `src/io/odt.rs:1456-1465`):** ODT reads ZIP entries into memory with no size limit at all (`f.read_to_end(&mut buf)`). DOCX checks the ZIP header's reported `f.size() > 512 * 1024 * 1024` (which a malicious archive header can falsify), pre-allocates `Vec::with_capacity(f.size())`, and enforces no aggregate cap across entries.
- **Recommended Fix:**
  Cap `text:c` (e.g. `.min(4096)`), cap `number-columns-repeated` when computing `ncols` (e.g. `.min(64)`), read ZIP entries via `f.take(MAX_ENTRY_BYTES)` with bounded initial capacity, and track total decompressed bytes across the archive.

---

#### `H-17` — Vertically merged cells (`row_span > 1`) are excluded from row-height layout and corrupted by row insertion or re-merging
- **Severity:** High
- **Found By:** Qwen4 Max, Kimi K3.1 Pro, MiniMax M4, GLM 5.4
- **Locations:** `src/layout.rs:1076-1110`, `src/table_ops.rs:31-37, 89-109`, `src/ui_canvas.rs:215-223`
- **Root Cause & Trigger:**
  1. **Row height ignores `row_span > 1` (`src/layout.rs:1093-1095`):** `if cell.row_span <= 1 { h = h.max(ch); }` skips vertically merged cells when computing row heights, and never distributes any excess height of a multi-row cell across the rows it spans. Tall content inside a vertically merged cell overflows across lower rows.
  2. **Inserting a row breaks vertical merges (`src/table_ops.rs:31-37`, `src/ui_canvas.rs:215-223`):** `RowAbove`, `RowBelow`, and `Tab` at the end of a table create new rows where all cells have `covered = false, row_span = 1, col_span = 1`. If a vertical merge from an earlier row spans across the newly inserted row, the new row's cell is not marked `covered = true` and the origin's `row_span` is not incremented, causing cell overlap.
  3. **Overlapping merges (`src/table_ops.rs:89-109`):** Merging a selection that partially overlaps an existing merged region neither resets inner span origins nor clears `covered` if the new top-left cell was previously covered.
- **Recommended Fix:**
  Distribute excess height of `row_span > 1` cells to the spanned rows, update active vertical spans when inserting rows, and expand/reset existing spans before applying a new merge.

---

#### `H-18` — Footnotes inside table cells are never rendered, and non-inline images disappear inside tables, headers, footers, and footnotes
- **Severity:** High
- **Found By:** Kimi K3.1 Pro
- **Locations:** `src/layout.rs:1006-1072, 1492-1525, 1554-1589, 1634-1684`
- **Root Cause & Trigger:**
  1. **Table footnotes dropped:** Only body `place_para` scans for `Inline::FootnoteRef(id)` to reserve bottom-of-page footnote height and append `id` to `flow.page_footnotes`. Table cells are laid out via `blocks_free`, which renders the superscript reference number inside the cell but never records the footnote ID on `flow.page_footnotes`, so the footnote body is never rendered at the bottom of the page.
  2. **Wrapped/floating images disappear outside body paragraphs:** `para_free` (used for table cells, headers, footers, and footnotes) tokenizes images with `ImageWrap != Inline` as zero-width items (`Item::Float`), but only `place_para` places floating images onto `PlacedPage::images`. Changing an image inside a table cell or header/footer to Square, Tight, Behind, or In Front wrap makes it vanish.
- **Recommended Fix:**
  Collect `Inline::FootnoteRef` IDs from placed table rows into `flow.page_footnotes`, and either emit `PlacedImage` in `para_free` or treat images inside table cells/headers/footers as inline during layout.

---

#### `H-19` — Imported font family names allow HTML/CSS attribute injection in clipboard HTML export
- **Severity:** High
- **Found By:** Kimi K3.1 Pro, MiniMax M4
- **Locations:** `src/io/html.rs:9-36, 50-64`, `src/io/docx.rs:1380-1384`
- **Root Cause & Trigger:**
  `css_char` formats font names directly into an HTML `style` attribute via `format!("font-family:'{}';", f.font)` without escaping `'`, `"`, `<`, `>`, or `&`. A crafted DOCX/ODT document containing a malicious `w:rFonts` attribute breaks out of `<span style="...">` and injects arbitrary HTML into the clipboard when copied.
- **Recommended Fix:**
  Escape `&`, `<`, `>`, `"`, and `'` in `f.font` before embedding it in `style="..."`.

---

#### `H-20` — macOS `Cmd` keyboard shortcuts never match
- **Severity:** High
- **Found By:** Kimi K3.1 Pro, GLM 5.4
- **Locations:** `src/ui_chrome.rs:22-39, 85-94`
- **Root Cause & Trigger:**
  `parse_shortcut` sets `Modifiers { ctrl: true, command: true, .. }` for `"Ctrl+"` shortcuts, but `mods_ok` checks only `actual.ctrl == want.ctrl && actual.alt == want.alt && actual.shift == want.shift` and ignores `actual.command` / `actual.mac_cmd`. On macOS, native `Cmd+<Key>` presses have `command: true, ctrl: false`, so `mods_ok` evaluates to `false` and standard `Cmd` shortcuts fail.
- **Recommended Fix:**
  Check `(actual.ctrl || actual.command) == want.ctrl` in `mods_ok`.

---

#### `H-21` — Missing `Normal` style in custom DOCX payload or settings panics in `StyleSheet::normal()`
- **Severity:** High
- **Found By:** Kimi K3.1 Pro, GLM 5.4
- **Locations:** `src/model/styles.rs:185-198`, `src/io/docx.rs:2488-2511`
- **Root Cause & Trigger:**
  `StyleSheet` is deserialized via Serde from `waytype/payload.json` in DOCX files and from user settings without ensuring `StyleId::Normal` exists in `self.defs`. `StyleSheet::normal()` executes `&self.defs[&StyleId::Normal]`, which panics on the first layout pass if `Normal` is missing from the deserialized map.
- **Recommended Fix:**
  Ensure all built-in `StyleId` entries (especially `StyleId::Normal`) are populated after deserialization, or use `.get(&StyleId::Normal)` with a static fallback `StyleDef`.

---

#### `H-22` — Object-only unsaved documents (images, tables, charts, drawings, equations) bypass the close confirmation prompt
- **Severity:** High
- **Found By:** Kimi K3.1 Pro, GLM 5.4
- **Locations:** `src/app.rs:1425-1431`, `src/model/mod.rs:385-395, 933-964`
- **Root Cause & Trigger:**
  When closing an unsaved document (`self.ed.path.is_none()`), `close_requested` only prompts to save if `!self.ed.doc.all_text().trim().is_empty()`. Because `Paragraph::plain_text()` ignores all `inline` objects (`Inline::Image`, `Inline::Equation`, etc.) and empty table structures have no text, an unsaved document containing only images, charts, drawings, equations, or an empty table closes immediately without asking the user to save.
- **Recommended Fix:**
  Treat the document as non-empty if any paragraph contains an `inline` object, or if any table, header, footer, or watermark exists.

---

#### `H-23` — Markdown footnotes are lost on import and their body text leaks into the document body
- **Severity:** High
- **Found By:** Qwen4 Max, Kimi K3.1 Pro, MiniMax M4
- **Locations:** `src/io/md.rs:13, 41-50, 227-287, 331, 463-467`
- **Root Cause & Trigger:**
  `pulldown_cmark` is configured with `Options::ENABLE_FOOTNOTES` (`src/io/md.rs:13`), and Markdown export writes `[^id]` references and `[^id]: ...` definitions. However, `MdReader::handle` does not match `Event::FootnoteReference`, `Tag::FootnoteDefinition`, or `TagEnd::FootnoteDefinition`; they fall through to `_ => {}`. When importing Markdown (including WayTypr's own Markdown output), footnote reference markers are dropped and footnote definition text is concatenated directly onto the preceding body paragraph.
- **Recommended Fix:**
  Handle `Event::FootnoteReference` and `Tag::FootnoteDefinition` / `TagEnd::FootnoteDefinition` in `MdReader` to populate `tab.footnotes` and insert `Inline::FootnoteRef`.

---

#### `H-24` — Page-number insertion always targets `first_section` (overwriting existing header/footer content), while `page_start` targets the current section
- **Severity:** High
- **Found By:** All 4 models (MiniMax M4, Kimi K3.1 Pro, Qwen4 Max, GLM 5.4)
- **Locations:** `src/app.rs:1113-1127`, `src/ui_dialogs.rs:228-234`
- **Root Cause & Trigger:**
  `App::insert_page_numbers` unconditionally writes to `self.ed.doc.active_mut().first_section` and replaces the entire header or footer (`*first.hf_mut(header, first_only) = Some(hf)`), wiping out any existing header/footer text. Meanwhile, `Dialog::PageNumbers` (`src/ui_dialogs.rs:228-234`) applies `sec.page_start = start` to `app.ed.current_section()`. In a multi-section document, the page number field and the starting number are applied to different sections.
- **Recommended Fix:**
  Apply `insert_page_numbers` to `self.ed.current_section()` and insert/append the page number run into existing header/footer content rather than overwriting it.

---

### MEDIUM SEVERITY

#### `M-01` — `insert_footnote` increments `next_footnote` before `begin()`, causing footnote ID collision after Undo
- **Found By:** MiniMax M4
- **Location:** `src/app.rs:1072-1074`
- **Details:** `self.ed.doc.next_footnote += 1` is executed before `self.ed.begin(EditKind::Other)`, so the undo snapshot records the already-incremented counter. After undoing and inserting another footnote, IDs can collide or skip.

#### `M-02` — Undo does not restore previous bullet/number list presets and leaves orphaned `ListDef` entries
- **Found By:** Kimi K3.1 Pro, GLM 5.4
- **Locations:** `src/editor.rs:1059-1069, 1160-1193`, `src/app.rs:797-819`
- **Details:** `set_list_preset` and `toggle_list` mutate or insert into `self.doc.lists` *before* calling `apply_para` (which calls `self.begin(EditKind::Format)`). The undo snapshot therefore captures the already-mutated `ListDef`, so `Ctrl+Z` fails to restore the prior bullet/number preset.

#### `M-03` — Global document shortcuts and canvas key handlers fire while modal dialogs or popups are open
- **Found By:** GLM 5.4, MiniMax M4
- **Locations:** `src/ui_chrome.rs:99-123`, `src/ui_canvas.rs:96-98`, `src/ui_drawing.rs:549-555`
- **Details:** `global_shortcuts` only checks `text_field_focus` (whether an egui text widget currently has focus) and does not check `app.ui.dialog.is_some()`. When the Drawing, Chart, or Table Properties modal is open and no text input is focused, pressing `Ctrl+Z`, `Ctrl+A`, `Ctrl+B`, etc. mutates the document behind the modal (and steals `Ctrl+Z` from the Drawing dialog's own undo handler). Similarly, `ui_canvas.rs:96-98` checks `dialog.is_none()` but does not check `app.ui.popup` or `app.ui.ctx_menu`.

#### `M-04` — Child dialogs (`CustomColor`, print failure `Message`) opened from inside another dialog are immediately overwritten
- **Found By:** Kimi K3.1 Pro, MiniMax M4
- **Locations:** `src/ui_dialogs.rs:85-89, 687-693, 1222-1228`, `src/ui_chrome.rs:1697-1708`
- **Details:** `ui_dialogs::show` initializes `let mut keep = None;` and at line 1223 unconditionally assigns `app.ui.dialog = keep;`. When a dialog action sets `app.ui.dialog = Some(Dialog::CustomColor { ... })` or `do_print` sets `app.ui.dialog = Some(Dialog::Message { ... })` on a print error, line 1223 immediately overwrites `app.ui.dialog` with `keep`, discarding the newly opened dialog.

#### `M-05` — Custom Color dialog silently ignores `Border`, `CellBg`, `Chart`, and `Shape` targets
- **Found By:** MiniMax M4
- **Location:** `src/ui_dialogs.rs:1274-1292`
- **Details:** `apply_color` only implements `ColorTarget::Text`, `Highlight`, `PageColor`, and `Watermark`; `Border`, `CellBg`, `Chart`, and `Shape` hit `_ => {}` and do nothing.

#### `M-06` — Clearing the watermark text does not remove an existing text watermark
- **Found By:** Kimi K3.1 Pro, MiniMax M4, GLM 5.4
- **Location:** `src/ui_panels.rs:592-598`
- **Details:** Watermark updates are gated on `if new != cur && has_content`. When the user deletes all characters in the watermark text field, `has_content` becomes `false`, skipping the update and leaving the previous watermark active.

#### `M-07` — `citations::year` takes the last 4 digits of all digits, turning ISO dates (`2020-05-01`) into `"0501"`
- **Found By:** Qwen4 Max, Kimi K3.1 Pro, MiniMax M4
- **Location:** `src/citations.rs:11-13`
- **Details:** `year()` filters all ASCII digits in `date`, reverses them, takes 4, and reverses again. For `"2020-05-01"`, the digits are `"20200501"` and the last 4 are `"0501"`, corrupting APA and Chicago citations and bibliography entries.

#### `M-08` — Copy/paste and tab duplication lose footnote bodies, break `#heading=` links, and duplicate paragraph IDs
- **Found By:** Qwen4 Max, Kimi K3.1 Pro, GLM 5.4
- **Locations:** `src/app.rs:1211-1235, 1329-1347`, `src/ui_chrome.rs:1577-1585`
- **Details:** Copying runs containing `Inline::FootnoteRef(id)` does not copy the referenced footnote body from `tab.footnotes`, so pasting creates dangling references. `fresh_ids` assigns new `Paragraph::id` values on paste without remapping `#heading={old_id}` links. Furthermore, duplicating a tab (`src/ui_chrome.rs:1577-1585`) clones all blocks without calling `fresh_ids`, creating duplicate paragraph IDs across tabs.

#### `M-09` — Clipboard HTML and plain-text copy include deleted tracked-change runs (`RevKind::Delete`) and drop inline objects
- **Found By:** Qwen4 Max, Kimi K3.1 Pro, MiniMax M4
- **Locations:** `src/io/html.rs:54-65`, `src/model/ops.rs:407-420`, `src/app.rs:1219-1231`
- **Details:** Neither `para_html` nor `range_text` skips runs marked with `RevKind::Delete`, so text deleted in Suggesting mode is exported to the clipboard as normal text. Additionally, `para_html` skips every run with `r.inline.is_some()`.

#### `M-10` — Clipboard fallback pastes stale internal content over external images, and `copy` skips plain-text fallback if `set_html` errors
- **Found By:** Kimi K3.1 Pro, Qwen4 Max, MiniMax M4
- **Locations:** `src/app.rs:1230-1270`
- **Details:** In `paste`, `clip.as_mut().and_then(|c| c.get_text().ok()).map(|t| t == internal.text).unwrap_or(true)` evaluates to `true` when `get_text()` fails (such as when the user copied an image in an external program), causing stale internal WayTypr text to be pasted instead of reading the external clipboard image. In `copy`, if `c.set_html(...)` fails, `c.set_text(...)` is never attempted.

#### `M-11` — Title Case (`CapsTitle`) capitalizes mid-word at run boundaries, and Unicode case changes leave stale selection offsets
- **Found By:** Qwen4 Max, Kimi K3.1 Pro
- **Locations:** `src/app.rs:961-999`
- **Details:** `CapsTitle` initializes `let mut start = true;` inside the per-run loop instead of per-paragraph, so a word split across two runs (`"hel"` + `"lo"`) is transformed into `"HelLo"`. In addition, characters whose UTF-8 byte length changes on case conversion (such as `'ß'` → `"SS"`) shift byte offsets without updating `sel.anchor.off` and `sel.head.off`.

#### `M-12` — Checked checklist items are rendered with strikethrough in PDF export but not on screen
- **Found By:** Qwen4 Max, MiniMax M4
- **Locations:** `src/render.rs:513, 519` vs. `src/io/pdf.rs:254, 260`
- **Details:** Screen rendering checks `if (f.underline || f.strike)` while PDF rendering checks `if (f.underline || f.strike || checked)`, causing checked checklist items to have strikethrough in PDFs even though they have no strikethrough in the editor.

#### `M-13` — PDF export lacks font fallback/bidi for CJK, emoji, and RTL text, and drops `#bookmark=` internal links
- **Found By:** GLM 5.4, Kimi K3.1 Pro
- **Locations:** `src/io/pdf.rs:135-143, 332-343`
- **Details:** `krilla` draws text using only the primary bundled font with no fallback chain, so CJK and emoji glyphs that display on screen via egui's fallback fonts are missing in exported PDFs. Also, `#bookmark=` links hit the generic `link.starts_with('#')` branch and are omitted from the PDF.

#### `M-14` — `keep_with_next` and `keep_together` paragraph properties are ignored by pagination
- **Found By:** Kimi K3.1 Pro
- **Locations:** `src/model/styles.rs:213-227`, `src/layout.rs:1479-1632`
- **Details:** `keep_together` is discarded during style resolution (`ResolvedPara`), and `keep_with_next` is never checked in `place_para`, even though both options are exposed in the UI and saved/loaded in DOCX and ODT.

#### `M-15` — TOC "Show page numbers" and "Use links" toggles are ignored by layout
- **Found By:** Kimi K3.1 Pro
- **Locations:** `src/ui_panels.rs:439-446`, `src/layout.rs:1712-1807`
- **Details:** `place_toc` determines page-number display solely from `toc.style != TocStyle::Simple` (ignoring `toc.show_page_numbers`) and always attaches `#heading=` links (ignoring `toc.show_links`).

#### `M-16` — `NUMPAGES` field displays the maximum page number rather than total page count
- **Found By:** Qwen4 Max, Kimi K3.1 Pro, MiniMax M4
- **Locations:** `src/layout.rs:1289-1292, 1347-1349`
- **Details:** `ctx.page_count` is computed via `pages.iter().map(|p| p.number).max().unwrap_or(1)`. When a section sets `page_start = 100` in a 1-page document, `NUMPAGES` displays `100` instead of `1`.

#### `M-17` — Floating images remain on the previous page when their anchor paragraph's first line wraps to the next page
- **Found By:** Kimi K3.1 Pro
- **Locations:** `src/layout.rs:1488-1526, 1582-1586`
- **Details:** `place_para` places floating images onto `flow.page` before checking whether the paragraph's first line fits on `flow.page`. When the first line overflows to `flow.new_page()`, the floating image is left behind on the old page.

#### `M-18` — Paragraph borders are only drawn on the final page of a multi-page paragraph
- **Found By:** Kimi K3.1 Pro, GLM 5.4
- **Locations:** `src/layout.rs:1611-1630`
- **Details:** Paragraph border decorations are emitted once at the end of `place_para` for `flow.page`, so earlier pages of a paragraph split across a page break receive no borders.

#### `M-19` — List labels are never computed for header/footer blocks, and repeated table header rows reuse original paragraph indices
- **Found By:** MiniMax M4
- **Locations:** `src/layout.rs:1179-1183, 1651-1662`
- **Details:** `compute_labels` is only invoked for `tab.blocks` and `tab.footnotes`, so bulleted/numbered lists inside headers or footers render without markers. Furthermore, repeated pinned table header rows reuse the original header `pidx`, pushing duplicate entries into `para_lines` and omitting `hl.images`.

#### `M-20` — `ColLeft` / `ColRight` do not update `col_span` inside horizontal merges, and `DistributeRows` ignores content-driven row height
- **Found By:** MiniMax M4, Kimi K3.1 Pro
- **Locations:** `src/table_ops.rs:38-52, 121-125`
- **Details:** Inserting a column inside an existing horizontal span inserts a cell with `covered = false, col_span = 1` without incrementing the span origin's `col_span` or marking the inserted cell `covered = true`. Meanwhile, `DistributeRows` only copies the maximum `row.min_height` (which defaults to `0.0`), doing nothing when rows are sized by their text content.

#### `M-21` — Print dialog scale slider is ignored when printing
- **Found By:** Kimi K3.1 Pro
- **Locations:** `src/ui_dialogs.rs:645-695, 1356-1374`
- **Details:** The Print dialog displays a `Scale (%)` slider (`scale`), but `do_print` never passes or applies `scale` to `write_pages`.

#### `M-22` — Multiline drawing text is vertically clipped on export, and drawing text edits do not create undo snapshots
- **Found By:** Kimi K3.1 Pro
- **Locations:** `src/drawing.rs:117-135, 242-254`, `src/ui_drawing.rs:57-63, 526-540`
- **Details:** `DrawingSpec::content_bounds` reserves only `font_size * 1.5` vertically regardless of line count, clipping lines 2+ when cropping the drawing image. In `ui_drawing.rs`, editing a shape's text or font size never calls `st.snapshot()`, so pressing Undo inside the Drawing editor reverts the entire shape creation rather than the text edit.

#### `M-23` — Negative values are omitted from stacked charts, and the chart data grid wipes intermediate unparseable text
- **Found By:** Kimi K3.1 Pro, MiniMax M4
- **Locations:** `src/chart.rs:325-339, 386-393`, `src/ui_chart.rs:75-88`
- **Details:** Stacked bar/column charts clamp values with `.max(0.0)`, dropping negative values. In the chart editor data grid, temporary edit strings are keyed by the mutable series name (`s.name`) and reset whenever unfocused or unparseable (e.g., typing `"-"` or `"1."`).

#### `M-24` — Cross-tab / cross-story bugs in Accept/Reject All, comment navigation/deletion, and header/footer overlay toggles
- **Found By:** Kimi K3.1 Pro, GLM 5.4
- **Locations:** `src/editor.rs:1422-1465, 1492-1514`, `src/ui_canvas.rs:760-790`
- **Details:**
  - `all_revisions()` only inspects the active tab, whereas `accept_all()` modifies all tabs.
  - `comment_anchor` and `delete_comment` only traverse the active tab's body blocks, failing to navigate to comments in other tabs and leaving orphaned comment IDs in headers/footers/footnotes.
  - In the header/footer overlay bar (`src/ui_canvas.rs:760-790`), `sec_idx` resolves to the owning section of an inherited header rather than the section being viewed, so "Different first page" and "Link to previous" mutate the wrong section.

#### `M-25` — DOCX writer skips `<w:ins>` / `<w:del>` revision wrappers for bookmark and equation runs
- **Found By:** MiniMax M4
- **Locations:** `src/io/docx.rs:483-498`
- **Details:** `DocxWriter::run` returns early for `Inline::Bookmark` and `Inline::Equation` before emitting `<w:ins>` or `<w:del>`, losing tracked insertions/deletions of bookmarks and equations when saving to DOCX.

#### `M-26` — ODT export/import data-loss and layout bugs
- **Found By:** Qwen4 Max, Kimi K3.1 Pro, MiniMax M4
- **Locations:** `src/io/odt.rs:191-226, 291-314, 369-386, 575-577, 637-707, 853-870, 1101-1119, 1142-1149, 1201-1246, 1295-1342, 1395-1449, 1512, 1534-1536`
- **Details:**
  1. **Page margins written from header/footer margins (`src/io/odt.rs:648-663, 1402-1417`):** Exports `header_margin`/`footer_margin` as `fo:margin-top`/`fo:margin-bottom` instead of `margins.top`/`margins.bottom`; external apps (LibreOffice) render wrong top/bottom margins, and WayTypr's importer loses body margins when no header/footer exists.
  2. **Spurious section breaks (`src/io/odt.rs:1110-1119`):** Pushes a `SectionBreak` before every paragraph whose style chain references `style:master-page-name`.
  3. **Nondeterministic master page selection (`src/io/odt.rs:1512`):** Uses `rd.masters.values().next()` on a `HashMap` when no master page is named `"Standard"`.
  4. **Multi-tab collapse (`src/io/odt.rs:637-702, 1534-1536`):** Flattens all tabs into a single document body on export.
  5. **Comments (`src/io/odt.rs:291-314, 682-707, 1201-1216`):** Point annotations without `office:annotation-end` attach their comment ID to all subsequent text in the document; header/footer comment ranges (`hw.open_comments`) are never closed; comment reply threads and `resolved` status are lost on round-trip.
  6. **Tables (`src/io/odt.rs:1295-1342`):** Ignores `table:number-rows-repeated`, miscalculates `ncols` when `table:number-columns-spanned` is used without column declarations, and does not set `covered = true` for column spans unless explicit `<table:covered-table-cell/>` elements are present.
  7. **Other lost properties:** Drops `style:first-page-number` (`page_start`), `fo:break-before="column"` (`ColumnBreak`), checklist `checked` state, and image crop/rotation/brightness/contrast/sepia/recolor adjustments; preserves XML pretty-printing indentation whitespace inside text nodes.

#### `M-27` — Markdown export/import fidelity bugs
- **Found By:** All 4 models (MiniMax M4, Kimi K3.1 Pro, Qwen4 Max, GLM 5.4)
- **Locations:** `src/io/md.rs:105, 109-130, 299-307, 320-327, 346-361, 394-397, 421-423`
- **Details:**
  1. **GIF images saved with `.png` extension (`src/io/md.rs:322`):** Uses `jpg` for JPEG and `png` for all other MIME types, writing GIF bytes into `imageN.png`.
  2. **Empty paragraphs dropped (`src/io/md.rs:421-423`):** Blank paragraphs are skipped on export.
  3. **List semantics (`src/io/md.rs:109-130, 394-397`):** Nested lists reuse the outer list's `ListId` (forcing an ordered sublist inside bullets to become bullets, or vice versa); ordered list start numbers (`Tag::List(Some(start))`) are ignored on import; non-arabic and zero-padded list labels (`a.`, `i.`, `01.`) export as `1.`.
  4. **Code blocks inside table cells leak to body (`src/io/md.rs:105`):** Code block paragraphs inside a Markdown table cell are pushed to `self.blocks` instead of `self.cell_blocks`.
  5. **Missing escaping (`src/io/md.rs:299-307, 346-361`):** Inline code containing backticks, link URLs containing spaces or parentheses, and paragraph-start syntax (`1. `, `---`) are emitted unescaped.

#### `M-28` — Plain-text export duplicates headings when a TOC is present and outputs raw footnote IDs without footnote bodies
- **Found By:** GLM 5.4, Kimi K3.1 Pro
- **Locations:** `src/io/mod.rs:92-168`
- **Details:** `Block::Toc` re-emits every document heading in `.txt` export without labels or page numbers, and `Inline::FootnoteRef(id)` writes `[id]` using the internal numeric ID while omitting `tab.footnotes` entirely.

#### `M-29` — Valid UTF-16 XML parts in DOCX and ODT archives fail to parse
- **Found By:** Kimi K3.1 Pro
- **Locations:** `src/io/docx.rs:1156-1160, 2534-2542`, `src/io/odt.rs:1466-1467`
- **Details:** XML parts are converted directly via `String::from_utf8_lossy(&bytes)` without checking for UTF-16 BOMs (`0xFF 0xFE` / `0xFE 0xFF`), causing valid UTF-16 XML files to fail parsing.

---

### LOW SEVERITY

#### `L-01` — Clipboard HTML emits invalid `<h0>` tag for `Title` paragraphs
- **Found By:** All 4 models
- **Location:** `src/io/html.rs:40-43`
- **Details:** `StyleId::Title.heading_level()` returns `Some(0)`, which `para_html` formats as `<h0 style="...">...</h0>`.

#### `L-02` — `xml::esc` strips `U+FFFE`/`U+FFFF` and leaves raw `\n` in attributes, corrupting DOCX payload JSON and image alt text
- **Found By:** MiniMax M4
- **Locations:** `src/io/xml.rs:184-185`, `src/io/docx.rs:591, 1048`
- **Details:** `xml::esc` leaves literal `\n` unescaped in XML attributes (where XML attribute normalization turns `\n` into a space, losing newlines in image alt text `descr="..."`) and strips `U+FFFE`/`U+FFFF` even inside `waytype/payload.json` XML wrapping, which can break JSON string escapes.

#### `L-03` — Unknown named XML entities are silently dropped by `xml::unesc`
- **Found By:** MiniMax M4
- **Location:** `src/io/xml.rs:146-158`
- **Details:** Only `&lt;`, `&gt;`, `&amp;`, `&quot;`, `&apos;`, and numeric references (`&#...;`) are resolved; any other entity name is silently discarded.

#### `L-04` — DOCX export schema & round-trip quirks
- **Found By:** MiniMax M4, Qwen4 Max, Kimi K3.1 Pro
- **Locations:** `src/io/docx.rs:267-269, 320-322, 420-435, 483-490, 555-557, 804-813, 1678-1703`
- **Details:**
  - First-page header/footer content is dropped on save when `different_first` is `false` (`320-322`).
  - `blocks_flat` can end a container with `<w:tbl>` and no trailing `<w:p/>` (`804-813`).
  - `<w:bookmarkStart>` and `<m:oMath>` can be emitted inside `<w:hyperlink>` (`420-435, 483-490`).
  - `Inline::HorizontalRule` is exported as both a VML `<v:rect>` and a paragraph bottom border (`267-269, 555-557`), rendering as a double line in Word.
  - Comment threading (`1678-1703`) fails to attach forward-referenced replies and maps all comments missing `w14:paraId` to `""` in `by_para`.

#### `L-05` — ODT border width scaled by `0.75`, empty `text:style-name=""` on equations, and `u8` overflow on list nesting > 255
- **Found By:** Qwen4 Max, Kimi K3.1 Pro, GLM 5.4, MiniMax M4
- **Locations:** `src/io/odt.rs:363, 421, 1046, 1358`
- **Details:** ODT writer multiplies border widths in `pt` by `0.75` (and reader divides by `0.75`), making borders 25% too thin in external ODF readers; equation runs with no character style emit `text:style-name=""`; list nesting beyond 255 levels overflows `l + 1` (`u8`).

#### `L-06` — `Spell::add_word` and `Spell::ignore` remove the untrimmed word from `cache`, and spellcheck skips headers/footers/footnotes
- **Found By:** Qwen4 Max, MiniMax M4
- **Locations:** `src/spell.rs:66-73`, `src/app.rs:1278`
- **Details:** `Spell::check` keys `self.cache` by `w = word.trim_matches(|c| c == '\'' || c == '\u{2019}')`, but `add_word` and `ignore` call `self.cache.remove(word)` with the untrimmed input. Also, `app.rs:1278` only runs spellcheck on `tab.blocks`.

#### `L-07` — Equation parser and renderer recurse without a nesting depth limit
- **Found By:** Qwen4 Max, GLM 5.4, MiniMax M4
- **Locations:** `src/equation.rs:153-222`
- **Details:** Deeply nested LaTeX groups or `\frac{...}{...}` expressions can overflow the call stack.

#### `L-08` — Template artwork helpers divide by `palette.len() - 1` / `palette.len()` without guarding for `len <= 1`
- **Found By:** Qwen4 Max, MiniMax M4
- **Locations:** `src/templates.rs:191, 199`
- **Details:** `geometric_art` computes `% (palette.len() - 1)`, which would panic with division by zero if ever called with a 0- or 1-color palette.

#### `L-09` — Several keyboard shortcuts listed in the Keyboard Shortcuts dialog are not implemented
- **Found By:** Qwen4 Max
- **Locations:** `src/actions.rs:708-801`
- **Details:** `Ctrl+G` / `Ctrl+Shift+G` (Find next/previous), `Ctrl+Alt+C` / `Ctrl+Alt+V` (Copy/Paste formatting), `Alt+Shift+Up` / `Alt+Shift+Down` (Move paragraph), and `Ctrl+Space` (Clear formatting) appear in the shortcuts reference dialog but have no entries in `shortcut_table` or key handlers.

#### `L-10` — Character count includes `U+FFFC` (`OBJ`) object-replacement placeholders
- **Found By:** Qwen4 Max
- **Location:** `src/editor.rs:1571`
- **Details:** `word_count` counts `U+FFFC` placeholders for inline images and equations as characters.

#### `L-11` — Undoing back to the saved revision still marks the document dirty
- **Found By:** Kimi K3.1 Pro
- **Locations:** `src/editor.rs:144-146, 200-219`
- **Details:** `undo()` and `redo()` increment `self.rev` monotonically instead of restoring the snapshot's revision counter, so `self.rev != self.saved_rev` remains true after undoing all edits back to the saved state.

#### `L-12` — Contributors with only a first name generate malformed citations (`(, 2020)`)
- **Found By:** Kimi K3.1 Pro
- **Locations:** `src/citations.rs:20-47`
- **Details:** Single-author and two-author citation formatters unconditionally use `c.last`, producing `(, 2020)` when only `c.first` is populated.

#### `L-13` — Invalid custom print ranges silently fall back to printing every page (`1..=max`)
- **Found By:** Kimi K3.1 Pro
- **Locations:** `src/ui_dialogs.rs:1294-1315`
- **Details:** If the user selects a custom page range and enters an invalid or out-of-bounds range (e.g. `"99"` on a 5-page document), `parse_page_range` returns `out` as `(1..=max).collect()`, printing the entire document instead of showing an error.

#### `L-14` — Layout & rendering minor edge cases
- **Found By:** MiniMax M4
- **Locations:** `src/layout.rs:1020, 1358-1370, 1411-1438, 1454-1476, 1553, 1759-1763`, `src/render.rs:147, 579`, `src/io/pdf.rs:192`, `src/theme.rs:312`
- **Details:**
  - TOC dotted leader (`src/layout.rs:1759-1763`) divides by `dot_w` without guarding against `dot_w <= 0.0`.
  - `Flow::excl` (`src/layout.rs:1454-1476`) is never pruned as pages advance.
  - Tab stops use a different x-origin in `para_free` (`src/layout.rs:1020`) vs. `place_para` (`src/layout.rs:1553`).
  - Footnote number prefixes overwrite list labels on footnote paragraphs (`src/layout.rs:1411-1438`).
  - Page margins exceeding page height produce a negative content area (`src/layout.rs:1358-1370`).
  - Image crop UV rect (`src/render.rs:147`) does not clamp `l + r <= 1.0` and `t + b <= 1.0`.
  - Non-positive watermark font sizes (`<= 0`) are passed directly to egui and PDF export (`src/render.rs:579`, `src/io/pdf.rs:192`).
  - Checkbox hover circle (`src/theme.rs:312`) is painted after the checkbox border/fill, obscuring it.

#### `L-15` — Editor & I/O minor defects
- **Found By:** MiniMax M4
- **Locations:** `src/editor.rs:224-245, 1071-1084, 1146-1158`, `src/app.rs:1152`, `src/ui_canvas.rs:210-213, 1019`, `src/io/mod.rs:68-70, 88`
- **Details:**
  - `set_style` (`src/editor.rs:1071-1084`) clears `size`, `font`, `bold`, `color`, and `italic`, but leaves `underline`, `strike`, `highlight`, and `vert` untouched.
  - `indent` (`src/editor.rs:1146-1158`) checks only the first selected paragraph's list state (`is_list`) and applies that branch to all paragraphs in the selection.
  - `fix_sel` (`src/editor.rs:224-245`) does not update `page_hint`.
  - `apply_link` (`src/app.rs:1152`) ignores display-text edits when a selection spans multiple paragraphs (`s.p == e.p`).
  - Pressing `Shift+Tab` in the first cell of a table does nothing (`src/ui_canvas.rs:210-213`).
  - Comment reply timestamps use `editor::now_string()` (`src/ui_canvas.rs:1019`) instead of ISO-8601, preventing `nice_date` from formatting them.
  - `txt_read` (`src/io/mod.rs:88`) executes a no-op `l.replace('\t', "\t")`.
  - Atomic save (`src/io/mod.rs:68-70`) writes `<file>.part` in the same directory and renames, which fails if the file itself is writable but its parent directory forbids creating new files.

#### `L-16` — UI & layout performance bottlenecks on large documents
- **Found By:** MiniMax M4
- **Locations:** `src/render.rs:212-405, 614-695`, `src/editor.rs:875`, `src/ui_canvas.rs:1039`, `src/ui_home.rs:357`
- **Details:**
  - Page painting (`src/render.rs:212-405`) and `hit_test` (`src/render.rs:614-695`) scan all lines, decorations, and images across all pages linearly ($O(\text{pages} \times \text{lines})$).
  - `move_v` (`src/editor.rs:875`) recomputes the cumulative page y-offset from page 0 for every line ($O(n^2)$).
  - The Suggestions overlay (`src/ui_canvas.rs:1039`) recomputes `app.ed.all_revisions()` inside the loop for every revision card ($O(n^2)$ per frame).
  - Home screen document cards (`src/ui_home.rs:357`) parse full DOCX files synchronously on the UI thread via `crate::io::open(&path)` to generate thumbnails.
