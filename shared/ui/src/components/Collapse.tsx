import React, { useEffect, useRef, useState } from "react";
import { MOTION, prefersReducedMotion } from "../utils/motion";

interface CollapseProps {
  /** 出场中（配合 usePresence / usePresenceList 的 closing）：高度 1fr→0fr + 淡出 */
  closing: boolean;
  /** 挂载时是否播放展开（高度 0fr→1fr + 淡入）；随页面一起出现的内容可关掉 */
  animateIn?: boolean;
  className?: string;
  children: React.ReactNode;
}

/**
 * 高度折叠容器（UI设计规范 §10.2「提示出现 / 删除条目」，§13「折叠」）。
 * 使用可逆 CSS transition（grid-template-rows + opacity）：展开中途关闭时直接从当前高度顺滑折回。
 * 展开结束后摘掉 `is-animating`，解除内层 overflow 裁切，焦点环与按压缩放不再被裁。
 * 间距写在内层子元素上，收起到 0 时不残留空隙。
 */
export const Collapse: React.FC<CollapseProps> = ({
  closing,
  animateIn = true,
  className,
  children,
}) => {
  const [shouldAnimateIn] = useState(() => animateIn && !prefersReducedMotion());
  const [collapsed, setCollapsed] = useState(shouldAnimateIn);
  const [animating, setAnimating] = useState(shouldAnimateIn);
  const prevClosingRef = useRef(closing);

  useEffect(() => {
    if (!shouldAnimateIn) return;
    let raf1 = 0;
    let raf2 = 0;
    let fallback: number | undefined;
    raf1 = requestAnimationFrame(() => {
      raf2 = requestAnimationFrame(() => {
        setCollapsed(false);
        fallback = window.setTimeout(() => setAnimating(false), MOTION.enter + 80);
      });
    });
    return () => {
      cancelAnimationFrame(raf1);
      cancelAnimationFrame(raf2);
      window.clearTimeout(fallback);
    };
  }, [shouldAnimateIn]);

  // 关闭中途重新打开时，重新挂上 is-animating 保持裁切直至回弹展开结束
  useEffect(() => {
    const wasClosing = prevClosingRef.current;
    prevClosingRef.current = closing;
    if (!wasClosing || closing || prefersReducedMotion()) return;
    setAnimating(true);
    const fallback = window.setTimeout(() => setAnimating(false), MOTION.enter + 80);
    return () => window.clearTimeout(fallback);
  }, [closing]);

  return (
    <div
      className={`dp-collapsible${className ? ` ${className}` : ""}${
        collapsed ? " is-collapsed" : ""
      }${animating ? " is-animating" : ""}${closing ? " is-closing" : ""}`}
      onTransitionEnd={(e) => {
        if (e.target === e.currentTarget && e.propertyName === "grid-template-rows") {
          setAnimating(false);
        }
      }}
    >
      <div className="dp-collapsible-inner">{children}</div>
    </div>
  );
};
