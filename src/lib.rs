const USER_AGENT: &str = concat!(
    env!("CARGO_PKG_NAME"),
    "/",
    env!("CARGO_PKG_VERSION"),
    " (+",
    env!("CARGO_PKG_REPOSITORY"),
    ")"
);

mod analysis;
mod api;
mod audio;
mod config;
mod covers;
mod materials;
mod models;
mod montage;
mod providers;
mod publish;
mod store;
mod studio;
pub use models::{Stage, TaskPage, TaskSummary};
pub use studio::editor::portable::{ArchiveReport, PackInventory, inspect_project_archive};
pub use studio::editor::{FPS as TIMELINE_FPS, LIMIT as TIMELINE_LIMIT};
#[cfg(test)]
mod workflow_tests;

use std::{net::SocketAddr, sync::Arc};

use anyhow::Context;
use axum::Router;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[derive(Clone)]
pub(crate) struct AppState {
    pub config: Arc<config::Config>,
    pub store: store::TaskStore,
    pub(crate) publisher: Arc<studio::Publisher>,
}

/// Run the local frameflow HTTP service until the process shuts down.
pub async fn serve() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let config = config::Config::from_env()?;
    config.prepare().await?;
    let port = std::env::var("FRAMEFLOW_PORT")
        .unwrap_or_else(|_| "8787".to_owned())
        .parse::<u16>()
        .context("invalid FRAMEFLOW_PORT")?;
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = TcpListener::bind(address)
        .await
        .with_context(|| format!("bind frameflow at http://{address}"))?;
    let store = store::TaskStore::load(config.data_dir.join("tasks.json")).await?;
    for mut task in store.list().await {
        if task.stage == models::Stage::Distributing || studio::has_unfinished_deliveries(&task) {
            studio::interrupt(&mut task);
            store.save(task).await?;
            continue;
        }
        if matches!(
            task.stage,
            models::Stage::Analyzing | models::Stage::Rendering | models::Stage::Packaging
        ) {
            task.stage =
                if (task.montage.is_some() || task.edit.is_some()) && task.file_path.is_none() {
                    models::Stage::Failed
                } else {
                    task.resting_stage()
                };
            task.last_error = Some("上次处理被中断，已保留原有结果，请重试。".to_owned());
            store.save(task).await?;
        }
    }
    let state = AppState {
        publisher: Default::default(),
        config: Arc::new(config),
        store,
    };

    let app: Router = api::router(state);
    tracing::info!(url = %format!("http://{address}"), "frameflow is ready");
    println!("frameflow is ready: http://{address}");
    axum::serve(listener, app)
        .await
        .context("serve frameflow")?;
    Ok(())
}
