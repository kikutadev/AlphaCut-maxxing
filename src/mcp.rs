use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use anyhow::{Result, ensure};
use ben3_cutout::{Config, Engine, Job};
use rmcp::{
    RoleServer, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, ServerCapabilities, ServerConfig},
    schemars,
    service::RequestContext,
    tool, tool_handler, tool_router,
};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct CutRequest {
    #[schemars(description = "One to 64 absolute paths to local image files on this computer.")]
    inputs: Vec<String>,
    #[schemars(description = "Optional absolute path to a new .png file. For one input only.")]
    output: Option<String>,
}

struct CutoutServer {
    config: Config,
    engine: Arc<Mutex<Option<Engine>>>,
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl CutoutServer {
    #[tool(
        description = "Remove the background from local image files using BEN3. Write new transparent PNG files and return their paths. The original files are preserved."
    )]
    async fn remove_background(
        &self,
        Parameters(request): Parameters<CutRequest>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let config = self.config.clone();
        let engine = Arc::clone(&self.engine);
        let result = tokio::task::spawn_blocking(move || {
            cut_batch(config, engine, request, || context.ct.is_cancelled())
        })
        .await;

        match result {
            Ok(Ok(value)) if value["succeeded"] == 0 => CallToolResult::structured_error(value),
            Ok(Ok(value)) => CallToolResult::structured(value),
            Ok(Err(error)) => {
                CallToolResult::structured_error(json!({"error": format!("{error:#}")}))
            }
            Err(error) => CallToolResult::structured_error(json!({"error": error.to_string()})),
        }
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for CutoutServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_instructions("Use remove_background with absolute image paths on this machine. The operation runs locally.")
    }
}

fn cut_batch(
    config: Config,
    engine: Arc<Mutex<Option<Engine>>>,
    request: CutRequest,
    cancelled: impl Fn() -> bool,
) -> Result<serde_json::Value> {
    ensure!(
        (1..=64).contains(&request.inputs.len()),
        "Specify between 1 and 64 input paths"
    );
    ensure!(
        request.output.is_none() || request.inputs.len() == 1,
        "An explicit output requires one input"
    );
    let output = request.output.map(PathBuf::from);
    ensure!(
        output.as_ref().is_none_or(|path| path.is_absolute()),
        "The output path must be absolute"
    );
    let inputs: Vec<_> = request.inputs.into_iter().map(PathBuf::from).collect();
    ensure!(
        inputs.iter().all(|path| path.is_absolute()),
        "Input paths must be absolute"
    );
    let mut engine = engine
        .lock()
        .map_err(|_| anyhow::anyhow!("Inference worker lock failed"))?;
    ensure!(!cancelled(), "Background removal cancelled");
    if engine.is_none() {
        *engine = Some(Engine::open(config)?);
    }
    let engine = engine.as_mut().expect("engine is initialized");
    let mut succeeded = 0;
    let mut results = Vec::with_capacity(inputs.len());
    for input in inputs {
        ensure!(!cancelled(), "Background removal cancelled");
        let job = Job {
            input,
            output: output.clone(),
        };
        match engine.cut(&job) {
            Ok(cutout) => {
                succeeded += 1;
                results.push(json!({"ok": true, "result": cutout}));
            }
            Err(error) => results
                .push(json!({"ok": false, "input": job.input, "error": format!("{error:#}")})),
        }
    }
    Ok(json!({"succeeded": succeeded, "failed": results.len() - succeeded, "results": results}))
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
pub async fn serve(config: Config) -> Result<()> {
    let server = CutoutServer {
        config,
        engine: Arc::new(Mutex::new(None)),
        tool_router: CutoutServer::tool_router(),
    };
    server
        .serve(rmcp::transport::stdio())
        .await?
        .waiting()
        .await?;
    Ok(())
}
