import { api, isTauriRuntime } from "../api";
import type { SystemAppearance, ThemeMode } from "../types";
import { accentRgbCss, createAccentPalette, type AccentTheme } from "./accentPalette";

/**
 * 系统外观接入（规范见 `UI设计规范.md` §3.6）：
 * - 系统主题色保留给 `--accent`；有底色的控件使用单独校验过对比度的 fill / gradient / hover 与文字色；
 * - 原生窗口材质 → `<html data-backdrop="glass|solid">`；
 * - 原生窗口边框 → `<html data-frame="native|custom">`（native 时由系统绘制圆角、描边与阴影）。
 */

function setAccentVar(name: AccentTheme, hex: string | null | undefined): void {
  const root = document.documentElement.style;
  const palette = createAccentPalette(hex, name);
  if (!palette) {
    for (const token of ["accent", "accent-fill", "accent-gradient", "accent-hover", "on-accent"]) {
      root.removeProperty(`--sys-${token}-${name}`);
    }
    return;
  }
  root.setProperty(`--sys-accent-${name}`, accentRgbCss(palette.accent));
  root.setProperty(`--sys-accent-fill-${name}`, accentRgbCss(palette.fill));
  root.setProperty(`--sys-accent-gradient-${name}`, accentRgbCss(palette.gradient));
  root.setProperty(`--sys-accent-hover-${name}`, accentRgbCss(palette.hover));
  root.setProperty(`--sys-on-accent-${name}`, palette.text);
}

export function applySystemAppearance(a: SystemAppearance): void {
  // 浅色背景用偏深的主题色、深色背景用偏亮的主题色（与 Windows 11 控件一致）
  setAccentVar("light", a.accent_color_dark ?? a.accent_color);
  setAccentVar("dark", a.accent_color_light ?? a.accent_color);

  const root = document.documentElement;
  if (a.platform) root.dataset.platform = a.platform;
  else delete root.dataset.platform;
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
  root.dataset.captureProtection = a.popup_capture_supported === false ? "unsupported" : "supported";
  root.dataset.screenShareSuppression = a.screen_share_suppression_supported === false ? "unsupported" : "supported";
  root.dataset.autostartSupported = a.autostart_supported === false ? "unsupported" : "supported";
  root.dataset.globalShortcutSupported = a.global_shortcut_supported === false ? "unsupported" : "supported";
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
