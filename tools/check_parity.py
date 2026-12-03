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


def cut_batch(args, backend, paths, folder_name=None, extra_flags=()):
    folder = args.output / (folder_name or backend)
    folder.mkdir()
    inputs = []
    for index, image in enumerate(paths):
        target = folder / f"{index:02d}_{image.name}"
        target.write_bytes(image.read_bytes())
        inputs.append(target)
    profile = folder / "ort"
    result = subprocess.run(
        [args.exe, "cut", "--model", args.model, "--backend", backend, "--threads", str(args.threads),
         "--profile", profile, "--json", *extra_flags, *inputs],
        check=True, capture_output=True, text=True, encoding="utf-8",
    )
    rows = [json.loads(line)["result"] for line in result.stdout.splitlines()]
    if len(rows) != len(inputs):
        raise ValueError(f"Incomplete {backend} batch")
    trace, = folder.glob("ort_*.json")
    events = json.loads(trace.read_text(encoding="utf-8"))
    providers = Counter(event["args"]["provider"] for event in events if event.get("args", {}).get("provider"))
    if backend == "gpu" and not (
        providers["DmlExecutionProvider"]
        or providers["CoreMLExecutionProvider"]
        or providers["CUDAExecutionProvider"]
    ):
        raise ValueError("No GPU execution provider kernels in GPU trace")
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
    parser.add_argument("--check-flip-ensemble", action="store_true")
    parser.add_argument("--flip-backend", default="gpu")
    parser.add_argument("--no-assert", action="store_true", help="Skip the parity threshold checks")
    parser.add_argument("images", nargs="+", type=Path)
    args = parser.parse_args()

    args.output.mkdir(parents=True)
    torch.set_num_threads(args.threads)
    reference = load_reference(args.reference).BEN3Runner(args.weights, device=torch.device("cpu"), precision="fp32")
    cpu, cpu_providers = cut_batch(args, "cpu", args.images)
    gpu, gpu_providers = cut_batch(args, "gpu", args.images)
    provider_events = {"cpu": cpu_providers, "gpu": gpu_providers}
    flip = None
    if args.check_flip_ensemble:
        flip, flip_providers = cut_batch(args, args.flip_backend, args.images, "flip", ("--flip-ensemble",))
        provider_events["flip"] = flip_providers
    report = {"provider_events": provider_events, "samples": []}
    for index, (image_path, cpu_row, gpu_row) in enumerate(zip(args.images, cpu, gpu, strict=True)):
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
        if "elapsed_ms" in cpu_row:
            row["cpu_elapsed_ms"] = cpu_row["elapsed_ms"]
        if "elapsed_ms" in gpu_row:
            row["gpu_elapsed_ms"] = gpu_row["elapsed_ms"]
        if flip is not None:
            # The flip ensemble changes inference, not the backend, so compare it
            # against the standard cutout from the same backend ("auto" resolves
            # to the GPU path here).
            flip_row = flip[index]
            flip_alpha = read_alpha(flip_row["output"])
            standard_alpha = read_alpha((cpu_row if args.flip_backend == "cpu" else gpu_row)["output"])
            row["flip_vs_comfyui"] = compare(reference_alpha, flip_alpha)
            row["flip_vs_standard"] = compare(standard_alpha, flip_alpha)
            if "elapsed_ms" in flip_row:
                row["flip_elapsed_ms"] = flip_row["elapsed_ms"]
        report["samples"].append(row)

    result = json.dumps(report, indent=2, ensure_ascii=False)
    (args.output / "parity.json").write_text(result + "\n", encoding="utf-8")
    print(result)

    if not args.no_assert:
        failures = []
        for row in report["samples"]:
            prefix = f"sample {row['input']}: "
            iou = row["gpu_vs_cpu"]["mask_iou_at_half_alpha"]
            if iou < 0.9999:
                failures.append(f"{prefix}gpu_vs_cpu mask_iou_at_half_alpha {iou:.6f} < 0.9999")
            for key in ("cpu_vs_comfyui", "gpu_vs_comfyui"):
                iou = row[key]["mask_iou_at_half_alpha"]
                if iou < 0.99:
                    failures.append(f"{prefix}{key} mask_iou_at_half_alpha {iou:.6f} < 0.99")
        if args.check_flip_ensemble:
            # The flip ensemble must run the graph a second time, so every
            # execution provider of the single pass appears at least twice.
            single_providers = provider_events[args.flip_backend]
            flip_providers = provider_events["flip"]
            for name, single_count in single_providers.items():
                if flip_providers[name] < 2 * single_count:
                    failures.append(
                        f"flip ensemble ran {name} {flip_providers[name]} time(s), expected at least "
                        f"{2 * single_count} (twice the single-pass count for --flip-backend {args.flip_backend})"
                    )
        if failures:
            raise AssertionError(
                "Parity thresholds failed (pass --no-assert to skip these checks):\n" + "\n".join(failures)
            )


if __name__ == "__main__":
    main()
