# Third-party notices for BEN3 Cutout

This document lists the third-party fonts, code, models and runtime libraries that BEN3 Cutout embeds, links against or ships with, and where the full license texts live. It ships inside both release packages (`ben3-cutout-win-x64.zip` and `ben3-cutout-macos-arm64.zip`). The application source itself is MIT licensed (see `LICENSE` in the source repository).

## Embedded fonts

`ben3-cutout-desktop` compiles the default font set from `eframe` / `epaint_default_fonts` into the binary, so text renders even on a system without usable fonts.

| Font | License |
| --- | --- |
| Ubuntu (UI text) | Ubuntu Font License 1.0 |
| Hack (Bitstream Vera lineage) | Permissive font license terms of Hack and Bitstream Vera |
| Noto Emoji | SIL Open Font License 1.1 |

## Rust dependencies

The binary links the following direct crates. Each is distributed under the MIT license, the Apache-2.0 license, or both.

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

Transitive dependencies follow the same permissive set (MIT, Apache-2.0, BSD, ISC, Zlib and similar). A complete per-crate inventory can be generated from the source repository lockfile, for example with `cargo license`.

## Model, integration and runtime notices

The following notice files cover the model, the Flect integration and the bundled runtimes.

| File | Covers | License |
| --- | --- | --- |
| `licenses/BEN3-MIT.txt` | The BEN3 public generator, and the model files and their ONNX derivatives built from it | MIT |
| `licenses/DINOv3.md` | The DINOv3 encoder inside the BEN3 model | See the file for terms |
| `licenses/Flect-Apache-2.0.txt` | The Flect batch integration patch under `integrations/flect/` | Apache-2.0 |
| `Windows-ML-LICENSE.txt`, `Windows-ML-ThirdPartyNotices.txt` | The Windows ML runtime bundle (`onnxruntime.dll` + `DirectML.dll`) staged by `install-runtime.ps1` | Microsoft Windows ML license terms |
| `ONNXRuntime-LICENSE.txt`, `ONNXRuntime-ThirdPartyNotices.txt` | The ONNX Runtime library (`libonnxruntime.dylib`) staged by `install-runtime-macos.sh` | MIT |

The Windows ML runtime is supplied and licensed by Microsoft separately from this project. Any bundle that ships a runtime must carry the matching license and notice files above, and any distribution of the model or its ONNX derivatives must carry the BEN3 and DINOv3 notices.
