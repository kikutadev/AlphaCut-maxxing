//! Dump pre-compositing FP32 alpha for reproducible graph parity checks.
use alphacut_maxxing::{Backend, Config, CutOptions, Engine, Job};
use anyhow::{Context, Result, ensure};
use std::{io::Write, path::PathBuf};
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    ensure!(
        args.len() >= 5,
        "usage: raw_alpha MODEL ORT cpu|gpu OUTPUT_DIR IMAGE..."
    );
    let backend = match args[2].to_str() {
        Some("cpu") => Backend::Cpu,
        Some("gpu") => Backend::Gpu,
        _ => anyhow::bail!("expected cpu or gpu"),
    };
    let dir = PathBuf::from(&args[3]);
    std::fs::create_dir(&dir).context("output directory must be new")?;
    let mut engine = Engine::open(Config {
        model: Some(args[0].clone().into()),
        runtime: Some(args[1].clone().into()),
        backend,
        ..Default::default()
    })?;
    for (i, input) in args[4..].iter().enumerate() {
        let (cut, alpha, size) = engine.cut_with_mask(
            &Job {
                input: input.into(),
                output: Some(dir.join(format!("{i}.png"))),
            },
            CutOptions::default(),
        )?;
        ensure!(
            size == 1024 && alpha.len() == 1024 * 1024 && alpha.iter().all(|x| x.is_finite()),
            "invalid model alpha"
        );
        let mut out =
            std::io::BufWriter::new(std::fs::File::create_new(dir.join(format!("{i}.f32")))?);
        for value in alpha {
            out.write_all(&value.to_le_bytes())?;
        }
        out.flush()?;
        println!(
            "{} {} ms {}",
            cut.input.display(),
            cut.elapsed_ms,
            cut.device.label()
        );
    }
    Ok(())
}
