# Changelog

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
