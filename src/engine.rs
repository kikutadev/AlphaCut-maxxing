use std::{
    env,
    path::{Path, PathBuf},
    sync::Mutex,
};

use anyhow::{Context, Result, bail, ensure};
use clap::ValueEnum;
use image::GenericImageView;
use ort::{
    environment::Environment,
    session::{Session, builder::GraphOptimizationLevel},
    value::{TensorElementType, ValueType},
};
use serde::Serialize;

use crate::{
    Cutout, Job,
    imaging::{compose, load_image, model_pixels, save_png},
};

#[derive(Clone, Copy, Debug, Default, ValueEnum, PartialEq, Eq)]
pub enum Backend {
    #[default]
    Auto,
    Cpu,
    Gpu,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Device {
    Cpu,
    DirectML,
}

impl Device {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::DirectML => "GPU · DirectML",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    pub model: Option<PathBuf>,
    pub runtime: Option<PathBuf>,
    pub backend: Backend,
    pub adapter: Option<i32>,
    pub threads: Option<usize>,
    pub profile: Option<PathBuf>,
}

impl Config {
    pub fn model_path(&self) -> Result<PathBuf> {
        if let Some(path) = self
            .model
            .clone()
            .or_else(|| env::var_os("BEN3_MODEL").map(Into::into))
        {
            return Ok(path);
        }
        Ok(executable_dir()?.join("model").join("ben3-1024.onnx"))
    }
}

pub struct Engine {
    session: Session,
    size: u32,
    device: Device,
    fallback: Option<String>,
    config: Config,
}

impl Engine {
    pub fn open(config: Config) -> Result<Self> {
        let model = config.model_path()?;
        ensure!(
            model.is_file(),
            "BEN3 model is missing: {}. Select an exported BEN3 ONNX model or set BEN3_MODEL.",
            model.display()
        );
        let environment = environment(&config)?;
        let (session, device, fallback) = match config.backend {
            Backend::Cpu => (
                open_session(&environment, &model, &config, false)?,
                Device::Cpu,
                None,
            ),
            Backend::Gpu => (
                open_session(&environment, &model, &config, true)?,
                Device::DirectML,
                None,
            ),
            Backend::Auto => match open_session(&environment, &model, &config, true) {
                Ok(session) => (session, Device::DirectML, None),
                Err(error) => (
                    open_session(&environment, &model, &config, false)
                        .with_context(|| format!("GPU initialization failed: {error:#}"))?,
                    Device::Cpu,
                    Some(format!("GPU unavailable: {error:#}")),
                ),
            },
        };
        let size = model_size(&session)?;
        Ok(Self {
            session,
            size,
            device,
            fallback,
            config,
        })
    }

    pub fn cut(&mut self, job: &Job) -> Result<Cutout> {
        let input = std::path::absolute(&job.input)?;
        let original = load_image(&input)?;
        let (width, height) = original.dimensions();
        let pixels = model_pixels(&original, self.size);
        let alpha = match run(&mut self.session, &pixels, self.size) {
            Err(error)
                if self.device == Device::DirectML && self.config.backend == Backend::Auto =>
            {
                let mut cpu_config = self.config.clone();
                cpu_config.backend = Backend::Cpu;
                let mut cpu = Self::open(cpu_config)
                    .with_context(|| format!("GPU inference failed: {error:#}"))?;
                cpu.fallback = Some(format!("GPU inference failed: {error:#}"));
                *self = cpu;
                run(&mut self.session, &pixels, self.size)?
            }
            result => result?,
        };
        let rgba = compose(original.into_rgba8(), &alpha, self.size);
        let output = save_png(&input, job.output.as_deref(), &rgba)?;
        Ok(Cutout {
            input,
            output,
            width,
            height,
            device: self.device,
            fallback: self.fallback.clone(),
        })
    }

    pub fn finish_profile(&mut self) -> Result<Option<String>> {
        self.config
            .profile
            .as_ref()
            .map(|_| self.session.end_profiling())
            .transpose()
            .map_err(Into::into)
    }
}

fn executable_dir() -> Result<PathBuf> {
    env::current_exe()?
        .parent()
        .map(Path::to_path_buf)
        .context("Cannot find the executable folder")
}

fn environment(config: &Config) -> Result<Environment> {
    static ENVIRONMENT: Mutex<Option<(PathBuf, Environment)>> = Mutex::new(None);
    let runtime = config
        .runtime
        .clone()
        .or_else(|| env::var_os("BEN3_ORT").map(Into::into));
    let runtime = match runtime {
        Some(path) => path,
        None => {
            #[cfg(windows)]
            let name = "onnxruntime.dll";
            #[cfg(target_os = "macos")]
            let name = "libonnxruntime.dylib";
            #[cfg(all(not(windows), not(target_os = "macos")))]
            let name = "libonnxruntime.so";
            executable_dir()?.join(name)
        }
    };
    let runtime = std::path::absolute(runtime)?;
    let mut slot = ENVIRONMENT
        .lock()
        .map_err(|_| anyhow::anyhow!("ONNX Runtime lock failed"))?;
    if let Some((active, environment)) = &*slot {
        ensure!(
            active == &runtime,
            "ONNX Runtime is already loaded from {}",
            active.display()
        );
        return Ok(environment.clone());
    }
    ensure!(
        runtime.is_file(),
        "ONNX Runtime library is missing: {}. Use the runtime bundled with BEN3 Cutout or set BEN3_ORT.",
        runtime.display()
    );
    let environment = ort::init_from(&runtime)
        .with_context(|| format!("Failed to load ONNX Runtime from {}", runtime.display()))?;
    let environment = environment
        .with_name("BEN3 Cutout")
        .with_telemetry(false)
        .build()?;
    *slot = Some((runtime, environment.clone()));
    Ok(environment)
}

fn open_session(
    environment: &Environment,
    model: &Path,
    config: &Config,
    gpu: bool,
) -> Result<Session> {
    let mut builder = Session::builder(environment)?
        .with_optimization_level(if gpu {
            GraphOptimizationLevel::Level1
        } else {
            GraphOptimizationLevel::All
        })
        .map_err(ort::Error::<()>::from)?;
    if let Some(threads) = config.threads {
        builder = builder
            .with_intra_threads(threads)
            .map_err(ort::Error::<()>::from)?;
    }
    if let Some(path) = &config.profile {
        builder = builder
            .with_profiling(path)
            .map_err(ort::Error::<()>::from)?;
    }
    if gpu {
        #[cfg(windows)]
        {
            let mut provider = ort::ep::DirectML::default();
            provider = if let Some(adapter) = config.adapter {
                provider.with_device_id(adapter)
            } else {
                provider.with_performance_preference(
                    ort::ep::directml::PerformancePreference::HighPerformance,
                )
            };
            builder = builder
                .with_memory_pattern(false)
                .map_err(ort::Error::<()>::from)?
                .with_execution_providers([provider.build().error_on_failure()])
                .map_err(ort::Error::<()>::from)?;
        }
        #[cfg(not(windows))]
        bail!("DirectML requires Windows");
    }
    builder
        .commit_from_file(model)
        .with_context(|| format!("Failed to open {}", model.display()))
}

fn model_size(session: &Session) -> Result<u32> {
    let ([input], [output]) = (session.inputs(), session.outputs()) else {
        bail!("Expected the BEN3 Cutout ONNX graph with one input and one output");
    };
    let ValueType::Tensor {
        ty: TensorElementType::Float32,
        shape,
        ..
    } = input.dtype()
    else {
        bail!("Expected FP32 BEN3 input");
    };
    let [1, 3, h, w] = &shape[..] else {
        bail!("Expected NCHW BEN3 input with batch size 1");
    };
    ensure!(
        input.name() == "pixels" && h == w && matches!(*h, 512 | 768 | 1024),
        "Unsupported BEN3 input dimensions"
    );
    ensure!(output.name() == "alpha", "Expected the BEN3 alpha output");
    let ValueType::Tensor {
        ty: TensorElementType::Float32,
        shape,
        ..
    } = output.dtype()
    else {
        bail!("Expected FP32 BEN3 alpha output");
    };
    ensure!(
        shape[..] == [1, 1, *h, *w],
        "Unexpected BEN3 alpha dimensions"
    );
    Ok(*h as u32)
}

fn run(session: &mut Session, pixels: &[f32], size: u32) -> Result<Vec<f32>> {
    let size = size as usize;
    let input = ort::value::TensorRef::from_array_view(([1, 3, size, size], pixels))?;
    let outputs = session.run(ort::inputs!["pixels" => input])?;
    let (_, values) = outputs["alpha"].try_extract_tensor::<f32>()?;
    ensure!(
        values.iter().all(|value| value.is_finite()),
        "BEN3 produced a non-finite alpha value"
    );
    Ok(values.to_vec())
}
