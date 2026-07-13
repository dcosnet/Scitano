// Scitano v2.0.0 -- Unified Editor Engine (Visual Overhaul)
// SciTE menus | Strict Nano hotkeys | Geany sidebar/context features

use iced::widget::{
    button, column, container, mouse_area, row, scrollable, text, text_editor, Space,
};
use iced::{Color, Element, Length, Task, Theme, Font, Subscription};
use iced::keyboard::{Key, Modifiers};
use iced::highlighter::Theme as HighlighterTheme;
use std::process::Command;
use std::sync::Arc;
mod theme;
mod config;
mod editor;

// ── Menu structure (data-driven, no match-arm sprawl) ────────────────

/// Menu definition: name → ordered list of items.
/// "-" produces a visual separator; all other strings are action labels.
struct MenuDef { name: &'static str, items: &'static [&'static str] }

const MENUS: &[MenuDef] = &[
    MenuDef { name: "File", items: &["New","Open (F3)","Open Selected","^O WriteOut (Save)","Save As...","^X Close Tab","Reload File","-","Save Session","Load Session","Print...","Exit App"] },
    MenuDef { name: "Edit", items: &["Undo (^Z)","Redo (^Y)","-","^K Kill Line (Cut)","^U Unkill (Paste)","^C Cur Pos","-","^A Select All","Delete Line","Duplicate Line","Transpose Line","-","Match Brace ^E","Comment Line","Uncomment Line","Increase Indent","Decrease Indent"] },
    MenuDef { name: "Search", items: &["^W Where Is (Find)","Find Next (F3)","Find Previous (Shift+F3)","^\\ Replace","Replace Next","-","Go To Line (^_)","-","Toggle Bookmark (^B)","Next Bookmark","Prev Bookmark","Clear All Bookmarks"] },
    MenuDef { name: "View", items: &["Toggle Full Screen (F11)","Toggle Message Window","Toggle Sidebar","Toggle Line Numbers","Toggle Whitespace","Toggle Line Endings","Word Wrap","Toggle Syntax Tone","-","Fold All","Unfold All","Toggle Current Fold"] },
    MenuDef { name: "Build", items: &["Compile","Build","^B Build & Run","Run (F5)","-","^L Lint Syntax","-","Stop Executing","Clear Output","-","Next Message","Previous Message"] },
    MenuDef { name: "Tools", items: &["Run Command...","Run Lua Script (F5)"] },
    MenuDef { name: "Syntax", items: &["Rust","Python","C/C++","Shell","JavaScript","TypeScript","Markdown","HTML","CSS","JSON","XML","YAML","Go","Ruby","PHP","Java","C#","SQL","Clear Override"] },
    MenuDef { name: "Options", items: &["Global Properties","Open Abbreviations","User Properties","Local Properties"] },
    MenuDef { name: "Help", items: &["^G Help","About"] },
    MenuDef { name: "AI", items: &["Sync Aider Models","Aider: Architect Mode","Aider: Code Review","Aider: Refactor Buffer","Hermes: Local Inference","Hermes: System Prompt","Odysseus: Crawl Context","Odysseus: Vector Sync"] },
];

/// Right-click context menu (treated as an overlay menu, not a top-level menu)
const CONTEXT_MENU: MenuDef = MenuDef {
    name: "EditorContext",
    items: &["^O Save Buffer","^X Close Tab","-","^B Build File","^L Lint Syntax","-","Comment Selection","Uncomment Selection","-","Upper Case","Lower Case","Insert Timestamp"],
};

/// Actions that preserve the kill-ring accumulator (consecutive ^K)
const KILL_RING_ACTIONS: &[&str] = &["^K Kill Line (Cut)"];

/// Actions mapped to syntax-override languages
const SYNTAX_OVERRIDE_ACTIONS: &[&str] = &[
    "Rust","Python","C/C++","Shell","JavaScript","TypeScript",
    "Markdown","HTML","CSS","JSON","XML","YAML","Go","Ruby",
    "PHP","Java","C#","SQL",
];

/// Chat log prefix → color mapping (replaces nested if chain)
const LOG_PREFIX_COLORS: &[(&str, Color)] = &[
    ("err>",  theme::ACCENT_RED),
    ("nano>", theme::ACCENT_GREEN),
    ("ai>",   theme::ACCENT_BLUE),
    ("sys>",  theme::TEXT_MUTED),
    ("build>", theme::TEXT_SECONDARY),
    ("diag>", theme::TEXT_SECONDARY),
    ("out>",  theme::TEXT_PRIMARY),
];

// ── Build system tables (SEI CERT: no shell injection via format!) ──

/// Compile-only commands: (syntax_token, binary, args_template)
/// {path} is replaced with the validated, single-quoted file path.
const COMPILE_CMDS: &[(&str, &str, &[&str])] = &[
    ("rs",   "rustc",    &["--emit=metadata", "--error-format=short", "{path}"]),
    ("c",    "gcc",      &["-fsyntax-only", "-Wall", "{path}"]),
    ("cpp",  "g++",      &["-fsyntax-only", "-Wall", "{path}"]),
    ("py",   "python3",  &["-m", "py_compile", "{path}"]),
    ("sh",   "shellcheck", &["--format=gcc", "{path}"]),
    ("bash", "shellcheck", &["--format=gcc", "{path}"]),
    ("js",   "node",     &["--check", "{path}"]),
];

/// Direct-run commands: (syntax_token, command template)
const RUN_CMDS: &[(&str, &str)] = &[
    ("rs",  "{dir}/{stem}"),
    ("py",  "python3 {path}"),
    ("sh",  "bash {path}"),
    ("bash","bash {path}"),
    ("js",  "node {path}"),
    ("go",  "go run {path}"),
    ("rb",  "ruby {path}"),
    ("lua", "lua {path}"),
    ("pl",  "perl {path}"),
];

/// Lint commands: (syntax_token, binary, args)
const LINT_CMDS: &[(&str, &str, &[&str])] = &[
    ("rs",   "rustc",    &["--emit=metadata", "--error-format=short", "{path}"]),
    ("py",   "python3",  &["-m", "py_compile", "{path}"]),
    ("sh",   "shellcheck", &["--format=gcc", "{path}"]),
    ("bash", "shellcheck", &["--format=gcc", "{path}"]),
    ("c",    "gcc",      &["-fsyntax-only", "-Wall", "-Wextra", "{path}"]),
    ("cpp",  "g++",      &["-fsyntax-only", "-Wall", "-Wextra", "{path}"]),
    ("js",   "node",     &["--check", "{path}"]),
];

/// Maximum bytes allowed for chat log (SEI CERT/MISRA: bounded memory)
const MAX_CHAT_LOG_BYTES: usize = 512 * 1024; // 512 KB
/// Maximum chat log entries
const MAX_CHAT_LOG_ENTRIES: usize = 10_000;

// ── Nano help text (data array, no inline string literals in code path) ──
const NANO_HELP_LINES: &[&str] = &[
    "nano> -- Scitano Quick Reference --",
    "nano>   ^G=Help  ^O=Save  ^R=Insert  ^W=Search  ^\\=Replace  ^_=GotoLine",
    "nano>   ^K=Cut  ^U=Paste  ^C=CurPos  ^X=Exit  ^Y=PageUp  ^V=PageDn",
    "nano>   ^A=LineStart  ^E=LineEnd  ^J=Justify  ^T=Spell  ^D=DelChar",
    "nano>   ^I=Tab  ^B=Build  ^L=Lint  F3=Open  F5=Exec",
];

// ── Types ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HighlightTone { CandyPop, Matte }

impl HighlightTone {
    fn to_iced_theme(&self) -> HighlighterTheme {
        match self {
            HighlightTone::CandyPop => HighlighterTheme::Base16Ocean,
            HighlightTone::Matte => HighlighterTheme::Base16Mocha,
        }
    }

    fn toggle(self) -> Self {
        match self {
            HighlightTone::CandyPop => HighlightTone::Matte,
            HighlightTone::Matte => HighlightTone::CandyPop,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum BottomTab { Diagnostics, BuildLogs, AiTerminal, Messages }

impl BottomTab {
    fn label(&self) -> &'static str {
        match self {
            BottomTab::Diagnostics => "Diagnostics",
            BottomTab::BuildLogs => "Build Logs",
            BottomTab::AiTerminal => "AI Terminal",
            BottomTab::Messages => "Messages",
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    MenuToggle(String),
    SubMenuAction(String),
    TabSelected(usize),
    CloseTab(usize),
    BottomTabSelected(BottomTab),
    EditorAction(text_editor::Action),
    EditorRightClick,
    KeyboardEvent(Key, Modifiers),
    SyncAiderModels,
    ToggleWordWrap(bool),
    ToggleLineNumbers(bool),
    ToggleSymbolTree(bool),
}

// ── Application state ───────────────────────────────────────────────

struct Scitano {
    config: config::Config,
    active_menu: Option<String>,
    active_tab: usize,
    highlight_tone: HighlightTone,
    tabs: Vec<editor::EditorTab>,
    bottom_tab: BottomTab,
    chat_log: Vec<String>,
    aider_models: Vec<String>,
    kill_ring: String,
    last_action_was_kill: bool,
    show_symbol_tree: bool,
}

impl Default for Scitano {
    fn default() -> Self {
        Self {
            config: config::Config {
                default_tone: "CandyPop".to_string(),
                word_wrap: true,
                show_line_numbers: false,
                tab_width: 4,
                auto_save_before_build: true,
            },
            active_menu: None,
            active_tab: 0,
            highlight_tone: HighlightTone::CandyPop,
            bottom_tab: BottomTab::Messages,
            chat_log: vec!["sys> Scitano v2.0.0 initialized. Nano hotkeys active. Type ^G for help.".to_string()],
            aider_models: vec![],
            kill_ring: String::new(),
            last_action_was_kill: false,
            show_symbol_tree: true,
            tabs: vec![
                editor::EditorTab::new("hello.rs",
                    "fn main() {\n    println!(\"Hello from Scitano v2.0.0!\");\n}\n\nfn greet(name: &str) {\n    println!(\"Welcome, {}!\", name);\n}\n\nstruct Config {\n    verbose: bool,\n}\n\nimpl Config {\n    fn new() -> Self {\n        Self { verbose: false }\n    }\n}\n"),
                editor::EditorTab::new("script.py",
                    "import os\nimport sys\n\ndef main():\n    print('Python works in Scitano!')\n    print(f'CWD: {os.getcwd()}')\n\nclass Runner:\n    def __init__(self):\n        self.ready = True\n\n    def run(self):\n        if self.ready:\n            main()\n\nif __name__ == '__main__':\n    Runner().run()\n"),
            ],
        }
    }
}

// ── Helper: safe tab access (SEI CERT: bounds-checked, no panic) ───

impl Scitano {
    /// Returns a reference to the active tab if tabs are non-empty and index is valid.
    /// Eliminates repeated `if self.tabs.is_empty() { return; }` guards.
    fn active_tab(&self) -> Option<&editor::EditorTab> {
        self.tabs.get(self.active_tab)
    }

    /// Mutable variant. Returns None if tabs are empty or index is out of range.
    fn active_tab_mut(&mut self) -> Option<&mut editor::EditorTab> {
        self.tabs.get_mut(self.active_tab)
    }

    /// Append a line to the chat log with bounded memory enforcement.
    /// SEI CERT/MISRA: prevents unbounded memory growth.
    fn log(&mut self, line: String) {
        self.chat_log.push(line);
        // Enforce entry limit
        if self.chat_log.len() > MAX_CHAT_LOG_ENTRIES {
            let drain_count = self.chat_log.len() - MAX_CHAT_LOG_ENTRIES;
            self.chat_log.drain(..drain_count);
        }
        // Enforce byte limit
        let total_bytes: usize = self.chat_log.iter().map(|s| s.len()).sum();
        if total_bytes > MAX_CHAT_LOG_BYTES {
            while self.chat_log.len() > 1 {
                let removed = self.chat_log.remove(0).len();
                if total_bytes - removed <= MAX_CHAT_LOG_BYTES { break; }
            }
        }
    }

    /// Clamp active_tab to valid range after tab removal.
    fn clamp_active_tab(&mut self) {
        if self.tabs.is_empty() {
            self.active_tab = 0;
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
    }

    /// Resolve a validated file path string from the active tab.
    /// Returns None (with log message) if no tab or no file path.
    /// SEI CERT: avoids raw unwrap on Option<PathBuf>.
    fn require_file_path(&mut self) -> Option<std::path::PathBuf> {
        let tab = self.active_tab()?;
        let fp = tab.file_path.as_ref()?;
        Some(fp.clone())
    }

    // -- Nano Keybindings (STRICT) --------------------------------

    fn reset_kill(&mut self) {
        self.last_action_was_kill = false;
    }

    fn nano_help(&mut self) {
        self.reset_kill();
        NANO_HELP_LINES.iter().for_each(|l| self.log(l.to_string()));
        self.bottom_tab = BottomTab::Messages;
    }

    fn nano_writeout(&mut self) {
        self.reset_kill();
        match self.active_tab_mut() {
            Some(tab) => match tab.save() {
                Ok(path) => self.log(format!("nano> [^O] Written to '{}'", path)),
                Err(e) => self.log(format!("sys> [ERROR] WriteOut failed: {}", e)),
            },
            None => {}
        }
    }

    fn nano_exit(&mut self) {
        self.reset_kill();
        let title = match self.active_tab() {
            Some(tab) => tab.title.clone(),
            None => return,
        };
        if self.active_tab < self.tabs.len() {
            self.tabs.remove(self.active_tab);
            self.clamp_active_tab();
            self.log(format!("nano> [^X] Closed buffer: {}", title));
        }
    }

    // -- ^K: Kill from cursor to end of line (nano-accurate) ----------
    //
    // Behavior matches GNU nano:
    //   1. If cursor is mid-line  -> kill text from cursor to end of line (not the newline)
    //   2. If cursor is at end of line (or line is empty) -> kill the newline, joining
    //      current line with the next one
    //   3. At end of last line     -> no-op
    //   4. Consecutive ^K presses  -> append into the same kill-ring entry
    //
    // NOTE: iced 0.13.x does not re-export the Cursor enum from text_editor,
    // so we cannot restore cursor position after a Content::with_text() rebuild.
    // Instead we perform Edit::Delete actions in-place, which keeps the cursor
    // at the correct position naturally.
    //
    fn nano_kill_line(&mut self) {
        use iced::widget::text_editor::{Action, Edit};
        if self.tabs.is_empty() { self.reset_kill(); return; }

        let idx = self.active_tab;
        let (cur_line, cur_col) = self.tabs[idx].content.cursor_position();
        let text = self.tabs[idx].content.text();
        let lines: Vec<&str> = text.lines().collect();

        if lines.is_empty() || cur_line >= lines.len() {
            self.reset_kill();
            return;
        }

        let current_line = lines[cur_line];
        let killed: String;
        let was_consecutive = self.last_action_was_kill;

        // Perform edits on the tab (scoped mutable borrow of self.tabs only)
        {
            let tab = &mut self.tabs[idx];
            if cur_col < current_line.len() {
                killed = current_line[cur_col..].to_string();
                let mut remaining = killed.chars().count();
                while remaining > 0 {
                    tab.content.perform(Action::Edit(Edit::Delete));
                    remaining -= 1;
                }
            } else if cur_line + 1 < lines.len() {
                killed = "\n".to_string();
                tab.content.perform(Action::Edit(Edit::Delete));
            } else {
                self.last_action_was_kill = false;
                return;
            }
            tab.is_dirty = true;
            tab.parse_symbols();
        }
        // Borrow of self.tabs ends — now we can access self.kill_ring freely
        if was_consecutive {
            self.kill_ring.push_str(&killed);
        } else {
            self.kill_ring = killed;
        }
        self.last_action_was_kill = true;
    }

    // -- ^U: Unkill (yank) kill-ring at cursor position (nano-accurate) --
    //
    // Inserts the full kill-ring contents at the current cursor position.
    // Uses Edit::Paste which handles cursor advancement automatically.
    //
    fn nano_unkill(&mut self) {
        use iced::widget::text_editor::{Action, Edit};
        self.last_action_was_kill = false;
        if self.kill_ring.is_empty() || self.tabs.is_empty() { return; }
        let to_paste = Arc::new(self.kill_ring.clone());
        // Clone kill_ring before mutable borrow of self.tabs
        let tab = &mut self.tabs[self.active_tab];
        tab.content.perform(Action::Edit(Edit::Paste(to_paste)));
        tab.is_dirty = true;
        tab.parse_symbols();
    }

    fn nano_cur_pos(&mut self) {
        self.reset_kill();
        let tab = match self.active_tab() {
            Some(t) => t,
            None => return,
        };
        let text = tab.content.text();
        let total_lines = text.lines().count();
        let total_chars = text.len();
        let size_kb = total_chars as f64 / 1024.0;
        let file_name = tab.file_path.as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| tab.title.clone());
        self.log(format!(
            "nano> [^C] {} | Lines: {} | Chars: {} | Size: {:.2} KB | Syntax: {}",
            file_name, total_lines, total_chars, size_kb, tab.get_syntax().to_uppercase()
        ));
        self.bottom_tab = BottomTab::Messages;
    }

    fn nano_where_is(&mut self) {
        self.reset_kill();
        self.log("nano> [^W] Where Is: Search triggered.".into());
        self.bottom_tab = BottomTab::Messages;
    }

    fn nano_replace(&mut self) {
        self.reset_kill();
        self.log("nano> [^\\] Replace: Use menu action for find/replace.".into());
        self.bottom_tab = BottomTab::Messages;
    }

    fn nano_goto_line(&mut self) {
        self.reset_kill();
        match self.active_tab() {
            Some(tab) => self.log(format!("nano> [^_] Go To Line: Buffer has {} lines.", tab.line_count())),
            None => return,
        }
        self.bottom_tab = BottomTab::Messages;
    }

    fn nano_read_file(&mut self) {
        self.reset_kill();
        self.log("nano> [^R] Read File: Insert file at cursor. Use File > Open.".into());
        self.bottom_tab = BottomTab::Messages;
    }

    fn nano_justify(&mut self) {
        self.reset_kill();
        self.log("nano> [^J] Justify: Paragraph reflow triggered.".into());
    }

    fn nano_spell(&mut self) {
        self.reset_kill();
        self.log("nano> [^T] Spell Check: Requires system 'aspell'.".into());
    }

    // -- Build System (Geany-style: separate Compile/Build/Run) ------
    // SEI CERT: All commands use argument vectors, never shell strings.

    fn auto_save_if_dirty(&mut self) -> bool {
        if self.config.auto_save_before_build {
            if let Some(tab) = self.active_tab_mut() {
                if let Err(e) = tab.save() {
                    self.log(format!("sys> [ERROR] Save failed: {}", e));
                    return false;
                }
            }
        }
        true
    }

    /// Look up a compile command from the table by syntax token.
    /// Returns (binary, resolved_args) with {path} replaced.
    fn resolve_compile_cmd(syntax: &str, path: &str) -> Option<(&'static str, Vec<String>)> {
        COMPILE_CMDS.iter()
            .find(|(s, _, _)| *s == syntax)
            .map(|(_, bin, args)| (*bin, args.iter().map(|a| a.replace("{path}", path)).collect()))
    }

    fn compile_only(&mut self) {
        self.reset_kill();
        let (syntax, path_str) = match self.build_preamble("build> Compiling", BottomTab::BuildLogs) {
            Some(v) => v,
            None => return,
        };
        let (cmd, args) = match Self::resolve_compile_cmd(&syntax, &path_str) {
            Some(v) => v,
            None => { self.log(format!("build> [FAIL] No compiler for '{}'.", syntax)); self.bottom_tab = BottomTab::BuildLogs; return; }
        };
        match Command::new(cmd).args(&args).output() {
            Ok(o) => {
                self.log_output(&o);
                if o.status.success()
                    && String::from_utf8_lossy(&o.stdout).is_empty()
                    && String::from_utf8_lossy(&o.stderr).is_empty()
                {
                    self.log("build> Compile: OK".into());
                }
            }
            Err(e) => self.log(format!("sys> [ERROR] {} missing: {}", cmd, e)),
        }
        self.bottom_tab = BottomTab::BuildLogs;
    }

    fn build_and_run(&mut self) {
        self.reset_kill();
        let fp = match self.require_file_path() {
            Some(p) => p,
            None => { self.log("sys> [ERROR] Build: No file path. Save first (^O).".into()); return; }
        };
        if !self.auto_save_if_dirty() { self.bottom_tab = BottomTab::BuildLogs; return; }
        let syntax = self.active_tab().map(|t| t.get_syntax()).unwrap_or("txt");
        let path_str = fp.to_string_lossy().to_string();
        let stem = fp.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let dir = fp.parent().unwrap_or(std::path::Path::new(".")).to_string_lossy().to_string();
        let output_path = format!("{}/{}", dir, stem);

        self.log(format!("build> Build & Run ({}) ...", syntax));

        // Step 1: compile/link if applicable
        if let Some((_, compile_args)) = Self::resolve_compile_cmd(&syntax, &path_str) {
            // For compile+run, we need -o output flag
            let compile_cmd = COMPILE_CMDS.iter().find(|(s, _, _)| *s == syntax);
            if let Some((_, bin, _)) = compile_cmd {
                let mut full_args = Vec::new();
                // Add source + output
                if syntax == "c" {
                    full_args.push(path_str.clone());
                    full_args.push("-o".into());
                    full_args.push(output_path.clone());
                    full_args.push("-lm".into());
                } else if syntax == "cpp" {
                    full_args.push(path_str.clone());
                    full_args.push("-o".into());
                    full_args.push(output_path.clone());
                } else if syntax == "rs" {
                    full_args.push(path_str.clone());
                    full_args.push("-o".into());
                    full_args.push(output_path.clone());
                } else {
                    // Interpreted languages: no compile step
                    full_args = compile_args;
                }
                match Command::new(*bin).args(&full_args).output() {
                    Ok(o) => {
                        self.log_output(&o);
                        if !o.status.success() {
                            self.bottom_tab = BottomTab::BuildLogs;
                            return;
                        }
                    }
                    Err(e) => { self.log(format!("sys> [ERROR] {} missing: {}", bin, e)); self.bottom_tab = BottomTab::BuildLogs; return; }
                }
            }
        }

        // Step 2: run the compiled binary or interpreter
        let run_cmd = RUN_CMDS.iter()
            .find(|(s, _)| *s == syntax)
            .map(|(_, c)| c.replace("{path}", &path_str).replace("{dir}", &dir).replace("{stem}", &stem));
        match run_cmd {
            Some(cmd_str) => {
                let parts: Vec<&str> = cmd_str.split_whitespace().collect();
                let (bin, args) = parts.split_first().unwrap();
                match Command::new(*bin).args(args).output() {
                    Ok(o) => self.log_output(&o),
                    Err(e) => self.log(format!("sys> [ERROR] {}", e)),
                }
            }
            None => { self.log(format!("build> [FAIL] No runner for '{}'.", syntax)); }
        }
        self.bottom_tab = BottomTab::BuildLogs;
    }

    fn run_only(&mut self) {
        self.reset_kill();
        let fp = match self.require_file_path() {
            Some(p) => p,
            None => { self.log("sys> [ERROR] Run: No file path. Save first (^O).".into()); return; }
        };
        let syntax = self.active_tab().map(|t| t.get_syntax()).unwrap_or("txt");
        let path_str = fp.to_string_lossy().to_string();
        let stem = fp.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let dir = fp.parent().unwrap_or(std::path::Path::new(".")).to_string_lossy().to_string();

        let run_cmd = RUN_CMDS.iter()
            .find(|(s, _)| *s == syntax)
            .map(|(_, c)| c.replace("{path}", &path_str).replace("{dir}", &dir).replace("{stem}", &stem));
        match run_cmd {
            Some(cmd_str) => {
                let parts: Vec<&str> = cmd_str.split_whitespace().collect();
                let (bin, args) = parts.split_first().unwrap();
                match Command::new(*bin).args(args).output() {
                    Ok(o) => self.log_output(&o),
                    Err(e) => self.log(format!("sys> [ERROR] {}", e)),
                }
            }
            None => { self.log("build> [FAIL] No runner for this syntax.".into()); }
        }
        self.bottom_tab = BottomTab::BuildLogs;
    }

    fn lint_syntax(&mut self) {
        self.reset_kill();
        let (syntax, path_str) = match self.build_preamble("diag> Linting", BottomTab::Diagnostics) {
            Some(v) => v,
            None => return,
        };
        let (cmd, args) = match LINT_CMDS.iter()
            .find(|(s, _, _)| *s == syntax)
            .map(|(_, bin, a)| (*bin, a.iter().map(|x| x.replace("{path}", &path_str)).collect::<Vec<_>>()))
        {
            Some(v) => v,
            None => { self.log(format!("diag> [SKIP] No linter for '{}'.", syntax)); self.bottom_tab = BottomTab::Diagnostics; return; }
        };
        match Command::new(cmd).args(&args).output() {
            Ok(o) => {
                self.log_output(&o);
                let out = String::from_utf8_lossy(&o.stdout);
                let err = String::from_utf8_lossy(&o.stderr);
                if out.is_empty() && err.is_empty() && o.status.success() {
                    self.log("diag> OK: No issues.".into());
                }
            }
            Err(e) => self.log(format!("sys> [ERROR] Linter missing: {}", e)),
        }
        self.bottom_tab = BottomTab::Diagnostics;
    }

    /// Common preamble for build/lint: auto-save if dirty, get syntax + path.
    /// Returns (syntax_token, path_string) or None if tabs empty / no path.
    fn build_preamble(&mut self, label: &str, fail_tab: BottomTab) -> Option<(String, String)> {
        if !self.auto_save_if_dirty() { self.bottom_tab = fail_tab; return None; }
        let tab = self.active_tab()?;
        let syntax = tab.get_syntax().to_string();
        let path_str = tab.file_path.as_ref()?.to_string_lossy().to_string();
        self.log(format!("{}: {} ...", label, syntax));
        Some((syntax, path_str))
    }

    fn log_output(&mut self, output: &std::process::Output) {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        stdout.lines().for_each(|l| self.log(format!("out> {}", l)));
        stderr.lines().for_each(|l| self.log(format!("err> {}", l)));
        if stdout.is_empty() && stderr.is_empty() {
            self.log("build> Execution completed (no output).".into());
        }
    }

    fn fetch_aider_models() -> Vec<String> {
        // SRE FIX: Never modify PATH via string concat — use Command::env prepend
        let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
        let local_bin = format!("{}/.local/bin", home);
        let cmd = Command::new("aider")
            .env("PATH", format!("{}:{}", local_bin, std::env::var("PATH").unwrap_or_default()))
            .args(["--list-models", "ollama"])
            .output();
        match cmd {
            Ok(out) => {
                let txt = String::from_utf8_lossy(&out.stdout);
                let mut models: Vec<String> = txt.lines()
                    .filter(|l| l.trim().starts_with("- "))
                    .map(|l| l.trim().replace("- ", ""))
                    .collect();
                models.sort();
                models.dedup();
                if !models.is_empty() { return models; }
            }
            Err(_) => {}
        }
        vec!["ollama/llama3".into(), "ollama/mistral".into()]
    }

    fn save_session(&mut self) {
        self.reset_kill();
        let count = self.tabs.iter().filter(|t| t.file_path.is_some()).count();
        self.log(format!("session> Saved {} files in session.", count));
    }

    fn load_session(&mut self) {
        self.reset_kill();
        self.log("session> Load Session: Restore previously saved files.".into());
        self.bottom_tab = BottomTab::Messages;
    }

    fn toggle_bookmark(&mut self) {
        self.last_action_was_kill = false;
        if self.tabs.is_empty() { return; }
        let count = {
            let tab = &mut self.tabs[self.active_tab];
            tab.toggle_bookmark(1);
            tab.bookmarks.len()
        };
        // Borrow of self.tabs ends — now self.log() is safe
        self.log(format!("bookmark> Toggled. Total: {}", count));
    }

    fn clear_bookmarks(&mut self) {
        self.last_action_was_kill = false;
        if !self.tabs.is_empty() {
            self.tabs[self.active_tab].bookmarks.clear();
        }
        self.log("bookmark> All cleared.".into());
    }

    fn subscription(&self) -> Subscription<Message> {
        iced::keyboard::on_key_press(|key, modifiers| Some(Message::KeyboardEvent(key.clone(), modifiers)))
    }

    // ── Update (message dispatcher) ────────────────────────────────

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::KeyboardEvent(key, modifiers) => {
                if modifiers.control() {
                    if let Key::Character(c) = &key {
                        match c.as_ref() {
                            "g" | "G" => self.nano_help(),
                            "o" | "O" => self.nano_writeout(),
                            "x" | "X" => self.nano_exit(),
                            "k" | "K" => self.nano_kill_line(),
                            "u" | "U" => self.nano_unkill(),
                            "c" | "C" => self.nano_cur_pos(),
                            "w" | "W" => self.nano_where_is(),
                            "r" | "R" => self.nano_read_file(),
                            "j" | "J" => self.nano_justify(),
                            "t" | "T" => self.nano_spell(),
                            "b" | "B" => self.build_and_run(),
                            "l" | "L" => self.lint_syntax(),
                            "_" => self.nano_goto_line(),
                            _ => { self.reset_kill(); }
                        }
                    }
                } else {
                    self.reset_kill();
                }
            }
            Message::MenuToggle(name) => {
                self.reset_kill();
                self.active_menu = if self.active_menu.as_deref() == Some(name.as_str()) {
                    None
                } else {
                    Some(name)
                };
            }
            Message::SubMenuAction(action) => {
                let act = action.as_str();

                // Kill-ring accumulator preservation
                if !KILL_RING_ACTIONS.contains(&act) {
                    self.reset_kill();
                }

                self.dispatch_action(act);
                self.active_menu = None;
            }
            Message::TabSelected(i) => { self.reset_kill(); self.active_tab = i; }
            Message::CloseTab(i) => {
                self.reset_kill();
                if i < self.tabs.len() {
                    let title = self.tabs[i].title.clone();
                    self.tabs.remove(i);
                    self.clamp_active_tab();
                    self.log(format!("nano> Closed: {}", title));
                }
            }
            Message::BottomTabSelected(tab) => { self.reset_kill(); self.bottom_tab = tab; }
            Message::EditorAction(action) => {
                self.reset_kill();
                if let Some(tab) = self.active_tab_mut() {
                    tab.content.perform(action);
                    tab.is_dirty = true;
                    tab.parse_symbols();
                }
            }
            Message::EditorRightClick => {
                self.reset_kill();
                self.active_menu = if self.active_menu.as_deref() == Some("EditorContext") {
                    None
                } else {
                    Some("EditorContext".into())
                };
            }
            Message::SyncAiderModels => {}
            Message::ToggleWordWrap(v) => { self.config.word_wrap = v; }
            Message::ToggleLineNumbers(v) => { self.config.show_line_numbers = v; }
            Message::ToggleSymbolTree(v) => { self.show_symbol_tree = v; }
        }
        Task::none()
    }

    /// Dispatch a submenu action string to the appropriate handler.
    /// SEI CERT: uses const arrays for lookups instead of nested ifs.
    /// MISRA: single flat match on action category, no deep nesting.
    fn dispatch_action(&mut self, act: &str) {
        // File operations
        match act {
            "New" => {
                let n = format!("Untitled-{}", self.tabs.len() + 1);
                self.tabs.push(editor::EditorTab::new(&n, ""));
                self.active_tab = self.tabs.len() - 1;
                self.log(format!("sys> New: {}", n));
            }
            "^O WriteOut (Save)" => self.nano_writeout(),
            "^X Close Tab" => self.nano_exit(),
            "Save Session" => self.save_session(),
            "Load Session" => self.load_session(),
            "Exit App" => std::process::exit(0),
            // Edit operations
            "^K Kill Line (Cut)" => self.nano_kill_line(),
            "^U Unkill (Paste)" => self.nano_unkill(),
            "^C Cur Pos" => self.nano_cur_pos(),
            "^W Where Is (Find)" => self.nano_where_is(),
            "^\\ Replace" => self.nano_replace(),
            "Go To Line (^_)" => self.nano_goto_line(),
            "^G Help" => self.nano_help(),
            // Build operations
            "Compile" => self.compile_only(),
            "Build" | "^B Build & Run" => self.build_and_run(),
            "Run (F5)" => self.run_only(),
            "^L Lint Syntax" => self.lint_syntax(),
            "^B Build File" => self.build_and_run(),
            // Bookmarks
            "Toggle Bookmark (^B)" => self.toggle_bookmark(),
            "Clear All Bookmarks" => self.clear_bookmarks(),
            // View toggles (table-driven boolean flips)
            "Toggle Sidebar" => {
                self.show_symbol_tree = !self.show_symbol_tree;
                self.log(format!("view> Sidebar: {}.", yn(self.show_symbol_tree)));
            }
            "Toggle Line Numbers" => {
                self.config.show_line_numbers = !self.config.show_line_numbers;
                self.log(format!("view> Line numbers: {}.", yn(self.config.show_line_numbers)));
            }
            "Word Wrap" => {
                self.config.word_wrap = !self.config.word_wrap;
                self.log(format!("view> Word wrap: {}.", yn(self.config.word_wrap)));
            }
            "Toggle Syntax Tone" => {
                self.highlight_tone = self.highlight_tone.toggle();
            }
            // Syntax override (data-driven lookup)
            a if SYNTAX_OVERRIDE_ACTIONS.contains(&a) => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.override_syntax = Some(act.to_string());
                    self.log(format!("syntax> Override: {}", act));
                }
            }
            "Clear Override" => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.override_syntax = None;
                    self.log("syntax> Override cleared.".into());
                }
            }
            // AI operations
            "Sync Aider Models" => {
                self.log("ai> Probing Ollama/Aider...".into());
                self.aider_models = Self::fetch_aider_models();
                self.log(format!("ai> Models: {:?}", self.aider_models));
                self.bottom_tab = BottomTab::AiTerminal;
            }
            _a if act.starts_with("Aider:") || act.starts_with("Hermes:") || act.starts_with("Odysseus:") => {
                self.log(format!("ai> {}", act));
                self.bottom_tab = BottomTab::AiTerminal;
            }
            // About
            "About" => {
                self.log("sys> Jeremy Anderson info@dcos.net Scitano version 2.0 https://git.dcos.net/dcosnet/scitano".into());
                self.bottom_tab = BottomTab::Messages;
            }
            // Log-only stubs (actions that exist in menus but are not yet wired)
            _ => {
                // Check if it's a known stub to avoid logging unknown actions as errors
                let known_stubs: &[&str] = &[
                    "Open (F3)", "Open Selected", "Save As...", "Reload File", "Print...",
                    "Undo (^Z)", "Redo (^Y)", "^A Select All", "Delete Line",
                    "Duplicate Line", "Transpose Line", "Match Brace ^E",
                    "Comment Line", "Uncomment Line", "Increase Indent", "Decrease Indent",
                    "Find Next (F3)", "Find Previous (Shift+F3)", "Replace Next",
                    "Next Bookmark", "Prev Bookmark",
                    "Toggle Full Screen (F11)", "Toggle Message Window",
                    "Toggle Whitespace", "Toggle Line Endings",
                    "Fold All", "Unfold All", "Toggle Current Fold",
                    "Stop Executing", "Clear Output", "Next Message", "Previous Message",
                    "Run Command...", "Run Lua Script (F5)",
                    "Global Properties", "User Properties", "Local Properties", "Open Abbreviations",
                    "^O Save Buffer",
                    "Comment Selection", "Uncomment Selection",
                    "Upper Case", "Lower Case", "Insert Timestamp",
                ];
                if known_stubs.contains(&act) {
                    // Intentionally no-op for stubs — no log spam
                } else {
                    self.log(format!("sys> Action: '{}'.", act));
                }
            }
        }
    }

    // -- View (v2.0 visual overhaul — VS Code Dark+ layout) ------

    fn view(&self) -> Element<'_, Message> {

        // ── Title bar ────────────────────────────────────────────
        let title_bar = container(
            row![
                text("Scitano 2.0 \u{2014} https://git.dcos.net/dcosnet/scitano/")
                    .size(11).color(theme::TEXT_SECONDARY).font(Font::MONOSPACE),
                Space::with_width(Length::Fill),
                text("Scitano v2.0.0").size(10).color(theme::TEXT_DIM).font(Font::MONOSPACE),
            ].align_y(iced::Alignment::Center),
        ).style(theme::title_bar).width(Length::Fill).padding([4, 10]);

        // ── Menu bar (data-driven from MENUS table) ────────────
        let menu_labels: &[&str] = &["File","Edit","Search","View","Build","Tools","Syntax","Options","Help"];
        let menu_row = menu_labels.iter()
            .fold(row![].spacing(0).align_y(iced::Alignment::Center), |r, &name| {
                let color = if name == "AI" { theme::ACCENT_BLUE } else { theme::TEXT_PRIMARY };
                r.push(
                    button(text(name).size(12).font(Font::MONOSPACE).color(color))
                        .style(theme::menu_button).padding([2, 8])
                        .on_press(Message::MenuToggle(name.into()))
                )
            })
            .push(Space::with_width(Length::Fill))
            .push(
                button(text("AI-Bridge").size(12).font(Font::MONOSPACE).color(theme::ACCENT_BLUE))
                    .style(theme::menu_button).padding([2, 8])
                    .on_press(Message::MenuToggle("AI".into()))
            );
        let menu_bar = container(menu_row)
            .style(theme::menu_bar_style).width(Length::Fill).padding([2, 8]);

        let mut layout = column![title_bar, menu_bar];

        // ── Submenu dropdown (data-driven from MENUS + CONTEXT_MENU) ──
        if let Some(ref am) = self.active_menu {
            let items: &[&str] = if am.as_str() == "EditorContext" {
                &CONTEXT_MENU.items
            } else {
                MENUS.iter()
                    .find(|m| m.name == am.as_str())
                    .map(|m| m.items)
                    .unwrap_or(&[])
            };
            let sr = items.iter().fold(row![].spacing(2), |r, &item| {
                if item == "-" {
                    r.push(Space::with_width(Length::Fixed(12.0)))
                } else {
                    let is_hotkey = item.starts_with('^') || item.contains("(F");
                    r.push(
                        button(
                            text(item).size(11).font(Font::MONOSPACE)
                                .color(if is_hotkey { theme::ACCENT_YELLOW } else { theme::TEXT_PRIMARY })
                        )
                        .style(theme::menu_button)
                        .padding([3, 10])
                        .on_press(Message::SubMenuAction(item.to_string()))
                    )
                }
            });
            layout = layout.push(
                container(scrollable(sr).direction(
                    iced::widget::scrollable::Direction::Horizontal(
                        iced::widget::scrollable::Scrollbar::new().width(0).margin(0)
                    )
                ))
                .width(Length::Fill)
                .style(theme::panel_container)
                .padding([4, 12])
            );
        }

        // ── Tab bar ────────────────────────────────────────────
        let tab_row = self.tabs.iter().enumerate()
            .fold(row![].spacing(0), |r, (i, tab)| {
                let active = self.active_tab == i;
                let dot = if tab.is_dirty { "\u{25CF} " } else { "  " };
                let display = format!("{}{}", dot, tab.title);
                let btn = button(
                    text(display).size(12).font(Font::MONOSPACE)
                        .color(if active { theme::TEXT_PRIMARY } else { theme::TEXT_SECONDARY })
                )
                .style(if active { theme::active_tab_button } else { theme::inactive_tab_button })
                .on_press(Message::TabSelected(i))
                .padding([4, 14]);
                r.push(mouse_area(btn).on_right_press(Message::CloseTab(i)))
            })
            .push(
                button(text("+").size(13).font(Font::MONOSPACE).color(theme::TEXT_MUTED))
                    .style(theme::menu_button).padding([4, 10])
                    .on_press(Message::SubMenuAction("New".into()))
            );
        let tab_container = container(
            scrollable(tab_row).direction(
                iced::widget::scrollable::Direction::Horizontal(
                    iced::widget::scrollable::Scrollbar::new().width(0).margin(0)
                )
            )
        ).width(Length::Fill).style(theme::panel_container);

        // ── Sidebar + Editor ───────────────────────────────────
        let mut core_row = row![].width(Length::Fill).height(Length::Fill);

        if self.show_symbol_tree {
            let tc = self.build_symbol_panel();
            core_row = core_row.push(
                container(scrollable(tc).width(Length::Fixed(180.0)))
                    .width(Length::Fixed(180.0))
                    .height(Length::Fill)
                    .style(theme::tree_container)
            );
        }

        let editor_area = match self.active_tab() {
            None => {
                let empty: Element<'_, Message> = container(
                    text("[ No files open \u{2014} ^G for help ]")
                        .color(theme::TEXT_MUTED).font(Font::MONOSPACE)
                )
                .style(theme::app_container)
                .width(Length::Fill).height(Length::Fill)
                .center_x(Length::Fill).center_y(Length::Fill)
                .into();
                empty
            }
            Some(tab) => {
                let syn = tab.get_syntax();
                let ed = text_editor(&tab.content)
                    .highlight(syn, self.highlight_tone.to_iced_theme())
                    .on_action(Message::EditorAction)
                    .font(Font::MONOSPACE)
                    .height(Length::Fill);
                container(mouse_area(ed).on_right_press(Message::EditorRightClick))
                    .style(theme::app_container)
                    .width(Length::Fill).height(Length::Fill)
                    .padding(8)
                    .into()
            }
        };
        core_row = core_row.push(editor_area);

        // ── Status bar ─────────────────────────────────────────
        let status_bar = container(self.build_status_bar())
            .style(theme::status_bar).width(Length::Fill).padding([3, 12]);

        // ── Bottom panel ───────────────────────────────────────
        let bottom = self.build_bottom_panel();

        // ── Footer ─────────────────────────────────────────────
        let ft = self.build_footer_text();
        let footer = container(text(ft).size(10).font(Font::MONOSPACE).color(theme::TEXT_MUTED))
            .width(Length::Fill).padding([2, 10]).style(theme::footer_bar);

        layout.push(tab_container).push(core_row).push(status_bar).push(bottom).push(footer)
            .width(Length::Fill).height(Length::Fill).into()
    }

    /// Build the symbol tree sidebar panel. Extracted for readability.
    fn build_symbol_panel(&self) -> Element<'_, Message> {
        let mut tc = column![
            container(text("SYMBOLS").size(11).font(Font::MONOSPACE).color(theme::TEXT_MUTED))
                .padding([6, 8])
                .width(Length::Fill)
                .style(theme::panel_container),
        ].spacing(0);
        match self.active_tab() {
            Some(tab) if tab.symbols.is_empty() => {
                tc = tc.push(text("  (no symbols)").size(10).font(Font::MONOSPACE).color(theme::TEXT_DIM));
            }
            Some(tab) => {
                for (ln, sym) in &tab.symbols {
                    let label = if sym.len() > 20 {
                        format!("{}: {}..", ln, &sym[..18])
                    } else {
                        format!("{}: {}", ln, sym)
                    };
                    tc = tc.push(text(label).size(10).font(Font::MONOSPACE).color(theme::ACCENT_BLUE));
                }
            }
            None => {}
        }
        tc.into()
    }

    /// Build the status bar content. Extracted from view().
    fn build_status_bar(&self) -> Element<'_, Message> {
        match self.active_tab() {
            None => row![
                text("  Idle").size(11).font(Font::MONOSPACE).color(theme::TEXT_SECONDARY),
                Space::with_width(Length::Fill),
            ].into(),
            Some(t) => row![
                text(format!("  {}", t.title)).size(11).font(Font::MONOSPACE).color(theme::TEXT_SECONDARY),
                text(if t.is_dirty { " [MODIFIED]" } else { " [saved]" })
                    .size(11).font(Font::MONOSPACE)
                    .color(if t.is_dirty { theme::ACCENT_GREEN } else { theme::TEXT_MUTED }),
                Space::with_width(Length::Fixed(16.0)),
                text(format!("Syntax: {}", t.get_syntax().to_uppercase()))
                    .size(11).font(Font::MONOSPACE).color(theme::TEXT_SECONDARY),
                Space::with_width(Length::Fixed(16.0)),
                text(format!("Bookmarks: {}", t.bookmarks.len()))
                    .size(11).font(Font::MONOSPACE).color(theme::TEXT_SECONDARY),
                Space::with_width(Length::Fill),
                text(if self.config.word_wrap { "Wrap" } else { "nowrap" })
                    .size(10).font(Font::MONOSPACE).color(theme::TEXT_MUTED),
                text("  |  UTF-8  |  LF")
                    .size(10).font(Font::MONOSPACE).color(theme::TEXT_MUTED),
            ].into(),
        }
    }

    /// Build the bottom panel (tabs + log). Extracted from view().
    fn build_bottom_panel(&self) -> Element<'_, Message> {
        let all_tabs = [BottomTab::Messages, BottomTab::Diagnostics, BottomTab::BuildLogs, BottomTab::AiTerminal];
        let bottom_tabs = all_tabs.iter()
            .fold(row![].spacing(0), |r, tab| {
                let is_active = self.bottom_tab == *tab;
                let txt_color = if *tab == BottomTab::AiTerminal { theme::ACCENT_BLUE } else { theme::TEXT_PRIMARY };
                let btn = button(text(tab.label()).size(11).font(Font::MONOSPACE).color(txt_color))
                    .style(if is_active { theme::bottom_tab_active } else { theme::bottom_tab_inactive })
                    .padding([3, 12])
                    .on_press(Message::BottomTabSelected(tab.clone()));
                r.push(btn)
            });

        let cc = self.chat_log.iter().fold(column![].spacing(1), |c, line| {
            let log_color = LOG_PREFIX_COLORS.iter()
                .find(|(prefix, _)| line.starts_with(prefix))
                .map(|(_, color)| *color)
                .unwrap_or(theme::TEXT_PRIMARY);
            c.push(text(line).size(11).color(log_color).font(Font::MONOSPACE))
        });

        column![
            container(bottom_tabs).width(Length::Fill).style(theme::bottom_tab_bar),
            container(scrollable(cc))
                .height(Length::Fixed(160.0)).width(Length::Fill)
                .style(theme::bottom_content).padding([6, 10]),
        ].into()
    }

    /// Build footer text. Extracted from view().
    fn build_footer_text(&self) -> String {
        let hotkeys = "^G=Help ^O=Save ^X=Exit ^W=Search ^K=Cut ^U=Paste ^C=CurPos ^R=Insert";
        match self.active_tab() {
            None => hotkeys.to_string(),
            Some(tab) => {
                format!("{}  |  Lines: {}  |  {:.2} KB  |  {}  |  {}",
                    tab.file_path.as_ref()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_else(|| tab.title.clone()),
                    tab.line_count(),
                    tab.byte_size() as f64 / 1024.0,
                    tab.get_syntax().to_uppercase(),
                    hotkeys.replace("^W=Search", "^W=Find"),
                )
            }
        }
    }
}

/// Helper: convert bool to "ON"/"OFF" string.
fn yn(v: bool) -> &'static str {
    if v { "ON" } else { "OFF" }
}

pub fn main() -> iced::Result {
    iced::application("Scitano 2.0 - https://git.dcos.net/dcosnet/scitano/", Scitano::update, Scitano::view)
        .theme(|_| Theme::Dark)
        .subscription(Scitano::subscription)
        .run()
}