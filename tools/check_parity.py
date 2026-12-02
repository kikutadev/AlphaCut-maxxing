"""Compare Rust CPU and GPU cutouts with the ComfyUI-BEN3 FP32 reference."""

import argparse
from collections import Counter
import json
from pathlib import Path
import subprocess

import numpy as np
from PIL import Image, ImageOps
import torch

from export_ben3 import load_reference


def read_alpha(path):
    with Image.open(path) as image:
        if image.mode != "RGBA":
            raise ValueError(f"Expected straight RGBA PNG: {path}")
        return np.asarray(image.getchannel("A"))


def compare(reference, candidate):
    if reference.shape != candidate.shape:
        raise ValueError("Image dimensions changed")
    error = np.abs(reference.astype(np.int16) - candidate.astype(np.int16))
    reference_mask, candidate_mask = reference >= 128, candidate >= 128
    union = np.count_nonzero(reference_mask | candidate_mask)
    return {
        "alpha_mae_8bit": float(error.mean()),
        "alpha_max_error_8bit": int(error.max()),
        "mask_iou_at_half_alpha": float(np.count_nonzero(reference_mask & candidate_mask) / union) if union else 1.0,
    }


def cut_batch(args, backend, paths):
    folder = args.output / backend
    folder.mkdir()
    inputs = []
    for image in paths:
        target = folder / image.name
        target.write_bytes(image.read_bytes())
        inputs.append(target)
    profile = folder / "ort"
    result = subprocess.run(
        [args.exe, "cut", "--model", args.model, "--backend", backend, "--threads", str(args.threads),
         "--profile", profile, "--json", *inputs],
        check=True, capture_output=True, text=True, encoding="utf-8",
    )
    rows = [json.loads(line)["result"] for line in result.stdout.splitlines()]
    if len(rows) != len(inputs):
        raise ValueError(f"Incomplete {backend} batch")
    trace, = folder.glob("ort_*.json")
    events = json.loads(trace.read_text(encoding="utf-8"))
    providers = Counter(event["args"]["provider"] for event in events if event.get("args", {}).get("provider"))
    if backend == "gpu" and not providers["DmlExecutionProvider"]:
        raise ValueError("No DirectML kernels in GPU trace")
    if backend == "cpu" and set(providers) != {"CPUExecutionProvider"}:
        raise ValueError("Unexpected execution provider in CPU trace")
    return rows, providers


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--model", type=Path, required=True)
    parser.add_argument("--weights", type=Path, required=True)
    parser.add_argument("--reference", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--threads", type=int, default=8)
    parser.add_argument("images", nargs="+", type=Path)
    args = parser.parse_args()

    args.output.mkdir(parents=True)
    torch.set_num_threads(args.threads)
    reference = load_reference(args.reference).BEN3Runner(args.weights, device=torch.device("cpu"), precision="fp32")
    cpu, cpu_providers = cut_batch(args, "cpu", args.images)
    gpu, gpu_providers = cut_batch(args, "gpu", args.images)
    report = {"provider_events": {"cpu": cpu_providers, "gpu": gpu_providers}, "samples": []}
    for image_path, cpu_row, gpu_row in zip(args.images, cpu, gpu, strict=True):
        with Image.open(image_path) as source:
            rgba = np.array(ImageOps.exif_transpose(source).convert("RGBA"))
        pixels = torch.from_numpy(rgba[None, ..., :3].copy()).float().div_(255)
        reference_alpha = np.rint(reference.predict_masks_bhw(pixels)[0].numpy() * rgba[..., 3]).astype(np.uint8)
        cpu_alpha, gpu_alpha = read_alpha(cpu_row["output"]), read_alpha(gpu_row["output"])
        row = {
            "input": image_path.name,
            "size": [cpu_row["width"], cpu_row["height"]],
            "cpu_vs_comfyui": compare(reference_alpha, cpu_alpha),
            "gpu_vs_comfyui": compare(reference_alpha, gpu_alpha),
            "gpu_vs_cpu": compare(cpu_alpha, gpu_alpha),
        }
        report["samples"].append(row)

    result = json.dumps(report, indent=2, ensure_ascii=False)
    (args.output / "parity.json").write_text(result + "\n", encoding="utf-8")
    print(result)


if __name__ == "__main__":
    main()
