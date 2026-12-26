use crate::code_editor::{self, Action, Edit, Motion};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

// ── Symbol parser prefixes (SEI CERT/MISRA: data-driven, no nested ifs) ──
const SYMBOL_PREFIXES: &[&str] = &[
    "pub fn ", "pub struct ", "pub enum ", "pub trait ", "pub mod ",
    "fn ", "def ", "class ", "struct ", "impl ", "enum ", "trait ", "mod ",
    "macro_rules!",
];

// ── Override syntax → highlighter token map (PEP868-style table-driven) ──
const OVERRIDE_SYNTAX_MAP: &[(&str, &str)] = &[
    ("Rust", "rs"), ("Python", "py"), ("C/C++", "cpp"), ("C", "cpp"),
    ("Shell", "sh"), ("Bash", "sh"), ("JavaScript", "js"),
    ("TypeScript", "ts"), ("Markdown", "md"), ("HTML", "html"),
    ("CSS", "css"), ("JSON", "json"), ("XML", "xml"), ("YAML", "yaml"),
    ("Go", "go"), ("Ruby", "rb"), ("PHP", "php"), ("Java", "java"),
    ("C#", "cs"), ("SQL", "sql"),
];

// ── Special filename → syntax map (array, no nested ifs) ──
const SPECIAL_FILENAMES: &[(&str, &str)] = &[
    ("dockerfile", "dockerfile"), ("containerfile", "dockerfile"),
    ("nginx", "nginx"), ("apache", "apache"), ("httpd", "apache"),
];

// ── Extension → syntax map (single flat table, no nested ifs) ──
const EXT_SYNTAX_MAP: &[(&str, &str)] = &[
    ("rs", "rs"),
    ("sh", "sh"), ("bash", "sh"), ("zsh", "sh"), ("command", "sh"),
    ("ps1", "ps1"), ("psm1", "ps1"),
    ("bat", "bat"), ("cmd", "bat"), ("dosbat", "bat"),
    ("vbs", "vbs"), ("vbe", "vbs"), ("wscript", "vbs"), ("vbasic", "vbs"),
    ("conf", "ini"), ("cfg", "ini"), ("ini", "ini"),
    ("service", "ini"), ("target", "ini"),
    ("yaml", "yaml"), ("yml", "yaml"),
    ("toml", "toml"),
    ("json", "json"),
    ("xml", "xml"),
    ("html", "html"), ("htm", "html"), ("xhtml", "html"),
    ("css", "css"), ("scss", "css"), ("sass", "css"), ("less", "css"),
    ("js", "js"), ("mjs", "js"), ("cjs", "js"),
    ("ts", "ts"), ("tsx", "ts"),
    ("py", "py"), ("pyw", "py"),
    ("c", "c"), ("h", "c"),
    ("cpp", "cpp"), ("hpp", "cpp"), ("cc", "cpp"), ("cxx", "cpp"), ("hxx", "cpp"),
    ("go", "go"),
    ("rb", "rb"),
    ("php", "php"), ("phtml", "php"),
    ("java", "java"),
    ("cs", "cs"),
    ("sql", "sql"),
    ("md", "md"), ("markdown", "md"),
    ("r", "r"),
    ("lua", "lua"),
    ("pl", "pl"), ("pm", "pl"),
    ("ex", "ex"), ("exs", "ex"),
    ("hs", "hs"),
    ("scala", "scala"),
    ("swift", "swift"),
    ("kt", "kt"), ("kts", "kt"),
    ("dart", "dart"),
];

/// Line comment token by syntax token (used by Comment/Uncomment Line).
const COMMENT_TOKENS: &[(&str, &str)] = &[
    ("rs", "// "), ("c", "// "), ("cpp", "// "), ("java", "// "),
    ("cs", "// "), ("go", "// "), ("kt", "// "), ("swift", "// "),
    ("dart", "// "), ("scala", "// "), ("ts", "// "), ("js", "// "),
    ("php", "// "),
    ("py", "# "), ("sh", "# "), ("rb", "# "), ("pl", "# "), ("r", "# "),
    ("yaml", "# "), ("toml", "# "), ("ini", "# "), ("bat", "rem "),
    ("ps1", "# "), ("dockerfile", "# "), ("makefile", "# "),
    ("lua", "-- "), ("sql", "-- "), ("hs", "-- "), ("ex", "# "),
];

/// Maximum undo snapshots retained per tab.
const HISTORY_LIMIT: usize = 200;
/// Maximum total bytes of undo snapshots retained per tab (bounded memory).
const HISTORY_MAX_BYTES: usize = 10 * 1024 * 1024; // 10 MB

/// A tab whose symbols are prefixed with a comment token on Comment Line.
/// Also used to detect the indent width for Increase/Decrease Indent.
const INDENT_WIDTH: usize = 4;

pub struct EditorTab {
    pub title: String,
    pub content: code_editor::Content,
    pub is_dirty: bool,
    pub file_path: Option<PathBuf>,
    pub override_syntax: Option<String>,
    pub symbols: Vec<(usize, String)>,
    pub bookmarks: Vec<usize>,
    /// Undo stack of full-buffer snapshots (bounded by HISTORY_* limits).
    undo_stack: Vec<String>,
    /// Redo stack of full-buffer snapshots (bounded by HISTORY_* limits).
    redo_stack: Vec<String>,
}

impl EditorTab {
    pub fn new(title: &str, initial_text: &str) -> Self {
        let mut tab = Self {
            title: title.to_string(),
            content: code_editor::Content::with_text(initial_text),
            is_dirty: false,
            file_path: None,
            override_syntax: None,
            symbols: vec![],
            bookmarks: vec![],
            undo_stack: vec![],
            redo_stack: vec![],
        };
        tab.parse_symbols();
        tab
    }

    // ── History-aware editing ────────────────────────────────────────

    /// True for actions that change the buffer text. Clipboard Cut/Paste
    /// arrive as Edit::Delete / Edit::Paste bindings, so Edit(_) covers them.
    fn action_changes_text(action: &Action) -> bool {
        matches!(action, Action::Edit(_))
    }

    /// Record an undo snapshot before an edit, and clear the redo stack.
    fn snapshot(&mut self) {
        self.undo_stack.push(self.content.text());
        self.redo_stack.clear();
        // Bound entry count
        if self.undo_stack.len() > HISTORY_LIMIT {
            let drain_count = self.undo_stack.len().saturating_sub(HISTORY_LIMIT);
            self.undo_stack.drain(..drain_count);
        }
        // Bound total bytes (SEI CERT/MISRA: bounded memory)
        let mut total_bytes: usize = self.undo_stack.iter().map(|s| s.len()).sum();
        while total_bytes > HISTORY_MAX_BYTES && self.undo_stack.len() > 1 {
            total_bytes = total_bytes.saturating_sub(self.undo_stack.remove(0).len());
        }
    }

    /// Perform a text edit, recording undo history when the buffer changes.
    pub fn edit(&mut self, action: Action) {
        let changes_text = Self::action_changes_text(&action);
        if changes_text {
            self.snapshot();
        }
        self.content.perform(action);
        if changes_text {
            self.is_dirty = true;
            self.parse_symbols();
        }
    }

    /// Undo the last edit. Returns true if a change was applied.
    pub fn undo(&mut self) -> bool {
        match self.undo_stack.pop() {
            Some(prev) => {
                self.redo_stack.push(self.content.text());
                self.set_text(prev);
                self.is_dirty = true;
                self.parse_symbols();
                true
            }
            None => false,
        }
    }

    /// Redo the last undone edit. Returns true if a change was applied.
    pub fn redo(&mut self) -> bool {
        match self.redo_stack.pop() {
            Some(next) => {
                self.undo_stack.push(self.content.text());
                self.set_text(next);
                self.is_dirty = true;
                self.parse_symbols();
                true
            }
            None => false,
        }
    }

    /// Replace the whole buffer in place. The cursor keeps its (line,
    /// column) as far as the new text allows; folds and the CRLF mode stay.
    pub fn set_text(&mut self, new_text: String) {
        self.content.set_text(&new_text);
    }

    /// Cursor line index (0-based).
    fn cursor_line(&self) -> usize {
        self.content.cursor_position().0
    }

    /// Apply a transformation to the buffer's lines, preserving the trailing
    /// newline and the cursor's (line, column). Records one undo step and
    /// marks the buffer dirty when the text changes.
    fn map_lines<F>(&mut self, f: F)
    where
        F: FnOnce(Vec<String>) -> Vec<String>,
    {
        let text = self.content.text();
        let had_trailing_nl = text.ends_with('\n');
        let mut lines: Vec<String> = text.lines().map(String::from).collect();
        if lines.is_empty() {
            lines.push(String::new());
        }
        let lines = f(lines);
        let new_text = lines.join("\n") + if had_trailing_nl { "\n" } else { "" };
        if new_text == text {
            return;
        }
        // One undo step per line operation.
        self.snapshot();
        self.set_text(new_text);
        self.is_dirty = true;
        self.parse_symbols();
    }

    // ── Line operations (Edit menu) ──────────────────────────────────

    /// Delete the line the cursor is on (last line collapses to empty).
    pub fn delete_line(&mut self) {
        let line = self.cursor_line();
        self.map_lines(move |mut lines| {
            if line < lines.len() {
                lines.remove(line);
            }
            if lines.is_empty() {
                lines.push(String::new());
            }
            lines
        });
        // set_text restores the old (line, col); clamp visually by moving
        // the cursor to Home on whatever line it landed on.
        self.content.perform(Action::Move(Motion::Home));
    }

    /// Duplicate the line the cursor is on, inserting the copy below it.
    pub fn duplicate_line(&mut self) {
        let line = self.cursor_line();
        self.map_lines(move |mut lines| {
            if let Some(copy) = lines.get(line).cloned() {
                let insert_at = line.saturating_add(1).min(lines.len());
                lines.insert(insert_at, copy);
            }
            lines
        });
    }

    /// Swap the current line with the previous one (no-op on line 0).
    pub fn transpose_line(&mut self) {
        let line = self.cursor_line();
        self.map_lines(move |mut lines| {
            if line > 0 && line < lines.len() {
                lines.swap(line.saturating_sub(1), line);
            }
            lines
        });
    }

    /// Prepend the comment token for this buffer's syntax to the current
    /// line (skipped when the line is blank or already commented).
    pub fn comment_line(&mut self) {
        let token = comment_token(self.get_syntax()).to_string();
        let line = self.cursor_line();
        self.map_lines(move |mut lines| {
            if let Some(l) = lines.get_mut(line) {
                let trimmed = l.trim_start();
                if !trimmed.is_empty() && !trimmed.starts_with(token.trim()) {
                    l.insert_str(0, &token);
                }
            }
            lines
        });
    }

    /// Remove the comment token from the start of the current line, if present.
    pub fn uncomment_line(&mut self) {
        let token = comment_token(self.get_syntax()).trim().to_string();
        let line = self.cursor_line();
        self.map_lines(move |mut lines| {
            if let Some(l) = lines.get_mut(line) {
                let indent_len = l.len().saturating_sub(l.trim_start().len());
                let (indent, rest) = l.split_at(indent_len);
                if rest.starts_with(&token) {
                    let after = rest.get(token.len()..).unwrap_or("");
                    let after = after.strip_prefix(' ').unwrap_or(after);
                    *l = format!("{}{}", indent, after);
                }
            }
            lines
        });
    }

    /// Increase the indent of the current line by INDENT_WIDTH spaces.
    pub fn increase_indent(&mut self) {
        let line = self.cursor_line();
        self.map_lines(move |mut lines| {
            if let Some(l) = lines.get_mut(line) {
                if !l.is_empty() {
                    l.insert_str(0, &" ".repeat(INDENT_WIDTH));
                }
            }
            lines
        });
    }

    /// Decrease the indent of the current line by up to INDENT_WIDTH spaces.
    pub fn decrease_indent(&mut self) {
        let line = self.cursor_line();
        self.map_lines(move |mut lines| {
            if let Some(l) = lines.get_mut(line) {
                let leading = l.len().saturating_sub(l.trim_start_matches(' ').len());
                let remove = leading.min(INDENT_WIDTH);
                l.drain(..remove);
            }
            lines
        });
    }

    /// Uppercase the selection if any, else the current line.
    /// Returns false when there was nothing to transform.
    pub fn apply_upper_case(&mut self) -> bool {
        self.transform_selection_or_line(|s| s.to_uppercase())
    }

    /// Lowercase the selection if any, else the current line.
    /// Returns false when there was nothing to transform.
    pub fn apply_lower_case(&mut self) -> bool {
        self.transform_selection_or_line(|s| s.to_lowercase())
    }

    fn transform_selection_or_line<F>(&mut self, f: F) -> bool
    where
        F: Fn(String) -> String,
    {
        match self.content.selection() {
            Some(sel) if !sel.is_empty() => {
                self.edit(Action::Edit(Edit::Paste(Arc::new(f(sel)))));
                true
            }
            _ => {
                let line = self.cursor_line();
                let mut applied = false;
                self.map_lines(|mut lines| {
                    if let Some(l) = lines.get_mut(line) {
                        if !l.is_empty() {
                            *l = f(l.clone());
                            applied = true;
                        }
                    }
                    lines
                });
                applied
            }
        }
    }

    /// Insert text at the cursor (used by Insert Timestamp).
    pub fn insert_text(&mut self, text: &str) {
        self.edit(Action::Edit(Edit::Paste(Arc::new(text.to_string()))));
    }

    // ── Find helpers (cursor moves only, no rebuild) ─────────────────

    // ── Find helpers (cursor moves only, no rebuild) ─────────────────

    /// Replace every occurrence of `query` with `replacement`.
    /// Returns the number of replacements made.
    pub fn replace_all(&mut self, query: &str, replacement: &str) -> usize {
        if query.is_empty() { return 0; }
        let text = self.content.text();
        let count = text.matches(query).count();
        if count == 0 { return 0; }
        self.set_text(text.replace(query, replacement));
        self.is_dirty = true;
        self.parse_symbols();
        count
    }

    /// Replace the first occurrence of `query` at or after the cursor
    /// (wrapping). Returns true when a replacement was made.
    pub fn replace_next(&mut self, query: &str, replacement: &str) -> bool {
        if query.is_empty() { return false; }
        let qchars: Vec<char> = query.chars().collect();
        let rchars: Vec<char> = replacement.chars().collect();
        let (cl, cc, char_lines) = {
            let text = self.content.text();
            let grid: Vec<Vec<char>> = text.lines().map(|l| l.chars().collect()).collect();
            let (cl, cc) = self.content.cursor_position();
            let cc = grid.get(cl).map(|l| crate::editor::char_col_of(l, cc)).unwrap_or(0);
            (cl, cc, grid)
        };
        // First match strictly after the cursor, wrapping to the top.
        let ordered: Vec<(usize, usize)> = char_lines.iter().enumerate()
            .flat_map(|(l, line)| {
                let q = qchars.clone();
                let skip = if l == cl { cc } else { 0 };
                line.windows(q.len().max(1))
                    .enumerate()
                    .skip(skip)
                    .filter(move |(_, w)| *w == q.as_slice())
                    .map(move |(c, _)| (l, c))
            })
            .collect();
        let wrap: Vec<(usize, usize)> = char_lines.iter().enumerate()
            .flat_map(|(l, line)| {
                let q = qchars.clone();
                line.windows(q.len().max(1))
                    .enumerate()
                    .filter(move |(_, w)| *w == q.as_slice())
                    .map(move |(c, _)| (l, c))
            })
            .take(1)
            .collect();
        let target = ordered.first().copied().or_else(|| wrap.first().copied());
        let Some((l, c)) = target else { return false; };

        // Splice the replacement into that line's char grid, then rebuild
        // the whole buffer from the (only marginally changed) grid.
        let mut new_lines = char_lines;
        if let Some(line) = new_lines.get_mut(l) {
            let end = (c.saturating_add(qchars.len())).min(line.len());
            line.splice(c..end, rchars.iter().copied());
        }
        let had_trailing_nl = self.content.text().ends_with('\n');
        let new_text: String = new_lines.iter()
            .map(|l| l.iter().collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        let new_text = new_text + if had_trailing_nl { "\n" } else { "" };
        self.set_text(new_text);
        self.is_dirty = true;
        self.parse_symbols();
        self.move_cursor_to(l, c.saturating_add(rchars.len()));
        true
    }

    /// Move the cursor to the given (line, char_column), clamped to the
    /// buffer. Line 0-based, column char-based.
    pub fn move_cursor_to(&mut self, target_line: usize, target_col: usize) {
        let byte_col = self
            .content
            .line(target_line)
            .map(|l| l.char_indices().nth(target_col).map_or(l.len(), |(b, _)| b))
            .unwrap_or(0);
        self.content.set_cursor(target_line, byte_col);
    }

    /// ^J Justify: reflow the paragraph around the cursor (the run of
    /// non-blank lines) to `width` columns, nano style. The first line's
    /// indentation is kept for the first line, the second line's for the
    /// rest. Returns false when the cursor is on a blank line.
    pub fn justify(&mut self, width: usize) -> bool {
        let line = self.cursor_line();
        let text = self.content.text();
        let lines: Vec<&str> = text.split('\n').collect();
        let blank = |i: usize| lines.get(i).map_or(true, |l| l.trim().is_empty());
        if blank(line) {
            return false;
        }
        let mut start = line;
        while start > 0 && !blank(start.saturating_sub(1)) {
            start = start.saturating_sub(1);
        }
        let mut end = line;
        while !blank(end.saturating_add(1)) && end.saturating_add(1) < lines.len() {
            end = end.saturating_add(1);
        }
        let para = lines.get(start..=end).unwrap_or(&[]);
        let indent = |l: &str| l.chars().take_while(|c| *c == ' ' || *c == '\t').collect::<String>();
        let first_indent = para.first().map(|l| indent(l)).unwrap_or_default();
        let rest_indent = para.get(1).map(|l| indent(l)).unwrap_or_else(|| first_indent.clone());
        let reflowed = reflow(para, &first_indent, &rest_indent, width);
        if reflowed.iter().map(String::as_str).eq(para.iter().copied()) {
            // Already justified: put the cursor at the paragraph end, as nano does.
            self.move_cursor_to(end, usize::MAX);
            return true;
        }
        let new_end = start.saturating_add(reflowed.len()).saturating_sub(1);
        self.map_lines(move |mut all| {
            let stop = end.saturating_add(1).min(all.len());
            if start < stop {
                all.splice(start..stop, reflowed);
            }
            all
        });
        self.move_cursor_to(new_end, usize::MAX);
        true
    }

    // ── Persistence ──────────────────────────────────────────────────

    /// Parse symbols from buffer lines using prefix table.
    /// No for/while loops — uses iterator chains with functional combinators.
    pub fn parse_symbols(&mut self) {
        self.symbols = self.content.text().lines()
            .enumerate()
            .filter_map(|(i, line)| {
                let t = line.trim_start();
                let matched = SYMBOL_PREFIXES.iter().any(|p| t.starts_with(p));
                if !matched { return None; }
                let name = t
                    .split('{').next().unwrap_or(t)
                    .split('(').next().unwrap_or(t)
                    .split('!').next().unwrap_or(t)
                    .trim()
                    .to_string();
                Some((i.saturating_add(1), name))
            })
            .collect();
    }

    pub fn toggle_bookmark(&mut self, line: usize) {
        if self.bookmarks.contains(&line) {
            self.bookmarks.retain(|&b| b != line);
        } else {
            self.bookmarks.push(line);
            self.bookmarks.sort();
        }
    }

    pub fn save(&mut self) -> Result<String, std::io::Error> {
        let path = self
            .file_path
            .clone()
            .unwrap_or_else(|| PathBuf::from(&self.title));
        // The buffer's own line endings: a CRLF file stays CRLF.
        let text = self.content.text_for_disk();
        fs::write(&path, text)?;
        self.is_dirty = false;
        self.file_path = Some(path.clone());
        Ok(path.to_string_lossy().to_string())
    }

    pub fn save_as(&mut self, new_path: &str) -> Result<String, std::io::Error> {
        let path = PathBuf::from(new_path);
        let text = self.content.text_for_disk();
        fs::write(&path, text)?;
        self.is_dirty = false;
        self.file_path = Some(path.clone());
        self.title = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        Ok(path.to_string_lossy().to_string())
    }

    /// Re-read the file from disk, discarding in-memory changes.
    /// Returns an error message when there is no path or the read fails.
    pub fn reload(&mut self) -> Result<(), String> {
        let path = self.file_path.clone()
            .ok_or_else(|| "No file path. Save first (^O).".to_string())?;
        let text = fs::read_to_string(&path)
            .map_err(|e| format!("Reload failed: {}", e))?;
        // Re-detect the line endings from the file as it is now.
        let (line, col) = self.content.cursor_position();
        self.content = code_editor::Content::with_text(&text);
        self.content.set_cursor(line, col);
        self.is_dirty = false;
        self.parse_symbols();
        Ok(())
    }

    pub fn line_count(&self) -> usize {
        self.content.text().lines().count().max(1)
    }

    pub fn byte_size(&self) -> usize {
        self.content.text().len()
    }

    /// Determine syntax highlighter token from file extension or override.
    /// Fully table-driven — zero nested if/else, zero match arms on strings.
    pub fn get_syntax(&self) -> &'static str {
        // 1. Check override (O(1) lookup via iterator find)
        if let Some(ref syn) = self.override_syntax {
            return OVERRIDE_SYNTAX_MAP
                .iter()
                .find(|(k, _)| *k == syn.as_str())
                .map(|(_, v)| *v)
                .unwrap_or("txt");
        }

        let name = self.title.to_lowercase();

        // 2. Special filenames (Dockerfile, nginx, etc.)
        if let Some((_, v)) = SPECIAL_FILENAMES.iter().find(|(pat, _)| name.contains(pat)) {
            return v;
        }

        // 3. Suffix-based rules (.rc, Makefile)
        if name.ends_with("rc") { return "sh"; }
        if name.ends_with("makefile") || name == "makefile" { return "makefile"; }

        // 4. Extension lookup from flat table
        name.split('.')
            .next_back()
            .and_then(|ext| EXT_SYNTAX_MAP.iter().find(|(k, _)| *k == ext))
            .map(|(_, v)| *v)
            .unwrap_or("txt")
    }
}

/// Line comment token for a syntax token.
fn comment_token(syntax: &str) -> &'static str {
    COMMENT_TOKENS
        .iter()
        .find(|(s, _)| *s == syntax)
        .map(|(_, t)| *t)
        .unwrap_or("// ")
}

/// Convert a byte offset within a line into a char column (clamped).
/// cosmic-text cursor columns are byte offsets on char boundaries.
pub fn char_col_of(line: &[char], byte_col: usize) -> usize {
    let mut bytes = 0usize;
    let mut count = 0usize;
    for ch in line {
        if bytes >= byte_col { break; }
        bytes = bytes.saturating_add(ch.len_utf8());
        count = count.saturating_add(1);
    }
    count
}

/// Fill `para`'s words into lines of at most `width` display columns
/// (a word longer than the width gets a line of its own).
fn reflow(para: &[&str], first_indent: &str, rest_indent: &str, width: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut current = first_indent.to_string();
    let mut has_word = false;
    for word in para.iter().flat_map(|l| l.split_whitespace()) {
        let needed = current.chars().count()
            .saturating_add(usize::from(has_word))
            .saturating_add(word.chars().count());
        if has_word && needed > width {
            out.push(std::mem::replace(&mut current, rest_indent.to_string()));
            has_word = false;
        }
        if has_word {
            current.push(' ');
        }
        current.push_str(word);
        has_word = true;
    }
    out.push(current);
    out
}
