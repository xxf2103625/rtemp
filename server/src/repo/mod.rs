//! 内存用户存储（骨架阶段）：数据库设计暂缓后，此处换成 sqlx 实现，
//! 方法签名即仓储接缝，调用方不动。

use std::collections::HashMap;
use std::sync::RwLock;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::auth::Role;

#[derive(Debug, Clone)]
pub struct UserRec {
    pub id: Uuid,
    pub username: String,
    pub nickname: String,
    pub avatar: Option<String>,
    pub password_hash: String,
    pub roles: Vec<Role>,
    /// 1 启用 0 停用
    pub status: i8,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Default)]
struct Inner {
    by_id: HashMap<Uuid, UserRec>,
    name_index: HashMap<String, Uuid>,
}

#[derive(Default)]
pub struct UserStore {
    inner: RwLock<Inner>,
}

pub fn hash_password(password: &str) -> String {
    use argon2::{Argon2, PasswordHasher};

    // argon2 0.6：内部自动生成随机 salt
    Argon2::default()
        .hash_password(password.as_bytes())
        .expect("argon2 hash")
        .to_string()
}

fn verify_password(password: &str, hash: &str) -> bool {
    use argon2::{Argon2, PasswordHash, PasswordVerifier};

    PasswordHash::new(hash)
        .map(|parsed| {
            Argon2::default()
                .verify_password(password.as_bytes(), &parsed)
                .is_ok()
        })
        .unwrap_or(false)
}

impl UserStore {
    /// 种子账号（骨架演示用，DB 落地后随迁移写入）：
    /// admin/admin123（super_admin）、viewer/viewer123（viewer）
    pub fn seed() -> Self {
        let store = Self::default();
        store.insert(UserRec {
            username: "admin".into(),
            nickname: "超级管理员".into(),
            password_hash: hash_password("admin123"),
            roles: vec![Role::SuperAdmin],
            ..new_rec()
        });
        store.insert(UserRec {
            username: "viewer".into(),
            nickname: "访客".into(),
            password_hash: hash_password("viewer123"),
            roles: vec![Role::Viewer],
            ..new_rec()
        });
        store
    }

    pub fn find_by_username(&self, username: &str) -> Option<UserRec> {
        let inner = self.inner.read().unwrap();
        inner
            .name_index
            .get(username)
            .and_then(|id| inner.by_id.get(id))
            .cloned()
    }

    pub fn find_by_id(&self, id: Uuid) -> Option<UserRec> {
        self.inner.read().unwrap().by_id.get(&id).cloned()
    }

    /// 全量快照，调用方负责过滤/排序/分页（数据量小，骨架够用）
    pub fn list(&self) -> Vec<UserRec> {
        let mut list: Vec<UserRec> = self.inner.read().unwrap().by_id.values().cloned().collect();
        list.sort_by_key(|r| std::cmp::Reverse(r.created_at));
        list
    }

    pub fn total(&self) -> u64 {
        self.inner.read().unwrap().by_id.len() as u64
    }

    pub fn insert(&self, mut rec: UserRec) -> Uuid {
        if rec.id.is_nil() {
            rec.id = Uuid::new_v4();
        }
        let id = rec.id;
        let mut inner = self.inner.write().unwrap();
        inner.name_index.insert(rec.username.clone(), id);
        inner.by_id.insert(id, rec);
        id
    }

    pub fn update(&self, id: Uuid, f: impl FnOnce(&mut UserRec)) -> Option<UserRec> {
        let mut inner = self.inner.write().unwrap();
        let rec = inner.by_id.get_mut(&id)?;
        f(rec);
        rec.updated_at = Utc::now();
        Some(rec.clone())
    }

    pub fn remove(&self, id: Uuid) -> bool {
        let mut inner = self.inner.write().unwrap();
        match inner.by_id.remove(&id) {
            Some(rec) => {
                inner.name_index.remove(&rec.username);
                true
            }
            None => false,
        }
    }

    pub fn verify_login(&self, username: &str, password: &str) -> Option<UserRec> {
        let rec = self.find_by_username(username)?;
        verify_password(password, &rec.password_hash).then_some(rec)
    }
}

pub fn new_rec() -> UserRec {
    let now = Utc::now();
    UserRec {
        id: Uuid::nil(),
        username: String::new(),
        nickname: String::new(),
        avatar: None,
        password_hash: String::new(),
        roles: Vec::new(),
        status: 1,
        created_at: now,
        updated_at: now,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_verify_roundtrip() {
        let h = hash_password("admin123");
        eprintln!("hash = {h}");
        assert!(verify_password("admin123", &h), "verify own hash");
        assert!(!verify_password("wrong", &h));
    }
}

#[cfg(test)]
mod seed_tests {
    use super::*;

    #[test]
    fn seed_login_works() {
        let s = UserStore::seed();
        let rec = s.find_by_username("admin");
        assert!(rec.is_some(), "find_by_username failed");
        assert!(s.verify_login("admin", "admin123").is_some(), "verify_login failed");
    }
}
