use super::role::Role;

/// 授权判定抽象：所持角色任一 rank 达标即通过。
/// 将来若换动态角色表，为新类型实现本 trait 即可，调用方不动。
pub trait Access {
    fn allows(&self, required: Role) -> bool;
    fn max_rank(&self) -> u8;
}

impl Access for [Role] {
    fn allows(&self, required: Role) -> bool {
        self.iter().any(|r| r.rank() >= required.rank())
    }

    fn max_rank(&self) -> u8 {
        self.iter().map(|r| r.rank()).max().unwrap_or(0)
    }
}

impl Access for Vec<Role> {
    fn allows(&self, required: Role) -> bool {
        self.as_slice().allows(required)
    }

    fn max_rank(&self) -> u8 {
        self.as_slice().max_rank()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_never_allows() {
        assert!(!Vec::<Role>::new().allows(Role::Viewer));
        assert_eq!(Vec::<Role>::new().max_rank(), 0);
    }

    #[test]
    fn same_rank_allows() {
        assert!(vec![Role::Admin].allows(Role::Admin));
    }

    #[test]
    fn higher_rank_allows_lower_requirement() {
        assert!(vec![Role::SuperAdmin].allows(Role::Admin));
        assert!(vec![Role::Admin].allows(Role::Viewer));
    }

    #[test]
    fn lower_rank_denied() {
        assert!(!vec![Role::Viewer].allows(Role::Admin));
        assert!(!vec![Role::Admin].allows(Role::SuperAdmin));
    }

    #[test]
    fn any_role_in_set_counts() {
        assert!(vec![Role::Viewer, Role::Admin].allows(Role::Admin));
        assert_eq!(vec![Role::Viewer, Role::SuperAdmin].max_rank(), 3);
    }
}
