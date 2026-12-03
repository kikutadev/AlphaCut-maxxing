# Changelog

All notable changes to AlphaCut-maxxing are documented in this file. The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project follows [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Fixed

- The selected-mask-head export now reshapes each gathered head weight and bias to its per-head shape, so the CoreML EP no longer fails the final `Conv` with `X num_dims does not match W num_dims` on macOS. The graph's `COREML_CACHE_KEY` changes with it, so CoreML programs compiled from the earlier graph are not reused. Existing `ben3-*.onnx` exports must be removed and re-exported with `tools/prepare-model.sh` / `tools/prepare-model.ps1` to pick up the fix.

## [0.1.0]

Initial open-source release of AlphaCut-maxxing, shipped as the `alphacut` CLI, the `alphacut-desktop` GUI and the `AlphaCut-maxxing.app` bundle, configured through `ALPHACUT_MODEL`, `ALPHACUT_ORT` and `ALPHACUT_COREML_CACHE` (the legacy `BEN3_MODEL`, `BEN3_ORT` and `BEN3_COREML_CACHE` spellings remain supported as fallbacks).

### Added

- Rust + ONNX Runtime BEN3 inference core with Lanczos4 preprocessing, bilinear alpha upscaling, soft-alpha composition that multiplies the input's existing alpha, atomic `_cutout.png` output, and `--flip-ensemble` for a mirrored second pass.
- DirectML GPU (Windows), CoreML GPU (macOS), NVIDIA CUDA EP (Linux, through a CUDA-enabled `ALPHACUT_ORT` runtime, API 30+) and CPU backends with automatic GPU-to-CPU fallback.
- Cross-platform `eframe` desktop GUI (`alphacut-desktop`) with file and folder drag-and-drop, side-by-side and split-slider comparison, preview backdrops (Checker, Dark, Light, Green), persistent `settings.json` preferences and Ctrl+O / Cmd+O file picking.
- Adjustable cutout strength (`-100..=100`) across the CLI (`--strength`), MCP (`strength`), settings persistence, and desktop GUI with live mask preview and re-save without re-running inference.
- Right-click integration installed per user from the Settings UI or the `alphacut menu` command, registering `AlphaCut-maxxing · 背景を透過` in the Windows Explorer context menu through `HKCU` registry entries, a Finder Quick Action (`AlphaCut-maxxing.workflow`) on macOS, and on Linux a `.desktop` launcher, a hicolor PNG icon (`assets/icon-256.png`), a GNOME Files (Nautilus) script and a KDE Dolphin service menu. An optional Flect batch patch driven by `alphacut flect --manifest` stays available.
- Stdio MCP server (`remove_background`, `get_engine_status`) and the `alphacut` CLI with the `cut`, `doctor`, `menu` and `mcp` subcommands, plus parity and MCP test harnesses, packaging scripts, and GitHub Actions CI/Release workflows.
- First-class Linux support, with the MIT ONNX Runtime 1.31.1 CPU libraries (`libonnxruntime.so` and `libonnxruntime_providers_shared.so`) staged by `tools/install-runtime-linux.sh`, the `alphacut-maxxing-linux-x64.tar.gz` release artifact (with its `.sha256`) assembled by `tools/package-linux.sh`, and the desktop, GNOME Files (Nautilus) and KDE Dolphin menu entries from `alphacut menu install`.
- Embedded platform icons and brand assets in `assets/` (`banner.png`, `logo.png`, `icon.png`, `icon-256.png`, `icon-64.png`), with the Windows PE icon wired through `build.rs` + `app.rc`, `icon.icns` inside the macOS bundle and the hicolor launcher icon on Linux.
- `AlphaCut-maxxing.app` and the macOS release target macOS 14, matching the pinned ONNX Runtime 1.31.1 arm64 dylib (`minos 14.0.0`).
- One-command model export (`tools/prepare-model.ps1` / `tools/prepare-model.sh`) with pinned, checksum-verified downloads and the selected-mask-head graph optimization from ben3-mlx, exporting `ben3-1024.onnx`.
- English and Japanese documentation (`README.md`, `README.ja.md`) with pinned upstream credits, third-party license notices, and a prebuilt release quick start covering the Windows ZIP, the macOS ZIP and the Linux tarball.
- Third-party attribution document (`licenses/THIRD-PARTY-NOTICES.md`) shipped inside the Windows, macOS and Linux release packages, covering the embedded fonts, the direct Rust crates and the model, integration and runtime notice files.
