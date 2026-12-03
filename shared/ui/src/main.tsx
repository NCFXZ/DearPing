import React, { useEffect, useState } from "react";
import ReactDOM from "react-dom/client";
import { PopupCard } from "./components/PopupCard";
import { PopoverApp } from "./PopoverApp";
import { initSystemAppearance } from "./utils/appearance";
import "./styles.css";

// 开发用形象调试页（生产构建中整段被剔除）
const AvatarLab = import.meta.env.DEV
  ? React.lazy(() => import("./dev/AvatarLab").then((m) => ({ default: m.AvatarLab })))
  : () => null;
const DeviceLab = import.meta.env.DEV
  ? React.lazy(() => import("./dev/DeviceLab").then(m => ({ default: m.DeviceLab })))
  : () => null;

const AppRoot: React.FC = () => {
  const [hash, setHash] = useState(() => window.location.hash);

  useEffect(() => {
    const onHashChange = () => {
      setHash(window.location.hash);
    };
    window.addEventListener("hashchange", onHashChange);
    return () => window.removeEventListener("hashchange", onHashChange);
  }, []);

  if (import.meta.env.DEV && hash.startsWith("#device-lab")) {
    return <React.Suspense fallback={null}><DeviceLab /></React.Suspense>;
  }
  if (import.meta.env.DEV && hash.startsWith("#avatar-lab")) {
    return (
      <React.Suspense fallback={null}>
        <AvatarLab key={hash} />
      </React.Suspense>
    );
  }
  const isPopupWindow = hash.startsWith("#popup");
  return isPopupWindow ? <PopupCard key={hash} /> : <PopoverApp />;
};

// 禁用主小窗与顶部灵动岛弹窗上的浏览器 / WebView 原生右键菜单
window.addEventListener(
  "contextmenu",
  (event) => {
    event.preventDefault();
  },
  true
);

// 先应用系统主题色与窗口材质，避免首帧闪现错误的卡片形态
void initSystemAppearance().finally(() => {
  ReactDOM.createRoot(document.getElementById("root")!).render(
    <React.StrictMode>
      <AppRoot />
    </React.StrictMode>
  );
});
