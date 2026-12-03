"""Unit tests for the semantics-preserving Core ML RoPE rewrite."""
import unittest

import numpy as np
import onnx
from onnx import helper, TensorProto
from onnx.reference import ReferenceEvaluator

from optimize_coreml_onnx import rewrite_neg


class RewriteTests(unittest.TestCase):
    def model(self):
        nodes = []
        for i in range(22):
            nodes.append(helper.make_node('Neg', ['x'], [f'y{i}'], name=f'/encoder/layer.{i // 2}/attention/Neg{ i % 2}'))
        graph = helper.make_graph(nodes, 'rope', [helper.make_tensor_value_info('x', TensorProto.FLOAT, [5])], [helper.make_tensor_value_info(f'y{i}', TensorProto.FLOAT, [5]) for i in range(22)])
        return helper.make_model(graph, opset_imports=[helper.make_opsetid('', 20)])

    def test_equivalence(self):
        model = self.model()
        feed = {'x': np.array([-3., -0., 0., 0.5, 11.], np.float32)}
        expected = ReferenceEvaluator(model).run(None, feed)
        rewrite_neg(model.graph)
        onnx.checker.check_model(model)
        actual = ReferenceEvaluator(model).run(None, feed)
        for a, b in zip(expected, actual):
            np.testing.assert_array_equal(a.view(np.uint32), b.view(np.uint32))
        self.assertEqual(len(model.graph.initializer), 1)
        self.assertTrue(all(n.op_type == 'Mul' for n in model.graph.node))

    def test_reject_unexpected_neg(self):
        model = self.model()
        model.graph.node[0].name = '/other/Neg'
        with self.assertRaises(ValueError):
            rewrite_neg(model.graph)
        self.assertEqual(model.graph.node[0].op_type, 'Neg')

    def test_reject_duplicate_rewrite(self):
        model = self.model()
        rewrite_neg(model.graph)
        with self.assertRaises(ValueError):
            rewrite_neg(model.graph)


if __name__ == '__main__':
    unittest.main()
