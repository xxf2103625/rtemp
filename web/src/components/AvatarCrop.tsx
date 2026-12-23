import { useEffect, useRef, useState } from "react";
import { Alert, Modal, Slider, Typography } from "antd";
import Cropper from "react-easy-crop";

/**
 * 头像选图后的裁剪 + 压缩弹窗。
 *
 * 为什么在浏览器里做而不是服务端：服务端只做"字节嗅探 + 落盘"，没有图像解码器
 * （引 imageproc/tiny-skia 只为把头像缩小不值）。而头像在界面上最大 64px，
 * 手机拍的 4000×3000 原图传上来纯属浪费——**原图根本不上传**，
 * 服务端收到的就已经是这张 256×256 的压缩图。
 */

/** 输出边长（像素）。界面最大 64px，2x 屏再留一倍余量足够 */
export const AVATAR_OUTPUT_PX = 256;

/** 压缩质量：0.82 以下 256px 的图开始出可见的块状噪点，以上体积涨得比质量快 */
const QUALITY = 0.82;

/** 裁剪框在**原图像素**坐标系里的位置（react-easy-crop 的 croppedAreaPixels） */
export type Area = { x: number; y: number; width: number; height: number };

/**
 * 把裁剪框收成整数正方形并夹在图内。
 *
 * 必须做：cropper 给的是浮点，带旋转时宽高还能差 1px。不夹就直接画出一个
 * 255.6×256 的源区，输出成非正方形的头像——界面按圆形显示，差 1px 就是椭圆。
 */
export function squareArea(a: Area, imgW: number, imgH: number): Area {
  const side = Math.max(1, Math.floor(Math.min(a.width, a.height, imgW, imgH)));
  return {
    x: Math.max(0, Math.min(Math.round(a.x), imgW - side)),
    y: Math.max(0, Math.min(Math.round(a.y), imgH - side)),
    width: side,
    height: side,
  };
}

const toBlob = (canvas: HTMLCanvasElement, type: string) => {
  const { promise, resolve } = Promise.withResolvers<Blob | null>();
  canvas.toBlob(resolve, type, QUALITY);
  return promise;
};

/**
 * 画成 `AVATAR_OUTPUT_PX` 见方的压缩图。
 *
 * 编码优先 WebP（同质量比 JPEG 小三成）；不支持 WebP 的浏览器里 `toBlob` 会**静默**
 * 回成 PNG，所以按 blob 的真实 type 判断，不是 webp 就再压一次 JPEG。
 * 先铺白底再画：PNG/GIF 的透明背景在 JPEG 里会变成黑底，铺白让两种编码长得一样，
 * 也省掉头像用不到的 alpha 通道。
 */
export async function renderAvatar(
  img: CanvasImageSource,
  area: Area,
  imgW: number,
  imgH: number,
): Promise<Blob> {
  const canvas = document.createElement("canvas");
  canvas.width = AVATAR_OUTPUT_PX;
  canvas.height = AVATAR_OUTPUT_PX;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("这个浏览器不支持 canvas，无法压缩头像");
  const s = squareArea(area, imgW, imgH);
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, AVATAR_OUTPUT_PX, AVATAR_OUTPUT_PX);
  ctx.imageSmoothingQuality = "high";
  ctx.drawImage(img, s.x, s.y, s.width, s.height, 0, 0, AVATAR_OUTPUT_PX, AVATAR_OUTPUT_PX);

  const webp = await toBlob(canvas, "image/webp");
  if (webp && webp.type === "image/webp") return webp;
  const jpeg = await toBlob(canvas, "image/jpeg");
  if (jpeg) return jpeg;
  throw new Error("图片压缩失败，换一张试试");
}

interface Props {
  /** 刚选中的原图；null = 关闭 */
  file: File | null;
  onCancel: () => void;
  /** 裁剪压缩完成，回一个可直接上传的 Blob（webp 或 jpeg） */
  onCropped: (blob: Blob) => void;
}

/** 选图 → 拖动/缩放选方形区域 → 确定后回压缩图。GIF 取首帧（createImageBitmap 的语义） */
export function AvatarCropModal({ file, onCancel, onCropped }: Props) {
  const [url, setUrl] = useState<string | null>(null);
  const [crop, setCrop] = useState({ x: 0, y: 0 });
  const [zoom, setZoom] = useState(1);
  const [area, setArea] = useState<Area | null>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  // bitmap 用 ref：它只是绘制源，变了不需要重画弹窗
  const bitmap = useRef<ImageBitmap | null>(null);

  // 每次换图都重置状态，并解码成**按 EXIF 转正**的 bitmap：
  // 手机竖拍的照片不转正，裁出来的位置和看到的不是一回事
  useEffect(() => {
    bitmap.current = null;
    setArea(null);
    setCrop({ x: 0, y: 0 });
    setZoom(1);
    setErr(null);
    setBusy(false);
    if (!file) {
      setUrl(null);
      return;
    }
    const u = URL.createObjectURL(file);
    setUrl(u);
    createImageBitmap(file, { imageOrientation: "from-image" })
      .then((b) => {
        bitmap.current = b;
        setSize({ w: b.width, h: b.height });
      })
      .catch(() => setErr("这张图解不开，换一张试试"));
    return () => URL.revokeObjectURL(u);
  }, [file]);

  const confirm = async () => {
    if (!bitmap.current || !area) return;
    setBusy(true);
    try {
      onCropped(await renderAvatar(bitmap.current, area, size.w, size.h));
    } catch (e) {
      setErr(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  };

  return (
    <Modal
      open={file !== null}
      title="裁剪头像"
      width={440}
      okText="用它"
      cancelText="取消"
      okButtonProps={{ loading: busy, disabled: !area || err !== null }}
      onOk={confirm}
      onCancel={onCancel}
      destroyOnHidden
    >
      {err ? (
        <Alert type="error" showIcon title={err} style={{ marginBottom: 12 }} />
      ) : (
        <>
          {/* Cropper 的容器是 position:absolute + inset:0（它自己只画选区和图片），
              所以外层必须给一个有高度的 relative 盒子。不给的话它会顶出 modal，
              把标题和按钮盖住——表现是"弹窗里没有标题栏，取消/用它浮在图片上" */}
          <div
            style={{
              position: "relative",
              height: 300,
              borderRadius: 8,
              overflow: "hidden",
              background: "var(--ant-color-fill-secondary)",
            }}
          >
            {url && (
              <Cropper
                image={url}
                crop={crop}
                zoom={zoom}
                aspect={1}
                cropShape="round"
                minZoom={1}
                maxZoom={4}
                zoomWithScroll
                restrictPosition
                onCropChange={setCrop}
                onZoomChange={setZoom}
                onCropComplete={(_area, pixels) => setArea(pixels)}
              />
            )}
          </div>
          <Slider
            min={1}
            max={4}
            step={0.01}
            value={zoom}
            onChange={setZoom}
            style={{ marginTop: 16 }}
          />
          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            拖动选位置，滚轮或滑杆缩放。保存的是 {AVATAR_OUTPUT_PX}×
            {AVATAR_OUTPUT_PX} 压缩图（WebP，不支持时用 JPEG），原图不上传；动图取第一帧。
            {size.w > 0 && ` 原图 ${size.w}×${size.h}。`}
          </Typography.Text>
        </>
      )}
    </Modal>
  );
}
