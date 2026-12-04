import React, { useEffect, useLayoutEffect, useRef } from "react";
import { prefersReducedMotion } from "../utils/motion";

/** 每行高度，必须与 styles.css `:root` 的 `--wheel-row` 一致（UI设计规范 §5.3） */
export const WHEEL_ROW = 36;
/** 中行上下各渲染的行数：可见 2 行，多 1 行承接滚入 / 滚出 */
const SIDE_ROWS = 3;
const SLOT_COUNT = SIDE_ROWS * 2 + 1;
const SLOTS = Array.from({ length: SLOT_COUNT }, (_, i) => i);
/** 触控板停止滚动多久后吸附到最近一行；惯性尾声更干脆 */
const SETTLE_MS = 110;
const SETTLE_TAIL_MS = 55;
const WHEEL_TAIL_THRESHOLD = 0.08;
/** 临界阻尼弹簧角频率（rad/s，ζ = 1.0，~220ms 干净到位无拖尾） */
const SPRING_OMEGA = 22;
const SPRING_POS_EPS = 0.002;
const SPRING_VEL_EPS = 0.02;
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
const MAX_FLING_VELOCITY_RPS = 160;
const MAX_WHEEL_CARRY_RPS = 40;

const mod = (n: number, m: number) => ((n % m) + m) % m;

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
 * 滚动与临界阻尼弹簧全程零 React 重渲染（固定 7 槽位池直接更新 DOM），吸附到位后才调用 onChange。
 */
export const WheelPicker: React.FC<WheelPickerProps> = ({
  count,
  value,
  onChange,
  label,
  format = pad2,
}) => {
  const rootRef = useRef<HTMLDivElement>(null);
  const itemRefs = useRef<(HTMLDivElement | null)[]>([]);
  const offsetRef = useRef(value);
  const anim = useRef<{ raf: number; target: number; velocity: number } | null>(null);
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
  const countRef = useRef(count);
  countRef.current = count;
  const formatRef = useRef(format);
  formatRef.current = format;

  // 以下函数只读写 ref 与池化 DOM，供原生事件监听与 rAF 复用（零 React 重渲染）
  const paint = (nextOffset: number) => {
    offsetRef.current = nextOffset;
    const base = Math.round(nextOffset);
    const cnt = countRef.current;
    const fmt = formatRef.current;
    for (let s = 0; s < SLOT_COUNT; s++) {
      const el = itemRefs.current[s];
      if (!el) continue;
      const k = s - SIDE_ROWS;
      const index = base + k;
      const distance = index - nextOffset;
      const absD = Math.abs(distance);
      const text = fmt(mod(index, cnt));
      if (el.textContent !== text) el.textContent = text;
      const scale = Math.max(0.86, 1 - absD * 0.055);
      el.style.transform = `translate3d(0, ${(distance * WHEEL_ROW).toFixed(2)}px, 0) scale(${scale.toFixed(4)})`;
      el.style.opacity = String(Math.max(0, 1 - absD * FADE_PER_ROW));
    }
  };
  const stop = () => {
    if (anim.current) cancelAnimationFrame(anim.current.raf);
    anim.current = null;
    window.clearTimeout(settleTimer.current);
    settleTimer.current = undefined;
  };
  const commit = (index: number) => {
    const next = mod(index, countRef.current);
    if (next !== valueRef.current) onChangeRef.current(next);
  };
  /** 临界阻尼解析弹簧（ζ = 1.0），承接松手 / 触控板残余速度无缝吸附 */
  const springTo = (target: number, initialVelocityRowsPerSec = 0) => {
    stop();
    const from = offsetRef.current;
    const x0 = from - target;
    const v0 = initialVelocityRowsPerSec;
    if (
      prefersReducedMotion() ||
      (Math.abs(x0) < SPRING_POS_EPS && Math.abs(v0) < SPRING_VEL_EPS)
    ) {
      paint(target);
      commit(target);
      return;
    }
    const start = performance.now();
    const c2 = v0 + SPRING_OMEGA * x0;
    const frame = (now: number) => {
      const t = Math.max(0, (now - start) / 1000);
      const decay = Math.exp(-SPRING_OMEGA * t);
      const disp = (x0 + c2 * t) * decay;
      const vel = (v0 - SPRING_OMEGA * c2 * t) * decay;
      const pos = target + disp;
      if (Math.abs(disp) < SPRING_POS_EPS && Math.abs(vel) < SPRING_VEL_EPS) {
        anim.current = null;
        paint(target);
        commit(target);
        return;
      }
      paint(pos);
      anim.current = { raf: requestAnimationFrame(frame), target, velocity: vel };
    };
    anim.current = { raf: requestAnimationFrame(frame), target, velocity: v0 };
  };
  /** 连续单步时在上一个目标上累加，并继承当前速度避免快速滚动卡顿 */
  const stepBy = (rows: number) => {
    const prev = anim.current;
    const target = (prev ? prev.target : Math.round(offsetRef.current)) + rows;
    springTo(target, prev ? prev.velocity : 0);
  };

  // 挂载及外部改值（如重新打开、其他入口修改、格式变更）时，就近转到对应行并同步绘制
  useLayoutEffect(() => {
    if (!anim.current && !drag.current) {
      const current = Math.round(offsetRef.current);
      if (mod(current, count) !== value) {
        let delta = mod(value - current, count);
        if (delta > count / 2) delta -= count;
        offsetRef.current = current + delta;
      }
    }
    paint(offsetRef.current);
  }, [value, count, format]);

  // React 的 onWheel 是被动监听，无法阻止页面滚动，这里用原生监听
  useEffect(() => {
    const el = rootRef.current;
    if (!el) return;
    let lastWheelTime = 0;
    let wheelVelocity = 0;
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
        lastWheelTime = 0;
        wheelVelocity = 0;
        stepBy(Math.sign(px) * Math.max(1, Math.round(Math.abs(px) / 100)));
        return;
      }
      const now = performance.now();
      const deltaRows = px / WHEEL_ROW;
      const dtSec = lastWheelTime > 0 ? Math.max(0.008, (now - lastWheelTime) / 1000) : 0.016;
      if (dtSec > 0.25) {
        wheelVelocity = deltaRows / 0.016;
      } else {
        const instant = deltaRows / dtSec;
        wheelVelocity = wheelVelocity * 0.35 + instant * 0.65;
      }
      lastWheelTime = now;
      stop();
      paint(offsetRef.current + deltaRows);
      const settleMs = Math.abs(deltaRows) < WHEEL_TAIL_THRESHOLD ? SETTLE_TAIL_MS : SETTLE_MS;
      const carryVelocity = Math.max(
        -MAX_WHEEL_CARRY_RPS,
        Math.min(MAX_WHEEL_CARRY_RPS, wheelVelocity * 0.35)
      );
      settleTimer.current = window.setTimeout(
        () => springTo(Math.round(offsetRef.current), carryVelocity),
        settleMs
      );
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);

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
    paint(d.startOffset - dy / WHEEL_ROW);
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
      else springTo(Math.round(offsetRef.current));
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
    const v0 = Math.max(-MAX_FLING_VELOCITY_RPS, Math.min(MAX_FLING_VELOCITY_RPS, velocity * 1000));
    springTo(Math.round(offsetRef.current + fling), v0);
  };
  const onPointerCancel = (e: React.PointerEvent<HTMLDivElement>) => {
    if (drag.current?.id !== e.pointerId) return;
    drag.current = null;
    springTo(Math.round(offsetRef.current));
  };

  const onKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const rows =
      e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 :
      e.key === "PageDown" ? 5 : e.key === "PageUp" ? -5 : 0;
    if (!rows) return;
    e.preventDefault();
    stepBy(rows);
  };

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
      {SLOTS.map((slot) => (
        <div
          key={slot}
          ref={(el) => {
            itemRefs.current[slot] = el;
          }}
          className="dp-wheel-item"
          aria-hidden="true"
        />
      ))}
    </div>
  );
};
