mod api;
mod auth;
mod biz_config;
mod config;
mod error;
mod extract;
mod repo;
mod respond;
mod state;

use std::net::SocketAddr;
use std::sync::Arc;

use crate::repo::{BizStore, UserRepo};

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

    // YAML 默认值 + RTP_* 覆盖；返回（运行时配置，业务配置默认值）
    let (config, biz_defaults) =
        config::Config::load().expect("配置加载失败（config/default.yaml，docs/USAGE.md §3）");

    // 启动时序（docs/DB.md §2）：连接 → 迁移 → 种子 → 加载业务配置
    #[cfg(not(feature = "memory-store"))]
    let (users, biz_store, biz) = {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(10)
            .acquire_timeout(std::time::Duration::from_secs(5))
            .connect(&config.database_url)
            .await
            .expect("数据库连接失败（RTP_DATABASE_URL，见 docs/USAGE.md §1）");
        sqlx::migrate!().run(&pool).await.expect("数据库迁移失败");
        repo::seed_users(&pool).await.expect("种子账号写入失败");
        let store: Arc<dyn BizStore> = Arc::new(repo::PgBizStore::new(pool.clone()));
        let biz = store.load(&biz_defaults).await.expect("业务配置加载失败");
        let users: Arc<dyn UserRepo> = Arc::new(repo::PgUserStore::new(pool));
        (users, store, biz)
    };

    // --features memory-store：无库开发模式，数据仅存进程内（docs/DB.md §6）
    #[cfg(feature = "memory-store")]
    let (users, biz_store, biz) = {
        tracing::warn!("memory-store 模式：用户与业务配置不落库，重启丢失");
        let store: Arc<dyn BizStore> = Arc::new(repo::memory::MemBizStore);
        let biz = store.load(&biz_defaults).await.expect("业务配置加载失败");
        let users: Arc<dyn UserRepo> = Arc::new(repo::memory::MemUserStore::seed());
        (users, store, biz)
    };

    let state = state::AppState::new(config, biz_config::SharedBiz::new(biz), users, biz_store);
    tracing::info!(site = %state.biz.read().site.name, "business config loaded");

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
