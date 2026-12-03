#!/usr/bin/env python3
"""Fuse separate Q/K/V linear projections in the known BEN3 ONNX graph."""

import argparse
import hashlib
from pathlib import Path

import numpy as np
import onnx
from onnx import helper, numpy_helper


def fuse(graph):
    initializers = {v.name: v for v in graph.initializer}
    nodes = {n.name: n for n in graph.node if n.name}
    replace = {}
    remove = set()
    dead = set()
    extra = []
    for i in range(11):
        prefix = f"/model/encoder/model/layer.{i}/attention/"
        q, k, v = (nodes[prefix + p + "_proj/MatMul"] for p in "qkv")
        qa, va = (nodes[prefix + p + "_proj/Add"] for p in "qv")
        assert q.output[0] in qa.input and v.output[0] in va.input
        assert len({n.input[0] for n in (q, k, v)}) == 1 and all(
            n.op_type == "MatMul" for n in (q, k, v)
        )
        ws = [numpy_helper.to_array(initializers[n.input[1]]) for n in (q, k, v)]
        assert all(w.shape == (768, 768) and w.dtype == np.float32 for w in ws)
        base = f"coreml_qkv/{i}"
        # Keep the original bias adds; split outputs preserve the projection names.
        extra.append(
            numpy_helper.from_array(np.concatenate(ws, axis=1), base + "/weight")
        )
        extra.append(
            numpy_helper.from_array(
                np.array([768, 768, 768], np.int64), base + "/sizes"
            )
        )
        replace[q.name] = [
            helper.make_node(
                "MatMul",
                [q.input[0], base + "/weight"],
                [base + "/qkv"],
                name=base + "/matmul",
            ),
            helper.make_node(
                "Split",
                [base + "/qkv", base + "/sizes"],
                [q.output[0], k.output[0], v.output[0]],
                name=base + "/split",
                axis=-1,
            ),
        ]
        remove.update([k.name, v.name])
        dead.update(n.input[1] for n in (q, k, v))
    rewritten = []
    for n in graph.node:
        if n.name in replace:
            rewritten.extend(replace[n.name])
        elif n.name not in remove:
            rewritten.append(n)
    del graph.node[:]
    graph.node.extend(rewritten)
    used = {x for n in graph.node for x in n.input}
    kept = [v for v in graph.initializer if v.name not in dead or v.name in used]
    del graph.initializer[:]
    graph.initializer.extend(kept + extra)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("source", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--qkv", action="store_true")
    p.add_argument("--fold", action="store_true")
    a = p.parse_args()
    assert not a.output.exists() and (a.qkv or a.fold)
    m = onnx.load(a.source)
    if a.qkv:
        fuse(m.graph)
    key = next(x for x in m.metadata_props if x.key == "COREML_CACHE_KEY")
    key.value = hashlib.sha256(
        (key.value + f":qkv={a.qkv}:fold={a.fold}:v1").encode()
    ).hexdigest()[:32]
    if a.fold:
        import tempfile

        import onnxruntime as ort

        with tempfile.TemporaryDirectory(dir=a.output.parent) as td:
            source = Path(td) / "input.onnx"
            onnx.save(m, source)
            del m
            opt = ort.SessionOptions()
            opt.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_BASIC
            opt.optimized_model_filepath = str(a.output)
            session = ort.InferenceSession(
                str(source), sess_options=opt, providers=["CPUExecutionProvider"]
            )
            del session
    else:
        onnx.save(m, a.output)
    onnx.checker.check_model(str(a.output))
    print(a.output, onnx.load(a.output).graph.node.__len__(), flush=True)


if __name__ == "__main__":
    main()
