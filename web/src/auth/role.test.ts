import { describe, expect, it } from "vitest";
import { allows, ROLE_RANK } from "./role";
import type { RoleCode } from "./role";

// 与 Rust Role::allows 必须一致：rank >= 即通过，super_admin 恒真（rank 最高）。
// 这里钉死语义，前端改动若与后端漂移，此表先红。
describe("allows（role 颗粒度）", () => {
  const cases: Array<[RoleCode[], RoleCode, boolean]> = [
    [["viewer"], "viewer", true],
    [["viewer"], "admin", false],
    [["viewer"], "super_admin", false],
    [["admin"], "viewer", true],
    [["admin"], "admin", true],
    [["admin"], "super_admin", false],
    [["super_admin"], "viewer", true],
    [["super_admin"], "admin", true],
    [["super_admin"], "super_admin", true],
    // 空角色集不通过任何要求
    [[], "viewer", false],
    [[], "admin", false],
    // 多角色取最高 rank
    [["viewer", "admin"], "admin", true],
    [["viewer", "admin"], "super_admin", false],
  ];
  for (const [roles, required, want] of cases) {
    it(`${JSON.stringify(roles)} allows ${required} -> ${want}`, () => {
      expect(allows(roles, required)).toBe(want);
    });
  }

  it("rank 顺序 viewer < admin < super_admin", () => {
    expect(ROLE_RANK.viewer).toBeLessThan(ROLE_RANK.admin);
    expect(ROLE_RANK.admin).toBeLessThan(ROLE_RANK.super_admin);
  });
});
