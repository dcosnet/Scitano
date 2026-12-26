//! The editing model behind [`super::CodeEditor`]: lines, cursor,
//! selection, folds, line-ending mode, scroll position and the per-line
//! syntax-highlight cache.
//!
//! Columns are byte offsets into a line, always on a `char` boundary
//! (the same convention iced's `text_editor::Content` uses, which the rest
//! of Scitano was written against). Display columns count terminal-style
//! cells: tabs expand to the next multiple of [`TAB_WIDTH`], wide (CJK)
//! characters take two.
//!
//! Folding is indentation based, so it works for every language: a line
//! heads a fold when the next non-blank line is indented deeper, and the
//! fold runs to the last line before the indentation returns to the
//! header's level. A closing `}` at the header's level stays visible.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ops::Range;

use iced::highlighter;
use iced::Color;
use iced::Point;
use iced_core::text::Highlighter as _;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthChar;

pub use iced::widget::text_editor::{Edit, Motion};

/// Tab stops, in display columns.
pub const TAB_WIDTH: usize = 4;

/// An editing or view action. The same variants as iced's
/// `text_editor::Action`, plus [`Action::ToggleFold`] for the fold margin.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Move(Motion),
    Select(Motion),
    SelectWord,
    SelectLine,
    SelectAll,
    Edit(Edit),
    /// Place the cursor at a point relative to the editor's text origin
    /// (top-left of the gutter, inside the padding).
    Click(Point),
    /// Extend the selection to a point (same origin as `Click`).
    Drag(Point),
    Scroll {
        lines: i32,
    },
    /// Fold or unfold the region headed by this line.
    ToggleFold(usize),
}

/// A position in the buffer: line index and byte column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

/// One display row: a line, and which wrapped segment of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RowRef {
    pub line: usize,
    pub seg: usize,
}

/// Geometry the widget measured at its last layout. Motions that depend
/// on the visible area (page up/down, clicks, wrapping) read it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub char_width: f32,
    pub line_height: f32,
    pub gutter_width: f32,
    /// Text columns that fit beside the gutter.
    pub text_cols: usize,
    /// Rows that fit vertically.
    pub rows: usize,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            char_width: 8.0,
            line_height: 20.0,
            gutter_width: 0.0,
            text_cols: 80,
            rows: 25,
        }
    }
}

struct View {
    top: RowRef,
    left_col: usize,
    /// Keep the cursor in view on the next draw (cleared by wheel scrolls).
    follow: bool,
    wrap: bool,
    metrics: Metrics,
}

struct HighlightCache {
    token: String,
    theme: highlighter::Theme,
    highlighter: highlighter::Highlighter,
    lines: Vec<Vec<(Range<usize>, Option<Color>)>>,
}

struct Inner {
    lines: Vec<String>,
    cursor: Pos,
    anchor: Option<Pos>,
    /// Display column Up/Down try to return to.
    goal_col: Option<usize>,
    folded: BTreeSet<usize>,
    crlf: bool,
    view: View,
    highlight: Option<HighlightCache>,
    /// First line whose cached highlighting is stale.
    stale_from: usize,
}

/// The text buffer of one editor tab.
pub struct Content(RefCell<Inner>);

impl Default for Content {
    fn default() -> Self {
        Self::with_text("")
    }
}

impl std::fmt::Debug for Content {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = self.0.borrow();
        f.debug_struct("Content")
            .field("lines", &inner.lines.len())
            .field("cursor", &inner.cursor)
            .finish()
    }
}

// ── text helpers ─────────────────────────────────────────────────────────

/// Split text into lines on `\n`, dropping a `\r` before it. A trailing
/// newline leaves an empty last line, so `join("\n")` gives the text back.
fn split_lines(text: &str) -> Vec<String> {
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect()
}

fn char_cells(c: char, at_col: usize) -> usize {
    if c == '\t' {
        TAB_WIDTH.saturating_sub(at_col % TAB_WIDTH)
    } else {
        UnicodeWidthChar::width(c).unwrap_or(0)
    }
}

/// Display column of byte `byte` in `line`, counted from byte `from`.
pub fn display_col_between(line: &str, from: usize, byte: usize) -> usize {
    let mut col = 0usize;
    for (i, c) in line.char_indices() {
        if i < from {
            continue;
        }
        if i >= byte {
            break;
        }
        col = col.saturating_add(char_cells(c, col));
    }
    col
}

/// Display column of byte `byte` in `line`.
pub fn display_col(line: &str, byte: usize) -> usize {
    display_col_between(line, 0, byte)
}

/// Byte offset in `line[from..to]` whose display column (relative to
/// `from`) is closest to `target`. `round` picks the nearer edge of the
/// character under `target` (clicks); otherwise its start (Up/Down).
fn byte_at_col(line: &str, from: usize, to: usize, target: usize, round: bool) -> usize {
    let mut col = 0usize;
    for (i, c) in line.char_indices() {
        if i < from {
            continue;
        }
        if i >= to {
            return to;
        }
        let w = char_cells(c, col);
        let end = col.saturating_add(w);
        if target < end {
            let past_half = target.saturating_sub(col).saturating_mul(2) >= w;
            return if round && past_half && w > 0 {
                i.saturating_add(c.len_utf8())
            } else {
                i
            };
        }
        col = end;
    }
    to.min(line.len())
}

/// Start bytes of the wrapped segments of `line` for `width` columns.
/// Breaks after a space when one is available in the segment.
pub fn wrap_starts(line: &str, width: usize) -> Vec<usize> {
    let mut starts = vec![0usize];
    if width == 0 {
        return starts;
    }
    let mut seg_start = 0usize;
    let mut col = 0usize;
    let mut last_break: Option<usize> = None;
    for (i, c) in line.char_indices() {
        let w = char_cells(c, col);
        if col.saturating_add(w) > width && i > seg_start {
            let at = match last_break {
                Some(b) if b > seg_start => b,
                _ => i,
            };
            starts.push(at);
            seg_start = at;
            col = display_col_between(line, at, i);
            last_break = None;
        }
        col = col.saturating_add(char_cells(c, col));
        if c == ' ' || c == '\t' {
            last_break = Some(i.saturating_add(c.len_utf8()));
        }
    }
    starts
}

fn indent_of(line: &str) -> Option<usize> {
    if line.trim().is_empty() {
        return None;
    }
    let ws: String = line
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    Some(display_col(&ws, ws.len()))
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Class {
    Space,
    Word,
    Punct,
}

fn class_of(c: char) -> Class {
    if c.is_whitespace() {
        Class::Space
    } else if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Punct
    }
}

// ── Content ──────────────────────────────────────────────────────────────

impl Content {
    /// A buffer holding `text`. A `\r\n` anywhere switches the buffer to
    /// CRLF line endings, kept when it is written back (see
    /// [`Content::text_for_disk`]).
    pub fn with_text(text: &str) -> Self {
        Self(RefCell::new(Inner {
            lines: split_lines(text),
            cursor: Pos::default(),
            anchor: None,
            goal_col: None,
            folded: BTreeSet::new(),
            crlf: text.contains("\r\n"),
            view: View {
                top: RowRef::default(),
                left_col: 0,
                follow: true,
                wrap: false,
                metrics: Metrics::default(),
            },
            highlight: None,
            stale_from: 0,
        }))
    }

    /// The text, lines joined with `\n`.
    pub fn text(&self) -> String {
        self.0.borrow().lines.join("\n")
    }

    /// The text with the buffer's own line endings, for saving.
    pub fn text_for_disk(&self) -> String {
        let inner = self.0.borrow();
        inner.lines.join(if inner.crlf { "\r\n" } else { "\n" })
    }

    pub fn uses_crlf(&self) -> bool {
        self.0.borrow().crlf
    }

    pub fn set_crlf(&mut self, crlf: bool) {
        self.0.get_mut().crlf = crlf;
    }

    pub fn line_count(&self) -> usize {
        self.0.borrow().lines.len()
    }

    pub fn line(&self, index: usize) -> Option<String> {
        self.0.borrow().lines.get(index).cloned()
    }

    /// Cursor as (line, byte column).
    pub fn cursor_position(&self) -> (usize, usize) {
        let c = self.0.borrow().cursor;
        (c.line, c.col)
    }

    /// Move the cursor to (line, byte column), clamped to the buffer and
    /// to a char boundary. Clears the selection; opens a fold hiding it.
    pub fn set_cursor(&mut self, line: usize, col: usize) {
        let inner = self.0.get_mut();
        inner.cursor = inner.clamp(Pos { line, col });
        inner.anchor = None;
        inner.goal_col = None;
        inner.reveal_cursor();
        inner.view.follow = true;
    }

    /// The selected text, if the selection is not empty.
    pub fn selection(&self) -> Option<String> {
        let inner = self.0.borrow();
        let (a, b) = inner.selection_range()?;
        Some(inner.text_between(a, b))
    }

    /// The selection as (start, end), if not empty.
    pub fn selection_range(&self) -> Option<(Pos, Pos)> {
        self.0.borrow().selection_range()
    }

    /// Replace the whole text, keeping the cursor at the same (line,
    /// column) as far as the new text allows, the folds that still head a
    /// region, and the line-ending mode (a `\r\n` in `text` turns CRLF on).
    pub fn set_text(&mut self, text: &str) {
        let inner = self.0.get_mut();
        let old_lines = std::mem::replace(&mut inner.lines, split_lines(text));
        if text.contains("\r\n") {
            inner.crlf = true;
        }
        let first_change = old_lines
            .iter()
            .zip(inner.lines.iter())
            .position(|(a, b)| a != b)
            .unwrap_or_else(|| old_lines.len().min(inner.lines.len()));
        inner.mark_stale(first_change);
        inner.cursor = inner.clamp(inner.cursor);
        inner.anchor = None;
        inner.goal_col = None;
        inner.prune_folds();
        inner.reveal_cursor();
        inner.view.follow = true;
    }

    /// Apply an action.
    pub fn perform(&mut self, action: Action) {
        self.0.get_mut().perform(action);
    }

    // ── folding ──────────────────────────────────────────────────────

    /// Last line of the fold headed by `line`, if `line` heads one.
    pub fn fold_end(&self, line: usize) -> Option<usize> {
        self.0.borrow().fold_end(line)
    }

    pub fn is_folded(&self, line: usize) -> bool {
        self.0.borrow().folded.contains(&line)
    }

    /// Fold every region. Returns how many folds are closed.
    pub fn fold_all(&mut self) -> usize {
        let inner = self.0.get_mut();
        let headers: Vec<usize> = (0..inner.lines.len())
            .filter(|l| inner.fold_end(*l).is_some())
            .collect();
        inner.folded.extend(headers);
        inner.after_fold_change();
        inner.folded.len()
    }

    pub fn unfold_all(&mut self) {
        let inner = self.0.get_mut();
        inner.folded.clear();
        inner.view.follow = true;
    }

    /// Toggle the innermost fold around the cursor. Returns the header
    /// line, or `None` when the cursor is in no fold region.
    pub fn toggle_fold_at_cursor(&mut self) -> Option<usize> {
        let inner = self.0.get_mut();
        let line = inner.cursor.line;
        let header = (0..=line)
            .rev()
            .find(|h| inner.fold_end(*h).is_some_and(|e| *h == line || e >= line))?;
        inner.toggle_fold(header);
        Some(header)
    }

    // ── view state, used by the widget ───────────────────────────────

    pub(crate) fn set_view_metrics(&self, metrics: Metrics, wrap: bool) {
        let mut inner = self.0.borrow_mut();
        if inner.view.metrics != metrics || inner.view.wrap != wrap {
            inner.view.metrics = metrics;
            inner.view.wrap = wrap;
            inner.view.follow = true;
            let top = inner.view.top;
            inner.view.top = inner.row_of_pos(Pos {
                line: top.line,
                col: 0,
            });
        }
    }

    pub(crate) fn metrics(&self) -> Metrics {
        self.0.borrow().view.metrics
    }

    /// Scroll so the cursor is visible if a cursor action asked for it,
    /// then return the visible rows from the top.
    pub(crate) fn visible_rows(&self) -> (Vec<(RowRef, Range<usize>)>, usize) {
        let mut inner = self.0.borrow_mut();
        if inner.view.follow {
            inner.scroll_to_cursor();
            inner.view.follow = false;
        }
        let rows = inner.view.metrics.rows.max(1);
        let mut out = Vec::with_capacity(rows);
        let mut r = Some(inner.view.top);
        while let Some(row) = r {
            if out.len() >= rows {
                break;
            }
            out.push((row, inner.segment_range(row)));
            r = inner.next_row(row);
        }
        (out, inner.view.left_col)
    }

    pub(crate) fn cursor(&self) -> Pos {
        self.0.borrow().cursor
    }

    /// Highlight spans of `line` for the given syntax token and theme,
    /// filling the cache sequentially up to that line.
    pub(crate) fn highlight_spans(
        &self,
        line: usize,
        token: &str,
        theme: highlighter::Theme,
    ) -> Vec<(Range<usize>, Option<Color>)> {
        let mut guard = self.0.borrow_mut();
        let inner = &mut *guard;
        let settings = highlighter::Settings {
            theme,
            token: token.to_string(),
        };
        let rebuild = inner
            .highlight
            .as_ref()
            .map_or(true, |h| h.token != token || h.theme != theme);
        if rebuild {
            inner.highlight = Some(HighlightCache {
                token: token.to_string(),
                theme,
                highlighter: highlighter::Highlighter::new(&settings),
                lines: Vec::new(),
            });
            inner.stale_from = usize::MAX;
        }
        let Some(cache) = inner.highlight.as_mut() else {
            return Vec::new();
        };
        if inner.stale_from < cache.lines.len() {
            cache.highlighter.change_line(inner.stale_from);
            let restart = cache.highlighter.current_line();
            cache.lines.truncate(restart);
        }
        inner.stale_from = usize::MAX;
        if cache.lines.len() != cache.highlighter.current_line() {
            cache.highlighter.change_line(cache.lines.len());
            cache.lines.truncate(cache.highlighter.current_line());
        }
        while cache.lines.len() <= line {
            let Some(text) = inner.lines.get(cache.lines.len()) else {
                break;
            };
            let spans = cache
                .highlighter
                .highlight_line(text)
                .map(|(range, h)| (range, h.to_format().color))
                .collect();
            cache.lines.push(spans);
        }
        cache.lines.get(line).cloned().unwrap_or_default()
    }
}

impl Inner {
    fn clamp(&self, p: Pos) -> Pos {
        let last = self.lines.len().saturating_sub(1);
        let line = p.line.min(last);
        let text = self.lines.get(line).map(String::as_str).unwrap_or("");
        let mut col = p.col.min(text.len());
        while col > 0 && !text.is_char_boundary(col) {
            col = col.saturating_sub(1);
        }
        Pos { line, col }
    }

    fn line_str(&self, line: usize) -> &str {
        self.lines.get(line).map(String::as_str).unwrap_or("")
    }

    fn end_pos(&self) -> Pos {
        let line = self.lines.len().saturating_sub(1);
        Pos {
            line,
            col: self.line_str(line).len(),
        }
    }

    fn mark_stale(&mut self, line: usize) {
        self.stale_from = self.stale_from.min(line);
    }

    fn selection_range(&self) -> Option<(Pos, Pos)> {
        let a = self.anchor?;
        let b = self.cursor;
        match a.cmp(&b) {
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Less => Some((a, b)),
            std::cmp::Ordering::Greater => Some((b, a)),
        }
    }

    fn text_between(&self, a: Pos, b: Pos) -> String {
        if a.line == b.line {
            return self
                .line_str(a.line)
                .get(a.col..b.col)
                .unwrap_or("")
                .to_string();
        }
        let mut out = self.line_str(a.line).get(a.col..).unwrap_or("").to_string();
        for l in a.line.saturating_add(1)..b.line {
            out.push('\n');
            out.push_str(self.line_str(l));
        }
        out.push('\n');
        out.push_str(self.line_str(b.line).get(..b.col).unwrap_or(""));
        out
    }

    // ── folds ────────────────────────────────────────────────────────

    fn fold_end(&self, header: usize) -> Option<usize> {
        let base = indent_of(self.lines.get(header)?)?;
        let mut end = None;
        for (i, l) in self.lines.iter().enumerate().skip(header.saturating_add(1)) {
            match indent_of(l) {
                None => continue,
                Some(ind) if ind > base => end = Some(i),
                Some(_) => break,
            }
        }
        end
    }

    /// Lines hidden by closed folds, as sorted, non-overlapping ranges.
    fn hidden_ranges(&self) -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = Vec::new();
        for &h in &self.folded {
            let Some(end) = self.fold_end(h) else {
                continue;
            };
            let start = h.saturating_add(1);
            match out.last_mut() {
                Some(last) if start <= last.1 => last.1 = last.1.max(end),
                _ => out.push((start, end)),
            }
        }
        out
    }

    fn hidden_range_of(&self, line: usize) -> Option<(usize, usize)> {
        self.hidden_ranges()
            .into_iter()
            .find(|(s, e)| *s <= line && line <= *e)
    }

    fn toggle_fold(&mut self, header: usize) {
        if !self.folded.remove(&header) && self.fold_end(header).is_some() {
            self.folded.insert(header);
        }
        self.after_fold_change();
    }

    /// A cursor left inside a closed fold moves to the fold's header.
    fn after_fold_change(&mut self) {
        if let Some((start, _)) = self.hidden_range_of(self.cursor.line) {
            let header = start.saturating_sub(1);
            self.cursor = Pos {
                line: header,
                col: self.line_str(header).len(),
            };
            self.anchor = None;
        }
        self.view.follow = true;
    }

    /// Drop folds that no longer head a region.
    fn prune_folds(&mut self) {
        let keep: BTreeSet<usize> = self
            .folded
            .iter()
            .copied()
            .filter(|h| self.fold_end(*h).is_some())
            .collect();
        self.folded = keep;
    }

    /// Open every closed fold that hides the cursor line.
    fn reveal_cursor(&mut self) {
        let line = self.cursor.line;
        let hiding: Vec<usize> = self
            .folded
            .iter()
            .copied()
            .filter(|h| *h < line && self.fold_end(*h).is_some_and(|e| e >= line))
            .collect();
        for h in hiding {
            self.folded.remove(&h);
        }
    }

    /// Keep fold headers on their lines after `count` lines were inserted
    /// (`inserted`) or removed below `at`.
    fn shift_folds(&mut self, at: usize, inserted: bool, count: usize) {
        if count == 0 {
            return;
        }
        let shifted: BTreeSet<usize> = self
            .folded
            .iter()
            .filter_map(|&h| {
                if h <= at {
                    Some(h)
                } else if inserted {
                    Some(h.saturating_add(count))
                } else if h > at.saturating_add(count) {
                    Some(h.saturating_sub(count))
                } else {
                    None
                }
            })
            .collect();
        self.folded = shifted;
    }

    // ── rows ─────────────────────────────────────────────────────────

    fn segments(&self, line: usize) -> Vec<usize> {
        if self.view.wrap {
            wrap_starts(self.line_str(line), self.view.metrics.text_cols)
        } else {
            vec![0]
        }
    }

    fn segment_range(&self, row: RowRef) -> Range<usize> {
        let segs = self.segments(row.line);
        let start = segs.get(row.seg).copied().unwrap_or(0);
        let end = segs
            .get(row.seg.saturating_add(1))
            .copied()
            .unwrap_or_else(|| self.line_str(row.line).len());
        start..end
    }

    fn row_of_pos(&self, p: Pos) -> RowRef {
        let segs = self.segments(p.line);
        let seg = segs.iter().rposition(|s| *s <= p.col).unwrap_or(0);
        RowRef { line: p.line, seg }
    }

    fn next_visible_line(&self, line: usize) -> Option<usize> {
        let mut next = line.saturating_add(1);
        if let Some((_, end)) = self.hidden_range_of(next) {
            next = end.saturating_add(1);
        }
        (next < self.lines.len()).then_some(next)
    }

    fn prev_visible_line(&self, line: usize) -> Option<usize> {
        let prev = line.checked_sub(1)?;
        match self.hidden_range_of(prev) {
            Some((start, _)) => Some(start.saturating_sub(1)),
            None => Some(prev),
        }
    }

    fn next_row(&self, r: RowRef) -> Option<RowRef> {
        let next_seg = r.seg.saturating_add(1);
        if next_seg < self.segments(r.line).len() {
            return Some(RowRef {
                line: r.line,
                seg: next_seg,
            });
        }
        self.next_visible_line(r.line)
            .map(|line| RowRef { line, seg: 0 })
    }

    fn prev_row(&self, r: RowRef) -> Option<RowRef> {
        if r.seg > 0 {
            return Some(RowRef {
                line: r.line,
                seg: r.seg.saturating_sub(1),
            });
        }
        let line = self.prev_visible_line(r.line)?;
        let seg = self.segments(line).len().saturating_sub(1);
        Some(RowRef { line, seg })
    }

    fn scroll_to_cursor(&mut self) {
        let rows = self.view.metrics.rows.max(1);
        let cur = self.row_of_pos(self.cursor);
        let top = self.view.top;
        let above =
            (cur.line, cur.seg) < (top.line, top.seg) || self.hidden_range_of(top.line).is_some();
        if above {
            self.view.top = cur;
        } else {
            // Count rows from the top to the cursor; scroll when past the end.
            let mut distance = 0usize;
            let mut r = top;
            while r != cur {
                match self.next_row(r) {
                    Some(n) => r = n,
                    None => break,
                }
                distance = distance.saturating_add(1);
                if distance >= rows {
                    break;
                }
            }
            if distance >= rows {
                let mut t = cur;
                for _ in 1..rows {
                    match self.prev_row(t) {
                        Some(p) => t = p,
                        None => break,
                    }
                }
                self.view.top = t;
            }
        }
        if !self.view.wrap {
            let col = display_col(self.line_str(self.cursor.line), self.cursor.col);
            let width = self.view.metrics.text_cols.max(1);
            if col < self.view.left_col {
                self.view.left_col = col;
            } else if col >= self.view.left_col.saturating_add(width) {
                self.view.left_col = col.saturating_sub(width).saturating_add(1);
            }
        } else {
            self.view.left_col = 0;
        }
    }

    // ── motions ──────────────────────────────────────────────────────

    fn goal(&self) -> usize {
        self.goal_col.unwrap_or_else(|| {
            let seg = self.segment_range(self.row_of_pos(self.cursor));
            display_col_between(self.line_str(self.cursor.line), seg.start, self.cursor.col)
        })
    }

    fn pos_in_row(&self, row: RowRef, goal: usize, round: bool) -> Pos {
        let range = self.segment_range(row);
        let text = self.line_str(row.line);
        let mut col = byte_at_col(text, range.start, range.end, goal, round);
        // Inside a wrapped line the segment end is the next row's start.
        let is_last = row.seg.saturating_add(1) >= self.segments(row.line).len();
        if !is_last && col >= range.end {
            col = text
                .get(range.start..range.end)
                .and_then(|s| s.char_indices().last())
                .map(|(i, _)| range.start.saturating_add(i))
                .unwrap_or(range.start);
        }
        Pos {
            line: row.line,
            col,
        }
    }

    fn left_of(&self, p: Pos) -> Pos {
        let text = self.line_str(p.line);
        if p.col > 0 {
            let prev = text
                .get(..p.col)
                .and_then(|s| s.grapheme_indices(true).next_back())
                .map(|(i, _)| i)
                .unwrap_or(0);
            return Pos {
                line: p.line,
                col: prev,
            };
        }
        match self.prev_visible_line(p.line) {
            Some(l) => Pos {
                line: l,
                col: self.line_str(l).len(),
            },
            None => p,
        }
    }

    fn right_of(&self, p: Pos) -> Pos {
        let text = self.line_str(p.line);
        if p.col < text.len() {
            let len = text
                .get(p.col..)
                .and_then(|s| s.graphemes(true).next())
                .map(str::len)
                .unwrap_or(1);
            return Pos {
                line: p.line,
                col: p.col.saturating_add(len),
            };
        }
        match self.next_visible_line(p.line) {
            Some(l) => Pos { line: l, col: 0 },
            None => p,
        }
    }

    /// Skip the run of word or punctuation characters under the cursor,
    /// then the blanks after it: the cursor lands on the next run.
    fn word_right(&self, p: Pos) -> Pos {
        let text = self.line_str(p.line);
        if p.col >= text.len() {
            return self.right_of(p);
        }
        let rest = text.get(p.col..).unwrap_or("");
        let first = rest.chars().next().map(class_of).unwrap_or(Class::Space);
        let run_end = if first == Class::Space {
            0
        } else {
            rest.char_indices()
                .find(|(_, c)| class_of(*c) != first)
                .map(|(i, _)| i)
                .unwrap_or(rest.len())
        };
        let after = rest.get(run_end..).unwrap_or("");
        let blanks: usize = after
            .chars()
            .take_while(|c| c.is_whitespace())
            .map(char::len_utf8)
            .sum();
        Pos {
            line: p.line,
            col: p.col.saturating_add(run_end).saturating_add(blanks),
        }
    }

    fn word_left(&self, p: Pos) -> Pos {
        if p.col == 0 {
            return self.left_of(p);
        }
        let text = self.line_str(p.line);
        let before: Vec<(usize, char)> = text.get(..p.col).unwrap_or("").char_indices().collect();
        let mut i = before.len();
        while i > 0
            && before
                .get(i.saturating_sub(1))
                .is_some_and(|(_, c)| c.is_whitespace())
        {
            i = i.saturating_sub(1);
        }
        let Some(&(_, c)) = before.get(i.saturating_sub(1)) else {
            return Pos {
                line: p.line,
                col: 0,
            };
        };
        let k = class_of(c);
        while i > 0
            && before
                .get(i.saturating_sub(1))
                .is_some_and(|(_, c)| class_of(*c) == k)
        {
            i = i.saturating_sub(1);
        }
        let col = before.get(i).map(|(b, _)| *b).unwrap_or(0);
        Pos { line: p.line, col }
    }

    fn moved(&self, motion: Motion) -> Pos {
        let p = self.cursor;
        match motion {
            Motion::Left => self.left_of(p),
            Motion::Right => self.right_of(p),
            Motion::WordLeft => self.word_left(p),
            Motion::WordRight => self.word_right(p),
            Motion::Home => Pos {
                line: p.line,
                col: 0,
            },
            Motion::End => Pos {
                line: p.line,
                col: self.line_str(p.line).len(),
            },
            Motion::DocumentStart => Pos::default(),
            Motion::DocumentEnd => self.end_pos(),
            Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown => {
                let steps = match motion {
                    Motion::PageUp | Motion::PageDown => {
                        self.view.metrics.rows.saturating_sub(1).max(1)
                    }
                    _ => 1,
                };
                let up = matches!(motion, Motion::Up | Motion::PageUp);
                let goal = self.goal();
                let mut row = self.row_of_pos(p);
                let mut moved = false;
                for _ in 0..steps {
                    let next = if up {
                        self.prev_row(row)
                    } else {
                        self.next_row(row)
                    };
                    match next {
                        Some(r) => {
                            row = r;
                            moved = true;
                        }
                        None => break,
                    }
                }
                if !moved {
                    // At the first/last row: go to the start/end of it.
                    return if up {
                        Pos {
                            line: p.line,
                            col: self.segment_range(row).start,
                        }
                    } else {
                        Pos {
                            line: p.line,
                            col: self.line_str(p.line).len(),
                        }
                    };
                }
                self.pos_in_row(row, goal, false)
            }
        }
    }

    fn point_to_pos(&self, point: Point) -> Pos {
        let m = self.view.metrics;
        let row_f = (point.y / m.line_height.max(1.0)).floor().max(0.0);
        let row_count = to_usize(row_f);
        let mut row = self.view.top;
        for _ in 0..row_count {
            match self.next_row(row) {
                Some(r) => row = r,
                None => break,
            }
        }
        let x = (point.x - m.gutter_width).max(0.0) / m.char_width.max(1.0);
        let col = to_usize(x.floor()).saturating_add(self.view.left_col);
        let frac_past_half = x.fract() >= 0.5;
        let target = if frac_past_half {
            col.saturating_add(1)
        } else {
            col
        };
        self.pos_in_row(row, target, false)
    }

    // ── edits ────────────────────────────────────────────────────────

    fn delete_range(&mut self, a: Pos, b: Pos) {
        let tail = self.line_str(b.line).get(b.col..).unwrap_or("").to_string();
        let removed = b.line.saturating_sub(a.line);
        if let Some(first) = self.lines.get_mut(a.line) {
            first.truncate(a.col);
            first.push_str(&tail);
        }
        if removed > 0 {
            let from = a.line.saturating_add(1);
            let to = b.line.saturating_add(1).min(self.lines.len());
            if from < to {
                self.lines.drain(from..to);
            }
            self.shift_folds(a.line, false, removed);
        }
        self.mark_stale(a.line);
        self.cursor = a;
        self.anchor = None;
    }

    fn delete_selection(&mut self) -> bool {
        match self.selection_range() {
            Some((a, b)) => {
                self.delete_range(a, b);
                true
            }
            None => {
                self.anchor = None;
                false
            }
        }
    }

    fn insert_str(&mut self, s: &str) {
        let normalized = s.replace("\r\n", "\n").replace('\r', "\n");
        let p = self.cursor;
        let current = self.line_str(p.line).to_string();
        let (before, after) = current.split_at(p.col.min(current.len()));
        let parts: Vec<&str> = normalized.split('\n').collect();
        let added = parts.len().saturating_sub(1);
        let mut new_lines: Vec<String> = Vec::with_capacity(parts.len());
        for (i, part) in parts.iter().enumerate() {
            let mut l = String::new();
            if i == 0 {
                l.push_str(before);
            }
            l.push_str(part);
            new_lines.push(l);
        }
        let last_len = new_lines.last().map(String::len).unwrap_or(0);
        if let Some(last) = new_lines.last_mut() {
            last.push_str(after);
        }
        let at = p.line.min(self.lines.len());
        let end = at.saturating_add(1).min(self.lines.len());
        self.lines.splice(at..end, new_lines);
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        self.shift_folds(p.line, true, added);
        self.mark_stale(p.line);
        self.cursor = Pos {
            line: p.line.saturating_add(added),
            col: last_len,
        };
    }

    fn edit(&mut self, edit: Edit) {
        match edit {
            Edit::Insert(c) => {
                self.delete_selection();
                self.insert_str(c.encode_utf8(&mut [0u8; 4]));
            }
            Edit::Paste(text) => {
                self.delete_selection();
                self.insert_str(&text);
            }
            Edit::Enter => {
                self.delete_selection();
                self.insert_str("\n");
            }
            Edit::Backspace => {
                if !self.delete_selection() {
                    let start = self.left_of_any(self.cursor);
                    self.delete_range(start, self.cursor);
                }
            }
            Edit::Delete => {
                if !self.delete_selection() {
                    let end = self.right_of_any(self.cursor);
                    let start = self.cursor;
                    self.delete_range(start, end);
                }
            }
        }
        self.prune_folds();
        self.reveal_cursor();
    }

    /// Like `left_of`, but steps into hidden lines (edits work on text).
    fn left_of_any(&self, p: Pos) -> Pos {
        if p.col == 0 {
            return match p.line.checked_sub(1) {
                Some(l) => Pos {
                    line: l,
                    col: self.line_str(l).len(),
                },
                None => p,
            };
        }
        self.left_of(p)
    }

    fn right_of_any(&self, p: Pos) -> Pos {
        if p.col >= self.line_str(p.line).len() {
            let next = p.line.saturating_add(1);
            return if next < self.lines.len() {
                Pos { line: next, col: 0 }
            } else {
                p
            };
        }
        self.right_of(p)
    }

    fn word_bounds(&self, p: Pos) -> (Pos, Pos) {
        let text = self.line_str(p.line);
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let idx = chars
            .iter()
            .position(|(b, _)| *b >= p.col)
            .unwrap_or(chars.len());
        let Some(&(_, c)) = chars.get(idx).or_else(|| chars.last()) else {
            return (p, p);
        };
        let k = class_of(c);
        let mut s = idx.min(chars.len().saturating_sub(1));
        while s > 0
            && chars
                .get(s.saturating_sub(1))
                .is_some_and(|(_, c)| class_of(*c) == k)
        {
            s = s.saturating_sub(1);
        }
        let mut e = idx.min(chars.len().saturating_sub(1));
        while chars.get(e).is_some_and(|(_, c)| class_of(*c) == k) {
            e = e.saturating_add(1);
        }
        let start = chars.get(s).map(|(b, _)| *b).unwrap_or(0);
        let end = chars.get(e).map(|(b, _)| *b).unwrap_or(text.len());
        (
            Pos {
                line: p.line,
                col: start,
            },
            Pos {
                line: p.line,
                col: end,
            },
        )
    }

    fn perform(&mut self, action: Action) {
        let keeps_goal = matches!(
            action,
            Action::Move(Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown)
                | Action::Select(Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown)
        );
        let goal = keeps_goal.then(|| self.goal());
        match action {
            Action::Move(m) => {
                let collapse = self.selection_range();
                self.cursor = match (collapse, m) {
                    (Some((a, _)), Motion::Left) => a,
                    (Some((_, b)), Motion::Right) => b,
                    _ => self.moved(m),
                };
                self.anchor = None;
            }
            Action::Select(m) => {
                if self.anchor.is_none() {
                    self.anchor = Some(self.cursor);
                }
                self.cursor = self.moved(m);
            }
            Action::SelectWord => {
                let (a, b) = self.word_bounds(self.cursor);
                self.anchor = Some(a);
                self.cursor = b;
            }
            Action::SelectLine => {
                let line = self.cursor.line;
                self.anchor = Some(Pos { line, col: 0 });
                let next = line.saturating_add(1);
                self.cursor = if next < self.lines.len() {
                    Pos { line: next, col: 0 }
                } else {
                    Pos {
                        line,
                        col: self.line_str(line).len(),
                    }
                };
            }
            Action::SelectAll => {
                self.anchor = Some(Pos::default());
                self.cursor = self.end_pos();
            }
            Action::Edit(e) => self.edit(e),
            Action::Click(point) => {
                let p = self.point_to_pos(point);
                self.cursor = p;
                self.anchor = Some(p);
            }
            Action::Drag(point) => {
                if self.anchor.is_none() {
                    self.anchor = Some(self.cursor);
                }
                self.cursor = self.point_to_pos(point);
            }
            Action::Scroll { lines } => {
                let mut top = self.view.top;
                for _ in 0..lines.unsigned_abs() {
                    let next = if lines < 0 {
                        self.prev_row(top)
                    } else {
                        self.next_row(top)
                    };
                    match next {
                        Some(r) => top = r,
                        None => break,
                    }
                }
                self.view.top = top;
                return;
            }
            Action::ToggleFold(line) => {
                self.toggle_fold(line);
                return;
            }
        }
        self.cursor = self.clamp(self.cursor);
        self.goal_col = goal;
        self.view.follow = true;
    }
}

/// Non-negative, finite pixel ratio → index. Truncation is the intent.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_usize(v: f32) -> usize {
    if v.is_finite() && v > 0.0 {
        v as usize
    } else {
        0
    }
}

#[cfg(test)]
pub(crate) fn edit_arc(text: &str) -> Edit {
    Edit::Paste(std::sync::Arc::new(text.to_string()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn content(text: &str) -> Content {
        Content::with_text(text)
    }

    #[test]
    fn text_round_trips_and_crlf_is_kept() {
        let c = content("a\nb\n");
        assert_eq!(c.text(), "a\nb\n");
        assert!(!c.uses_crlf());
        let c = content("a\r\nb\r\n");
        assert_eq!(c.text(), "a\nb\n");
        assert!(c.uses_crlf());
        assert_eq!(c.text_for_disk(), "a\r\nb\r\n");
    }

    #[test]
    fn set_text_keeps_crlf_and_cursor() {
        let mut c = content("one\r\ntwo\r\n");
        c.set_cursor(1, 2);
        c.set_text("one\ntwo changed\n");
        assert!(c.uses_crlf(), "undo snapshots are LF; the file stays CRLF");
        assert_eq!(c.cursor_position(), (1, 2));
    }

    #[test]
    fn typing_enter_backspace_delete() {
        let mut c = content("ab");
        c.set_cursor(0, 1);
        c.perform(Action::Edit(Edit::Insert('X')));
        assert_eq!(c.text(), "aXb");
        c.perform(Action::Edit(Edit::Enter));
        assert_eq!(c.text(), "aX\nb");
        assert_eq!(c.cursor_position(), (1, 0));
        c.perform(Action::Edit(Edit::Backspace));
        assert_eq!(c.text(), "aXb");
        assert_eq!(c.cursor_position(), (0, 2));
        c.perform(Action::Edit(Edit::Delete));
        assert_eq!(c.text(), "aX");
    }

    #[test]
    fn paste_multiline_and_replace_selection() {
        let mut c = content("hello world");
        c.set_cursor(0, 6);
        c.perform(Action::Select(Motion::End));
        assert_eq!(c.selection().as_deref(), Some("world"));
        c.perform(Action::Edit(edit_arc("there\r\nfriend")));
        assert_eq!(c.text(), "hello there\nfriend");
        assert_eq!(c.cursor_position(), (1, 6));
    }

    #[test]
    fn graphemes_move_as_one() {
        let mut c = content("e\u{301}x");
        c.perform(Action::Move(Motion::Right));
        assert_eq!(c.cursor_position(), (0, 3));
        c.perform(Action::Edit(Edit::Backspace));
        assert_eq!(c.text(), "x");
    }

    #[test]
    fn up_down_keep_goal_column() {
        let mut c = content("abcdef\nab\nabcdef");
        c.set_cursor(0, 5);
        c.perform(Action::Move(Motion::Down));
        assert_eq!(c.cursor_position(), (1, 2));
        c.perform(Action::Move(Motion::Down));
        assert_eq!(c.cursor_position(), (2, 5));
        c.perform(Action::Move(Motion::Up));
        c.perform(Action::Move(Motion::Up));
        assert_eq!(c.cursor_position(), (0, 5));
    }

    #[test]
    fn word_motions() {
        let mut c = content("foo  bar.baz");
        c.perform(Action::Move(Motion::WordRight));
        assert_eq!(c.cursor_position(), (0, 5));
        c.perform(Action::Move(Motion::WordRight));
        assert_eq!(c.cursor_position(), (0, 8));
        c.perform(Action::Move(Motion::WordLeft));
        assert_eq!(c.cursor_position(), (0, 5));
        c.perform(Action::Move(Motion::WordLeft));
        assert_eq!(c.cursor_position(), (0, 0));
    }

    #[test]
    fn select_word_line_all() {
        let mut c = content("alpha beta\ngamma");
        c.set_cursor(0, 7);
        c.perform(Action::SelectWord);
        assert_eq!(c.selection().as_deref(), Some("beta"));
        c.perform(Action::SelectLine);
        assert_eq!(c.selection().as_deref(), Some("alpha beta\n"));
        c.perform(Action::SelectAll);
        assert_eq!(c.selection().as_deref(), Some("alpha beta\ngamma"));
    }

    #[test]
    fn tabs_and_wide_chars_in_display_columns() {
        assert_eq!(display_col("\tx", 1), 4);
        assert_eq!(display_col("ab\tx", 3), 4);
        assert_eq!(display_col("日本x", "日本".len()), 4);
    }

    #[test]
    fn wrap_breaks_after_spaces() {
        assert_eq!(wrap_starts("aaaa bbbb cccc", 10), vec![0, 10]);
        assert_eq!(wrap_starts("abcdefghij", 4), vec![0, 4, 8]);
        assert_eq!(wrap_starts("short", 10), vec![0]);
    }

    #[test]
    fn wrapped_rows_move_by_row() {
        let mut c = content("aaaa bbbb cccc\nz");
        c.set_view_metrics(
            Metrics {
                text_cols: 10,
                ..Metrics::default()
            },
            true,
        );
        c.set_cursor(0, 2);
        c.perform(Action::Move(Motion::Down));
        assert_eq!(
            c.cursor_position(),
            (0, 12),
            "second segment of the same line"
        );
        c.perform(Action::Move(Motion::Down));
        assert_eq!(c.cursor_position(), (1, 1));
    }

    const CODE: &str = "fn a() {\n    one\n    if x {\n        two\n    }\n}\nfn b() {}\n";

    #[test]
    fn indentation_folds() {
        let c = content(CODE);
        assert_eq!(c.fold_end(0), Some(4));
        assert_eq!(c.fold_end(2), Some(3));
        assert_eq!(c.fold_end(1), None);
        assert_eq!(c.fold_end(6), None);
    }

    #[test]
    fn folded_lines_are_skipped_and_revealed() {
        let mut c = content(CODE);
        c.perform(Action::ToggleFold(0));
        assert!(c.is_folded(0));
        c.set_cursor(0, 0);
        c.perform(Action::Move(Motion::Down));
        assert_eq!(c.cursor_position().0, 5, "lines 1..=4 are hidden");
        c.perform(Action::Move(Motion::Up));
        assert_eq!(c.cursor_position().0, 0);
        // Going to a hidden line opens the fold.
        c.set_cursor(3, 0);
        assert!(!c.is_folded(0));
    }

    #[test]
    fn fold_all_unfold_all_and_toggle_current() {
        let mut c = content(CODE);
        assert_eq!(c.fold_all(), 2);
        c.unfold_all();
        assert!(!c.is_folded(0));
        c.set_cursor(3, 0);
        assert_eq!(c.toggle_fold_at_cursor(), Some(2));
        assert!(c.is_folded(2));
        assert_eq!(c.cursor_position().0, 2, "cursor moves to the header");
        assert_eq!(c.toggle_fold_at_cursor(), Some(2));
        assert!(!c.is_folded(2));
    }

    #[test]
    fn folds_follow_inserted_lines() {
        let mut c = content(CODE);
        c.perform(Action::ToggleFold(2));
        c.set_cursor(0, 0);
        c.perform(Action::Edit(Edit::Insert('\n')));
        assert!(c.is_folded(3), "header moved down with its line");
        assert!(!c.is_folded(2));
    }

    #[test]
    fn click_maps_to_row_and_column() {
        let mut c = content("hello\nworld");
        c.set_view_metrics(
            Metrics {
                char_width: 10.0,
                line_height: 20.0,
                gutter_width: 30.0,
                text_cols: 40,
                rows: 10,
            },
            false,
        );
        c.perform(Action::Click(Point::new(30.0 + 26.0, 25.0)));
        assert_eq!(c.cursor_position(), (1, 3), "2.6 columns rounds to 3");
        c.perform(Action::Drag(Point::new(30.0 + 100.0, 25.0)));
        assert_eq!(c.selection().as_deref(), Some("ld"));
    }

    #[test]
    fn page_down_scrolls_view() {
        let text: String = (0..100).map(|i| format!("line {i}\n")).collect();
        let mut c = content(&text);
        c.set_view_metrics(
            Metrics {
                rows: 10,
                ..Metrics::default()
            },
            false,
        );
        c.perform(Action::Move(Motion::PageDown));
        assert_eq!(c.cursor_position().0, 9);
        let (rows, _) = c.visible_rows();
        assert!(rows.iter().any(|(r, _)| r.line == 9));
        c.perform(Action::Move(Motion::PageDown));
        let (rows, _) = c.visible_rows();
        assert_eq!(rows.last().unwrap().0.line, 18);
    }

    #[test]
    fn highlight_cache_invalidates_from_the_edit() {
        let mut c = content("let a = 1;\nlet b = 2;\n");
        let theme = highlighter::Theme::SolarizedDark;
        let before = c.highlight_spans(1, "rs", theme);
        assert!(!before.is_empty());
        c.set_cursor(1, 0);
        c.perform(Action::Edit(edit_arc("// ")));
        let after = c.highlight_spans(1, "rs", theme);
        assert_ne!(before, after, "line 1 re-highlighted as a comment");
    }
}
