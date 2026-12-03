# Contributing to AlphaCut-maxxing

AlphaCut-maxxing is a Rust + ONNX Runtime background-removal application with a desktop GUI, CLI, MCP server and right-click menu integrations. The application source is [MIT](LICENSE) licensed. Bug reports and pull requests are welcome.

## Prerequisites

Every platform needs [Rust](https://rustup.rs/) 1.92 or newer (the crate declares `rust-version = "1.92"`) and [uv](https://docs.astral.sh/uv/getting-started/installation/) for the one-time model export environment.

**Windows**

- MSVC Build Tools and the Windows SDK, which provide `cl.exe` and the x64 linking toolchain.
- The runtime DLLs (`onnxruntime.dll`, `DirectML.dll`) can be staged locally with `tools/install-runtime.ps1` when you want to run the binaries yourself.

**macOS**

- Xcode Command Line Tools (`xcode-select --install`).
- Apple Silicon uses the pinned arm64 runtime from `tools/install-runtime-macos.sh`. Intel Macs are not covered by the pinned package, so install ONNX Runtime with Homebrew (`brew install onnxruntime`) and point `ALPHACUT_ORT` at the library.

**Linux**

- `pkg-config` and the dev packages for the desktop GUI stack, covering X11, Wayland and Mesa. On Debian or Ubuntu, for example `sudo apt install pkg-config libx11-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libwayland-dev libgl1-mesa-dev`, with your distribution's equivalents elsewhere.
- Linux is a first-class target. `tools/install-runtime-linux.sh` stages the MIT ONNX Runtime 1.31.1 CPU libraries (`libonnxruntime.so` and `libonnxruntime_providers_shared.so`) that ship inside the tarball, and `tools/package-linux.sh` assembles the `alphacut-maxxing-linux-x64.tar.gz` release artifact.

## Build and checks

Run all four before opening a pull request. `--locked` keeps `Cargo.lock` authoritative. The release build produces the `alphacut` CLI and the `alphacut-desktop` GUI binaries.

```bash
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --release
cargo build --locked --release
```

## Test harnesses

- `tools/test_mcp.py` spins up the stdio MCP server and sends real tool calls to `remove_background` and `get_engine_status`, so MCP behavior is checked against the wire protocol and not only in unit tests.
- `tools/check_parity.py` compares the Rust engine against the ComfyUI-BEN3 FP32 reference. It rebuilds the reference from the pinned `ben3_runtime.py` with PyTorch, cuts the same images through `alphacut cut` on CPU and GPU, verifies from the ONNX Runtime trace that the expected execution providers ran, and reports per-image alpha MAE, max 8-bit error and mask IoU. The export environment created by `tools/prepare-model.ps1` / `tools/prepare-model.sh` already contains numpy, torch and Pillow.
- Flect patch contract: from a checkout of [Flect](https://github.com/Ko7ayuki/Flect/tree/9caf61b33995360e9e7b790532f7ddd7ca408bbb) pinned at `9caf61b33995360e9e7b790532f7ddd7ca408bbb`, run `git apply --check /path/to/alphacut-maxxing/integrations/flect/ben3-backend.patch`. The patch must apply cleanly to that exact commit.
- Shell scripts stay LF-only and syntax-checked. Run `for f in tools/*.sh; do bash -n "$f"; done` (this covers `tools/install-runtime-macos.sh`, `tools/install-runtime-linux.sh` and `tools/package-linux.sh` as well) before committing, and make sure no `tools/*.sh` file carries CRLF line endings, which break the macOS/Linux installers and packagers.

## Packaging rules

- Never commit generated or third-party binaries. `.onnx`, `.onnx.data`, `.safetensors`, `.pth`, `.zip`, `dist/`, `target/`, `.export-venv/` and runtime libraries such as `onnxruntime.dll`, `DirectML.dll` and `libonnxruntime.*` stay out of git. Model exports land in `dist/model/` and release staging under `dist/`.
- Brand assets live in `assets/` (`banner.png`, `logo.png`, `icon.png`, `icon-256.png`, `icon-64.png`, `icon.ico`, `icon.icns` and `app.rc`). The Windows executable embeds its PE icon through `build.rs` + `assets/app.rc`, the macOS bundle takes `assets/icon.icns`, and the Linux launcher uses `assets/icon-256.png`, so icon changes belong in the same review as any packaging change.
- Preserve third-party license notices. [MIT](LICENSE) covers this repository's code, `licenses/BEN3-MIT.txt` and `licenses/DINOv3.md` must ship with model files and their ONNX derivatives, `licenses/Flect-Apache-2.0.txt` stays beside the Flect patch, and the Windows ML / ONNX Runtime license and notice files staged by the runtime installers ship with any bundle that contains a runtime.
- Keep release version strings aligned with `Cargo.toml` (`tools/package-macos.sh` reads the version from `Cargo.toml`, and `src/menu.rs` embeds `CARGO_PKG_VERSION`).
- Keep `README.md` and `README.ja.md` in step with user-facing changes, and describe behavior changes under the matching version heading in `CHANGELOG.md`.

## Pull requests

Keep one topic per pull request, state what changed and how it was tested, and run the checks and relevant harnesses above. For platform-specific changes, say which platform was exercised (Windows x64 is the verified baseline; macOS and Linux changes should note the validation level reached).
