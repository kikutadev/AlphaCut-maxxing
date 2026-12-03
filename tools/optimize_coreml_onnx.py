#!/usr/bin/env python3
"""Experimental exact BEN3 ONNX rewrites for the Core ML execution provider."""
import argparse
import hashlib
from pathlib import Path
import numpy as np
import onnx
from onnx import helper, numpy_helper


def rewrite_neg(graph):
    # RoPE uses negation on the second half of Q and K. Core ML EP rejects Neg
    # in this graph, while it accepts Mul with a scalar constant.
    nodes = [n for n in graph.node if n.op_type == 'Neg']
    if len(nodes) != 22:
        raise ValueError(f'Expected 22 RoPE Neg nodes, got {len(nodes)}')
    if not all('/attention/' in n.name and len(n.input) == len(n.output) == 1 for n in nodes):
        raise ValueError('Unexpected Neg outside BEN3 attention')
    key = 'coreml_opt/negative_one'
    if any(t.name == key for t in graph.initializer):
        raise ValueError('RoPE rewrite already applied')
    graph.initializer.append(numpy_helper.from_array(np.array(-1, dtype=np.float32), key))
    for node in nodes:
        node.op_type = 'Mul'
        node.input.append(key)


def static_head(graph):
    # Restore constant weights, avoiding two dynamic Conv CPU kernels. Stack
    # the three independent spatial heads in one Conv and use a grouped 1x1
    # convolution so each pointwise head sees only its own 32 channels.
    initializers = {x.name: numpy_helper.to_array(x) for x in graph.initializer if x.name.startswith('ben3/')}
    sw, sb, pw, pb = (initializers['ben3/'+k+'_bank'] for k in ('spatial_weight', 'spatial_bias', 'pointwise_weight', 'pointwise_bias'))
    if (sw.shape, sb.shape, pw.shape, pb.shape) != ((3,32,64,3,3),(3,32),(3,1,32,1,1),(3,1)):
        raise ValueError('Unexpected selected-head weights')
    spatial, pointwise = (next(n for n in graph.node if n.output[0] == name) for name in ('ben3/spatial','ben3/logits'))
    score = next(n for n in graph.node if n.op_type == 'ArgMax')
    assert spatial.op_type == pointwise.op_type == 'Conv'
    assert list(spatial.input[1:]) == ['ben3/spatial_weight','ben3/spatial_bias']
    assert list(pointwise.input[1:]) == ['ben3/pointwise_weight','ben3/pointwise_bias']
    feature = spatial.input[0]
    keep = [n for n in graph.node if not any(o.startswith('ben3/') or o == 'alpha' for o in n.output)]
    weights = [x for x in graph.initializer if not x.name.startswith('ben3/')]
    prefix = 'coreml_opt/'
    for name, arr in [('sw',sw.reshape(96,64,3,3)),('sb',sb.reshape(96)),('pw',pw.reshape(3,32,1,1)),('pb',pb.reshape(3))]:
        weights.append(numpy_helper.from_array(arr,prefix+name))
    nodes = [helper.make_node('Conv',[feature,prefix+'sw',prefix+'sb'],[prefix+'spatial'],name=prefix+'spatial',kernel_shape=[3,3],pads=[1,1,1,1]),helper.make_node('Relu',[prefix+'spatial'],[prefix+'relu'],name=prefix+'relu'),helper.make_node('Conv',[prefix+'relu',prefix+'pw',prefix+'pb'],[prefix+'logits'],name=prefix+'logits',kernel_shape=[1,1],pads=[0,0,0,0],group=3),helper.make_node('Gather',[prefix+'logits',score.output[0]],[prefix+'selected'],name=prefix+'selected',axis=1),helper.make_node('Sigmoid',[prefix+'selected'],['alpha'],name=prefix+'alpha')]
    del graph.node[:]; graph.node.extend(keep+nodes)
    del graph.initializer[:]; graph.initializer.extend(weights)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('source',type=Path); p.add_argument('output',type=Path); p.add_argument('--neg',action='store_true'); p.add_argument('--static-head',action='store_true'); a=p.parse_args()
    if a.output.exists(): raise FileExistsError(a.output)
    if not (a.neg or a.static_head): p.error('Choose a rewrite')
    model=onnx.load(a.source)
    if a.neg: rewrite_neg(model.graph)
    if a.static_head: static_head(model.graph)
    old=next((x for x in model.metadata_props if x.key=='COREML_CACHE_KEY'),None)
    if old is None: raise ValueError('Expected original cache key')
    old.value=hashlib.sha256(f'{old.value}:coreml-opt-v{2 if a.static_head else 1}:{a.neg}:{a.static_head}'.encode()).hexdigest()[:32]
    onnx.checker.check_model(model)
    onnx.save(model,a.output)
    print(a.output,old.value,len(model.graph.node))

if __name__=='__main__': main()
