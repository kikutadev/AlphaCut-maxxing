# Contributing to AlphaCut-maxxing

AlphaCut-maxxing is a MIT-licensed ([LICENSE](LICENSE)) Rust + ONNX Runtime background-removal app spanning a desktop GUI, CLI, MCP server and right-click menus. Bug reports and pull requests are welcome.

## Prerequisites

All platforms require [Rust](https://rustup.rs/) 1.92+ (`rust-version = "1.92"`). [uv](https://docs.astral.sh/uv/getting-started/installation/) is optional and only needed when re-exporting ONNX weights locally with `tools/prepare-model.*` or running `tools/check_parity.py`.

- **Windows** needs MSVC Build Tools and the Windows SDK (`cl.exe` and x64 linker). Stage `onnxruntime.dll` and `DirectML.dll` locally with `tools/install-runtime.ps1`.
- **macOS** needs Xcode Command Line Tools (`xcode-select --install`). Apple Silicon uses `tools/install-runtime-macos.sh`; on Intel Macs install Homebrew ONNX Runtime (`brew install onnxruntime`) and set `ALPHACUT_ORT`.
- **Linux** needs `pkg-config` and X11/Wayland/Mesa dev packages (Debian/Ubuntu `sudo apt install pkg-config libx11-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libwayland-dev libgl1-mesa-dev`, or distro equivalents). `tools/install-runtime-linux.sh` stages the bundled MIT ONNX Runtime 1.31.1 CPU libraries (`libonnxruntime.so` and `libonnxruntime_providers_shared.so`), and `tools/package-linux.sh` builds `alphacut-maxxing-linux-x64.tar.gz`.

## Build and checks

Run all four before opening a pull request (`--locked` enforces `Cargo.lock`; release builds emit `alphacut` and `alphacut-desktop`):

```bash
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --release
cargo build --locked --release
```

## Test harnesses

- `tools/test_mcp.py` exercises `remove_background` and `get_engine_status` over the real stdio MCP wire protocol.
- `tools/check_parity.py` validates the Rust engine against the pinned ComfyUI-BEN3 (`ben3_runtime.py`) PyTorch FP32 reference across CPU and GPU via `alphacut cut`, checks execution providers in the ONNX Runtime trace, and reports per-image alpha MAE, max 8-bit error and mask IoU. Reuses the numpy/torch/Pillow environment created by `tools/prepare-model.ps1` / `tools/prepare-model.sh`.
- From a [Flect](https://github.com/Ko7ayuki/Flect/tree/9caf61b33995360e9e7b790532f7ddd7ca408bbb) checkout pinned at `9caf61b33995360e9e7b790532f7ddd7ca408bbb`, verify the patch applies cleanly with `git apply --check /path/to/alphacut-maxxing/integrations/flect/ben3-backend.patch`.
- Keep all `tools/*.sh` scripts LF-only (never CRLF) and syntax-checked before committing with `for f in tools/*.sh; do bash -n "$f"; done` (covers `install-runtime-macos.sh`, `install-runtime-linux.sh` and `package-linux.sh`).

## Packaging rules

- Never commit generated or third-party binaries (`.onnx`, `.onnx.data`, `.safetensors`, `.pth`, `.zip`, `dist/`, `target/`, `.export-venv/`, `onnxruntime.dll`, `DirectML.dll`, `libonnxruntime.*`). Exports land in `dist/model/` and staging in `dist/`.
- Brand assets live in `assets/` (`banner.png`, `logo.png`, `icon.png`, `icon-256.png`, `icon-64.png`, `icon.ico`, `icon.icns`, `app.rc`). Windows embeds its PE icon via `build.rs` + `assets/app.rc`, macOS uses `assets/icon.icns`, and Linux uses `assets/icon-256.png`; review icon updates alongside packaging changes.
- Preserve third-party notices. Keep `licenses/BEN3-MIT.txt` and `licenses/DINOv3.md` with model files and ONNX derivatives, `licenses/Flect-Apache-2.0.txt` beside the Flect patch, and staged Windows ML / ONNX Runtime license and notice files with any runtime-bearing bundle.
- Keep release versions synced with `Cargo.toml` (`tools/package-macos.sh` reads `Cargo.toml`; `src/menu.rs` embeds `CARGO_PKG_VERSION`).
- Update `README.md`, `README.ja.md` and `CHANGELOG.md` for user-facing changes.

## Pull requests

Keep one topic per pull request, summarize what changed and how it was tested, run the required checks and harnesses, and note which platform was exercised (Windows x64 is the verified baseline; note the validation level reached for macOS and Linux).
