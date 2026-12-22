use serde::{Deserialize, Serialize};

/// 代码级角色枚举：不落库、不做动态权限表（docs/AUTH.md）。
/// 新增角色 = 加枚举分支 + rank，序列化固定 snake_case。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    SuperAdmin,
    Admin,
    Viewer,
}

impl Role {
    pub const ALL: [Role; 3] = [Role::SuperAdmin, Role::Admin, Role::Viewer];

    pub fn rank(self) -> u8 {
        match self {
            Role::Viewer => 1,
            Role::Admin => 2,
            Role::SuperAdmin => 3,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Role::Viewer => "viewer",
            Role::Admin => "admin",
            Role::SuperAdmin => "super_admin",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Role::Viewer => "访客",
            Role::Admin => "管理员",
            Role::SuperAdmin => "超级管理员",
        }
    }

    pub fn parse(s: &str) -> Option<Role> {
        Role::ALL.into_iter().find(|r| r.code() == s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serde_roundtrip_snake_case() {
        assert_eq!(
            serde_json::to_string(&Role::SuperAdmin).unwrap(),
            "\"super_admin\""
        );
        assert_eq!(
            serde_json::from_str::<Role>("\"viewer\"").unwrap(),
            Role::Viewer
        );
        assert!(serde_json::from_str::<Role>("\"root\"").is_err());
    }

    #[test]
    fn parse_matches_serde() {
        for r in Role::ALL {
            assert_eq!(Role::parse(r.code()), Some(r));
        }
        assert_eq!(Role::parse("unknown"), None);
    }

    #[test]
    fn rank_strictly_ordered() {
        assert!(Role::Viewer.rank() < Role::Admin.rank());
        assert!(Role::Admin.rank() < Role::SuperAdmin.rank());
    }
}
