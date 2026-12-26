// Scitano v2.3.0 -- Unified Editor Engine (Visual Overhaul)
// SciTE menus | Strict Nano hotkeys | Geany sidebar/context features

use iced::widget::{
    button, column, container, mouse_area, row, scrollable, text, Space,
};
use iced::widget::text_editor::Binding;
use code_editor::{Action, Edit};
use iced::{Color, Element, Length, Task, Theme, Font, Subscription};
use iced::keyboard::{Key, Modifiers, key};
use iced::highlighter::Theme as HighlighterTheme;
use std::io::Write as _;
use std::process::{Command, Stdio};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use iced::window::Mode;
mod theme;
mod config;
mod editor;
mod code_editor;

/// Fill width for ^J Justify (nano's default).
const JUSTIFY_WIDTH: usize = 72;

// ── Menu structure (data-driven, no match-arm sprawl) ────────────────

/// Menu definition: name → ordered list of items.
/// "-" produces a visual separator; all other strings are action labels.
struct MenuDef { name: &'static str, items: &'static [&'static str] }

const MENUS: &[MenuDef] = &[
    MenuDef { name: "File", items: &["New","Open (F3)","Open Selected","^O WriteOut (Save)","Save As...","^X Close Tab","Reload File","-","Save Session","Load Session","Print...","Exit App"] },
    MenuDef { name: "Edit", items: &["Undo (^Z)","Redo (^Y)","-","^K Kill Line (Cut)","^U Unkill (Paste)","^C Cur Pos","-","^A Select All","Delete Line","Duplicate Line","Transpose Line","-","Match Brace","Comment Line","Uncomment Line","Increase Indent","Decrease Indent"] },
    MenuDef { name: "Search", items: &["^W Where Is (Find)","Find Next (F3)","Find Previous (Shift+F3)","^\\ Replace","Replace Next","-","Go To Line (^_)","-","Toggle Bookmark (^B)","Next Bookmark","Prev Bookmark","Clear All Bookmarks"] },
    MenuDef { name: "View", items: &["Toggle Full Screen (F11)","Toggle Message Window","Toggle Sidebar","Toggle Line Numbers","Toggle Whitespace","Toggle Line Endings","Word Wrap","Toggle Syntax Tone","-","Fold All","Unfold All","Toggle Current Fold"] },
    MenuDef { name: "Build", items: &["Compile","Build","^B Build & Run","Run (F5)","-","^L Lint Syntax","-","Stop Executing","Clear Output","-","Next Message","Previous Message"] },
    MenuDef { name: "Tools", items: &["Run Command...","Run Lua Script (F5)"] },
    MenuDef { name: "Syntax", items: &["Rust","Python","C/C++","Shell","JavaScript","TypeScript","Markdown","HTML","CSS","JSON","XML","YAML","Go","Ruby","PHP","Java","C#","SQL","Clear Override"] },
    MenuDef { name: "Options", items: &["Global Properties","Open Abbreviations","User Properties","Local Properties","-","Convert Line Endings"] },
    MenuDef { name: "Help", items: &["^G Help","About"] },
    MenuDef { name: "AI", items: &["Sync Aider Models","Aider: Architect Mode","Aider: Code Review","Aider: Refactor Buffer","Hermes: Local Inference","Hermes: System Prompt","Odysseus: Crawl Context","Odysseus: Vector Sync"] },
];

/// Right-click context menu (treated as an overlay menu, not a top-level menu)
const CONTEXT_MENU: MenuDef = MenuDef {
    name: "EditorContext",
    items: &["^O Save Buffer","^X Close Tab","-","^B Build File","^L Lint Syntax","-","Comment Line","Uncomment Line","-","Upper Case","Lower Case","Insert Timestamp"],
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
    ("session>", theme::TEXT_SECONDARY),
    ("out>",  theme::TEXT_PRIMARY),
];

// ── Build system tables (SEI CERT: no shell injection via format!) ──

/// Compile-only commands: (syntax_token, binary, args_template)
/// {path} is replaced with the file path as a single argv entry.
const COMPILE_CMDS: &[(&str, &str, &[&str])] = &[
    ("rs",   "rustc",    &["--emit=metadata", "--error-format=short", "{path}"]),
    ("c",    "gcc",      &["-fsyntax-only", "-Wall", "{path}"]),
    ("cpp",  "g++",      &["-fsyntax-only", "-Wall", "{path}"]),
    ("py",   "python3",  &["-m", "py_compile", "{path}"]),
    ("sh",   "shellcheck", &["--format=gcc", "{path}"]),
    ("bash", "shellcheck", &["--format=gcc", "{path}"]),
    ("js",   "node",     &["--check", "{path}"]),
];

/// Direct-run commands: (syntax_token, binary, args_template).
/// An empty binary means "execute the compiled artifact directly"
/// ({dir}/{stem} is built by resolve_run_cmd). Paths travel as single
/// argv entries, so filenames with spaces work.
const RUN_CMDS: &[(&str, &str, &[&str])] = &[
    ("rs",   "",        &[]),
    ("py",   "python3", &["{path}"]),
    ("sh",   "bash",    &["{path}"]),
    ("bash", "bash",    &["{path}"]),
    ("js",   "node",    &["{path}"]),
    ("go",   "go",      &["run", "{path}"]),
    ("rb",   "ruby",    &["{path}"]),
    ("lua",  "lua",     &["{path}"]),
    ("pl",   "perl",    &["{path}"]),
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

/// Compiled languages that link a standalone binary during Build & Run:
/// (syntax_token, compiler, extra flag appended after -o when present)
const BUILD_LINK_CMDS: &[(&str, &str, Option<&str>)] = &[
    ("c",   "gcc",   Some("-lm")),
    ("cpp", "g++",   None),
    ("rs",  "rustc", None),
];

/// Maximum bytes allowed for chat log (SEI CERT/MISRA: bounded memory)
const MAX_CHAT_LOG_BYTES: usize = 512 * 1024; // 512 KB
/// Maximum chat log entries
const MAX_CHAT_LOG_ENTRIES: usize = 10_000;

// ── Nano help text (data array, no inline string literals in code path) ──
const NANO_HELP_LINES: &[&str] = &[
    "nano> -- Scitano Quick Reference --",
    "nano>   ^G=Help  ^O=Save  ^R=Insert  ^W=Search  ^_=GotoLine(sel)  ^T=Spell",
    "nano>   ^K=Cut  ^U=Paste  ^C=CurPos+Copy  ^X=Close  ^Z=Undo  ^Y=Redo",
    "nano>   ^A=SelAll  ^E=LineEnd  ^D=DelChar  ^Y=Redo  ^J=Justify  ^B=Build  ^L=Lint",
    "nano>   F3=Open  F5=Run  Esc=CloseMenu  Select+^W=find next",
];

// ── Types ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HighlightTone { CandyPop, Matte }

impl HighlightTone {
    fn to_iced_theme(self) -> HighlighterTheme {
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

/// Snapshot of a finished subprocess: exit status plus decoded streams.
#[derive(Debug, Clone)]
pub struct ProcOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Context captured when a build starts, used to resolve the run step.
#[derive(Debug, Clone)]
pub struct BuildContext {
    syntax: String,
    path: String,
}

/// A close/exit request waiting for the user to confirm unsaved changes.
#[derive(Debug, Clone)]
enum PendingClose {
    Tab(usize),
    ExitApp,
}

/// Spec for an externally-run process whose output streams into the
/// Build Logs pane (Run, Build & Run, Run Command, Lua, Print).
#[derive(Debug, Clone)]
struct ProcessSpec {
    program: String,
    args: Vec<String>,
    cwd: Option<PathBuf>,
}

/// The process currently managed by the process-runner subscription.
/// `stop` is polled by the worker thread; Stop Executing sets it.
struct ProcessJob {
    id: u64,
    spec: ProcessSpec,
    stop: Arc<AtomicBool>,
}

/// What the bottom prompt bar is currently asking for.
#[derive(Debug, Clone, Copy, PartialEq)]
enum PromptKind {
    /// "File Name to Open"
    Open,
    /// "File Name to Write" (Save As)
    SaveAs,
    /// "File to Insert into Buffer" (^R)
    Insert,
    /// First half of ^\ Replace: the search text
    ReplaceQuery,
    /// Second half of ^\ Replace: the replacement text
    ReplaceWith,
    /// Tools > Run Command...: a shell line run in the file's directory
    RunCommand,
    /// Tools > Run Lua Script: path of a Lua script to run
    RunLua,
}

impl PromptKind {
    fn label(&self) -> &'static str {
        match self {
            PromptKind::Open => "File Name to Open: ",
            PromptKind::SaveAs => "File Name to Write: ",
            PromptKind::Insert => "File to Insert into Buffer: ",
            PromptKind::ReplaceQuery => "Search: ",
            PromptKind::ReplaceWith => "Replace with: ",
            PromptKind::RunCommand => "Command: ",
            PromptKind::RunLua => "Lua script: ",
        }
    }
}

/// Nano-style prompt state: raw input string plus a char-based caret.
#[derive(Debug, Clone)]
struct FilePrompt {
    kind: PromptKind,
    input: String,
    /// Caret position as a char index into `input`.
    caret: usize,
}

impl FilePrompt {
    fn new(kind: PromptKind, prefill: &str) -> Self {
        FilePrompt { kind, input: prefill.to_string(), caret: prefill.chars().count() }
    }

    fn insert_str(&mut self, text: &str) {
        let byte_at = self.byte_caret();
        self.input.insert_str(byte_at, text);
        self.caret = self.caret.saturating_add(text.chars().count());
    }

    fn backspace(&mut self) {
        if self.caret == 0 { return; }
        self.caret = self.caret.saturating_sub(1);
        let byte_at = self.byte_caret();
        self.input.remove(byte_at);
    }

    fn delete(&mut self) {
        let byte_at = self.byte_caret();
        if byte_at < self.input.len() {
            self.input.remove(byte_at);
        }
    }

    fn left(&mut self)  { self.caret = self.caret.saturating_sub(1); }
    fn right(&mut self) { self.caret = (self.caret.saturating_add(1)).min(self.input.chars().count()); }
    fn home(&mut self)  { self.caret = 0; }
    fn end(&mut self)   { self.caret = self.input.chars().count(); }

    fn byte_caret(&self) -> usize {
        self.input.char_indices()
            .nth(self.caret)
            .map(|(b, _)| b)
            .unwrap_or(self.input.len())
    }

    /// (text before caret, char under caret, text after caret)
    fn split_at_caret(&self) -> (String, String, String) {
        let chars: Vec<char> = self.input.chars().collect();
        let caret = self.caret.min(chars.len());
        let before: String = chars.iter().take(caret).collect();
        let at: String = chars.get(caret).map(|c| c.to_string()).unwrap_or_else(|| " ".to_string());
        let after: String = chars.iter().skip(caret.saturating_add(1)).collect();
        (before, at, after)
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    MenuToggle(String),
    SubMenuAction(String),
    TabSelected(usize),
    CloseTab(usize),
    BottomTabSelected(BottomTab),
    EditorAction(code_editor::Action),
    EditorRightClick,
    /// Raw key press with modifiers and the produced text (case/shift
    /// applied). The text is what the bottom prompt must insert.
    KeyboardEvent(Key, Modifiers, Option<String>),
    ToggleWordWrap(bool),
    ToggleLineNumbers(bool),
    ToggleSymbolTree(bool),
    // Async process results
    CompileFinished(ProcOutput),
    BuildCompiled(ProcOutput, BuildContext),
    LintFinished(ProcOutput),
    SpellFinished(ProcOutput),
    ModelsFetched(Vec<String>),
    // File prompts (nano-style bottom bar)
    PromptConfirm,
    PromptCancel,
    PromptComplete,
    PromptPaste(String),
    // Unsaved-changes confirmation strip
    ConfirmCloseSave,
    ConfirmCloseDiscard,
    ConfirmCloseCancel,
    // Navigation
    GotoLine(usize),
    // Streaming process runner (Run, Build & Run's run step, Run Command,
    // Lua, Print): one line of output, then completion. Keyed by run id.
    ProcessLine(u64, String, bool),
    ProcessDone(u64),
}

/// Run a subprocess to completion, capturing decoded output.
/// Runs on the async runtime (thread pool), never on the UI thread.
fn run_proc(bin: &str, args: &[String]) -> ProcOutput {
    match Command::new(bin).args(args).output() {
        Ok(o) => ProcOutput {
            success: o.status.success(),
            stdout: String::from_utf8_lossy(&o.stdout).to_string(),
            stderr: String::from_utf8_lossy(&o.stderr).to_string(),
        },
        Err(e) => ProcOutput {
            success: false,
            stdout: String::new(),
            stderr: format!("failed to launch '{}': {}", bin, e),
        },
    }
}

/// All (line, char_col) positions where `q` occurs in the char-grid lines.
fn find_all_matches(char_lines: &[Vec<char>], q: &[char]) -> Vec<(usize, usize)> {
    if q.is_empty() { return Vec::new(); }
    let mut out = Vec::new();
    for (i, line) in char_lines.iter().enumerate() {
        if line.len() < q.len() { continue; }
        for (c, window) in line.windows(q.len()).enumerate() {
            if window == q {
                out.push((i, c));
            }
        }
    }
    out
}

/// Expand a leading `~` or `~/` to the user's home directory.
fn expand_tilde(path: &str) -> String {
    if path == "~" {
        std::env::var("HOME").unwrap_or_else(|_| path.to_string())
    } else if let Some(rest) = path.strip_prefix("~/") {
        match std::env::var("HOME") {
            Ok(home) => format!("{}/{}", home, rest),
            Err(_) => path.to_string(),
        }
    } else {
        path.to_string()
    }
}

/// Longest common prefix of a list of strings (char-based).
fn longest_common_prefix(names: &[String]) -> String {
    match names.split_first() {
        None => String::new(),
        Some((first, rest)) => {
            let mut end = 0usize;
            let first_chars: Vec<char> = first.chars().collect();
            for (i, ch) in first_chars.iter().enumerate() {
                if rest.iter().any(|other| {
                    other.chars().nth(i) != Some(*ch)
                }) {
                    break;
                }
                end = i.saturating_add(1);
            }
            first_chars.iter().take(end).collect()
        }
    }
}

/// Current UTC timestamp as "YYYY-MM-DD HH:MM:SS UTC" (no chrono dep;
/// civil-from-days algorithm). All arithmetic uses saturating/euclid ops.
fn timestamp_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = i64::try_from(secs.div_euclid(86_400)).unwrap_or(i64::MAX);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    let hh = rem.div_euclid(3_600);
    let mm = rem.rem_euclid(3_600).div_euclid(60);
    let ss = rem.rem_euclid(60);
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
        y, m, d, hh, mm, ss)
}

/// Days since 1970-01-01 → (year, month, day). Howard Hinnant's
/// civil_from_days algorithm; month/day clamped to >= 1 so the u32
/// conversion cannot truncate.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z.saturating_add(719_468);
    let era = z.div_euclid(146_097);
    let doe = z.saturating_sub(era.saturating_mul(146_097)); // [0, 146096]
    let yoe = doe
        .saturating_sub(doe.div_euclid(1_460))
        .saturating_add(doe.div_euclid(36_524))
        .saturating_sub(doe.div_euclid(146_096))
        .div_euclid(365);                                            // [0, 399]
    let y = yoe.saturating_add(era.saturating_mul(400));
    let doy = doe.saturating_sub(
        yoe.saturating_mul(365)
            .saturating_add(yoe.div_euclid(4))
            .saturating_sub(yoe.div_euclid(100)),
    );                                                               // [0, 365]
    let mp = doy
        .saturating_mul(5)
        .saturating_add(2)
        .div_euclid(153);                                            // [0, 11]
    let d_i = doy
        .saturating_sub(mp.saturating_mul(153).saturating_add(2).div_euclid(5))
        .saturating_add(1);                                          // [1, 31]
    let m_i = if mp < 10 { mp.saturating_add(3) } else { mp.saturating_sub(9) }; // [1, 12]
    let y = if m_i <= 2 { y.saturating_add(1) } else { y };
    let m_u = u32::try_from(m_i.max(1)).unwrap_or(1);
    let d_u = u32::try_from(d_i.max(1)).unwrap_or(1);
    (y, m_u, d_u)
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
    show_message_window: bool,
    pending_close: Option<PendingClose>,
    search_query: Option<String>,
    prompt: Option<FilePrompt>,
    /// Query and replacement captured across the two-step ^\ Replace prompt.
    pending_replace: Option<(String, String)>,
    /// Running streamed process, if any (Stop Executing kills it).
    running: Option<ProcessJob>,
    run_counter: u64,
    /// Position in the diagnostics list for Next/Previous Message.
    diagnostic_index: usize,
    is_fullscreen: bool,
}

impl Default for Scitano {
    fn default() -> Self {
        Self::with_cli_files(&[])
    }
}

impl Scitano {
    /// Build the initial app state, opening any files passed on the command
    /// line (`scitano file1.rs [file2.py ...]`). With no arguments, the two
    /// sample buffers are loaded. Invalid arguments are reported on stderr
    /// and skipped; if none resolve, a single empty buffer is created.
    fn with_cli_files(paths: &[PathBuf]) -> Self {
        let mut app = Self {
            config: config::Config::production(),
            active_menu: None,
            active_tab: 0,
            highlight_tone: HighlightTone::CandyPop,
            bottom_tab: BottomTab::Messages,
            chat_log: vec!["sys> Scitano v2.3.0 initialized. Nano hotkeys active. Type ^G for help.".to_string()],
            aider_models: vec![],
            kill_ring: String::new(),
            last_action_was_kill: false,
            show_symbol_tree: true,
            show_message_window: true,
            pending_close: None,
            search_query: None,
            prompt: None,
            pending_replace: None,
            running: None,
            run_counter: 0,
            diagnostic_index: 0,
            is_fullscreen: false,
            tabs: vec![
                editor::EditorTab::new("hello.rs",
                    "fn main() {\n    println!(\"Hello from Scitano v2.3.0!\");\n}\n\nfn greet(name: &str) {\n    println!(\"Welcome, {}!\", name);\n}\n\nstruct Config {\n    verbose: bool,\n}\n\nimpl Config {\n    fn new() -> Self {\n        Self { verbose: false }\n    }\n}\n"),
                editor::EditorTab::new("script.py",
                    "import os\nimport sys\n\ndef main():\n    print('Python works in Scitano!')\n    print(f'CWD: {os.getcwd()}')\n\nclass Runner:\n    def __init__(self):\n        self.ready = True\n\n    def run(self):\n        if self.ready:\n            main()\n\nif __name__ == '__main__':\n    Runner().run()\n"),
            ],
        };
        if paths.is_empty() {
            return app;
        }
        // Explicit file arguments replace the sample buffers.
        app.tabs.clear();
        app.active_tab = 0;
        for path in paths {
            if path.is_dir() {
                eprintln!("scitano: {}: is a directory", path.display());
                continue;
            }
            if !path.exists() {
                // nano behavior: a missing file opens as an empty buffer
                // that ^O writes to that path.
                app.new_buffer_for(path);
                continue;
            }
            app.open_path(path.clone());
        }
        if app.tabs.is_empty() {
            app.tabs.push(editor::EditorTab::new("Untitled-1", ""));
        }
        // Activate the first opened file rather than the last.
        app.active_tab = 0;
        app
    }
}

// ── Helper: safe tab access (SEI CERT: bounds-checked, no panic) ───

impl Scitano {
    /// Returns a reference to the active tab if tabs are non-empty and index is valid.
    fn active_tab(&self) -> Option<&editor::EditorTab> {
        self.tabs.get(self.active_tab)
    }

    /// Mutable variant. Returns None if tabs are empty or index is out of range.
    fn active_tab_mut(&mut self) -> Option<&mut editor::EditorTab> {
        self.tabs.get_mut(self.active_tab)
    }

    /// Run `f` with the active tab, returning its result (None without a tab).
    fn with_active_tab<R>(&mut self, f: impl FnOnce(&mut editor::EditorTab) -> R) -> Option<R> {
        self.active_tab_mut().map(f)
    }

    /// Append a line to the chat log with bounded memory enforcement.
    /// SEI CERT/MISRA: prevents unbounded memory growth.
    fn log(&mut self, line: String) {
        self.chat_log.push(line);
        // Enforce entry limit
        if self.chat_log.len() > MAX_CHAT_LOG_ENTRIES {
            let drain_count = self.chat_log.len().saturating_sub(MAX_CHAT_LOG_ENTRIES);
            self.chat_log.drain(..drain_count);
        }
        // Enforce byte limit: drop oldest lines until the total fits,
        // always keeping at least one entry.
        let mut total_bytes: usize = self.chat_log.iter().map(|s| s.len()).sum();
        while total_bytes > MAX_CHAT_LOG_BYTES && self.chat_log.len() > 1 {
            total_bytes = total_bytes.saturating_sub(self.chat_log.remove(0).len());
        }
    }

    /// Clamp active_tab to valid range after tab removal.
    fn clamp_active_tab(&mut self) {
        if self.tabs.is_empty() {
            self.active_tab = 0;
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len().saturating_sub(1);
        }
    }

    /// Resolve a validated file path string from the active tab.
    /// Returns None (with log message) if no tab or no file path.
    fn require_file_path(&mut self) -> Option<PathBuf> {
        let tab = self.active_tab()?;
        let fp = tab.file_path.as_ref()?;
        Some(fp.clone())
    }

    /// Current selection as a trimmed non-empty string, if any.
    fn selected_text(&self) -> Option<String> {
        let sel = self.active_tab()?.content.selection()?;
        let trimmed = sel.trim().to_string();
        if trimmed.is_empty() { None } else { Some(trimmed) }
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
        if let Some(tab) = self.active_tab_mut() {
            match tab.save() {
                Ok(path) => self.log(format!("nano> [^O] Written to '{}'", path)),
                Err(e) => self.log(format!("sys> [ERROR] WriteOut failed: {}", e)),
            }
        }
    }

    /// Close the tab at index i without prompting (assumes clean or confirmed).
    fn close_tab_at(&mut self, i: usize) {
        if let Some(tab) = self.tabs.get(i) {
            let title = tab.title.clone();
            self.tabs.remove(i);
            self.clamp_active_tab();
            self.log(format!("nano> [^X] Closed buffer: {}", title));
        }
    }

    /// ^X / Close Tab: prompt before discarding unsaved changes.
    fn nano_exit(&mut self) {
        self.reset_kill();
        if self.tabs.is_empty() { return; }
        let i = self.active_tab.min(self.tabs.len().saturating_sub(1));
        let dirty = self.tabs.get(i).map(|t| t.is_dirty).unwrap_or(false);
        if dirty {
            self.pending_close = Some(PendingClose::Tab(i));
            self.log("sys> Buffer has unsaved changes. Save & Close / Discard / Cancel.".into());
        } else {
            self.close_tab_at(i);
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
    // Cursor columns are byte offsets on char boundaries, which the slicing
    // below relies on.
    //
    fn nano_kill_line(&mut self) {
        if self.tabs.is_empty() { self.reset_kill(); return; }

        let idx = self.active_tab;
        let Some(tab) = self.tabs.get_mut(idx) else { self.reset_kill(); return; };
        let (cur_line, cur_col) = tab.content.cursor_position();
        let text = tab.content.text();
        let lines: Vec<&str> = text.lines().collect();

        let Some(current_line) = lines.get(cur_line) else {
            self.reset_kill();
            return;
        };

        let killed: String;
        let was_consecutive = self.last_action_was_kill;

        if cur_col < current_line.len() {
            killed = match current_line.get(cur_col..) {
                Some(rest) => rest.to_string(),
                None => { self.reset_kill(); return; }
            };
            // Select to the line end and delete it: one undo step.
            tab.edit(Action::Select(code_editor::Motion::End));
            tab.edit(Action::Edit(Edit::Delete));
        } else if cur_line < lines.len().saturating_sub(1) {
            killed = "\n".to_string();
            tab.edit(Action::Edit(Edit::Delete));
        } else {
            self.last_action_was_kill = false;
            return;
        }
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
        self.last_action_was_kill = false;
        if self.kill_ring.is_empty() || self.tabs.is_empty() { return; }
        let to_paste = Arc::new(self.kill_ring.clone());
        self.with_active_tab(|tab| {
            tab.edit(Action::Edit(Edit::Paste(to_paste)));
        });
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

    /// ^W Where Is: search with the current selection (or the last query).
    /// Without a query, opens the Search menu.
    fn nano_where_is(&mut self) {
        self.reset_kill();
        let sel = self.selected_text().filter(|s| !s.contains('\n'));
        let query = sel.or_else(|| self.search_query.clone());
        match query {
            Some(q) => {
                self.search_query = Some(q.clone());
                self.find_from_cursor(true);
            }
            None => {
                self.log("nano> [^W] Where Is: select text, then ^W to find it.".into());
                self.active_menu = Some("Search".into());
                self.bottom_tab = BottomTab::Messages;
            }
        }
    }

    /// Repeat the last search (F3 forward, Shift+F3 backward via menu).
    fn find_again(&mut self, forward: bool) {
        self.reset_kill();
        if self.search_query.is_none() {
            self.nano_where_is();
            return;
        }
        self.find_from_cursor(forward);
    }

    /// Search the buffer for self.search_query relative to the cursor,
    /// wrapping at the edges, and move the cursor to the match.
    fn find_from_cursor(&mut self, forward: bool) {
        let Some(q) = self.search_query.clone() else { return; };
        let qchars: Vec<char> = q.chars().collect();
        let (cur_line, cur_byte_col, matches) = {
            let Some(tab) = self.active_tab() else { return; };
            let text = tab.content.text();
            let char_lines: Vec<Vec<char>> = text.lines().map(|l| l.chars().collect()).collect();
            let (cl, cc) = tab.content.cursor_position();
            let cur_char_col = char_lines.get(cl)
                .map(|l| editor::char_col_of(l, cc))
                .unwrap_or(0);
            (cl, cur_char_col, find_all_matches(&char_lines, &qchars))
        };
        if matches.is_empty() {
            self.log(format!("nano> [^W] '{}' not found.", q));
            return;
        }
        let target = if forward {
            matches.iter()
                .find(|(l, c)| *l > cur_line || (*l == cur_line && *c > cur_byte_col))
                .or_else(|| matches.first())
                .copied()
        } else {
            matches.iter().rev()
                .find(|(l, c)| *l < cur_line || (*l == cur_line && *c < cur_byte_col))
                .or_else(|| matches.last())
                .copied()
        };
        if let Some((l, c)) = target {
            self.with_active_tab(|tab| tab.move_cursor_to(l, c));
            self.log(format!("nano> [^W] '{}' found at line {}.", q, l.saturating_add(1)));
        }
    }

    /// ^\ Replace: two-step prompt (search text, then replacement).
    fn nano_replace(&mut self) {
        self.reset_kill();
        let prefill = self.selected_text().unwrap_or_default();
        self.open_prompt(PromptKind::ReplaceQuery, &prefill);
    }

    /// ^_ Go To Line: select a line number, then press ^_.
    fn nano_goto_line(&mut self) {
        self.reset_kill();
        let total = self.active_tab().map(|t| t.line_count()).unwrap_or(0);
        if let Some(sel) = self.selected_text() {
            if let Ok(n) = sel.parse::<usize>() {
                if n >= 1 && n <= total {
                    self.with_active_tab(|tab| tab.move_cursor_to(n.saturating_sub(1), 0));
                    self.log(format!("nano> [^_] Jumped to line {}.", n));
                    return;
                }
            }
        }
        self.log(format!(
            "nano> [^_] Go To Line: select a line number (1-{}) and press ^_.",
            total
        ));
        self.bottom_tab = BottomTab::Messages;
    }

    /// ^R Read File: insert a file's contents at the cursor (prompt).
    fn nano_read_file(&mut self) {
        self.open_prompt(PromptKind::Insert, "");
    }

    /// ^J Justify: reflow the current paragraph to 72 columns (nano's
    /// default fill width).
    fn nano_justify(&mut self) {
        self.reset_kill();
        match self.with_active_tab(|t| t.justify(JUSTIFY_WIDTH)) {
            Some(true) => self.log("sys> [^J] Paragraph justified.".into()),
            Some(false) => self.log("sys> [^J] Cursor is not in a paragraph.".into()),
            None => {}
        }
    }

    /// ^T Spell: pipe the buffer through `aspell list` asynchronously.
    fn nano_spell(&mut self) -> Task<Message> {
        self.reset_kill();
        let text = match self.active_tab() {
            Some(t) => t.content.text(),
            None => return Task::none(),
        };
        self.log("nano> [^T] Spell check (aspell)...".into());
        self.bottom_tab = BottomTab::Messages;
        Task::perform(
            async move {
                let attempt = spell_check(&text);
                attempt.unwrap_or(ProcOutput {
                    success: false,
                    stdout: String::new(),
                    stderr: "aspell is not installed on this system.".into(),
                })
            },
            Message::SpellFinished,
        )
    }

    /// ^E Match Brace: find the nearest brace at/after the cursor and log
    /// the position of its counterpart.
    fn nano_match_brace(&mut self) {
        self.reset_kill();
        let (text, cl, cc) = match self.active_tab() {
            Some(tab) => {
                let (cl, cc) = tab.content.cursor_position();
                (tab.content.text(), cl, cc)
            }
            None => return,
        };
        let char_lines: Vec<Vec<char>> = text.lines().map(|l| l.chars().collect()).collect();
        let pairs: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];

        let start_col = char_lines.get(cl)
            .map(|l| editor::char_col_of(l, cc))
            .unwrap_or(0);
        let mut found: Option<(usize, usize, char)> = None;
        'find: for (l, line) in char_lines.iter().enumerate() {
            let skip = if l == cl { start_col } else { 0 };
            for (c, &ch) in line.iter().enumerate().skip(skip) {
                if pairs.iter().any(|(o, x)| *o == ch || *x == ch) {
                    found = Some((l, c, ch));
                    break 'find;
                }
            }
        }
        let Some((l, c, ch)) = found else {
            self.log("nano> No brace found at or after the cursor.".into());
            return;
        };
        let is_open = pairs.iter().any(|(o, _)| *o == ch);
        let match_ch = pairs.iter()
            .find_map(|(o, x)| if *o == ch { Some(*x) } else if *x == ch { Some(*o) } else { None })
            .unwrap_or(ch);

        let mut depth = 0usize;
        let mut result: Option<(usize, usize)> = None;
        if is_open {
            'open: for (l2, line) in char_lines.iter().enumerate().skip(l) {
                let skip = if l2 == l { c.saturating_add(1) } else { 0 };
                for (c2, &ch2) in line.iter().enumerate().skip(skip) {
                    if ch2 == ch {
                        depth = depth.saturating_add(1);
                    } else if ch2 == match_ch {
                        if depth == 0 { result = Some((l2, c2)); break 'open; }
                        depth = depth.saturating_sub(1);
                    }
                }
            }
        } else {
            'close: for (l2, line) in char_lines.iter().enumerate().rev().take(l.saturating_add(1)).rev() {
                let upto = if l2 == l { c } else { line.len() };
                for (c2, &ch2) in line.iter().enumerate().take(upto).rev() {
                    if ch2 == ch {
                        depth = depth.saturating_add(1);
                    } else if ch2 == match_ch {
                        if depth == 0 { result = Some((l2, c2)); break 'close; }
                        depth = depth.saturating_sub(1);
                    }
                }
            }
        }
        match result {
            Some((ml, mc)) => self.log(format!(
                "nano> '{}' at {}:{} matches '{}' at {}:{}.",
                ch, l.saturating_add(1), c.saturating_add(1),
                match_ch, ml.saturating_add(1), mc.saturating_add(1)
            )),
            None => self.log(format!("nano> '{}' at {}:{} has no match.", ch,
                l.saturating_add(1), c.saturating_add(1))),
        }
    }

    fn nano_undo(&mut self) {
        self.reset_kill();
        let undone = self.with_active_tab(|tab| tab.undo()).unwrap_or(false);
        self.log(if undone {
            "nano> [^Z] Undo.".into()
        } else {
            "nano> [^Z] Nothing to undo.".into()
        });
    }

    fn nano_redo(&mut self) {
        self.reset_kill();
        let redone = self.with_active_tab(|tab| tab.redo()).unwrap_or(false);
        self.log(if redone {
            "nano> [^Y] Redo.".into()
        } else {
            "nano> [^Y] Nothing to redo.".into()
        });
    }

    fn nano_select_all(&mut self) {
        self.reset_kill();
        self.with_active_tab(|tab| tab.content.perform(Action::SelectAll));
    }

    // -- Build System (Geany-style: separate Compile/Build/Run) ------
    // SEI CERT: All commands use argument vectors, never shell strings.
    // All processes run on the async runtime; the UI stays responsive.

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

    /// Resolve a run command from the table. Returns (program, args).
    /// For "rs" the program is the compiled artifact next to the source.
    fn resolve_run_cmd(syntax: &str, path: &std::path::Path) -> Option<(String, Vec<String>)> {
        let dir = path.parent().unwrap_or(std::path::Path::new(".")).to_string_lossy().to_string();
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let path_str = path.to_string_lossy().to_string();
        RUN_CMDS.iter()
            .find(|(s, _, _)| *s == syntax)
            .map(|(_, bin, args)| {
                if bin.is_empty() {
                    (format!("{}/{}", dir, stem), Vec::new())
                } else {
                    (bin.to_string(),
                     args.iter().map(|a| a.replace("{path}", &path_str)).collect())
                }
            })
    }

    /// Kick off the run step for an already-built context.
    fn spawn_run(&mut self, ctx: &BuildContext) -> Task<Message> {
        match Self::resolve_run_cmd(&ctx.syntax, std::path::Path::new(&ctx.path)) {
            Some((bin, args)) => {
                let cwd = std::path::Path::new(&ctx.path).parent().map(|d| d.to_path_buf());
                self.start_process("Run", &bin, args, cwd);
                Task::none()
            }
            None => {
                self.log(format!("build> [FAIL] No runner for '{}'.", ctx.syntax));
                Task::none()
            }
        }
    }

    fn compile_only(&mut self) -> Task<Message> {
        self.reset_kill();
        let Some((syntax, path_str)) =
            self.build_preamble("build> Compiling", BottomTab::BuildLogs)
        else { return Task::none(); };
        let Some((cmd, args)) = Self::resolve_compile_cmd(&syntax, &path_str) else {
            self.log(format!("build> [FAIL] No compiler for '{}'.", syntax));
            self.bottom_tab = BottomTab::BuildLogs;
            return Task::none();
        };
        self.bottom_tab = BottomTab::BuildLogs;
        Task::perform(async move { run_proc(cmd, &args) }, Message::CompileFinished)
    }

    fn build_and_run(&mut self) -> Task<Message> {
        self.reset_kill();
        let Some(fp) = self.require_file_path() else {
            self.log("sys> [ERROR] Build: No file path. Save first (^O).".into());
            return Task::none();
        };
        if !self.auto_save_if_dirty() {
            self.bottom_tab = BottomTab::BuildLogs;
            return Task::none();
        }
        let syntax = self.active_tab().map(|t| t.get_syntax()).unwrap_or("txt").to_string();
        let path_str = fp.to_string_lossy().to_string();
        self.log(format!("build> Build & Run ({}) ...", syntax));

        // Compiled languages: build an executable, then run it.
        let build: Option<(&'static str, Vec<String>)> = BUILD_LINK_CMDS.iter()
            .find(|(s, _, _)| *s == syntax)
            .map(|&(_, bin, extra)| {
                let output = format!("{}/{}",
                    fp.parent().unwrap_or(std::path::Path::new(".")).to_string_lossy(),
                    fp.file_stem().unwrap_or_default().to_string_lossy());
                let mut args = vec![path_str.clone(), "-o".into(), output];
                if let Some(flag) = extra { args.push(flag.to_string()); }
                (bin, args)
            });

        let ctx = BuildContext { syntax: syntax.clone(), path: path_str };
        match build {
            Some((bin, args)) => Task::perform(
                async move { run_proc(bin, &args) },
                move |out| Message::BuildCompiled(out, ctx.clone()),
            ),
            None => self.spawn_run(&ctx),
        }
    }

    fn run_only(&mut self) -> Task<Message> {
        self.reset_kill();
        let Some(fp) = self.require_file_path() else {
            self.log("sys> [ERROR] Run: No file path. Save first (^O).".into());
            return Task::none();
        };
        if !self.auto_save_if_dirty() {
            self.bottom_tab = BottomTab::BuildLogs;
            return Task::none();
        }
        let ctx = BuildContext {
            syntax: self.active_tab().map(|t| t.get_syntax()).unwrap_or("txt").to_string(),
            path: fp.to_string_lossy().to_string(),
        };
        self.log(format!("build> Run ({}) ...", ctx.syntax));
        self.bottom_tab = BottomTab::BuildLogs;
        self.spawn_run(&ctx)
    }

    fn lint_syntax(&mut self) -> Task<Message> {
        self.reset_kill();
        let Some((syntax, path_str)) =
            self.build_preamble("diag> Linting", BottomTab::Diagnostics)
        else { return Task::none(); };
        let Some((cmd, args)) = LINT_CMDS.iter()
            .find(|(s, _, _)| *s == syntax)
            .map(|(_, bin, a)| (*bin, a.iter().map(|x| x.replace("{path}", &path_str)).collect::<Vec<_>>()))
        else {
            self.log(format!("diag> [SKIP] No linter for '{}'.", syntax));
            self.bottom_tab = BottomTab::Diagnostics;
            return Task::none();
        };
        self.bottom_tab = BottomTab::Diagnostics;
        Task::perform(async move { run_proc(cmd, &args) }, Message::LintFinished)
    }

    /// Common preamble for build/lint: auto-save, get syntax + path.
    /// Returns (syntax_token, path_string) or None if tabs empty / no path.
    fn build_preamble(&mut self, label: &str, fail_tab: BottomTab) -> Option<(String, String)> {
        if !self.auto_save_if_dirty() { self.bottom_tab = fail_tab; return None; }
        let tab = self.active_tab()?;
        let syntax = tab.get_syntax().to_string();
        let path_str = tab.file_path.as_ref()?.to_string_lossy().to_string();
        self.log(format!("{}: {} ...", label, syntax));
        Some((syntax, path_str))
    }

    fn log_proc_output(&mut self, output: &ProcOutput) {
        output.stdout.lines().for_each(|l| self.log(format!("out> {}", l)));
        output.stderr.lines().for_each(|l| self.log(format!("err> {}", l)));
        if output.stdout.is_empty() && output.stderr.is_empty() {
            self.log("build> Execution completed (no output).".into());
        }
    }

    fn fetch_aider_models() -> Vec<String> {
        // SRE: never modify PATH via string concat into a shell — pass the
        // augmented PATH directly to the child process environment.
        let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
        let local_bin = format!("{}/.local/bin", home);
        let cmd = Command::new("aider")
            .env("PATH", format!("{}:{}", local_bin, std::env::var("PATH").unwrap_or_default()))
            .args(["--list-models", "ollama"])
            .output();
        if let Ok(out) = cmd {
            let txt = String::from_utf8_lossy(&out.stdout);
            let mut models: Vec<String> = txt.lines()
                .filter(|l| l.trim().starts_with("- "))
                .map(|l| l.trim().replace("- ", ""))
                .collect();
            models.sort();
            models.dedup();
            if !models.is_empty() { return models; }
        }
        vec!["ollama/llama3".into(), "ollama/mistral".into()]
    }

    /// Path of the session file: ~/.config/scitano/session.txt
    fn session_file() -> Option<PathBuf> {
        let home = std::env::var("HOME").ok()?;
        let dir = PathBuf::from(home).join(".config").join("scitano");
        std::fs::create_dir_all(&dir).ok()?;
        Some(dir.join("session.txt"))
    }

    fn save_session(&mut self) {
        self.reset_kill();
        let Some(file) = Self::session_file() else {
            self.log("sys> [ERROR] Cannot resolve ~/.config/scitano.".into());
            return;
        };
        let paths: Vec<String> = self.tabs.iter()
            .filter_map(|t| t.file_path.as_ref().map(|p| p.to_string_lossy().to_string()))
            .collect();
        let body = if paths.is_empty() {
            String::new()
        } else {
            format!("{}\n", paths.join("\n"))
        };
        match std::fs::write(&file, body) {
            Ok(_) => self.log(format!("session> Saved {} path(s) to {}.",
                paths.len(), file.to_string_lossy())),
            Err(e) => self.log(format!("sys> [ERROR] Save session failed: {}", e)),
        }
    }

    fn load_session(&mut self) {
        self.reset_kill();
        let Some(file) = Self::session_file() else {
            self.log("sys> [ERROR] Cannot resolve ~/.config/scitano.".into());
            return;
        };
        match std::fs::read_to_string(&file) {
            Ok(text) => {
                let mut opened = 0usize;
                for line in text.lines() {
                    let p = line.trim();
                    if p.is_empty() { continue; }
                    let pb = PathBuf::from(p);
                    if pb.is_file() {
                        self.open_path(pb);
                        opened = opened.saturating_add(1);
                    }
                }
                self.bottom_tab = BottomTab::Messages;
                self.log(format!("session> Loaded {} file(s) from {}.",
                    opened, file.to_string_lossy()));
            }
            Err(e) => self.log(format!("sys> [ERROR] Load session failed: {}", e)),
        }
    }

    fn toggle_bookmark(&mut self) {
        self.last_action_was_kill = false;
        let toggled = self.with_active_tab(|tab| {
            let line = tab.content.cursor_position().0.saturating_add(1);
            tab.toggle_bookmark(line);
        }).is_some();
        if toggled {
            let n = self.active_tab().map(|t| t.bookmarks.len()).unwrap_or(0);
            self.log(format!("bookmark> Toggled line at cursor. Total: {}", n));
        }
    }

    fn clear_bookmarks(&mut self) {
        self.last_action_was_kill = false;
        self.with_active_tab(|tab| tab.bookmarks.clear());
        self.log("bookmark> All cleared.".into());
    }

    /// Jump to the next/prev bookmark relative to the cursor (wrapping).
    fn goto_bookmark(&mut self, forward: bool) {
        self.reset_kill();
        let (bookmarks, cursor_line) = match self.active_tab() {
            Some(t) => (t.bookmarks.clone(), t.content.cursor_position().0),
            None => return,
        };
        if bookmarks.is_empty() {
            self.log("bookmark> No bookmarks. Use Search > Toggle Bookmark (^B).".into());
            return;
        }
        let target = if forward {
            bookmarks.iter().copied()
                .find(|&b| b > cursor_line.saturating_add(1))
                .or_else(|| bookmarks.first().copied())
        } else {
            bookmarks.iter().copied()
                .rev()
                .find(|&b| b < cursor_line.saturating_add(1))
                .or_else(|| bookmarks.last().copied())
        };
        if let Some(b) = target {
            self.with_active_tab(|tab| tab.move_cursor_to(b.saturating_sub(1), 0));
            self.log(format!("bookmark> Jumped to line {}.", b));
        }
    }

    // -- Ported from the 2.0 working line: process runner, diagnostics,
    //    properties, printing, full screen ---------------------------

    /// An empty tab bound to `path`, written on ^O (nano's behavior for a
    /// file name that doesn't exist yet).
    fn new_buffer_for(&mut self, path: &std::path::Path) {
        let title = path.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "file".into());
        let mut tab = editor::EditorTab::new(&title, "");
        tab.file_path = Some(path.to_path_buf());
        self.tabs.push(tab);
        self.active_tab = self.tabs.len().saturating_sub(1);
        self.log(format!("sys> New file '{}' (written on ^O).", path.to_string_lossy()));
    }

    /// Parent directory of the active tab's file, for command cwd context.
    fn active_tab_cwd(&self) -> Option<PathBuf> {
        self.active_tab()
            .and_then(|t| t.file_path.clone())
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
    }

    /// Register a process to run on a worker thread. Its output streams
    /// into the Build Logs pane via the process subscription; Stop
    /// Executing kills it through the shared flag. Starting a new process
    /// stops the previous one.
    fn start_process(&mut self, label: &str, program: &str, args: Vec<String>, cwd: Option<PathBuf>) {
        if let Some(old) = self.running.take() {
            old.stop.store(true, Ordering::Relaxed);
        }
        self.run_counter = self.run_counter.wrapping_add(1);
        let id = self.run_counter;
        self.log(format!("build> {}: {} {}", label, program, args.join(" ")));
        self.running = Some(ProcessJob {
            id,
            spec: ProcessSpec { program: program.to_string(), args, cwd },
            stop: Arc::new(AtomicBool::new(false)),
        });
        self.bottom_tab = BottomTab::BuildLogs;
    }

    fn stop_executing(&mut self) {
        self.reset_kill();
        match self.running.as_ref() {
            Some(job) => {
                job.stop.store(true, Ordering::Relaxed);
                self.log("build> Stop requested; killing process...".into());
            }
            None => self.log("build> Nothing is running.".into()),
        }
    }

    /// Cycle through logged diagnostics that carry a path:line:col
    /// reference and jump to the matching file + line.
    fn jump_diagnostic(&mut self, forward: bool) {
        self.reset_kill();
        let refs: Vec<(String, usize, usize)> = self.chat_log.iter()
            .filter_map(|l| parse_diagnostic(l))
            .collect();
        if refs.is_empty() {
            self.log("message> No diagnostics with file:line references.".into());
            return;
        }
        let count = refs.len();
        let next_index = if forward {
            self.diagnostic_index.saturating_add(1)
        } else {
            self.diagnostic_index.saturating_add(count.saturating_sub(1))
        };
        self.diagnostic_index = next_index.rem_euclid(count);
        let Some((path, line, col)) = refs.get(self.diagnostic_index).cloned() else {
            return;
        };

        // Relative paths in compiler output are relative to the directory
        // the build ran in: the active file's directory.
        let resolved = {
            let p = PathBuf::from(&path);
            if p.is_absolute() { p } else {
                self.active_tab_cwd().map(|d| d.join(&p)).unwrap_or(p)
            }
        };
        // Switch to the tab if it is already open; otherwise load it.
        let existing = self.tabs.iter().position(|t| {
            t.file_path.as_ref().is_some_and(|fp| fp == &resolved || fp.ends_with(&path))
        });
        let tab_index = match existing {
            Some(i) => i,
            None => {
                let before = self.tabs.len();
                self.open_path(resolved);
                if self.tabs.len() == before { return; }
                self.tabs.len().saturating_sub(1)
            }
        };
        self.active_tab = tab_index;
        self.with_active_tab(|t| t.move_cursor_to(line.saturating_sub(1), col.saturating_sub(1)));
        self.log(format!(
            "message> Diagnostic {}/{}: {}:{}:{}",
            self.diagnostic_index.saturating_add(1), count, path, line, col
        ));
    }

    /// Open one of the SciTE-style properties files in a tab (an empty
    /// buffer bound to the path when it doesn't exist yet).
    fn open_properties(&mut self, which: &str) {
        self.reset_kill();
        let dir = scitano_config_dir();
        let path = match which {
            "User" => dir.join("SciTEUser.properties"),
            "Global" => {
                let system = std::path::Path::new("/etc/scitano/SciTEGlobal.properties");
                if system.exists() { system.to_path_buf() } else { dir.join("SciTEGlobal.properties") }
            }
            "Local" => self.active_tab_cwd()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".SciTElocal.properties"),
            _ => dir.join("abbreviations"),
        };
        self.log(format!("properties> {} properties: {}", which, path.display()));
        if let Some(i) = self.tabs.iter().position(|t| t.file_path.as_ref() == Some(&path)) {
            self.active_tab = i;
        } else if path.exists() {
            self.open_path(path);
        } else {
            if let Some(parent) = path.parent() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    self.log(format!("sys> [ERROR] {}: {}", parent.display(), e));
                }
            }
            self.new_buffer_for(&path);
        }
    }

    /// Print the active buffer through the system print queue (`lp`).
    fn print_buffer(&mut self) {
        self.reset_kill();
        let Some(tab) = self.active_tab() else { return; };
        let text = tab.content.text();
        let title = tab.title.replace('/', "_");
        let tmp = std::env::temp_dir().join(format!("scitano-print-{}-{}", std::process::id(), title));
        match std::fs::write(&tmp, &text) {
            Ok(()) => self.start_process("Print", "lp", vec![tmp.to_string_lossy().to_string()], None),
            Err(e) => self.log(format!("sys> [ERROR] Print staging: {}", e)),
        }
    }

    fn toggle_fullscreen(&mut self) -> Task<Message> {
        self.is_fullscreen = !self.is_fullscreen;
        let mode = if self.is_fullscreen { Mode::Fullscreen } else { Mode::Windowed };
        self.log(format!("view> Full screen: {}.", if self.is_fullscreen { "on" } else { "off" }));
        iced::window::get_latest().and_then(move |id| iced::window::change_mode(id, mode))
    }

    // -- Nano-style bottom prompts (no external dialog dependency) ----

    /// Open a path synchronously into a new tab.
    fn open_path(&mut self, path: PathBuf) {
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let title = path.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "file".into());
                let mut tab = editor::EditorTab::new(&title, &text);
                tab.file_path = Some(path.clone());
                self.tabs.push(tab);
                self.active_tab = self.tabs.len().saturating_sub(1);
                self.log(format!("sys> Opened '{}'.", path.to_string_lossy()));
            }
            Err(e) => self.log(format!("sys> [ERROR] Open failed: {}", e)),
        }
    }

    fn open_prompt(&mut self, kind: PromptKind, prefill: &str) {
        self.reset_kill();
        if self.active_tab().is_none()
            && !matches!(kind, PromptKind::Open | PromptKind::SaveAs | PromptKind::RunCommand | PromptKind::RunLua)
        {
            return;
        }
        let hint = match kind {
            PromptKind::RunCommand => "type a shell command (runs in the file's directory), Enter runs, Esc cancels",
            PromptKind::ReplaceQuery | PromptKind::ReplaceWith => "type the text, Enter confirms, Esc cancels",
            _ => "type the path, Tab completes, Enter confirms, Esc cancels",
        };
        self.log(format!("sys> {}: {}.", kind.label().trim_end_matches(": "), hint));
        self.bottom_tab = BottomTab::Messages;
        self.prompt = Some(FilePrompt::new(kind, prefill));
    }

    /// Open Selected: treat the current selection as a path when valid,
    /// otherwise start an Open prompt prefilled with the selection.
    fn open_selected(&mut self) {
        self.reset_kill();
        if let Some(sel) = self.selected_text() {
            let p = PathBuf::from(&sel);
            if p.is_file() {
                self.open_path(p);
                return;
            }
        }
        let prefill = self.selected_text().unwrap_or_default();
        self.open_prompt(PromptKind::Open, &prefill);
    }

    /// Route a key press to the open prompt. Returns true when the key was
    /// consumed (the caller must then ignore buffer-side handling).
    fn prompt_key(&mut self, key: &Key, modifiers: &Modifiers, text: &Option<String>) -> bool {
        let Some(prompt) = self.prompt.as_mut() else { return false; };
        match key {
            Key::Named(key::Named::Enter) => { self.prompt_confirm(); }
            Key::Named(key::Named::Escape) => { self.prompt_cancel(); }
            Key::Named(key::Named::Tab) => { self.prompt_complete(); }
            Key::Named(key::Named::Backspace) => prompt.backspace(),
            Key::Named(key::Named::Delete) => prompt.delete(),
            Key::Named(key::Named::ArrowLeft) => prompt.left(),
            Key::Named(key::Named::ArrowRight) => prompt.right(),
            Key::Named(key::Named::Home) => prompt.home(),
            Key::Named(key::Named::End) => prompt.end(),
            Key::Character(c)
                if !modifiers.control() && !modifiers.alt() && !modifiers.logo() =>
            {
                // Prefer the produced text: it carries the applied shift
                // (uppercase letters, shifted symbols like `~`).
                match text.as_deref() {
                    Some(t) if !t.is_empty() => prompt.insert_str(t),
                    _ => prompt.insert_str(c),
                }
            }
            _ => {}
        }
        true
    }

    fn prompt_cancel(&mut self) {
        self.prompt = None;
        self.pending_replace = None;
        self.log("sys> Cancelled.".into());
    }

    /// Enter on the prompt: dispatch by kind. Directory paths enter the
    /// directory (nano-style); errors keep the prompt open.
    fn prompt_confirm(&mut self) {
        let Some((kind, raw)) = self.prompt.as_ref()
            .map(|p| (p.kind, p.input.trim().to_string()))
        else { return; };
        if raw.is_empty() {
            self.prompt_cancel();
            return;
        }
        match kind {
            PromptKind::ReplaceQuery => {
                self.pending_replace = Some((raw.clone(), String::new()));
                self.prompt = Some(FilePrompt::new(PromptKind::ReplaceWith, ""));
                self.log(format!("sys> Replace '{}' with:", raw));
            }
            PromptKind::ReplaceWith => {
                let Some((query, _)) = self.pending_replace.take() else {
                    self.prompt_cancel();
                    return;
                };
                let count = self.with_active_tab(|tab| tab.replace_all(&query, &raw)).unwrap_or(0);
                self.prompt = None;
                if count == 0 {
                    self.log(format!("nano> [^\\] '{}' not found.", query));
                } else {
                    self.log(format!("nano> [^\\] Replaced {} occurrence(s) of '{}' with '{}'.",
                        count, query, raw));
                }
            }
            PromptKind::RunCommand => {
                // Same trust level as Build: the user's own shell line, one
                // `sh -c` argument vector, cwd = the active file's directory.
                self.prompt = None;
                let cwd = self.active_tab_cwd();
                self.start_process("Run Command", "sh", vec!["-c".into(), raw], cwd);
            }
            PromptKind::RunLua => {
                self.prompt = None;
                let path = expand_tilde(&raw);
                let cwd = self.active_tab_cwd();
                self.start_process("Lua", "lua", vec![path], cwd);
            }
            PromptKind::Open | PromptKind::Insert | PromptKind::SaveAs => {
                let path = expand_tilde(&raw);
                let pb = PathBuf::from(&path);
                if pb.is_dir() {
                    // Enter the directory: list it and keep the prompt open.
                    self.log(format!("sys> {}:", path));
                    self.list_dir(&pb);
                    self.prompt = Some(FilePrompt::new(kind, &format!("{}/", path)));
                    return;
                }
                match kind {
                    PromptKind::Open => {
                        if pb.is_file() {
                            self.open_path(pb);
                            self.prompt = None;
                        } else {
                            self.log(format!("sys> [ERROR] No such file: {}", path));
                        }
                    }
                    PromptKind::Insert => {
                        match std::fs::read_to_string(&pb) {
                            Ok(text) => {
                                let bytes = text.len();
                                self.with_active_tab(|tab| tab.insert_text(&text));
                                self.prompt = None;
                                self.log(format!("nano> [^R] Inserted {} ({} bytes).", path, bytes));
                            }
                            Err(e) => self.log(format!("sys> [ERROR] Insert failed: {}", e)),
                        }
                    }
                    PromptKind::SaveAs => {
                        if let Some(parent) = pb.parent() {
                            if !parent.as_os_str().is_empty() && !parent.exists() {
                                self.log(format!("sys> [ERROR] Directory does not exist: {}",
                                    parent.to_string_lossy()));
                                return;
                            }
                        }
                        let result = self.with_active_tab(|tab| tab.save_as(&path));
                        match result {
                            Some(Ok(p)) => {
                                self.prompt = None;
                                self.log(format!("nano> Saved to '{}'.", p));
                            }
                            Some(Err(e)) => self.log(format!("sys> [ERROR] Save failed: {}", e)),
                            None => { self.prompt = None; }
                        }
                    }
                    PromptKind::ReplaceQuery | PromptKind::ReplaceWith
                    | PromptKind::RunCommand | PromptKind::RunLua => unreachable!(),
                }
            }
        }
    }

    /// Tab on the prompt: complete the final path component against the
    /// parent directory. Lists matches in the Messages pane.
    fn prompt_complete(&mut self) {
        let Some(prompt) = self.prompt.as_ref() else { return; };
        if matches!(prompt.kind, PromptKind::RunCommand | PromptKind::ReplaceQuery | PromptKind::ReplaceWith) {
            return;
        }
        let raw = prompt.input.clone();
        let (dir_part, prefix) = match raw.rfind('/') {
            Some(i) => (raw[..i.saturating_add(1)].to_string(), raw[i.saturating_add(1)..].to_string()),
            None => (String::new(), raw.clone()),
        };
        let expanded_dir = if dir_part.is_empty() {
            String::new()
        } else {
            expand_tilde(&dir_part)
        };
        let dir = if expanded_dir.is_empty() {
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
        } else {
            PathBuf::from(&expanded_dir)
        };
        let Ok(entries) = std::fs::read_dir(&dir) else {
            self.log(format!("sys> [ERROR] Cannot read directory: {}", dir.to_string_lossy()));
            return;
        };
        let mut names: Vec<String> = entries.flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.starts_with(&prefix))
            .collect();
        names.sort();
        if names.is_empty() {
            self.log(format!("sys> No matches for '{}' in {}.", prefix, dir.to_string_lossy()));
            return;
        }
        let is_dir = |d: &std::path::Path, n: &str| d.join(n).is_dir();
        let completed = match names.first() {
            Some(n0) if names.len() == 1 => {
                let n = n0.clone();
                if is_dir(&dir, &n) { format!("{}/", n) } else { n }
            }
            _ => {
                let lcp = longest_common_prefix(&names);
                self.log(format!("sys> Matches: {}", names.join("  ")));
                lcp
            }
        };
        if completed.len() > prefix.len() || names.len() == 1 {
            let new_input = format!("{}{}", dir_part, completed);
            let caret = new_input.chars().count();
            if let Some(p) = self.prompt.as_mut() {
                p.input = new_input;
                p.caret = caret;
            }
        }
    }

    fn list_dir(&mut self, dir: &std::path::Path) {
        let Ok(entries) = std::fs::read_dir(dir) else { return; };
        let mut names: Vec<String> = entries.flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .map(|n| if dir.join(&n).is_dir() { format!("{}/", n) } else { n })
            .collect();
        names.sort();
        for n in names.iter().take(100) {
            self.log(format!("  {}", n));
        }
        if names.len() > 100 {
            self.log(format!("  ... ({} more)", names.len().saturating_sub(100)));
        }
    }

    fn save_as_prompt(&mut self) {
        let prefill = self.active_tab()
            .map(|t| t.title.clone())
            .unwrap_or_default();
        self.open_prompt(PromptKind::SaveAs, &prefill);
    }

    fn reload_file(&mut self) {
        self.reset_kill();
        match self.with_active_tab(|tab| tab.reload()) {
            Some(Ok(())) => self.log("sys> Reloaded from disk.".into()),
            Some(Err(e)) => self.log(format!("sys> [ERROR] {}", e)),
            None => {}
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        // Raw keyboard listener. Unlike keyboard::on_key_press (which only
        // sees events no widget captured), this sees every key press and
        // carries the produced text — required so the bottom prompt receives
        // properly cased input even while the buffer editor is focused.
        let keyboard = iced::event::listen_with(|event, _status, _window| match event {
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key, modifiers, text, ..
            }) => Some(Message::KeyboardEvent(key, modifiers, text.map(String::from))),
            _ => None,
        });
        // While a process runs, a dedicated worker thread streams its
        // stdout/stderr lines through a channel keyed by run id. The async
        // side only awaits a completion signal, so no executor thread ever
        // blocks on child IO.
        let Some(job) = &self.running else { return keyboard; };
        let run_id = job.id;
        let spec = job.spec.clone();
        let stop = job.stop.clone();
        let stream = iced::stream::channel(512, move |out| async move {
            let (done_tx, done_rx) = iced::futures::channel::oneshot::channel::<()>();
            std::thread::spawn(move || {
                run_process_blocking(run_id, spec, stop, out);
                let _ = done_tx.send(());
            });
            let _ = done_rx.await;
        });
        Subscription::batch([keyboard, Subscription::run_with_id(run_id, stream)])
    }

    // ── Update (message dispatcher) ────────────────────────────────

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::KeyboardEvent(key, modifiers, text) => {
                // While a prompt is open it owns the keyboard (nano-style).
                if self.prompt.is_some() {
                    if let (Key::Character(c), true) = (&key, modifiers.control()) {
                        if c.as_ref() == "v" {
                            return iced::clipboard::read().map(|opt| {
                                Message::PromptPaste(opt.unwrap_or_default())
                            });
                        }
                    }
                    self.prompt_key(&key, &modifiers, &text);
                    return Task::none();
                }
                // Named keys first (F3/F5/Escape), regardless of modifiers.
                if let Key::Named(named) = &key {
                    match named {
                        key::Named::F3 => {
                            // Repeat the last search once there is one
                            // (Shift+F3 backwards); otherwise Open Selected.
                            if self.search_query.is_some() {
                                self.find_again(!modifiers.shift());
                            } else {
                                self.open_selected();
                            }
                        }
                        key::Named::F11 => return self.toggle_fullscreen(),
                        key::Named::F5 => return self.run_only(),
                        key::Named::Escape => { self.active_menu = None; return Task::none(); }
                        _ => {}
                    }
                }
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
                            "t" | "T" => return self.nano_spell(),
                            "b" | "B" => return self.build_and_run(),
                            "l" | "L" => return self.lint_syntax(),
                            "d" | "D" => { self.with_active_tab(|tab| {
                                tab.edit(Action::Edit(Edit::Delete));
                            }); }
                            "e" | "E" => { self.with_active_tab(|tab| {
                                tab.content.perform(Action::Move(
                                    code_editor::Motion::End));
                            }); }
                            "z" | "Z" => self.nano_undo(),
                            "y" | "Y" => self.nano_redo(),
                            "_" => self.nano_goto_line(),
                            "\\" => self.nano_replace(),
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

                let task = self.dispatch_action(act);
                self.active_menu = None;
                return task;
            }
            Message::TabSelected(i) => { self.reset_kill(); self.active_tab = i; }
            Message::CloseTab(i) => {
                self.reset_kill();
                let dirty = self.tabs.get(i).map(|t| t.is_dirty).unwrap_or(false);
                if dirty {
                    self.pending_close = Some(PendingClose::Tab(i));
                    self.log("sys> Buffer has unsaved changes. Save & Close / Discard / Cancel.".into());
                } else {
                    self.close_tab_at(i);
                }
            }
            Message::BottomTabSelected(tab) => { self.reset_kill(); self.bottom_tab = tab; }
            Message::EditorAction(action) => {
                self.reset_kill();
                // EditorTab::edit records undo history and only marks the
                // buffer dirty for actions that change text.
                self.with_active_tab(|tab| tab.edit(action));
            }
            Message::EditorRightClick => {
                self.reset_kill();
                self.active_menu = if self.active_menu.as_deref() == Some("EditorContext") {
                    None
                } else {
                    Some("EditorContext".into())
                };
            }
            Message::ToggleWordWrap(v) => { self.config.word_wrap = v; }
            Message::ToggleLineNumbers(v) => { self.config.show_line_numbers = v; }
            Message::ToggleSymbolTree(v) => { self.show_symbol_tree = v; }
            Message::CompileFinished(out) => {
                let clean = out.success && out.stdout.is_empty() && out.stderr.is_empty();
                self.log_proc_output(&out);
                if clean { self.log("build> Compile: OK".into()); }
            }
            Message::BuildCompiled(out, ctx) => {
                self.log_proc_output(&out);
                if out.success {
                    return self.spawn_run(&ctx);
                }
                self.log("build> Build failed; skipping run.".into());
            }
            Message::LintFinished(out) => {
                let clean = out.success && out.stdout.is_empty() && out.stderr.is_empty();
                self.log_proc_output(&out);
                if clean { self.log("diag> OK: No issues.".into()); }
            }
            Message::SpellFinished(out) => {
                self.log_proc_output(&out);
                if out.success && out.stdout.is_empty() {
                    self.log("nano> Spell check: no misspellings found.".into());
                }
            }
            Message::ModelsFetched(models) => {
                if models.is_empty() {
                    self.log("ai> [WARN] No models found.".into());
                } else {
                    self.log(format!("ai> Models: {:?}", models));
                }
                self.aider_models = models;
            }
            Message::PromptConfirm => self.prompt_confirm(),
            Message::PromptCancel => self.prompt_cancel(),
            Message::PromptComplete => self.prompt_complete(),
            Message::PromptPaste(text) => {
                if let Some(p) = self.prompt.as_mut() {
                    if !text.is_empty() {
                        p.insert_str(&text.replace('\n', " "));
                    }
                }
            }
            Message::ConfirmCloseSave => match self.pending_close.take() {
                Some(PendingClose::Tab(i)) => {
                    let mut save_failed = false;
                    if let Some(tab) = self.tabs.get_mut(i) {
                        if let Err(e) = tab.save() {
                            self.log(format!("sys> [ERROR] Save failed: {}", e));
                            save_failed = true;
                        }
                    }
                    if !save_failed {
                        self.close_tab_at(i);
                    }
                }
                Some(PendingClose::ExitApp) => {
                    let mut failures: Vec<String> = Vec::new();
                    for tab in self.tabs.iter_mut() {
                        if tab.is_dirty {
                            if let Err(e) = tab.save() {
                                failures.push(e.to_string());
                            }
                        }
                    }
                    if failures.is_empty() {
                        std::process::exit(0);
                    }
                    for e in failures {
                        self.log(format!("sys> [ERROR] Save failed: {}", e));
                    }
                }
                None => {}
            },
            Message::ConfirmCloseDiscard => match self.pending_close.take() {
                Some(PendingClose::Tab(i)) => self.close_tab_at(i),
                Some(PendingClose::ExitApp) => std::process::exit(0),
                None => {}
            },
            Message::ConfirmCloseCancel => {
                self.pending_close = None;
                self.log("sys> Close cancelled.".into());
            }
            Message::GotoLine(n) => {
                self.with_active_tab(|tab| tab.move_cursor_to(n.saturating_sub(1), 0));
            }
            Message::ProcessLine(id, line, is_err) => {
                if self.running.as_ref().is_some_and(|j| j.id == id) {
                    self.log(format!("{}> {}", if is_err { "err" } else { "out" }, line));
                }
            }
            Message::ProcessDone(id) => {
                if self.running.as_ref().is_some_and(|j| j.id == id) {
                    self.running = None;
                    self.log("build> Process finished.".into());
                }
            }
        }
        Task::none()
    }

    /// Dispatch a submenu action string to the appropriate handler.
    /// Returns a Task when the action spawns async work.
    fn dispatch_action(&mut self, act: &str) -> Task<Message> {
        // File operations
        match act {
            "New" => {
                let n = format!("Untitled-{}", self.tabs.len().saturating_add(1));
                self.tabs.push(editor::EditorTab::new(&n, ""));
                self.active_tab = self.tabs.len().saturating_sub(1);
                self.log(format!("sys> New: {}", n));
            }
            "^O WriteOut (Save)" | "^O Save Buffer" => self.nano_writeout(),
            "^X Close Tab" => self.nano_exit(),
            "Open (F3)" => self.open_prompt(PromptKind::Open, ""),
            "Open Selected" => self.open_selected(),
            "Save As..." => self.save_as_prompt(),
            "Reload File" => self.reload_file(),
            "Save Session" => self.save_session(),
            "Load Session" => self.load_session(),
            "Print..." => self.print_buffer(),
            "Exit App" => {
                if self.tabs.iter().any(|t| t.is_dirty) {
                    self.pending_close = Some(PendingClose::ExitApp);
                    self.log("sys> Unsaved buffers. Save All & Exit / Discard & Exit / Cancel.".into());
                } else {
                    std::process::exit(0);
                }
            }
            // Edit operations
            "^K Kill Line (Cut)" => self.nano_kill_line(),
            "^U Unkill (Paste)" => self.nano_unkill(),
            "^C Cur Pos" => self.nano_cur_pos(),
            "^W Where Is (Find)" => self.nano_where_is(),
            "^\\ Replace" => self.nano_replace(),
            "Go To Line (^_)" => self.nano_goto_line(),
            "^G Help" => self.nano_help(),
            "Undo (^Z)" => self.nano_undo(),
            "Redo (^Y)" => self.nano_redo(),
            "^A Select All" => self.nano_select_all(),
            "Delete Line" => { self.with_active_tab(|tab| tab.delete_line()); }
            "Duplicate Line" => { self.with_active_tab(|tab| tab.duplicate_line()); }
            "Transpose Line" => { self.with_active_tab(|tab| tab.transpose_line()); }
            "Match Brace" => self.nano_match_brace(),
            "Comment Line" | "Comment Selection" => {
                self.with_active_tab(|tab| tab.comment_line());
            }
            "Uncomment Line" | "Uncomment Selection" => {
                self.with_active_tab(|tab| tab.uncomment_line());
            }
            "Increase Indent" => { self.with_active_tab(|tab| tab.increase_indent()); }
            "Decrease Indent" => { self.with_active_tab(|tab| tab.decrease_indent()); }
            "Upper Case" => {
                let done = self.with_active_tab(|tab| tab.apply_upper_case()).unwrap_or(false);
                self.log(if done { "sys> Upper-cased selection/line.".into() }
                         else { "sys> Nothing to transform.".into() });
            }
            "Lower Case" => {
                let done = self.with_active_tab(|tab| tab.apply_lower_case()).unwrap_or(false);
                self.log(if done { "sys> Lower-cased selection/line.".into() }
                         else { "sys> Nothing to transform.".into() });
            }
            "Insert Timestamp" => {
                let ts = timestamp_utc();
                self.with_active_tab(|tab| tab.insert_text(&ts));
                self.log(format!("nano> Inserted timestamp: {}", ts));
            }
            // Search operations
            "Find Next (F3)" => self.find_again(true),
            "Find Previous (Shift+F3)" => self.find_again(false),
            "Replace Next" => {
                match self.pending_replace.clone() {
                    Some((query, replacement)) if !query.is_empty() => {
                        let done = self.with_active_tab(|tab| {
                            tab.replace_next(&query, &replacement)
                        }).unwrap_or(false);
                        self.log(if done {
                            format!("nano> Replaced next '{}' with '{}'.", query, replacement)
                        } else {
                            format!("nano> [^\\] '{}' not found.", query)
                        });
                    }
                    _ => self.log("sys> Replace Next: set a search first (^\\ Replace).".into()),
                }
            }
            "Toggle Bookmark (^B)" => self.toggle_bookmark(),
            "Next Bookmark" => self.goto_bookmark(true),
            "Prev Bookmark" => self.goto_bookmark(false),
            "Clear All Bookmarks" => self.clear_bookmarks(),
            // View operations
            "Toggle Full Screen (F11)" => return self.toggle_fullscreen(),
            "Toggle Message Window" => {
                self.show_message_window = !self.show_message_window;
                self.log(format!("view> Message window: {}.", yn(self.show_message_window)));
            }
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
            "Toggle Whitespace" => {
                self.config.show_whitespace = !self.config.show_whitespace;
                self.log(format!("view> Whitespace: {}.", yn(self.config.show_whitespace)));
            }
            "Toggle Line Endings" => {
                self.config.show_line_endings = !self.config.show_line_endings;
                let kind = match self.active_tab() {
                    Some(t) if t.content.uses_crlf() => "CRLF",
                    Some(_) => "LF",
                    None => "-",
                };
                self.log(format!("view> Line endings: {} (this buffer: {kind}).",
                    yn(self.config.show_line_endings)));
            }
            "Convert Line Endings" => {
                let to = self.with_active_tab(|t| {
                    let crlf = !t.content.uses_crlf();
                    t.content.set_crlf(crlf);
                    t.is_dirty = true;
                    if crlf { "CRLF" } else { "LF" }
                });
                match to {
                    Some(kind) => self.log(format!("sys> Line endings set to {kind}; written on the next save.")),
                    None => self.log("sys> No buffer open.".into()),
                }
            }
            "Fold All" => {
                let n = self.with_active_tab(|t| t.content.fold_all()).unwrap_or(0);
                self.log(format!("view> Folded {n} region(s)."));
            }
            "Unfold All" => {
                self.with_active_tab(|t| t.content.unfold_all());
                self.log("view> All folds open.".into());
            }
            "Toggle Current Fold" => {
                match self.with_active_tab(|t| t.content.toggle_fold_at_cursor()).flatten() {
                    Some(h) => self.log(format!("view> Toggled fold at line {}.", h.saturating_add(1))),
                    None => self.log("view> No fold region at the cursor.".into()),
                }
            }
            // Build operations
            "Compile" => return self.compile_only(),
            "Build" | "^B Build & Run" | "^B Build File" => return self.build_and_run(),
            "Run (F5)" => return self.run_only(),
            "^L Lint Syntax" => return self.lint_syntax(),
            "Stop Executing" => self.stop_executing(),
            "Clear Output" => {
                self.chat_log.clear();
                self.log("sys> Output cleared.".into());
            }
            "Next Message" => self.jump_diagnostic(true),
            "Previous Message" => self.jump_diagnostic(false),
            // Tools
            "Run Command..." => self.open_prompt(PromptKind::RunCommand, ""),
            "Run Lua Script (F5)" => {
                let prefill = self.active_tab()
                    .filter(|t| t.get_syntax() == "lua")
                    .and_then(|t| t.file_path.as_ref())
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default();
                self.open_prompt(PromptKind::RunLua, &prefill);
            }
            // Syntax override (data-driven lookup)
            a if SYNTAX_OVERRIDE_ACTIONS.contains(&a) => {
                self.with_active_tab(|tab| tab.override_syntax = Some(act.to_string()));
                self.log(format!("syntax> Override: {}", act));
            }
            "Clear Override" => {
                self.with_active_tab(|tab| tab.override_syntax = None);
                self.log("syntax> Override cleared.".into());
            }
            // Options
            "Global Properties" => self.open_properties("Global"),
            "User Properties" => self.open_properties("User"),
            "Local Properties" => self.open_properties("Local"),
            "Open Abbreviations" => self.open_properties("Abbreviations"),
            // AI operations
            "Sync Aider Models" => {
                self.log("ai> Probing Ollama/Aider...".into());
                self.bottom_tab = BottomTab::AiTerminal;
                return Task::perform(
                    async { Scitano::fetch_aider_models() },
                    Message::ModelsFetched,
                );
            }
            _ if act.starts_with("Aider:") || act.starts_with("Hermes:") || act.starts_with("Odysseus:") => {
                self.log(format!("ai> {}", act));
                self.bottom_tab = BottomTab::AiTerminal;
            }
            // About
            "About" => {
                self.log("sys> Jeremy Anderson info@dcos.net Scitano version 2.3 https://github.com/dcosnet/Scitano".into());
                self.bottom_tab = BottomTab::Messages;
            }
            // A menu label with no handler (a typo in MENUS) is reported
            // instead of doing nothing; the menu sweep test keeps it unused.
            _ => {
                self.log(format!("sys> '{}' is not implemented yet.", act));
            }
        }
        Task::none()
    }

    // -- View (v2.1 visual overhaul — VS Code Dark+ layout) ------

    fn view(&self) -> Element<'_, Message> {

        // ── Title bar ────────────────────────────────────────────
        let title_bar = container(
            row![
                text("Scitano 2.3 \u{2014} https://github.com/dcosnet/Scitano")
                    .size(11).color(theme::TEXT_SECONDARY).font(Font::MONOSPACE),
                Space::with_width(Length::Fill),
                text("Scitano v2.3.0").size(10).color(theme::TEXT_DIM).font(Font::MONOSPACE),
            ].align_y(iced::Alignment::Center),
        ).style(theme::title_bar).width(Length::Fill).padding([4, 10]);

        // ── Menu bar (data-driven from MENUS table) ────────────
        let menu_row = MENUS.iter()
            .fold(row![].spacing(0).align_y(iced::Alignment::Center), |r, m| {
                let color = if m.name == "AI" { theme::ACCENT_BLUE } else { theme::TEXT_PRIMARY };
                r.push(
                    button(text(m.name).size(12).font(Font::MONOSPACE).color(color))
                        .style(theme::menu_button).padding([2, 8])
                        .on_press(Message::MenuToggle(m.name.into()))
                )
            });
        let menu_bar = container(menu_row)
            .style(theme::menu_bar_style).width(Length::Fill).padding([2, 8]);

        let mut layout = column![title_bar, menu_bar];

        // ── Unsaved-changes confirmation strip ──────────────────
        if let Some(pc) = &self.pending_close {
            let (label, save_label, discard_label) = match pc {
                PendingClose::Tab(_) => ("Unsaved changes — close without saving?",
                    "Save & Close", "Discard"),
                PendingClose::ExitApp => ("Unsaved buffers — exit without saving?",
                    "Save All & Exit", "Discard & Exit"),
            };
            let strip = row![
                text(label).size(11).font(Font::MONOSPACE).color(theme::ACCENT_YELLOW),
                Space::with_width(Length::Fill),
                button(text(save_label).size(11).font(Font::MONOSPACE).color(theme::ACCENT_GREEN))
                    .style(theme::menu_button).padding([3, 10])
                    .on_press(Message::ConfirmCloseSave),
                button(text(discard_label).size(11).font(Font::MONOSPACE).color(theme::ACCENT_RED))
                    .style(theme::menu_button).padding([3, 10])
                    .on_press(Message::ConfirmCloseDiscard),
                button(text("Cancel").size(11).font(Font::MONOSPACE).color(theme::TEXT_PRIMARY))
                    .style(theme::menu_button).padding([3, 10])
                    .on_press(Message::ConfirmCloseCancel),
            ].align_y(iced::Alignment::Center).spacing(8);
            layout = layout.push(
                container(strip).width(Length::Fill).style(theme::panel_container).padding([4, 12])
            );
        }

        // ── Submenu dropdown (data-driven from MENUS + CONTEXT_MENU) ──
        if let Some(ref am) = self.active_menu {
            let items: &[&str] = if am.as_str() == "EditorContext" {
                CONTEXT_MENU.items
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
                let ed = code_editor::code_editor(&tab.content)
                    .wrap(self.config.word_wrap)
                    .line_numbers(self.config.show_line_numbers)
                    .whitespace(self.config.show_whitespace)
                    .line_endings(self.config.show_line_endings)
                    .highlight(syn, self.highlight_tone.to_iced_theme())
                    .on_action(Message::EditorAction);
                // While the bottom prompt is open it owns the keyboard: the
                // buffer editor must not capture keys, or typed characters
                // would land in the buffer (and the captured events would
                // never reach the on_key_press subscription).
                let ed = if self.prompt.is_some() {
                    ed.key_binding(|_| None)
                } else {
                    // Strict nano: Ctrl+X is Close Tab, never the editor's Cut.
                    // Ctrl+C (copy) / Ctrl+V (clipboard paste) / Ctrl+A (select
                    // all) intentionally keep their native editor bindings.
                    // Alt+<char> must not type into the buffer.
                    ed.key_binding(|kp| {
                        if kp.modifiers.control() {
                            if let Key::Character(c) = &kp.key {
                                if c.eq_ignore_ascii_case("x") {
                                    return None;
                                }
                            }
                        }
                        if kp.modifiers.alt() && kp.text.is_some() {
                            return None;
                        }
                        Binding::from_key_press(kp)
                    })
                };
                let ed = ed.font(Font::MONOSPACE);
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

        // ── Bottom panel (toggleable) ──────────────────────────
        let bottom = self.build_bottom_panel();

        // ── Footer ─────────────────────────────────────────────
        let ft = self.build_footer_text();
        let footer = container(text(ft).size(10).font(Font::MONOSPACE).color(theme::TEXT_MUTED))
            .width(Length::Fill).padding([2, 10]).style(theme::footer_bar);

        layout = layout.push(tab_container).push(core_row).push(status_bar);
        if self.show_message_window {
            layout = layout.push(bottom);
        }

        // ── Nano-style prompt bar (sits just above the footer) ──
        if let Some(p) = &self.prompt {
            let (before, at, after) = p.split_at_caret();
            let strip = row![
                text(p.kind.label()).size(11).font(Font::MONOSPACE).color(theme::ACCENT_YELLOW),
                text(before).size(11).font(Font::MONOSPACE).color(theme::TEXT_PRIMARY),
                container(text(at).size(11).font(Font::MONOSPACE).color(theme::BG_EDITOR))
                    .style(theme::prompt_cursor),
                text(after).size(11).font(Font::MONOSPACE).color(theme::TEXT_PRIMARY),
                Space::with_width(Length::Fill),
                button(text("Enter=OK").size(10).font(Font::MONOSPACE).color(theme::ACCENT_GREEN))
                    .style(theme::menu_button).padding([2, 8])
                    .on_press(Message::PromptConfirm),
                button(text("Esc=Cancel").size(10).font(Font::MONOSPACE).color(theme::ACCENT_RED))
                    .style(theme::menu_button).padding([2, 8])
                    .on_press(Message::PromptCancel),
            ].align_y(iced::Alignment::Center).spacing(4);
            layout = layout.push(
                container(strip).width(Length::Fill).style(theme::panel_container).padding([4, 12])
            );
        }

        layout.push(footer).width(Length::Fill).height(Length::Fill).into()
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
                    // Char-safe truncation (byte slicing can panic mid-UTF-8).
                    let label = if sym.chars().count() > 20 {
                        let head: String = sym.chars().take(18).collect();
                        format!("{}: {}..", ln, head)
                    } else {
                        format!("{}: {}", ln, sym)
                    };
                    tc = tc.push(
                        button(text(label).size(10).font(Font::MONOSPACE).color(theme::ACCENT_BLUE))
                            .style(theme::menu_button)
                            .padding([2, 8])
                            .on_press(Message::GotoLine(*ln))
                    );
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
                text(if t.content.uses_crlf() { "  |  UTF-8  |  CRLF" } else { "  |  UTF-8  |  LF" })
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

/// Pipe `text` through `aspell list` and collect misspelled words.
fn spell_check(text: &str) -> std::io::Result<ProcOutput> {
    let mut child = Command::new("aspell")
        .args(["list", "--encoding=utf-8"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    {
        let mut stdin = child.stdin.take()
            .ok_or_else(|| std::io::Error::other("aspell stdin unavailable"))?;
        stdin.write_all(text.as_bytes())?;
    }
    let out = child.wait_with_output()?;
    Ok(ProcOutput {
        success: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).to_string(),
    })
}

/// Per-user config directory (`$XDG_CONFIG_HOME/scitano`, else
/// `~/.config/scitano`).
fn scitano_config_dir() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".config")
        });
    base.join("scitano")
}

/// Extract (path, line, col) from a compiler/linter log line. Handles
/// `path:line:col:` (gcc/rustc-short) and `--> path:line:col` (rustc
/// full) forms, after the pane's `xxx> ` prefix.
fn parse_diagnostic(line: &str) -> Option<(String, usize, usize)> {
    let body = line.split_once("> ").map(|(_, b)| b).unwrap_or(line);
    let body = body.trim_start().trim_start_matches("-->").trim();
    let (path, rest) = body.split_once(':')?;
    let path = path.trim();
    if path.is_empty() || path.contains(' ') {
        return None;
    }
    let mut fields = rest.split(':');
    let line_no = fields.next()?.trim().parse::<usize>().ok()?;
    if line_no == 0 {
        return None;
    }
    let col = fields.next()
        .and_then(|c| c.trim().parse::<usize>().ok())
        .unwrap_or(1);
    Some((path.to_string(), line_no, col.max(1)))
}

/// Blocking process worker executed on a dedicated OS thread. Streams
/// stdout/stderr lines into the UI channel; `stop` kills the child.
/// SEI CERT: argv-vector execution, no shell (Run Command passes its own
/// `sh -c`).
fn run_process_blocking(
    run_id: u64,
    spec: ProcessSpec,
    stop: Arc<AtomicBool>,
    mut out: iced::futures::channel::mpsc::Sender<Message>,
) {
    use std::io::{BufRead, BufReader};
    use std::time::Duration;

    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = &spec.cwd {
        cmd.current_dir(dir);
    }

    match cmd.spawn() {
        Ok(mut child) => {
            let (tx, rx) = std::sync::mpsc::channel::<(String, bool)>();
            if let Some(so) = child.stdout.take() {
                let tx_out = tx.clone();
                std::thread::spawn(move || {
                    for line in BufReader::new(so).lines().map_while(Result::ok) {
                        let _ = tx_out.send((line, false));
                    }
                });
            }
            if let Some(se) = child.stderr.take() {
                let tx_err = tx.clone();
                std::thread::spawn(move || {
                    for line in BufReader::new(se).lines().map_while(Result::ok) {
                        let _ = tx_err.send((line, true));
                    }
                });
            }
            drop(tx);

            let mut killed = false;
            loop {
                match rx.recv_timeout(Duration::from_millis(100)) {
                    Ok((line, is_err)) => {
                        let _ = out.try_send(Message::ProcessLine(run_id, line, is_err));
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                }
                if !killed && stop.load(Ordering::Relaxed) {
                    let _ = child.kill();
                    killed = true;
                }
            }
            // Reap the child so it never lingers as a zombie.
            let status = child.wait();
            let msg = match status {
                Ok(st) if killed => format!("build> Process killed ({}).", st),
                Ok(st) => format!("build> Process exited: {}", st),
                Err(e) => format!("build> wait: {}", e),
            };
            let _ = out.try_send(Message::ProcessLine(run_id, msg, false));
        }
        Err(e) => {
            let _ = out.try_send(Message::ProcessLine(
                run_id,
                format!("sys> [ERROR] {}: {}", spec.program, e),
                true,
            ));
        }
    }
    let _ = out.try_send(Message::ProcessDone(run_id));
}

const CLI_USAGE: &str = "\
USAGE:
    scitano [OPTIONS] [FILE]...

ARGS:
    <FILE>...    File(s) to open, one per tab. A missing file opens as an
                 empty buffer written on ^O save (nano behavior).

OPTIONS:
    -h, --help       Print this help and exit
    -V, --version    Print version and exit
";

/// Split command-line arguments into files to open. `--help`/`--version`
/// print and exit before the GUI starts; unknown `-` options are warned
/// about and skipped so a misconfigured launcher still opens the editor.
/// A lone `--` ends option parsing.
fn files_from_args(args: impl IntoIterator<Item = String>) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut options_done = false;
    for arg in args {
        if !options_done {
            match arg.as_str() {
                "-h" | "--help" => {
                    println!("scitano {}\n\n{}", env!("CARGO_PKG_VERSION"), CLI_USAGE);
                    std::process::exit(0);
                }
                "-V" | "--version" => {
                    println!("scitano {}", env!("CARGO_PKG_VERSION"));
                    std::process::exit(0);
                }
                "--" => { options_done = true; continue; }
                a if a.starts_with('-') && a.len() > 1 => {
                    eprintln!("scitano: ignoring unknown option '{}'", a);
                    continue;
                }
                _ => {}
            }
        }
        files.push(PathBuf::from(expand_tilde(&arg)));
    }
    files
}

pub fn main() -> iced::Result {
    // Command-line files: `scitano [options] file...` (also used when a file
    // browser launches scitano as a MIME handler with %f).
    let cli_paths: Vec<PathBuf> = files_from_args(std::env::args().skip(1));
    iced::application("Scitano 2.3 - https://github.com/dcosnet/Scitano", Scitano::update, Scitano::view)
        .theme(|_| Theme::Dark)
        .subscription(Scitano::subscription)
        .run_with(move || (Scitano::with_cli_files(&cli_paths), Task::none()))
}

// ── Tests (pure logic; GUI code paths need a display server) ────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_byte_limit_trims_to_limit_not_one_entry() {
        let mut app = Scitano::default();
        app.chat_log.clear();
        // 600 lines x 1KB = ~600KB, over the 512KB limit
        for _ in 0..600 {
            app.log("x".repeat(1024));
        }
        let total: usize = app.chat_log.iter().map(|s| s.len()).sum();
        assert!(total <= MAX_CHAT_LOG_BYTES, "log exceeds byte limit: {}", total);
        // The old bug wiped the log down to 1 entry; we must retain history.
        assert!(app.chat_log.len() > 100, "log trimmed too aggressively: {}", app.chat_log.len());
    }

    #[test]
    fn log_entry_limit_trims_to_limit() {
        let mut app = Scitano::default();
        app.chat_log.clear();
        for i in 0..(MAX_CHAT_LOG_ENTRIES + 500) {
            app.log(format!("line {}", i));
        }
        assert!(app.chat_log.len() <= MAX_CHAT_LOG_ENTRIES);
    }

    #[test]
    fn timestamp_is_well_formed() {
        let ts = timestamp_utc();
        // "YYYY-MM-DD HH:MM:SS UTC"
        assert_eq!(ts.len(), 23, "{}", ts);
        let parts: Vec<&str> = ts.split(' ').collect();
        assert_eq!(parts[2], "UTC");
        let date: Vec<&str> = parts[0].split('-').collect();
        let month: u32 = date[1].parse().unwrap();
        let day: u32 = date[2].parse().unwrap();
        assert!((1..=12).contains(&month), "month {} in {}", month, ts);
        assert!((1..=31).contains(&day), "day {} in {}", day, ts);
    }

    #[test]
    fn civil_from_days_known_dates() {
        // 1970-01-01 = day 0
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        // 2000-03-01 = day 11017 (leap-year edge: Feb 29 2000 exists)
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(11_017), (2000, 3, 1));
        // 2024-02-29 = day 19782
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        // 2026-10-28 = day 20754 (56y*365 + 14 leaps + 300 into 2026)
        assert_eq!(civil_from_days(20_754), (2026, 10, 28));
    }

    #[test]
    fn find_all_matches_positions() {
        let lines: Vec<Vec<char>> = vec![
            "hello world".chars().collect(),
            "hello again".chars().collect(),
            "bye".chars().collect(),
        ];
        let q: Vec<char> = "hello".chars().collect();
        assert_eq!(find_all_matches(&lines, &q), vec![(0, 0), (1, 0)]);
        let q2: Vec<char> = "bye".chars().collect();
        assert_eq!(find_all_matches(&lines, &q2), vec![(2, 0)]);
        let q3: Vec<char> = "nope".chars().collect();
        assert!(find_all_matches(&lines, &q3).is_empty());
    }

    #[test]
    fn run_cmd_resolution_keeps_paths_whole() {
        // Paths with spaces must survive as single argv entries.
        let path = std::path::Path::new("/home/my docs/demo.py");
        let (bin, args) = Scitano::resolve_run_cmd("py", path).expect("python runner");
        assert_eq!(bin, "python3");
        assert_eq!(args, vec!["/home/my docs/demo.py".to_string()]);
        // Compiled Rust runs the artifact next to the source.
        let rs = std::path::Path::new("some dir/hello.rs");
        let (bin2, args2) = Scitano::resolve_run_cmd("rs", rs).expect("rust runner");
        assert_eq!(bin2, "some dir/hello");
        assert!(args2.is_empty());
    }

    fn all_menu_items() -> Vec<&'static str> {
        MENUS.iter()
            .chain(std::iter::once(&CONTEXT_MENU))
            .flat_map(|m| m.items.iter())
            .filter(|i| **i != "-")
            .copied()
            .collect()
    }

    /// A default app whose sample tabs save into the temp directory, so
    /// dispatch sweeps that trigger ^O/Compile never litter the CWD.
    fn sweep_app() -> Scitano {
        let mut app = Scitano::default();
        app.config.auto_save_before_build = false;
        for tab in app.tabs.iter_mut() {
            tab.file_path = Some(std::env::temp_dir()
                .join(format!("scitano_sweep_{}", tab.title)));
        }
        app
    }

    fn cleanup_sweep_files() {
        for name in ["hello.rs", "script.py"] {
            let _ = std::fs::remove_file(std::env::temp_dir().join(format!("scitano_sweep_{name}")));
        }
    }

    #[test]
    fn every_menu_item_dispatches_without_panic() {
        // With tabs open.
        for item in all_menu_items() {
            if item == "Exit App" { continue; } // would exit the test process
            let mut app = sweep_app();
            let _ = app.dispatch_action(item);
        }
        // With no tabs at all (no active buffer).
        for item in all_menu_items() {
            if item == "Exit App" { continue; }
            let mut app = sweep_app();
            app.tabs.clear();
            app.active_tab = 0;
            let _ = app.dispatch_action(item);
        }
        cleanup_sweep_files();
    }

    #[test]
    fn every_menu_item_has_a_handler() {
        for item in all_menu_items() {
            if item == "Exit App" { continue; }
            let mut app = sweep_app();
            let _ = app.dispatch_action(item);
            let unhandled = format!("'{}' is not implemented yet", item);
            assert!(!app.chat_log.iter().any(|l| l.contains(&unhandled)),
                "'{}' has no handler: {:?}", item, app.chat_log);
        }
        cleanup_sweep_files();
    }

    #[test]
    fn replace_all_counts_and_rewrites() {
        let mut tab = editor::EditorTab::new("t.txt", "hello world hello\n");
        let n = tab.replace_all("hello", "bye");
        assert_eq!(n, 2);
        assert_eq!(tab.content.text(), "bye world bye\n");
        let n = tab.replace_all("missing", "x");
        assert_eq!(n, 0);
    }

    #[test]
    fn replace_next_moves_through_then_wraps() {
        let mut tab = editor::EditorTab::new("t.txt", "aXbXc");
        assert!(tab.replace_next("X", "Y"));
        assert_eq!(tab.content.text().trim_end_matches('\n'), "aYbXc");
        assert!(tab.replace_next("X", "Y"));
        assert_eq!(tab.content.text().trim_end_matches('\n'), "aYbYc");
        // All replaced; wraps around and finds nothing new.
        assert!(!tab.replace_next("X", "Y"));
        assert_eq!(tab.content.text().trim_end_matches('\n'), "aYbYc");
        // Multi-byte safety.
        let mut tab2 = editor::EditorTab::new("t.txt", "ééxéé");
        assert!(tab2.replace_next("x", "Ω"));
        assert_eq!(tab2.content.text().trim_end_matches('\n'), "ééΩéé");
    }

    #[test]
    fn tilde_expansion_and_prefix() {
        assert_eq!(expand_tilde("/abs/path"), "/abs/path");
        assert_eq!(expand_tilde("rel/path"), "rel/path");
        let old_home = std::env::var("HOME").ok();
        std::env::set_var("HOME", "/home/tester");
        assert_eq!(expand_tilde("~"), "/home/tester");
        assert_eq!(expand_tilde("~/docs/f.txt"), "/home/tester/docs/f.txt");
        if let Some(h) = old_home { std::env::set_var("HOME", h); }

        assert_eq!(longest_common_prefix(&["foo1".into(), "foo2".into()]), "foo");
        assert_eq!(longest_common_prefix(&["abc".into(), "xyz".into()]), "");
        assert_eq!(longest_common_prefix(&["solo".into()]), "solo");
        assert_eq!(longest_common_prefix(&[]), "");
    }

    #[test]
    fn prompt_caret_editing() {
        let mut p = FilePrompt::new(PromptKind::Open, "");
        p.insert_str("/tm");
        p.insert_str("p/f.txt");
        assert_eq!(p.input, "/tmp/f.txt");
        assert_eq!(p.caret, 10);
        p.home();
        p.right();
        p.right();
        p.insert_str("X"); // caret was at index 2: "/t|mp/f.txt" -> "/tXmp/f.txt"
        assert_eq!(p.input, "/tXmp/f.txt");
        p.backspace();
        assert_eq!(p.input, "/tmp/f.txt");
        p.end();
        p.delete(); // no-op at end
        assert_eq!(p.input, "/tmp/f.txt");
        let (before, at, after) = p.split_at_caret();
        assert_eq!(before, "/tmp/f.txt");
        assert_eq!(at, " "); // caret at end renders a block over a space
        assert_eq!(after, "");
    }

    #[test]
    fn cli_files_open_on_startup() {
        let dir = std::env::temp_dir().join("scitano_cli_test");
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("one.py");
        let b = dir.join("two.sh");
        std::fs::write(&a, "print('one')\n").unwrap();
        std::fs::write(&b, "echo two\n").unwrap();

        // No args: sample buffers.
        let app = Scitano::with_cli_files(&[]);
        assert_eq!(app.tabs.len(), 2);

        // Valid args replace samples; first file is active; paths are set.
        let app = Scitano::with_cli_files(&[a.clone(), b.clone()]);
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.active_tab, 0);
        assert_eq!(app.tabs[0].title, "one.py");
        assert_eq!(app.tabs[0].content.text(), "print('one')\n");
        assert_eq!(app.tabs[0].file_path, Some(a));
        assert!(!app.tabs[0].is_dirty);

        // A missing file opens as an empty buffer bound to that path
        // (nano behavior: ^O creates it).
        let missing = dir.join("missing.rs");
        let app = Scitano::with_cli_files(&[missing.clone()]);
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs[0].title, "missing.rs");
        assert_eq!(app.tabs[0].file_path, Some(missing.clone()));
        assert!(app.tabs[0].content.text().trim().is_empty());
        assert!(!missing.exists(), "opening must not create the file");

        // A directory argument degrades to a single empty buffer.
        let app = Scitano::with_cli_files(&[dir.clone()]);
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs[0].title, "Untitled-1");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn cli_args_split_options_from_files() {
        let files = files_from_args(["a.rs", "--bogus", "--", "-weird-name", "b.py"].map(String::from));
        assert_eq!(files, vec![PathBuf::from("a.rs"), PathBuf::from("-weird-name"), PathBuf::from("b.py")]);
    }

    #[test]
    fn parse_diagnostic_handles_gcc_and_rustc_forms() {
        assert_eq!(parse_diagnostic("err> src/main.rs:12:5: error: x"),
                   Some(("src/main.rs".into(), 12, 5)));
        assert_eq!(parse_diagnostic("err>   --> src/lib.rs:3:9"),
                   Some(("src/lib.rs".into(), 3, 9)));
        assert_eq!(parse_diagnostic("out> hello.c:7: warning"),
                   Some(("hello.c".into(), 7, 1)));
        assert_eq!(parse_diagnostic("sys> Opened 'x'."), None);
        assert_eq!(parse_diagnostic("err> a b:1:1"), None);
        assert_eq!(parse_diagnostic("err> f.rs:0:1"), None);
    }

    #[test]
    fn next_message_jumps_to_logged_diagnostic() {
        let dir = std::env::temp_dir().join(format!("scitano_diag_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("prog.c");
        std::fs::write(&f, "int main(void) {\n  return x;\n}\n").unwrap();
        let mut app = Scitano::with_cli_files(&[f.clone()]);
        app.log(format!("err> {}:2:10: error: 'x' undeclared", f.display()));
        app.jump_diagnostic(true);
        assert_eq!(app.tabs[app.active_tab].file_path, Some(f.clone()));
        assert_eq!(app.tabs[app.active_tab].content.cursor_position(), (1, 9));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn process_worker_streams_lines_and_honors_stop() {
        use iced::futures::channel::mpsc;
        // Streams both pipes, then reports completion.
        let (tx, mut rx) = mpsc::channel::<Message>(64);
        let spec = ProcessSpec {
            program: "sh".into(),
            args: vec!["-c".into(), "echo one; echo two >&2".into()],
            cwd: None,
        };
        run_process_blocking(1, spec, Arc::new(AtomicBool::new(false)), tx);
        let mut lines = Vec::new();
        let mut done = false;
        while let Ok(m) = rx.try_recv() {
            match m {
                Message::ProcessLine(1, l, err) => lines.push((l, err)),
                Message::ProcessDone(1) => done = true,
                _ => {}
            }
        }
        assert!(done);
        assert!(lines.contains(&("one".to_string(), false)));
        assert!(lines.contains(&("two".to_string(), true)));

        // A pre-set stop flag kills a long-running child promptly.
        let (tx, mut rx) = mpsc::channel::<Message>(64);
        let spec = ProcessSpec { program: "sleep".into(), args: vec!["30".into()], cwd: None };
        let started = std::time::Instant::now();
        run_process_blocking(2, spec, Arc::new(AtomicBool::new(true)), tx);
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        let mut killed = false;
        while let Ok(m) = rx.try_recv() {
            if let Message::ProcessLine(2, l, _) = m { killed |= l.contains("killed"); }
        }
        assert!(killed);
    }

    #[test]
    fn run_command_prompt_registers_a_stoppable_process() {
        let mut app = Scitano::default();
        app.open_prompt(PromptKind::RunCommand, "");
        if let Some(p) = app.prompt.as_mut() { p.insert_str("echo hi"); }
        app.prompt_confirm();
        assert!(app.prompt.is_none());
        let job = app.running.as_ref().expect("process registered");
        assert_eq!(job.spec.program, "sh");
        assert_eq!(job.spec.args, vec!["-c".to_string(), "echo hi".to_string()]);
        let id = job.id;
        let stop = job.stop.clone();
        app.stop_executing();
        assert!(stop.load(Ordering::Relaxed));
        // Output from a superseded run id is ignored; completion clears it.
        let _ = app.update(Message::ProcessDone(id.wrapping_add(7)));
        assert!(app.running.is_some());
        let _ = app.update(Message::ProcessDone(id));
        assert!(app.running.is_none());
    }

    #[test]
    fn prompt_confirm_opens_existing_file() {
        // Prepare a temp file to open.
        let dir = std::env::temp_dir().join("scitano_prompt_test");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("demo.txt");
        std::fs::write(&file, "prompt demo\n").unwrap();

        let mut app = Scitano::default();
        app.open_prompt(PromptKind::Open, "");
        if let Some(p) = app.prompt.as_mut() {
            p.input = file.to_string_lossy().to_string();
            p.caret = p.input.chars().count();
        }
        app.prompt_confirm();
        assert!(app.prompt.is_none(), "prompt should close after open");
        assert_eq!(app.tabs.len(), 3); // two samples + demo.txt
        let last = app.tabs.last().unwrap();
        assert_eq!(last.title, "demo.txt");
        assert_eq!(last.content.text(), "prompt demo\n");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn prompt_confirm_directory_enters_listing() {
        let dir = std::env::temp_dir().join("scitano_prompt_dir");
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = Scitano::default();
        app.open_prompt(PromptKind::Open, "");
        if let Some(p) = app.prompt.as_mut() {
            p.input = dir.to_string_lossy().to_string();
            p.caret = p.input.chars().count();
        }
        app.prompt_confirm();
        // Prompt stays open, prefilled with the directory path + '/'.
        let prompt = app.prompt.as_ref().expect("prompt stays open for dirs");
        assert!(prompt.input.ends_with('/'));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn replace_prompt_two_step_flow() {
        let mut app = Scitano::default();
        // Buffer: the hello.rs sample; replace "fn" with "FN".
        app.open_prompt(PromptKind::ReplaceQuery, "");
        if let Some(p) = app.prompt.as_mut() {
            p.input = "fn".into();
            p.caret = 2;
        }
        app.prompt_confirm();
        // Second step now active.
        let prompt = app.prompt.as_ref().expect("second prompt step");
        assert_eq!(prompt.kind, PromptKind::ReplaceWith);
        if let Some(p) = app.prompt.as_mut() {
            p.input = "FN".into();
            p.caret = 2;
        }
        app.prompt_confirm();
        assert!(app.prompt.is_none());
        let text = app.tabs[0].content.text();
        assert!(text.contains("FN main()"), "replaced: {}", &text[..40]);
        assert!(!text.contains("\nfn "));
    }

    #[test]
    fn justify_reflows_the_paragraph_under_the_cursor() {
        let words = "one two three four five six seven eight nine ten";
        let text = format!("head\n\n{words}\n{words}\n\ntail\n");
        let mut tab = editor::EditorTab::new("t.txt", &text);
        tab.move_cursor_to(2, 0);
        assert!(tab.justify(30));
        let out = tab.content.text();
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.first().copied(), Some("head"));
        assert_eq!(lines.last().copied(), Some("tail"));
        assert!(lines.iter().all(|l| l.chars().count() <= 30), "{lines:?}");
        let joined: Vec<&str> = lines.iter().skip(2).take_while(|l| !l.is_empty())
            .flat_map(|l| l.split_whitespace()).collect();
        assert_eq!(joined.len(), 20, "no words lost: {lines:?}");
        assert!(out.ends_with("\n\ntail\n"));
        // One undo step brings the original back.
        assert!(tab.undo());
        assert_eq!(tab.content.text(), text);
        // A blank line is not a paragraph.
        tab.move_cursor_to(1, 0);
        assert!(!tab.justify(30));
    }

    #[test]
    fn justify_keeps_indentation() {
        let mut tab = editor::EditorTab::new("t.txt", "  - alpha beta gamma\n    delta epsilon zeta\n");
        tab.move_cursor_to(0, 0);
        assert!(tab.justify(16));
        assert_eq!(tab.content.text(), "  - alpha beta\n    gamma delta\n    epsilon zeta\n");
    }

    #[test]
    fn line_operations_are_undoable() {
        let mut tab = editor::EditorTab::new("t.txt", "a\nb\nc\n");
        tab.move_cursor_to(1, 0);
        tab.delete_line();
        assert_eq!(tab.content.text(), "a\nc\n");
        assert!(tab.undo());
        assert_eq!(tab.content.text(), "a\nb\nc\n");
        tab.duplicate_line();
        assert!(tab.undo());
        assert_eq!(tab.content.text(), "a\nb\nc\n");
    }

    #[test]
    fn crlf_file_saves_as_crlf() {
        let dir = std::env::temp_dir().join(format!("scitano-crlf-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("dos.txt");
        let _ = std::fs::write(&path, "one\r\ntwo\r\n");
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let mut tab = editor::EditorTab::new("dos.txt", &text);
        tab.file_path = Some(path.clone());
        tab.move_cursor_to(1, 3);
        tab.edit(Action::Edit(Edit::Insert('!')));
        assert!(tab.save().is_ok());
        assert_eq!(std::fs::read_to_string(&path).unwrap_or_default(), "one\r\ntwo!\r\n");
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn move_cursor_to_ignores_folds_and_wrap() {
        let mut tab = editor::EditorTab::new("t.rs", "fn a() {\n    x\n    y\n}\nz\n");
        let _ = tab.content.fold_all();
        tab.move_cursor_to(2, 2);
        assert_eq!(tab.content.cursor_position(), (2, 2), "cursor lands inside the fold");
        assert!(!tab.content.is_folded(0), "and the fold opens");
    }

    #[test]
    fn fold_and_view_menu_items_change_state() {
        let mut app = Scitano::default();
        app.tabs.clear();
        app.tabs.push(editor::EditorTab::new("t.rs", "fn a() {\n    x\n}\n"));
        app.active_tab = 0;
        let _ = app.dispatch_action("Fold All");
        assert!(app.active_tab().is_some_and(|t| t.content.is_folded(0)));
        let _ = app.dispatch_action("Unfold All");
        assert!(app.active_tab().is_some_and(|t| !t.content.is_folded(0)));
        let ws = app.config.show_whitespace;
        let _ = app.dispatch_action("Toggle Whitespace");
        assert_ne!(ws, app.config.show_whitespace);
        let _ = app.dispatch_action("Convert Line Endings");
        assert!(app.active_tab().is_some_and(|t| t.content.uses_crlf() && t.is_dirty));
    }

    #[test]
    fn kill_line_stops_at_the_line_end_with_combining_marks() {
        let mut app = Scitano::default();
        app.tabs.clear();
        app.tabs.push(editor::EditorTab::new("t.txt", "cafe\u{301} ok\nnext\n"));
        app.active_tab = 0;
        app.nano_kill_line();
        assert_eq!(app.active_tab().map(|t| t.content.text()).unwrap_or_default(), "\nnext\n");
        assert_eq!(app.kill_ring, "cafe\u{301} ok");
        assert!(app.with_active_tab(|t| t.undo()).unwrap_or(false));
        assert_eq!(app.active_tab().map(|t| t.content.text()).unwrap_or_default(), "cafe\u{301} ok\nnext\n");
    }
}
