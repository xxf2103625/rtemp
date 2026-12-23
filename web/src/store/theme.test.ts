import { afterEach, describe, expect, it, vi } from "vitest";
import { PERSIST_KEY, resolveMode, systemPrefersDark, useTheme } from "./theme";
// ?raw：原样读进来（vite/client 带这个模块声明），不用装 @types/node
import entryHtml from "../../index.html?raw";
import bootScript from "../../public/theme-boot.js?raw";

/**
 * 主题的两条契约：
 *   1. `resolveMode` 的三态语义（跟随系统 = 交给 prefers-color-scheme）；
 *   2. `public/theme-boot.js` 那段首帧脚本与本模块的存储契约一致。脚本是手写的第二份实现
 *      （React 挂载前跑不到这里），键名或存储形状一漂移，暗色用户就会重新闪一帧亮底，
 *      而且没有任何报错。
 */

const realMatchMedia = window.matchMedia;

/** 把 OS 的明暗偏好钉成固定值（jsdom 的 matchMedia 恒 false，不 stub 就没法测跟随系统） */
function stubPrefersDark(dark: boolean) {
  window.matchMedia = ((query: string) => ({
    matches: query === "(prefers-color-scheme: dark)" ? dark : false,
    media: query,
    addEventListener() {},
    removeEventListener() {},
    addListener() {},
    removeListener() {},
    dispatchEvent: () => false,
    onchange: null,
  })) as unknown as typeof window.matchMedia;
}

afterEach(() => {
  window.matchMedia = realMatchMedia;
});

describe("resolveMode 三态", () => {
  it("固定档原样返回，不受 OS 影响", () => {
    stubPrefersDark(true);
    expect(resolveMode("light")).toBe("light");
    stubPrefersDark(false);
    expect(resolveMode("dark")).toBe("dark");
  });

  it("system 档跟着 prefers-color-scheme 走", () => {
    stubPrefersDark(true);
    expect(systemPrefersDark()).toBe(true);
    expect(resolveMode("system")).toBe("dark");
    stubPrefersDark(false);
    expect(systemPrefersDark()).toBe(false);
    expect(resolveMode("system")).toBe("light");
  });
});

describe("没有缓存时的默认档", () => {
  // 两处默认值只改一处会出现"首帧亮、挂载后闪成暗"，而且没有任何报错
  it("store 与首帧脚本都默认跟随系统", async () => {
    localStorage.removeItem(PERSIST_KEY);
    // 静态 import 拿到的是已经建好的那份 store（初始值早定下来了），看不到"没有缓存时的
    // 初始态"；重置模块注册表才会重跑一次 persist 的水合
    vi.resetModules();
    const fresh = await import("./theme");
    expect(fresh.useTheme.getState().mode).toBe("system");
    expect(bootScript).toContain('var mode = "system"');
  });
});

describe("首帧脚本与 store 的存储契约", () => {
  it("脚本读的就是 persist 的那个键", () => {
    expect(bootScript).toContain(`localStorage.getItem("${PERSIST_KEY}")`);
  });

  it("脚本认得全部三档，漏一档就会静默按亮色", () => {
    for (const mode of ["light", "dark", "system"]) {
      expect(bootScript, `theme-boot.js 没处理 ${mode}`).toContain(`=== "${mode}"`);
    }
    expect(bootScript).toContain("(prefers-color-scheme: dark)");
  });

  // CSP 是 script-src 'self'：写成内联 <script> 会被**静默**拦掉——页面照常渲染，只是每次闪白
  it("首帧脚本以同源文件挂载，index.html 里不许有内联脚本", () => {
    expect(entryHtml).toContain('<script src="/theme-boot.js"></script>');
    expect(entryHtml, "CSP script-src 'self' 会拦掉内联脚本").not.toMatch(/<script(?![^>]*\bsrc=)/);
  });

  it("store 写出的形状是 { state: { mode } }，脚本按同一路径取", () => {
    useTheme.getState().setMode("dark");
    expect(JSON.parse(localStorage.getItem(PERSIST_KEY)!).state.mode).toBe("dark");
    useTheme.getState().setMode("system");
    expect(JSON.parse(localStorage.getItem(PERSIST_KEY)!).state.mode).toBe("system");
    localStorage.removeItem(PERSIST_KEY);
  });
});
