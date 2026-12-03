import React from "react";
import { createPortal } from "react-dom";

/** 主小窗内的浮层挂载点 id（由 PopoverApp 在卡片末尾渲染）。 */
export const OVERLAY_ROOT_ID = "dp-overlay-root";

/**
 * 将时间/日期选择器等浮层渲染到主小窗卡片顶层，
 * 避免被带 transform 动画的祖先截断定位或被兄弟元素的 z-index 压住。
 */
export const OverlayPortal: React.FC<{ children: React.ReactNode }> = ({
  children,
}) => {
  const target =
    typeof document !== "undefined"
      ? document.getElementById(OVERLAY_ROOT_ID)
      : null;
  return target ? createPortal(children, target) : <>{children}</>;
};
