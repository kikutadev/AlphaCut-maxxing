mod engine;
mod imaging;
pub mod menu;
mod model_download;
pub mod settings;

pub use engine::{
    Backend, Config, CutOptions, Device, DoctorReport, Engine, diagnose, strip_windows_verbatim,
};
pub use imaging::{
    BrushStroke, Cutout, Job, MAX_STRENGTH, MIN_STRENGTH, ObjectPickMode, SUPPORTED_EXTENSIONS,
    adjust_mask, apply_brush_stroke, load_image, pick_object_in_mask, quantize_mask_u16,
    recompose_and_save_png, sample_mask_for_dimensions, sample_mask_u16_for_dimensions,
};
pub use model_download::{
    DEFAULT_MODEL_BYTES, DEFAULT_MODEL_SHA256, DEFAULT_MODEL_URL, DownloadOptions, DownloadPhase,
    DownloadProgress, default_download_model_path, download_default_model,
    download_default_model_with_options, has_custom_model_override, sha256_file_hex,
    verify_expected_model_file,
};

#[cfg(all(feature = "mlx", target_os = "macos", target_arch = "aarch64"))]
pub mod mlx_backend;
