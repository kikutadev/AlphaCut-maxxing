use std::{
    ffi::OsString,
    fs::File,
    io::{BufReader, BufWriter, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use image::{
    DynamicImage, ImageDecoder, ImageEncoder, ImageReader, RgbaImage,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use serde::{Deserialize, Serialize};

use crate::Device;

pub const SUPPORTED_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"];

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub input: PathBuf,
    pub output: Option<PathBuf>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Cutout {
    pub input: PathBuf,
    pub output: PathBuf,
    pub width: u32,
    pub height: u32,
    pub device: Device,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
}

pub fn load_image(path: &Path) -> Result<DynamicImage> {
    ensure!(path.is_file(), "Image file is missing: {}", path.display());
    let file = File::open(path).with_context(|| format!("Cannot open {}", path.display()))?;
    let mut reader = ImageReader::new(BufReader::new(file)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    reader.limits(limits);
    let mut decoder = reader
        .into_decoder()
        .with_context(|| format!("Unsupported image: {}", path.display()))?;
    let (width, height) = decoder.dimensions();
    ensure!(
        u64::from(width) * u64::from(height) <= 50_000_000,
        "Image exceeds 50 megapixels"
    );
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

pub(crate) fn model_pixels(image: &DynamicImage, size: u32) -> Vec<f32> {
    let rgb = image.to_rgb8();
    let (width, height) = (rgb.width() as usize, rgb.height() as usize);
    let size = size as usize;
    let plane = size * size;
    let mut normalized = vec![0.0; 3 * plane];
    let x_taps = lanczos4(width, size);
    let y_taps = lanczos4(height, size);
    // Destination rows use monotonically increasing source rows and need at most eight at a time.
    let mut cached_rows = vec![vec![[0.0; 3]; size]; 8];
    let mut row_numbers = [None; 8];
    let pixels = rgb.as_raw();
    for (y, vertical) in y_taps.iter().enumerate() {
        for &(sy, _) in vertical {
            let slot = sy % 8;
            if row_numbers[slot] == Some(sy) {
                continue;
            }
            let row = &pixels[sy * width * 3..(sy + 1) * width * 3];
            for (dest, horizontal) in cached_rows[slot].iter_mut().zip(&x_taps) {
                *dest = [0.0; 3];
                for &(sx, weight) in horizontal {
                    for c in 0..3 {
                        dest[c] += f32::from(row[3 * sx + c]) * weight;
                    }
                }
            }
            row_numbers[slot] = Some(sy);
        }
        for x in 0..size {
            let mut pixel = [0.0; 3];
            for &(sy, weight) in vertical {
                let rgb = &cached_rows[sy % 8][x];
                for c in 0..3 {
                    pixel[c] += rgb[c] * weight;
                }
            }
            for c in 0..3 {
                let value = pixel[c].round_ties_even().clamp(0.0, 255.0) / 255.0;
                normalized[c * plane + y * size + x] = (value - MEAN[c]) / STD[c];
            }
        }
    }
    normalized
}

fn lanczos4(source: usize, target: usize) -> Vec<[(usize, f32); 8]> {
    (0..target)
        .map(|position| {
            let center = (position as f64 + 0.5) * source as f64 / target as f64 - 0.5;
            let start = center.floor() as isize - 3;
            let mut weights = [0.0; 8];
            for (i, weight) in weights.iter_mut().enumerate() {
                let distance = center - (start + i as isize) as f64;
                *weight = sinc(distance) * sinc(distance / 4.0);
            }
            let total: f64 = weights.iter().sum();
            std::array::from_fn(|i| {
                let pixel = (start + i as isize).clamp(0, source as isize - 1) as usize;
                (pixel, (weights[i] / total) as f32)
            })
        })
        .collect()
}

fn sinc(value: f64) -> f64 {
    if value == 0.0 {
        1.0
    } else {
        let angle = value * std::f64::consts::PI;
        angle.sin() / angle
    }
}

pub(crate) fn compose(mut output: RgbaImage, alpha: &[f32], size: u32) -> RgbaImage {
    let (width, height) = output.dimensions();
    let (horizontal, vertical) = (bilinear(width, size), bilinear(height, size));
    let size = size as usize;
    for (y, row) in output.rows_mut().enumerate() {
        let (y0, y1, fy) = vertical[y];
        for (pixel, &(x0, x1, fx)) in row.zip(&horizontal) {
            let top = alpha[y0 * size + x0] * (1.0 - fx) + alpha[y0 * size + x1] * fx;
            let bottom = alpha[y1 * size + x0] * (1.0 - fx) + alpha[y1 * size + x1] * fx;
            let mask = (top * (1.0 - fy) + bottom * fy).clamp(0.0, 1.0);
            pixel[3] = (f32::from(pixel[3]) * mask).round() as u8;
        }
    }
    output
}

fn bilinear(target: u32, source: u32) -> Vec<(usize, usize, f32)> {
    let scale = source as f32 / target as f32;
    (0..target)
        .map(|pixel| {
            let coord = ((pixel as f32 + 0.5) * scale - 0.5).clamp(0.0, (source - 1) as f32);
            let low = coord.floor() as usize;
            (low, (low + 1).min(source as usize - 1), coord - low as f32)
        })
        .collect()
}

pub(crate) fn save_png(input: &Path, output: Option<&Path>, image: &RgbaImage) -> Result<PathBuf> {
    let output = output.map(std::path::absolute).transpose()?;
    if let Some(path) = &output {
        ensure!(
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png")),
            "The output path must end in .png"
        );
        ensure!(!path.exists(), "Output already exists: {}", path.display());
    }
    let parent = output
        .as_deref()
        .unwrap_or(input)
        .parent()
        .context("No output folder")?;
    ensure!(
        parent.is_dir(),
        "Output folder is missing: {}",
        parent.display()
    );
    let mut temp = tempfile::Builder::new()
        .prefix(".ben3-")
        .suffix(".tmp")
        .tempfile_in(parent)?;
    {
        let mut writer = BufWriter::new(temp.as_file_mut());
        PngEncoder::new_with_quality(&mut writer, CompressionType::Fast, FilterType::Adaptive)
            .write_image(
                image.as_raw(),
                image.width(),
                image.height(),
                image::ExtendedColorType::Rgba8,
            )?;
        writer.flush()?;
    }

    if let Some(path) = output {
        temp.persist_noclobber(&path)
            .with_context(|| format!("Cannot create {}", path.display()))?;
        return Ok(path);
    }
    let stem = input.file_stem().context("No input file name")?;
    for count in 1.. {
        let mut name = OsString::from(stem);
        name.push("_cutout");
        if count > 1 {
            name.push(format!(" ({count})"));
        }
        name.push(".png");
        let path = parent.join(name);
        match temp.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                temp = error.file
            }
            Err(error) => {
                return Err(error).with_context(|| format!("Cannot create {}", path.display()));
            }
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_alpha_preserves_transparency_and_rgb() {
        let image = RgbaImage::from_pixel(2, 1, image::Rgba([15, 75, 152, 128]));
        let output = compose(image, &[0.25, 0.75, 0.25, 0.75], 2);
        assert_eq!(output.as_raw(), &[15, 75, 152, 32, 15, 75, 152, 96]);
    }

    #[test]
    fn png_outputs_never_replace_existing_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("photo.png");
        let image = RgbaImage::new(1, 1);
        let first = save_png(&input, None, &image)?;
        let second = save_png(&input, None, &image)?;
        assert_ne!(first, second);
        assert_eq!(second.file_name().unwrap(), "photo_cutout (2).png");
        assert!(save_png(&input, Some(&first), &image).is_err());
        assert!(first.is_file());
        Ok(())
    }
}
