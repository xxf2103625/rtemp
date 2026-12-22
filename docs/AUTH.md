# 权限抽象设计（Rust / axum 0.8.9）

> 颗粒度 = role。角色是**代码级枚举**，不落库、不做动态权限表；登录与用户数据落库设计见 `docs/DB.md`。

## 模型

三层，全部纯内存可单测：

```
Role(枚举, 带层级 rank)  →  RoleSet(用户所持角色集, allows 判定)  →  AuthUser/中间件(接线)
```

- 授权判定 = 层级比较：`用户任一角色 rank >= 要求 rank` 即通过；`super_admin` 为顶，恒通过。
- 角色集合中低阶角色被高阶自然覆盖，无需并集特判。

## 1. Role 枚举

```rust
// src/auth/role.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    SuperAdmin, // 超级管理员
    Admin,      // 管理员
    Viewer,     // 访客
}

impl Role {
    pub const ALL: [Role; 3] = [Role::SuperAdmin, Role::Admin, Role::Viewer];

    pub fn rank(self) -> u8 {
        match self { Role::Viewer => 1, Role::Admin => 2, Role::SuperAdmin => 3 }
    }
    pub fn code(self) -> &'static str { serde 同源，snake_case }
    pub fn name(self) -> &'static str { "访客" | "管理员" | "超级管理员" }
    pub fn parse(s: &str) -> Option<Role> { 遍历 ALL 比 code }
}
```

- `GET /api/roles` 直接由 `Role::ALL` 映射生成，字典与鉴权同源。
- 新增角色 = 加一个枚举分支 + rank，编译期穷尽检查兜住所有 match。

## 2. 判定抽象

```rust
// src/auth/access.rs
pub trait Access {
    fn allows(&self, required: Role) -> bool;
    fn max_rank(&self) -> u8;
}

impl Access for [Role] {
    fn allows(&self, required: Role) -> bool {
        self.iter().any(|r| r.rank() >= required.rank())
    }
    fn max_rank(&self) -> u8 { self.iter().map(Role::rank).max().unwrap_or(0) }
}
```

`Access` 是稳定接缝：将来若改动态角色表，只需为新类型实现该 trait，调用方不动。

跨资源约束（API.md 里"不能改自己角色""不能删 super_admin"等）用同一批原语表达，在 handler 内判定：

```rust
impl AuthUser {
    pub fn is_super(&self) -> bool { self.max_rank() >= Role::SuperAdmin.rank() }
    pub fn outranks(&self, target: &[Role]) -> bool { self.max_rank() > target.max_rank() }
}
```

## 3. 提取器与中间件

```rust
// src/auth/guard.rs —— 从 Authorization: Bearer 解析并验签
pub struct AuthUser { pub id: Uuid, pub username: String, pub roles: Vec<Role> }

// 解析只活在中间件里（私有 auth_from_parts），AuthUser 不实现 FromRequestParts：
// 否则 handler 直接以 AuthUser 作提取器会认证成功却跳过 RequiredRole 判定。
// 缺失/验签失败/过期 → AppError::Unauthorized(40100)
// roles 反序列化为 Vec<Role>，未知角色码视为 token 失效 → 40100
```

角色编入 JWT claims（`sub` + `roles`），鉴权全程无 DB——每请求一次 DB 读对模版不值当。即时吊销用**进程内黑名单**补上，热路径仍然不查库（`src/auth/revoke.rs`）：

- **机制**：`user_id -> 吊销时刻`；中间件验签后比对 `token.iat <= 吊销时刻` → 40100。吊销之后重新登录拿到的新 token（`iat` 更大）自动放行，无需清理条目。
- **条目 TTL = JWT 有效期**（`jwt_expires_in`）：最晚受害的是"与吊销同一秒签发"那枚，它在 `吊销时刻 + expires_in` 自然过期——这就是 TTL 的**紧确界**，没有再压缩的余地；想缩小缓存只能缩短 token 有效期本身。内存上界 = 一个 token 生命周期内被吊销过的用户数（每人 ~24B）。
- **回收不需要后台任务，但确实是时间驱动的**：`revoke`（低频管理操作）顺手清一次，请求路径每 `TTL/4`（上限 1h）清一次，CAS 保证同一周期只有一个线程执行。所以"被吊销后再没来过请求"的用户条目也会随时间释放，不必等本人再出现。
- **热路径只取读锁**：`is_revoked` 判定本身不删条目（删除只发生在回收里），鉴权这种每请求必经的路径不为回收付写锁成本。
- **触发吊销**：停用、本人改密、管理员重置密码、角色变更、删除。**自助改昵称/头像不吊销**（纯展示字段，否则每次编辑都掉线）。
- **生效范围 = 全部接口**（不再依赖 `/auth/me` 收敛）；`/auth/me` 的查库校验保留为二次兜底。
- **已知边界**（`iat` 秒级粒度的固有代价，非实现缺陷）：与吊销同秒签发的 token 一并判失效（同秒内刚登录会被多踢一次，重登即好）；黑名单是进程内状态，**重启清空**，重启前被吊销的 token 重新可用直到自然过期；多副本部署各副本缓存独立（模版按单实例设计，同 `SharedBiz`）。要跨副本共享才需要引入 `token_version` 列或外部缓存。

路由级要求用扩展位声明，全局只挂一个鉴权中间件：

```rust
// src/auth/guard.rs
pub struct RequiredRole(pub Role);

pub fn required_role(role: Role) -> tower::util::layer::Layer... {
    // 向请求 extensions 插入 RequiredRole(role)
}

// 中间件（挂在认证 Router 的 route_layer 上，先于业务 handler）
async fn auth_middleware(mut req, state, next) -> Response {
    let user = AuthUser::from_request_parts(&mut parts, &state).await?; // 401
    if let Some(RequiredRole(r)) = parts.extensions.get::<RequiredRole>() {
        if !user.roles.allows(*r) { return forbidden(40300); }          // 403
    }
    req.extensions_mut().insert(user); // handler 直接以 Extension<AuthUser> 取用
    next.run(req).await
}
```

挂载（axum 0.8 语法，路径参数 `{id}`）。**层序敏感**：`required_role` 必须包在 auth 中间件**之外**（先 `route_layer(auth)` 再 `layer(required_role)`），否则中间件读 `RequiredRole` 扩展位时尚未写入，角色判定会被整体跳过（冒烟实测过这个坑）：

```rust
let auth_layer = from_fn_with_state(state.clone(), auth_middleware);

let plain_authed = Router::new()
    .route("/auth/me", get(me)) // ...其余仅需登录态的路由
    .route_layer(auth_layer.clone());

let admin_routes = Router::new()
    .route("/users", get(list).post(create))
    .route("/users/{id}", put(update).delete(remove))
    .route("/users/{id}/password", put(reset_password))
    .route_layer(auth_layer)             // 内层：先写扩展位的判定发生在它之后
    .layer(required_role(Role::Admin));  // 外层：先插入 RequiredRole

let app = Router::new()
    .route("/api/health", get(health))
    .route("/api/auth/login", post(login))
    .nest("/api", plain_authed.merge(admin_routes))
    .with_state(state);
```

## 4. 前端镜像

```ts
// web/src/auth/role.ts —— 与 Rust Role 手工同步，改动必须两边同改
export type RoleCode = "super_admin" | "admin" | "viewer";
export const ROLE_RANK: Record<RoleCode, number> = { viewer: 1, admin: 2, super_admin: 3 };
export const allows = (roles: RoleCode[], required: RoleCode) =>
  roles.some(r => ROLE_RANK[r] >= ROLE_RANK[required]);
```

`<Auth roles={["admin"]}>` 内部即调 `allows`。

## 5. 测试面

- `Role::parse` 与 serde 双向：未知码必须失败。
- `allows` 边界：空集合、同 rank、跨 rank、super 恒真。
- 中间件：无头 401 / 坏签名 401 / 过期 401 / 角色不足 403 / 通过时 handler 能取到 `AuthUser`。
- 以上已由 `api/mod.rs` 的 `http_tests`（内存仓储 + `Router::oneshot`）落地：含"层序写反则 viewer 打 admin 路由会变 200"这条回归钉死、未知角色码 token → 401、停用账号 `/auth/me` → 401、本人改密必须验旧口令。
- 吊销语义：`auth/revoke.rs` 单测覆盖边界秒、TTL 到期回收、吊销不牵连他人；`http_tests` 覆盖"停用/重置密码后旧 token 打任意接口 401""新登录不受牵连""本人改密自吊销"。
