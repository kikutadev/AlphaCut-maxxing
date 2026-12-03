#!/usr/bin/env python3
"""Compare native Core ML and ORT on precomputed identical Rust NCHW tensors."""

import argparse
import json
import statistics
import time
from pathlib import Path

import numpy as np

p = argparse.ArgumentParser(description=__doc__)
p.add_argument("--model", type=Path, required=True)
p.add_argument("--backend", choices=["native", "ort-cpu", "ort-coreml"], required=True)
p.add_argument("--output", type=Path, required=True)
p.add_argument("--repeats", type=int, default=4)
p.add_argument("inputs", type=Path, nargs="+")
a = p.parse_args()
a.output.mkdir()
t = time.perf_counter()
if a.backend == "native":
    import coremltools as ct

    m = ct.models.MLModel(str(a.model), compute_units=ct.ComputeUnit.ALL)

    def predict(x):
        return m.predict({"pixels": x})["alpha"]
else:
    import onnxruntime as ort

    options = ort.SessionOptions()
    options.graph_optimization_level = (
        ort.GraphOptimizationLevel.ORT_ENABLE_ALL
        if a.backend == "ort-cpu"
        else ort.GraphOptimizationLevel.ORT_ENABLE_BASIC
    )
    providers = (
        ["CPUExecutionProvider"]
        if a.backend == "ort-cpu"
        else [
            (
                "CoreMLExecutionProvider",
                {
                    "ModelFormat": "MLProgram",
                    "MLComputeUnits": "ALL",
                    "SpecializationStrategy": "FastPrediction",
                    "RequireStaticInputShapes": "1",
                    "ModelCacheDirectory": str(
                        Path.home() / "Library/Caches/AlphaCut-maxxing/coreml-cache"
                    ),
                },
            )
        ]
    )
    m = ort.InferenceSession(str(a.model), sess_options=options, providers=providers)

    def predict(x):
        return m.run(["alpha"], {"pixels": x})[0]


load = time.perf_counter() - t
print("loaded", load, flush=True)
rows = []
for src in a.inputs:
    x = np.fromfile(src, dtype="<f4").reshape(1, 3, 1024, 1024)
    times = []
    for i in range(a.repeats):
        t = time.perf_counter()
        alpha = np.ascontiguousarray(predict(x), dtype=np.float32)
        elapsed = (time.perf_counter() - t) * 1000
        times.append(elapsed)
        assert alpha.shape == (1, 1, 1024, 1024) and np.isfinite(alpha).all()
        if i == 0:
            alpha.tofile(a.output / (src.stem + ".f32"))
        print(src.name, i, elapsed, flush=True)
    rows.append({"image": src.name, "times_ms": times})
report = {
    "backend": a.backend,
    "model": a.model.name,
    "load_seconds_including_import": load,
    "rows": rows,
    "warm_median_ms": statistics.median(t for r in rows for t in r["times_ms"][1:]),
}
(a.output / "report.json").write_text(json.dumps(report, indent=2) + "\n")
print(json.dumps(report), flush=True)
