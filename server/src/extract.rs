//! 内置提取器包装：把 axum 的 rejection 归一化进统一信封（docs/API.md 响应信封）。
//! axum 默认对坏 JSON 体 / 坏查询参数返回纯文本 400，破坏契约且回显请求片段；
//! 这里统一转 40000 中文提示，原始 rejection 只进 debug 日志。

use axum::extract::{FromRequest, FromRequestParts, Request};
use axum::http::request::Parts;

use crate::error::AppError;

/// 响应体仍用 axum::Json；提取器包装占用 `Json` 名字，出参类型用 `Resp` 别名。
pub use axum::Json as Resp;

pub struct Json<T>(pub T);

impl<T, S> FromRequest<S> for Json<T>
where
    axum::Json<T>: FromRequest<S, Rejection = axum::extract::rejection::JsonRejection>,
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        axum::Json::<T>::from_request(req, state)
            .await
            .map(|body| Self(body.0))
            .map_err(|e| {
                // `?`（Debug）而不是 `%`：rejection 文本里会带上请求内容片段，
                // 未转义就能往日志里塞换行伪造整行（Debug 会引号 + 转义）
                tracing::debug!(rejection = ?e, "json body rejected");
                AppError::BadRequest("请求体格式错误".to_string())
            })
    }
}

pub struct Query<T>(pub T);

impl<T, S> FromRequestParts<S> for Query<T>
where
    T: serde::de::DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        axum::extract::Query::<T>::from_request_parts(parts, _state)
            .await
            .map(|q| Self(q.0))
            .map_err(|e| {
                tracing::debug!(rejection = ?e, "query rejected");
                AppError::BadRequest("查询参数格式错误".to_string())
            })
    }
}
