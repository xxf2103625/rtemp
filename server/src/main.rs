mod api;
mod auth;
mod config;
mod error;
mod repo;
mod respond;
mod state;

use std::net::SocketAddr;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "rtemp_server=debug,tower_http=debug".into()),
        )
        .init();

    let config = config::Config::from_env();
    let state = state::AppState::new(config);

    let app = api::router(state.clone());

    let addr: SocketAddr = format!("{}:{}", state.config.host, state.config.port)
        .parse()
        .expect("invalid HOST/PORT");
    let listener = tokio::net::TcpListener::bind(addr).await.expect("bind failed");
    tracing::info!("rtemp-server listening on http://{addr}");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("server error");
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("shutting down");
}
