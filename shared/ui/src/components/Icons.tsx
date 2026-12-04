import React from "react";

/**
 * 统一图标集：采用微软官方 Fluent UI System Icons（@fluentui/svg-icons，MIT License）。
 * 16px Regular（12–16px 场景）/ 20px Regular（18–20px 场景）/ 16px Filled（月亮标识），统一 currentColor。
 * 规范见根目录 `UI设计规范.md` §8.1：禁止使用文字字形充当图标。
 */
interface IconProps {
  size?: number;
  /** 保留可选属性以兼容旧调用点；Fluent 图标采用官方填充路径渲染。 */
  strokeWidth?: number;
  className?: string;
}

const FluentSvg: React.FC<
  IconProps & { viewBox?: string; children: React.ReactNode }
> = ({ size = 16, viewBox = "0 0 16 16", className, children }) => (
  <svg
    width={size}
    height={size}
    viewBox={viewBox}
    fill="currentColor"
    className={className}
    aria-hidden="true"
    focusable="false"
  >
    {children}
  </svg>
);

/** Fluent: chevron_left_16_regular */
export const IconChevronLeft: React.FC<IconProps> = (p) => (
  <FluentSvg {...p}>
    <path d="M10.35 3.15c.2.2.2.5 0 .7L6.21 8l4.14 4.15a.5.5 0 0 1-.7.7l-4.5-4.5a.5.5 0 0 1 0-.7l4.5-4.5c.2-.2.5-.2.7 0" />
  </FluentSvg>
);

/** Fluent: chevron_right_16_regular */
export const IconChevronRight: React.FC<IconProps> = (p) => (
  <FluentSvg {...p}>
    <path d="M5.65 3.15a.5.5 0 0 0 0 .7L9.79 8l-4.14 4.15a.5.5 0 0 0 .7.7l4.5-4.5a.5.5 0 0 0 0-.7l-4.5-4.5a.5.5 0 0 0-.7 0" />
  </FluentSvg>
);

/** Fluent: chevron_down_16_regular */
export const IconChevronDown: React.FC<IconProps> = (p) => (
  <FluentSvg {...p}>
    <path d="M3.15 5.65c.2-.2.5-.2.7 0L8 9.79l4.15-4.14a.5.5 0 0 1 .7.7l-4.5 4.5a.5.5 0 0 1-.7 0l-4.5-4.5a.5.5 0 0 1 0-.7" />
  </FluentSvg>
);

/** Fluent: dismiss_16_regular */
export const IconClose: React.FC<IconProps> = (p) => (
  <FluentSvg {...p}>
    <path d="m2.59 2.72.06-.07a.5.5 0 0 1 .63-.06l.07.06L8 7.29l4.65-4.64a.5.5 0 0 1 .7.7L8.71 8l4.64 4.65c.18.17.2.44.06.63l-.06.07a.5.5 0 0 1-.63.06l-.07-.06L8 8.71l-4.65 4.64a.5.5 0 0 1-.7-.7L7.29 8 2.65 3.35a.5.5 0 0 1-.06-.63l.06-.07z" />
  </FluentSvg>
);

/** Fluent: add_16_regular */
export const IconPlus: React.FC<IconProps> = (p) => (
  <FluentSvg {...p}>
    <path d="M8 2c.28 0 .5.22.5.5v5h5a.5.5 0 0 1 0 1h-5v5a.5.5 0 0 1-1 0v-5h-5a.5.5 0 0 1 0-1h5v-5c0-.28.22-.5.5-.5" />
  </FluentSvg>
);

/** Fluent: more_horizontal_16_regular */
export const IconMore: React.FC<IconProps> = (p) => (
  <FluentSvg {...p}>
    <path d="M5 8a1 1 0 1 1-2 0 1 1 0 0 1 2 0m4 0a1 1 0 1 1-2 0 1 1 0 0 1 2 0m3 1a1 1 0 1 0 0-2 1 1 0 0 0 0 2" />
  </FluentSvg>
);

/** Fluent: checkmark_16_regular */
export const IconCheck: React.FC<IconProps> = (p) => (
  <FluentSvg {...p}>
    <path d="M13.86 3.66a.5.5 0 0 1-.02.7l-7.93 7.48a.6.6 0 0 1-.84-.02L2.4 9.1a.5.5 0 0 1 .72-.7l2.4 2.44 7.65-7.2a.5.5 0 0 1 .7.02" />
  </FluentSvg>
);

/** Fluent: checkmark_circle_20_regular */
export const IconCheckCircle: React.FC<IconProps> = (p) => (
  <FluentSvg viewBox="0 0 20 20" {...p}>
    <path d="M10 2a8 8 0 1 1 0 16 8 8 0 0 1 0-16m0 1a7 7 0 1 0 0 14 7 7 0 0 0 0-14m3.36 4.65c.17.17.2.44.06.63l-.06.07-4 4a.5.5 0 0 1-.64.07l-.07-.06-2-2a.5.5 0 0 1 .63-.77l.07.06L9 11.3l3.65-3.65c.2-.2.51-.2.7 0" />
  </FluentSvg>
);

/** Fluent: subtract_circle_20_regular */
export const IconMinusCircle: React.FC<IconProps> = (p) => (
  <FluentSvg viewBox="0 0 20 20" {...p}>
    <path d="M6 10c0-.28.22-.5.5-.5h7a.5.5 0 0 1 0 1h-7A.5.5 0 0 1 6 10m4 8a8 8 0 1 0 0-16 8 8 0 0 0 0 16m0-1a7 7 0 1 1 0-14 7 7 0 0 1 0 14" />
  </FluentSvg>
);

/** Fluent: text_bullet_list_16_regular */
export const IconList: React.FC<IconProps> = (p) => (
  <FluentSvg {...p}>
    <path d="M2 4.5a1 1 0 1 0 0-2 1 1 0 0 0 0 2M2 9a1 1 0 1 0 0-2 1 1 0 0 0 0 2m1 3.5a1 1 0 1 1-2 0 1 1 0 0 1 2 0M5.5 3a.5.5 0 0 0 0 1h9a.5.5 0 0 0 0-1zM5 8c0-.28.22-.5.5-.5h9a.5.5 0 0 1 0 1h-9A.5.5 0 0 1 5 8m.5 4a.5.5 0 0 0 0 1h9a.5.5 0 0 0 0-1z" />
  </FluentSvg>
);

/** Fluent: clock_16_regular */
export const IconClock: React.FC<IconProps> = (p) => (
  <FluentSvg {...p}>
    <path d="M2 8a6 6 0 1 1 12 0A6 6 0 0 1 2 8m6-7a7 7 0 1 0 0 14A7 7 0 0 0 8 1m0 3.5a.5.5 0 0 0-1 0v4c0 .28.22.5.5.5h3a.5.5 0 0 0 0-1H8z" />
  </FluentSvg>
);

/** Fluent: settings_16_regular */
export const IconSettings: React.FC<IconProps> = (p) => (
  <FluentSvg {...p}>
    <path d="M8 6a2 2 0 1 0 0 4 2 2 0 0 0 0-4M7 8a1 1 0 1 1 2 0 1 1 0 0 1-2 0m3.62-3.6a.7.7 0 0 1-.83-.57l-.26-1.42a.4.4 0 0 0-.27-.28 6 6 0 0 0-2.52 0 .4.4 0 0 0-.27.29L6.2 3.83l-.03.11a.7.7 0 0 1-.9.43L3.9 3.88a.4.4 0 0 0-.38.1q-.86.96-1.26 2.17-.06.23.1.38l1.1.93a.7.7 0 0 1 0 1.08l-1.1.93q-.16.16-.1.38.4 1.21 1.26 2.17.17.16.38.1l1.36-.49.11-.03a.7.7 0 0 1 .83.57l.26 1.41q.05.23.27.29a6 6 0 0 0 2.52 0 .4.4 0 0 0 .27-.29l.26-1.41.03-.11a.7.7 0 0 1 .9-.43l1.37.49q.21.06.38-.1.86-.96 1.26-2.17a.4.4 0 0 0-.1-.38l-1.1-.93-.09-.08a.7.7 0 0 1 .08-1l1.1-.93q.18-.16.11-.38-.4-1.21-1.26-2.17a.4.4 0 0 0-.38-.1l-1.36.49zM4 4.98l.94.33a1.7 1.7 0 0 0 2.25-1.3l.18-.97a5 5 0 0 1 1.26 0l.18.97a1.7 1.7 0 0 0 2.25 1.3l.94-.33q.39.5.63 1.08l-.75.64a1.7 1.7 0 0 0 0 2.6l.75.64q-.24.59-.63 1.08l-.94-.33a1.7 1.7 0 0 0-2.25 1.3l-.18.97a5 5 0 0 1-1.26 0l-.18-.97a1.7 1.7 0 0 0-2.25-1.3l-.94.33q-.39-.5-.63-1.08l.75-.64a1.7 1.7 0 0 0 0-2.6l-.75-.64q.24-.58.63-1.08" />
  </FluentSvg>
);

/** Fluent: weather_moon_16_filled */
export const IconMoon: React.FC<IconProps> = (p) => (
  <FluentSvg {...p}>
    <path d="M8 1a7 7 0 1 1-6.46 9.7A.5.5 0 0 1 2 10a6 6 0 0 0 5.53-8.3A.5.5 0 0 1 8 1" />
  </FluentSvg>
);

/** Fluent: arrow_reply_16_regular */
export const IconReply: React.FC<IconProps> = (p) => (
  <FluentSvg {...p}>
    <path d="M5.65 2.65L2.15 6.15a.5.5 0 0 0 0 .7l3.5 3.5a.5.5 0 0 0 .7-.7L3.71 7H9.5A3.5 3.5 0 0 1 13 10.5v2a.5.5 0 0 0 1 0v-2A4.5 4.5 0 0 0 9.5 6H3.71l2.64-2.65a.5.5 0 0 0-.7-.7Z" />
  </FluentSvg>
);

/** Fluent: send_16_filled */
export const IconSend: React.FC<IconProps> = (p) => (
  <FluentSvg {...p}>
    <path d="M1.72 2.05a.75.75 0 0 1 .81-.08l11.9 5.36a.75.75 0 0 1 0 1.34l-11.9 5.36a.75.75 0 0 1-1.03-.88L2.88 8.8a.5.5 0 0 1 .42-.35l5.45-.45-5.45-.45a.5.5 0 0 1-.42-.35L1.5 2.85a.75.75 0 0 1 .22-.8Z" />
  </FluentSvg>
);

/** Fluent: arrow_download_16_regular */
export const IconDownload: React.FC<IconProps> = (p) => (
  <FluentSvg {...p}>
    <path d="M3.5 13h9a.5.5 0 0 1 .09 1H3.5a.5.5 0 0 1-.09-1zh9zM7.91 1H8a.5.5 0 0 1 .5.41v8.89l2.68-2.69a.5.5 0 0 1 .64-.06l.07.06c.17.17.2.44.06.64l-.06.07-3.54 3.53a.5.5 0 0 1-.63.06l-.07-.06L4.1 8.32a.5.5 0 0 1 .64-.77l.07.06L7.5 10.3V1.5a.5.5 0 0 1 .41-.5H8z" />
  </FluentSvg>
);

/** Fluent: arrow_clockwise_16_regular（安装并重新打开） */
export const IconArrowClockwise: React.FC<IconProps> = (p) => (
  <FluentSvg {...p}>
    <path d="M3 8a5 5 0 0 1 9-3h-2a.5.5 0 0 0 0 1h3a.5.5 0 0 0 .5-.5v-3a.5.5 0 0 0-1 0v1.53A5.99 5.99 0 0 0 2 8a6 6 0 0 0 11.98.54.5.5 0 0 0-1-.08A5 5 0 0 1 3 8" />
  </FluentSvg>
);
