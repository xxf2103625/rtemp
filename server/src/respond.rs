use axum::Json;
use serde::Serialize;
use serde_json::{Value, json};

use crate::error::AppResult;

/// 成功信封：`{ "code": 0, "msg": "ok", "data": ... }`
pub fn ok<T: Serialize>(data: T) -> AppResult<Json<Value>> {
    Ok(Json(json!({
        "code": 0,
        "msg": "ok",
        "data": serde_json::to_value(data).map_err(|e| crate::error::AppError::Internal(e.into()))?,
    })))
}

/// 无数据成功响应
pub fn ok_empty() -> AppResult<Json<Value>> {
    Ok(Json(json!({ "code": 0, "msg": "ok", "data": null })))
}

/// 分页载荷：`{ "list": [...], "total": n }`
#[derive(Serialize)]
pub struct PageData<T: Serialize> {
    pub list: Vec<T>,
    pub total: u64,
}
