import React, { useState } from "react";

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
 * 展开结束后摘掉 `is-entering`，解除内层 overflow 裁切，焦点环与按压缩放不再被裁。
 * 间距写在内层子元素上，收起到 0 时不残留空隙。
 */
export const Collapse: React.FC<CollapseProps> = ({
  closing,
  animateIn = true,
  className,
  children,
}) => {
  const [entering, setEntering] = useState(animateIn);
  return (
    <div
      className={`dp-collapsible${className ? ` ${className}` : ""}${
        entering ? " is-entering" : ""
      }${closing ? " is-closing" : ""}`}
      onAnimationEnd={(e) => {
        if (e.target === e.currentTarget) setEntering(false);
      }}
    >
      <div className="dp-collapsible-inner">{children}</div>
    </div>
  );
};
