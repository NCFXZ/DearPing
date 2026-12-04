# DearPing 1.1.0 → 1.1.1 macOS 交接

2026-12-04 · 基线为 macOS Apple Silicon `v1.1.0`，源码提交 `165cbe83851362cd54deedb0ed68ffc1db38a903`。macOS 最低版本为 13.0。本轮从 Windows 更新公共代码并验收 Windows 安装候选，macOS 原生代码和 DMG 由 Mac 端重新构建与验证。测试前阅读 [项目协作规范](../AGENTS.md)、[1.1.1 更新日志](CHANGELOG_1.1.1.md)、[UI 设计规范](UI设计规范.md)、[macOS 1.1.0 验收记录](MACOS_TESTING.md)和[显示器与共享兼容性](../macos/SCREEN_COMPATIBILITY.md)。

## 1. 同步清单

Mac 端基于同一份 `shared/core`、`shared/tauri-core` 和 `shared/ui` 重新生成前端并编译宿主。GIF、昵称、备注、好友请求和通知交互都随共享版本交付。Windows 发行说明里的两个系统窗口修复在 Mac 侧核对对应的 AppKit 体验。

| 事项 | 1.1.1 技术路线 | Mac 接手动作与验收 |
| --- | --- | --- |
| GIF 动图头像 | `AvatarEditor` 接收 PNG、JPG、WebP、GIF。静态图片裁为 512×512 并压缩。GIF 在验证类型、像素尺寸及实际解码后以原字节保存，UI 提示 380 KB，现有代码按 512 KiB 的头像数据字段推导出 393,198 字节边界。播放节奏和循环来自 GIF 文件。 | 重建共享 UI。用静态图及至少两帧的循环 GIF 实测编辑、保存、重启恢复、替换与回到预设形象。测试超限和无法解码的文件，确认表单提示并保留先前头像。 |
| 接收方播放动图 | 好友即时消息、房间资料快照、资料更新和好友申请各通过可选的 `sender_animated_avatar_url` 承载 GIF。接收端合并回 `custom_avatar_url`。灵动岛紧凑态由 `CharacterAvatar` 渲染，展开态由 `AvatarFigure` 渲染，两处使用 GIF 原始数据源。 | Mac 与 Windows 各发一条即时消息及一个定时提醒。分别检查普通屏、真实刘海和可用的胶囊形态，确认紧凑态和展开态都有动画。用颜色明显不同的两帧取样核对播放，另测离线补收和稍后弹出。 |
| 同账号多设备的 GIF 同步 | 测试发现近上限动图被多条资料和历史记录重复内嵌时，设备快照可能超过 MQTT 包上限。`DeviceWireSnapshot.animated_avatars` 用可缺省的附件表将每份 GIF 数据地址关联到多条 `DeviceRecord.key`。同图在同份快照中发送一次。约 4 MiB 的附件预算留出快照其他字段和加密封装空间，优先本人及联系人的当前头像，超额的历史头像沿用对应预设。成员握手快照只发成员资料。 | 使用真实隔离 MQTT 生成至少 15 条复用同一个近上限 GIF 的历史和新的提醒、已读回执，检查这些资料能在另一台自己的电脑出现。混用旧版和新版，检查旧版可接收业务数据，新版可从原始同版本记录补回被旧电脑省去的 GIF，较新的记录版本始终保留。 |
| 昵称和备注 | 「我的形象」有「我的昵称」，好友请求使用该昵称。「编辑对象」用「备注名」，允许已配对联系人清空备注。`Contact.name` 为有效显示名，`name_is_remark` 区分备注与默认昵称，`peer_nickname` 保存对方的昵称及观测时序。读取旧资料时仍沿用已有名称。 | 设置双方昵称和不同的本地备注。分别核对即时消息、定时提醒、通知补发和回执采用接收方的备注。更新发送方昵称，确认已有备注继续显示。接收方清空备注后核对最新昵称，包含离线重连与重启。 |
| 好友请求 | 好友请求卡上的「同意」直接完成添加，默认显示对方昵称。备注在「编辑对象」中独立设置。共享 API 和 Rust 命令保留可选备注入参，用于兼容现有调用。 | 核对主窗口与灵动岛两处同意入口，包含申请、忽略、同意、解除和重复通知。主窗口同意后应出现成功提示并可直接互发。 |
| 主窗口最小化和再次打开 | Windows 修复了最小化路径上的窗口尺寸和托盘焦点。共享宿主优先查询平台的原生显隐与定位钩子，通用恢复路径会核对最小化状态和配置尺寸。Mac 使用菜单栏窗口和 AppKit 的原生焦点切换。 | 核对菜单栏展开、收起、再次打开、设置菜单入口与焦点归属。再测切换应用、Space、全屏和显示桌面后的恢复尺寸与交互。Windows 的窗口标题条场景与 Mac 的墙纸桌面动效分别验收。 |
| 普通桌面和共享保护 | Windows 修正忙碌状态误报全屏，实际前台窗口铺满显示器时才使用相应全屏分支。Mac 使用 AppKit 显示拓扑、屏幕镜像和 Apple 远程观看者信号。两端共享隐私抑制、未读保留和恢复。 | 分别测试普通桌面、本地录屏、显示器镜像、真实 Apple 屏幕共享、勿扰，及镜像、共享和勿扰交叉解除。普通桌面及按设置可显示的录屏应正常收到通知。隐藏期间保留未读，解除最后一个限制后恢复原条目。 |
| 灵动岛的原生交互 | `uses_reference_popup` 让普通屏的共享命中区、紧凑／展开动作、原地换条和退出收回沿用同一契约。Mac 已提供原生显隐、鼠标区域、非抢焦点、屏幕安全区和三种几何路径。 | 复核悬停微鼓、点击展开、移出时继续阅读、外点收起保留未读、透明区可拖动下层应用、稍后菜单和连续通知。用平台原有三种形态测试，记录模拟胶囊与物理胶囊屏的证据。 |
| 菜单栏和滚动 | Mac 已有原生双心模板、勿扰前心着色和菜单栏菜单。共享滚动边缘渐隐仍由 `useScrollFades` 与设计令牌实现。Windows 用本机托盘图层和 Windows 输入适配实现对应体验。 | 核对深、浅、跟随系统三种模式下的菜单栏图标与勿扰状态。检查主窗滚动区和灵动岛长消息的渐隐与末行可见性。 |
| 系统显示名和通知标题 | 共享宿主通过 `system_window_titles` 随系统首选语言设置主窗口、通知窗口及托盘提示。简体和繁体中文使用「心念」「心念通知」，其他语言回退为 `DearPing` 和 `DearPing Notification`。Mac 适配器已读取 `NSLocale.preferredLanguages`。应用内菜单和界面语言继续按用户设置取值。 | 切换简体、繁体、英文及一种其他语言，用新进程检查系统标题和菜单栏提示，再交叉测试不同的应用内语言。Finder 显示名用 App 的本地化包信息处理。 |

共享实现索引：[头像文件处理](../shared/ui/src/avatar/customAvatar.ts)、[联系人与消息服务](../shared/core/src/service.rs)、[好友申请](../shared/core/src/service/contact_requests.rs)、[好友头像协议字段](../shared/core/src/sync/mod.rs)、[同账号设备同步](../shared/core/src/device_sync.rs)、[共享桌面宿主](../shared/tauri-core/src/lib.rs)、[灵动岛界面](../shared/ui/src/components/PopupCard.tsx)和 [Mac 原生适配](../macos/src-tauri/src/platform.rs)。

## 2. 兼容与发布版本

- 保留 `com.dearping.app`、原资料目录、已有好友码、配对关系、待处理提醒和历史。用一份**隔离的旧版测试资料副本**做 1.1.0 覆盖升级，并核对退出、重启和恢复。运行旧版回退检查前另存 1.1.1 资料副本。
- GIF 字段与旧字段并行传输。1.1.0 继续收好友消息，头像使用发送者的预设形象。1.1.0 同账号设备也可读取缺少动画附件的联系人、昵称、消息和已读记录。双向验证 1.1.0 ↔ 1.1.1 的申请、提醒、回执和离线补收，另检查真实旧版设备导入和转发后新版能恢复动画附件。
- Mac 真机构建时核对 `macos/src-tauri/Cargo.toml`、同目录锁文件中 `dearping-macos` 的根包版本及 `tauri.conf.json` 为 `1.1.1`。用 `--locked` 构建，锁文件仅随必要版本或已经审核的依赖调整更新。打包脚本从应用配置生成 DMG 文件名和安装资源清单。
- `macos/tools/verify-host.mjs` 当前把验收版本写为 `1.1.0`。在 Mac 接手时将断言与应用版本同步，用宿主回报的版本做检查，保留陈旧构建会失败的门槛。浏览器预览现在从共享 UI 的 `package.json` 取版本，原生 App 由宿主提供版本，两项分别查验。
- 在 Mac 接手时对齐 Finder 的系统语言显示名。签名前把 `InfoPlist.strings` 放入 `Contents/Resources/zh-Hans.lproj`、`zh-Hant.lproj` 与默认语言资源目录，以 `CFBundleDisplayName` 提供中文「心念」和英文 `DearPing`。保留实际的 `DearPing.app` 文件名和现有 bundle ID，用三种系统语言分别安装、拖放、启动和覆盖升级，核对 Finder、菜单栏和通知窗口。DMG 使用现有的 Finder 拖放交互与设计令牌生成的背景。[Apple 应用包本地化说明](https://developer.apple.com/library/archive/documentation/CoreFoundation/Conceptual/CFBundles/BundleTypes/BundleTypes.html)
- 正文和验收记录统一从 [docs](README.md) 查阅。仓库根的 `THIRD_PARTY_NOTICES.md` 与 `MACOS_TESTING.md` 保留指向 `docs/` 的相对 Git 符号链接，供旧打包入口及 Mac README 读取。构建前确认 `THIRD_PARTY_NOTICES.md` 能解析到 [许可正文](THIRD_PARTY_NOTICES.md)，同步时让 Mac 脚本使用 `docs/` 中的规范路径。DMG 内仍使用 `THIRD_PARTY_NOTICES.md` 和 `THIRD_PARTY_LICENSES.txt`。核对包内实际许可文本、抬头和依赖版本。
- GitHub `v1.1.1` 的 Windows 安装包与 macOS 候选各自验证。为 Mac 候选记录准确的构建提交、构建时版本和产物哈希。后续添加 DMG 时用 Mac 端验收和实际构建来源更新发布记录，保留已有 tag 历史和 Windows 资产。

## 3. Mac 实机构建与测试

使用 Apple Silicon、Xcode Command Line Tools、锁定的 Tauri CLI 和 Node.js ≥22.18。以下命令从仓库根目录执行。

```sh
npm ci --prefix shared/ui
npm test --prefix shared/ui
npm run build --prefix shared/ui
npm audit --prefix shared/ui --include=dev
MACOSX_DEPLOYMENT_TARGET=13.0 cargo test --locked --manifest-path macos/src-tauri/Cargo.toml --all-targets -p dearping-core -p dearping-tauri-core -p dearping-macos
MACOSX_DEPLOYMENT_TARGET=13.0 cargo clippy --locked --manifest-path macos/src-tauri/Cargo.toml --all-targets -p dearping-core -p dearping-tauri-core -p dearping-macos
MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --locked --manifest-path macos/src-tauri/Cargo.toml
python3 macos/tools/verify-native-cli.py release-artifacts/release-1.1.1/macos-cli
node macos/tools/verify-host.mjs plain capsule
DEARPING_AUDIT_STRESS=1 node macos/tools/verify-host.mjs notch
node macos/tools/verify-quit.mjs api native
```

`notch` 的宿主验收要求自动识别到真机相机安全区。模拟的 `capsule` 记录为几何夹具。需要低层回归时沿用 [macOS 1.1.0 验收记录](MACOS_TESTING.md)中的原生烟测、稳定性及本机采集入口。各命令覆盖的范围分别记入结果。

### UI 核对

先运行 `npm run dev --prefix shared/ui` 启动本地 Vite，再在另一个终端构建并运行独立 WKWebView 截图工具。

```sh
xcrun swiftc -module-cache-path /tmp/dearping-ui-swift-cache macos/tools/verify-ui.swift -o /tmp/dearping-verify-ui
DEARPING_UI_FULL_AUDIT=1 /tmp/dearping-verify-ui release-artifacts/release-1.1.1/macos-ui
```

- 以 418×534 主小窗和 520×224 通知逐屏截图核对。覆盖简体中文、繁體中文、English、深浅主题、减少动态效果、键盘及中文输入法。逐项对照 [UI 自检清单](UI设计规范.md#14-新增--修改-ui-自检清单)。
- 原生主窗口覆盖发送、联系人、我的形象、编辑对象、记录、设置和设备。验证昵称保存、备注清空、好友直接同意、通知正文长文滚动、长昵称省略与完整辅助标签。
- 更新 `macos/tools/verify-ui.swift` 的相机长名称测试夹具。当前测试通过修改自己昵称并打开预览得到长名称，1.1.1 的自己的预览标题显示「来自 自己」。改用隔离好友送达带长昵称或备注的真实通知，再断言省略与辅助文字。
- 分别检查真实 WKWebView、Tauri 宿主、签名 App 与最终 DMG。边缘输入区、屏幕拓扑及键盘焦点以原生现象为准。

### 安装候选与回读

```sh
MACOSX_DEPLOYMENT_TARGET=13.0 node macos/tools/package.mjs --build
hdiutil verify macos/src-tauri/target/release/bundle/dmg/DearPing_1.1.1_aarch64.dmg
shasum -a 256 macos/src-tauri/target/release/bundle/dmg/DearPing_1.1.1_aarch64.dmg
```

- 从只读挂载的实际 DMG 检查 Finder 安装图、拖放链接、双心应用图标、`Info.plist` 版本、`arm64` 架构和最低 macOS 13.0。核对 hardened runtime 与实际签名、公证状态。项目现有脚本生成 ad-hoc 签名候选。
- 使用 `macos/packaging/verify-launch.py` 在已有 `state.json` 的隔离调试种子资料上验收候选 App，核对重复进程排除、重启后身份和私密权限。正常用户的 Application Support 数据与登录项用另设隔离账号验证。
- 验证 1.1.0 Mac 更新检查在可用的目标平台安装包存在时才展示更新。发布 DMG 后从对应发行页面匿名回下载，校验字节数、SHA-256、版本与构建来源。

## 4. 本轮开发验证与修复交接

| 验证项 | 当前证据 | Mac 对应复验 |
| --- | --- | --- |
| 动图原字节与时长 | 本机验证实际保存 PNG 和两帧 GIF。最终共享核心编译后再次通过本机加密 MQTT 发送 393,198 字节的 GIF，紧凑态和展开态均显示红、蓝两帧。总时长 120 秒的样本在上传、同步和接收端解码中保留两个各 60 秒的帧。 | 用 WKWebView 和真实 Apple Silicon 宿主复跑并记录两种通知状态，补实际 Mac↔Windows 验证。 |
| 同账号快照超限修复 | 修复重复 GIF 推高快照体积的问题。`repeated_large_gif_records_fit_one_device_snapshot_and_preserve_avatars` 通过真实本机加密 MQTT 验证近上限头像、15 条历史、新通知和已读回执。`device_gif_attachments_restore_after_legacy_record_projection` 以缺字段的旧协议投影验证回落和 GIF 补回。 | 使用真实 1.1.0 客户端做混合版本复验。旧协议投影和回环结果覆盖共享逻辑，实体旧版 App 的结果单独记录。 |
| 动图输入验证补强 | 核心验证 GIF 签名和宽高边界。`gif_must_have_matching_raster_header_and_bounded_dimensions` 覆盖头部不符和异常尺寸，界面继续用实际解码验证文件可显示。 | 验证上传、离线资料重放和旧资料回落遇到异常头像时，仍可正常查看联系人和接收消息。 |
| 显示名称和编辑 | 前置回归覆盖备注优先、清空备注回到昵称、旧名称沿用、晚到的旧昵称、保存和未保存导航保护。好友请求界面的填写备注浮层已改回直接同意。 | 核对历史数据升级、键盘和输入法、清空后重启、两端昵称更新和本地备注隔离。 |
| 设备时钟异常导致昵称无法更新 | 测试发现，先前缓存的异常未来时间可能一直压过后来正常的昵称。`remember_contact_nickname` 以接收时间加五分钟为上限。超出上限的更新保留当前昵称，异常缓存可被后来符合范围的记录恢复。回归为 `a_future_peer_clock_does_not_block_normal_nickname_updates_after_it_is_fixed`。 | 用隔离的跨平台资料记录校验时钟差、恢复后的昵称及已有备注。排查报告时分别记录测试设备时间与接收端观测时间。 |
| 并行读写资料的瞬时失败 | 重复存储测试在 Windows 观测到原子替换瞬时争用。现在对该平台的文件访问或共享冲突有限退避，保留已写完整的临时文件并在每轮重新核查目标。共享加载在发现现有目录项于打开前被替换时重试。Windows 定向回归 `a_temporarily_busy_state_file_can_be_replaced_without_losing_the_original` 核对持有读取句柄后释放的恢复。重测 15 轮，每轮 7 项，共 105 项通过。 | 复跑已存在资料的并发替换和读取边界。核对读取失败可重试、上一份完整资料可恢复，以及 Unix `0600` 权限、拒绝链接和原子替换均通过。 |
| Windows 窗口与隐私 | 已修复最小化后的标题细条和托盘恢复。普通桌面忙碌状态改用实际前台窗口几何判断，避免流程误把通知延后。 | 核对上表的 Mac 等效结果及真实主副屏、镜像和远程观看者。 |
| 预览版本与安装许可 | 共享网页的设置版本与模拟更新原先固定在 1.1.0，现在读取 `shared/ui/package.json`。1.1.1 的设置版本截图断言、前端 149 项及三语专项 20 项重测通过。Windows 安装配置从 `docs/` 引用许可正文并放入安装资源。 | 核对浏览器预览和已安装 App 都报告 `1.1.1`，并从实际 DMG 中回读许可正文及依赖清单。 |
| 安装界面和显示名 | Windows NSIS 使用 English、简体中文、繁體中文。由正式矢量标志渲染 512×512 图像，导出三倍密度的 450×171 页眉和 492×942 侧栏，等比显示以解决高 DPI 拉宽和模糊。简繁维护文案统一称「心念」。安装与升级按 Windows 显示语言设置已安装应用名称和可识别的快捷方式标签，保留原快捷方式的目标、图标和身份。宿主窗口标题与托盘提示的语言选择由共享层实现。 | 宿主跟随系统语言，Finder 使用本地化包信息。复验实际 DMG 的 Finder 图、拖放、安装后本地化显示名和覆盖升级，记录三语环境下的结果。通过 Retina 原图核对标志的清晰度和宽高比例。 |
| 好友码提示与网页预览不一致 | 三语好友码错误提示原先仍指向旧 DPF 前缀。提示和网页预览改为完整的 DPF2 格式，包含 64 个十六进制字符，统一处理分隔符与大小写。Rust 继续使用现有好友码协议。两种主窗规格乘三语的 6 个浏览器流程通过，覆盖完整码复制、旧码提示、分段新码和重置。12 张截图未记录 JavaScript 错误。 | 用三种语言验证复制粘贴、旧码提示、短码拒绝、自己的码拒绝和好友申请成功。用真实旧资料确认已有效配对的好友继续可用。 |
| 依赖审计 | 本轮在线 npm 审计覆盖 134 项且报告 0 条已知漏洞。OSV 查询覆盖 473 个不同 Rust 包版本，命中一项 Chrono 维护状态 INFO `RUSTSEC-2026-0543`。 | 对 Mac 候选所用的锁文件核对依赖，记录实际运行的审计时间及结论。 |

当前共享核心在 Windows 测试环境中通过 137 项单元和 15 项 MQTT 集成。对抗和调度专项各通过 18 项与 8 项。14 项既有 MQTT 集成额外重复八轮，共 112 项通过，新增大 GIF 场景另经复验。调度专项覆盖跨午夜、闰日及合成夏令时回拨，主机沿用原时区。

Chromium 视觉矩阵核对 408 张截图，其中 378 张主窗、30 张通知，边界、溢出及运行时错误均为零。普通屏、刘海和胶囊分别核对 13 项交互，共 39 项、5,652 帧。原始记录位于 `release-artifacts/release-1.1.1/ui/visual-matrix.json` 与 `popup-transitions.json`。这些结果覆盖共享 UI 和 Mac 布局及事件模拟。Mac 侧按本页命令补测原生 AppKit、WKWebView 和物理屏幕。

本轮发布全量测试、测试中修复的问题及最终重测证据见 [1.1.1 发行验收记录](RELEASE_VALIDATION_1.1.1.md) 和 [进度记录](PROGRESS.md)。Mac 原生构建、DMG、真实硬件以及 Mac↔Windows 实机联通均需 Mac 端附上实测结果。Windows 自动化和浏览器模拟对应各自的测试范围。

## 5. 已知平台边界

- [DP-MAC-001](../macos/KNOWN_ISSUES.md) 记录点击墙纸进入「显示桌面」时灵动岛收回可能顿挫，按已有范围作为待观察项。使用真实桌面手势和录屏核对时序。
- 共享保护依赖系统提供的显示及观看者信号。第三方会议方案、RDP 与不同显示器组合各自记录现象。
- 对外发布 Apple Silicon DMG 前记录具体 macOS 版本、架构、测试配置和未覆盖的硬件。额外架构的支持以对应构建和运行验证为准。
