#[cfg(all(feature = "mlx", target_os = "macos", target_arch = "aarch64"))]
fn main() -> anyhow::Result<()> {
    use std::{path::Path, time::Instant};
    let args: Vec<_> = std::env::args().collect();
    anyhow::ensure!(
        args.len() >= 4 && args.len() % 2 == 0,
        "usage: mlx_cut WEIGHTS INPUT OUTPUT [INPUT OUTPUT ...]"
    );
    let t = Instant::now();
    let model = alphacut_maxxing::mlx_backend::MlxBen3::open(Path::new(&args[1]))?;
    eprintln!("load_ms={}", t.elapsed().as_millis());
    for pair in args[2..].as_chunks::<2>().0 {
        let t = Instant::now();
        model.cut_image(Path::new(&pair[0]), Path::new(&pair[1]))?;
        println!("{} ms", t.elapsed().as_millis());
    }
    Ok(())
}
#[cfg(not(all(feature = "mlx", target_os = "macos", target_arch = "aarch64")))]
fn main() {
    eprintln!("Requires --features mlx on Apple Silicon");
    std::process::exit(1);
}
