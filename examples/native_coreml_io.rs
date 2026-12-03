//! Reference pre/postprocessing for native Core ML research, not a product API.
use alphacut_maxxing::Device;
use anyhow::{Result, ensure};
use std::{io::Write, path::Path};
#[allow(dead_code)]
#[path = "../src/imaging.rs"]
mod imaging;
fn main() -> Result<()> {
    let a: Vec<_> = std::env::args_os().skip(1).collect();
    ensure!(
        a.len() == 3 || a.len() == 4,
        "prep IMAGE F32 | compose IMAGE F32 PNG"
    );
    let t = std::time::Instant::now();
    let (image, icc) = imaging::load_image_with_icc(Path::new(&a[1]))?;
    if a[0] == "prep" {
        let pixels = imaging::model_pixels(&image, 1024);
        let mut w = std::io::BufWriter::new(std::fs::File::create_new(&a[2])?);
        for v in pixels {
            w.write_all(&v.to_le_bytes())?;
        }
        w.flush()?;
    } else if a[0] == "compose" {
        ensure!(a.len() == 4, "missing PNG path");
        let data = std::fs::read(&a[2])?;
        ensure!(data.len() == 1024 * 1024 * 4, "invalid mask length");
        let alpha: Vec<_> = data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        ensure!(alpha.iter().all(|x| x.is_finite()), "invalid alpha");
        let rgba = imaging::compose(image.into_rgba8(), &alpha, 1024, 0);
        imaging::save_png(
            Path::new(&a[1]),
            Some(Path::new(&a[3])),
            &rgba,
            icc.as_deref(),
        )?;
    } else {
        anyhow::bail!("invalid operation")
    }
    println!("{}", t.elapsed().as_secs_f64() * 1000.0);
    Ok(())
}
