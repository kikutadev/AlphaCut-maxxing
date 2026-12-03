# Native MLX backend

Goal: optional Apple Silicon GPU inference with no Python runtime dependency, while preserving existing ONNX Runtime backends and shared image processing. No upstream PR until explicitly authorized.

Acceptance: compare actual CoreML and CPU ONNX Runtime with native MLX on identical 1024px normalized input and original images (FP32 first, FP16 separately); report warm/cold timing, memory, alpha MAE/max/IoU and actual provider/fallback. Preserve flip ensemble, CLI/MCP/desktop/Finder, model provenance/licenses and verified downloads. Keep MLX optional on arm64 macOS; leave other platforms unchanged. Run upstream checks and MCP/parity harnesses before submission.

Next: establish upstream baseline, port the verified ben3-mlx math using MLX C/Rust, integrate raw-mask inference into Engine, compare and optimize. Do not label Python reference measurements as native Rust results.
