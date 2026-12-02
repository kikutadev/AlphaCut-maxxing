# Changelog

All notable changes to BEN3 Cutout are documented in this file. The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project follows [Semantic Versioning](https://semver.org/).

## [0.1.0]

Initial open-source release of BEN3 Cutout.

### Added

- Rust + ONNX Runtime BEN3 inference core with Lanczos4 preprocessing, bilinear alpha upscaling, soft-alpha composition that multiplies the input's existing alpha, atomic `_cutout.png` output, and `--flip-ensemble` for a mirrored second pass.
- DirectML GPU (Windows), CoreML GPU (macOS) and CPU backends with automatic GPU-to-CPU fallback.
- Cross-platform `eframe` desktop GUI with file and folder drag-and-drop, side-by-side and split-slider comparison, preview backdrops (Checker, Dark, Light, Green), persistent `settings.json` preferences and Ctrl+O / Cmd+O file picking.
- Adjustable cutout strength (`-100..=100`) across the CLI (`--strength`), MCP (`strength`), settings persistence, and desktop GUI with live mask preview and re-save without re-running inference.
- Right-click integration installed per user from the Settings UI or the `menu` command: `BEN3 Cutout · 背景を透過` in the Windows Explorer context menu through `HKCU` registry entries, a Finder Quick Action (`BEN3 Cutout.workflow`) on macOS, and an optional Flect batch patch driven by `ben3-cutout flect --manifest`.
- Stdio MCP server (`remove_background`, `get_engine_status`), CLI (`cut`, `doctor`, `menu`), parity and MCP test harnesses, packaging scripts, and GitHub Actions CI/Release workflows.
- `BEN3 Cutout.app` and the macOS release target macOS 14, matching the pinned ONNX Runtime 1.31.1 arm64 dylib (`minos 14.0.0`).
- One-command model export (`tools/prepare-model.ps1` / `tools/prepare-model.sh`) with pinned, checksum-verified downloads and the selected-mask-head graph optimization from ben3-mlx.
- English and Japanese documentation (`README.md`, `README.ja.md`) with pinned upstream credits, third-party license notices, and a prebuilt release ZIP quick start for Windows and macOS.
- Third-party attribution document (`licenses/THIRD-PARTY-NOTICES.md`) shipped inside the Windows and macOS release packages, covering the embedded fonts, the direct Rust crates and the model, integration and runtime notice files.
