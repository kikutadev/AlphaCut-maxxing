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

/// Lowest supported cutout strength: the softest possible edge blending.
pub const MIN_STRENGTH: i8 = -100;

/// Highest supported cutout strength: the hardest, most aggressive edge cut.
pub const MAX_STRENGTH: i8 = 100;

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
    pub elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
}

pub fn load_image(path: &Path) -> Result<DynamicImage> {
    load_image_with_icc(path).map(|(image, _)| image)
}

pub(crate) fn load_image_with_icc(path: &Path) -> Result<(DynamicImage, Option<Vec<u8>>)> {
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
    ensure!(width > 0 && height > 0, "Image has zero dimensions");
    ensure!(
        u64::from(width) * u64::from(height) <= 50_000_000,
        "Image exceeds 50 megapixels"
    );
    let orientation = decoder.orientation()?;
    let icc = decoder
        .icc_profile()
        .ok()
        .flatten()
        .filter(|profile| !profile.is_empty());
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok((image, icc))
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

pub(crate) fn flip_nchw_horizontal(pixels: &[f32], size: usize) -> Vec<f32> {
    debug_assert_eq!(pixels.len(), 3 * size * size);
    let plane = size * size;
    let mut flipped = vec![0.0; pixels.len()];
    for (source, target) in pixels
        .chunks_exact(plane)
        .zip(flipped.chunks_exact_mut(plane))
    {
        for (row, target_row) in source.chunks_exact(size).zip(target.chunks_exact_mut(size)) {
            for (index, value) in row.iter().rev().enumerate() {
                target_row[index] = *value;
            }
        }
    }
    flipped
}

pub(crate) fn average_flipped_alpha(primary: &[f32], flipped: &[f32], size: usize) -> Vec<f32> {
    debug_assert_eq!(primary.len(), size * size);
    debug_assert_eq!(flipped.len(), size * size);
    primary
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let x = index % size;
            let y = index / size;
            0.5 * (value + flipped[y * size + (size - 1 - x)])
        })
        .collect()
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

/// Re-maps a raw mask into the composited alpha according to the cutout strength:
/// `0` keeps it unchanged, positive values raise contrast for crisper edges, and
/// negative values lower it for a softer blend.
pub fn adjust_mask(mask: f32, strength: i8) -> f32 {
    let mask = mask.clamp(0.0, 1.0);
    let s = strength.clamp(MIN_STRENGTH, MAX_STRENGTH);
    if s == 0 {
        return mask;
    }
    if s > 0 {
        let t = f32::from(s) / 100.0;
        let low = 0.55 * t;
        let gamma = 1.0 + 1.5 * t;
        ((mask - low) / (1.0 - low)).clamp(0.0, 1.0).powf(gamma)
    } else {
        let t = f32::from(-s) / 100.0;
        let high = 1.0 - 0.55 * t;
        let gamma = 1.0 / (1.0 + 1.5 * t);
        (mask / high).clamp(0.0, 1.0).powf(gamma)
    }
}

pub(crate) fn compose(mut output: RgbaImage, alpha: &[f32], size: u32, strength: i8) -> RgbaImage {
    let (width, height) = output.dimensions();
    let (horizontal, vertical) = (bilinear(width, size), bilinear(height, size));
    let size = size as usize;
    for (y, row) in output.rows_mut().enumerate() {
        let (y0, y1, fy) = vertical[y];
        for (pixel, &(x0, x1, fx)) in row.zip(&horizontal) {
            let top = alpha[y0 * size + x0] * (1.0 - fx) + alpha[y0 * size + x1] * fx;
            let bottom = alpha[y1 * size + x0] * (1.0 - fx) + alpha[y1 * size + x1] * fx;
            let raw_mask = (top * (1.0 - fy) + bottom * fy).clamp(0.0, 1.0);
            let mask = adjust_mask(raw_mask, strength);
            let out_alpha = (f32::from(pixel[3]) * mask).round() as u8;
            if out_alpha == 0 {
                pixel.0 = [0, 0, 0, 0];
            } else {
                pixel[3] = out_alpha;
            }
        }
    }
    output
}

/// Bilinearly samples a `size * size` model mask into a row-major `width * height`
/// grid using the same sampling as [`compose`]. Returns an empty vector when the
/// dimensions are zero or `alpha` is too short.
pub fn sample_mask_for_dimensions(alpha: &[f32], size: u32, width: u32, height: u32) -> Vec<f32> {
    let plane = (size as usize).saturating_mul(size as usize);
    if size == 0 || width == 0 || height == 0 || alpha.len() < plane {
        return Vec::new();
    }
    let (horizontal, vertical) = (bilinear(width, size), bilinear(height, size));
    let size = size as usize;
    let mut sampled = vec![0.0; (width as usize).saturating_mul(height as usize)];
    for (y, &(y0, y1, fy)) in vertical.iter().enumerate() {
        let row = &mut sampled[y * width as usize..(y + 1) * width as usize];
        for (value, &(x0, x1, fx)) in row.iter_mut().zip(&horizontal) {
            let top = alpha[y0 * size + x0] * (1.0 - fx) + alpha[y0 * size + x1] * fx;
            let bottom = alpha[y1 * size + x0] * (1.0 - fx) + alpha[y1 * size + x1] * fx;
            *value = (top * (1.0 - fy) + bottom * fy).clamp(0.0, 1.0);
        }
    }
    sampled
}

/// Quantizes mask values in `[0.0, 1.0]` into 16-bit integers for cache storage.
pub fn quantize_mask_u16(alpha: &[f32]) -> Vec<u16> {
    alpha
        .iter()
        .map(|&v| (v.clamp(0.0, 1.0) * 65535.0).round() as u16)
        .collect()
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

pub(crate) fn save_png(
    input: &Path,
    output: Option<&Path>,
    image: &RgbaImage,
    icc_profile: Option<&[u8]>,
) -> Result<PathBuf> {
    let output = output.map(std::path::absolute).transpose()?;
    if let Some(path) = &output {
        ensure!(
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png")),
            "The output path must end in .png"
        );
        ensure!(
            path.symlink_metadata().is_err(),
            "Output already exists: {}",
            path.display()
        );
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
        let mut encoder =
            PngEncoder::new_with_quality(&mut writer, CompressionType::Fast, FilterType::Adaptive);
        if let Some(icc) = icc_profile.filter(|profile| !profile.is_empty()) {
            let _ = encoder.set_icc_profile(icc.to_vec());
        }
        encoder.write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            image::ExtendedColorType::Rgba8,
        )?;
        writer.flush()?;
    }
    temp.as_file().sync_all()?;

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

/// Recomposites the input image with a cached 16-bit `mask_size * mask_size` model
/// mask, applies `strength`, and saves the result like a fresh cutout run.
pub fn recompose_and_save_png(
    input: &Path,
    output: Option<&Path>,
    mask_u16: &[u16],
    mask_size: u32,
    strength: i8,
) -> Result<PathBuf> {
    ensure!(
        (MIN_STRENGTH..=MAX_STRENGTH).contains(&strength),
        "Cutout strength must be between {MIN_STRENGTH} and {MAX_STRENGTH}"
    );
    ensure!(
        mask_size > 0 && mask_u16.len() == (mask_size as usize).saturating_mul(mask_size as usize),
        "Invalid cached model mask dimensions"
    );
    let input = std::path::absolute(input)?;
    let (image, icc_profile) = load_image_with_icc(&input)?;
    let alpha: Vec<f32> = mask_u16.iter().map(|&v| f32::from(v) / 65535.0).collect();
    let rgba = compose(image.into_rgba8(), &alpha, mask_size, strength);
    save_png(&input, output, &rgba, icc_profile.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_alpha_preserves_transparency_and_rgb() {
        let image = RgbaImage::from_pixel(2, 1, image::Rgba([15, 75, 152, 128]));
        let output = compose(image, &[0.25, 0.75, 0.25, 0.75], 2, 0);
        assert_eq!(output.as_raw(), &[15, 75, 152, 32, 15, 75, 152, 96]);
    }

    #[test]
    fn zero_alpha_clears_background_rgb() {
        let image = RgbaImage::from_pixel(1, 1, image::Rgba([210, 140, 80, 255]));
        let output = compose(image, &[0.0], 1, 0);
        assert_eq!(output.as_raw(), &[0, 0, 0, 0]);
    }

    #[test]
    fn adjust_mask_preserves_identity_endpoints_and_monotonicity() {
        for value in [0.0, 0.2, 0.5, 0.8, 1.0] {
            assert_eq!(adjust_mask(value, 0), value);
        }
        for strength in [-100, -50, 50, 100] {
            assert_eq!(adjust_mask(0.0, strength), 0.0);
            assert_eq!(adjust_mask(1.0, strength), 1.0);
        }
        assert!(adjust_mask(0.5, -50) > 0.5);
        assert!(adjust_mask(0.5, 50) < 0.5);
    }

    #[test]
    fn strength_controls_cutout_aggressiveness() {
        let image = RgbaImage::from_pixel(1, 1, image::Rgba([20, 40, 60, 255]));
        let soft = compose(image.clone(), &[0.5], 1, -50);
        let default = compose(image.clone(), &[0.5], 1, 0);
        let strong = compose(image.clone(), &[0.5], 1, 50);
        assert!(soft.as_raw()[3] > default.as_raw()[3]);
        assert!(default.as_raw()[3] > strong.as_raw()[3]);
    }

    #[test]
    fn flip_nchw_horizontal_round_trips() {
        let size = 4;
        let pixels: Vec<f32> = (0..3 * size * size)
            .map(|i| i as f32 * 0.25 - 3.5)
            .collect();
        let flipped = flip_nchw_horizontal(&pixels, size);
        assert_eq!(flip_nchw_horizontal(&flipped, size), pixels);
    }

    #[test]
    fn flip_nchw_horizontal_mirrors_columns_in_every_channel() {
        let size = 3;
        let value =
            |channel: usize, y: usize, x: usize| f32::from((100 * channel + 10 * y + x) as u8);
        let pixels: Vec<f32> = (0..3 * size * size)
            .map(|i| value(i / (size * size), i / size % size, i % size))
            .collect();
        let flipped = flip_nchw_horizontal(&pixels, size);
        for channel in 0..3 {
            for y in 0..size {
                for x in 0..size {
                    assert_eq!(
                        flipped[channel * size * size + y * size + x],
                        value(channel, y, size - 1 - x)
                    );
                }
            }
        }
    }

    #[test]
    fn average_flipped_alpha_reverses_and_averages() {
        let size = 3;
        let primary: Vec<f32> = (0..size * size).map(|i| i as f32).collect();
        let flipped: Vec<f32> = (0..size * size).map(|i| 100.0 + i as f32).collect();
        let combined = average_flipped_alpha(&primary, &flipped, size);
        for y in 0..size {
            for x in 0..size {
                assert_eq!(
                    combined[y * size + x],
                    0.5 * (primary[y * size + x] + flipped[y * size + (size - 1 - x)])
                );
            }
        }
    }

    #[test]
    fn job_manifests_deserialize_without_new_fields() {
        let job: Job =
            serde_json::from_str(r#"{"input": "a.png", "output": "b.png"}"#).expect("valid job");
        assert_eq!(job.input, PathBuf::from("a.png"));
        assert_eq!(job.output, Some(PathBuf::from("b.png")));
        let job: Job = serde_json::from_str(r#"{"input": "a.png"}"#).expect("valid job");
        assert_eq!(job.input, PathBuf::from("a.png"));
        assert_eq!(job.output, None);
    }

    #[test]
    fn png_outputs_never_replace_existing_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("photo.png");
        let image = RgbaImage::new(1, 1);
        let first = save_png(&input, None, &image, None)?;
        let second = save_png(&input, None, &image, None)?;
        assert_ne!(first, second);
        assert_eq!(second.file_name().unwrap(), "photo_cutout (2).png");
        assert!(save_png(&input, Some(&first), &image, None).is_err());
        assert!(first.is_file());
        Ok(())
    }

    #[test]
    fn png_outputs_preserve_icc_profile() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("tagged.png");
        let image = RgbaImage::new(1, 1);
        save_png(&path, Some(&path), &image, Some(&[1, 2, 3, 4]))?;
        let (_, icc) = load_image_with_icc(&path)?;
        assert_eq!(icc, Some(vec![1, 2, 3, 4]));
        Ok(())
    }
}
