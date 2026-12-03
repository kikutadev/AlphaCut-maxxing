#!/usr/bin/env python3
"""Rejected generic FP16 conversion experiment; retained for reproducibility only."""
import argparse
import hashlib
from pathlib import Path
import onnx
from onnx import TensorProto
from onnxconverter_common.float16 import convert_float_to_float16, DEFAULT_OP_BLOCK_LIST


def fix_casts(graph):
    types = {x.name: x.type.tensor_type.elem_type for x in [*graph.input, *graph.output, *graph.value_info] if x.type.HasField('tensor_type')}
    for node in graph.node:
        for attr in node.attribute:
            if node.op_type == 'Cast' and attr.name == 'to' and attr.i == TensorProto.FLOAT and types.get(node.output[0]) == TensorProto.FLOAT16:
                attr.i = TensorProto.FLOAT16
            if attr.HasField('g'):
                fix_casts(attr.g)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('source', type=Path)
    p.add_argument('output', type=Path)
    a = p.parse_args()
    if a.output.exists():
        raise FileExistsError(a.output)
    model = convert_float_to_float16(onnx.load(a.source), keep_io_types=True, min_positive_val=5.960464477539063e-8, max_finite_val=65504., op_block_list=DEFAULT_OP_BLOCK_LIST + ['LayerNormalization', 'GlobalAveragePool'])
    key = next(x for x in model.metadata_props if x.key == 'COREML_CACHE_KEY')
    key.value = hashlib.sha256((key.value + ':fp16-v1').encode()).hexdigest()[:32]
    fix_casts(model.graph)
    key.value = hashlib.sha256((key.value + ':cast-v2').encode()).hexdigest()[:32]
    onnx.checker.check_model(model)
    onnx.save(model, a.output)


if __name__ == '__main__':
    main()
