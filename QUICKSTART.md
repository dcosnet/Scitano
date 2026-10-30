# Scitano 2.0 — Quickstart Guide

## System Requirements

| Requirement | Minimum | Recommended |
|-------------|---------|-------------|
| Rust toolchain | 1.75.0 | Latest stable |
| Operating System | Linux (glibc) | Linux (glibc), macOS |
| Display server | X11 | X11 or Wayland (XWayland) |
| RAM | 512 MB | 1 GB |
| Disk (build) | 300 MB | 600 MB |
| Disk (release binary) | 12 MB | 12 MB |

There are no DBus, portal, or GTK dependencies.

## Install Rust (if needed)

```bash
# Using rustup (recommended)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"

# Verify
rustc --version   # must be >= 1.75.0
cargo --version
```

## Clone and Build

### Option 1: Using build.sh

```bash
git clone https://git.dcos.net/dcosnet/scitano.git
cd scitano
./build.sh
```

The `build.sh` script simply runs a release build with incremental
compilation disabled (`CARGO_INCREMENTAL=0 cargo build --release`).

### Option 2: Manual cargo build

```bash
git clone https://git.dcos.net/dcosnet/scitano.git
cd scitano
cargo build --release
```

The binary is at `target/release/scitano`.

### Option 3: Install system-wide via cargo

```bash
git clone https://git.dcos.net/dcosnet/scitano.git
cd scitano
cargo install --path .
```

This places `scitano` in `~/.cargo/bin/` (ensure it's in your `$PATH`).

## Run

```bash
# From the build directory
./target/release/scitano

# If installed system-wide
scitano
```

Scitano opens with two sample buffers (`hello.rs` and `script.py`) pre-loaded.

## First 60 Seconds

1. **Open a real file** — Launch `scitano myfile.py`, or press `F3` inside the editor and type the path (Tab completes, `~` means home, Enter on a directory lists it)
2. **Save a file** — Press `Ctrl+O` (writes to the current name), or File > Save As... and type a new path
3. **Cut a line** — Click anywhere in a line, press `Ctrl+K` (text from cursor to EOL is killed; press again at EOL to join lines)
4. **Paste it back** — Press `Ctrl+U` to yank the kill-ring
5. **Undo** — Press `Ctrl+Z` (Redo is `Ctrl+Y`)
6. **Build it** — Press `Ctrl+B` to save, compile and run the Rust file (runs in the background; the UI stays responsive)
7. **Search & replace** — Select a word, press `Ctrl+W` to find the next occurrence; `Ctrl+\` replaces (search prompt, then replacement prompt)
8. **Close safely** — Press `Ctrl+X` on a modified buffer: a Save & Close / Discard / Cancel strip appears instead of losing your work
9. **Get help** — Press `Ctrl+G` to see the full hotkey reference in the Messages pane

## Opening Files from a File Browser

To edit a file by double-clicking it, install a desktop entry with `Exec=scitano %F`
(see README.md "File browser integration") and set Scitano as a handler with
`xdg-mime default scitano.desktop <mime-type>`. Every path passed on the command
line opens in its own tab.

## Linting Support (optional)

Scitano can lint files if the appropriate tools are installed on your system:

| Language | Linter | Install |
|----------|--------|---------|
| Rust | `rustc` | Comes with Rust toolchain |
| Python | `python3 -m py_compile` | `sudo apt install python3` |
| Shell | `shellcheck` | `sudo apt install shellcheck` |
| C | `gcc -fsyntax-only` | `sudo apt install gcc` |
| C++ | `g++ -fsyntax-only` | `sudo apt install g++` |
| JavaScript | `node --check` | `sudo apt install nodejs` |

Lint is triggered by `Ctrl+L` or Build > ^L Lint Syntax.

## Build Tools (optional)

| Language | Compiler | Install |
|----------|----------|---------|
| Rust | `rustc` | Comes with Rust toolchain |
| C | `gcc` | `sudo apt install gcc` |
| C++ | `g++` | `sudo apt install g++` |
| Python | `python3` | `sudo apt install python3` |
| JavaScript | `node` | `sudo apt install nodejs` |
| Go | `go` | `sudo apt install golang-go` |
| Ruby | `ruby` | `sudo apt install ruby` |
| Lua | `lua` | `sudo apt install lua5.3` |
| Perl | `perl` | Usually pre-installed |

Build is triggered by `Ctrl+B` (build+run), or via the Build menu.

## Troubleshooting

### "No file path. Save first."

Build and run require the file to exist on disk. Press `Ctrl+O` to save before building.

### Display issues on Wayland

Scitano uses iced which relies on winit. On Wayland, ensure XWayland is available:
```bash
# Check if XWayland works
WAYLAND_DISPLAY= xdotool --version 2>/dev/null && echo "XWayland OK" || echo "XWayland missing"
```

### Compilation fails with linker errors

On some minimal installs, you may need system libraries:
```bash
# Debian/Ubuntu
sudo apt install libx11-dev libfontconfig-dev libfreetype-dev pkg-config

# Fedora
sudo dnf install xorg-x11-devel fontconfig-devel freetype-devel pkgconfig
```

### Slow first build

The first `cargo build --release` downloads and compiles iced and its dependencies. This takes 3-5 minutes on a typical machine. Subsequent builds are incremental and fast.

## Binary Size

With the release profile (LTO, strip, panic=abort), the binary is approximately 12 MB (iced + wgpu + the portal dialog client).

## Next Steps

- Read the full [README.md](README.md) for complete feature documentation
- Press `Ctrl+G` inside the editor for the hotkey quick-reference
- Use the Syntax menu to manually override syntax highlighting
- Use the AI-Bridge menu to connect to Aider/Ollama for AI-assisted editing