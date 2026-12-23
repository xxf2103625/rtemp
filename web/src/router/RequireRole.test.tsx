import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { MemoryRouter, Route, Routes } from "react-router";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import RequireRole from "./RequireRole";
import { useAuth } from "../store/auth";
import type { RoleCode, UserMe } from "../api/types";

declare global {
  var IS_REACT_ACT_ENVIRONMENT: boolean;
}

let host: HTMLDivElement;
let root: Root;

function user(roles: RoleCode[]): UserMe {
  return {
    id: "11111111-1111-4111-8111-111111111111",
    username: "u",
    nickname: "U",
    avatar: null,
    roles,
    created_at: "2026-12-23T00:00:00+08:00",
  };
}

/** 在 /system/users（meta 里要求 admin+）这一条路由上渲染守卫 */
function visit(roles: RoleCode[]) {
  useAuth.setState({ user: user(roles) });
  act(() =>
    root.render(
      <MemoryRouter initialEntries={["/system/users"]}>
        <Routes>
          <Route
            path="/system/users"
            element={
              <RequireRole>
                <div>用户管理页</div>
              </RequireRole>
            }
          />
        </Routes>
      </MemoryRouter>,
    ),
  );
}

beforeEach(() => {
  globalThis.IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  useAuth.setState({ user: null });
});

describe("RequireRole", () => {
  it("角色不够时渲染 403 页，页面本体不进 DOM", () => {
    visit(["viewer"]);
    expect(host.textContent).toContain("403");
    expect(host.textContent).not.toContain("用户管理页");
  });

  // 层级判定漏了的话，admin 也会被挡在门外，这条就是那条保险
  it("角色够（含更高的 super_admin）时照常渲染", () => {
    visit(["admin"]);
    expect(host.textContent).toContain("用户管理页");
    act(() => root.unmount());
    root = createRoot(host);
    visit(["super_admin"]);
    expect(host.textContent).toContain("用户管理页");
  });
});
