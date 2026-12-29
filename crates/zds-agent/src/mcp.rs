//! The Model Context Protocol, by which AI programs start ZDS Studio and use
//! its tools. They talk over standard input and output.

use crate::{INSTRUCTIONS, Job, Workshop};
use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListToolsResult, PaginatedRequestParams,
        ProgressNotificationParam, ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
    },
    service::RequestContext,
    transport::stdio,
};
use std::{path::PathBuf, sync::Arc, time::{Duration, Instant}};

/// How long a call may take before it is answered with "running". Some programs
/// give up after 60 seconds.
const PATIENCE: Duration = Duration::from_secs(40);

#[derive(Clone)]
pub struct Server {
    workshop: Arc<Workshop>,
    patience: Duration,
}

impl Server {
    pub fn new(workshop: Workshop) -> Self {
        Self { workshop: Arc::new(workshop), patience: PATIENCE }
    }

    /// Answers with "running" after another time than usual.
    pub fn with_patience(self, patience: Duration) -> Self {
        Self { patience, ..self }
    }

    /// Waits for a job, and says now and then how far it is.
    async fn wait(&self, job: Arc<Job>, context: RequestContext<RoleServer>) -> CallToolResult {
        let (clock, mut told, token) = (Instant::now(), Instant::now(), context.meta.get_progress_token());
        let mut last = 0;
        loop {
            match job.take() {
                Some(Ok(value)) => return CallToolResult::success(vec![ContentBlock::text(value.as_str().map_or_else(|| value.to_string(), str::to_owned))]),
                Some(Err(message)) => return failed(message),
                None => {}
            }
            if context.ct.is_cancelled() {
                job.cancel();
                return failed("cancelled".into());
            }
            if clock.elapsed() >= self.patience {
                return CallToolResult::success(vec![ContentBlock::text(self.workshop.keep(&job).to_string())]);
            }
            let (done, all) = job.progress();
            if let (Some(token), true, true) = (&token, told.elapsed() >= Duration::from_secs(1), done > last) {
                (told, last) = (Instant::now(), done);
                let progress = ProgressNotificationParam::new(token.clone(), done as f64).with_total(all.max(done) as f64);
                let _ = context.peer.notify_progress(progress).await;
            }
            // Short work is answered at once, and long work costs little to watch.
            tokio::time::sleep((clock.elapsed() / 10).clamp(Duration::from_millis(2), Duration::from_millis(100))).await;
        }
    }
}

fn failed(message: String) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("zds-studio", env!("CARGO_PKG_VERSION")))
            .with_instructions(format!("{INSTRUCTIONS}\nProjects and exported files go to {}.", self.workshop.folder().display()))
    }

    async fn list_tools(&self, _: Option<PaginatedRequestParams>, _: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        let tools = self.workshop.tools().iter().map(|t| {
            let hints = ToolAnnotations::with_title(t.title).read_only(t.only_reads).destructive(false).open_world(false);
            Tool::new(t.name, t.description, t.schema.clone()).with_annotations(hints)
        });
        Ok(ListToolsResult { tools: tools.collect(), ..Default::default() })
    }

    async fn call_tool(&self, request: CallToolRequestParams, context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        let answer = match self.workshop.start(&request.name, request.arguments.unwrap_or_default()) {
            Ok(job) => self.wait(job, context).await,
            Err(message) => failed(message),
        };
        Ok(answer.into())
    }
}

/// Serves until the program that started this one ends the conversation.
pub fn serve(folder: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let server = Server::new(Workshop::new(folder)?);
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    runtime.block_on(async {
        server.serve(stdio()).await?.waiting().await?;
        Ok(())
    })
}
