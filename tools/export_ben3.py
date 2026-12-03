"""Export the known BEN3 public generator to the desktop inference contract."""

import argparse
import hashlib
import importlib.util
import os
from pathlib import Path
import sys
import tempfile

import numpy as np
import onnx
import torch
from onnx import helper, numpy_helper

from optimize_coreml_onnx import rewrite_neg


def load_reference(path: Path):
    spec = importlib.util.spec_from_file_location("ben3_reference", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"Cannot import the ComfyUI-BEN3 runtime from {path}")
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


class AlphaGraph(torch.nn.Module):
    def __init__(self, model):
        super().__init__()
        self.model = model

    def forward(self, pixels):
        logits, scores = self.model(pixels)
        # The batch is fixed at one. Select the winning hypothesis before sigmoid.
        return logits.index_select(1, scores.argmax(dim=1)).sigmoid()


def select_mask_head(model):
    """Gather the winning convolution weights, as in ben3-mlx, before evaluating the head."""
    graph = model.graph
    producers = {output: node for node in graph.node for output in node.output}
    alpha = producers["alpha"]
    select = producers[alpha.input[0]]
    concat, score = (producers[value] for value in select.input)
    if (alpha.op_type, select.op_type, concat.op_type, score.op_type) != ("Sigmoid", "Gather", "Concat", "ArgMax"):
        raise ValueError("Unexpected BEN3 output graph")

    chains = []
    for output in concat.input:
        pointwise = producers[output]
        relu = producers[pointwise.input[0]]
        spatial = producers[relu.input[0]]
        if (spatial.op_type, relu.op_type, pointwise.op_type) != ("Conv", "Relu", "Conv"):
            raise ValueError("Unexpected BEN3 mask head")
        chains.append((spatial, relu, pointwise))
    if len(chains) != 3 or len({chain[0].input[0] for chain in chains}) != 1:
        raise ValueError("Expected three mask heads with shared features")

    initializers = {tensor.name: tensor for tensor in graph.initializer}
    removed_weights = set()
    new_weights = [numpy_helper.from_array(np.asarray(0, dtype=np.int64), "ben3/index_zero")]
    new_nodes = [helper.make_node("Gather", [score.output[0], "ben3/index_zero"], ["ben3/head_index"])]
    convolution_inputs = []
    for index, stage in [(0, "spatial"), (2, "pointwise")]:
        stage_inputs = []
        for offset, kind in [(1, "weight"), (2, "bias")]:
            keys = [chain[index].input[offset] for chain in chains]
            stacked = np.stack([numpy_helper.to_array(initializers[key]) for key in keys])
            bank = f"ben3/{stage}_{kind}_bank"
            selected = f"ben3/{stage}_{kind}"
            shape = f"ben3/{stage}_{kind}_shape"
            new_weights.append(numpy_helper.from_array(stacked, bank))
            new_weights.append(numpy_helper.from_array(np.asarray(stacked.shape[1:], dtype=np.int64), shape))
            # Under the CoreML EP the gathered weight reaches the Conv with an
            # extra leading dimension (5D), so Reshape to the per-head shape to
            # keep the rank fixed on every execution provider.
            new_nodes.append(helper.make_node("Gather", [bank, "ben3/head_index"], [f"{selected}_gathered"]))
            new_nodes.append(helper.make_node("Reshape", [f"{selected}_gathered", shape], [selected]))
            removed_weights.update(keys)
            stage_inputs.append(selected)
        convolution_inputs.append(stage_inputs)

    spatial = chains[0][0]
    new_nodes.extend([
        helper.make_node("Conv", [spatial.input[0], *convolution_inputs[0]], ["ben3/spatial"],
                         kernel_shape=[3, 3], pads=[1, 1, 1, 1]),
        helper.make_node("Relu", ["ben3/spatial"], ["ben3/relu"]),
        helper.make_node("Conv", ["ben3/relu", *convolution_inputs[1]], ["ben3/logits"],
                         kernel_shape=[1, 1]),
        helper.make_node("Sigmoid", ["ben3/logits"], ["alpha"]),
    ])
    removed = {alpha.name, select.name, concat.name, *(node.name for chain in chains for node in chain)}
    keep = [node for node in graph.node if node.name not in removed]
    weights = [tensor for tensor in graph.initializer if tensor.name not in removed_weights]
    del graph.node[:]
    del graph.initializer[:]
    graph.node.extend(keep + new_nodes)
    graph.initializer.extend(weights + new_weights)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reference", type=Path, required=True, help="ComfyUI-BEN3/ben3_runtime.py")
    parser.add_argument("--weights", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--size", type=int, default=1024, choices=(512, 768, 1024))
    parser.add_argument("--selected-head", action="store_true", help="Compute only the classifier-selected mask head")
    parser.add_argument("--coreml-rope", action="store_true", help="Rewrite BEN3 RoPE Neg to Mul(-1) for Core ML partitioning")
    args = parser.parse_args()

    if args.output.exists():
        parser.error(f"Output already exists: {args.output}")

    torch.set_num_threads(8)
    reference = load_reference(args.reference)
    model = reference.DPTSegmentation().eval()
    weights = reference.load_state_dict_file(args.weights)
    model.load_state_dict(reference.normalize_state_dict_keys(weights, model.state_dict()), strict=True)
    del weights
    # Use an exporter-compatible attention graph and let ONNX Runtime optimize it.
    model.encoder.config._attn_implementation = "eager"
    args.output.parent.mkdir(parents=True, exist_ok=True)
    # Export into a unique temp file in the output directory so concurrent
    # exports of the same target never overwrite each other's partial output.
    handle = tempfile.NamedTemporaryFile(
        dir=args.output.parent, prefix=f".{args.output.name}.", suffix=".exporting.onnx", delete=False)
    handle.close()
    partial = Path(handle.name)
    try:
        with torch.inference_mode():
            torch.onnx.export(
                AlphaGraph(model).eval(),
                (torch.zeros((1, 3, args.size, args.size)),),
                partial,
                input_names=["pixels"],
                output_names=["alpha"],
                opset_version=20,
                dynamo=False,
                external_data=False,
            )
        # Stamp the exported graph with a cache key so external caches can
        # tell apart every weights/size/head-selection combination. Pinned
        # ORT 1.31.1 reads COREML_CACHE_KEY in its CoreML EP check and only
        # accepts values of at most 64 alphanumeric characters, so keep a
        # short lowercase hex digest. "selected-v2" marks the rank-pinned
        # head graph so CoreML caches compiled from the earlier graph are
        # not reused.
        cache_key = hashlib.sha256(f"{sha256_file(args.weights)}:{args.size}:{'selected-v2' if args.selected_head else 'all'}".encode()).hexdigest()[:32]
        graph = onnx.load(partial)
        if args.selected_head:
            select_mask_head(graph)
        if args.coreml_rope:
            rewrite_neg(graph.graph)
            cache_key = hashlib.sha256(f"{cache_key}:coreml-opt-v1:True:False".encode()).hexdigest()[:32]
        cache_entry = graph.metadata_props.add()
        cache_entry.key = "COREML_CACHE_KEY"
        cache_entry.value = cache_key
        onnx.save(graph, partial)
        onnx.checker.check_model(str(partial))
        # Publish the result without clobbering a concurrent writer's output.
        try:
            os.link(partial, args.output)
        except FileExistsError:
            raise RuntimeError(f"Output already exists: {args.output}") from None
        except OSError:
            # Hard links are unsupported on this filesystem; fall back to a
            # checked rename, which still never clobbers an existing output.
            if args.output.exists():
                raise RuntimeError(f"Output already exists: {args.output}") from None
            partial.replace(args.output)
    finally:
        partial.unlink(missing_ok=True)
    print(args.output)


if __name__ == "__main__":
    main()
