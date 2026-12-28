# Changelog

## [2.3.1] - 2026-12-26

### Changed
- README and QUICKSTART install the binary to `/usr/bin` (`cargo build
  --release`, then `install`); `cargo install` is out of the docs.

## [2.3.0] - 2026-12-26

### Added
- `code_editor` widget (src/code_editor) replacing iced's `text_editor`:
  gutter with optional line numbers and fold markers, current-line shading,
  soft wrap at spaces, horizontal scrolling, syntax colors from a per-line
  highlight cache. Input handling follows iced's `text_editor` (MIT), so the
  nano key bindings are unchanged.
- View > Toggle Line Numbers draws numbers (it only flipped a flag before).
- Indentation-based folding: gutter markers, View > Fold All, Unfold All,
  Toggle Current Fold.
- View > Toggle Whitespace (· / →) and View > Toggle Line Endings (LF/CRLF
  markers).
- Options > Convert Line Endings (LF <-> CRLF, written on save).
- ^J Justify: reflows the paragraph at the cursor to 72 columns, keeping the
  first and following lines' indentation.

### Fixed
- CRLF files were saved with LF line endings (iced's editor dropped the
  `\r`); line endings are now detected on open and kept on save and reload.
- Line operations (Delete/Duplicate/Transpose Line, Comment/Uncomment,
  Indent, Upper/Lower Case) recorded no undo step.
- ^K on a line with combining marks (e.g. "café" typed as e + U+0301)
  also deleted the newline, joining the next line: it counted chars but each
  delete removed a whole grapheme. It now deletes a selection to the line end.
- The status bar always said LF; it shows the buffer's LF or CRLF.
- Go To Line, symbol clicks and bookmarks positioned the cursor by walking
  Up/Down, which a wrapped or folded view would throw off; the cursor is now
  set directly.

### Changed
- Repository links point to https://github.com/dcosnet/Scitano; clone
  instructions `cd Scitano`.
- `scitano.desktop` uses the stock `accessories-text-editor` icon (no
  Scitano icon file ships).
- `Config` keeps only the settings Scitano uses (unused `default_tone`,
  `tab_width` and `validate()` removed).

## [2.2.0] - 2026-12-18

Merge of the 2.0 working line (latest-to-push, developed alongside 2.1)
into 2.1.0. 2.1's code and dependency policy (no DBus, portals or GTK) are
the base; features only the 2.0 line had were ported in.

### Added
- Streaming process runner: Run (F5), the run step of Build & Run, Run
  Command, Lua scripts and Print stream output line by line into Build Logs
  from a worker thread; Build > Stop Executing kills the process (and it is
  always reaped).
- Build > Next / Previous Message: jump to `path:line:col` diagnostics in the
  log (gcc and rustc forms), opening the file if needed.
- Tools > Run Command... (shell line, cwd = the file's directory) and Run Lua
  Script (`lua`), both on the bottom prompt.
- Options > Global / User / Local Properties and Abbreviations open
  SciTE-style properties files in a tab.
- File > Print... via `lp`.
- View > Toggle Full Screen / F11.
- `-h/--help`, `-V/--version`; a missing file argument opens as an empty
  buffer bound to that path (nano behavior).
- `scitano.desktop` desktop entry.

### Changed
- F3 repeats the last search once there is one (Shift+F3 backwards),
  otherwise Open Selected.
- Tab completion is limited to path prompts.
