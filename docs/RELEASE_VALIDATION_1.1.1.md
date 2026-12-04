# DearPing 1.1.1 发布验收

2026-12-04。以 `v1.1.0` 的共享源码与 macOS 发行作为开发基线，并使用旧 Windows 安装包进行隔离升级验证。用户可见的更新条目在 [1.1.1 更新日志](CHANGELOG_1.1.1.md)，同步实施与 Mac 验收见 [macOS 交接](MACOS_1.1.1_HANDOFF.md)。

## 工作区与本次修复

- 项目文档集中在 `docs/`。根目录的 `AGENTS.md` 是协作入口，旧 Mac 打包许可和测试文档路径以相对 Git 链接兼容。保留升级用的 1.0.0 与本地 1.1.0 安装包及证据，清理四个已退出的临时浏览器资料目录。前端额外运行 `noUnusedLocals` 与 `noUnusedParameters`，未报告闲置项。
- 同一账号的设备快照会在消息和历史里重复携带大 GIF。新增可缺省的去重附件表，原有记录采用旧版可读的头像投影。新版按关联恢复 GIF，重复数据由设备同步层统一处理。
- 好友设备时钟异常可能阻塞后续昵称更新。好友昵称使用有界的时间水位，恢复正常时间后继续同步，已有本地备注继续优先显示。
- Windows 原子保存遇到并发访问时可能瞬间被拒绝。对可重试的文件争用做有限退避，重试前核对文件类型，使用同一份完整临时文件完成原子替换。持续失败保留旧资料。
- 三语好友码错误文案和浏览器预览跟随 DPF2 格式。浏览器预览版本从共享包的版本读取。
- Windows 安装或升级时从系统显示语言决定开始菜单、已有桌面快捷方式和「已安装的应用」中的名称。简体、繁体系统用「心念」，其他系统用「DearPing」。改名保留 Tauri 快捷方式的目标与 AppUserModelID，卸载只清理本安装拥有的快捷方式。应用启动时的原生窗标题和托盘提示由共享宿主选择本地化名称。
- 安装向导包含英语、简体中文与繁體中文，简繁维护页的产品名和覆盖安装选项已校正。安装器使用应用的双心图标。页眉和侧栏从正式矢量图生成 512×512 标志，再导出为 450×171 和 492×942 的 24 位位图。使用 `AspectFitHeight` 等比呈现，修复高 DPI 下的横向拉伸和像素放大。生成脚本位于 `windows/src-tauri/installer-artwork/`。Windows 安装包随附第三方许可。[NSIS 图像缩放说明](https://nsis.sourceforge.io/Docs/Modern%20UI%202/Readme.html)

## 自动检查与安全复核

| 范围 | 检查结果 |
| --- | --- |
| 共享核心 | 137 项单元及 15 项真实本机加密 MQTT 集成全部通过。 |
| 稳定性 | 8 轮共 112 次既有 MQTT 回归通过，15 轮共 105 次存储稳定性回归通过。近上限 GIF、15 条历史与设备确认单独通过一次真实 MQTT 链路。 |
| 对抗性与调度 | 18 项故障或边界单列复验，8 项调度复验。包含申请绑定、撤回、权限交接、状态丢失保护、旧数据恢复、闰日与回拨。 |
| 前端和翻译 | 149 项通过，其中 20 项翻译专项。TypeScript 与 Vite 生产构建通过。DPF2 修复后重新验证两种窗口尺寸和三种语言，共 6 个流程。 |
| 视觉与动效 | 408 张主窗及通知截图，覆盖三语、深浅两主题、三种窗框模式。几何检查未发现越界或横向溢出。普通屏、刘海和胶囊共 39 个交互场景采样 5,652 帧，另有 12 张 DPF2 专项图。 |
| GIF 实际收发 | 从浏览器上传原始 393,198 字节有效 GIF，通过本机加密 MQTT 发给接收端。紧凑态和展开态观察到动画，120 秒样本的两个 60 秒帧时长原样保留。 |
| 依赖 | npm 审计含开发依赖共 134 项，0 已知漏洞。OSV 核对三份 Rust 锁文件去重后 473 个版本，唯一记录是 Chrono 0.4.45 停止维护的信息公告，现无公告修复版本。[RustSec 公告](https://rustsec.org/advisories/RUSTSEC-2026-0543.html) |
| Rust 构建与审查 | Windows 构建目标共 183 项通过（含共享核心和 MQTT）。共享核心 Clippy 与 `v1.1.0` 对照未新增诊断。Windows 主程序保留一项已有的 `chunks_exact` 风格建议。审查涵盖权限和平台边界、安装输入、原子写入、头像解码、消息加密与更新来源验证。 |

复现命令从仓库根目录运行。

```powershell
npm.cmd --prefix shared/ui test
npm.cmd --prefix shared/ui run build
npm.cmd --prefix shared/ui audit --include=dev
cargo test --offline --locked --manifest-path windows/src-tauri/Cargo.toml -p dearping-core -p dearping-tauri-core -p dearping-windows --all-targets
cargo clippy --offline --locked --manifest-path windows/src-tauri/Cargo.toml -p dearping-core -p dearping-tauri-core -p dearping-windows --all-targets
npm.cmd --prefix shared/ui run build:windows -- --ci -- --locked
```

## 安装与发行验证

Windows x64 产物为 `DearPing_1.1.1_x64-setup.exe`，共 10,877,699 字节，SHA-256 为 `9ca2eb0cb8ad26344065abc216ad97bc70549b38d3c04a7567b72c86e1d8ea41`。安装包未经 Authenticode 签名。

- 在简体中文 Windows 11 沙盒实际完成全新安装和公开旧版 1.0.0 覆盖升级，两次向导均退出码 0。另验证同版本维护选择。175% 缩放下保留 13 张原始 PNG，侧栏图标约 151.3×151.8 像素，页眉图标约 68.0×67.8 像素。抽样的重复相邻像素行列从低分辨率候选的多处重复降至零。证据位于 `release-artifacts/release-1.1.1/installer-screenshots/`。
- 原生安装复测使用 1.0.0 标签的核心生成旧资料，实际启动旧版，随后由新包覆盖升级。核对资料文件、设备身份、昵称、备注、双时间点提醒、消息回执和外观及语言偏好。校验包内许可、安装器哈希及已安装程序字节。简体系统的开始菜单、桌面链接、已安装应用和原生窗标题均显示「心念」。繁体及英文资源和系统名称映射也经构建、字符串及单元检查。
- `SW_MINIMIZE` 与 `SC_MINIMIZE` 都正常收起窗口并由托盘恢复到同一尺寸。重复实例退出，原生进程连续响应 32 秒。在独立系统资料目录用同一安装版 WebView2 核对紧凑态、点击展开及「知道啦」回执。沙盒卸载保留用户数据，清理本安装的快捷方式及自启项，保留其他安装路径的既有自启项，随后重装成功。
- GitHub 使用 [v1.1.1 发行](https://github.com/NCFXZ/DearPing/releases/tag/v1.1.1) 分发。发行核验以标签提交、公开源代码归档、公开安装包及 `SHA256SUMS.txt` 为依据，并通过共享更新器下载校验实际资产。

## 实机边界

共享界面复现了 macOS 的窗口尺寸和通知形态。真实 AppKit、WKWebView、Finder 和 DMG 由 [Mac 原生验收](MACOS_1.1.1_HANDOFF.md) 接手。硬件多屏镜像、高 DPI 全组合、独占游戏、真实公网双物理设备和数天运行属于额外实机覆盖。测试资料及原始输出位于 Git 忽略的 `release-artifacts/release-1.1.1/`。
