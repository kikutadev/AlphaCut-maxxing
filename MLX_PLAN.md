# Native MLX backend

Goal: optional Apple Silicon GPU inference with no Python runtime dependency, while preserving existing ONNX Runtime backends and shared image processing. No upstream PR until explicitly authorized.

Acceptance: compare actual CoreML and CPU ONNX Runtime with native MLX on identical 1024px normalized input and original images (FP32 first, FP16 separately); report warm/cold timing, memory, alpha MAE/max/IoU and actual provider/fallback. Preserve flip ensemble, CLI/MCP/desktop/Finder, model provenance/licenses and verified downloads. Keep MLX optional on arm64 macOS; leave other platforms unchanged. Run upstream checks and MCP/parity harnesses before submission.

Next: establish upstream baseline, port the verified ben3-mlx math using MLX C/Rust, integrate raw-mask inference into Engine, compare and optimize. Do not label Python reference measurements as native Rust results.

## Current status

- Fork branch `native-mlx`; pinned upstream v0.1.0 release binary and ONNX model verified by SHA-256. Apple M1 Max, 32 GB.
- Python reference and native Rust selected-head model measured on two locally generated Muse frames (person with curly hair/chiffon and long-haired cat; video frames at 1 second, 1280x720; input SHA-256 recorded in native report). Native example uses the same Rust pre/postprocessing. Initial native warm medians: CPU 6580 ms, CoreML 2003.5 ms (earlier 1189 ms), MLX FP32 491.5 ms, FP16 364.5 ms. FP32 output mask IoU 1.0 on both images vs ONNX CPU; FP16 >0.9999. Peak process footprint FP32 8.59 GB, FP16 4.61 GB, CoreML 7.60 GB. Only two images and two repetitions/image in native run; no ground-truth quality claim.
- Explicit MLX backend wired into Engine and CLI/MCP/desktop settings via a dedicated worker thread. Source-build only; existing Auto/GPU/CPU untouched. MCP upstream end-to-end passed with MLX FP16 (including flip ensemble, strength and batch); all-target checks and clippy with/without MLX and 35 release library tests passed. No standalone desktop/package test yet.
- Next: remeasure integrated CLI, record ORT node provider assignments and broader real image set, verify raw float masks and run full release checks. Profile MLX memory/cache and improve FP32/FP16 footprint. Implement pinned hash-verified native model auto-download and portable metallib packaging, test actual GUI/Finder and cross-platform builds. Preserve third-party notices and review diff before any PR. Do not open a PR without explicit authorization.
