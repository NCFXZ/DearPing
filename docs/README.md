# DearPing · 心念

轻量的跨设备桌面陪伴与提醒应用：向自己、伴侣或亲友发送一句话，设置每天或指定日期提醒，通过托盘小窗与顶部通知处理消息。

- 10 款人物及小白、小金毛角色，圆形头像、待机动画和本地头像上传。
- 多联系人、最近发送、提醒编辑、历史记录、稍后提醒与已读处理。
- 好友码发出申请，对方同意后互发消息和提醒；独立的设备配对码用于添加自己的电脑，同步联系人、消息、提醒和已读状态。
- 简体中文、繁體中文、English；浅色、深色和跟随系统。

## 下载

| 平台 | 下载 |
| --- | --- |
| macOS 13 及以上，Apple Silicon | [心念 1.2.2 · DMG](https://github.com/NCFXZ/DearPing/releases/download/v1.2.2/DearPing_1.2.2_aarch64.dmg) · [发行说明](https://github.com/NCFXZ/DearPing/releases/tag/v1.2.2) |
| Windows x64 | [心念 1.2.1 · 安装程序](https://github.com/NCFXZ/DearPing/releases/download/v1.2.1/DearPing_1.2.1_x64-setup.exe) · [发行说明](https://github.com/NCFXZ/DearPing/releases/tag/v1.2.1) |

Mac 上打开 DMG，将心念拖到「应用程序」，启动后点击菜单栏的双心图标。此版本采用 ad-hoc 签名，未经 Apple 公证，首次打开时系统可能提示无法验证开发者。

验收记录见 [macOS 1.2.2](PROGRESS.md#macos-122-发布验收) 和 [Windows 1.2.1](PROGRESS.md#2026-12-05--windows-121-发布验收)。Windows 开发者可从 [1.2.1 到 1.2.2 的适配说明](WINDOWS_1.2.1_TO_1.2.2.md) 开始。macOS「显示桌面」时的通知收回动画仍有已知顿挫，见 [已知问题](../macos/KNOWN_ISSUES.md)。

## 本地构建

macOS 的开发运行和 Apple Silicon DMG 打包步骤见 [macOS 构建说明](../macos/README.md)。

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

本机数据保存在 `~/Library/Application Support/DearPing/state.json`（macOS）或 `%APPDATA%\DearPing\state.json`（Windows）。文件包含应用资料、消息和必要的密钥，**本地数据文件未加密**。

- **`DPF2-` 好友码是公钥地址**，可以交给希望添加你的联系人，不包含私钥。每次申请使用独立临时密钥加密；对方明确同意并保存成功后才建立配对。请通过认可的渠道核对好友码与本人身份。
- **`DP-MY-` 我的设备码是私密的设备组凭据**，仅用于添加自己的电脑，请勿公开或发给联系人。设备组和联系人使用独立的加密房间。
- 传输使用 X25519、HKDF-SHA256 与 AES-256-GCM；待处理请求的私钥不进入界面快照。所有参与电脑应升级到支持同一协议的版本；旧短好友码和旧申请生成的房间不能继续用于新配对。

好友协议和迁移规则见 [SECURE_PAIRING_PROTOCOL.md](SECURE_PAIRING_PROTOCOL.md)。公钥地址与设备组秘密不能互换使用。

移除设备会让更新后的客户端停止同步，不擦除旧电脑已有记录，也不撤销它曾持有的共享密钥。详情与离线边界见 [设备同步说明](../shared/core/DEVICE_SYNC.md)。

## 开发与验证

目录和平台边界见 [AGENTS.md](AGENTS.md)，界面令牌与尺寸见 [UI设计规范.md](UI设计规范.md)，实施记录见 [PROGRESS.md](PROGRESS.md)，macOS 宿主和安装包说明见 [macOS 开发文档](../macos/README.md)。
