import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { preparedPopupCompanion } from "../avatar/popupPreload";
import { svgCompanionAssets } from "../avatar/svgCompanionAssets";
import { SVG_COMPANION_CLIPS, SVG_COMPANION_FPS, type SvgCompanionActivity, type SvgCompanionId } from "../avatar/svgCompanionAnimation";

interface SvgCompanionFigureProps { id: SvgCompanionId; activity: SvgCompanionActivity; active?: boolean; playbackKey?: string }

/** The supplied SVG owns its 60fps timeline; hidden/reduced-motion views use a still. */
export function SvgCompanionFigure({ id, activity, active = true, playbackKey }: SvgCompanionFigureProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const [visible, setVisible] = useState(true), [pageVisible, setPageVisible] = useState(!document.hidden);
  const [reduced, setReduced] = useState(() => window.matchMedia("(prefers-reduced-motion: reduce)").matches);
  const [loaded, setLoaded] = useState<string | null>(null);
  const asset = svgCompanionAssets(id, activity), clip = SVG_COMPANION_CLIPS[id][activity];
  const playing = active && visible && pageVisible && !reduced;
  const prepared = useMemo(() => playing ? preparedPopupCompanion(asset.animated) : undefined,
    [playing, asset.animated, playbackKey]);
  useLayoutEffect(() => {
    if (!prepared || !hostRef.current) return;
    hostRef.current.append(prepared);
    prepared.setCurrentTime(0);
    return () => prepared.remove();
  }, [prepared, playbackKey]);
  useEffect(() => {
    const observer = new IntersectionObserver(entries => setVisible(entries.some(entry => entry.isIntersecting)));
    if (hostRef.current) observer.observe(hostRef.current);
    const media = window.matchMedia("(prefers-reduced-motion: reduce)");
    const onReduced = () => setReduced(media.matches), onVisibility = () => setPageVisible(!document.hidden);
    media.addEventListener("change", onReduced); document.addEventListener("visibilitychange", onVisibility);
    return () => { observer.disconnect(); media.removeEventListener("change", onReduced); document.removeEventListener("visibilitychange", onVisibility); };
  }, []);
  return <div ref={hostRef} className="dp-avatar-host" data-avatar-id={id} data-action={activity} data-animation-fps={SVG_COMPANION_FPS} data-animation-playing={playing} data-animation-ready={!!prepared || loaded === asset.animated} data-frame-count={clip.frames} data-mirrored={clip.mirrored}>
    {!prepared && (!playing || loaded !== asset.animated) && <img className="dp-portrait-img dp-companion-img" src={asset.still} alt="" draggable={false} />}
    {!prepared && playing && <img key={`${id}:${activity}:${playbackKey ?? "loop"}`} className="dp-portrait-img dp-companion-img" src={asset.animated} alt="" draggable={false} onLoad={() => setLoaded(asset.animated)} />}
  </div>;
}
