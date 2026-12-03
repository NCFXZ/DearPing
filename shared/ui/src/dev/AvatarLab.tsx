import React, { useEffect, useMemo, useRef, useState } from "react";
import { AVATAR_PRESET_IDS, type AvatarPresetId } from "../avatar/config";
import { PORTRAIT_FPS } from "../avatar/portraitAnimation";
import { useI18n } from "../i18n";
import { AvatarFigure } from "../components/AvatarFigure";
import { CharacterAvatar } from "../components/Avatars";
import { svgCompanionAssets } from "../avatar/svgCompanionAssets";
import { isSvgCompanionId, SVG_COMPANION_CLIPS, svgCompanionInspectionFrames, type SvgCompanionActivity, type SvgCompanionId } from "../avatar/svgCompanionAnimation";
import { portraitStability } from "../avatar/portraitStability";

function SvgFrameInspection({ id, activity, frame }: { id: SvgCompanionId; activity: SvgCompanionActivity; frame: number }) {
  const asset = svgCompanionAssets(id, activity);
  const [loaded, setLoaded] = useState<{ url: string; frames: string[] } | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let active = true;
    setFailed(false);
    void fetch(asset.animated).then(response => { if (!response.ok) throw new Error("SVG unavailable"); return response.text(); }).then(source => {
      if (active) setLoaded({ url: asset.animated, frames: svgCompanionInspectionFrames(source) });
    }).catch(() => { if (active) setFailed(true); });
    return () => { active = false; };
  }, [asset.animated]);
  const svg = loaded?.url === asset.animated ? loaded.frames[frame] : undefined;
  const url = useMemo(() => svg ? `data:image/svg+xml,${encodeURIComponent(svg)}` : asset.still, [svg, asset.still]);
  return <div className="dp-avatar-host" data-avatar-id={id} data-action={activity} data-frame={frame} data-mirrored={SVG_COMPANION_CLIPS[id][activity].mirrored}>
    <img src={url} className="dp-portrait-img dp-companion-img" alt="" draggable={false} />
    {failed && <p className="dp-error-msg" role="alert">无法加载 SVG 逐帧检查。</p>}
  </div>;
}

/** Development-only live gallery and native-resolution frame inspector. */
export const AvatarLab: React.FC = () => {
  const only = new URLSearchParams(window.location.hash.split("?")[1] ?? "").get("only");
  const ids = only ? AVATAR_PRESET_IDS.filter(id => only.split(",").includes(id)) : AVATAR_PRESET_IDS;
  const { t } = useI18n();
  const [selected, setSelected] = useState<AvatarPresetId | null>(null);
  const [activity, setActivity] = useState<SvgCompanionActivity>(() => new URLSearchParams(window.location.hash.split("?")[1] ?? "").get("state") === "received" ? "received" : "idle");
  const [blinkOnly, setBlinkOnly] = useState(false);
  const [frame, setFrame] = useState(0), [playing, setPlaying] = useState(false);
  const maxFrame = selected && isSvgCompanionId(selected) ? SVG_COMPANION_CLIPS[selected][activity].frames - 1 : blinkOnly ? 16 : PORTRAIT_FPS * 8;
  const playFrame = useRef(0);
  playFrame.current = frame;
  useEffect(() => {
    if (!selected || !playing) return;
    let raf = 0, last = 0, start = 0, initialFrame = playFrame.current;
    const tick = (time: number) => {
      if (!start) start = time;
      const next = Math.floor((time - start) * PORTRAIT_FPS / 1000) + initialFrame;
      if (next !== last) { last = next; setFrame(Math.min(next, maxFrame)); }
      if (next < maxFrame) raf = requestAnimationFrame(tick); else setPlaying(false);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [selected, playing, maxFrame]);
  const inspect = (id: AvatarPresetId) => { setSelected(id); setFrame(0); setPlaying(false); setBlinkOnly(false); };
  const step = (delta: number) => { setPlaying(false); setFrame(f => Math.max(0, Math.min(maxFrame, f + delta))); };
  const changeActivity = (next: SvgCompanionActivity) => { setActivity(next); setFrame(0); setPlaying(false); };
  const stateControls = <div className="dp-avatar-lab-actions">
    <button className={activity === "idle" ? "dp-primary-btn" : "dp-soft-btn"} aria-pressed={activity === "idle"} onClick={() => changeActivity("idle")}>待机</button>
    <button className={activity === "received" ? "dp-primary-btn" : "dp-soft-btn"} aria-pressed={activity === "received"} onClick={() => changeActivity("received")}>收到消息</button>
  </div>;

  return <div className="dp-avatar-lab">
    <div className="dp-avatar-lab-heading">角色动画测试 · {PORTRAIT_FPS}fps</div>
    {selected ? <>
      <div className="dp-avatar-lab-actions">
        <button className="dp-soft-btn" onClick={() => { setSelected(null); setPlaying(false); }}>返回总览</button>
      </div>
      <div className="dp-avatar-lab-inspector">
        {isSvgCompanionId(selected) && stateControls}
        {portraitStability(selected) && <div className="dp-avatar-lab-actions">
          <button className={!blinkOnly ? "dp-primary-btn" : "dp-soft-btn"} aria-pressed={!blinkOnly} onClick={() => { setBlinkOnly(false); setFrame(0); setPlaying(false); }}>完整待机</button>
          <button className={blinkOnly ? "dp-primary-btn" : "dp-soft-btn"} aria-pressed={blinkOnly} onClick={() => { setBlinkOnly(true); setFrame(0); setPlaying(false); }}>单独检查眨眼</button>
        </div>}
        <div className="dp-avatar-lab-stage dp-avatar-lab-stage-large">{isSvgCompanionId(selected) ? <SvgFrameInspection id={selected} activity={activity} frame={frame} /> : <AvatarFigure presetId={selected} inspection={{ seconds: blinkOnly ? 0 : frame / PORTRAIT_FPS, blinkFrame: blinkOnly ? frame : undefined, freezeMotion: blinkOnly }} />}</div>
        <p className="dp-avatar-lab-note">{t.avatarLabels[selected]} · {blinkOnly ? "固定姿势眨眼" : isSvgCompanionId(selected) && activity === "received" ? "收到消息" : "待机"} · 第 {frame} 帧 · {(frame / PORTRAIT_FPS).toFixed(2)} 秒</p>
        <input className="dp-avatar-lab-timeline" type="range" aria-label="动画时间轴" min="0" max={maxFrame} step="1" value={frame} onChange={e => { setPlaying(false); setFrame(Number(e.target.value)); }} />
        <div className="dp-avatar-lab-actions">
          <button className="dp-soft-btn" disabled={frame === 0} onClick={() => step(-1)}>上一帧</button>
          <button className="dp-primary-btn" onClick={() => { if (frame === maxFrame) setFrame(0); setPlaying(p => !p); }}>{playing ? "暂停" : "播放"}</button>
          <button className="dp-soft-btn" disabled={frame === maxFrame} onClick={() => step(1)}>下一帧</button>
        </div>
        <p className="dp-avatar-lab-note">{isSvgCompanionId(selected) ? "保留原始 SVG 路径与指定朝向。" : blinkOnly ? "固定姿势比对脸型、发丝和镜框，仅眼睑区域变化。" : "仅播放自然待机：眨眼、呼吸和轻微身体起伏。"}拖动时间轴可逐帧检查。</p>
      </div>
    </> : <>
      <p className="dp-avatar-lab-note">{AVATAR_PRESET_IDS.length} 个角色：图片人物仅待机，小白 / 小金毛支持待机和收到消息。</p>
      {ids.some(isSvgCompanionId) && stateControls}
      <div className="dp-avatar-lab-grid">{ids.map(id => <div key={id} className="dp-avatar-lab-item">
        <div className="dp-avatar-lab-stage"><AvatarFigure presetId={id} activity={activity} /></div>
        <div className="dp-avatar-lab-label"><CharacterAvatar avatarId={id} size={40} />{t.avatarLabels[id]}</div>
        <button className="dp-text-btn" aria-label={`逐帧查看${t.avatarLabels[id]}`} onClick={() => inspect(id)}>逐帧查看</button>
      </div>)}</div>
    </>}
  </div>;
};
