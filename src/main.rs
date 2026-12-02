mod mcp;

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context, Result, ensure};
use ben3_cutout::{Backend, Config, Engine, Job};
use clap::{Args, Parser, Subcommand};
use serde_json::json;

#[derive(Parser)]
#[command(version, about = "Remove image backgrounds locally with BEN3")]
struct Cli {
    #[command(flatten)]
    engine: EngineArgs,
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct EngineArgs {
    #[arg(long, global = true, env = "BEN3_MODEL")]
    model: Option<PathBuf>,
    #[arg(long, global = true, env = "BEN3_ORT")]
    ort: Option<PathBuf>,
    #[arg(long, global = true, value_enum, default_value = "auto")]
    backend: Backend,
    #[arg(long, global = true)]
    adapter: Option<i32>,
    #[arg(long, global = true)]
    threads: Option<usize>,
}

#[derive(Subcommand)]
enum Command {
    /// Save one or more local images as transparent PNGs.
    Cut {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Explicit PNG path for one image. The destination must be new.
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Emit one JSON result per input.
        #[arg(long)]
        json: bool,
        /// Write an ONNX Runtime profiling trace using this output prefix.
        #[arg(long)]
        profile: Option<PathBuf>,
    },
    /// Serve a local MCP tool over stdin and stdout.
    Mcp,
    #[cfg(windows)]
    /// Add or remove the per-user Explorer command.
    Menu {
        #[command(subcommand)]
        action: MenuAction,
    },
    #[command(hide = true)]
    Flect {
        #[arg(long, conflicts_with_all = ["input", "output"], required_unless_present = "input")]
        manifest: Option<PathBuf>,
        #[arg(long, requires = "output")]
        input: Option<PathBuf>,
        #[arg(long, requires = "input")]
        output: Option<PathBuf>,
    },
}

#[cfg(windows)]
#[derive(Subcommand)]
enum MenuAction {
    Install {
        /// Defaults to ben3-cutout-desktop.exe beside this executable.
        #[arg(long)]
        desktop: Option<PathBuf>,
    },
    Uninstall,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let mut config = Config {
        model: cli.engine.model,
        runtime: cli.engine.ort,
        backend: cli.engine.backend,
        adapter: cli.engine.adapter,
        threads: cli.engine.threads,
        profile: None,
    };
    ensure!(
        config.threads != Some(0),
        "--threads must be greater than zero"
    );
    ensure!(
        config.adapter.is_none_or(|index| index >= 0),
        "--adapter must be non-negative"
    );
    match cli.command {
        Command::Cut {
            inputs,
            output,
            json,
            profile,
        } => {
            ensure!(
                output.is_none() || inputs.len() == 1,
                "--output requires exactly one input"
            );
            config.profile = profile;
            let jobs = inputs.into_iter().map(|input| Job {
                input,
                output: output.clone(),
            });
            run_jobs(config, jobs, json, false)
        }
        Command::Mcp => mcp::serve(config),
        #[cfg(windows)]
        Command::Menu { action } => match action {
            MenuAction::Install { desktop } => {
                let desktop = desktop
                    .unwrap_or(std::env::current_exe()?.with_file_name("ben3-cutout-desktop.exe"));
                ben3_cutout::explorer::install(&desktop)?;
                println!("Explorer menu installed for the current user.");
                Ok(())
            }
            MenuAction::Uninstall => {
                ben3_cutout::explorer::uninstall()?;
                println!("Explorer menu removed.");
                Ok(())
            }
        },
        Command::Flect {
            manifest,
            input,
            output,
        } => {
            let jobs: Vec<Job> = if let Some(path) = manifest {
                let data = std::fs::read(&path)
                    .with_context(|| format!("Cannot read {}", path.display()))?;
                serde_json::from_slice(data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&data))?
            } else {
                vec![Job {
                    input: input.context("--input is required")?,
                    output,
                }]
            };
            ensure!(
                jobs.iter().all(|job| job.output.is_some()),
                "Flect jobs require explicit output paths"
            );
            run_jobs(config, jobs, true, true)
        }
    }
}

fn run_jobs(
    config: Config,
    jobs: impl IntoIterator<Item = Job>,
    json_lines: bool,
    flect: bool,
) -> Result<()> {
    let mut engine = Engine::open(config)?;
    let mut failed = 0;
    let mut stdout = io::stdout().lock();
    for job in jobs {
        match engine.cut(&job) {
            Ok(cutout) if json_lines => {
                if flect {
                    writeln!(
                        stdout,
                        "{}",
                        json!({"input": job.input, "output": cutout.output, "ok": true})
                    )?;
                } else {
                    writeln!(stdout, "{}", json!({"ok": true, "result": cutout}))?;
                }
            }
            Ok(cutout) => {
                if let Some(message) = &cutout.fallback {
                    eprintln!("{message}");
                }
                writeln!(
                    stdout,
                    "{}  [{}]",
                    cutout.output.display(),
                    cutout.device.label()
                )?;
            }
            Err(error) => {
                failed += 1;
                if json_lines {
                    writeln!(
                        stdout,
                        "{}",
                        json!({"input": job.input, "ok": false, "error": format!("{error:#}")})
                    )?;
                } else {
                    eprintln!("{}: {error:#}", job.input.display());
                }
            }
        }
        stdout.flush()?;
    }
    if let Some(path) = engine.finish_profile()? {
        eprintln!("ONNX Runtime profile: {path}");
    }
    ensure!(flect || failed == 0, "{failed} image(s) failed");
    Ok(())
}
