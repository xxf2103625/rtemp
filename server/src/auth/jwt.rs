use chrono::Utc;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::role::Role;
use crate::error::{AppError, AppResult};

/// claims 载荷（docs/API.md 认证节）：角色编入 token，鉴权全程无 DB。
#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub username: String,
    pub roles: Vec<Role>,
    pub exp: i64,
    pub iat: i64,
}

pub fn issue(
    secret: &str,
    expires_in: i64,
    id: Uuid,
    username: &str,
    roles: &[Role],
) -> AppResult<(String, i64)> {
    let now = Utc::now().timestamp();
    let exp = now + expires_in;
    let claims = Claims {
        sub: id.to_string(),
        username: username.to_string(),
        roles: roles.to_vec(),
        exp,
        iat: now,
    };
    let key = EncodingKey::from_secret(secret.as_bytes())
        .map_err(|e| AppError::Internal(e.into()))?;
    let token = encode(&Header::new(Algorithm::HS256), &claims, &key)
        .map_err(|e| AppError::Internal(e.into()))?;
    Ok((token, expires_in))
}

/// 验签失败 / 过期 / 未知角色码 → 40100（未知角色视为 token 失效）。
pub fn verify(secret: &str, token: &str) -> AppResult<Claims> {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.required_spec_claims = ["exp".into()].into_iter().collect();
    let key = DecodingKey::from_secret(secret.as_bytes())
        .map_err(|e| AppError::Internal(e.into()))?;
    let data = decode::<Claims>(token, &key, &validation)
    .map_err(|_| {
        AppError::Unauthorized("登录已过期，请重新登录".to_string())
    })?;
    Ok(data.claims)
}
