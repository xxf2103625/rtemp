//! 图片上传（目前用于头像）：`POST /api/uploads`，multipart 字段名 `file`。
//!
//! 单机磁盘、无 CDN，安全边界靠这几条：
//! - **只认 magic bytes**：客户端声明的 Content-Type 与文件名都能撒谎，字节不能；
//!   非图片一律拒。svg 故意不支持——内嵌脚本会在同源执行。
//! - **文件名服务端生成**：UUID + 由探测类型决定的扩展名，用户输入完全不进路径，
//!   天然免疫 `../` 与畸形文件名；也因此每个文件不可变，可给一年缓存。
//! - **大小双重上限**：框架层 `DefaultBodyLimit` 卡住整个请求体（留 1 MiB 给
//!   multipart 边界开销），读出的字段字节再按 `runtime.upload_max_mb` 判一次，
//!   保证错误信息是"图片不能超过 N MB"而不是解析器报错。
//!
//! 落盘在 `runtime.upload_dir`，经 `/uploads/*` 公开读：`<img>` 带不了
//! Authorization，UUID 文件名就是不可枚举的凭证。不做缩略图/二次编码；
//! "上传后没保存"的孤儿文件与删号后的残留文件都不回收（模版阶段可接受，
//! 要收就加一张 uploads 表记归属 + 定时清）。

use std::time::Duration;

use axum::extract::{Multipart, Request, State};
use axum::middleware::Next;
use axum::response::Response;
use serde_json::json;

use crate::auth::guard::AuthUser;
use crate::error::{AppError, AppResult};
use crate::extract::Resp;
use crate::respond::ok;
use crate::state::AppState;

/// 探测结果：落盘扩展名 + 回给前端的 MIME
fn sniff(buf: &[u8]) -> Option<(&'static str, &'static str)> {
    let starts = |sig: &[u8]| buf.starts_with(sig);
    if starts(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        return Some(("png", "image/png"));
    }
    if starts(&[0xff, 0xd8, 0xff]) {
        return Some(("jpg", "image/jpeg"));
    }
    if buf.len() >= 12 && &buf[0..4] == b"RIFF" && &buf[8..12] == b"WEBP" {
        return Some(("webp", "image/webp"));
    }
    if starts(b"GIF87a") || starts(b"GIF89a") {
        return Some(("gif", "image/gif"));
    }
    None
}

/// multipart 边界开销余量：让字段级的大小判断先触发，错误信息才有意义
const BODY_SLACK: usize = 1024 * 1024;

/// 上传自己的处理预算，**不吃** `runtime.request_timeout_secs`（默认 10 秒）。
///
/// 全局那层量的是"进来到响应头就绪"，而 multipart 的 body 是在 handler 的 future
/// 里读的 ⇒ 客户端上行时间全算在预算内。实测：2 MB 按 120 KB/s 上行、上限 3 秒时
/// 3.2 秒就回 50400（`curl --limit-rate 120k`），按出厂 10 秒算，上行慢于
/// ~200 KB/s 就必挂。上传卡的是对方带宽，不是服务端 CPU（服务端只嗅探几个字节 +
/// 落盘），拿墙钟去限制它没有意义。
///
/// 120 秒与前端 `web/src/api/http.ts` 的 `UPLOAD_TIMEOUT_MS` 对齐：客户端那时已经
/// 放弃了，服务端再算完也没人收；再长也只是占着一条连接。
pub const UPLOAD_BUDGET: Duration = Duration::from_secs(120);

/// 给上传路由套 [`UPLOAD_BUDGET`]（而不是全局那 10 秒），错误口径与全局那层一致
pub async fn budget_layer(req: Request, next: Next) -> AppResult<Response> {
    crate::timeout::enforce(UPLOAD_BUDGET, req, next).await
}

/// 该接口应挂的 body 上限（router 里 `DefaultBodyLimit::max` 用）
pub fn body_limit(max_mb: u32) -> usize {
    max_mb as usize * 1024 * 1024 + BODY_SLACK
}

/// POST /api/uploads：接收单个图片字段，落盘并返回同源 URL
pub async fn upload(
    State(state): State<AppState>,
    axum::Extension(user): axum::Extension<AuthUser>,
    mut mp: Multipart,
) -> AppResult<Resp<serde_json::Value>> {
    let max = state.config.upload_max_mb as usize * 1024 * 1024;
    // 只认名为 file 且真带文件名的字段，其余字段忽略
    let field = loop {
        let f = mp.next_field().await.map_err(|e| {
            AppError::BadRequest(format!("上传解析失败（可能超过请求体上限）: {e}"))
        })?;
        match f {
            Some(f) if f.name() == Some("file") && f.file_name().is_some() => break f,
            Some(_) => continue,
            None => return Err(AppError::BadRequest("未收到文件（字段名需为 file）".into())),
        }
    };
    let bytes = field
        .bytes()
        .await
        .map_err(|e| AppError::BadRequest(format!("上传读取失败（可能超过请求体上限）: {e}")))?;
    if bytes.len() > max {
        return Err(AppError::BadRequest(format!(
            "图片不能超过 {} MB",
            state.config.upload_max_mb
        )));
    }
    let (ext, mime) = sniff(&bytes).ok_or_else(|| {
        AppError::BadRequest(
            "只支持 PNG / JPEG / WebP / GIF 图片（按文件内容判定，与后缀无关）".into(),
        )
    })?;

    let name = format!("{}.{}", uuid::Uuid::new_v4(), ext);
    let dir = std::path::Path::new(&state.config.upload_dir);
    // main.rs 启动时已建好；这里再兜一次，让 handler 不依赖启动路径（测试直接构造
    // router 时也不会因为目录缺失而 500）
    tokio::fs::create_dir_all(dir).await.map_err(|e| {
        AppError::Internal(anyhow::anyhow!("上传目录 {} 不可用: {e}", dir.display()))
    })?;
    let path = dir.join(&name);
    tokio::fs::write(&path, &bytes).await.map_err(|e| {
        AppError::Internal(anyhow::anyhow!("写入上传目录 {} 失败: {e}", path.display()))
    })?;

    tracing::info!(
        by = ?user.username,
        file = %name,
        size = bytes.len(),
        "file uploaded"
    );
    ok(json!({
        "url": format!("/uploads/{name}"),
        "size": bytes.len(),
        "content_type": mime,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 只认字节：真签名通过，伪装成图片的文本与空输入拒绝
    #[test]
    fn sniff_only_trusts_magic_bytes() {
        let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0];
        assert_eq!(sniff(&png), Some(("png", "image/png")));
        let webp = [b'R', b'I', b'F', b'F', 0, 0, 0, 0, b'W', b'E', b'B', b'P'];
        assert_eq!(sniff(&webp), Some(("webp", "image/webp")));
        assert_eq!(
            sniff(b"\xff\xd8\xff\xe0 fake jpeg"),
            Some(("jpg", "image/jpeg"))
        );
        assert_eq!(sniff(b"GIF89a...."), Some(("gif", "image/gif")));
        // 后缀叫 .png 也没用
        assert_eq!(sniff(b"<svg onload=alert(1)>"), None);
        assert_eq!(sniff(b""), None);
        assert_eq!(sniff(b"RIFF"), None, "RIFF 头太短不能算 webp");
    }
}
