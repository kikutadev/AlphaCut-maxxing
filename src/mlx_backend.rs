//! Native BEN3 selected-head inference, ported from MIT-licensed kikuta/ben3-mlx.
//! This module is deliberately independent of ONNX Runtime. NHWC weights are
//! loaded from the published ben3_layout=mlx-nhwc-v1 safetensors checkpoint.
use anyhow::{Context, Result, ensure};
use mlx_rs::{
    Array, Device, Dtype, fast, nn,
    ops::{self, indexing::TryIndexOp},
};
use std::{collections::HashMap, path::Path};

pub struct MlxBen3 {
    weights: HashMap<String, Array>,
    dtype: Dtype,
    cos: Array,
    sin: Array,
}

impl MlxBen3 {
    pub fn open(path: &Path) -> Result<Self> {
        let (mut weights, metadata) = Array::load_safetensors_with_metadata(path)?;
        ensure!(
            metadata.get("ben3_layout").map(String::as_str) == Some("mlx-nhwc-v1"),
            "Expected native BEN3 MLX checkpoint"
        );
        let dtype = match metadata.get("precision").map(String::as_str) {
            Some("fp32") => Dtype::Float32,
            Some("fp16") => Dtype::Float16,
            _ => anyhow::bail!("Unsupported checkpoint precision"),
        };
        ensure!(
            weights.len() == 355 && weights.values().all(|v| v.dtype() == dtype),
            "Unexpected BEN3 checkpoint tensors"
        );
        weights.retain(|k, _| {
            !k.starts_with("encoder.layer.11.")
                && !k.starts_with("encoder.norm.")
                && k != "encoder.embeddings.mask_token"
                && !k.starts_with("seg_head.scratch.refinenet4.resConfUnit1.")
        });
        let (cos, sin) = mlx_rs::with_device(Device::gpu(), || -> Result<_> {
            let mut c = Vec::with_capacity(4096 * 64);
            let mut s = Vec::with_capacity(4096 * 64);
            for y in 0..64 {
                for x in 0..64 {
                    for j in 0..64 {
                        let axis = if j % 32 < 16 { y } else { x };
                        let angle = 2.0f32
                            * std::f32::consts::PI
                            * ((axis as f32 + 0.5) / 32.0 - 1.0)
                            * 100.0f32.powf(-((j % 16) as f32) / 16.0);
                        c.push(angle.cos());
                        s.push(angle.sin());
                    }
                }
            }
            Ok((
                Array::from_slice(&c, &[4096, 64]).as_dtype(dtype)?,
                Array::from_slice(&s, &[4096, 64]).as_dtype(dtype)?,
            ))
        })?;
        Ok(Self {
            weights,
            dtype,
            cos,
            sin,
        })
    }
    fn w(&self, key: &str) -> Result<&Array> {
        self.weights
            .get(key)
            .with_context(|| format!("Missing BEN3 tensor {key}"))
    }
    fn bias(&self, x: Array, p: &str) -> Result<Array> {
        match self.weights.get(&format!("{p}.bias")) {
            Some(b) => Ok(x.add(b)?),
            None => Ok(x),
        }
    }
    fn linear(&self, x: &Array, p: &str) -> Result<Array> {
        self.bias(x.matmul(self.w(&format!("{p}.weight"))?.t())?, p)
    }
    fn conv(&self, x: &Array, p: &str, stride: i32, pad: i32) -> Result<Array> {
        self.bias(
            ops::conv2d(
                x,
                self.w(&format!("{p}.weight"))?,
                (stride, stride),
                (pad, pad),
                None,
                None,
            )?,
            p,
        )
    }
    fn deconv(&self, x: &Array, p: &str, stride: i32, pad: i32) -> Result<Array> {
        self.bias(
            ops::conv_transpose2d(
                x,
                self.w(&format!("{p}.weight"))?,
                (stride, stride),
                (pad, pad),
                None,
                None,
                None,
            )?,
            p,
        )
    }
    fn norm(&self, x: &Array, p: &str) -> Result<Array> {
        Ok(fast::layer_norm(
            x,
            self.w(&format!("{p}.weight"))?,
            self.w(&format!("{p}.bias"))?,
            1e-5,
        )?)
    }
    fn bn(&self, x: &Array, p: &str) -> Result<Array> {
        let eps = Array::from_f32(1e-5).as_dtype(self.dtype)?;
        let scale = self.w(&format!("{p}.running_var"))?.add(eps)?.rsqrt()?;
        let z = x
            .subtract(self.w(&format!("{p}.running_mean"))?)?
            .multiply(scale)?;
        Ok(z.multiply(self.w(&format!("{p}.weight"))?)?
            .add(self.w(&format!("{p}.bias"))?)?)
    }
    fn rotate(&self, x: &Array) -> Result<Array> {
        let p = x.try_index((.., .., ..5, ..))?;
        let t = x.try_index((.., .., 5.., ..))?;
        let rotated = ops::concatenate(
            &[
                t.try_index((.., .., .., 32..))?.negative()?,
                t.try_index((.., .., .., ..32))?,
            ],
            -1,
        )?;
        Ok(ops::concatenate(
            &[p, t.multiply(&self.cos)?.add(rotated.multiply(&self.sin)?)?],
            2,
        )?)
    }
    fn block(&self, x: &Array, i: i32) -> Result<Array> {
        let p = format!("encoder.layer.{i}");
        let n = self.norm(x, &format!("{p}.norm1"))?;
        let heads = |name: &str| -> Result<Array> {
            Ok(self
                .linear(&n, &format!("{p}.attention.{name}_proj"))?
                .reshape(&[1, 4101, 12, 64])?
                .transpose_axes(&[0, 2, 1, 3])?)
        };
        let q = self.rotate(&heads("q")?)?;
        let k = self.rotate(&heads("k")?)?;
        let v = heads("v")?;
        let z = fast::scaled_dot_product_attention(q, k, v, 0.125, None, None)?
            .transpose_axes(&[0, 2, 1, 3])?
            .reshape(&[1, 4101, 768])?;
        let x = x.add(
            self.linear(&z, &format!("{p}.attention.o_proj"))?
                .multiply(self.w(&format!("{p}.layer_scale1.lambda1"))?)?,
        )?;
        let n = self.norm(&x, &format!("{p}.norm2"))?;
        let z = nn::gelu(self.linear(&n, &format!("{p}.mlp.up_proj"))?)?;
        Ok(x.add(
            self.linear(&z, &format!("{p}.mlp.down_proj"))?
                .multiply(self.w(&format!("{p}.layer_scale2.lambda1"))?)?,
        )?)
    }
    fn residual(&self, x: &Array, p: &str) -> Result<Array> {
        let z = self.bn(
            &self.conv(&nn::relu(x)?, &format!("{p}.conv1"), 1, 1)?,
            &format!("{p}.bn1"),
        )?;
        let z = self.bn(
            &self.conv(&nn::relu(z)?, &format!("{p}.conv2"), 1, 1)?,
            &format!("{p}.bn2"),
        )?;
        Ok(x.add(z)?)
    }
    fn resize(&self, mut x: Array, h: i32, w: i32) -> Result<Array> {
        for (axis, dst) in [(1, h), (2, w)] {
            let src = x.shape()[axis as usize];
            if src == dst {
                continue;
            }
            let mut lo = Vec::with_capacity(dst as usize);
            let mut hi = lo.clone();
            let mut t = Vec::with_capacity(dst as usize);
            for i in 0..dst {
                let f =
                    ((i as f32 + 0.5) * src as f32 / dst as f32 - 0.5).clamp(0., (src - 1) as f32);
                let l = f.floor() as i32;
                lo.push(l);
                hi.push((l + 1).min(src - 1));
                t.push(f - l as f32);
            }
            let mut shape = [1; 4];
            shape[axis as usize] = dst;
            let a = x.take_axis(Array::from_slice(&lo, &[dst]), axis)?;
            let b = x.take_axis(Array::from_slice(&hi, &[dst]), axis)?;
            x = a.add(
                b.subtract(&a)?
                    .multiply(Array::from_slice(&t, &shape).as_dtype(self.dtype)?)?,
            )?;
        }
        Ok(x)
    }
    fn fuse(&self, mut x: Array, skip: Option<&Array>, i: i32, h: i32, w: i32) -> Result<Array> {
        let p = format!("seg_head.scratch.refinenet{i}");
        if let Some(skip) = skip {
            x = x.add(self.residual(skip, &format!("{p}.resConfUnit1"))?)?;
        }
        x = self.residual(&x, &format!("{p}.resConfUnit2"))?;
        self.conv(&self.resize(x, h, w)?, &format!("{p}.out_conv"), 1, 0)
    }
    pub fn predict_nchw(&self, pixels: &[f32]) -> Result<Vec<f32>> {
        ensure!(
            pixels.len() == 3 * 1024 * 1024,
            "Expected 1024px normalized NCHW input"
        );
        mlx_rs::with_device(Device::gpu(), || self.predict_inner(pixels))
    }
    fn predict_inner(&self, pixels: &[f32]) -> Result<Vec<f32>> {
        let x = Array::from_slice(pixels, &[1, 3, 1024, 1024])
            .transpose_axes(&[0, 2, 3, 1])?
            .as_dtype(self.dtype)?;
        let x = self
            .conv(&x, "encoder.embeddings.patch_embeddings", 16, 0)?
            .reshape(&[1, 4096, 768])?;
        let mut x = ops::concatenate(
            &[
                self.w("encoder.embeddings.cls_token")?,
                self.w("encoder.embeddings.register_tokens")?,
                &x,
            ],
            1,
        )?;
        let mut f = Vec::new();
        for i in 0..11 {
            x = self.block(&x, i)?;
            if [1, 4, 7, 10].contains(&i) {
                f.push(x.try_index((.., 5.., ..))?.reshape(&[1, 64, 64, 768])?);
            }
        }
        let mut skips = Vec::new();
        for (i, x) in f.iter().enumerate() {
            let x = self.conv(x, &format!("seg_head.projects.{i}"), 1, 0)?;
            let x = match i {
                0 => self.deconv(&x, "seg_head.resize_layers.0", 4, 0)?,
                1 => self.deconv(&x, "seg_head.resize_layers.1", 2, 0)?,
                2 => x,
                _ => self.conv(&x, "seg_head.resize_layers.3", 2, 1)?,
            };
            skips.push(self.conv(&x, &format!("seg_head.scratch.layer{}_rn", i + 1), 1, 1)?);
        }
        let x = self.fuse(skips[3].clone(), None, 4, 64, 64)?;
        let x = self.fuse(x, Some(&skips[2]), 3, 128, 128)?;
        let x = self.fuse(x, Some(&skips[1]), 2, 256, 256)?;
        let x = self.fuse(x, Some(&skips[0]), 1, 512, 512)?;
        let cls = x
            .as_dtype(Dtype::Float32)?
            .mean_axes(&[1, 2], false)?
            .as_dtype(self.dtype)?;
        let cls = nn::relu(self.linear(&cls, "seg_head.classifier_head.2")?)?;
        let cls = self.linear(&cls, "seg_head.classifier_head.4")?;
        let idx = ops::indexing::argmax(&cls, false)?.item_cast::<u32>();
        let p = "seg_head.mask_head";
        let z = self.conv(&x, &format!("{p}.output_conv1"), 1, 1)?;
        let z = nn::relu(self.deconv(&z, &format!("{p}.upsample_2x.0"), 2, 1)?)?;
        let z = nn::relu(self.conv(&z, &format!("{p}.upsample_2x.2"), 1, 1)?)?;
        let z = nn::relu(self.conv(&z, &format!("{p}.mask_heads.{idx}.0"), 1, 1)?)?;
        let z = ops::sigmoid(self.conv(&z, &format!("{p}.mask_heads.{idx}.2"), 1, 0)?)?
            .as_dtype(Dtype::Float32)?;
        z.eval()?;
        let values = z.as_slice::<f32>().to_vec();
        ensure!(
            values.len() == 1024 * 1024 && values.iter().all(|v| v.is_finite()),
            "Invalid MLX alpha"
        );
        Ok(values)
    }
    /// Temporary native parity entry point: identical Rust image preprocessing and composition.
    pub fn cut_image(&self, input: &Path, output: &Path) -> Result<()> {
        let (image, icc) = crate::imaging::load_image_with_icc(input)?;
        let pixels = crate::imaging::model_pixels(&image, 1024);
        let alpha = self.predict_nchw(&pixels)?;
        let rgba = crate::imaging::compose(image.into_rgba8(), &alpha, 1024, 0);
        crate::imaging::save_png(input, Some(output), &rgba, icc.as_deref())?;
        Ok(())
    }
}

type MlxRequest = (Vec<f32>, std::sync::mpsc::SyncSender<Result<Vec<f32>>>);

/// MLX array ownership is confined to one thread. The MCP service may call
/// Engine from different blocking threads, so no MLX Array crosses threads.
pub(crate) struct MlxWorker {
    requests: Option<std::sync::mpsc::Sender<MlxRequest>>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl MlxWorker {
    pub(crate) fn open(path: std::path::PathBuf) -> Result<Self> {
        use std::sync::mpsc;
        let (requests, rx) = mpsc::channel::<MlxRequest>();
        let (ready, initialized) = mpsc::sync_channel(0);
        let thread = std::thread::Builder::new()
            .name("ben3-mlx".into())
            .spawn(move || match MlxBen3::open(&path) {
                Ok(model) => {
                    if ready.send(Ok(())).is_err() {
                        return;
                    }
                    for (pixels, reply) in rx {
                        let _ = reply.send(model.predict_nchw(&pixels));
                    }
                    drop(model);
                    let _ = mlx_rs::memory::clear_cache();
                }
                Err(error) => {
                    let _ = ready.send(Err(error));
                }
            })?;
        let result = initialized
            .recv()
            .context("MLX worker terminated during initialization")?;
        if let Err(error) = result {
            let _ = thread.join();
            return Err(error);
        }
        Ok(Self {
            requests: Some(requests),
            thread: Some(thread),
        })
    }
    pub(crate) fn predict(&self, pixels: &[f32]) -> Result<Vec<f32>> {
        let (send, recv) = std::sync::mpsc::sync_channel(0);
        self.requests
            .as_ref()
            .context("MLX worker closed")?
            .send((pixels.to_vec(), send))
            .map_err(|_| anyhow::anyhow!("MLX worker terminated"))?;
        recv.recv()
            .context("MLX worker terminated during inference")?
    }
}
impl Drop for MlxWorker {
    fn drop(&mut self) {
        drop(self.requests.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
