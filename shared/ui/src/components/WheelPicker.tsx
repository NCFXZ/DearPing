import React, { useEffect, useRef, useState } from "react";
import { MOTION, prefersReducedMotion } from "../utils/motion";

/** 每行高度，必须与 styles.css `:root` 的 `--wheel-row` 一致（UI设计规范 §5.3） */
export const WHEEL_ROW = 36;
/** 中行上下各渲染的行数：可见 2 行，多 1 行承接滚入 / 滚出 */
const SIDE_ROWS = 3;
/** 触控板停止滚动多久后吸附到最近一行 */
const SETTLE_MS = 120;
/** 单次位移达到该值（px）视为鼠标滚轮的一格，而不是触控板的连续滚动 */
const NOTCH_PX = 50;
/** 每离中行 1 行降低的不透明度 */
const FADE_PER_ROW = 0.36;
/** 拖动松手：按最近 100ms 的速度向前投射 160ms，最多甩出 8 行 */
const FLING_WINDOW_MS = 100;
const FLING_PROJECT_MS = 160;
const FLING_MAX_ROWS = 8;
/** 速度至少按 2 帧计算，避免瞬间位移被算成极大速度 */
const FLING_MIN_DT = 32;
/** 低于该速度（行 / 毫秒，约 360px/s）视为慢拖，松手处即落点，不甩出 */
const FLING_MIN_VELOCITY = 0.01;

const mod = (n: number, m: number) => ((n % m) + m) % m;
/** ≈ `--ease-out`（cubic-bezier(.22, 1, .36, 1)） */
const easeOut = (t: number) => 1 - Math.pow(1 - t, 5);

function isMouseNotch(e: WheelEvent, px: number): boolean {
  if (e.deltaMode !== 0) return true;
  // WebKit / Chromium 的旧属性：鼠标滚轮按 120 的整数倍上报，触控板不是
  const legacy = (e as WheelEvent & { wheelDeltaY?: number }).wheelDeltaY;
  if (typeof legacy === "number" && legacy !== 0 && legacy % 120 === 0) return true;
  return Math.abs(px) >= NOTCH_PX;
}

interface WheelPickerProps {
  /** 选项个数，数值为 0…count-1，首尾相接循环 */
  count: number;
  value: number;
  onChange: (value: number) => void;
  label: string;
  format?: (value: number) => string;
}

const pad2 = (v: number) => String(v).padStart(2, "0");

/**
 * 循环滚轮（UI设计规范 §9.8、§10.2）。
 * 鼠标滚轮每格 1 行；触控板跟手，停下后吸附；可拖动甩出、点击上下行、↑ / ↓ 调整。
 * 吸附到位后才调用 onChange。
 */
export const WheelPicker: React.FC<WheelPickerProps> = ({
  count,
  value,
  onChange,
  label,
  format = pad2,
}) => {
  const rootRef = useRef<HTMLDivElement>(null);
  const [offset, setOffsetState] = useState(value);
  const offsetRef = useRef(value);
  const anim = useRef<{ raf: number; target: number } | null>(null);
  const settleTimer = useRef<number | undefined>(undefined);
  const drag = useRef<{
    id: number;
    startY: number;
    startOffset: number;
    moved: boolean;
    samples: { t: number; o: number }[];
  } | null>(null);
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;
  const valueRef = useRef(value);
  valueRef.current = value;

  // 以下函数只读写 ref，供原生事件监听复用
  const setOffset = (next: number) => {
    offsetRef.current = next;
    setOffsetState(next);
  };
  const stop = () => {
    if (anim.current) cancelAnimationFrame(anim.current.raf);
    anim.current = null;
    window.clearTimeout(settleTimer.current);
  };
  const commit = (index: number) => {
    const next = mod(index, count);
    if (next !== valueRef.current) onChangeRef.current(next);
  };
  const animateTo = (target: number, duration: number = MOTION.enter) => {
    stop();
    const from = offsetRef.current;
    if (prefersReducedMotion() || Math.abs(target - from) < 0.001) {
      setOffset(target);
      commit(target);
      return;
    }
    const start = performance.now();
    const frame = (now: number) => {
      const t = Math.min(1, (now - start) / duration);
      setOffset(from + (target - from) * easeOut(t));
      if (t < 1) {
        anim.current = { raf: requestAnimationFrame(frame), target };
      } else {
        anim.current = null;
        commit(target);
      }
    };
    anim.current = { raf: requestAnimationFrame(frame), target };
  };
  /** 连续单步时在上一个目标上累加，避免快速滚动丢步 */
  const stepBy = (rows: number) =>
    animateTo((anim.current ? anim.current.target : Math.round(offsetRef.current)) + rows);

  // 外部改值（如重新打开、其他入口修改）时，就近转到对应行
  useEffect(() => {
    if (anim.current || drag.current) return;
    const current = Math.round(offsetRef.current);
    if (mod(current, count) === value) return;
    let delta = mod(value - current, count);
    if (delta > count / 2) delta -= count;
    setOffset(current + delta);
  }, [value, count]);

  // React 的 onWheel 是被动监听，无法阻止页面滚动，这里用原生监听
  useEffect(() => {
    const el = rootRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      if (Math.abs(e.deltaX) > Math.abs(e.deltaY)) return;
      e.preventDefault();
      const px =
        e.deltaMode === 1
          ? e.deltaY * WHEEL_ROW
          : e.deltaMode === 2
          ? e.deltaY * WHEEL_ROW * 5
          : e.deltaY;
      if (!px) return;
      if (isMouseNotch(e, px)) {
        stepBy(Math.sign(px) * Math.max(1, Math.round(Math.abs(px) / 100)));
        return;
      }
      stop();
      setOffset(offsetRef.current + px / WHEEL_ROW);
      settleTimer.current = window.setTimeout(
        () => animateTo(Math.round(offsetRef.current)),
        SETTLE_MS
      );
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [count]);

  // 浮层关闭时若仍在吸附 / 单步途中，直接写回目标值，不丢这次滚动
  useEffect(
    () => () => {
      const target = anim.current ? anim.current.target : Math.round(offsetRef.current);
      stop();
      commit(target);
    },
    []
  );

  const onPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    stop();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = {
      id: e.pointerId,
      startY: e.clientY,
      startOffset: offsetRef.current,
      moved: false,
      samples: [{ t: e.timeStamp, o: offsetRef.current }],
    };
  };
  const onPointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d || d.id !== e.pointerId) return;
    const dy = e.clientY - d.startY;
    if (!d.moved && Math.abs(dy) < 4) return;
    d.moved = true;
    setOffset(d.startOffset - dy / WHEEL_ROW);
    d.samples.push({ t: e.timeStamp, o: offsetRef.current });
    while (d.samples.length > 2 && e.timeStamp - d.samples[0].t > FLING_WINDOW_MS) d.samples.shift();
  };
  const onPointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d || d.id !== e.pointerId) return;
    drag.current = null;
    if (!d.moved) {
      // 点击：直接选中被点的那一行
      const rect = e.currentTarget.getBoundingClientRect();
      const rows = Math.round((e.clientY - (rect.top + rect.height / 2)) / WHEEL_ROW);
      if (rows) stepBy(rows);
      else animateTo(Math.round(offsetRef.current));
      return;
    }
    // 松手前停住不动时（最近没有移动）不甩出
    const recent = d.samples.filter((s) => e.timeStamp - s.t <= FLING_WINDOW_MS);
    const velocity =
      recent.length < 2
        ? 0
        : (offsetRef.current - recent[0].o) / Math.max(FLING_MIN_DT, e.timeStamp - recent[0].t); // 行 / 毫秒
    const fling =
      Math.abs(velocity) < FLING_MIN_VELOCITY
        ? 0
        : Math.max(-FLING_MAX_ROWS, Math.min(FLING_MAX_ROWS, velocity * FLING_PROJECT_MS));
    animateTo(Math.round(offsetRef.current + fling), MOTION.move);
  };
  const onPointerCancel = (e: React.PointerEvent<HTMLDivElement>) => {
    if (drag.current?.id !== e.pointerId) return;
    drag.current = null;
    animateTo(Math.round(offsetRef.current));
  };

  const onKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const rows =
      e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 :
      e.key === "PageDown" ? 5 : e.key === "PageUp" ? -5 : 0;
    if (!rows) return;
    e.preventDefault();
    stepBy(rows);
  };

  const base = Math.round(offset);
  const rows: React.ReactNode[] = [];
  for (let k = -SIDE_ROWS; k <= SIDE_ROWS; k++) {
    const index = base + k;
    const distance = index - offset;
    rows.push(
      <div
        key={index}
        className="dp-wheel-item"
        aria-hidden="true"
        style={{
          transform: `translateY(${distance * WHEEL_ROW}px)`,
          opacity: Math.max(0, 1 - Math.abs(distance) * FADE_PER_ROW),
        }}
      >
        {format(mod(index, count))}
      </div>
    );
  }

  return (
    <div
      ref={rootRef}
      className="dp-wheel"
      role="spinbutton"
      tabIndex={0}
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={count - 1}
      aria-valuenow={value}
      aria-valuetext={format(value)}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerCancel}
      onKeyDown={onKeyDown}
    >
      {rows}
    </div>
  );
};
