# PDF Reader Inverter

A lightweight, native desktop PDF reader written in pure Rust (`pdfium-render` + `eframe`/`egui`), designed specifically for reading lecture slides in dark mode.

## Why I Built This

I have an OLED monitor, and when I study I love reading my PDF slides in dark mode.
I wanted this built into a lightweight PDF reader with just the minimal features I needed, and I never found one that fit—so I built it myself.

Another core goal of this project is a true borderless fullscreen mode to reduce burn-in risk from static UI elements like toolbars, buttons, and window chrome.
There is also an experimental masking feature that lets you place a fixed patch over any area of your slides—so if your deck has a static page number or corner logo and you hate it as much as I do, you can cover it up cleanly across every slide.

## Features

- **Full-Slide Pure RGB Inversion**: Every PDF page is rasterized to an RGBA bitmap and inverted pixel-by-pixel (`255 - R`, `255 - G`, `255 - B`)—including embedded screenshots, diagrams, and charts—so white slide backgrounds become pure black while dark text stays sharp.
- **Instant Mode Toggle**: Switch between **Dark Mode (Inverted)** and **Normal Mode** with a toolbar button (or `D` / `I`) without re-rasterizing the PDF page.
- **HiDPI-Aware Sharp Rendering**: Pages are rasterized dynamically at display scale (accounting for `pixels_per_point`) and quantized into 32px buckets for smooth zooming and window resizing.
- **Slide Navigation & Preview Sidebar**: Next/Previous buttons, direct slide-number jump box, keyboard shortcuts (`ArrowLeft`/`ArrowRight`, `PageUp`/`PageDown`, `Space`, `Home`/`End`), and a virtualized left **Slides** preview sidebar (`S` to toggle) with live thumbnails for instant jumping (hidden automatically in fullscreen).
- **Fixed Resizable Background Mask Patches**: Click `+ Mask` (or press `M`) to place a resizable, movable patch matching the slide background color (`#000000` in Dark Mode, `#FFFFFF` in Normal Mode) anchored in slide-relative coordinates—ideal for hiding PowerPoint page numbers or corner logos across all slides. In standard view, patches show a visible border and corner resize handle (right-click to remove); in fullscreen, all borders disappear so the patch blends seamlessly into the slide.
- **Zoom Controls**: `+` / `-` buttons, `Fit` reset, `Ctrl/Cmd + Scroll` (or trackpad pinch), and `Ctrl/Cmd + =/-/0`.
- **OLED-Safe Fullscreen Mode**: Press `F11` (or `Alt+Enter` / the `Fullscreen` button) to enter borderless fullscreen with zero static UI elements—the OS window title bar, top toolbar, margins, and scrollbars are all hidden, leaving only the slide on a pure black background. Press `Esc` or `F11` to exit.
- **Native File Picker & Drag-and-Drop**: Open local PDFs via the native OS dialog (`rfd`), drag-and-drop onto the window, or pass a file path on the command line.

## PDFium Binary Setup (Required)

`pdfium-render` loads Google's PDFium shared library dynamically at runtime. Download the prebuilt archive for your OS and CPU architecture from:

- **Releases**: <https://github.com/bblanchon/pdfium-binaries/releases>

Extract the shared library file from the archive's `bin/` (Windows) or `lib/` (macOS/Linux) directory:

| OS | Archive example | Shared library file |
| --- | --- | --- |
| Windows (x64) | `pdfium-win-x64.tgz` | `pdfium.dll` |
| macOS (Apple Silicon) | `pdfium-mac-arm64.tgz` | `libpdfium.dylib` |
| macOS (Intel) | `pdfium-mac-x64.tgz` | `libpdfium.dylib` |
| Linux (x64) | `pdfium-linux-x64.tgz` | `libpdfium.so` |

### Where to Place the Binary

At startup, the app searches for the library in the following order:

1. **Next to the compiled executable** (recommended for distribution, e.g. `target/release/pdfium.dll` or `target/debug/pdfium.dll`)
2. **`./libs/`** inside the project/working directory (e.g. `libs/pdfium.dll`)
3. **Working / project root directory `./`** (e.g. `./pdfium.dll` when running via `cargo run`)
4. **System library path** (e.g. `C:\Windows\System32` on Windows, `/usr/local/lib` on macOS/Linux)

For local development with `cargo run`, placing `pdfium.dll` / `libpdfium.dylib` / `libpdfium.so` in the project root (`./`) or `./libs/` works immediately out of the box.

## Build, Test, and Run

```bash
# Run unit tests (pixel inversion tests)
cargo test

# Build and run in release mode
cargo run --release

# Or open a PDF directly from the CLI
cargo run --release -- path/to/lecture_slides.pdf
```

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Right` / `Down` / `PageDown` / `Space` | Next slide |
| `Left` / `Up` / `PageUp` | Previous slide |
| `Home` / `End` | First / last slide |
| `S` | Show / hide slide preview sidebar |
| `M` | Add or show / hide background mask patches |
| `D` or `I` | Toggle Dark Mode (Inverted) / Normal Mode |
| `F` or `Ctrl/Cmd + 0` | Fit slide to window (`100%`) |
| `Ctrl/Cmd + +` / `Ctrl/Cmd + -` | Zoom in / out |
| `Ctrl/Cmd + Scroll` / Pinch | Smooth zoom |
| `F11` or `Alt + Enter` | Toggle OLED-safe fullscreen (hides window bar, toolbar & scrollbars) |
| `Esc` | Exit fullscreen |
| `Ctrl/Cmd + O` | Open PDF file dialog |

## CI & Automated Releases

- **PR Checks ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)):** Opening or updating a pull request runs `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test --all-targets` across Windows, Linux, and macOS (downloading the matching PDFium binary for end-to-end tests).
- **Release on Merge ([`.github/workflows/release.yml`](.github/workflows/release.yml)):** Merging a pull request into `main` or `master` (or triggering manually via **Run workflow**) resolves the version from `Cargo.toml` (auto-incrementing the patch version if that tag already exists), builds release bundles for Windows x64, Linux x64, and macOS arm64 with PDFium included, and publishes a GitHub Release with `SHA256SUMS.txt`.
