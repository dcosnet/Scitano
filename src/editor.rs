use iced::widget::text_editor::{self, Action, Edit, Motion};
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
    pub content: text_editor::Content,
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
            content: text_editor::Content::with_text(initial_text),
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

    /// Perform `action` `count` times as a single undoable edit
    /// (used by ^K, which deletes the rest of a line one char at a time).
    pub fn edit_repeated(&mut self, action: Action, count: usize) {
        if count == 0 { return; }
        self.snapshot();
        for _ in 0..count {
            self.content.perform(action.clone());
        }
        self.is_dirty = true;
        self.parse_symbols();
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

    /// Replace the whole buffer, restoring the cursor to its previous
    /// (line, column) as closely as the Move actions allow.
    ///
    /// NOTE: iced 0.13 exposes no way to set the cursor position directly,
    /// so we rebuild the Content and re-derive the position with Move
    /// actions. The column is best-effort for lines that shrink.
    pub fn set_text(&mut self, new_text: String) {
        let (line, col) = self.content.cursor_position();
        let old_text = self.content.text();
        // Byte column → char column within that line (col is a byte offset
        // on a char boundary, enforced by cosmic-text).
        let char_col = old_text.lines()
            .nth(line)
            .map(|l| {
                let end = col.min(l.len());
                match l.get(..end) {
                    Some(prefix) => prefix.chars().count(),
                    None => 0,
                }
            })
            .unwrap_or(0);

        self.content = text_editor::Content::with_text(&new_text);
        for _ in 0..line {
            self.content.perform(Action::Move(Motion::Down));
        }
        for _ in 0..char_col {
            self.content.perform(Action::Move(Motion::Right));
        }
    }

    /// Cursor line index (0-based).
    fn cursor_line(&self) -> usize {
        self.content.cursor_position().0
    }

    /// Apply a transformation to the buffer's lines, preserving the trailing
    /// newline and restoring the cursor best-effort. Marks dirty.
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
        let (cur_line, _) = self.content.cursor_position();
        if target_line < cur_line {
            for _ in 0..cur_line.saturating_sub(target_line) {
                self.content.perform(Action::Move(Motion::Up));
            }
        } else if target_line > cur_line {
            for _ in 0..target_line.saturating_sub(cur_line) {
                self.content.perform(Action::Move(Motion::Down));
            }
        }
        self.content.perform(Action::Move(Motion::Home));
        for _ in 0..target_col {
            self.content.perform(Action::Move(Motion::Right));
        }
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
        let text = self.content.text();
        fs::write(&path, text)?;
        self.is_dirty = false;
        self.file_path = Some(path.clone());
        Ok(path.to_string_lossy().to_string())
    }

    pub fn save_as(&mut self, new_path: &str) -> Result<String, std::io::Error> {
        let path = PathBuf::from(new_path);
        let text = self.content.text();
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
        self.set_text(text);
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
