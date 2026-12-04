# 给 macOS 端 Codex 的交接提示词

本交接对应 **DearPing 1.0.0**。用户已授权恢复全量测试并正式发布到 GitHub，本轮发行范围为 **Windows x64**。Windows 最终 Rust 124 项、前端 54 项通过；完整命令、安装验收、依赖审计及产物记录以 [RELEASE_VALIDATION.md](RELEASE_VALIDATION.md) 为准，发布状态与资产以 [v1.0.0 发布页](https://github.com/NCFXZ/DearPing/releases/tag/v1.0.0) 为准。

**macOS 原生宿主尚未实现，也未验证。** 共享代码、Windows 原生结果和本机实验室结果均不能作为 Mac 已通过的证据。早期测试文档保留历史过程，不覆盖本轮最终报告。

可直接复制给 Mac Codex：

```text
请在 macOS 上接手 DearPing（心念）1.0.0 的原生适配，直接完成实现、实际测试与可安装产物。
仓库为 https://github.com/NCFXZ/DearPing 。先获取 main 和 v1.0.0，记录实际 commit，阅读 docs/MACOS_CODEX_HANDOFF.md 全文，再按其中清单执行。
先读 AGENTS.md、docs/UI设计规范.md、docs/RELEASE_VALIDATION.md、docs/SECURE_PAIRING_PROTOCOL.md 和 shared/core/DEVICE_SYNC.md。
macos/ 目前只有说明文件；Windows 发行已获授权，windows/ 在 Mac 上严格只读，不覆盖 Windows 资产。
复用 shared/core、shared/tauri-core 和 shared/ui，不复制业务代码、不重新设计 UI；新增密码依赖最低要求 Rust 1.85。
保留 DPF2 公钥申请、私密 DP-MY 设备组、snooze_minutes 可选字段、未来默认日期、写盘失败完整回滚和现有已读/移除门禁。
完成 Menu Bar、窗口定位/不抢焦点、Retina/多屏/Spaces、系统外观、登录启动、捕获保护与更新适配，实际生成并安装 Mac 产物。
用隔离数据验证 Windows 与 Mac 双向消息、定时提醒、设备同步、已读/稍后、断网重连、移除和解除配对。
更新 PROGRESS.md，记录实际命令、目标架构、系统版本、产物路径与 SHA-256；未具备的硬件、证书、签名或公证明确列为未验，不借用 Windows 通过计数。
```

---

你正在 macOS 上接手 DearPing（心念）的原生适配。请直接完成实现、测试和可安装产物，不停留在方案阶段。先获取当前 `main` 和 `v1.0.0`，记录实际 commit，核对发行基线及后续变动与下面的接口是否一致。

## 先阅读与边界

1. 阅读 `AGENTS.md`、`docs/UI设计规范.md`、`docs/PROGRESS.md`、`docs/RELEASE_VALIDATION.md`、`docs/SECURE_PAIRING_PROTOCOL.md` 和 `shared/core/DEVICE_SYNC.md`。最终验证以 `docs/RELEASE_VALIDATION.md` 为准，其他测试文档中的旧计数只代表对应阶段。
2. **在 Mac 上 `windows/` 严格只读**。只读参考 Windows 宿主；实现放在 `macos/`，共用逻辑放在 `shared/`，变更记录放根目录。不要移动、删除或重写 Windows 文件，不覆盖其已发布安装包。
3. 目前 `macos/` 仅有 README，**没有已完成的 Mac 原生宿主**。请创建 `macos/src-tauri/` 及必要构建配置，不把 Windows 宿主改名后直接交付。
4. 保持精简改动、复用现有 UI 和协议。不要重新设计界面、捏脸、重生成图片或替换已认可的动画。UI 修改先遵循规范及 `shared/ui/src/styles.css` 的令牌、`components/Icons.tsx` 的图标。

## 当前共享实现

- `shared/core/`：资料、联系人、提醒调度、加密 MQTT、同用户设备组、终态回执、持久化、更新下载。
- `shared/tauri-core/`：Tauri 宿主、窗口事件、托盘菜单、IPC 注册、调度事件转发、更新编排。
- `shared/ui/`：React / TypeScript 共用界面、三语、菜单 / 确认 / 折叠动效、头像和待机动画。
- `shared/core/src/platform.rs`：`PlatformAdapter` 是平台实现的边界。入口参考 `windows/src-tauri/src/main.rs`，调用 `dearping_tauri_core::run(context, adapter)`；不要复制一套业务服务或 UI。

必须保留：

- 10 款图片人物及小白 / 小金毛 SVG 角色、圆形头像、上传 / 取消编辑；图片人物只待机，眨眼 / 呼吸连贯，关闭或收起后停止绘制，支持减少动态效果。
- 最近发送只保留最后 3 条不同文本，长中文 / 英文 / 表情省略，圆形 X 不裁切；记录卡片「…」菜单删除记录及再次发送回填；提醒菜单无顶部弹窗预览项。
- 再次发送先回填原文和原接收人，由用户确认，不自动发送；联系人不可用时禁用，不能自动改发给自己或别人。
- 联系人按钮「解除配对」。沿用确认框，静默同步双方列表移除、停止关联提醒，不发送解除通知或声音；历史保留。三语文案沿用当前实现。
- 返回发送页双头像连同黑底、边框一起透明度淡入，内部图片保持不透明以免先露黑圈；稳定挂载且不继承返回按钮的按压缩放，不能抖动。设置选择胶囊不随选项文字变短；名称自动保存；删除提醒、记录、设备及解除配对均保留现有确认行为。
- 未配对提示使用真正的句内链接，紧接前文并自然折行；好友码复制成功仅显示居中对勾，隐形常态文案保留按钮尺寸。不要改回整块换行的原生按钮或让成功反馈撑宽胶囊。
- 「某天」默认日期和时间取自同一个当前时间加 30 分钟的本地时刻，跨午夜、月末、闰日和跨年时一起前进；不要把今天日期和明天时间重新组合。

## Mac 原生适配任务

实现 `MacosPlatformAdapter`，逐一检查当前 trait，不能遗漏默认空实现代表的能力：

- `platform_name()` 返回 `macos`；`app_data_dir()` 使用当前用户 Application Support 下稳定的 DearPing 目录，避免写到应用包或依赖工作目录。
- Menu Bar 常驻：模板图标、左键显示 / 隐藏主窗、右键菜单、关闭主窗只隐藏、退出真正结束；三语菜单与 `system_locale()`（BCP-47）对应当前语言偏好。
- 主小窗跟随菜单栏图标所在显示器，处理多屏、负坐标、Retina、菜单栏 / Dock / 可见工作区。明确 Tauri 返回坐标与 AppKit points / backing pixels 的换算，不混用 Windows 的缩放公式。
- 屏幕顶部通知：不抢键盘焦点，支持全屏 Spaces、刘海与非刘海屏、外接屏、显示器移除、睡眠恢复。选择可验证的 Tauri / AppKit panel 方案，核对本机 SDK 支持的 API 和线程要求。
- **raw handle 注意**：共享 `extract_raw_window_handle` 对 AppKit 返回的是 **NSView 指针，不是 NSWindow 指针**。须在正确线程通过 view 获取所属 window；不得直接当 HWND 或 NSWindow 使用。需要桥接时用目标平台 cfg 和明确接口，避免无验证的对象类型转换。
- 共享宿主部分顶部通知工作由 Tokio 后台任务调用；AppKit 获取窗口 / 屏幕和修改窗口要调度到主线程，避免在已处于主线程时同步等待主线程造成自锁。
- 当前共享宿主先选择托盘所在 monitor，把全局托盘坐标减去该 monitor 的物理 origin，再调用 adapter；adapter 返回的局部位置会由宿主加回 origin。Mac 不要重复加 origin 或重复缩放，具体以当前实现和 Retina 真机结果为准。
- 原生外观：`system_appearance()` 提供重透明偏好、主题色与 `WindowBackdrop::Vibrancy` / fallback；处理系统深浅色、辅助功能减少透明度 / 动态效果。不要叠两层材质、圆角或阴影。
- 窗口尺寸：网页验收外框 418×534；Windows 原生 366×482 是卡片本身，不含网页阴影边。结合 `native_window_frame` 和实际 UI 令牌选择 Mac 窗口尺寸，避免重复留边或裁切。顶部通知当前画布 520×224，菜单也要完整可用。
- 开机登录启动：按本机支持的部署目标实现 SMAppService 或合适的兼容方案；准确反映系统真实状态，尊重用户之后关闭，不每次启动强行重开。
- 自启变更必须沿用共享宿主的事务语义：系统修改失败不保存成功状态；写盘失败恢复原系统设置。`autostart_change_failed` / `autostart_save_failed` / `autostart_restore_failed` 已有三语说明，分别表示系统更改失败、保存失败但已恢复、保存及恢复失败需检查系统启动设置；Mac adapter 不能吞掉系统错误或假报成功。
- 屏幕共享隐藏与捕获保护：评估现代 macOS 的实际采集行为，不能仅凭某个 flag 宣称对所有录屏工具有效；**外接屏不等于正在共享**。若能力有限，提供准确的降级行为并记录实测范围。
- 单实例：同一数据目录不能有两个进程并发写 `state.json`；不同隔离测试目录可独立运行。
- 更新：补齐 `install_update_file`、`open_external_url`。复用共享的本仓库 HTTPS、重定向、大小和 SHA-256 校验，不放宽 CSP / 导航门禁，不执行任意路径或把路径拼入 shell。应用签名、公证、替换权限及重启需按 Mac 能力设计；不支持自动替换时明确安全回退，不假报成功。

## 协议与数据兼容要求

所有参与电脑需要运行支持相同门禁的版本。已有字段采用默认值迁移，不重建用户身份或清空资料：

- `DPF2-` 好友码是完整公钥地址，用于发起经对方同意的安全申请，不是后续房间的共享秘密。`DP-MY-` 我的设备码是私密的设备组凭据；设备组使用独立加密房间，不能把这两类码混用。
- 重连顺序必须先设备资格、解除控制和已读回执，再放行消息 / 提醒 / 缓存发布。不能复用旧 MQTT session 的未确认请求绕过预检。
- 终态已读 / 删除墓碑、每次通知时段、稍后处理均保持幂等；一台已读后其他电脑不再提醒，包括断线重连和重启。
- `removed_members` / `removed`：旧电脑移除后不再同步，需显式以新设备 ID 重新加入；不能被旧快照复活。
- `revoked_pairings`：双方静默解除，旧房间永久作废；已有配对不能通过直接换 / 清秘密绕过解除，重新配对通过现有好友申请与同意流程生成新房间。
- `patch_preferences` 只提交变化字段，锁内合并，避免本机主题修改覆盖远端刚同步的勿扰状态；其他本机偏好不跨设备同步。
- `delete_history {id}` 仅删除自己的展示记录并同步自己的设备，不删除消息、读回执或对方历史；写盘失败回滚。
- `WireLiveEvent::Snooze` 新增可选 `snooze_minutes`，当前发送方写入实际选择的 1–120 分钟整数；缺少字段的旧消息仍可反序列化，接收方按 `snoozed_until_ms` 安全推算并限制范围。不要丢弃这个字段或把回执一律显示为 10 分钟；系统标题由严格元数据匹配后按实际分钟三语化，用户消息原文不翻译。
- 核心保存失败保留完整检查点并回滚：用户写操作、设备注册 / 改名、偏好、MQTT 入站状态 / 实时事件、到点调度均不能把失败修改夹带到下一次保存。通知 / 回执、`last_fired_slot`、队列及同步版本需要一起恢复；保存前不能发出通知或发布成功结果，失败后仍可重试。复用现有共享实现，不在 Mac 分叉一套保存顺序。
- 移除不远程擦除旧电脑数据，不轮换已经持有的共享密钥，不能约束旧版或恶意客户端；不要声称是服务器账号注销或密码撤销。

## 构建与资源

- UI 使用现有 `package-lock.json` 与锁定的 Tauri CLI；`npm ci --prefix shared/ui`、`npm test --prefix shared/ui`、`npm run build --prefix shared/ui`。
- Windows 的 `build:windows` 包装器明确拒绝非 Windows，不在 Mac 调用它。新增 Mac 自己的构建入口；核对 Tauri hook 工作目录、`frontendDist`、开发源与生产 CSP。
- Rust 宿主共享两个 path crates，按 Mac SDK / 部署目标选择依赖与 Tauri 透明窗能力；不要把 `windows-sys` 拷入 Mac 宿主。先实际安装缺失依赖再测试。
- 新密码库要求 **Rust 1.85 或更新版本**；使用兼容的本机 stable 工具链及当前锁定依赖，不降级密码库以迁就旧工具链。共享 crates 和 UI 当前版本均为 `1.0.0`，Mac 配置和产物应采用明确一致的版本。
- 图标参考 `shared/assets/icon/README.md`，可用 `app-icon*.svg`、≤32px 简化图与 `icon-composer/` 分层资源，在 Mac 生成所需 `.icns` / `.icon` / menu template。不直接把 Windows `.ico` 当 Mac 图标交付。
- 按当前机器架构先完成可安装应用；有工具链时再验证 Intel / Apple Silicon 或 universal。不要把未测架构标为支持。签名、公证需真实证书与身份；缺少时交付并注明未签名 / 未公证，不编造通过记录。
- 当前共享更新器按操作系统选择资产；若发布多个 Mac 架构包，应增加明确的架构匹配并回归 Windows，或使用已验证的 universal 包，避免下载到错误架构。

## 验证与交付

1. 测试共享核心、真实 MQTT loopback、IPC / native adapter 与全部前端测试，实际统计当前数量；不机械套用 Windows 的旧结果。
2. Mac 真机逐屏核对简体 / 繁体 / English、浅色 / 深色、418×534 主小窗及通知；检查长文本、菜单向上翻转、确认、键盘、滚轮 / 触控板、双头像返回闪动和角色清晰度。
3. 实测菜单栏定位、焦点、全屏 / Spaces、刘海、多屏 / Retina、睡眠唤醒、断网重连、开机启动、单实例、共享屏幕隐藏及更新降级。硬件或证书缺失要明确记录未验项。
4. 用隔离数据做 Windows ↔ Mac 双向消息 / 提醒、同用户设备组、已读 / 稍后、离线重连、移除旧设备、解除配对、历史删除测试；不得删除或覆盖真实用户数据。
5. 修复后重测，记录实际命令、结果、安装产物路径和校验值，更新 `PROGRESS.md`，写明 Windows 需跟进的共享变更；不能越过只读边界去改 `windows/`。
6. 提供可安装 Mac 产物和简洁测试说明，保留测试入口；报告目标架构、最低系统、签名 / 公证状态、完成项与剩余限制。保持既有 GitHub Windows 资产不变。

先完成可运行的 Mac 宿主和可靠数据兼容，再完善原生细节；不要用静态网页截图代替 Mac 原生验收。

## 最新共享协议补充

- 好友请求采用 `DPF2` 完整公钥地址和请求绑定的加密控制证明。旧短码与旧申请分发过的 `DP-REQ-` 密钥不再可用；保留名称和历史，需通过既有流程重新申请并同意。不要恢复旧协议兼容入口或用普通状态同步替代审批。
- 身份私钥 / 好友码原子同步，待处理请求临时私钥需随同用户加密数据保留；前端快照不暴露新增握手私钥。`SyncInbound::StateSnapshot` 和 `LiveEvent` 包含认证来源 `room_id`，平台桥不得丢失该字段。
- 新增依赖 `x25519-dalek 3.0.0` / `curve25519-dalek 5.1.0`，最低 Rust 1.85。另一端需更新工具链、使用同版共享核心和前端，并实测 v2 申请 / 同意 / 撤回 / 离线审批与旧数据迁移。
- Windows 最终 Rust 124 项 / 前端 54 项通过，详细范围和后续安装验收以 `RELEASE_VALIDATION.md` 为准。Mac 必须重新实际运行并记录自己的结果，不套用这些计数当作 Mac 验收；本文件不声明任何 Mac 架构、签名、公证或原生能力已经通过。
