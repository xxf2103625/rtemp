import { describe, expect, it } from "vitest";
import { squareArea } from "./AvatarCrop";

// 只测坐标换算这一层：canvas 编码在 jsdom 里没有实现（getContext 返回 null），
// 而真正会咬人的正是源区算错——非正方形输出=椭圆头像，越界=图边上一圈透明/黑边。
describe("squareArea", () => {
  it("浮点裁剪框收成整数正方形", () => {
    expect(squareArea({ x: 10.4, y: 20.6, width: 100.7, height: 100.2 }, 800, 600)).toEqual({
      x: 10,
      y: 21,
      width: 100,
      height: 100,
    });
  });

  it("带旋转时宽高差 1px 也只取短边", () => {
    const s = squareArea({ x: 0, y: 0, width: 300, height: 297.5 }, 800, 600);
    expect(s).toEqual({ x: 0, y: 0, width: 297, height: 297 });
  });

  it("贴到右下角的框夹回图内", () => {
    // 800×600 里取 60 见方：x 最大 740、y 最大 540，越界部分 drawImage 会画成空白
    expect(squareArea({ x: 760.2, y: 560.9, width: 60, height: 60 }, 800, 600)).toEqual({
      x: 740,
      y: 540,
      width: 60,
      height: 60,
    });
  });

  it("框比图还大时按图收口（源区不能超出原图）", () => {
    expect(squareArea({ x: 0, y: 0, width: 2000, height: 2000 }, 640, 480)).toEqual({
      x: 0,
      y: 0,
      width: 480,
      height: 480,
    });
  });

  it("极小框至少留 1px，不退化成 0 尺寸", () => {
    expect(squareArea({ x: 3, y: 4, width: 0.4, height: 0.4 }, 100, 100)).toEqual({
      x: 3,
      y: 4,
      width: 1,
      height: 1,
    });
  });
});
