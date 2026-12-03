#!/usr/bin/env python3
"""Same Rust image decode/preprocess/composite/PNG pipeline across ORT, native Core ML and MLX."""

import argparse
import hashlib
import json
import re
import shutil
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

import numpy as np
from PIL import Image

p = argparse.ArgumentParser(description=__doc__)
p.add_argument("--ort-cli", type=Path, required=True)
p.add_argument("--ort", type=Path, required=True)
p.add_argument("--mlx-cli", type=Path, required=True)
p.add_argument("--native-cli", type=Path, required=True)
p.add_argument("--io-cli", type=Path, required=True)
p.add_argument("--original", type=Path, required=True)
p.add_argument("--optimized", type=Path, required=True)
p.add_argument("--fold", type=Path, required=True)
p.add_argument("--qkv", type=Path, required=True)
p.add_argument("--native-model", type=Path, required=True)
p.add_argument("--mlx-weights", type=Path, required=True)
p.add_argument("--cpu-alpha", type=Path, required=True)
p.add_argument("--output", type=Path, required=True)
p.add_argument("--repeats", type=int, default=3)
p.add_argument("--cases", nargs="+", required=True)
p.add_argument("--images", nargs="+", type=Path, required=True)
a = p.parse_args()
assert a.repeats >= 2
out = a.output.resolve()
out.mkdir(exist_ok=True, parents=True)
cases = {
    "ort-original": ("ort", a.original, "gpu"),
    "ort-neg": ("ort", a.optimized, "gpu"),
    "ort-fold": ("ort", a.fold, "gpu"),
    "ort-qkv": ("ort", a.qkv, "gpu"),
    "native-fp32": ("native", a.native_model, "default"),
    "native-fp32-fast": ("native", a.native_model, "fast"),
    "mlx-fp32": ("mlx", a.mlx_weights / "model.fp32.safetensors", "mlx"),
    "mlx-fp16": ("mlx", a.mlx_weights / "model.fp16.safetensors", "mlx"),
}


def sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


for case in a.cases:
    if (out / f"{case}.json").exists():
        continue
    family, model, backend = cases[case]
    with tempfile.TemporaryDirectory(prefix=case + "-", dir=out) as temp:
        d = Path(temp)
        paths = []
        outputs = []
        refs = []
        for i, img in enumerate(a.images):
            ref = d / f"ref-{i}.png"
            subprocess.run(
                [
                    str(a.io_cli.resolve()),
                    "compose",
                    str(img.resolve()),
                    str((a.cpu_alpha / (img.stem + ".f32")).resolve()),
                    str(ref),
                ],
                check=True,
                capture_output=True,
            )
            refs.append(np.asarray(Image.open(ref).getchannel("A"), dtype=np.int16))
            for j in range(a.repeats):
                dst = d / f"{i}-{j}{img.suffix}"
                shutil.copyfile(img, dst)
                paths.append(dst)
                outputs.append(d / f"{i}-{j}-native.png")
        if family == "native":
            cmd = [
                str(a.native_cli.resolve()),
                str(model.resolve()),
                backend,
                *[str(x) for pair in zip(paths, outputs) for x in pair],
            ]
        else:
            cmd = [
                str((a.ort_cli if family == "ort" else a.mlx_cli).resolve()),
                "--model",
                str(model.resolve()),
                "--backend",
                backend,
            ]
            if family == "ort":
                cmd += ["--ort", str(a.ort.resolve())]
            cmd += ["cut", "--json", *map(str, paths)]
        t = time.perf_counter()
        r = subprocess.run(
            ["/usr/bin/time", "-l", *cmd], check=False, capture_output=True, text=True
        )
        wall = time.perf_counter() - t
        if r.returncode:
            raise RuntimeError(r.stderr + "\n" + r.stdout)
        if family == "native":
            times = [int(x) for x in re.findall(r"^(\d+) ms$", r.stdout, re.MULTILINE)]
            device = "native-coreml"
        else:
            rows = [
                json.loads(l)["result"]
                for l in r.stdout.splitlines()
                if l.startswith("{")
            ]
            times = [x["elapsed_ms"] for x in rows]
            outputs = [Path(x["output"]) for x in rows]
            device = "coreml" if family == "ort" else "mlx"
            assert all(x["device"] == device and not x.get("fallback") for x in rows)
        assert len(times) == len(paths)

        def metric(name, stderr=r.stderr):
            m = re.search(r"(\d+)\s+" + name, stderr)
            return int(m[1]) if m else None

        report = {
            "case": case,
            "device": device,
            "model": model.name,
            "model_sha256": sha(model) if model.is_file() else None,
            "cli_sha256": sha(Path(cmd[0])),
            "inputs": [{"name": img.name, "sha256": sha(img)} for img in a.images],
            "timings_ms": times,
            "warm_median_ms": statistics.median(
                v for i, v in enumerate(times) if i % a.repeats
            ),
            "wall_seconds": wall,
            "non_cut_wall_ms": wall * 1000 - sum(times),
            "peak_footprint_bytes": metric("peak memory footprint"),
            "max_rss_bytes": metric("maximum resident set size"),
            "quality": [],
        }
        m = re.search(r"load_ms=(\d+)", r.stderr)
        if m:
            report["model_load_ms"] = int(m[1])
        for i, img in enumerate(a.images):
            alpha = np.asarray(
                Image.open(outputs[i * a.repeats]).getchannel("A"), dtype=np.int16
            )
            ref = refs[i]
            diff = np.abs(ref - alpha)
            union = np.count_nonzero((ref >= 128) | (alpha >= 128))
            report["quality"].append(
                {
                    "image": img.name,
                    "mae_8bit": float(diff.mean()),
                    "max_error_8bit": int(diff.max()),
                    "iou": float(
                        np.count_nonzero((ref >= 128) & (alpha >= 128)) / max(union, 1)
                    ),
                }
            )
        (out / f"{case}.json").write_text(json.dumps(report, indent=2) + "\n")
        print(json.dumps(report), flush=True)
