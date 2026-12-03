//! Experimental direct Core ML backend, using the existing Rust image pipeline.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
use alphacut_maxxing::Device;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[allow(dead_code)]
#[path = "../src/imaging.rs"]
mod imaging;

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod mac {
    use super::imaging;
    use anyhow::{Context, Result, ensure};
    use block2::RcBlock;
    use objc2::{
        AnyThread,
        rc::{Retained, autoreleasepool},
        runtime::{AnyObject, ProtocolObject},
    };
    use objc2_core_ml::{
        MLComputeUnits, MLDictionaryFeatureProvider, MLFeatureProvider, MLFeatureValue, MLModel,
        MLModelConfiguration, MLMultiArray, MLMultiArrayDataType, MLOptimizationHints,
        MLSpecializationStrategy,
    };
    use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, NSURL};
    use std::{
        cell::{Cell, RefCell},
        ffi::c_void,
        path::{Path, PathBuf},
        ptr::NonNull,
        time::Instant,
    };

    fn shape(array: &NSArray<NSNumber>) -> Vec<isize> {
        (0..array.count())
            .map(|i| array.objectAtIndex(i).integerValue())
            .collect()
    }

    pub struct NativeCoreMl {
        model: Retained<MLModel>,
    }
    impl NativeCoreMl {
        pub fn open(path: &Path, fast: bool) -> Result<Self> {
            ensure!(
                objc2::available!(macos = 15.0),
                "native Core ML requires macOS 15 or later"
            );
            let path = std::path::absolute(path)?;
            ensure!(
                path.is_dir() && path.extension().is_some_and(|e| e == "mlmodelc"),
                "expected compiled .mlmodelc directory"
            );
            let url = NSURL::fileURLWithPath(&NSString::from_str(
                path.to_str().context("non-UTF8 model path")?,
            ));
            // Core ML owns the configuration and the model; errors are converted into Rust text.
            let model = unsafe {
                let config = MLModelConfiguration::new();
                config.setComputeUnits(MLComputeUnits::All);
                if fast {
                    let hints = MLOptimizationHints::new();
                    hints.setSpecializationStrategy(MLSpecializationStrategy::FastPrediction);
                    config.setOptimizationHints(&hints);
                }
                MLModel::modelWithContentsOfURL_configuration_error(&url, &config)
                    .map_err(|e| anyhow::anyhow!("Core ML load: {e}"))?
            };
            Ok(Self { model })
        }
        pub fn predict(&self, pixels: &[f32]) -> Result<Vec<f32>> {
            ensure!(pixels.len() == 3 * 1024 * 1024, "invalid NCHW input length");
            autoreleasepool(|_| {
                let dims = NSArray::from_retained_slice(
                    &[1, 3, 1024, 1024].map(NSNumber::numberWithInteger),
                );
                // Allocate an owned MLMultiArray. The callback is synchronous and its pointer is
                // only used inside the callback, after validating size, layout and alignment.
                let input = unsafe {
                    MLMultiArray::initWithShape_dataType_error(
                        MLMultiArray::alloc(),
                        &dims,
                        MLMultiArrayDataType::Float32,
                    )
                    .map_err(|e| anyhow::anyhow!("Core ML input: {e}"))?
                };
                let copied = Cell::new(false);
                let write = RcBlock::new(
                    |ptr: NonNull<c_void>, len: isize, strides: NonNull<NSArray<NSNumber>>| {
                        let strides = unsafe { shape(strides.as_ref()) };
                        if strides == [3 * 1024 * 1024, 1024 * 1024, 1024, 1]
                            && len >= (pixels.len() * 4) as isize
                            && ptr.as_ptr().cast::<f32>().is_aligned()
                        {
                            unsafe {
                                std::ptr::copy_nonoverlapping(
                                    pixels.as_ptr(),
                                    ptr.as_ptr().cast::<f32>(),
                                    pixels.len(),
                                )
                            };
                            copied.set(true);
                        }
                    },
                );
                unsafe { input.getMutableBytesWithHandler(&write) };
                ensure!(copied.get(), "unsupported Core ML input strides");
                let key = NSString::from_str("pixels");
                let feature = unsafe { MLFeatureValue::featureValueWithMultiArray(&input) };
                let value: &AnyObject = &feature;
                let dict = NSDictionary::from_slices(&[&*key], &[value]);
                let provider = unsafe {
                    MLDictionaryFeatureProvider::initWithDictionary_error(
                        MLDictionaryFeatureProvider::alloc(),
                        &dict,
                    )
                    .map_err(|e| anyhow::anyhow!("Core ML feature input: {e}"))?
                };
                let result = unsafe {
                    self.model
                        .predictionFromFeatures_error(ProtocolObject::from_ref(&*provider))
                        .map_err(|e| anyhow::anyhow!("Core ML prediction: {e}"))?
                };
                let output = unsafe {
                    result
                        .featureValueForName(&NSString::from_str("alpha"))
                        .context("missing alpha output")?
                        .multiArrayValue()
                        .context("alpha is not a multiarray")?
                };
                let dims = unsafe { shape(&output.shape()) };
                ensure!(
                    dims == [1, 1, 1024, 1024]
                        && unsafe { output.dataType() } == MLMultiArrayDataType::Float32,
                    "invalid alpha shape/type"
                );
                let strides = unsafe { shape(&output.strides()) };
                ensure!(
                    strides.len() == 4 && strides[2] > 0 && strides[3] > 0,
                    "invalid alpha strides"
                );
                let data = RefCell::new(None);
                let read = RcBlock::new(|ptr: NonNull<c_void>, len: isize| {
                    let Some(last) = 1023usize.checked_mul(strides[2] as usize).and_then(|x| {
                        1023usize
                            .checked_mul(strides[3] as usize)
                            .and_then(|y| x.checked_add(y))
                    }) else {
                        return;
                    };
                    if len < 0
                        || last >= len as usize / 4
                        || !ptr.as_ptr().cast::<f32>().is_aligned()
                    {
                        return;
                    }
                    let src = unsafe {
                        std::slice::from_raw_parts(ptr.as_ptr().cast::<f32>(), len as usize / 4)
                    };
                    let mut alpha = Vec::with_capacity(1024 * 1024);
                    for y in 0..1024 {
                        for x in 0..1024 {
                            alpha.push(src[y * strides[2] as usize + x * strides[3] as usize]);
                        }
                    }
                    *data.borrow_mut() = Some(alpha);
                });
                unsafe { output.getBytesWithHandler(&read) };
                drop(read);
                let alpha = data.into_inner().context("could not copy alpha output")?;
                ensure!(
                    alpha.iter().all(|x| x.is_finite()),
                    "nonfinite Core ML output"
                );
                Ok(alpha)
            })
        }
    }
    pub fn run() -> Result<()> {
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        ensure!(
            args.len() >= 4 && args.len() % 2 == 0,
            "usage: native_coreml_cut MODEL.mlmodelc fast|default INPUT OUTPUT [INPUT OUTPUT ...]"
        );
        let fast = match args[1].to_str() {
            Some("fast") => true,
            Some("default") => false,
            _ => anyhow::bail!("invalid specialization"),
        };
        let started = Instant::now();
        let model = NativeCoreMl::open(Path::new(&args[0]), fast)?;
        eprintln!("load_ms={}", started.elapsed().as_millis());
        for pair in args[2..].as_chunks::<2>().0 {
            let t = Instant::now();
            let input = PathBuf::from(&pair[0]);
            let output = PathBuf::from(&pair[1]);
            let (image, icc) = imaging::load_image_with_icc(&input)?;
            let pixels = imaging::model_pixels(&image, 1024);
            let alpha = model.predict(&pixels)?;
            let rgba = imaging::compose(image.into_rgba8(), &alpha, 1024, 0);
            imaging::save_png(&input, Some(&output), &rgba, icc.as_deref())?;
            println!("{} ms", t.elapsed().as_millis());
        }
        Ok(())
    }
}
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn main() -> anyhow::Result<()> {
    mac::run()
}
#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
fn main() {
    eprintln!("native Core ML research requires Apple Silicon macOS");
    std::process::exit(1);
}
