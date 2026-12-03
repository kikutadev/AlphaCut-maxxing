#!/usr/bin/env python3
"""Experimental native Core ML BEN3 conversion with explicit SDPA and fixed RoPE."""

import argparse
import sys
from pathlib import Path

import numpy as np
import torch
import torch.nn.functional as F
from safetensors.torch import load_file
from torch import nn


class ConditionalHeads(nn.Module):
    def __init__(self, heads):
        super().__init__()
        self.head0, self.head1, self.head2 = heads[0], heads[1], heads[2]

    def forward(self, features: torch.Tensor, index: torch.Tensor) -> torch.Tensor:
        if index == 0:
            return self.head0(features)
        elif index == 1:
            return self.head1(features)
        else:
            return self.head2(features)


class NativeBEN3(nn.Module):
    def __init__(self, model, size, heads="all"):
        super().__init__()
        self.model = model
        self.size = size
        self.selected = heads == "conditional"
        if self.selected:
            self.selector = torch.jit.script(
                ConditionalHeads(model.seg_head.mask_head.mask_heads).eval()
            )
        with torch.no_grad():
            cos, sin = model.encoder.rope_embeddings(torch.zeros(1, 3, size, size))
        self.register_buffer("cos", cos)
        self.register_buffer("sin", sin)

    def rotate(self, x):
        prefix, patch = x[:, :, :5], x[:, :, 5:]
        a, b = patch.chunk(2, dim=-1)
        return torch.cat(
            (prefix, patch * self.cos + torch.cat((-b, a), dim=-1) * self.sin), dim=2
        )

    def forward(self, pixels):
        x = self.model.encoder.embeddings(pixels)
        features = []
        for i, layer in enumerate(self.model.encoder.model.layer[:11]):
            a = layer.attention
            h = layer.norm1(x)
            q, k, v = (
                p(h).reshape(1, -1, 12, 64).transpose(1, 2)
                for p in (a.q_proj, a.k_proj, a.v_proj)
            )
            q, k = self.rotate(q), self.rotate(k)
            y = (
                F.scaled_dot_product_attention(q, k, v, dropout_p=0.0)
                .transpose(1, 2)
                .reshape(1, -1, 768)
            )
            x = x + layer.layer_scale1(a.o_proj(y))
            x = x + layer.layer_scale2(layer.mlp(layer.norm2(x)))
            if i in (1, 4, 7, 10):
                features.append((x[:, 5:],))
        if not self.selected:
            logits, scores = self.model.seg_head(
                features, self.size // 16, self.size // 16
            )
            return logits.index_select(1, scores.argmax(dim=1)).sigmoid()
        h = self.model.seg_head
        f = h.process_encoder_features(features, self.size // 16, self.size // 16)
        a, b, c, d = (
            getattr(h.scratch, f"layer{i + 1}_rn")(v) for i, v in enumerate(f)
        )
        x = h.scratch.refinenet4(d, size=c.shape[2:])
        x = h.scratch.refinenet3(x, c, size=b.shape[2:])
        x = h.scratch.refinenet2(x, b, size=a.shape[2:])
        x = h.scratch.refinenet1(x, a)
        index = h.classifier_head(x).argmax(dim=1)[0]
        head = h.mask_head
        feature = F.interpolate(
            head.upsample_2x(head.output_conv1(x)),
            size=(self.size, self.size),
            mode="bilinear",
            align_corners=False,
            antialias=False,
        )
        return self.selector(feature, index).sigmoid()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--upstream", type=Path, required=True)
    p.add_argument("--weights", type=Path, required=True)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--precision", choices=["fp16", "fp32", "mixed"], default="fp32")
    p.add_argument("--size", type=int, default=1024, choices=(512, 768, 1024))
    p.add_argument("--heads", choices=["all", "conditional"], default="all")
    a = p.parse_args()
    if a.output.exists():
        raise FileExistsError(a.output)
    import coremltools as ct

    sys.path.insert(0, str(a.upstream.resolve() / "src"))
    from ben3.model import DPTSegmentation

    torch.set_num_threads(8)
    model = DPTSegmentation().eval()
    weights = {
        k.replace("encoder.layer.", "encoder.model.layer."): v
        for k, v in load_file(str(a.weights)).items()
    }
    model.load_state_dict(weights, strict=True)
    del weights
    net = NativeBEN3(model, a.size, a.heads).eval()
    x = torch.zeros(1, 3, a.size, a.size)
    with torch.inference_mode():
        print("trace", flush=True)
        traced = torch.jit.trace(net, x, check_trace=False)
        print("convert", flush=True)
        if a.precision == "mixed":
            # Residual activations reach ~4000, so keep normalization and attention
            # (and the classifier's decision) in FP32 rather than blanket casting.
            precision = ct.transform.FP16ComputePrecision(
                op_selector=lambda op: (
                    op.op_type
                    not in {
                        "layer_norm",
                        "scaled_dot_product_attention",
                        "reduce_mean",
                        "reduce_argmax",
                        "sigmoid",
                        "softmax",
                    }
                    and "classifier_head" not in op.name
                )
            )
        else:
            precision = (
                ct.precision.FLOAT32 if a.precision == "fp32" else ct.precision.FLOAT16
            )
        converted = ct.convert(
            traced,
            inputs=[ct.TensorType(name="pixels", shape=x.shape, dtype=np.float32)],
            outputs=[ct.TensorType(name="alpha", dtype=np.float32)],
            convert_to="mlprogram",
            minimum_deployment_target=ct.target.macOS15,
            compute_precision=precision,
            skip_model_load=True,
        )
        converted.save(str(a.output))
        print("saved", a.output, flush=True)


if __name__ == "__main__":
    main()
