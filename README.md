# Scitano 2.3

**Jeremy Anderson** — info@dcos.net
https://github.com/dcosnet/Scitano

A hotkey-first programmer's editor built in Rust on the iced GUI framework. Scitano combines the menu structure of SciTE, strict GNU nano hotkeys, and Geany-inspired sidebar and context features into a single unified editing environment with a VS Code Dark+ visual overhaul.

![Scitano 2.3 screenshot](screenshot.png)

---

## What's New in 2.3

- **Own editor widget** — the buffer is drawn by Scitano's `code_editor` widget instead of iced's `text_editor`, which could not show line numbers, fold or mark whitespace
- **Line numbers** — View > Toggle Line Numbers shows them in the gutter
- **Code folding** — indentation-based, for every language: click the ▾/▸ marker in the gutter, or use View > Fold All / Unfold All / Toggle Current Fold. Moving the cursor into a folded region opens it
- **Whitespace and line endings** — View > Toggle Whitespace marks spaces (·) and tabs (→); View > Toggle Line Endings marks each line's LF or CRLF
- **CRLF files stay CRLF** — line endings are detected on open and written back on save (2.2 silently saved CRLF files as LF); Options > Convert Line Endings switches a buffer between LF and CRLF
- **^J Justify** — reflows the paragraph around the cursor to 72 columns, keeping its indentation, as nano does
- **Undoable line operations** — Delete/Duplicate/Transpose Line, Comment, Indent, Case and Justify are each one undo step (2.2 did not record them)
- Every menu item is now wired; there are no "not implemented yet" entries left

## What's New in 2.2

2.2 merges the 2.0 working line that was developed alongside 2.1, keeping 2.1's dependency policy (no DBus, portals or GTK).

- **Streaming runs with Stop** — Run (F5), the run step of Build & Run, Run Command, Lua scripts and Print stream their output line by line into Build Logs on a worker thread; Build > Stop Executing kills the process
- **Error navigation** — Build > Next/Previous Message walks the `path:line:col` diagnostics in the log (gcc and rustc forms) and jumps there, opening the file if needed
- **Tools** — Run Command... (a shell line run in the file's directory) and Run Lua Script (`lua`, prefilled with the current `.lua` file) use the bottom prompt
- **Options** — Global / User / Local Properties and Abbreviations open SciTE-style properties files in a tab (`~/.config/scitano/`, `/etc/scitano/SciTEGlobal.properties` if present, `.SciTElocal.properties` beside the file); missing files open as new buffers
- **Print...** — prints the buffer through `lp`
- **Full screen** — View > Toggle Full Screen and `F11` now work
- **F3** — repeats the last search once there is one (Shift+F3 backwards), otherwise Open Selected
- **nano-style missing files** — `scitano newfile.txt` opens an empty buffer that `^O` creates; `-h/--help` and `-V/--version`
- **Desktop entry** — `scitano.desktop` ships with the source (`Exec=scitano %F`)

## What's New in 2.1

- **Nano-style file prompts, zero dialog dependencies** — Open, Save As, and ^R Insert use an in-app bottom prompt with Tab completion, `~` expansion, and directory browsing, exactly like GNU nano. No DBus, no portals, no GTK — Scitano's dependency tree contains none of them (iced's `auto-detect-theme` is disabled because it would pull dark-light/zbus)
- **Command-line file opening** — `scitano file.rs [more files...]` opens files at startup, so Scitano can be set as a MIME handler in a file browser (double-click a file to edit it). Invalid arguments are reported on stderr; with files supplied the sample buffers are skipped
- **Undo/Redo** — full-buffer history per tab (`^Z` / `^Y`), bounded to 200 snapshots / 10 MB, shared by every editing path including the kill-ring
- **Unsaved-changes protection** — closing a modified tab or exiting with modified buffers shows a Save & Close / Discard / Cancel strip instead of silently destroying work
- **Async build system** — Compile, Build & Run, Run, Lint, Aider model sync and spell check run on the task pool; the UI never freezes
- **Working Word Wrap toggle** — the editor now actually switches between `Wrapping::Word` and `Wrapping::None`
- **Strict-nano hotkey fix** — `^X` closes the tab; the text editor's native Cut binding on `Ctrl+X` is suppressed, so closing a buffer can no longer cut your selection
- **Working Edit menu** — Delete/Duplicate/Transpose Line, Comment/Uncomment Line (per-language tokens), Increase/Decrease Indent, Upper/Lower Case, Insert Timestamp, Select All, Match Brace
- **Find & Replace** — select text + `^W` finds the next occurrence (wraps); `F3` repeats; `^\` replaces all occurrences via a two-step prompt; `Replace Next` handles one at a time; `^_` jumps to a selected line number
- **Real sessions** — File > Save Session writes open file paths to `~/.config/scitano/session.txt`; Load Session restores them
- **Working bookmark navigation** — bookmarks toggle at the cursor line; Next/Prev Bookmark jump between them
- **Clickable symbol tree** — clicking a symbol moves the cursor to its definition line
- **Escape closes menus**; Alt+char no longer types into the buffer
- **No silent menu items** — items that were not implemented yet logged `sys> '...' is not implemented yet.` (all are implemented as of 2.3)
- **Clippy-clean** — zero warnings under the project's own SEI CERT/MISRA-aligned `[lints.clippy]` configuration, plus 16 unit tests covering the pure logic (log bounding, date math, find/replace, prompt editing, menu dispatch, CLI file opening)

### Carried over from 2.0

- VS Code Dark+ visual overhaul, data-driven menu/build tables, bounded chat log, argument-vector-only build commands.

---

## Features

- **Strict Nano Hotkeys** — `^K`/`^U` kill-ring, `^O` writeout, `^X` exit, `^W` search, and more — faithful to GNU nano behavior
- **SciTE-Style Menus** — File, Edit, Search, View, Build, Tools, Syntax, Options, Help, and AI menus across the top
- **Geany-Inspired Sidebar** — Symbol tree auto-parses `fn`, `struct`, `impl`, `enum`, `trait`, `class`, `def`, `mod`, and `macro_rules!` definitions; click to jump
- **Multi-Tab Editing** — Multiple buffers with dirty indicators (`●`), right-click close (with dirty check), and `+` to create new tabs
- **Syntax Highlighting** — 50+ file extensions across 20+ languages with manual override via the Syntax menu
- **Dual Highlight Tones** — CandyPop (Base16 Ocean) and Matte (Base16 Mocha) switchable from the View menu
- **Bottom Panel** — Messages, Diagnostics, Build Logs, and AI Terminal panes with color-coded prefix output; toggleable via View
- **Right-Click Context Menu** — Quick access to Save, Close, Build, Lint, Comment/Uncomment, and case transforms
- **Build Integration** — Compile-only, build-and-run, run-only, and lint with output routed to the Build Logs / Diagnostics panes
- **AI Bridge** — Aider model discovery integration point for AI-assisted editing
- **Structured Status Bar** — File name, dirty state, syntax, bookmark count, wrap mode, encoding, line endings
- **Footer Hotkey Bar** — Persistent nano hotkey reference always visible at the bottom

---

## Quickstart

### Prerequisites

- Rust 1.75+ (edition 2021)
- A system display server (X11 or Wayland with XWayland)
- For linting: `shellcheck`, `python3`, `gcc`/`g++`, `rustc`, `node` (as needed per language)

There are **no DBus, portal, or GTK dependencies** — file dialogs are an in-app prompt.

### Build

```bash
git clone https://github.com/dcosnet/Scitano.git
cd Scitano
cargo build --release
```

Or use the included build script (disables incremental compilation):

```bash
./build.sh
```

The release binary will be at `target/release/scitano`.

### Run

```bash
./target/release/scitano                 # sample buffers
./target/release/scitano src/main.rs     # open specific files
```

Command-line files are how file browsers launch Scitano when it is set as a MIME handler (double-click → edit). See "File browser integration" below.

### Install (system-wide)

```bash
cargo build --release
sudo install -Dm755 target/release/scitano /usr/bin/scitano
```

See [QUICKSTART.md](QUICKSTART.md) for detailed setup instructions.

### File browser integration (MIME handler)

To make "open with Scitano" (double-click) work in a file browser, install the
desktop entry that ships with the source (`Exec=scitano %F`):

```bash
cp scitano.desktop ~/.local/share/applications/
```

Then set Scitano as the default for a file type (`xdg-mime default scitano.desktop text/x-rust`)
or use the file browser's "Open With" dialog. Every path passed on the command
line is opened in its own tab; the first file is active.

### The bottom prompt

File operations use a GNU nano-style prompt above the footer bar:

- `Enter` confirms; `Esc` cancels
- `Tab` completes the path against the real filesystem (unique matches are
  filled in; ambiguous matches show their common prefix and list options in
  the Messages pane)
- Typing a directory path and pressing `Enter` enters it and lists its contents
- `~` expands to your home directory; Left/Right/Home/End edit the line;
  `^V` pastes from the clipboard

---

## Hotkey Reference

All hotkeys follow GNU nano conventions. `^` denotes `Ctrl`.

### Core Nano Hotkeys

| Key | Action | Description |
|-----|--------|-------------|
| `^G` | Help | Display the quick-reference hotkey list in the Messages pane |
| `^O` | WriteOut | Save the current buffer to disk |
| `^X` | Exit | Close the current tab (prompts when modified) |
| `^K` | Kill Line (Cut) | Kill text from cursor to end of line; consecutive presses accumulate into the kill-ring |
| `^U` | Unkill (Paste) | Insert the entire kill-ring at the cursor |
| `^C` | Cursor Position | Show buffer info in Messages; also copies the selection to the system clipboard |
| `^W` | Where Is | Search for the selected text (wraps); with no selection, opens the Search menu |
| `^_` | Go To Line | Select a line number, press `^_` to jump |
| `^R` | Read File | Insert a file's contents at the cursor (file dialog) |
| `^Z` | Undo | Undo the last edit |
| `^Y` | Redo | Redo the last undone edit |
| `^J` | Justify | Reflow the paragraph at the cursor to 72 columns |
| `^T` | Spell Check | Pipes the buffer through `aspell list` (requires system `aspell`) |
| `^B` | Build & Run | Save, compile (if applicable) and run the current file |
| `^L` | Lint | Lint the current file into the Diagnostics pane |
| `^\` | Replace | Replace all occurrences: search prompt, then replacement prompt |

### Cursor Movement

| Key | Action |
|-----|--------|
| `^A` | Select All (iced native) |
| `^E` | Move to end of current line |
| `^D` | Delete character at cursor |
| `^V` | Paste system clipboard (iced native) |
| `Home`/`End`, `PageUp`/`PageDown`, arrows | Native editor motions |

### Function Keys

| Key | Action |
|-----|--------|
| `F3` | Repeat the last search (Shift+F3 backwards); with no search yet, Open Selected / open file prompt |
| `F5` | Run the current file (output streams into Build Logs; Build > Stop Executing kills it) |
| `Esc` | Close the open menu |
| `F11` | Toggle full screen |

### Mouse

| Action | Effect |
|--------|--------|
| Click symbol in sidebar | Jump to the symbol's line |
| Right-click on tab | Close that tab (prompts when modified) |
| Right-click in editor | Open context menu (Save, Build, Lint, Comment, etc.) |

### Kill-Ring Behavior (^K / ^U)

The kill-ring faithfully replicates GNU nano's cut/paste model:

1. **Mid-line `^K`** — kills text from the cursor to the end of the line. Cursor stays in place.
2. **End-of-line `^K`** — kills the newline, joining with the next line.
3. **Empty-line `^K`** — removes the line by joining with the next.
4. **Last-line `^K`** — no-op at the end of the final line.
5. **Consecutive `^K`** — each press appends to the same kill-ring entry.
6. **`^U` (yank)** — inserts the full kill-ring and advances the cursor; resets the kill chain.
7. **Chain breaking** — any non-`^K` action resets the accumulation.

Kill and yank operations participate in undo/redo history.

---

## Menu Structure

### File
`New` · `Open (F3)` · `Open Selected` · `^O WriteOut (Save)` · `Save As...` · `^X Close Tab` · `Reload File` · `Save Session` · `Load Session` · `Print...` · `Exit App`

Implemented: New, Open, Open Selected, WriteOut, Save As, Close Tab, Reload File, Save/Load Session, Exit App (with dirty check). `Print...` prints through `lp`.

### Edit
`Undo (^Z)` · `Redo (^Y)` · `^K Kill Line (Cut)` · `^U Unkill (Paste)` · `^C Cur Pos` · `^A Select All` · `Delete Line` · `Duplicate Line` · `Transpose Line` · `Match Brace` · `Comment Line` · `Uncomment Line` · `Increase Indent` · `Decrease Indent` — all implemented.

### Search
`^W Where Is (Find)` · `Find Next (F3)` · `Find Previous (Shift+F3)` · `^\ Replace` · `Replace Next` · `Go To Line (^_)` · `Toggle Bookmark (^B)` · `Next Bookmark` · `Prev Bookmark` · `Clear All Bookmarks` — all implemented (search/replace are selection- and prompt-driven; bookmarks toggle at the cursor line and have no gutter rendering yet).

### View
`Toggle Full Screen (F11)` · `Toggle Message Window` · `Toggle Sidebar` · `Word Wrap` · `Toggle Syntax Tone` · `Toggle Line Numbers` · `Toggle Whitespace` (· for spaces, → for tabs) · `Toggle Line Endings` (LF/CRLF at each line end) · `Fold All` · `Unfold All` · `Toggle Current Fold`. Folds are indentation based; the gutter's ▾/▸ markers toggle them with a click.

### Build
`Compile` · `Build` · `^B Build & Run` · `Run (F5)` · `^L Lint Syntax` · `Stop Executing` · `Clear Output` · `Next Message` · `Previous Message` — implemented. Compile and Lint run asynchronously; runs stream their output and can be stopped.

### Tools
`Run Command...` (shell line, runs in the file's directory), `Run Lua Script (F5)` (runs `lua` on a script path) — implemented, output streams into Build Logs.

### Syntax
Manual override for 18 languages plus `Clear Override` — implemented.

### Options
All four items open their properties file in a tab for editing. Scitano does not yet read settings from them.

### Help
`^G Help` · `About` — implemented.

### AI
`Sync Aider Models` — implemented (async probe of `aider --list-models ollama`). The remaining Aider/Hermes/Odysseus items log and switch to the AI Terminal pane.

---

## Supported Languages

Syntax highlighting is auto-detected by file extension. Manual override is available via the Syntax menu.

| Extension | Language | Extension | Language |
|-----------|----------|-----------|----------|
| `.rs` | Rust | `.rb` | Ruby |
| `.py` `.pyw` | Python | `.php` `.phtml` | PHP |
| `.c` `.h` | C | `.java` | Java |
| `.cpp` `.hpp` `.cc` `.cxx` `.hxx` | C++ | `.cs` | C# |
| `.sh` `.bash` `.zsh` `.command` | Shell | `.sql` | SQL |
| `.js` `.mjs` `.cjs` | JavaScript | `.r` | R |
| `.ts` `.tsx` | TypeScript | `.lua` | Lua |
| `.md` `.markdown` | Markdown | `.pl` `.pm` | Perl |
| `.html` `.htm` `.xhtml` | HTML | `.ex` `.exs` | Elixir |
| `.css` `.scss` `.sass` `.less` | CSS | `.hs` | Haskell |
| `.json` | JSON | `.scala` | Scala |
| `.xml` | XML | `.swift` | Swift |
| `.yaml` `.yml` | YAML | `.kt` `.kts` | Kotlin |
| `.toml` | TOML | `.dart` | Dart |
| `.ps1` `.psm1` | PowerShell | `.bat` `.cmd` `.dosbat` | Batch |
| `.conf` `.cfg` `.ini` `.service` `.target` | Config/INI | `.vbs` `.vbe` | VBScript |
| Dockerfile / Containerfile | Dockerfile | `.go` | Go |
| `Makefile` | Makefile | Nginx configs | Nginx |
| `*.rc` files | Shell | Apache/`httpd` configs | Apache |

Build & run support: Rust (`rustc` + run binary), C/C++ (`gcc`/`g++` + `-lm` for C), Python, Shell, JavaScript (Node), Go, Ruby, Lua, Perl. Compile/lint additionally covers the languages in the tables in `src/main.rs`. File paths travel as single argv entries — spaces in paths are safe.

---

## Project Structure

```
scitano/
├── Cargo.toml          # Package manifest (iced 0.13, iced_core, unicode-width/-segmentation, edition 2021, GPLv2)
├── scitano.desktop     # Desktop entry for MIME association (Exec=scitano %F)
├── LICENSE             # GPLv2 full text
├── build.sh            # Release build script (CARGO_INCREMENTAL=0)
├── QUICKSTART.md       # Detailed setup and usage guide
├── screenshot.png      # Application screenshot
├── README.md           # This file
└── src/
    ├── main.rs         # App state, menu/action dispatch, async build system, UI layout
    ├── editor.rs       # EditorTab: undo/redo, line ops, justify, file I/O, symbol parsing
    ├── code_editor/    # The editor widget
    │   ├── buffer.rs   # Lines, cursor, selection, folds, wrap, line endings, highlight cache
    │   └── widget.rs   # Drawing (gutter, markers, caret) and mouse/keyboard input
    ├── config.rs       # View and build settings (wrap, line numbers, whitespace, auto-save)
    └── theme.rs        # VS Code Dark+ palette, data-driven container/button style factories
```

---

## Coding Standards Applied

- **SEI CERT** — Bounded memory (chat log, undo history), input validation, no shell construction, argument-vector-only commands, bounds-checked table access (`get`/`get_mut`)
- **MISRA** — Data-driven dispatch tables instead of nested if/else, saturating/euclid arithmetic throughout
- **Clippy-clean** — zero warnings under the project's 10-rule `[lints.clippy]` configuration
- **Tested** — `cargo test` covers log bounding, civil-date math, find positions, run-command resolution (spaces in paths), the editor buffer (motions, edits, folds, wrap, clicks, CRLF, highlighting) and justify

## Known Limitations

- Find is selection-driven (select text, press `^W`); there is no interactive search-query prompt yet. `^\` replace uses its own two-step prompt
- Bookmarks toggle at the cursor line but have no gutter markers
- Folding follows indentation only (no syntax-aware folds); folds are not kept across sessions
- The editor is monospace-only, and a tab is always 4 columns wide
- Configuration is not persisted (`~/.config/scitano/config.toml` is future work); the Options menu opens properties files for editing but their settings are not applied yet
- Timestamps are UTC (no timezone database dependency)
- Session files store absolute paths, one per line, at `~/.config/scitano/session.txt`

## License

GPLv2 — see [LICENSE](LICENSE) for the full text.

Jeremy Anderson — info@dcos.net — https://github.com/dcosnet/Scitano
