use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

/// 业务错误：code 段与 HTTP 状态码一致，见 docs/API.md 错误码表。
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    BadRequest(String), // 40000
    #[error("{0}")]
    Unauthorized(String), // 40100
    #[error("{0}")]
    Forbidden(String), // 40300
    #[error("{0}")]
    NotFound(String), // 40400
    #[error("{0}")]
    Conflict(String), // 40900
    #[error("{0}")]
    TooManyRequests(String), // 42900
    /// 处理超时（`runtime.request_timeout_secs`，见 src/timeout.rs）
    #[error("{0}")]
    Timeout(String), // 50400
    #[error(transparent)]
    Internal(#[from] anyhow::Error), // 50000
    /// 数据库故障：对外统一 50000，详情只进日志
    #[error(transparent)]
    Db(#[from] sqlx::Error), // 50000
}

impl AppError {
    fn parts(&self) -> (StatusCode, u32, String) {
        match self {
            AppError::BadRequest(m) => (StatusCode::BAD_REQUEST, 40000, m.clone()),
            AppError::Unauthorized(m) => (StatusCode::UNAUTHORIZED, 40100, m.clone()),
            AppError::Forbidden(m) => (StatusCode::FORBIDDEN, 40300, m.clone()),
            AppError::NotFound(m) => (StatusCode::NOT_FOUND, 40400, m.clone()),
            AppError::Conflict(m) => (StatusCode::CONFLICT, 40900, m.clone()),
            AppError::TooManyRequests(m) => (StatusCode::TOO_MANY_REQUESTS, 42900, m.clone()),
            AppError::Timeout(m) => (StatusCode::GATEWAY_TIMEOUT, 50400, m.clone()),
            AppError::Internal(_) | AppError::Db(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                50000,
                "服务器开小差了".to_string(),
            ),
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        match &self {
            AppError::Internal(e) => tracing::error!(error = %e, "internal error"),
            AppError::Db(e) => tracing::error!(error = %e, "database error"),
            _ => {}
        }
        let (status, code, msg) = self.parts();
        (
            status,
            Json(json!({ "code": code, "msg": msg, "data": null })),
        )
            .into_response()
    }
}

pub type AppResult<T> = Result<T, AppError>;

impl From<validator::ValidationErrors> for AppError {
    fn from(errors: validator::ValidationErrors) -> Self {
        // field_errors 是 HashMap，迭代序不稳定；按字段名排序后取首条保证确定性
        let mut fields: Vec<_> = errors.field_errors().into_iter().collect();
        fields.sort_by(|a, b| a.0.cmp(&b.0));
        let msg = fields
            .into_iter()
            .flat_map(|(_, errs)| errs)
            .find_map(|e| e.message.clone())
            .map(|m| m.to_string())
            .unwrap_or_else(|| "参数校验失败".to_string());
        AppError::BadRequest(msg)
    }
}
