"""Export the known BEN3 public generator to the desktop inference contract."""

import argparse
import importlib.util
from pathlib import Path
import sys

import numpy as np
import onnx
import torch
from onnx import helper, numpy_helper


def load_reference(path: Path):
    spec = importlib.util.spec_from_file_location("ben3_reference", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"Cannot import the ComfyUI-BEN3 runtime from {path}")
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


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
            new_weights.append(numpy_helper.from_array(stacked, bank))
            new_nodes.append(helper.make_node("Gather", [bank, "ben3/head_index"], [selected]))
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
    partial = args.output.with_suffix(".exporting.onnx")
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
        if args.selected_head:
            graph = onnx.load(partial)
            select_mask_head(graph)
            onnx.save(graph, partial)
        onnx.checker.check_model(str(partial))
        partial.rename(args.output)
    finally:
        partial.unlink(missing_ok=True)
    print(args.output)


if __name__ == "__main__":
    main()
