# Windows 1.2.1 到 1.2.2 适配交接

Windows 上一版的基线是 `windows-v1.2.1`（`79521bf`）。从 `v1.2.2` 的完整源码开始适配，保留 Windows 自己的 Win32、WebView2 和 NSIS 实现。本次发行提供 macOS 安装包。Windows 端需要在实机完成下列验证后生成自己的 x64 安装程序。[源码差异](https://github.com/NCFXZ/DearPing/compare/windows-v1.2.1...v1.2.2) · [用户版更新日志](CHANGELOG_1.2.2.md)

## 先同步版本和依赖

1. 在 Windows 工作区将 `windows/src-tauri/tauri.conf.json` 和同目录 `Cargo.toml` 的宿主版本改为 `1.2.2`。共享前端及其 npm 锁已是 1.2.2。共享 Rust 库有独立的 crate 版本。
2. 在仓库根目录执行下面的依赖更新命令。检查 Windows 锁文件中的 `dearping-windows` 版本及 `serde_json` 版本，保留 Windows 平台依赖。同步 `windows/packaging/THIRD_PARTY_LICENSES.txt` 中 serde_json 条目的版本。1.0.154 命中三条 RustSec 公告，本次 macOS 和共享核心已锁至 1.0.157。[公告 0649](https://rustsec.org/advisories/RUSTSEC-2026-0649.html) · [公告 0650](https://rustsec.org/advisories/RUSTSEC-2026-0650.html) · [公告 0659](https://rustsec.org/advisories/RUSTSEC-2026-0659.html)

```powershell
cargo update --manifest-path windows/src-tauri/Cargo.toml -p serde_json --precise 1.0.157
npm.cmd --prefix shared/ui ci
npm.cmd --prefix shared/ui test
npm.cmd --prefix shared/ui run build
cargo test --locked --manifest-path windows/src-tauri/Cargo.toml --all-targets -p dearping-core -p dearping-tauri-core -p dearping-windows
```

## 用户可见变化和验收

| 项目 | Windows 复测操作 | 通过条件 |
| --- | --- | --- |
| 长队列和重启 | 开勿扰，让一条发给自己的一次性提醒先到期，再发 50 条即时消息。退出、重启、关勿扰、逐条确认。另做一组 53 条一次性提醒。 | 第一组收到 51 个不同通知，第二组收到 53 个。确认后再次重启，已读项不复弹。 |
| 稍后、暂停和改期 | 对一次性提醒选「稍后」，看列表后点暂停，重启并等过截止时间。另建一条已确认完成的提醒，将它改到未来。 | 稍后时显示下次时间。暂停后不补弹。已触发的提醒可编辑改期，未来的手动暂停项可恢复，过期项须先改期。 |
| 勿扰期间编辑 | 让两条每日提醒到期，暂停一条，另一条的正文由「会议室 A」改为「会议室 B」。解除勿扰。 | 只收到「会议室 B」。复验同账号两台电脑，旧快照不能恢复已取消的通知。 |
| 接收延迟回执 | 在两台测试设备安排同一时段提醒，一端稍后，另一端在稍后到期后才收到回执。解除勿扰或重启后确认这条通知。 | 显示「稍后提醒」并关联原时段，确认后不重复投递。 |
| 草稿与收件人 | 填正文、指定对象和日期，从「发给 → 管理对象」进入联系人页再返回。另做一组在管理期间解除配对或更换该身份。 | 正文、原收件人及手选排期保留，可正常保存。收件人身份已变时须重新选择。 |
| 一次性默认时间 | 在 09:00 打开发送页，10:00 首次选择「某天」。再手选明天，切换发送模式并返回。可用测试时钟复验跨午夜和夏令时回拨。 | 第一次显示 10:30。手选时间保留。宿主和 WebView2 对当前分钟采用相同保存规则。 |
| 历史记录和翻译 | 在简体、繁体和英语中查看回复。使用包含「 · 回复 」的昵称和以「 · 稍后提醒」结尾的用户正文。 | 用户输入逐字保留。系统标签按所选语言显示。深浅主题下检查截断、按钮、输入框与焦点。 |

队列仍最多保留 50 个完整待发弹窗。新增的 `deferred_once_reminders` 是本机持久化字段，每条记录关联提醒 ID 和发生时段。旧资料缺少该字段时按空列表读取。升级测试应覆盖带未读、待发及稍后记录的旧资料。已经被旧版本丢弃、没有留下投递记录的提醒无法可靠找回。[队列实现](../shared/core/src/service/reminder_queue.rs) · [回执与重启恢复](../shared/core/src/service/devices.rs) · [核心回归](../shared/core/src/service/runtime_tests.rs)

## Windows 原生和安装验收

- macOS 的 Spaces、AppKit 焦点恢复和 Sparkle 更新重试由 Mac 宿主处理。Windows 复验自己的虚拟桌面、扩展与复制显示、共享屏幕，以及在记事本输入时唤起或关闭快捷发送。键盘应进入快捷发送框，普通通知应保留前台窗口焦点。复验中文输入法组词、Esc、发送回执与关闭后的焦点归还。
- 在 Windows WebView2 检查主窗、顶部通知、托盘和快捷发送。覆盖 100% 与高 DPI、三种语言、深浅主题。把 1.2.1 的两个到达顺序都跑一遍，包括发送回执之前收到新通知，以及关闭快捷发送时收到通知。[Windows 1.2.1 验收基线](PROGRESS.md#2026-12-05--windows-121-发布验收)
- 用下列命令构建锁定的 NSIS 安装程序，并在隔离的 Windows 用户或沙箱执行安装验收。安装测试脚本使用现代 .NET 的哈希和编码接口，请用 PowerShell 7.4 或更新版本运行。另从 1.2.1 覆盖升级，核对原设备身份、联系人、未读、稍后、快捷键和自启偏好。记录 WebView2 版本、安装包大小、SHA-256、签名状态和实际结果。

```powershell
npm.cmd --prefix shared/ui run build:windows -- -- --locked
pwsh -NoProfile -File .\windows\tools\test-installed.ps1 -Version 1.2.2
Get-FileHash windows/src-tauri/target/release/bundle/nsis/DearPing_1.2.2_x64-setup.exe -Algorithm SHA256
```

Windows 更新器按平台从 GitHub Releases 选择带大小和 SHA-256 的安装包。上线时将验收后的 x64 安装器及独立校验文件追加到现有 `v1.2.2` 发行，保留 macOS DMG 和增量资产。在 Windows 1.2.1 实际检查更新，验证下载、校验、安装和再次启动。[Windows 打包入口](../shared/ui/scripts/build-windows.mjs) · [更新资产选择](../shared/core/src/updater.rs)
