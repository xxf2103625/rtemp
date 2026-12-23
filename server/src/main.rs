mod api;
mod auth;
mod biz_config;
mod config;
mod error;
mod extract;
mod logging;
mod rate;
mod repo;
mod respond;
mod retain;
mod state;

use std::net::SocketAddr;
use std::sync::Arc;

use crate::repo::{AuditStore, BizStore, UserRepo};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();

    // YAML 默认值 + RTP_* 覆盖；返回（运行时配置，业务配置默认值）
    let (config, biz_defaults) =
        config::Config::load().expect("配置加载失败（config/default.yaml，docs/USAGE.md §3）");

    // 订阅者在配置之后装配：文件通道开不开、写到哪、什么级别都来自配置。
    // 配置本身读不到时靠上面 expect 的 panic（stderr）就够定位。
    // 命名绑定（不是 `let _ =`）是必须的：guard 一 drop，文件日志立刻停止（src/logging.rs）。
    let _logging =
        logging::setup(&config.log).expect("日志初始化失败（runtime.log，docs/USAGE.md §3.2）");

    // 出厂密钥的告警只能在日志装好之后发（config.rs 的 check_jwt 阶段没有订阅者）
    if config.uses_dev_jwt_secret() {
        tracing::warn!("使用出厂 JWT 密钥，上线前必须更换（docs/USAGE.md §6）");
    }

    // 上传目录启动就建好：路径不可写要在这里炸，而不是等第一次上传才 500
    std::fs::create_dir_all(&config.upload_dir)
        .unwrap_or_else(|e| panic!("上传目录 {} 不可用: {e}", config.upload_dir));

    // 启动时序（docs/DB.md §2）：连接 → 迁移 → 种子 → 加载业务配置
    #[cfg(not(feature = "memory-store"))]
    let (users, biz_store, biz, audit) = {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(config.db_max_connections)
            .acquire_timeout(std::time::Duration::from_secs(5))
            .connect(&config.database_url)
            .await
            .expect("数据库连接失败（RTP_DATABASE_URL，见 docs/USAGE.md §1）");
        sqlx::migrate!().run(&pool).await.expect("数据库迁移失败");
        repo::seed_users(&pool).await.expect("种子账号写入失败");
        let store: Arc<dyn BizStore> = Arc::new(repo::PgBizStore::new(pool.clone()));
        let biz = store.load(&biz_defaults).await.expect("业务配置加载失败");
        let users: Arc<dyn UserRepo> = Arc::new(repo::PgUserStore::new(pool.clone()));
        let audit: Arc<dyn AuditStore> = Arc::new(repo::PgAuditStore::new(pool));
        (users, store, biz, audit)
    };

    // --features memory-store：无库开发模式，数据仅存进程内（docs/DB.md §6）
    #[cfg(feature = "memory-store")]
    let (users, biz_store, biz, audit) = {
        tracing::warn!("memory-store 模式：用户与业务配置不落库，重启丢失");
        let store: Arc<dyn BizStore> = Arc::new(repo::memory::MemBizStore);
        let biz = store.load(&biz_defaults).await.expect("业务配置加载失败");
        let users: Arc<dyn UserRepo> = Arc::new(repo::memory::MemUserStore::seed());
        let audit: Arc<dyn AuditStore> = Arc::new(repo::memory::MemAuditStore::default());
        (users, store, biz, audit)
    };

    // 吊销缓存 TTL 与 token 有效期对齐：条目到期时受它影响的 token 也已自然过期
    let revocations = std::sync::Arc::new(auth::revoke::Revocations::new(config.jwt_expires_secs));
    let state = state::AppState::new(
        config,
        biz_config::SharedBiz::new(biz),
        users,
        biz_store,
        audit,
        std::sync::Arc::new(rate::LoginLimiter::default()),
        revocations,
    );
    tracing::info!(site = %state.biz.read().site.name, "business config loaded");

    // 审计保留期清理（业务配置 audit.retention_days，0 = 永久保留，见 src/retain.rs）
    retain::spawn(state.clone());

    let app = api::router(state.clone());

    let addr: SocketAddr = format!("{}:{}", state.config.host, state.config.port)
        .parse()
        .expect("invalid HOST/PORT");
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("bind failed");
    tracing::info!("rtemp-server listening on http://{addr}");

    // ConnectInfo：登录限流按对端 IP 计数（反代拓扑见 src/rate.rs 注释）
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .expect("server error");
}

/// Ctrl-C（前台）与 SIGTERM（systemd / docker stop）都走优雅停机
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            // 信号注册失败（非常规环境）：退回仅 Ctrl-C
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
    tracing::info!("shutting down");
}
