import React, { useEffect, useState } from "react";
import { DEVICE_LAB_URL, labRequest } from "./deviceLabApi";

export const DeviceLab: React.FC = () => {
  const [status, setStatus] = useState<Record<string, boolean>>({});
  const [error, setError] = useState("");
  const [busy, setBusy] = useState("");
  useEffect(() => {
    let stopped = false;
    const update = async () => {
      try {
        const response = await fetch(`${DEVICE_LAB_URL}/health`);
        const data = await response.json();
        if (!stopped) { setStatus(Object.fromEntries(data.value.devices.map((d: { id: string; online: boolean }) => [d.id, d.online]))); setError(""); }
      } catch { if (!stopped) setError("测试服务未连接，请保持本地设备测试服务运行。"); }
    };
    void update(); const timer = setInterval(() => void update(), 500);
    return () => { stopped = true; clearInterval(timer); };
  }, []);
  return <div className="dp-avatar-lab">
    <h1>我的设备 · 双电脑测试</h1>
    <p className="dp-helper-text">在电脑 A 的「设置 → 我的设备」生成配对码，复制到电脑 B 加入。随后向自己发送消息，两边都会显示；在一边点「知道啦」，另一边应关闭。可切换 B 离线，验证重连后已读不再弹出、未读仍会补发。</p>
    <p className="dp-helper-text">此页使用两个独立的实际应用核心、本地数据文件和加密 MQTT 测试通道。只在本机测试，不会发送给真实联系人。</p>
    {error && <p role="alert" className="dp-error-text">{error}</p>}
    <div className="dp-device-lab-grid">
      {["a", "b"].map(id => <section className="dp-settings-section" key={id}>
        <div className="dp-field-label-row">
          <h2>电脑 {id.toUpperCase()}</h2>
          <button className="dp-soft-btn" disabled={busy === id || status[id] === undefined} onClick={async () => {
            setBusy(id); try { await labRequest(id, "set_online", { online: !status[id] }); setStatus(s => ({ ...s, [id]: !s[id] })); }
            catch { setError("切换连接失败，请重试。"); } finally { setBusy(""); }
          }}>{status[id] ? "设为离线" : "恢复联机"}</button>
        </div>
        <iframe id={`device-${id}`} title={`电脑 ${id.toUpperCase()} 主窗口`} src={`/?device-lab=${id}`} width={418} height={534} />
        <span className="dp-helper-text">通知区域（没有待处理消息时为空）</span>
        <iframe id={`popup-${id}`} title={`电脑 ${id.toUpperCase()} 通知`} src={`/?device-lab=${id}#popup`} width={520} height={224} />
      </section>)}
    </div>
  </div>;
};
