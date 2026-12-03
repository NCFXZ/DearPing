import { api, isTauriRuntime } from "../api";
import type { SystemAppearance, ThemeMode } from "../types";

/**
 * 系统外观接入（规范见 `UI设计规范.md` §3.6）：
 * - 系统主题色 → `--sys-accent-light / --sys-accent-dark`（及其上的文字色），由 styles.css 映射为 `--accent`；
 * - 原生窗口材质 → `<html data-backdrop="glass|solid">`；
 * - 原生窗口边框 → `<html data-frame="native|custom">`（native 时由系统绘制圆角、描边与阴影）。
 */

type Rgb = [number, number, number];

function parseHex(hex: string | null | undefined): Rgb | null {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex?.trim() ?? "");
  if (!m) return null;
  const n = parseInt(m[1], 16);
  return [(n >> 16) & 0xff, (n >> 8) & 0xff, n & 0xff];
}

function relativeLuminance([r, g, b]: Rgb): number {
  const lin = (c: number) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

/** 主题色上的文字：白字与深色字中对比度更高者。 */
function textOnAccent(rgb: Rgb): string {
  const l = relativeLuminance(rgb);
  const contrastWhite = 1.05 / (l + 0.05);
  const contrastDark = (l + 0.05) / (relativeLuminance([29, 29, 31]) + 0.05);
  return contrastWhite >= contrastDark ? "#FFFFFF" : "#1D1D1F";
}

function setAccentVar(name: string, hex: string | null | undefined): void {
  const root = document.documentElement.style;
  const rgb = parseHex(hex);
  if (!rgb) {
    root.removeProperty(`--sys-accent-${name}`);
    root.removeProperty(`--sys-on-accent-${name}`);
    return;
  }
  root.setProperty(`--sys-accent-${name}`, `rgb(${rgb.join(" ")})`);
  root.setProperty(`--sys-on-accent-${name}`, textOnAccent(rgb));
}

export function applySystemAppearance(a: SystemAppearance): void {
  // 浅色背景用偏深的主题色、深色背景用偏亮的主题色（与 Windows 11 控件一致）
  setAccentVar("light", a.accent_color_dark ?? a.accent_color);
  setAccentVar("dark", a.accent_color_light ?? a.accent_color);

  const root = document.documentElement;
  if (!isTauriRuntime()) {
    root.dataset.preview = "true";
    root.style.setProperty(
      "--preview-wallpaper",
      'url("/dev-preview/wallpaper.jpg")'
    );
  } else {
    delete root.dataset.preview;
    root.style.removeProperty("--preview-wallpaper");
  }
  root.dataset.frame = a.native_window_frame ? "native" : "custom";
  root.dataset.backdrop =
    a.window_backdrop !== "none" && !a.reduce_transparency ? "glass" : "solid";
}

export function isNativeWindowFrame(): boolean {
  return document.documentElement.dataset.frame === "native";
}

/** 应用外观主题模式：跟随系统 / 浅色 / 深色 */
export function applyThemeMode(mode: ThemeMode): void {
  const root = document.documentElement;
  if (mode === "light" || mode === "dark") {
    root.dataset.theme = mode;
  } else {
    delete root.dataset.theme;
  }
}

/**
 * 首帧渲染前读取一次系统外观；窗口重新获得焦点时刷新（用户可能改了主题色）。
 * 冷启动时 WebView 可能早于原生 setup 完成，命令会暂时失败，因此短暂重试（最多约 1s）。
 */
export async function initSystemAppearance(): Promise<void> {
  const fetchOnce = () => api.getSystemAppearance().then(applySystemAppearance);
  for (let attempt = 0; attempt < 20; attempt++) {
    try {
      await fetchOnce();
      break;
    } catch (err) {
      if (attempt === 19) console.warn("读取系统外观失败，使用默认外观", err);
      await new Promise((resolve) => setTimeout(resolve, 50));
    }
  }
  window.addEventListener("focus", () => void fetchOnce().catch(() => undefined));
}
