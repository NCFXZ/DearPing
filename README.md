# DearPing · 心念

轻量的 Windows 桌面陪伴与提醒应用：向自己、伴侣或亲友发送一句话，设置每天或指定日期提醒，通过托盘小窗与顶部通知处理消息。

- 10 款人物及小白、小金毛角色，圆形头像、待机动画和本地头像上传。
- 多联系人、最近发送、提醒编辑、历史记录、稍后提醒与已读处理。
- 好友码发出申请，对方同意后互发消息和提醒；独立的设备配对码用于添加自己的电脑，同步联系人、消息、提醒和已读状态。
- 简体中文、繁體中文、English；浅色、深色和跟随系统。

## 下载

Windows x64 安装包与发行说明见 [v1.0.0 发布页](https://github.com/NCFXZ/DearPing/releases/tag/v1.0.0)。当前发行范围为 Windows；macOS 原生宿主尚未实现，也未完成真机验收，通用逻辑和界面位于 `shared/`。

本轮构建、测试与安装验收记录见 [RELEASE_VALIDATION.md](RELEASE_VALIDATION.md)。这些结果不代表 macOS 原生能力已经通过验证。

## 本地构建

需要 Windows、Rust MSVC stable 工具链（新增密码依赖最低要求 Rust 1.85）、Visual Studio C++ Build Tools、Node.js 22.18 或更高版本以及 WebView2。在仓库根目录运行：

```powershell
npm.cmd --prefix shared/ui ci
npm.cmd --prefix shared/ui test
npm.cmd --prefix shared/ui run build
cargo test --locked --manifest-path windows/src-tauri/Cargo.toml -p dearping-core -p dearping-tauri-core -p dearping-windows --all-targets
npm.cmd --prefix shared/ui run build:windows
```

安装包输出到 `windows/src-tauri/target/release/bundle/nsis/`。开发预览使用 `npm.cmd --prefix shared/ui run dev`；原生运行使用 `cargo run --manifest-path windows/src-tauri/Cargo.toml`。

## 数据与配对

本机数据存放在 `%APPDATA%\DearPing\state.json`，包含应用资料、消息和必要的密钥，**本地数据文件未加密**。

- **`DPF2-` 好友码是公钥地址**，可以交给希望添加你的联系人，不包含私钥。每次申请使用独立临时密钥加密；对方明确同意并保存成功后才建立配对。请通过认可的渠道核对好友码与本人身份。
- **`DP-MY-` 我的设备码是私密的设备组凭据**，仅用于添加自己的电脑，请勿公开或发给联系人。设备组和联系人使用独立的加密房间。
- 传输使用 X25519、HKDF-SHA256 与 AES-256-GCM；待处理请求的私钥不进入界面快照。所有参与电脑应升级到支持同一协议的版本；旧短好友码和旧申请生成的房间不能继续用于新配对。

好友协议和迁移规则见 [SECURE_PAIRING_PROTOCOL.md](SECURE_PAIRING_PROTOCOL.md)。公钥地址与设备组秘密不能互换使用。

移除设备会让更新后的客户端停止同步，不擦除旧电脑已有记录，也不撤销它曾持有的共享密钥。详情与离线边界见 [设备同步说明](shared/core/DEVICE_SYNC.md)。

## 开发与验证

目录和平台只读边界见 [AGENTS.md](AGENTS.md)，界面令牌与尺寸见 [UI设计规范.md](UI设计规范.md)，实施记录见 [PROGRESS.md](PROGRESS.md)，macOS 后续开发见 [MACOS_CODEX_HANDOFF.md](MACOS_CODEX_HANDOFF.md)。构建缓存、个人代理配置、双设备测试状态与发布暂存文件不进入源码仓库。
