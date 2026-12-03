# Third-party notices for AlphaCut-maxxing

This document lists the third-party fonts, code, models and runtime libraries that AlphaCut-maxxing embeds, links against or ships with, and where the full license texts live. It ships inside all three release packages (`alphacut-maxxing-win-x64.zip`, `alphacut-maxxing-macos-arm64.zip` and `alphacut-maxxing-linux-x64.tar.gz`). The application source itself is MIT licensed (see `LICENSE` in the source repository).

## Embedded fonts

`alphacut-desktop` compiles the default font set from `eframe` / `epaint_default_fonts` into the binary, so text renders even on a system without usable fonts. The upstream license texts live under `licenses/fonts/`.

| Font | License | License text |
| --- | --- | --- |
| Ubuntu (UI text) | Ubuntu Font License 1.0 | [UFL.txt](fonts/UFL.txt) |
| Hack (Bitstream Vera lineage) | Permissive font license terms of Hack and Bitstream Vera | [Hack-Regular.txt](fonts/Hack-Regular.txt) |
| Noto Emoji | SIL Open Font License 1.1 | [OFL.txt](fonts/OFL.txt) |
| emoji-icon-font | MIT License | [emoji-icon-font-mit-license.txt](fonts/emoji-icon-font-mit-license.txt) |

## Rust dependencies

The binary links the following direct crates.

- `ort`, ONNX Runtime bindings
- `eframe` / `egui`, desktop GUI
- `rfd`, native file dialogs
- `rmcp`, Model Context Protocol server
- `image`, decoding and encoding
- `clap`, CLI argument parsing
- `tokio`, async runtime
- `serde`, serialization
- `anyhow`, error handling
- `tempfile`, staging for atomic writes
- `winreg`, Windows registry access

Across the full locked Rust dependency graph, every crate is licensed under permissive terms (MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, Unicode-3.0, or CC0-1.0, with no copyleft-only dependencies). Complete per-crate notices can be inspected or exported from the source repository `Cargo.lock` with `cargo license` or `cargo about`.

## Model, integration and runtime notices

The following notice files cover the model, the Flect integration and the bundled runtimes.

| File | Covers | License |
| --- | --- | --- |
| `licenses/BEN3-MIT.txt` | The BEN3 public generator, and the model files and their ONNX derivatives built from it | MIT |
| `licenses/DINOv3.md` | The DINOv3 encoder inside the BEN3 model (corresponds to `DINOV3_LICENSE.md` mentioned in `BEN3-MIT.txt`) | See the file for terms |
| `licenses/Flect-Apache-2.0.txt` | The Flect batch integration patch under `integrations/flect/` | Apache-2.0 |
| `Windows-ML-LICENSE.txt`, `Windows-ML-ThirdPartyNotices.txt` | The Windows ML runtime bundle (`onnxruntime.dll` + `DirectML.dll`) staged by `install-runtime.ps1` | Microsoft Windows ML license terms |
| `ONNXRuntime-LICENSE.txt`, `ONNXRuntime-ThirdPartyNotices.txt` | The ONNX Runtime 1.31.1 libraries staged by `install-runtime-macos.sh` (`libonnxruntime.dylib`) and by `install-runtime-linux.sh` (`libonnxruntime.so` and `libonnxruntime_providers_shared.so`) | MIT |

The Windows ML runtime is supplied and licensed by Microsoft separately from this project. The Linux tarball bundles MIT-licensed ONNX Runtime 1.31.1 CPU libraries (`libonnxruntime.so` and `libonnxruntime_providers_shared.so`) staged by `install-runtime-linux.sh`, covered by the ONNX Runtime notice row above. Any bundle that ships a runtime must carry the matching license and notice files above, and any distribution of the model or its ONNX derivatives must carry the BEN3 and DINOv3 notices.
