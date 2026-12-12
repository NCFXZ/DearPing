# PROGRESS.md — DearPing（心念）开发进度

记录项目的阶段性进展、已完成任务及跨平台待同步事项。每次完成任务后须及时更新本文件。

---

## 当前状态

- **Windows x64**　1.2.2 已完成[本机功能对齐与测试](#2026-12-12--windows-122-功能对齐与测试)，NSIS 为未发布的测试包。上次[发布验收](#2026-12-05--windows-121-发布验收)为 1.2.1。快捷发送默认 `Ctrl + Shift + 空格`。
- **macOS**　Apple Silicon 1.2.2 构建 1203 支持 macOS 13 及以上。1.2.1 构建 1202 可在应用内增量更新。 [1.2.2 发行](https://github.com/NCFXZ/DearPing/releases/tag/v1.2.2)
- **目标平台**：Windows & macOS 双端
- **技术栈**：Tauri v2（Rust + TypeScript / Vite / React）
- **跨设备同步**：DPF2 公钥地址与 X25519 独立请求 / 审批证明、AES-256-GCM + HKDF-SHA256、公共 MQTT over TLS 通道（离线 Retained 同步，传输层解耦）

---

## 进展记录

### 2026-12-01
- **[docs]** 创建 `AGENTS.md`，明确项目背景（DearPing / 心念，情侣为主并兼容亲友）、`windows/` / `macos/` / `shared/` 目录隔离规范、跨平台只读保护规则、模块解耦与最小化改动原则，以及 `PROGRESS.md` 维护要求。
- **[docs]** 初始化 `PROGRESS.md`。
- **[shared / windows / macos]** 按用户授权初始化根目录 `shared/`、`windows/`、`macos/` 三个平台隔离目录及各自职责说明 `README.md`（后续在 Windows 下恢复 `macos/` 只读保护）。
- **[docs]** 确认双端技术栈（Tauri v2: Rust + TypeScript）及无服务器跨设备同步方案（E2EE + 公共实时 MQTT 通道），完成 Windows 本地编译环境搭建（Node.js v24、Rust 1.100.1 MSVC、VS 2022 C++ Build Tools）。
- **[shared]** 实现平台无关 Rust 核心库 `shared/core/`（`dearping-core`）：
  - `domain.rs`：提醒、即时消息、情侣/亲友对象、历史记录与同步状态模型。
  - `crypto.rs`：配对口令生成、HKDF-SHA256 匿名房间/密钥派生、AES-256-GCM 端到端加密。
  - `scheduler.rs`：每天多时间点重复、定时一次、稍后 10 分钟延迟调度与中文下次触发文案。
  - `storage.rs`：`StateStore` 抽象与本地 JSON 持久化实现。
  - `sync/`：`SyncTransport` 传输抽象与 `MqttSyncTransport`（Native TLS，Retained 离线状态同步 + Live 即时推送）。
  - `platform.rs` & `service.rs`：`PlatformAdapter` 平台抽象契约与核心业务编排（6 项单元测试全部通过，零告警）。
- **[shared]** 实现跨端共享 Tauri v2 壳逻辑 `shared/tauri-core/`（IPC 命令、系统托盘、主小窗/顶部弹窗编排、后台 2 秒调度循环与同步事件转发）。
- **[shared]** 实现一套双端共用前端 `shared/ui/`（React + TypeScript + Vite，构建产物 57 kB gzip），严格对照参考图还原：
  - 主小窗「定时提醒（每天重复多时间点 / 仅一次日期时间）」「立即发送」；
  - 「已有提醒（每天重复 / 定时一次 / 立即发送）」与保存成功提示条、底部「全部记录」；
  - 顶部居中暗黑灵动岛动态弹窗（内置 6 款动态卡通小人 + 自定义头像上传、「稍后 10 分钟」「✓ 知道啦」与弹性展开/收起动画）；
  - 「设置与配对」面板（情侣/亲友多对象、安全口令一键生成与复制、加密通道配置、开机自启、预览弹窗）。
- **[windows]** 实现极薄 Windows 平台适配与 Tauri 入口 `windows/src-tauri/`（`WindowsPlatformAdapter`：Win32 `WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE` 顶部无焦点悬浮窗、托盘小窗定位、注册表开机自启、应用图标生成），全程严格保持 `macos/` 只读未改动，Windows 可执行程序编译通过（0 errors / 0 warnings）。
- **[windows]** 修复直接运行 `dearping-windows.exe` 时连接 `127.0.0.1:1420` 失败的问题：在 `windows/src-tauri/Cargo.toml` 默认开启 `custom-protocol` 内嵌前端静态产物，并完成独立无黑框 Release 版编译（`target/release/dearping-windows.exe`）。
- **[shared / windows]** 视觉与动效精修（对齐 Apple 规范）：
  - 新增 `shared/ui/src/utils/g3Squircle.ts`，实现数学精确的 **Apple G3 连续曲率圆角（60% corner smoothing）** 与顶部刘海内凹圆弧（Concave Ear）路径生成器，同时应用于顶部灵动岛弹窗与主小窗面板。
  - 重构 `PopupCard.tsx` 为 `requestAnimationFrame` 真实阻尼弹簧物理引擎（展开横向略先导+轻弹性过冲+内容分段模糊缩放浮现，收回临界阻尼向顶部中轴回吸），彻底避免 CSS `scale` 导致的圆角压扁失真。
  - 升级为苹果三层光学弥散阴影 + 顶部渐隐高光描边，并扩大 `windows/src-tauri/tauri.conf.json` 透明窗口阴影安全边距（`popup: 520×224`、`main: 418×534`）与 `shared/tauri-core` 收回隐藏延时（440ms），彻底消除窗口边缘阴影裁切。
- **[shared / windows]** 解决首次弹出卡顿并全面重构双窗口动画与控件体系（圆形 / 胶囊 / 圆角矩形）：
  - `shared/tauri-core/src/lib.rs`：启动时无焦点静默预热透明 `popup` WebView2 合成表面，弹出时先唤醒窗口 1–2 帧再发送动画事件，彻底消除 Windows WebView2 首次弹出冷启动卡顿。
  - `shared/ui/src/components/PopupCard.tsx`：改为纯 DOM Ref 驱动的 0-React-rerender 弹簧物理循环 + GPU 预模糊静态阴影层缩放（消除每帧多重高斯模糊与 `clip-path` 字符串重解析），按 Apple HIG 升级为圆形深色玻璃头像框、Dark Mode 60% 次级标签/Semibold 主文案与胶囊动作按钮。
  - 新增 `SegmentedPill.tsx`（全站滑动胶囊分段控件）与 `TimeCardInput.tsx`（移除 Windows 原生丑陋大黑时钟图标，升级为干净圆角矩形时间卡片 + 居中浮层小时/分钟胶囊选择器）；设置页复选框升级为 iOS 绿色胶囊开关，立即发送页新增快捷胶囊短语。
- **[windows]** 修复增量构建缓存旧图标问题：在 `windows/src-tauri/build.rs` 显式添加 `icons/` 与 `shared/ui/dist` 的 `cargo:rerun-if-changed`，调整 `tauri.conf.json` 优先使用 `128x128.png` 提升高分屏托盘清晰度，清理并重新编译 Release 版成功嵌入最新粉白玻璃双心图标。
- **[shared / windows]** 完整审查并修复菜单全部 4 个界面的交互、布局与体验问题，并将 Windows 可执行文件正式命名为 `DearPing.exe`：
  - 新增 `DateCardInput.tsx` 自定义苹果风日历浮层（含「今天 / 明天 / 后天」胶囊快捷选与圆形日期格），彻底修复 Windows WebView2 下隐藏原生 `<input type="date">` 点击无响应问题；修复时间/日期浮层按 `Esc` 误隐藏整个应用的冒泡问题。
  - 修复创建/发送界面：每日时间槽改用稳定 key + 新增自动滚动；向未配对远程对象发消息/建提醒时不再误报“已跨设备发送”，改给出诚实提示与一键「去配对」入口；微调主按钮高度与禁用态对比度。
  - 修复「已有提醒」与「全部记录」：下拉菜单支持点击外部/`Esc` 关闭且底部卡片自动向上展开不裁切；每日重复卡片内联展示全部时间点胶囊；立即发送卡片新增一键圆形重发按钮；切换 Tab 自动清理旧提示条；「全部记录」新增「全部 / 定时提醒 / 立即发送」筛选胶囊。
  - 修复「设置与配对」与顶栏导航：统一单行 macOS 风格顶栏返回导航（消除重复导航按钮并释放垂直空间）；补全联系人的圆形头像选择器与「我的形象」顶部实时弹窗预览卡（支持自定义上传图即时预览）；加密通道页增加「恢复默认」、自定义鉴权折叠区并隐藏数字框丑陋上下箭头；全站统一细胶囊滚动条。
  - 将 `windows/src-tauri/Cargo.toml` 产物正式命名为 `DearPing.exe`（既符合产品名，又绕开 Windows Explorer 对旧 `dearping-windows.exe` 的过期图标缓存），已实测提取 `DearPing.exe` 内嵌图标确认为新粉白玻璃双心图标。
- **[shared]** 新增 App 图标候选方案 `shared/assets/icon/concepts/`：5 款 1024×1024 SVG（V1 心语气泡 / V2 灵动岛 / V3 心形闹钟 / V4 团子心念 / V5 双心玻璃），统一使用 iOS 26 风格连续曲率超椭圆遮罩（n = 4.6，G3+ 曲率连续，等效圆角约 24%，见 `squircle-mask.svg`），附 `preview.html` 与 `overview-round1.png` 多尺寸对比预览，待选定后导出各平台正式图标。
- **[shared]** 按反馈追加第二轮简洁版图标 5 款（M1 纯心 / M2 气泡心 / M3 心跳 / M4 小岛 / M5 一笔心，单一图形、扁平少层次），同一遮罩；`preview.html` 同时展示两轮，简洁版总览见 `overview-minimal.png`。
- **[shared]** 选定 V5「双心玻璃」并精修为正式稿 `shared/assets/icon/app-icon.svg`（浅色）与 `app-icon-dark.svg`（深色外观）：粉心增加立体内阴影/内高光/光泽与彩色投影，玻璃心增加放大折射磨砂、边缘厚度辉光、边缘折射带、双侧高光与接触投影；对比与多尺寸预览见 `app-icon-preview.html` / `app-icon-overview.png`。
- **[shared / windows]** 导出并替换正式图标：
  - 新增 `shared/assets/icon/app-icon-small.svg`（≤32 px 专用简化版，无模糊、前心描边）与 `shared/assets/icon/icon-composer/`（macOS 26 Icon Composer 分层素材：背景浅/深、粉心、玻璃心）。
  - 新增无依赖导出工具 `shared/assets/icon/tools/export-icons.js`（无头 Chrome/Edge 按尺寸矢量渲染，生成 PNG 与 BMP+PNG 混合多尺寸 ICO），说明见 `shared/assets/icon/README.md`。
  - 替换 `windows/src-tauri/icons/` 下占位铃铛图标：`32x32.png`、`128x128.png`、`icon.ico`（16/20/24/32/40/48/64/96/128/256 px）；托盘图标经 `default_window_icon()` 同步更新。Debug 版编译通过，已从 exe 提取图标确认嵌入成功（Release 版因程序运行中未重编）。
- **[shared / docs]** 全量 UI 视觉审查与对齐，建立设计规范与统一动效体系：
  - 新增根目录 **`UI设计规范.md`**（字号阶梯 11/12/13/14/18/22、颜色/间距/圆角/阴影/层级令牌、控件高度阶梯 40/36/32/28/24/20/44、图标与头像尺寸、各组件规格、动效令牌与入场/出场/按压规则、灵动岛弹簧参数、自检清单），并在 `AGENTS.md` §4.3 加入「UI 必须遵循该规范」的强制规则。
  - `shared/ui/src/styles.css` 按令牌重写：消除 14 种零散字号（含 .5px）与 700 字重、统一控件为整数高度（原 24.4/26.6/31/35/35.6/38/39.1 等）、合并 ~10 种近似灰色、统一卡片内边距/圆角/阴影、所有内容右缘对齐 16px 内容边线（滚动区改用借边距 + `scrollbar-gutter`）。
  - 修复缺陷：时间/日期选择器被带 `transform` 的祖先截断、兄弟分段文字透出（新增 `OverlayPortal.tsx` 挂载到卡片顶层）；设置页所有文本输入框塌陷为 ~18px；暂停卡片的下拉菜单被一并半透明；编辑器底栏「取消」被拉伸到 236px；字段组内分段控件多出 12px 间距；日期与时间卡片数值字号不一致（18 vs 21）。
  - 统一导航：「全部记录」与「设置与配对」同为子页面样式（‹ 返回 + 顶栏居中标题 + 三栏网格真居中），去掉重复的内容区大标题；顶栏/底栏幽灵按钮光学对齐到内容边线。
  - 新增 `Icons.tsx` 统一 SVG 线性图标集，替换全部 `‹ › × ··· ▾ ✓ + −` 文字字形。
  - 动效：新增 `utils/motion.ts`（`MOTION` 常量 + `usePresence` 出场辅助）；入场动画改 `fill-mode: backwards`；选择器、下拉菜单（锚点角缩放）、保存提示条、设置轻提示新增 160ms 出场；时间点删除与提示条改为高度折叠过渡；悬停 150ms / 按压 120ms 与 0.96/0.92/0.98 三档按压缩放全站统一；支持系统「减少动态效果」。
  - 开关改为 52×24 胶囊轨道 + 32×20 横向胶囊滑块（按压拉伸），开启色保持绿色。
  - 验证：`tsc` 与 `vite build` 通过；浏览器 418×534 / 520×224 视口逐屏核对（新建提醒三种模式、时间/日期选择器、已有提醒三个分组与菜单、全部记录、设置三个分区与对象编辑器、顶部弹窗），未在 Windows 真机 Tauri 窗口内复测。
  - **[macOS 端待同步]** 无代码改动需求（前端双端共用）；macOS 端适配窗口外壳时须保持 `UI设计规范.md` §2.1 的卡片尺寸与阴影安全边距。
- **[shared / windows]** 第二轮 UI 反馈修正：
  - 顶栏品牌改为 `BrandMark.tsx` 双心 Logo（去掉超椭圆底板，玻璃心随深浅色变化），同步状态改为 Logo 右下角角标（待配对时隐藏）。
  - 设置第三个分区「加密通道」改为「设置」：含「加密通道 ›」（进入二级页面，顶栏标题切换为「加密通道」、返回回到设置列表）、开机自启、预览弹窗、退出心念。
  - 返回按钮左右视觉留白对称；胶囊按钮首尾图标抵消字形留白；分段控件与开关滑块改为「铺满轨道 + 透明边框做间隙」，上下留白在 175% 等缩放下严格相等（实测分段 5/5 设备像素）。
  - 主题色改为跟随系统：新增 `PlatformAdapter::system_appearance()`（带默认实现，向后兼容）与 `get_system_appearance` 命令；Windows 读取 `AccentPalette`（浅色用 Dark1、深色用 Light2，文字色按对比度自动选择）。
  - 深色模式：全部令牌按 `prefers-color-scheme` 提供深色值；毛玻璃：Windows 主小窗改为 366×482 原生窗口（`shadow: true` 系统圆角/描边/阴影）+ Tauri `Effect::Acrylic`，前端在 `data-backdrop="glass"` 时使用半透明表面；系统「透明效果」关闭时自动回退实色。修复冷启动早于原生 setup 导致外观读取失败（增加重试）。
  - 验证：`tsc`、`vite build`、`cargo build` 通过；Windows 真机（175% 缩放、深色模式）确认系统圆角、无残留 G3 描边、Acrylic、系统主题色生效。开关透明边框方案的真机复测与 `UI设计规范.md` 的同步更新**尚未完成**。
  - **[macOS 端待同步]** 实现 `MacosPlatformAdapter::system_appearance()`（`NSColor.controlAccentColor`、`accessibilityDisplayShouldReduceTransparency`、返回 `WindowBackdrop::Vibrancy` + `native_window_frame: true`），并在 macOS `tauri.conf.json` 中把主小窗改为卡片尺寸、去掉阴影边距。
- **[shared]** 增强浏览器实时预览模式（`!isTauriRuntime`）：新增开发期专用彩色流光壁纸 `shared/ui/dev-preview/wallpaper.jpg`（不放入 `public/`，不进入正式构建产物），并在 `appearance.ts` / `api.ts` / `styles.css` 中仅为浏览器预览启用 `data-preview="true"` 与 `data-backdrop="glass"` + `backdrop-filter: blur(40px) saturate(180%)`，方便在网页端直接直观审查毛玻璃透色与对比度效果。

### 2026-12-02
- **[shared / windows / docs]** 完成 13 项 UI 与核心功能迭代并通过全量构建与浏览器逐屏实测验收：
  1. **顶栏与导航**：统一深浅背景下左上角双心 Logo 悬停底色（`--brand-hover`）；点击左上角 Logo 直达「情侣与亲友」；右上角 `···` 替换为设置齿轮图标（`IconSettings`）点击直达「设置」。
  2. **情侣与亲友管理**：关系分类「情侣/伴侣」统一简化为「伴侣」；对象卡片去掉「移除」按钮（仅保留「编辑」），将红色「移除」移至对象编辑页底栏最左侧并增加二次确认弹窗（`OverlayPortal` + `usePresence`）；配对引导文案仅在尚无任何伴侣/亲友时显示，添加对象后自动隐藏；清理编辑页重复括号提示（`对方称呼` / `共享配对口令`）。
  3. **对方形象实时自主同步**：移除对象编辑页的手动头像选择器；新增 `WireLiveEvent::ProfileUpdated` 与 `WireStateSnapshot` 实时形象同步，对方在「我的形象」修改内置小人或自定义头像后，本端联系人列表与后续提醒弹窗自动实时更新。
  4. **外观主题与高不透明度毛玻璃浮层**：新增「外观主题」分段控制（`跟随系统 / 浅色 / 深色`），支持 `data-theme` 覆盖与原生窗口主题同步（`set_theme`）；新增高不透明度 `--bg-sheet`（浅 95% / 深 94%）+ 12px 遮罩模糊，彻底解决时间/日期选择器毛玻璃下透字杂乱问题；深色 `--danger` 校准为 `#ff6961` 保障彩色壁纸毛玻璃下清晰可读。
  5. **请勿打扰与月亮标识**：设置新增「请勿打扰」开关（默认关闭），开启后静音拦截自动弹窗（消息仍落盘记入历史、手动预览不受阻）并经 E2EE 实时广播至配对房间；开启后在首页「提醒对象」分段胶囊与「情侣与亲友」卡片称呼后显示靛紫小月亮标识（`IconMoon`）。
  6. **紧凑灵动岛与点击展开**：设置新增「自动展开通知」开关（默认关闭）；关闭时顶部灵动岛先以 `276×46` 紧凑胶囊弹出（左：圆形头像 + 称呼；右：发光点 +「新消息」），鼠标点击后沿用同一零重渲染弹簧引擎平滑绽放为 `398×124` 完整卡片；浏览器预览支持点击「预览顶部灵动岛弹窗」直接切换 `#popup` 并在关闭后自动返回主面板。
  7. **共享屏幕防打扰与防采集**：设置新增「共享屏幕时不显示弹窗」开关（默认开启）；`PlatformAdapter` 新增向后兼容默认方法 `is_screen_sharing_or_presenting()` 与 `set_popup_capture_excluded()`；Windows 端接入多显示器/远程会话检测（`GetSystemMetrics`）、演示/全屏状态检测（`SHQueryUserNotificationState`）以及弹窗防录屏采集标记（`SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`）。
  - **关键文件**：`shared/core/src/{domain.rs,platform.rs,service.rs,sync/mod.rs}`、`shared/tauri-core/src/{commands.rs,lib.rs}`、`windows/src-tauri/{Cargo.toml,src/platform_windows.rs}`、`shared/ui/src/{types.ts,api.ts,main.tsx,PopoverApp.tsx,styles.css,utils/appearance.ts}`、`shared/ui/src/components/{Icons.tsx,SegmentedPill.tsx,CreateView.tsx,SettingsModal.tsx,PopupCard.tsx}`、`UI设计规范.md`。
  - **验证**：`npm run build`（49 kB CSS / 218 kB JS，零壁纸打包进产物）、`cargo test -p dearping-core`（7/7 通过）、`cargo build --release`（`DearPing.exe` 零告警编译通过）、浏览器 `http://127.0.0.1:1420` 与 `#popup` 逐屏实测零控制台报错。
  - **[macOS 端待同步]** 在 `MacosPlatformAdapter` 中覆写 `is_screen_sharing_or_presenting()`（检测外接显示器数量 `NSScreen.screens.count > 1` 或屏幕共享/录屏状态）与 `set_popup_capture_excluded()`（设置弹窗 `NSWindow.sharingType = .none` 禁止共享屏幕捕获），并配合 `set_theme` 验证浅/深外观切换。
- **[shared / docs]** 完成第二轮 5 项界面与图标精修：
  1. **「提醒对象」升级为下拉菜单**：新增通用毛玻璃下拉组件 `shared/ui/src/components/SelectDropdown.tsx`（经 `<OverlayPortal>` 渲染，支持自动翻转、滚动列表与弹簧进出场），在 `CreateView.tsx` 中替换原分段控件，适配 1 个至任意多个联系人（展示圆形头像、称呼、请勿打扰月亮与关系徽标）。
  2. **全站图标替换为微软官方 Fluent UI System Icons**：在 `shared/ui/src/components/Icons.tsx` 将全部 15 个图标替换为官方 `@fluentui/svg-icons`（16px Regular / 20px Regular / 16px Filled）精确矢量路径，零新增 npm 依赖包体积。
  3. **左上角 Logo 悬浮改为正圆**：将 `.dp-topbar-brand-btn` 调整为 `32×32` 正圆（`border-radius: 50%`），配合 `BrandMark height={20}` 光学居中对齐。
  4. **「设置」页分类重构与主题下拉化**：「外观主题」改为行内右对齐下拉菜单；设置项归类为「外观与通用」「通知与弹窗」「同步与应用」三组，一屏完整呈现无溢出；移除设置页中的「预览顶部灵动岛弹窗」。
  5. **编辑页操作按钮始终固定置底**：将 `SettingsModal.tsx` 中对象编辑（「移除 / 取消 / 保存对象」）、我的形象（「保存资料」）与加密通道（「保存并重连」）的操作栏移出滚动体，改为 `.dp-settings-footer` 始终停靠卡片底部。
  - **验证**：`tsc && vite build`（53 kB CSS / 223 kB JS）、`cargo check` 与 `cargo build --release`（`windows/src-tauri/target/release/DearPing.exe` 零告警编译通过），并在 `http://127.0.0.1:1420/` 完成全部 5 项交互与布局浏览器实测（零控制台报错）。
  - **[macOS 端待同步]** 无额外原生代码改动（全为 `shared/ui` 双端共用变更）。
- **[shared / windows / docs]** 完成统一下拉视觉、简/繁/英三语适配及 GitHub Releases 自动更新功能：
  1. **统一下拉菜单触发器风格**：将 `SelectDropdown` 的 `size="md"`（「提醒对象」）与 `size="sm"`（「外观主题」「界面语言」）统一为一致的胶囊白卡样式（`--radius-pill` + `--bg-card` + `--border-default` + `--shadow-card`），消除不同界面下拉外观割裂问题。
  2. **简体中文 / 繁體中文 / English 三语全量适配**：
     - 新增类型安全的多语言词典与本地化格式化模块 `shared/ui/src/i18n/index.ts`（含相对日期、月份、时间戳、下次触发文案与时区本地化）；`AppPreferences` 新增 `language` 字段（默认 `auto`）。
     - 首次启动自动按系统/浏览器语言选择：简体中文（`zh-CN/zh-SG/zh-Hans/zh`）→ 简体中文，繁体中文（`zh-TW/zh-HK/zh-MO/zh-Hant`）→ 繁體中文，其余语言 → English；用户可随时在设置「外观与通用 → 界面语言」下拉切换，主小窗与顶部灵动岛弹窗（`#popup`）实时同步。
  3. **软件版本号与 GitHub Releases 自动更新**：
     - `shared/core/src/updater.rs` 基于纯异步 HTTPS（`hyper` + `tokio-native-tls` + `semver`）对接 `https://api.github.com/repos/NCFXZ/DearPing/releases/latest`，支持重定向跟随、404 无发布版本优雅判定、跨平台安装包资产优先级选择（Windows NSIS/MSI/便携 EXE/ZIP，macOS DMG/TAR.GZ/PKG）与流式原子下载进度回调。
     - `AppPreferences` 新增 `auto_download_updates`（默认开启）；`shared/tauri-core` 启动 5 秒后自动静默检查更新，新增 `check_for_updates` / `download_update` / `install_update` 三个 IPC 命令，开启自动下载时发现新版本自动后台下载，未开启时支持手动点击下载并安装。
     - `windows/src-tauri/src/platform_windows.rs` 实现 `install_update_file`（支持 `.msi`、`*setup*.exe`、便携 `DearPing.exe` 退出后脚本平滑替换与 `.zip` 定位）与 `open_external_url`；设置页「更新与应用」新增软件版本徽标（`v0.1.0`）、检查/下载/安装状态操作与「自动下载更新」开关。
  - **关键文件**：`shared/core/{Cargo.toml,src/{domain.rs,lib.rs,platform.rs,service.rs,updater.rs}}`、`shared/tauri-core/src/{commands.rs,lib.rs}`、`windows/src-tauri/src/platform_windows.rs`、`shared/ui/src/{i18n/index.ts,types.ts,api.ts,styles.css,PopoverApp.tsx,components/{CreateView.tsx,RemindersView.tsx,HistoryView.tsx,SettingsModal.tsx,TimeCardInput.tsx,DateCardInput.tsx,PopupCard.tsx}}`、`UI设计规范.md`。
  - **验证**：`npm run build`（53.9 kB CSS / 251 kB JS）、`cargo test --offline -p dearping-core`（9/9 通过，含 semver 比较与平台资产筛选单测）、`cargo build --offline --release`（`windows/src-tauri/target/release/DearPing.exe` 零告警编译通过），并在浏览器 `http://127.0.0.1:1420/` 与 `#popup` 逐屏核验统一胶囊下拉、检查更新流程及简/繁/英三语全部核心页面（零布局溢出、零控制台报错）。
  - **[macOS 端待同步]** 在 `MacosPlatformAdapter` 中覆写 `install_update_file()`（挂载 `.dmg` / 解压 `.app.tar.gz` 或拉起 `.pkg` 安装器）与 `open_external_url()`（调用 `open` 打开 Release 页面）；`shared/core/src/updater.rs` 已内置 macOS 资产优先级筛选规则，直接复用即可。
- **[shared / windows / docs]** 完成 2.5D 立体写实捏脸、离线/勿扰补发队列、灵动岛动态模糊与柔光滚动、以及主题色固定宽幅更新按钮 5 项体验大升级：
  1. **2.5D 立体写实角色与自定义捏脸（跳过云端照片 AI 生成）**：
     - 新增 `shared/ui/src/utils/avatarConfig.ts` 与 `shared/ui/src/components/AvatarCustomizer.tsx`，重绘 `Avatars.tsx` 为带立体光影、针织帽纹、镜片反光、机能冲锋衣/卫衣/毛衣/衬衫细节的 2.5D 半写实形象（同时升级柴犬/橘猫为体积光 2.5D 质感，并改用 `useId()` 彻底避免多头像 SVG 渐变 ID 冲突）。
     - 在「我的形象」提供「精选形象 | 自定义捏脸」双模式（支持脸型/肤色/6 款对称 3×2 发型/发色/帽饰/眼镜/穿搭/配色），配置序列化为紧凑短串 `memoji:v1:...` 经现有 E2EE 通道实时同步给对方。
     - 升级为多层 2.5D 骨骼视差动画（呼吸 4.6s、打招呼轻点头 + 柔和转头五官 1.7× 透视错位 7.4s、后发与耳朵反向视差、眼神扫视 5.9s、自然眨眼 4.3s 与微笑联动）。
  2. **勿扰 / 关机离线 / 共享屏幕消息补发队列 + 同行右侧相对时间**：
     - `shared/core/src/{domain.rs,scheduler.rs,service.rs}` 新增持久化 `pending_popups` FIFO 补发队列与 `PopupPayload.queued_remaining` / `is_daily_reminder`；移除离线快照 24 小时截断（改为保留最多 30 条未确认即时消息，对方点击「知道啦」回传 `Ack` 后自动从快照移除）；`Once` 定时提醒在关机错过后开机自动按原定时间补发；`Daily` 重复提醒在勿扰/离线超 2 小时后自动过期不堆叠。
     - `shared/tauri-core/src/lib.rs` 在 2 秒调度循环中持续同步屏幕共享抑制状态（`set_runtime_suppressed`），捕获竞态时改用 `requeue_active_popup` 入队永不丢消息；解除勿扰 / 结束共享屏幕 / 开机上线 / 点击「知道啦」时自动顺次衔接下一条积压消息。
     - `shared/ui/src/i18n/index.ts` 新增 `formatPopupRelativeTime()`（`现在 → xx 分钟前 → x 小时前 → 当天 HH:mm → 昨天/前天 HH:mm → 同年 MM/dd HH:mm → 跨年 yyyy/MM/dd HH:mm`，含时钟超前兜底与弹窗停留每 30s 自动刷新），在灵动岛标题行右侧展示，多条积压时同步显示 `+N` / `N 条新消息`。
  3. **苹果灵动岛变形态动态模糊**：在 `PopupCard.tsx` 的 `rAF` 弹簧循环中将紧凑层融出与展开层（头像/文字/按钮）入场/收回绑定弹簧进度与瞬时速度，施加瞬态高斯光学模糊（峰值 5.8–7.4px，静止态严格清除为 `filter: none` 零常驻 GPU 损耗）与壳体高光微提亮，多条队列切换原地播放 240ms 内容柔化切换。
  4. **超长提醒 2.5 行柔光渐隐遮罩滚动**：1–2 行维持紧凑高度（124 / 142px），超 2 行自适应至 158px 并锁定正文区为 2.5 行（60px）可滚动容器，底部半行经 `26px` CSS 遮罩优雅融入暗色背景，滚动中顶部渐显 `18px` 柔光遮罩，搭配无箭头 3px 极细胶囊滚动条。
  5. **固定宽幅主题色非线性检查更新按钮**：新增 `shared/ui/src/components/UpdateActionButton.tsx`，将更新结果融合进恒定 `88×28px` 系统主题色胶囊按钮内（不改变按钮形态和长度），以非线性弹簧柔化叠层过渡平滑切换「检查更新」「Loading 旋转弧」「最新 `✓`」「Progress Ring + `tabular-nums` 等宽百分比」「现在更新」「检查失败」。
  - **关键文件**：`shared/core/src/{domain.rs,scheduler.rs,service.rs}`、`shared/tauri-core/src/lib.rs`、`shared/ui/src/{types.ts,api.ts,main.tsx,styles.css,i18n/index.ts,utils/avatarConfig.ts,components/{Avatars.tsx,AvatarCustomizer.tsx,PopupCard.tsx,UpdateActionButton.tsx,SettingsModal.tsx}}`、`UI设计规范.md`。
  - **验证**：`npm run build`（62.6 kB CSS / 280.9 kB JS）、`cargo test --offline -p dearping-core`（11/11 通过，新增错过「仅一次」提醒与 3 天跨离线/勿扰队列顺次补发单测）、`cargo build --offline --release`（`windows/src-tauri/target/release/DearPing.exe` 零告警编译通过），并在浏览器完成全部 5 项全状态截屏验收（零控制台报错）。
  - **[macOS 端待同步]** 全部补发队列、2.5D 捏脸序列化与灵动岛前端升级均位于 `shared/` 双端共用，macOS 端无需额外协议改动；仅需在未来实现 `MacosPlatformAdapter::is_screen_sharing_or_presenting()` 时自动享受结束共享屏幕后的队列补发能力。
- **[shared / docs]** 全面升级为棚拍级半写实 3D 角色立绘 + WebGL 实时 2.5D 立体动效引擎：
  1. **9 款棚拍级半写实 3D 角色画廊（3×3）**：生成并压缩优化 9 款统一棚拍光影、细腻皮肤次表面散射与真实发丝/针织/外套纹理的 256×256 半写实 3D 立绘（`shared/ui/src/assets/avatars/{girl_warm,boy_beanie,boy_sunny,girl_glasses,boy_cap,bestie_star,family_elder,shiba_cute,cat_peach}.jpg`，单张 9–13 KB，全部合计仅 ~100 KB），彻底消除扁平矢量卡通感。
  2. **WebGL 实时 2.5D 深度视差引擎**（`shared/ui/src/components/Portrait3DCanvas.tsx`）：在灵动岛弹窗（78px）与「我的形象」顶部预览卡（52px）上通过自定义 GLSL 着色器实时计算半球头部 + 鼻梁深度场，驱动**真实立体转头透视、弹出欢迎轻点头、真实上眼睑皮肤扫落自然眨眼（按 9 款角色精准标定眼位）、嘴角柔和微笑微表情、随头部转动的棚拍高光**；用户自定义上传照片同样享受 3D 视差转头与呼吸动效；缩略图位置使用原生 `<img>`（零多余 WebGL 上下文）。
  3. **实时光影与动态微调并 E2EE 同步**（`shared/ui/src/utils/avatarConfig.ts`、`AvatarCustomizer.tsx`、`SettingsModal.tsx`）：「我的形象」提供「精选形象 | 光影与动态」双模式，支持调节 6 款氛围光（暗夜黑/雾冰蓝/暖暮橙/樱花雾/森雾绿/星云紫）、5 款光影色调（原色/暖阳/清冷/胶片/柔粉）与 4 种动态性格（自然灵动/温柔恬静/活泼元气/静止），序列化为 `studio3d:v1:...` 短串经 E2EE 实时同步给对方（向后兼容旧 `memoji:v1:...` ID）。
  - **验证**：`npm run build` 零报错（CSS 60.1 kB / JS 267.6 kB + 9 款 3D 立绘合计 ~100 KB）、`cargo check --offline` 零告警；浏览器实测 3×3 画廊、`光影与动态` 实时 WebGL 预览及 `#popup?demo=long` 灵动岛 3D 渲染全部零控制台报错（Release 版 `.exe` 因桌面程序运行中暂待用户退出后覆写编译）。
  - **[macOS 端待同步]** 全部资源与 WebGL 引擎均在 `shared/ui/` 双端共享，macOS 端无额外适配工作。
- **[shared / docs]** 灵动岛头像纯黑无缝融底、看通知微笑转头编排与纯黑底实时 3D 捏脸系统升级：
  1. **纯黑底与灵动岛无缝融为一体**：将全部 9 款 3D 角色外围背景通过边缘漫水算法统一处理为纯黑 `#000000`；移除灵动岛 `.dp-island-avatar-circle` / `.dp-island-compact-avatar` 的灰色圆框边线与高光底；`Portrait3DCanvas.tsx` 开启 `alpha: true` 真透明融底 + 底部肩缘柔和羽化，人物自然浮现在灵动岛纯黑壳体中，零背景割裂感。
  2. **「笑着看一眼通知方向再转回」弹出编排 + 眨眼防扯眉毛修复**：弹出后 `0.3s → 1.65s` 微笑着将头与瞳孔向右转看一眼右侧通知内容并轻点一下，`1.65s → 2.45s` 柔和转回正视用户并自然眨眼；眨眼着色器改为严格限定于眉毛下方眼睑开合区并取样干净眼皮皮肤下扫，彻底消除眨眼扯动眉毛问题。
  3. **纯黑底实时 3D 捏脸与配饰追踪系统**：移除彩色背景氛围项，在 `Portrait3DCanvas.tsx`、`AvatarCustomizer.tsx` 与 `avatarConfig.ts` 中实现实时 WebGL 面部形变与 3D 头部同步追踪配饰——支持**脸型（小V脸/精致/标准/圆润）**、**眼睛（沉稳/标准/灵动/大眼）**、**嘴角（淡定/自然/微笑/灿笑）**、**肤色（冷白/自然/暖阳/柔粉，前景隔离不使纯黑底泛灰）**、**眼镜（原样/黑框/金丝/墨镜）**、**装饰（无/星夹/爱心/皇冠/腮红）**及**动态（看通知微笑/温柔轻动/静止）**，序列化为 `studio3d:v2:...` 经 E2EE 实时同步。
  4. **待办（图 2 & 图 3 专属定制预设）**：因当前图像生成模型触发临时配额上限（HTTP 429，约 4h42m 后重置），两款基于用户真人照的专属半写实 3D 预设暂挂起，配额恢复后可直接补入 `shared/ui/src/assets/avatars/` 并注册进 `AVATAR_PRESETS`。
  - **验证**：`npm run build` 零报错（CSS 60.3 kB / JS 276.5 kB）；浏览器实测 `#popup?demo=long` 向右看通知（1.15s）与转回正视（2.75s）纯黑无痕融底、零眉毛异常及「自定义捏脸」全部 7 行实时渲染与 3D 追踪配饰（零控制台报错）。
  - **[macOS 端待同步]** 全部改动位于 `shared/ui/`，双端自动共享，无额外平台适配项。
- **[shared / windows]** 在 `shared/ui/src/main.tsx` 全局捕获拦截 `contextmenu` 事件（`event.preventDefault()`），禁用主小窗面板与顶部灵动岛弹窗上的浏览器 / WebView 原生右键系统菜单（双端自动生效，`npm run build` 与 `cargo build --offline --release` 零告警通过，已生成包含本轮全部 3D 捏脸与纯黑融底更新的最新 `DearPing.exe`）。
- **[shared / windows]** 修复 `shared/ui/src/components/Portrait3DCanvas.tsx` 强拉 25° 2D 变形导致下巴斜切畸变的问题：
  - 将 `headMask` 过渡带下移至下巴以下颈领阴影区（`uNeckY + 0.01 .. uNeckY + 0.14`）并移除会拉垂左侧下颌的 `perspY` 纵向拉伸，彻底消除下巴变形与拉丝；
  - 移除眼球侧瞟（`uGazeX`），将单图 2.5D 转头幅度收束在无畸变光学安全区（约 `10°` 轻转 + 点头 + 微笑 + 眨眼），同步更新前景配饰追踪系数，并重编 `DearPing.exe`（待用户确认是否进一步升级为真 3D `.glb`/`.vrm` 骨骼模型或多角度 3D 渲染帧方案以实现无畸变 30° 大幅转头）。
- **[docs]** 新增根目录 `交互与角色方案.md`（仅方案，未改代码）：界面操作逻辑问题清单与 P0 快修 / P1 导航重构方案（单一「发送」根页、「现在 / 每天 / 某天」合并、编辑页统一返回与未保存提示）；捏脸与神态问题分析；「扭头看消息 + 期待表情」动作编排时间轴；实时 3D（three.js + glTF + 形态键）主线方案、资产规格与里程碑。
  - **已发现缺陷（待修复）**：`shared/ui/src/components/Portrait3DCanvas.tsx` 的 `uFrontFactor` 从未赋值（默认 0），导致脸型 / 眼睛 / 嘴角 / 眨眼全部不生效（浏览器实测 `uSmile = 0.82`、`uFrontFactor = 0`）。
  - **待用户拍板**：导航是否做 P1 重构；角色是否走实时 3D 主线及 3D 资产来源；3D 首期是否保留上传照片与猫狗形象；即时消息弹窗是否以「回个 ♥」替换「稍后 10 分钟」。

- **[shared / docs]** 按 `交互与角色方案.md` 落地导航重构与角色系统（用户已拍板：做 P1 导航重构；角色先试 3D，后改为 **2D 矢量插画**；不保留上传照片与猫狗形象；「稍后」右侧加时长下拉）：
  1. **导航重构**：单一「发送」根页（现在 / 每天 / 某天）；顶栏左侧「我们」双头像按钮（我 + 对方，含同步状态点），右侧「提醒」（进行中计数徽标）+ 设置；子页统一 `‹ 返回`，编辑页有未保存修改时返回先二次确认（`ConfirmSheet`）。
  2. **P0 修复**：提醒支持编辑（后端新增 `update_reminder`，`shared/core/src/service.rs`、`shared/tauri-core/src/{commands.rs,lib.rs}`、`shared/ui/src/api.ts`）；轻提示统一 `ToastBanner`；「我们」联系人卡片「已配对」后不再显示口令片段（`pairedStatus`）。
  3. **灵动岛「稍后」时长下拉**：「稍后 10 分钟」右侧分体下拉箭头，可选 5 / 15 / 30 / 60 / 120 分钟（`PopupCard.tsx`）。
  4. **2D 插画角色系统（替换 three.js 实验版与 2.5D 立绘）**：`shared/ui/src/avatar/{config.ts,paint.ts,motion.ts}` + `components/{AvatarSvg.tsx,AvatarFigure.tsx,Avatars.tsx}`；纯 SVG 绘制、无位图与 WebGL；`MotionController` 弹簧动作驱动待机（眨眼 / 视线 / 呼吸）与弹窗「扭头看消息 → 笑着点头 → 回正期待」编排，未处理时 15–25s 再看一眼，「知道啦 / 稍后」有回应动作；隐藏或滚出视口暂停，待机 24fps、表演 60fps。
  5. **两款照片角色**：「居家男生」`boy_pajama`（圆脸、单眼皮小眼、厚唇浅笑、齐眉厚刘海露耳、奶白睡衣浅蓝滚边 + good / 小狗印花）与「眼镜男生」`boy_specs`（较长脸型、闭唇沉静、蓬松八字刘海、黑色方框茶色镜片、白 T + 米色竖条纹衬衫外套）；五官按照片保留，仅微调脸型。照片只在本地参考，未写入仓库。
  6. **编辑形象页**（`AvatarEditor.tsx`）：实时预览 +「看一眼」、五组「形象 / 脸型 / 五官 / 发型 / 穿搭」（芯片、色板、新滑杆 `.dp-slider`）、「还原 / 完成」；自定义形象序列化为 `avatar:v1:<base64url>` 经 E2EE 同步，与精选一致时保存精选 id；旧 id（`studio3d:*`、`shiba_cute`、`cat_peach`）自动映射。
  7. **清理**：删除 `assets/avatars/*.jpg`、`Portrait3DCanvas.tsx`、`AvatarCustomizer.tsx`、`utils/avatarConfig.ts` 与 three.js 实验代码，卸载 `three` / `@types/three`；i18n 移除废弃键并新增 `avatarEditor` 三语文案；新增令牌 `--avatar-bg`、`--avatar-preview-bg`、`--avatar-figure`、`--avatar-preview-h`、`--slider-track-h`、`--slider-thumb`，并更新 `UI设计规范.md`（§2.2、§8.2、§9.1、§9.11.1、§9.12、§10.2、§10.6、§10.7、变更记录）。
  - **验证**：`tsc --noEmit` 与 `npm run build` 零报错（CSS 67.7 kB / JS 306.9 kB，gzip 95.8 kB）；`cargo test -p dearping-core` 12/12 通过；浏览器 418×534 实测「我们」列表、「我的形象」、编辑形象五个分组（简中 + English）与 `#popup?demo=long` 扭头看消息动效，开发页 `#avatar-lab` 逐个核对 9 款形象与圆形缩略图。未重新编译 Release `.exe`。
  - **[macOS 端待同步]** 全部为 `shared/` 改动，无原生适配项；`update_reminder` 已在 `shared/tauri-core` 注册，macOS 入口复用同一命令表即可。

- **[shared / docs]** 按用户反馈「2D 插画不好看，改回之前的图片」，头像恢复为纯黑底半写实 3D 角色立绘：
  1. **恢复立绘**：从备份还原 7 款人物立绘到 `shared/ui/src/assets/avatars/`（温柔女孩 / 冷帽男生 / 阳光男生 / 文艺女孩 / 运动男生 / 元气挚友 / 亲友长辈；猫狗按此前决定不恢复）；`avatar/config.ts` 改为立绘清单 + 每款动作性格 + 旧 id 映射（`studio3d:*`、`memoji:v1:*`、`shiba_cute`、`cat_peach`、试验期 `boy_pajama` → 阳光男生、`boy_specs` → 冷帽男生）。
  2. **简单动效**：不用 WebGL；`AvatarFigure.tsx` 复用 `avatar/motion.ts` 的动作编排，把头部姿态映射为立绘整体的轻微 3D 转动（向右转约 7° + 位移、点头、歪头、呼吸起伏），直接写 DOM `transform`；灵动岛立绘四周羽化 + 底部渐隐，与壳体无缝融合。
  3. **编辑形象页**：简化为黑底实时预览（「看一眼」）+ 形象宫格 +「还原 / 完成」。
  4. **移除**：2D 插画渲染（`avatar/paint.ts`、`components/AvatarSvg.tsx`）、捏脸分组与滑杆样式、`--slider-*` 令牌及对应 i18n 文案（备份在会话临时目录）；`--avatar-bg` / `--avatar-preview-bg` 改回 `#000000`；`UI设计规范.md` 同步 §8.2、§9.11.1、§9.12、§10.2、§10.6、§10.7 与变更记录。
  - **待定**：按两张照片做的两位专属人物目前没有同风格的写实立绘（本环境无法生成写实图片），已从形象列表移除；补入 256×256 纯黑底立绘后即可注册为新形象。
  - **验证**：`tsc --noEmit` 与 `npm run build` 零报错（CSS 66.4 kB / JS 268.3 kB + 7 张立绘约 81 kB）；浏览器 418×534 实测「我们」列表、「我的形象」、编辑形象（切换 + 看一眼），`#popup?demo=long` 转向消息动作与融底效果；`#avatar-lab` 核对 7 款立绘。未重新编译 Release `.exe`。
  - **[macOS 端待同步]** 全部为 `shared/ui` 改动，无原生适配项。

---

## 2026-12-02 角色扩充

- **[shared / docs]** 新增 8 款纯黑底半写实人物：长发女孩、编发女孩、卷发女孩、知性姐姐、清爽男生、书卷男生、暖心大叔、慈祥爷爷；使用内置 imagegen 生成并压缩为 256×256 JPG，沿用现有形象选择、预览与动作性格接口，补齐简体 / 繁体 / English 名称。
  - **关键文件**：`shared/ui/src/assets/avatars/*.jpg`、`shared/ui/src/avatar/config.ts`、`shared/ui/src/i18n/index.ts`、`UI设计规范.md`；预览与生成提示词记录于 `shared/assets/avatars/`。
  - **验证**：前端构建通过；418×534 浏览器预览中逐款切换与保存正常，宫格可滚动，无图片缺失、文字溢出或底栏重叠。
- **[shared / docs]** 按用户最新要求取消两位照片角色加入，最终仅保留原有 7 款 + 新增 8 款，共 15 款；移除照片角色的应用资源与注册，保留原有旧 id 映射与默认回退逻辑。
  - **验证**：`npm run build`（TypeScript + Vite）与 `cargo build --offline --release` 通过，已更新 `windows/src-tauri/target/release/DearPing.exe`。418×534 浏览器预览核对 15 款清单、逐款切换、8 款新增角色保存、还原与「看一眼」，简 / 繁 / English 截图均无文字溢出或底栏重叠；新增角色在 520×224 顶部弹窗中加载与融底正常，控制台无错误或警告。清单 / 图片 / 动作配置与三语名称一致，旧 id 回退检查通过，构建产物仅含 15 张立绘，不含已取消的两款；新增 8 张运行资源合计 119,791 字节（约 117 KiB）。浏览器验证使用预览状态，未验证实际跨设备通信或 macOS 真机。
  - **[另一端待同步事项 / macOS]** 无原生代码变更，`macos/` 未修改；双方需使用含新资源的版本才能显示新增 id，macOS 真机显示待验。

## 2026-12-02 十款图片角色与 60fps 纯待机 / 最近发送

- **[shared / windows / docs]** 按用户最终要求保留 10 款精细生成图片角色，仅播放待机：自然眨眼、呼吸、轻微头肩起伏。取消捏脸 / 随机 / 真人照片角色，删除「看一眼」、消息转头、重复看消息、点头及稍后角色动作与相关测试按钮；消息提醒功能保持原有行为。
- **资源**：使用内置 image_gen 生成的同一正面与眨眼姿态，由 9 级直接生成的眼睑姿态组成 6×3、320×320、17 张闭眼 / 睁眼姿态，不再对瞳孔与镜框作光流补帧；每帧通过 Canvas 2D 连续合成分层呼吸，头部保持五官比例、与胸肩略有相位差，各角色节奏独立。运行图集只包含待机，生成来源 / 提示词链记录于 `shared/assets/avatars/animation-generation-idle-2026-12-02.json`。
- **性能**：先裁出 320px 单帧再合成，避免大图集 SVG 混合产生掉帧；仅加载当前角色的动态图集，缩略图静态，隐藏 / 屏外停帧，减少动态效果时静止。
- **关键文件**：`shared/ui/src/avatar/{config,portraitAnimation,portraitTokens,portraitPainter,animationAssets}.ts`、`components/{AvatarFigure,AvatarEditor,Avatars,PopupCard}.tsx`、`dev/AvatarLab.tsx`、`styles.css`、`i18n/index.ts`、`tests/avatar-animation.test.mjs`、`windows/tools/{Build,Test}-CharacterAnimations.ps1`、`UI设计规范.md`。
- **开发测试页**：`http://localhost:1420/#avatar-lab`，仅待机总览、320px 原始尺寸检查、暂停、逐帧与时间轴。按用户要求保留网页与本地服务。
- **已验收功能**：418×534 角色清单、底部角色、还原与保存；520×224 实际弹窗资源和确认功能；编辑页动态预览与去除「看一眼」。
- **构建与自动验证**：`npm run build`、`npm run test:avatar`（4/4）、`npm run test:recent`（4/4）与 `cargo build --offline --release` 全部通过；运行资源仅 10 张正面图 + 10 张 60fps 图集，图集合计 4,763,907 字节。已更新 `windows/src-tauri/target/release/DearPing.exe`（17,635,328 字节）。
- **另一端待同步事项 / macOS**：未修改 `macos/`。共享前端与资源可复用，需在 WKWebView 真机核对 Canvas 2D 待机、画质与性能；不再需要 WebGL 模型支持。

### 60fps 与眼部逐帧检查

- **[shared / windows / docs]** 用户将目标提升至 60fps。放大检查原补帧发现部分瞳孔被拉宽、镜框轻微漂移，使用内置 image_gen 为全部 10 款角色重新生成九级清晰闭眼姿态，取消眼部光流补帧。逐一查看每角色 17 帧放大眼部图，确认自然闭合 / 睁开、无明显瞳孔拉伸或双瞳重影，眼镜与眉毛保持稳定；帧图存于 `shared/assets/avatars/frame-review/*-eyes.jpg`，提示词与源图映射位于 `animation-generation-blink-2026-12-02.json`。

- **60fps 性能实测**：可见浏览器默认尺寸、10 角色同时待机，2.54 秒采样区间测得约 59.8–60.02fps，头 / 胸肩持续变化，控制台零错误 / 警告。验证暂停、播放与每次 1/60 秒步进。此为本机浏览器结果，尚未做 macOS 真机帧率验收。

### 最近发送消息（3 条去重）

- **[shared / docs]** `CreateView.tsx` 原固定快捷短语替换为最近发出的 3 条不同消息，复用持久化 `instant_pings`，排除收到的消息；按发送时间倒序、首尾空白去重，再次发送相同内容时前移。无记录不展示该行；胶囊超长省略、点击填入完整文本。
- **关键文件**：`utils/recentMessages.ts`、`components/CreateView.tsx`、`PopoverApp.tsx`、`i18n/index.ts`、`styles.css`、`tests/recent-messages.test.mjs`。
- **验证**：4 项去重 / 顺序 / 不修改记录的测试通过；独立浏览器模拟页验证 A→B→C→A→D 后依次为 D / A / C，最多 3 条、重复前移不占位；418×534 下测试 3 条长消息在现在 / 每天 / 某天模式中均无横向溢出或底栏重叠，胶囊高 32、宽至多 262，点击回填完整文本且不自动发送。发送记录沿用现有 Rust 持久化，浏览器验证使用隔离模拟状态，未向实际联系人发送消息。

## 2026-12-02 圆形头像显示区域

- **[shared / docs]** 动态头像统一使用 `--radius-pill` 圆形裁切。编辑页预览改为居中的 140×140 正圆；顶部提醒头像保持 92×92 并改为圆形；开发页十角色总览及 320px 逐帧检查同步裁切，沿用原有 60fps 待机播放。
- **关键文件**：`shared/ui/src/styles.css`、`UI设计规范.md`（§8.2、§9.11.1、§9.12 与变更记录）。
- **验证**：418×534 实际小窗截图检查温柔女孩、冷帽男生、卷发女孩和亲友长辈，帽子、卷发、发髻完整，宫格可滚动、底栏无重叠；520×224 顶部提醒测得头像 92×92、圆角 999px、溢出裁切；开发页十款头像均为 140×140 正圆，逐帧检查为 320×320 正圆，控制台无错误 / 警告。
- **构建与交付**：`npm run build` 与 `cargo build --offline --release` 通过，已更新 `windows/src-tauri/target/release/DearPing.exe`（17,634,816 字节）。保留 `http://localhost:1420/#avatar-lab` 总览及本地服务供用户测试。
- **另一端待同步事项 / macOS**：`macos/` 未修改；圆形样式位于共享前端，macOS 真机显示待验。

## 2026-12-02 上传头像、取消编辑与最近发送移除

### 宫格第一格上传头像

- **[shared / docs]** 首格加入上传入口，原 10 款角色顺延保留。支持 PNG / JPG / WebP、最多 10MB，本机居中裁为 512×512 并压缩；可切换预设后重新选回本次上传的图片。上传图片静态显示，预设角色沿用 60fps 待机。
- 复用现有 `custom_avatar_url` 保存与同步字段，接通编辑预览、个人资料、顶栏、对象列表、发送对象选择器及提醒紧凑 / 展开态。修改昵称或联系人资料时保留上传头像。
- **验证**：418×534 浏览器实际选择 1200×800 PNG，输出为 512×512 WebP，居中裁切正确；验证 JPG 上传、重新选择、保存后重开及昵称保存后仍保留图片。非图片、超过 10MB 和损坏图片分别显示明确错误。520×224 顶部提醒中圆形上传头像正确显示，控制台无错误 / 警告。
- **关键文件**：`avatar/customAvatar.ts`、`components/{AvatarEditor,Avatars,AvatarFigure,PeopleView,ContactEditor,CreateView,PopupCard}.tsx`、`PopoverApp.tsx`、`i18n/index.ts`、`styles.css`。

### 删除还原并加入取消

- **[shared / docs]** 删除「还原」入口与三语文案；底栏右对齐「取消 / 完成」，取消直接放弃本次修改并返回，上方返回与 Esc 沿用未保存确认。
- **验证**：上传新图片后取消，资料保持原头像；已有上传头像时切换预设后取消，保留已保存上传头像。418×534 下首格上传、宫格滚动及底栏均无重叠。

### 最近发送的圆形移除按钮

- **[shared / docs]** 每条最近发送胶囊末尾加入 24×24 圆形 `IconClose` 按钮，文本回填与移除使用独立按钮；长文省略后仍完整显示移除按钮。
- 点击仅隐藏快捷项，保留草稿与历史记录；隐藏状态在本机保存，重新发送相同内容后恢复为最新一条，继续最多 3 条去重。
- **验证**：418×534 实测短文与长文按钮均为 24px 正圆且位于胶囊内；移除长文后草稿保持原样，历史记录仍含该消息，切换页面返回后保持隐藏，再次发送后回到首位且没有重复项。验证只在独立模拟页向自己发送，原用户页面消息保留。
- **关键文件**：`utils/recentMessages.ts`、`components/CreateView.tsx`、`styles.css`、`i18n/index.ts`、`tests/recent-messages.test.mjs`。

### 构建与交付

- `npm run build`、14 项测试（待机 4、上传校验 3、最近发送 7）、`cargo build --offline --release` 全部通过。已更新 `windows/src-tauri/target/release/DearPing.exe`（17,637,376 字节）。
- `UI设计规范.md` 已同步首格上传、取消 / 完成、圆形移除按钮与令牌；保留原网页 `http://localhost:1420/#` 和本地服务，关闭模拟测试页。
- **另一端待同步事项 / macOS**：未修改 `macos/`，无数据协议变更；需重建共享前端，并在 WKWebView 真机验证文件选择、上传头像和本机隐藏状态。实际跨设备头像同步本次未做双机验收。

## 2026-12-02 小白 / 小金毛 SVG 角色

- **[shared / windows / docs]** 从用户指定的 `小白与小鸡毛_重制完整包_8组SVG_逐帧60fps.zip` 接入「小白 / 小金毛」，沿用用户要求的「小金毛」显示名。原 10 款图片人物、首格上传及取消 / 完成保留，共 12 款预设、13 个宫格选项。
- **素材范围与朝向**：仅导入 4 组循环动画和对应静态首帧，不导入任何过渡组。小白待机 142 帧、收到消息 182 帧；小金毛待机 124 帧、收到消息 168 帧，共 616 帧，源时间轴 60fps。小白收到消息、小金毛待机在 SVG 内水平翻转，脸朝右；另外两组保持原向。四组动画合计 17,172,562 字节。
- **实现**：使用原始矢量路径与 SVG 原生时间轴，圆形容器内等比显示；编辑 / 资料预览播放待机，提醒展开后播放收到消息循环。原图片人物仍只待机，上传头像仍静态。隐藏、屏外、减少动态效果时使用对应静态 SVG。
- **来源与复现**：`windows/tools/Import-SvgCompanions.ps1` 按白名单读取源 ZIP，校验源 SHA-256、独立矢量内容和逐帧编号后导入；输出 `shared/ui/src/assets/avatars/svg-companions/manifest.json` 记录源包哈希、源 / 运行文件哈希、朝向、帧数与时长，不改动源包。
- **关键文件**：`avatar/{config,svgCompanionAnimation,svgCompanionAssets}.ts`、`components/{SvgCompanionFigure,AvatarFigure,Avatars,PopupCard}.tsx`、`dev/AvatarLab.tsx`、`i18n/index.ts`、`styles.css`、`tests/svg-companions.test.mjs`、`UI设计规范.md`。

### 待机与收到消息检查

- 4 组、616 帧全部通过结构 / 时序检查，单帧可见区间连续且无空帧 / 重叠；静态首帧与动画路径一致，只有指定的两组镜像，逐帧检查页保留镜像且可前后步进。
- 浏览器查看两款待机、收到消息循环，放大抽查小白收到消息首尾帧、小金毛待机首尾帧与反向步进，朝向符合要求。
- 418×534 实测两款角色选择与保存、底部宫格滚动、首格上传及取消 / 完成布局；520×224 通过个人资料「预览」进入实际提醒，展开后两款均切到收到消息状态，SVG 清晰加载，控制台无错误 / 警告。
- 开发总览补充纵向滚动；实测滚到两款角色时恢复动画，滚出视口后换回静态 SVG。测试页面保留：`http://localhost:1420/#avatar-lab?only=xiaobai,xiaojinmao`，提供待机 / 收到消息切换和逐帧检查，本地服务保留。

### 构建与平台范围

- 前端 TypeScript / Vite 构建、18 项测试（原待机 4、上传 3、最近发送 7、新 SVG 4）与 `cargo build --offline --release` 全部通过；已更新 `windows/src-tauri/target/release/DearPing.exe`。
- **另一端待同步事项 / macOS**：`macos/` 未修改，无数据协议变更；需重建共享前端资源，在 WKWebView 真机验证 SVG 动画、显示和性能。60fps 为源素材时间轴，本次未做 macOS 真机或双机通信验收。

## 2026-12-02 SVG 头像放大、居中与完整信封

### 主体大小与位置

- **[shared / windows / docs]** 收紧小白 / 小金毛四组动画及静态首帧的 SVG `viewBox`，改为方形显示画布。待机以角色本体居中，收到消息以角色和完整信封的组合居中；沿用原有圆形容器尺寸，减少四周透明留白。
- 相较原始画布，小白待机约放大 1.94 倍、收到消息约 1.50 倍；小金毛待机约 1.88 倍、收到消息约 1.63 倍。保留源路径、动作、60fps 时间轴与既定翻转方向。
- **验证**：418×534 实际编辑页核对两款 46px 缩略图及 140px 动态预览，主体居中且占比接近其他角色，宫格与取消 / 完成底栏无重叠。

### 信封与裁切边缘

- 按用户最终要求完整保留信封，仅允许举信时外围光芒被圆形区域裁切；边缘长凳可随头像裁切。收到消息单独校准固定画框，避免以远处的光芒确定主体中心。
- 静态首帧、动画与开发页逐帧检查共用同一裁切窗口；资源清单记录各组 `viewBox` 与更新后的 SHA-256。SVG URL 使用资源哈希版本，防止网页继续显示旧裁切缓存。
- **验证**：放大查看小白举信 / 回落、小金毛举信中段与尾帧，信封边缘完整；520×224 提醒展开态检查新的小白 SVG，信封完整显示，控制台无错误 / 警告。616 帧时序及静态 / 动态 / 逐帧窗口一致性检查通过。

### 构建与交付

- **关键文件**：`windows/tools/Import-SvgCompanions.ps1`、`shared/ui/src/assets/avatars/svg-companions/`、`avatar/{config,svgCompanionAssets,svgCompanionAnimation}.ts`、`tests/svg-companions.test.mjs`、`UI设计规范.md`。
- 前端构建、18 项测试与 `cargo build --offline --release` 均通过，已更新 `windows/src-tauri/target/release/DearPing.exe`。保留原测试页 `http://localhost:1420/#avatar-lab` 与本地服务，关闭独立验证页。
- **另一端待同步事项 / macOS**：未修改 `macos/`，无协议变更；重建共享前端后复用新的 SVG 取景与缓存版本，WKWebView 真机显示待验。

## 2026-12-02 修复文艺女孩 / 长发女孩脸和头发跳变

- **[shared / docs]** 用户明确反馈两款人物的脸和头发跳动、变形。检查发现眨眼源帧存在约 4px / 2.75px 的横向位置差异，直接切换整张图会改变非眼部轮廓；原头肩羽化分界又穿过长发，使发丝随不同层产生拉伸。
- 固定同一张正面基准，只合成已对齐的局部眼睑区域，开眼过程精确复用闭眼样本的反向顺序。两款改为整体刚性微动及 0.6% 等比呼吸缩放，保持脸、头发、肩部在同一轮廓内；源 JPG 图集、其他人物及 SVG 角色保持原资源与原流程。
- **关键文件**：`avatar/{portraitStability,portraitPainter,portraitTokens,animationAssets}.ts`、`components/AvatarFigure.tsx`、`dev/AvatarLab.tsx`、`styles.css`、`UI设计规范.md`。新增参数属于资源配准元数据与共享动效令牌，无数据协议变更。

### 逐帧稳定性与眼部检查

- 开发页为这两款加入「单独检查眨眼」，固定姿势逐帧读取实际 Canvas 输出。两款各 17 帧，眼部矩形外 99,264 个像素的最大变化数均为 0、最大通道差均为 0；保留 9 个不同眼睑状态，睁眼与闭眼逆序一致，首尾中性帧完全一致。
- 放大检查文艺女孩半闭 / 闭眼与长发女孩闭眼画面，镜框与发型稳定、眼睑正常闭合。像素比对仅在开发检查模式执行，确认生产 JS 不包含该像素审计逻辑。
- **检查记录**：`shared/assets/avatars/portrait-stability-validation-2026-12-02.json`，含源配准位移、逐帧结果、眼部哈希及验收范围。

### 连续待机与小窗检查

- 两款同时连续待机，在 2,533ms 区间各输出 152 帧，约 60.008fps，持续保留轻微起伏。此为本机可见浏览器结果。
- 418×534 实际编辑页核对两款 140px 圆形预览与角色切换，脸和长发轮廓保持连贯，取消 / 完成底栏无重叠；控制台无错误 / 警告。
- 保留 `http://localhost:1420/#avatar-lab?only=girl_glasses,girl_long` 对比测试页与本地服务，关闭临时验证页，原用户主页面保留。

### 构建与另一端范围

- TypeScript / Vite、18 项测试及 `cargo build --offline --release` 均通过；已更新 `windows/src-tauri/target/release/DearPing.exe`（19,918,336 字节）。
- **另一端待同步事项 / macOS**：未修改 `macos/`。需重建共享前端，WKWebView 真机显示和帧率待验。

## 2026-12-02 开机自启与自动展开通知默认开启

- **[shared / docs]** 将「开机自动启动心念」与「自动展开通知」设为默认开启。`AppPreferences`、`PersistedState` 及网页预览采用一致的默认值；旧数据缺少对应字段时使用开启默认值，已有明确关闭值继续保留。
- 正式应用仅在没有 `state.json` 的首次启动时调用平台适配器注册开机自启，随后读取系统实际状态并同步到服务快照；注册失败不把开关误显示为开启。后续启动不强制重开，尊重应用内和系统侧的修改。
- 网页预览增加开机自启选择的本机保存，并在初始化时读取两项保存值；预览中的开机自启只模拟设置，实际系统注册由正式应用完成。现有文案、组件、设计令牌和布局保持不变。
- **关键文件**：`shared/core/src/{domain,storage,service}.rs`、`shared/tauri-core/src/lib.rs`、`shared/ui/src/api.ts`、`UI设计规范.md` §9.13 及变更记录。

### 默认值与保存检查

- Rust 13 项测试通过，覆盖无状态文件的首次默认值、旧 JSON 缺少字段 / 偏好组、明确关闭后的保存重读，以及默认通知载荷自动展开和关闭后的预览载荷。
- 418×534 独立网页实测两项默认开启；分别关闭后刷新仍关闭，再开启后刷新仍开启。请勿打扰、共享屏幕保护及自动下载更新保持原状态，设置页无重叠或溢出，控制台无错误 / 警告。
- 保留原网页 `http://localhost:1420/#`，设置页中两项均已开启；临时测试页已关闭，本地服务保留。

### 构建与另一端范围

- 前端 TypeScript / Vite、18 项前端测试及 `cargo build --offline --release` 均通过；更新 `windows/src-tauri/target/release/DearPing.exe`（19,888,128 字节）。未进行真实注销 / 登录后的自启验收。
- **另一端待同步事项 / macOS**：未修改 `macos/`，无数据协议变化。需重建共享前端 / 宿主，并在 macOS 平台适配器中验证首次登录项注册与手动关闭的保留行为。

## 2026-12-02 多电脑使用与跨设备已读审查（待实现）

### 当前实现检查

- **[docs / shared 审查]** `UserProfile` 当前只有安装设备的 `device_id`，没有表示同一用户的稳定身份或「我的设备」分组；不能将多台电脑直接视为同一接收人。联系人状态快照还会整体替换该联系人的提醒，不能直接扩展成多设备各自写入同一个联系人快照。
- 当前 `seen_remote_ping_ids` 和 `last_fired_slot` 只用于本机去重。`Ack` 通过非保留实时消息发送，未进入供离线恢复的状态快照；接收回执后没有同步撤销本机活动弹窗或排队项。故当前不能保证用户在 A 电脑确认后，B 电脑不再重复提醒。
- **检查位置**：`shared/core/src/domain.rs`、`shared/core/src/sync/{mod,mqtt}.rs`、`shared/core/src/service.rs` 的 `acknowledge_popup` / `handle_sync_inbound` / `build_room_state_for_contact` / `pop_next_pending_popup`。本项只完成审查与方案记录，未改变同步协议或应用行为。

### 建议机制与验收边界

- 区分稳定的用户身份与每台电脑独立设备 ID，通过「添加我的设备」加入同一端到端加密设备组；对外联系人指向用户，同用户设备合并同步资料、联系人、消息与提醒，避免各设备快照互相覆盖。
- 即时消息使用统一消息 ID；定时提醒按「提醒 ID + 该次计划触发标识」记录独立处理状态，避免今天已读影响明天。确认以用户点击「知道啦」/明确标记已读为准，不以弹窗出现或自动展开判定。
- 处理回执同时实时同步和持久化，发出失败后重试，收到重复/乱序回执仍幂等；已读不被旧未读或旧稍后状态覆盖。其他在线同用户设备收到后撤掉相同弹窗、清除相同队列项并取消对应稍后任务；离线设备重连先补齐处理状态，再决定补发内容。
- 验收应包含双设备在线、B 离线后重连、两端乱序/重复投递、已读先于消息到达、设备重启、不同日期/时段的同一重复提醒，以及稍后与已读的竞争。完全断网的设备无法实时获知其他设备的新已读；若要求断网也绝不重复，须选择离线暂停这类跨设备提醒。
- **另一端待同步事项 / macOS**：后续协议与合并逻辑优先放在 `shared/` 并提供旧数据迁移；需双端升级与真实多机验收。本次未修改 `macos/`。

## 2026-12-02 我的设备配对与跨设备已读同步

### 配对与共享数据

- **[shared / docs]** 增加「设置 → 我的设备」，支持设备命名、生成 / 显示 / 复制专用配对码、输入已有电脑配对码加入、设备列表及同步 / 离线状态；简体、繁体与英文同步。配对码使用 128 位随机数，与联系人配对分开，前端普通状态不暴露设备组凭据。
- 保留每台电脑独立的设备 ID，同一组使用稳定用户身份和独立端到端加密房间。首次加入需已有电脑在线回传成员确认；两个空 hello 或旧保留快照不能提前解除加入等待。
- 资料、联系人、消息、提醒及历史按条目版本合并，删除采用墓碑；保留本机偏好和投递状态，避免互相覆盖。既有联系人默认 ID 冲突时保留并重映射目标引用；联系人通道增加用户身份校验，避免 B 将 A 发出的消息当作对方发来。

### 已读、稍后与离线重连检查

- 确认 / 稍后按消息 ID 或「提醒 ID + 发生时段」持久化同步。已读终态优先，回执先到、重复 / 乱序、旧快照均不会恢复未读；今天某时段已读不影响下一时段或明天。
- 同用户其他设备收到确认后关闭对应活动弹窗、清理排队及稍后任务；稍后同步延迟时间并保留本机到期投递标记。确认写盘失败回滚状态；迟到的旧弹窗点击不会确认下一条消息。未确认的活动弹窗本机保存，进程重启后恢复。
- 订阅与重连时先等待加密回显及所有已知其他设备快照，先处理回执再补发；不使用固定延时推断同步完成。缺失必要状态时继续等待，避免先弹出后收到已读。传输保留快照 / 本机保存共同提供重试与恢复。
- **Rust 31 项单元测试 + 2 项真实 MQTT 集成测试通过**。覆盖配对、独立设备 ID、本机偏好、活动 / 排队通知撤销、未读补发、重启、回执先到、乱序 / 重复、稍后竞争、每天独立时段、并发提醒和删除、旧联系人快照、成员确认、写盘失败及旧点击竞态。真实本机 MQTT 测试还覆盖联系人消息、多设备发送方向、发送方与接收 B 同时离线后的持久回执恢复。

### 网页与小窗验收

- 增加开发专用双电脑测试页 `http://localhost:1420/#device-lab`：两个独立实际核心、独立 JSON 数据、本机加密 MQTT 通道；A/B 主窗口均为 418×534，通知区独立显示，可切换联机 / 离线。未向真实联系人或公共通道发送测试内容，生产包不包含该开发 HTTP 桥。
- 浏览器操作完成真实配对码加入、复制后「已复制」、两台同时显示、一台确认后另一台收起；B 离线期间 A 已读的消息在重连后不弹出，仍未读的消息补发，B 确认后反向关闭 A。控制台无错误 / 警告。
- 418×534 逐屏截图核对设置入口、我的设备页面、设备列表与滚动，无文字溢出或控件重叠；复用现有尺寸 / 颜色 / 字号 / 动效令牌与图标。原用户网页保留，关闭临时验证页，双电脑测试页及本地服务保留供用户继续测试。
- **关键文件**：`shared/core/src/device_sync.rs`、`shared/core/src/service/{devices,devices_tests}.rs`、`service.rs`、`domain.rs`、`sync/{mod,mqtt}.rs`、`tests/device_mqtt.rs`、`examples/device_lab.rs`、`shared/tauri-core/src/{commands,lib}.rs`、`shared/ui/src/components/MyDevicesView.tsx`、`PopoverApp.tsx`、`api.ts`、`types.ts`、`i18n/index.ts`、`dev/DeviceLab.tsx`、`dev/deviceLabApi.ts`。协议与重连顺序见 `shared/core/DEVICE_SYNC.md`。

### 构建与另一端范围

- 前端 TypeScript / Vite、18 项已有前端测试及 Windows `cargo build --offline --release` 通过；共 51 项自动测试通过。更新 `windows/src-tauri/target/release/DearPing.exe`（20,669,952 字节）。
- **另一端待同步事项 / macOS**：未修改 `macos/`。持久化字段提供默认迁移，联系人协议新增字段向后兼容；多设备参与端需升级共享核心与 UI，并重建宿主。在 macOS WKWebView、真实跨电脑 / 公网中转上的验收待做，本次为 Windows 本机多核心真实 MQTT 及浏览器流程验证。

## 2026-12-02 设置胶囊固定宽度

- **[shared / docs]** 按截图要求，主题与语言触发胶囊使用 `--settings-select-width: 112px`，保持 28px 高度；不随当前选项文字长度缩短。仅约束设置卡片内的小号选择器，不改变其他下拉选择器。
- **验证**：在 418×534 下切换浅色、深色、跟随系统，以及简体、繁体、English，两项测量始终约 112×28；截图核对文字、箭头与左右间距正常。前端构建通过，规范 §9.13 与变更记录同步。

## 2026-12-03 最近发送动效、全量 UI 与三语审查

### 列表与折叠动效（shared）
- **最近发送**：整行首次出现高度展开、最后一条移除时整行折叠；胶囊新增弹入、移除先 160ms 淡出再由其余胶囊与下方「时间」行 FLIP 补位；第 4 次发送挤掉最旧胶囊、重复发送换位均平滑。随页面一起出现时不播放展开。
- **其他新增动效**：提醒列表删除卡片淡出后补位（分组最后一张时标题一起淡出）、暂停 / 恢复信息区透明过渡；未配对提示、同步认证字段、我的设备配对码折叠展开；复制 / 发送完成 ✓、勿扰月亮、提醒数量徽标弹入；行内错误淡入。
- 新增通用能力：`utils/motion.ts` 的 `usePresenceList`（列表出场保留与入场标记）、`useFlip`（渲染期读旧位置，WAAPI 只动画 `transform`，减少动态效果时跳过）；新组件 `components/Collapse.tsx`（展开结束摘掉 `is-entering`，解除焦点环裁切）。

### UI 与三语审查修正（shared）
- 数量徽标引用了未定义的 `--fill-2` 导致无底色，改为 `--fill-1`；规范中 8 处 `--fill-2` 同步更正为实际令牌。
- 「我的设备」：按钮改用既有 `dp-mini-btn` / `dp-text-btn` / 右对齐 36px 主按钮，补 `type="button"`；错误样式改用已定义的 `dp-error-msg`；箭头与其他功能行统一为 14px。勿扰月亮图标改 12px。
- English：同步开关文案缩短为单行「Enable E2EE sync (AES-256-GCM)」，「My Devices」「Link This Computer」统一标题式大小写。
- 历史记录说明由后端以简体中文写入，新增 `localizeHistoryDetail` 在繁体 / English 下按 `service.rs` 全部 11 种格式转换（联系人名保持原样，未知文本原样显示）；网页预览模拟的「定时一次」下次触发文案改为与后端一致的「今天 / 明天 / M月D日 HH:mm」。
- 三语逐屏脚本检查（发送三模式、提醒、历史、我们、联系人、资料、形象、设置、我的设备、同步）：字号、整数控件高度、越界、意外换行均无剩余问题。

### 关键文件
- `shared/ui/src/utils/motion.ts`、`shared/ui/src/components/Collapse.tsx`（新）、`CreateView.tsx`、`RemindersView.tsx`、`SettingsModal.tsx`、`MyDevicesView.tsx`、`HistoryView.tsx`、`ContactEditor.tsx`、`PopoverApp.tsx`、`styles.css`、`i18n/index.ts`、`api.ts`（仅预览模拟）。
- 测试：新增 `shared/ui/tests/i18n-history.test.mjs` 与脚本 `test:i18n`。

### 验证
- 在 418×534 下逐帧采样核对：整行 0→44px 展开、移除胶囊 160ms 淡出后补位、换行数变化时「时间」行平移、提醒卡片删除补位、认证字段与未配对提示折叠均无跳帧。
- `tsc --noEmit` 通过；`test:avatar` 4/4、`test:recent` 7/7、`test:upload` 3/3、`test:svg` 4/4、`test:i18n` 4/4。
- 规范 `UI设计规范.md` §9.10.1、§10.2、§10.3、§13 与变更记录同步。

### 后续 / 另一端
- 仅改动 `shared/ui` 与文档，macOS 端无需同步。
- 可选：后端改为写入结构化的历史说明（类型 + 参数），替代前端按中文文案匹配翻译。
- 建议：未配对提示使用 `--text-muted`，在毛玻璃背景上对比度偏低，可考虑改为 `--text-secondary`（需先改规范）；English 迷你 / 文字按钮为句首大写、主按钮为标题式大小写，可再统一。（已在下一条完成）

## 2026-12-03 我的设备同步请勿打扰、精简提示与英文大小写

### 请勿打扰在我的设备间同步（shared）
- 请勿打扰随设备组 `profile` 记录同步（`SharedProfile.dnd_enabled`）：任一台开启 / 关闭，其他电脑跟随；关闭后各自补发勿扰期间排队的通知。界面语言、主题、开机自启、自动展开通知、共享屏幕时隐藏、自动下载更新等其他设置仍各自保存。
- 收到同步的勿扰变化后，本机重新发布各联系人房间状态，避免伴侣 / 亲友读到某台电脑保留的旧勿扰标记。
- 字段可选，向后兼容：旧版设备忽略该字段；旧版发出的资料记录不含该字段时，不改动本机勿扰。协议说明更新于 `shared/core/DEVICE_SYNC.md`。
- 新增 Rust 测试 2 项：勿扰双向同步且其他偏好不同步、关闭后补发排队消息；旧版资料记录不改动勿扰。

### 精简重复 / 不必要的说明（shared）
- 发送页：对象未配对时，发送 / 保存后底部结果只保留标题，不再重复上方行内提示的说明与「去配对」（提醒列表里的「再发一次」仍保留完整提示，因为那里没有行内提示）。
- 「每天」时间卡片省略「时间」说明（上方已有「每天提醒时间」标题与「时间」行），卡片仍为 60px、数值垂直居中；「某天」的日期 / 时间卡片保留说明。
- 「我的设备」：说明改为同步范围（联系人、提醒、记录、已读与请勿打扰）；配对码说明删去与下方输入框重复的步骤；同步中不再用一段话重复状态胶囊，只保留「两台电脑需使用相同的加密通道」。三语同步。

### 视觉与英文（shared / docs）
- 未配对行内提示 `.dp-inline-hint` 由 `--text-muted` 改为 `--text-secondary`，提升毛玻璃背景上的对比度。
- English 按钮、独立链接、菜单项与快捷选项统一 Title Case（Add Time、Generate Code、Copy for Them、Add Partner or Loved One、Preview Popup、Manage People…、Pair Now、In 2 Days、Got It、Save Name、Copy Code 等）；字段标签、说明、状态与句中链接保持句首大写。历史说明同步为 `Tapped "Got It"`。
- 规范 `UI设计规范.md` §3.2、§9.5、§9.6、§12 与变更记录同步。

### 验证
- `dearping-core` 33 项单元测试 + 2 项真实 MQTT 集成测试通过；重建双电脑测试宿主（`#device-lab`）实测：A 开启勿扰 → B 跟随且 B 的主题 / 自动展开不变；勿扰期间消息两边都不弹；B 关闭 → A 跟随，两边补弹；一边「知道啦」另一边关闭。测试后已还原两台设置。
- `tsc` 与前端构建通过；前端测试 22 项通过。三语逐屏脚本检查（含展开鉴权字段）无字号、越界、截断或意外换行；418×534 下截图核对发送页、每天卡片、未配对结果与英文「我的设备」。

### 后续 / 另一端
- 未修改 `macos/`。macOS 宿主重建共享核心后即获得勿扰同步，无需平台适配；两台电脑都升级后才会互相同步勿扰。
- Windows `cargo build --offline --release` 通过，已更新 `windows/src-tauri/target/release/DearPing.exe`。

## 2026-12-03 滚轮时间选择器与电脑名称自动保存

### 滚轮时间选择器（shared / docs）
- 时间浮层由「大号预览 + ±1 步进 + 小时 / 分钟芯片网格」改为「时」「分」两个循环滚轮（新组件 `components/WheelPicker.tsx`），每行 `--wheel-row` 36、可见 5 行，中行落在 `--fill-1` 选中条上，上下行按距离渐隐；分钟逐分可选。头部为「选择时间 / 選擇時間 / Select Time」+ 完成。
- 操作：鼠标滚轮每格 1 行（连续滚动累加不丢步，按 `deltaMode` / 120 整数倍 / 单次 ≥50px 判定）；触控板跟手滚动，停止 120ms 吸附；拖动按最近 100ms 速度甩出（慢拖不甩，最多 8 行）；点击上下行直接选中；聚焦后 ↑ / ↓、PageUp / PageDown；首尾循环。原生 `wheel` 监听阻止背后页面滚动；吸附到位才写回，关闭浮层时若仍在吸附也会写回。只逐帧写 `transform` / `opacity`，减少动态效果时直接到位。
- 删除不再使用的时间芯片 / 预览 / 步进样式与 `minusOneMin`、`plusOneMin` 文案；新增令牌 `--wheel-row`、`--wheel-col-w`；`prefersReducedMotion` 从 `utils/motion.ts` 导出复用。

### 电脑名称自动保存（shared）
- 「我的设备」移除「保存名称」按钮：停止输入 600ms、按 Enter、失焦或离开页面时自动保存（去除首尾空格）；清空后失焦恢复原名称；保存期间继续输入的字不会被回写覆盖；无效名称在原位置显示错误。删除三语 `saveName` 文案。

### 验证
- 预览 418×534：真实鼠标滚轮 1 格 = 1 行（11→12），连续 3 格上滚 00→57 循环；模拟触控板 6px 步进逐像素跟手，84px 吸附 2 行；慢拖 1.75 行落 +2、快甩封顶、点击下一行 +1、↑ −1；滚动后立即点「完成」仍写回（21:00→21:02）；浅色 / 深色截图核对。名称：输入 600ms 后保存、离开前未到时间也保存、清空失焦恢复、Enter 保存。
- `tsc`、前端构建与 22 项前端测试通过；规范 §5.3、§9.7、§9.8、§9.13、§10.2、§10.4、§13 与变更记录同步。
- Windows 发布版重新构建通过，已更新 `windows/src-tauri/target/release/DearPing.exe`（09:40）。
- 未修改 `macos/`；纯前端共享改动，macOS 端重建前端即生效。滚轮在 macOS 触控板 / 妙控鼠标上的手感（WKWebView 的 `wheelDelta` 上报）待真机确认。

## 2026-12-03 移除我的设备与精简说明

### 移除设备（shared / docs）
- 「我的设备」中仅其他电脑行末提供「移除」，沿用既有 24px 文字按钮、危险色与确认浮层；本机仍标注「这台电脑」。确认后使用已有列表出场 / 补位动效；取消不更改成员或记录。被移除的电脑显示「此设备已移除」和重新配对入口。
- 核心新增 `remove_my_device`，贯通 Tauri 命令、前端 API 和双设备测试宿主。持久化带版本的成员移除标记；忽略旧设备直接写入及经其他电脑转发的旧身份记录，保留已同步记录。拒绝移除本机 / 未知设备；重复请求幂等，写盘失败回滚。
- 被移除端清空待提醒队列和活动弹窗，停止设备组 / 联系人通道的订阅、发布与本机提醒调度，重启保持停用；保留本地已有记录。用户明确重新配对时生成新设备 ID，旧 ID 不恢复。
- 重连改为「成员资格元数据 → 完整资料与已读回执 → 联系人通道 / 提醒恢复」：资格核对前不发布旧电脑积压消息、不订阅联系人资料；先接收移除标记，防止离线电脑重连抢先同步。
- 关键文件：`shared/core/src/device_sync.rs`、`service/devices.rs`、`service.rs`、`sync/mqtt.rs`、`shared/tauri-core/src/commands.rs`、`shared/ui/src/components/MyDevicesView.tsx`、`api.ts`、`i18n.ts`；协议顺序与兼容范围记录在 `shared/core/DEVICE_SYNC.md`。

### 页面说明（shared / docs）
- 顶部改为「多台电脑同步数据，一处已读，其他不再提醒。」；配对说明改为「配对时请保持两台电脑在线。」；同步精简繁体与英文版本。
- 保留 Claude 刚完成的名称自动保存、请勿打扰同步、折叠 / 列表动效、时间滚轮及固定宽度胶囊；新增样式只引用既有令牌，不引入图标、依赖或新尺寸。`UI设计规范.md` §9 与变更记录同步。

### 验证与交付
- 38 项 Rust 单元测试、3 项真实 MQTT 集成测试全部通过；新增验证包含离线移除后不收消息 / 提醒、不发积压消息、旧成员重放及转发、重启停用、明确重新配对、非法移除与写盘失败回滚。原有跨设备已读与请勿打扰测试仍通过。
- 22 项前端测试、TypeScript 检查、Vite 生产构建通过；Windows `cargo build --offline --release` 通过，已更新 `windows/src-tauri/target/release/DearPing.exe`（20,745,728 字节）。
- 按规范 §14 在 418×534 小窗截图核对简体 / 繁体 / 英文、浅色 / 深色设备页及确认框，包含 40 字符长设备名；控件、颜色、动效复用原规范，无重叠或溢出。浏览器实测取消、B 离线时从 A 移除、B 重连停用、显式重新配对、名称自动保存；浏览器警告 / 错误为 0。
- 保留 `http://localhost:1420/#device-lab`；测试服务已更新，A/B 已恢复在线配对，方便继续测试移除。测试数据仍与真实用户数据隔离。
- **兼容与另一端待同步事项**：未修改 `macos/`。所有参与电脑需更新共享核心与界面以执行移除门禁；macOS 端待重建及真机验证。移除不远程擦除既有数据、不轮换已持有的共享密钥；断网设备在重新取得在线成员发布的移除标记后停用。未做两台物理电脑或公网中转实测。

## 2026-12-03 全面审查、交互修复与测试版（发布暂停）

### 范围与发布状态
- 用户后续明确要求暂停发布，优先完成双向解除配对、记录菜单、移除提醒预览项和返回时双头像闪动修复，保留网页供测试。尚未提交或推送源码，未创建 GitHub Release、未上传安装包；后续发布待用户恢复要求。
- 未修改 `macos/`。通用协议、偏好 patch 与新增命令需另一端重建；macOS 原生菜单、窗口、打包及真机仍待验收。

### 工作空间与安全审查（shared / windows / docs）
- 删除 11,170 个过时动画中间帧、旧 30fps / 角色归档及上传测试文件，释放 1,919,781,253 字节；另删除无用独立 core 构建缓存 704,716,046 字节。保留当前动画素材、重建源、验证工具和正在使用的测试数据。
- 前端清除无引用的旧建模动作引擎与配置；忽略本机 `.claude/`、生成的 Tauri schema 与发布测试暂存目录，防止进入源码。补齐 Fluent 图标许可文件。
- 修复跨联系人伪造回执、提醒 ID 冲突、包内重复与缓存淘汰后的旧消息重放；MQTT 声明身份绑定认证 topic，设备组不能注入联系人通道。限制头像为有大小上限的嵌入式 raster 数据。
- JSON 文件保存改为临时文件刷盘后替换，不先删旧文件；极端日期和时间戳使用安全运算。新增 typed `patch_preferences` 在锁内按字段更新，防止快速改设置或同步勿扰状态时互相覆盖，写盘失败回滚。
- Tauri 生产 CSP 与导航门禁收紧；更新仅允许本仓库可信 HTTPS 资产，校验大小 / SHA-256 / 重定向 / 超时，限制安装路径；portable helper 不插值可执行路径。Windows 同数据目录禁止多实例；原生托盘三语随偏好更新。
- 前端修复异步订阅清理、迟到快照复活通知、错误翻译与日期边界；通知确认 / 稍后等待后端成功，失败保留通知；忽略双击第二次 click，避免穿透确认下一条。

### 当前已通过的检查
- 解除配对阶段：58 项核心单元测试、8 项真实 MQTT 集成测试通过，含双方在线、对方离线积压阻断、发起端离线后重启、双方自己的其他电脑、真 socket 断线 / 丢 PUBACK 重连。断线销毁旧 MQTT 客户端及内部队列，重新预检，防止库内 pending 流量绕过门禁。
- 前端此前 33 项自动测试通过，包含 500 次订阅销毁、延迟偏好更新、三语键、日期 / 错误与动画资源检查；Vite / TypeScript 构建通过。后续记录菜单新增测试完成后更新最终计数。
- Clippy 检查通过，剩两条不影响行为的 Windows 写法建议；npm audit（含固定 Tauri CLI）0 漏洞。OSV 扫描 467 个 Rust 依赖，仅报告 Chrono 停止维护公告 `RUSTSEC-2026-0543`（所有版本、无补丁版本）；记录维护风险，不把其表述为已知可利用漏洞或零风险。
- 十款图集与审阅视频检查通过：每款 17 眨眼帧、244 帧 60fps 审阅视频；SVG 四组 616 帧时序 / 镜像 / hash 验证通过。未重新生成已认可素材。
- 暂停发布前曾构建 NSIS 并完成两轮隔离安装 / 卸载、30 秒进程存活、实际单实例和数据 JSON 检查；本安装自启项正确清除，其他安装自启值保留，原注册表及真实数据保持不变。安装文件与构建文件仅允许 Tauri 三字节 bundle 类型标记差异。该安装包不含后续功能，不能作为当前测试版交付；安装包未签名。
- 视觉检查包括发送 / 定时 / 日期时间浮层 / 联系人 / 头像上传取消 / 通知与菜单 / 三语设备页，按 418×534 小窗或同尺寸裁切核对。浏览器真实双击复验保留下一条未读；正文 HTML 样例按文本显示。原生进程检查不等同完整原生 UI、长时间运行或公网 / 多物理设备验收。

### 双向解除与页面修正（shared）
- 联系人按钮统一「解除配对」，沿用二次确认。有配对时最终说明「双方将移除彼此，停止消息与提醒同步。历史记录保留。」；未配对时「从列表移除此对象，历史记录保留。」；三语对应，卡片空口令状态改为「未配对」。不新增产品控件。
- 加密配对房间作废标记持久化并传播到双方及其自己的设备组；重连先核对控制状态，旧口令不可复用。解除仅更新状态并撤除相关通知，不弹出解除消息或播放声音；保留历史，清除未完成的关联提醒 / 队列。
- 最近发送补齐折叠 grid 的宽度约束；长中文 / 连续英文 / 表情单行省略，X 固定尺寸并保持可点击，全文仍可通过辅助属性读取。
- 双头像闪动原因是返回时重新挂载触发全局图片淡入。仅顶栏双头像禁用该淡入，浏览器返回检查两图立即完整显示（opacity 1 / animation none）；保留其他页面和待机动效。
- 保留原 A/B 设备数据。新增独立甲乙联系人测试页 `http://localhost:1420/?device-lab=c`、`?device-lab=d`，首次创建时互配随机口令，重启保留，供静默双向解除实测。
- 记录卡片已复用「…」菜单：删除走既有二次确认与淡出 / FLIP 补位，仅同步删除自己的该条历史展示记录，不更改消息、已读回执或对方记录。再次发送仅针对自己发出的即时消息，回填完整原文、原接收人及「现在」，不自动发送；来源或接收人不可用时禁用，回填后解除对象也不会自动换人。提醒菜单删除「预览顶部弹窗」，保留编辑、暂停 / 恢复和删除；清理旧一键重发按钮、废弃样式与文案。
- 最终功能回归：62 项核心单元、8 项真实 MQTT、2 项共享宿主、1 项 Windows 单实例测试全部通过；前端 38 项测试与生产构建通过。历史新增覆盖自己多设备删除终态 / 旧包不复活、写盘失败回滚、删除未读历史不确认消息、重发源和收件人范围；已有口令不能直接换 / 清，需先解除。
- 独立浏览器来源实测历史「再次发送」只回填（记录仍只有一条）、原文含表情完整保留、删除确认及删除后的空列表；另建测试提醒检查菜单无预览项，删除测试提醒后恢复空列表。418×534 裁切核对菜单 / 确认框，未操作用户当前 A/B/C/D 页面，浏览器应用错误 / 警告为 0。双向解除的核心与真实断线测试已通过，双方测试页保留供用户手动验收。
- 网页测试服务已更新全部接口，A/B/C/D 原数据保留。按照用户要求继续暂停发行构建与 GitHub 上传；先交付当前网页测试。

## 2026-12-03 记录卡片排版

- **[shared / docs]** 记录卡片加入「…」菜单后，状态胶囊挤在标题行右端、长说明从胶囊下方穿过，右侧形成「胶囊 + …」杂乱一列。改为：第一行消息（最多两行，悬停看全文）+ 右上时间；第二行状态胶囊在前、说明单行省略（悬停看全文）；右侧只留「…」。只调整 `HistoryView.tsx` 结构与 `styles.css` 的 `.dp-history-*` 样式，菜单、删除确认、再次发送与淡出 / 补位逻辑不变。
- **验证**：418×534 下简体 / 繁体 / English 检查：单行消息卡片 69px、两行 89px，时间不换行、不越界；长说明（如「已弹出提醒 · 来自 … · 稍后提醒」）单行省略；截图核对「已设定」「已弹出」两类样式。`tsc` 通过。规范 §9.5 与变更记录同步。

## 2026-12-03 全量 UI 复查（三语 / 动效 / 深色）

- **[shared / docs]** 418×534 下逐屏扫描简体 / 繁体 / English：发送三种模式、时间滚轮、日期、对象下拉、提醒与记录（含「…」菜单与确认）、我们 / 对象编辑 / 解除配对、我的形象 / 编辑形象、设置、我的设备、加密通道；检查字号、裁切、越界、意外换行与文案，并抽查深色模式与入场 / 出场动效。
- **修复**：
  - 删除提醒原本点「删除」立即生效，而删除记录、移除设备、解除配对都有二次确认；现统一经 `ConfirmSheet`（「删除这个提醒？」），确认期间若被其他设备删除则自动收起（`RemindersView.tsx`）。
  - 提醒「…」按钮与菜单补 `aria-haspopup` / `aria-expanded` / `role="menu"` / `menuitem`，与记录菜单一致。
  - 确认说明中文按标点断行（`word-break: keep-all` + `overflow-wrap: anywhere`），英文 `text-wrap: pretty`，修复「…不受影 / 响。」「历史记 / 录保留」拆词（`styles.css`）。
  - English：记录说明 `Sent to X` 与状态胶囊「Sent」重复，改为 `Instant message to X`；联系人状态「Not Paired」→「Not paired」；头像名「Family」（与关系分类重名）→「Elder」，拼音「Xiaobai / Xiaojinmao」→「Snowy / Goldie」（`i18n/index.ts`，测试同步）。
- **复查无需修改**：时区标签在网页预览显示 GMT+0 是浏览器时区所致，桌面端随系统；`fractional height` 仅为入场缩放动画中途测量值。
- **验证**：`tsc` 通过，前端 38 项测试通过，生产构建通过；预览中确认取消保留卡片、确认后卡片淡出且空分组标题一起收起。Windows 发行包未重新构建。

## 待办事项（Next Steps）

- [x] 安装 Windows 端 Tauri v2 构建依赖（Node.js、Rust MSVC、VS C++ Build Tools）
- [x] 在 `shared/` 中搭建 `core/`、`tauri-core/` 与 `ui/`（一套跨端代码）
- [x] 在 `windows/src-tauri/` 中实现 Windows 平台适配与 Tauri 入口并通过编译验证
- [ ] 在 Windows 桌面实际运行体验并按反馈微调视觉细节、提示音与打包（NSIS 安装包）
- [x] 基于 `shared/assets/icon/app-icon.svg` 导出 Windows `icon.ico` / PNG 与 macOS 26 Icon Composer 分层素材（替换当前占位铃铛图标），并补 ≤32 px 简化图标
- [ ] **[macOS 端待同步]** 用 `shared/assets/icon/icon-composer/` 在 Icon Composer 中组装 `.icon`（浅色/深色），为 Tauri 打包生成 `icon.icns`；菜单栏建议另做单色模板图标（template image）
- [x] **[macOS 本地测试]** 新增 `macos/src-tauri/`、`MacosPlatformAdapter`、菜单栏定位、非激活 `NSPanel`、`SMAppService` 适配；2026-12-03 已编译运行，尚未制作 `.app` 或验收安装后的登录项。

## 2026-12-03 · 好友请求（一方发起、另一方同意）

- **范围**：shared（core / tauri-core / ui）、docs。
- **内容**：每人一个可重置的「我的好友码」（`DPF-XXXX-XXXX-XXXX`）；A 填 B 的好友码并选关系后发出请求，B 收到顶栏红点 + 灵动岛提示，点「同意」双方自动配对，不再需要两边填同一个口令。请求经加密收件箱（好友码派生的独立密钥域）以 MQTT retained 消息投递，离线也能收到；撤回 / 忽略 / 同意后清除。
- **关键文件**：`shared/core/src/service/contact_requests.rs`（新）、`crypto.rs`、`sync/mqtt.rs`、`device_sync.rs`、`shared/tauri-core/src/commands.rs`；`shared/ui/src/components/PeopleView.tsx`、`ContactEditor.tsx`、`PopupCard.tsx`、`PopoverApp.tsx`、`i18n/index.ts`、`styles.css`（新令牌 `--dot-badge`）。移除不再使用的共享口令文案。
- **验证**：core 新增 5 个单元测试 + 1 个真实 MQTT 集成测试通过；UI `tsc` 通过、`npm run test` 40/40；浏览器 418×534 实测红点、新的请求、发送 / 撤回 / 同意流程及灵动岛中英文变体（`#popup?demo=request|accepted`）。
- **未完成**：双设备实验室（device lab）端到端点测、深色模式与繁中截图、`npm run build` 与 cargo 全量回归尚未在本轮 UI 改动后重跑；未重新编译 Windows Release。
- **另一端待同步事项（macOS）**：功能全部在 shared，macOS 无需改代码，仅需在 macOS 上验证红点、灵动岛与好友码复制。已知限制：在我的另一台设备离线时忽略的请求，可能在该设备上残留至下次同步。

## 2026-12-03 好友请求补测与回归（继续暂停发布）

- **范围：shared / windows 验证 / docs**。按用户要求补齐 Claude 未完成的双端实验室收发、深色 / 繁体截图、前端生产构建和 cargo 全量测试；没有推送、打包或发布。详细过程、命令、剩余问题见 `TEST_FOLLOWUP_2026-12-03.md`。
- **修复并重测**：待同意联系人统一判定，清空待处理好友码保留草稿并报错；原生宿主先订阅事件再启动消息处理，防止启动好友通知丢失；同步好友码后更新收件箱订阅；持久化离线撤回记录与忽略终态，跨自己的设备合并，重置好友码后仍清理原收件箱；好友请求待发队列服从设备移除预检。新增字段通过 Serde 默认值迁移。繁体系统回执标题仅按严格的系统记录组合翻译，用户原文保留。
- **最终自动验证**：Rust **94 项通过，0 失败 / 0 忽略**（核心 73 + 好友 MQTT 4 + 解除 MQTT 6 + 设备 MQTT 3 + 宿主 5 + Windows 3）；好友 MQTT 4 项重复 5 轮（20 次通过）；前端 **50 项通过**，严格 TypeScript 与生产构建通过。
- **网页实测**：C→D 发一次请求，D 同意后双方自动显示已配对；C→D / D→C 中文与 emoji 消息实际通知和已读回执通过。D 离线收件为 0，重连补收 1 份，已读后再次重连仍 1 份且不重复弹窗。最终核心重新构建实验室宿主并复验一次真实投递，四个测试设备身份及联系人 ID 保持。
- **视觉**：418×534 核对深色繁体的请求 / 等待 / 好友码 / 撤回确认、浅色繁体的记录、深色简体添加页及繁体好友通知；专用截图标签控制台无错误 / 警告。现在 / 每天 / 某天占位文字统一「记得喝水！」（繁体对应「記得喝水！」）。临时主题和语言已恢复，原测试网页保留。
- **发布前未解决项**：静态审查确认长期好友码派生的对称收件箱包含联系人房间密钥，尚无不同好友之间的密钥隔离及独立的同意身份绑定。本轮未大改密钥协议，不能把功能测试通过当作安全通过；继续暂停发布。
- **另一端待同步事项**：未改 `macos/`。需重建更新后的共享核心 / 前端，所有参与设备都升级后才执行新增终态与撤回补偿；macOS 原生与公网多物理电脑仍待验。此前「忽略请求在另一台离线电脑残留」限制已由本轮终态同步修复。

## 2026-12-03 好友请求安全修复与界面反馈（未发布）

- **范围：shared / windows 验证 / docs**。按用户要求修复密钥隔离和同意验证，继续暂停发布；用户确认保留外观但允许更长安全码。协议、迁移及完整验收边界见 `SECURE_PAIRING_PROTOCOL.md`。
- **安全协议**：完整公钥 `DPF2` 地址、每请求临时密钥、X25519 / HKDF / AES-GCM 独立请求 / 房间 / 控制密钥，不再向公共收件箱分发联系人密钥；审批与撤回绑定不可变请求。只有显式同意且保存成功后发布审批证明，普通状态、错请求和旧协议不产生授权。状态 / 实时事件新增认证来源 `room_id`，实际修改状态时在同一锁中核对当前通道，拒绝重新配对后迟到的旧通道事件。
- **数据与兼容**：身份码钥原子同步、握手私钥从 UI 快照移除；旧短码 / 旧待处理请求失效，旧 `DP-REQ-` 房间作废但保留名称、ID 与历史，需重新安全配对。自己的设备、撤回、同意、处理终态及重启恢复有回归。用户实际应用数据未操作，实验室四份 JSON 已备份后升级，C / D 新协议重新配对供测试。
- **依赖**：新增密码库最终采用 `x25519-dalek 3.0.0` / `curve25519-dalek 5.1.0`，直接升级处理扫描发现的近期曲线库公告。最终 OSV 扫描 473 包只剩既有 Chrono 停止维护记录。两份 Cargo.lock 已同步。
- **最终测试**：Rust **113 项通过，0 失败 / 0 忽略**（核心 91、好友 MQTT 5、解除 MQTT 6、设备 MQTT 3、宿主 5、Windows 3）；好友 MQTT 重复 3 轮（15 次通过）；前端 **50 项通过**、严格 TypeScript / Vite 构建通过、Clippy 通过（保留原 Windows 写法建议）。日志为 `release-artifacts/secure-pairing-*`。
- **网页验收**：长码完整复制 / 粘贴，单次申请并同意，双向中文与 emoji 实际收发 / 知道啦 / 回执通过；同用户 A / B 安全码一致，C / D 两边均已读且无待处理请求。
- **后续 UI 反馈**：未配对导航由原生按钮改为真正句内链接，紧接前文自然折行并避免中文孤字；好友码复制成功仅显示勾，以隐形原文占位保持复制前尺寸，实测前后均约 49.14×28。返回黑闪改为整个头像组（含黑底、边框、图片）150ms 淡入，仅取消组内图片重复淡入；我们 / 设置 / 提醒及长按返回验证图片完整、opacity 1、无缩放，整组 50×32 与位置不变。418×534 截图核对，临时预览对象已清理，原测试网页保留。
- **另一端待同步事项**：未修改 `macos/`。新增共享入站事件字段和依赖要求 macOS 重建同版 shared，最低 Rust 1.85；全部参与设备必须升级。尚未完成公网双物理电脑、macOS 原生和独立密码审计，不能追溯撤回可能已暴露的历史。没有提交 / 推送、制作新安装包或发布资产。

## 2026-12-03 子智能体协作规范

- **[docs]** 在 `AGENTS.md` 原样新增「Subagent Orchestration」章节，明确复杂任务并行分工、简单任务由主智能体直接处理、禁止多个子智能体同时修改同一文件，以及主智能体整合、最终验证和统一更新 `PROGRESS.md` 的职责。
- **验证与后续**：核对新增章节与用户提供的六条规则一致；仅修改根目录文档，无另一端待同步事项。

## 2026-12-03 · 1.0.0 全量验收与发行准备

- **范围：shared / windows / docs**。用户重新授权清理、全面测试、问题修复重测及 GitHub 源码 / 安装包发布，并指定版本 **1.0.0**。此前暂停和未发布记录属于历史阶段，当前状态以本节与 `RELEASE_VALIDATION.md` 为准。严格保持 `macos/` 只读。
- **清理**：解析绝对路径后删除约 1.33 GB 重复 Cargo 缓存、临时检查工程及过时诊断；最终 1.0.0 安装通过后删除旧 0.1.0 安装包。移除无引用 `BrandMark.tsx`、旧品牌专属样式 / 令牌；保留原素材、动画重建源、工具、锁文件和测试数据。环境文件与运行证据不纳入源码。
- **修复**：核心 MQTT 实时事件及 scheduler tick 保存失败完整回滚；一次提醒稍后仍计算下一次时间；`snooze_minutes` 可选字段传实际 1–120 分钟并兼容旧消息；每天多时段在时钟回拨后不重弹更早已处理时段。宿主自启事务串行化，失败恢复观察到的真实系统设置并补三语错误；Windows 单实例 Global mutex 防同资料目录跨登录会话并写。前端一次提醒日期 / 时间统一取当前 +30 分钟，覆盖跨日 / 月末 / 闰日 / 跨年。
- **最终回归**：Rust **124 项通过、0 失败 / 0 忽略**（97 core + 14 MQTT + 10 host + 3 Windows）；前端 **54 项通过**，严格 TypeScript、Vite、Windows Release / NSIS 构建通过。MQTT 当前二进制 14×10 轮 **140 次通过**；Clippy 退出 0，仅已有 Windows API 风格建议。npm 含开发依赖 0 漏洞；OSV 473 Rust 包仅 Chrono 维护状态公告；源码规则凭据扫描无匹配。故障注入、篡改 / 乱序 / 重放 / 移除预检与输入边界审查均有回归。
- **网页与实际核心**：1.0.0 C/D 真实 TCP MQTT 双向即时通知、知道啦 / 已读回执、离线发送重连一份及读后再次重连不弹通过。实际一次定时触发后选择 5 分钟稍后，`next_trigger_ms == snoozed_until_ms`，暂停的一次提醒仍显示到期文案；临时提醒已删除。检查脚本首次误用内部字段名，纠正为快照字段后完整重跑通过，生产实现未因此更改。
- **UI**：418×534 检查主发送与切换模式、设置、设备、联系人、复制、解除确认、记录菜单、头像上传 / 编辑；简体浅色、繁体深色、英文浅色无异常。复制勾不撑宽，英文实测前后 54.82×28；再次发送只回填。头像组保留整体淡入、内部图片稳定。临时语言 / 主题恢复 auto / system，控制台无错误 / 警告，原两个测试网页保留。
- **安装产物**：`DearPing_1.0.0_x64-setup.exe`（10,704,547 字节），SHA-256 `0b06e7255331a347db48ca991de0d972e19994b8191f59a96b7b86138b46aaa8`。新增可复现 `windows/tools/test-installed.ps1`：隔离安装、30 秒响应、重复启动主进程保留、两种自启归属卸载、资料保留与真实用户状态 / 原自启恢复均通过；安装与构建 exe 仅允许 Tauri bundle 标记差异。当前 **NotSigned**。
- **文档与另一端待同步**：更新 README、设备协议、`SECURE_PAIRING_PROTOCOL.md`，新增 `RELEASE_VALIDATION.md` 并重写 `MACOS_CODEX_HANDOFF.md` 的可复制提示词。Mac 宿主仍未实现 / 未验证；须复用同版 shared、Rust ≥1.85，Windows 在 Mac 上只读。公网物理跨设备、真实多登录会话、数日长稳 / 真机休眠断电、独立密码审计和签名 / 公证明确留待对应环境验证，不用本机结果替代。
- **发行完成**：源码提交 `892b17f2f04f3a812f6a851dd35cdcf6d0607b84` 已推送 main，GitHub `v1.0.0` 标签指向该提交；正式 Latest 发布 `https://github.com/NCFXZ/DearPing/releases/tag/v1.0.0`（非草稿 / 非预发布）包含安装包与 `SHA256SUMS.txt`。两资产均从公开下载地址重新下载，字节数及 SHA-256 匹配；GitHub 返回的安装包 digest 与本地一致，满足当前更新器校验要求。后续本次提交仅补记发布核对结果，不改变已验收的生产源和安装包。详细机器记录保留在忽略的 `release-artifacts/v1.0.0-github-publish.json`。

## 2026-12-03 macOS 适配与本地测试（暂停打包 / 发布）

- **范围：macos / shared / docs**。依据交接文档实现 Mac 宿主，当前用户明确要求先本地测试，覆盖交接文档中的发行安排。未制作安装包、开发者签名、公证、提交、推送或发布；`windows/` 保持只读。
- **原生宿主**：新增 `macos/src-tauri/`，复用同版共享核心、协议与前端；绝对隔离资料目录、持锁单实例、真实菜单栏模板双心图标。左键展开 / 收起，右键只保留设置、勿扰切换、退出；主窗按系统 Wi-Fi 菜单方式，将可见卡片左缘对齐真实 NSStatusItem 按钮左缘、顶部贴菜单栏底线；透明26pt画布补偿且限制在可见工作区。Mac 改用单层柔和阴影。设置导航保留未保存确认及初载修订号。
- **顶部通知**：真实非激活 NSPanel 保留 WebView / IPC，首次点击可操作且不抢 key；根据当前 NSScreen 安全区及左右可用区域读取相机位置，支持不同显示器原点 / Retina，不按 Pro / Air 型号硬编码。普通屏、刘海、显式胶囊策略分别定位；刘海半展开为连续黑壳，内容按实际宽度靠相机两侧，不挂载正文。外部点击只收回半展开，原 ID 与未读保留，知道啦 / 稍后仍由核心处理。
- **平台边界**：开机自启使用 SMAppService，但裸开发二进制准确拒绝注册登录项；Mac 更新只打开受信发行页，不下载 Windows 包。捕获保护能力如实说明不受支持。共享 trait 新 hook 提供兼容默认值，原 SystemAppearance 的 Rust 必填字段保持。
- **已通过验证**：Rust **128 项**（97 core + 14 真实回环 MQTT + 13 host + 4 Mac）；原生几何 36 组合回归、真实菜单栏锚点、NSPanel 重复显示与 WebKit 通信通过。前端生产构建曾发现 `1800ms` 被压缩为 `1.8s` 导致头像令牌抛错、整张通知空白，现同时接受 ms / s 并有回归。MQTT 撤回重启测试改为比较重启前后发布增量，消除非协议保证的重复发布计数假设；单项 5 轮及最终全量通过，未改生产撤回逻辑。
- **参考与动效**：按用户要求核对 boring.notch 固定提交的外壳、圆角、悬停 / 移出延迟和弹簧参数；形状引用其 MIT 上游 DynamicNotchKit，许可见 `THIRD_PARTY_NOTICES.md`。Mac 已独立使用同一弹簧标量驱动真实紧凑→完整 frame / 位置 / 圆角，整体内容350ms过渡；去掉旧分组延迟、速度模糊 / 冲量、双壳交叉和双阴影，改为纯黑单壳。进一步追查历史，确认 README 演示中的立即鼓起来自删除前提交 `61267368…`，高度+8pt、宽取 min(26pt, 紧凑宽×8%)，保持小幅反馈，300ms后展开、真实移出100ms收回。胶囊使用同一浮动壳与安全带，半展开保留头像 / 名称 / 新消息，普通屏两组间距增至16pt。前端 **87 项**与生产构建通过。
- **交互回归修复**：原生宿主录制中发现紧凑态旧 leave 标记会让下一次点击展开100ms后误收回；已只在 Mac 紧凑→点击时清除旧标记，真实后续 enter→leave 和已展开点击规则保留，新增完整序列回归。
- **最终原生验收**：定版资源 `index-DHkNw_t1.js` / `index-DOxPOin2.css` 的普通屏模拟、本机刘海和112×24pt胶囊模拟，均完成真实核心自发、半展开 / 点击展开、悬浮 / 点击后移出收回、原生外点后同ID未读保留、知道啦持久化、第二条5分钟稍后及设置导航。各导出103帧 GIF（约3.54–3.55秒、实际捕获约30fps）和半 / 全展开标注截图；真实输入为自己的WebKit指针事件回放，未冒充硬件鼠标注入。最终 `native-host.json` 全部 passed。
- **测试入口 / 记录**：`macos/开始测试.command`、`macos/tools/test.mjs`、`macos/tools/verify-host.mjs`；详细命令、截图及验证边界见 `MACOS_TESTING.md`。只生成 debug 开发二进制，bundle 关闭。
- **另一端待同步事项**：Windows 需在 Windows 环境重建 shared，验证生产头像时间令牌修复及原有菜单 / 阴影；未修改 Windows 文件，也不宣称 Windows 构建通过。其他 Pro / Air / 胶囊屏为运行时几何适配和模拟回归，尚未逐台实测；物理鼠标注入无权限、跨平台双物理设备 / 全屏 / 热插拔 / 唤醒 / 安装后登录启动仍待对应环境验收。

## 2026-12-03 macOS 实际输入、主窗与通知生命周期修复（本地测试）

- **范围：macos / shared / docs**。继续不打包、不安装、不发布，Windows 目录只读。按用户新增反馈补齐实际鼠标与可聚焦窗口验证，替换此前仅靠 DOM 指针事件的悬浮证据。
- **原生指针**：可见通知面板以30Hz读取公开 `NSEvent.mouseLocation`，转换为画布逻辑坐标，经兼容默认hook和 `dearping://popup-pointer` 交给前端，以当前 SVG 轮廓精确命中。首次原生样本后由原生输入负责悬停，不抢焦点、不申请事件注入权限。用户确认 Mac 悬停只微鼓、点击全展开；每侧横向4pt、整体高4pt，胶囊四向扩张并保持半圆端。普通屏名称组 / 新消息组间距增至32pt。
- **主窗**：新增按G3卡片遮罩的真实 `NSVisualEffectView.behindWindow`，只覆盖366×482卡片，减少透明度时用同轮廓不透明回退，保留一层CSS阴影。实际Tao可聚焦窗口会把整窗约束到菜单栏下，原透明顶26pt导致真机仍有间隙；改为Mac画布顶0、左右26、底52，外框418×534不变，材质同步(26,52)。真实菜单栏点击后已测卡片顶949pt=菜单栏底949pt。
- **主窗外点 / 恢复**：原生鼠标监视覆盖失焦未发生的情况；G3透明角算外部，仅真实菜单栏按钮豁免，窗口其他透明区 / 菜单栏padding点击可关闭。主窗使用公共WebKit非活跃调度None，occlusion / Space / wake恢复时重绘，不reload草稿；native隐藏恢复验证草稿保留与JS继续。用户已手工“显示桌面”并返回输入 / 切页，确认恢复正常。
- **生命周期 / 安全区**：新增独立presence：新消息从相机本体向两侧出现；知道啦 / 稍后冻结当前展示，直接收回中央并消失，不先退半展开。外点收回仍保持同ID未读。相机屏展开内容贴安全区下缘，移除顶部冗余padding与向上移入动画，文字Range在完整过渡中不进入相机矩形；普通屏与Windows保留原布局。
- **紫线**：针对Safari动态blur图层升降级的同类问题，在实际滤镜节点寿命内维持 `will-change:filter`，保留键盘焦点样式，不用遮挡线。真实原生连续帧另扫描品红长线作为最终验收。
- **已完成检查**：前端93项、TypeScript / Vite通过；notch/capsule文字Range及37/38个rAF过渡采样无相机碰撞；native真实cursor进入 / 离开、毛玻璃mask、可聚焦主窗贴边、精确外点与草稿恢复回归通过。本轮Rust128项通过；三类真实系统指针 / AppKit点击完整流程均passed，691帧未发现品红长线，确认 / 稍后关闭阶段半展开文字未复活。
- **关键文件**：`macos/src-tauri/src/{native.m,platform.rs,smoke.m}`、`shared/core/src/platform.rs`、`shared/tauri-core/src/lib.rs`、`shared/ui/src/components/PopupCard.tsx`、`utils/{macPopupMotion,popupInteraction}.ts`、`styles.css`、`UI设计规范.md`。新hook有默认空实现，Windows需在本平台重建shared后复验，未越界修改Windows。

## 2026-12-03 macOS 最终间距与展开密度

- **范围：shared / macos验证 / docs**。按用户明确要求将普通屏紧凑态名称 / 新消息组间距设为100px；Mac三种完整态左右 / 底部统一12px，普通屏顶12、相机屏顶0。以头像 / 正文未transform高度取最大值计算壳高，胶囊安全带只计一次；长文先应用滚动视口再测量，避免底部留白 / 布局反馈循环。Windows原padding与固定高度不动。
- **必要竞态修复**：初次auto-full不再依赖几何到达先后顺序挂载完整内容，避免payload先到时空白。
- **验证**：95项前端测试、TypeScript / Vite通过；独立WK两相机短文及普通屏长文滚到底场景无文字安全区碰撞，左右 / 底实测12px。资源 `index-BjsCIRgv.js` / `index-BePgGLb1.css` 的三类真实宿主完整GIF全部passed，普通组距实测约100px、悬停超过2秒维持微鼓，确认彻底隐藏及稍后持久化通过。本轮Rust128项已全过，其生产代码未因最后UI调整更改。输出 `release-artifacts/macos-flow-review/`，详情见 `MACOS_TESTING.md`。继续不打包发布，测试版保留原隔离资料重启。


## 2026-12-03 macOS 1.1.0 交互、勿扰与共享保护修复

- **范围：macos / shared / docs**。不打包、不安装、不发布；Windows目录保持只读。Mac宿主Cargo / Tauri版本1.1.0，界面及更新状态采用宿主版本，shared库版本不变。
- **原生点击与交互**：新增兼容默认popup-click hook，local/global mouseDown转逻辑画布坐标；中央黑区与可见壳均能点击展开，SVG精确命中外点收回。鼠标移出完整态保持展开，外部点击保留同ID未读；确认 / 延迟仍直接彻底收起，黑壳不改透明度。小头像启用已有角色动画并在非紧凑态暂停，遵循减少动态效果。
- **系统状态**：菜单顺序为勿扰切换、设置、分隔线、退出；月亮复用Icons.tsx的现有路径，原生模板图随保存状态切换并重定位锚点。共享抑制与捕获排除单独报告能力，动态WindowServer采集getter缺符号时降级；Mac250ms检查、show前与延迟事件前live guard，共享开始立即hide/requeue未读、结束恢复。修复新preview竞态下旧hide误跳过的隐私窗口。
- **设置与颜色**：主内容及设置滚动区底padding0，外部透明阴影余量保持；按钮填色/渐变/hover与黑白字成组生成，448个颜色组合对比度≥4.5，禁用态使用正文色。裸debug无真实.app身份，自启准确报告不支持、禁用开关并提供三语原因，不创建LaunchAgent或注册登录项。
- **验证与交付**：前端102项及TypeScript/Vite通过；Rust131项（100core、14本机MQTT、13host、4Mac）通过。6场独立WK复验全部errors0，24pt小金毛两帧1255/2304像素变化确认播放；实际WindowServer命中查询确认本机相机中心可命中panel；AppKit坐标与端到端中央点击展开通过，不冒充物理HID注入。三类系统指针完整流程共755帧，悬停约2.2秒且仅总宽+8/高+4，移出不收回，外点未读保留、确认/稍后直接消失、黑壳全程不透明、紫线扫描0；本机真实自有窗口SCK采集验证隐藏/未读/同ID恢复/菜单清理。截图与三段GIF、12Mbps全彩视频在release-artifacts/macos-flow-review；录制改用不透明背景消除原透明背景/GIF调色板造成的灰带误差，未改实机阴影。测试版保留原资料重启，caffeinate随测试程序退出释放，未改电源设置。
- **关键文件**：macos/src-tauri/src/{native.m,platform.rs,smoke.m}、macos/tools/{native-smoke.m,screen-share-smoke.m,verify-host.mjs,verify-recording.swift}、shared/core/src/{platform.rs,service.rs,service/runtime_tests.rs}、shared/tauri-core/src/{lib.rs,commands.rs}、shared/ui的PopupCard / SettingsModal / styles / appearance / accentPalette，以及UI设计规范。
- **另一端待同步事项**：Windows需在Windows环境重建shared并验主题按钮颜色、现有通知与启动设置；本轮未改Windows文件，未宣称Windows构建通过。其他Pro/Air、真实胶囊硬件仍为运行时几何适配及模拟验证；裸debug开机启动留待用户允许制作真实.app后验收。系统内部某些采集流可能豁免watcher，不声称覆盖全部录屏工具。


## 2026-12-03 工作区清理与全面审查（完成）

- **范围：macos / shared / docs**。Windows只读，无打包/安装/提交/发布。保留真实测试资料和最终debug可执行文件；清理旧图集、重复GIF、.DS_Store、重复core及Cargo编译缓存，并移除105行无引用样式；工作区现约350MB，清理后新实例启动/CSP复验通过。清单full-audit/cleanup.json，未删除引用头像资源或未提交源码。
- **安全/失败恢复修复**：Unix状态/临时文件0600并修旧权限；下载原子替换保旧文件；共享flush写盘失败回退重试；好友标识/metadata大小约束；提醒occurrence正确去重与预览保留原未读；事件溢出恢复/主线程过期dismiss保护；隐藏timer/cold hide/事件点击坐标/幂等DND；锁和IO正确退出及自动测试真实profile隔离。
- **UI/翻译修复**：设备名串行合并保存；旧route保存不清新草稿/覆盖新偏好，处理期间锁定编辑；HTML语言与本地化错误tooltip；图片预解码头尺寸和损坏回退。维持用户确定的间距、悬停/点击及黑壳收回行为。类型检查含unused flags通过。
- **构建/权限**：Mac框架IPC缩为4项必要事件/拖动/自动双击命令，正常双击no-op及不需要的core API拒绝均实测；生产CSP eval/Function/inline/frame/connect阻断。Mac-only release build-override strip=false修复本机旧Rust与macOS27的proc-macro LINKEDIT加载，release仅编译检查通过，无打包。
- **最终验证**：143项Rust（108core+14MQTT+15host+6Mac）及108项UI全过；108个去重WK场景（104视觉矩阵+4定向）人工与边界检查通过；Clang0诊断；Clippy完成但保留既有非阻断建议。原生1200循环窗口/视图稳定、后600次宿主RSS+1.08MB，300次ASan/UBSan无访问/UB诊断。leaks报告3项96B与0循环及纯WK对照相同，无增量；不声称零泄漏。MQTT另70次重复、5轮真实自有窗口采集、三形态原生完整流程及128条IPC自发/确认全部通过。
- **依赖/边界**：npm audit0；OSV463包只有chrono的INFO停止维护公告（无补丁），保持为维护风险，不盲迁移时区框架。源码指定凭据格式扫描0命中，非Git历史全格式保证。真实Windows、公网双机、其他硬件/长时间/安装自启仍待对应环境；另一端需重建shared并回归本轮核心/UI兼容性，Windows文件未改。
- **交付**：1.1.0测试版以原隔离资料重启，权限600，亮屏绑定进程退出自动释放。最终资源CXyhA-o7/DSZp13UU，SHA及各项证据见MACOS_TESTING.md和release-artifacts/full-audit/summary.json。最终二进制保留，可直接运行；重建需要重新生成已清编译缓存。


## 2026-12-03 动画时序、新通知换条、勿扰徽标与退出收回（完成）

- **范围：macos / shared / docs**，Windows目录只读、不打包发布，亮屏保持遵从用户最新要求保持关闭。版本仍1.1.0，编译缓存移至private tmp，仓库保留可运行最终binary。
- **入场/收回**：Mac等必要测量完成才开始单frame轨道，位置/宽高/圆角共享进度，取消Mac旧95ms等待；阴影跟真实进度连续到0，黑壳始终不透明。实际原生录制抓到root custom-property fallback固化导致filter恒0.7，修为SVG本地求值并新增computed filter回归。正常关闭等UI回执而非440ms硬截断，2s仅兜底。
- **新通知**：新增事务性present_next_pending_popup(expected)与纯runtime fresh marker；Mac半展开A先收回再进入最新B，A入未读队列，重放/旧队列不循环抢回；full阅读与Windows原队列行为保留。新增4core回归涵盖最新到达/旧未读、occurrence、抑制/预览/陈旧身份和写盘回退。
- **退出**：菜单/设置统一prepare-quit token，UI阻新visual和旧鼠标/键盘/a11y动作，完整收回后回执退出并保留未读。实测系统NSApp terminate绕过Tauri事件即刻结束，补公开delegate forwarding proxy并保留原Tao其他selector，无swizzle或vendor修改；api/system两路径最终均约0.9秒完成，非2秒兜底。
- **徽标/主窗**：原双心右下角内叠8pt紫色月亮，复用dot-badge与dnd浅深令牌，不再白色并排/增宽；状态item宽38保持38，点击穿透。主窗恢复16px内部底padding，真实滚动区域动态渐隐、端点取消，固定按钮不mask；外透明52px保持。
- **验证**：149 Rust（112core+14MQTT+16host+7Mac）、117UI、严格TS/noUnused/build通过；9定向WK和3×349rAF实际filter回归通过。最终3原生flow共1118帧，实际几何/圆角同flight、computed alpha首末0，确认/延迟尾段无残圈，旧A退出完成才换B且两者未读；API/system真实退出token/末帧/未读保留均pass，退出0.901/0.889秒。Native delegate/徽标/Clang回归通过，文档含诊断工具一帧栅格偏差等边界。
- **交付**：最终资源BpMEQ0K9/CrYfuCiF，SHA47fc09e45b9a974fce93cbfb914abc031bdc5d9a1b8d9ef11a7dd4632e858aad，修复版已用原资料启动。MACOS_TESTING.md当前修订节和motion-revision/final-report.json为入口，三形态/换条/延迟/退出GIF在忽略的release-artifacts下。另一端需在Windows重建shared回归（新增platform hook默认no-op），本机不冒充Windows、其他物理胶囊或Pro/Air逐台验证。

## 2026-12-03 桌面恢复、12pt勿扰徽标与连续上下渐隐

- **范围：macos / shared / docs**。核对Air/Pro按每屏NSScreen安全区/辅助矩形适配而非型号表，普通屏自动plain；胶囊当前显式/模拟，未冒充真实自动识别或全型号认证，热插拔异宽相机屏仍留待更新/验证。Windows目录只读，不打包发布，版本1.1.0。
- **卡顿与底色**：Mac解析弹簧沿原CSS k/c真实elapsed推进，修复25ms截断丢时，flight保留时钟；Windows原积分不动。原生popup关闭推断窗口动画、alpha1、补独立occlusion/Space/wake渲染恢复，无reload/抢焦点。用户静态样本原已纯黑；Mac JSX进一步明确#000/fillOpacity1，独立于Windows旧渐变/rim，不新增背景透明度动画。
- **徽标/遮罩**：双心右下紫月8→12pt，使用独立CSS令牌，菜单占位38保持38。用户明确要求上下渐隐更宽，主窗统一24px、通知16px，按滚动距离连续强度替代二值切换；极短视口限半高，固定标题/按钮不mask、16px内底留白保留。observer过滤外部动画style，避免每帧重扫滚动树。
- **验证**：149 Rust、123 UI、strict TS/noUnused/build/diff通过；13独立WK场景0错（6黑底、3实际300ms停帧、3边界、1短视口），原生徽标/恢复/Clang通过。最终三形态1118帧及运动核验通过，两退出0.768/0.773秒且真实回执/未读保留正常。已用原资料打开修复版，实际点墙纸显示桌面反馈待回。
- **交付**：资源BrEb272i/CYGql8Is，SHAfe1248ac276ffab3d9bf37a79e7eeba597b7657d6e717137f3177b36092ea216。入口MACOS_TESTING.md、release-artifacts/desktop-badge-review和black-surface-fix。按用户最新要求测试中临时亮屏，收尾已释放，未改电源设置。另一端待在Windows重建shared复验，未改其文件或宣称Windows通过。

## 2026-12-03 透明区域输入与界面修订（桌面绘制问题排查中）

- **范围：macos / shared / docs**。用户确认进入显示桌面仍卡、还原顺滑，新增通知存在时拖不动其他窗口；当前原生根据实时notch/G3/menu几何缓存开关鼠标穿透，外部拖拽整个序列保持穿透，隐藏/换条清空。新增默认no-op平台接口与仅popup/Mac命令，有限值/画布边界校验、前端串行latest/clear屏障。真实生产WK透明标题栏→实心可见翼→透明标题栏命中under/panel/under，用户确认其他窗口已可拖动；未冒称物理HID自动化。
- **已验证输入候选**：资源CiTlm1-i/BVvU3hBI，SHA73661523509c6a910173c7560c3d7cdef0b7c1cd9a4f4a9771aaadf10ee5a47d；151 Rust、130 UI及strict TS/build通过。原生紫月仍12pt并右移4pt、占位不变。主窗滚动条固定4px预留槽，内容到条8px/卡边4px，真实WK每日浅深/设置/形象fit↔overflow无横跳、按钮完整。
- **桌面实际证据**：debug-only被动输入/遮挡/rAF日志不记录消息文本或屏幕像素；用户手机视频1.7317秒离线抽52帧。实际162秒9716rAF最高29ms、无>40ms，native心跳max106.5ms、输入投递<10ms，mode及时变化但视频黑色SVG壳停住约0.37s后60px单帧跳小，正文fade仍推进，不能归咎弹簧或主线程。独立MissionControl CLI探针无法证明真正点墙纸路径，明确inconclusive，不作为修复证据。下一步单变量禁SVG滤镜A/B，尚未解决。
- **追加UI范围**：下拉菜单撤回额外条槽；on开关background简写重置clip、鉴权按钮负边距裁切、主按钮hover透明首帧、自动展开/换条旧compact文字、通知菜单hover，正在分别定向修复/验证，不改变Windows目录。
- **证据**：release-artifacts/desktop-input-review、desktop-video-review、scrollbar-gutter-review、control-visual-review。测试期间临时亮屏、不改电源设置，任务结束释放；无打包/安装/发布。


## 2026-12-03 输入、语言切换、控件与菜单栏前心修订完成

- **范围：macos / shared / docs**。Windows严格只读，无打包/安装/发布；版本1.1.0。通知透明区域鼠标穿透及外部拖动全程保持修复，用户确认可拖动其他窗口；新增区域传输校验/串行clear屏障，默认平台hook兼容旧端。
- **通知/语言**：自动全展开和替换收回不再叠加半展开文字；新布局重定向Mac运动目标，同ID三形态中英切换恢复完整文字。延迟菜单跟随原生指针唯一高亮，点击外部收起保留未读、移出不收起、确认/延迟直接消失。
- **主窗**：保留实际滚动区槽位、取消下拉额外槽位，修复on开关背景clip、鉴权按钮裁切、主按钮hover首帧透黑；上下连续24px渐隐及16px内部底留白保留。
- **菜单栏**：按用户最新澄清取消月亮，仅原双心前心染dnd浅/深紫，后心template和原占位保持；删除旧moon资产/桥接/尺寸偏移令牌。实际宿主image22/item38不变、原TaoTrayTarget点击接收层保持、关闭恢复原图；修正smoke错误的button接收者假设后复验通过。
- **验证**：151Rust、135UI、strict TS/noUnused/build；定向9语言/6过渡WK、5行真实菜单hover/点击与输入区域检查通过。正常三形态1118帧及两退出通过；最后独立菜单图标变更后7Mac及真实DND-only宿主复验通过。前心浅深/高亮真实截图及像素检查通过。清理448个无引用生成副本约362MB，保留原资源和资料。
- **已知问题**：DP-MAC-001真实点墙纸进入显示桌面仍卡顿，无滤镜A/B也未解决；用户明确要求记录后跳过，已恢复正常阴影，未继续诊断。屏幕自动适配按NSScreen安全区、非型号表；胶囊目前显式/模拟，其他Air/Pro、多屏热插拔仍需实机验收。
- **交付**：资源Dcbnmzv_/DcZCfO3X，SHA738c242155793853b5298fb0adaad87e5b717d88534ad460ccdfdfe4f790b42f。当前入口MACOS_TESTING.md、macos/KNOWN_ISSUES.md与release-artifacts/mac-final-review/final-report.json；测试入口沿用原资料，诊断开关关闭，临时亮屏保持已于22:43 UTC释放并核对pmset；测试版PID95454运行且持有原profile锁。另一端待在Windows重建shared复验，未改其文件或宣称Windows通过。


## 2026-12-03 本轮通知交接、鉴权对齐与金毛循环

- **范围：macos / shared / docs**。只处理用户本轮三项；Windows目录只读，无打包/发布。`PopupCard.tsx`新身份同步隐藏compact、Mac新节点默认opacity0，保留原队列/弹簧/点击交叉淡入。修前原截图未稳定复现，但新DOM首帧前默认opacity1缺口已确认；10WK/1004个B帧、最终4种真实排队+生产按钮handler交接70B样本均compact0、回执/身份/未读正确。
- **鉴权按钮**：文字恢复16px内容线；含leading按钮的Mac滚动区左借12px并等量补padding，让−8px光学偏移、完整背景及焦点环同时成立。中英文×展开/收起418×534截图4场通过，无横溢出，左右文字与内容边线一致；未改输入框、保存按钮或右条槽。
- **金毛待机**：原118→119轮廓模板跳变，改用现有0…58、57…1共116帧/60fps；更新idle资源及manifest/clip metadata/测试fixture，不重绘、不改其他角色/收到消息/播放器。92px循环边界均差3.861→0.0301/255；373个真实WK rAF最大19ms，端点/转折无额外hold。
- **验证/交付**：136UI、strict TS/noUnused/build、Clang与diff通过，最终资源COTHtMDT/DwCxiUc8，SHA1a97f9c4d3bebaf947af98fdec56b121e1b1da9904754a5286dc3c96ad40379c。测试证据入口`release-artifacts/two-ui-fixes-review/final-report.json`与MACOS_TESTING.md；未重复无改动核心全量审查，桌面已知问题保持暂缓。另一端需在Windows重建shared UI资源并复验，未修改其文件或宣称实机通过。测试版沿用原资料已重启（PID1998/profile锁确认），临时亮屏于23:06 UTC释放并核对pmset，未改电源设置。

## 2026-12-03 最新两项收尾：原动作恢复与统一通知收回（停止发布）

- **范围：macos / shared / docs**。遵从用户最后指令只完成两项后停止；不发布、不推送源码、不上传安装包。此前本地安装候选未上传且非当前交付；Windows目录严格只读。
- **小金毛原动作**：撤回反排116帧及重新插值候选，idle/still逐字节恢复Git HEAD原始124帧/60fps完整素材，SHA分别be8d944b…ce8a6 / dadb546f…797e；manifest、常量、fixture与资源hash回归一致。没有合入临时blend候选，也未改变收到消息动作。原素材内部模板跳变及循环观感仍待后续核验，不将恢复原动作宣称为卡点已全部修复。关键文件：svg-companions资源/manifest、svgCompanionAnimation及svg-companions.test。
- **通知替换收回**：PopupCard在Mac半/全展开旧A遇到fresh B时，复用现有closing轨迹先完整收回A，再展示B；A保留未读，关闭阶段compact隐藏。保留动作/菜单/退出/身份/事务守卫与fresh marker，Windows沿用旧排队规则。
- **定向验证**：139UI、strict TS/noUnused、debug编译通过，只读二审无发现。原生ACK参考与无外点fresh B交接共266帧、compact/full重叠0帧；共同轨迹最大尺寸残差0.060pt，A完成后13ms才有B首帧，两条均未读、A保留且不反抢。初次B入场后另一次收回导致fixture超时，未作为通过；加入被动事件取证，隔离无其他GUI复跑全部通过，无输入记录，未屏蔽外点。证据：release-artifacts/release-1.1.0/final-two-fixes/quiet-rerun。
- **交付**：资源index-BGG6OmOk.js / index-g7T8PKU8.css；debug SHA ce9eb44d0ff84ca5a986ab518e55f05215b4a19e25fe1bef3456daaa51a9f562，已沿用原测试资料打开PID19353。正常诊断开关关闭，临时caffeinate结束释放、未改电源设置。已知桌面卡顿DP-MAC-001继续跳过；不追加无关审查、打包或发行。另一端需在Windows环境重建共享UI回归，未改Windows文件或宣称Windows实测通过。

## 2026-12-04 macOS 灵动岛 Apple 手感升级（普通 / 刘海 / 胶囊三形态适配）

- **范围**：`shared` / `macos` / `docs`（`windows/` 严格只读，未修改任何 Windows 文件）。
- **核心改动**：
  1. **展开态保留阅读 + `+N` 轻提示 + 原地柔换**：展开态收到新通知（同联系人或不同联系人）不再强行收起当前通知，改为实时同步并弹出 `+N` 徽标弹性脉冲（`dp-island-badge-pulse`）+ 壳体对称轻弹反馈；用户点击「知道啦 / 稍后 / 同意」后不缩回刘海，原地执行 120ms 轻模糊淡出微吸气 → 220ms 弹性高度自适应与新内容浮现（约 340ms，紧凑层全程 0 不露出）。
  2. **半展开态原地微缩弹换 / 直接绽放**：半展开收到新通知时，若同为半展开则在三形态（普通 / 刘海 / 胶囊）下执行约 350ms 原地向内轻捏 + 弹开至新发件人/计数翼宽的弹性换条（始终完整包住物理相机，胶囊保持 `r = h/2`）；若新通知开启自动展开，直接从当前姿态（含外点收回中途）连续绽放至完整展开。
  3. **Apple 物理引擎与观感细节**：升级为同参数连续速度多轴解析弹簧（中途打断/悬停变向保留动量不急停）、按物理像素残差收敛（消除收回 ~300ms 隐形死尾）、收紧光学模糊（12px / 8px）与缩放（0.88 / 0.93）、外点收回先 180ms 清零完整内容再 150ms 柔和淡入半展开（消除 0→1 硬弹，保持严格 0 重叠）、半展开双翼外滑/内收（10px）。
- **关键文件**：`UI设计规范.md`、`shared/ui/src/styles.css`、`shared/ui/src/utils/macPopupMotion.ts`、`shared/ui/src/utils/popupInteraction.ts`、`shared/ui/src/components/PopupCard.tsx`、`shared/ui/tests/{mac-popup-motion,popup-interaction}.test.mjs`、`macos/src-tauri/src/smoke.m`。
- **验证**：`tsc --noUnusedLocals --noUnusedParameters` 0 错、`vite build`（`index-dtMzTx6I.js` / `index-DSMecoPz.css`）通过、UI 单测 **143/143** 通过、Rust 单测（`dearping-core` 118 + `dearping-macos` 7）通过；真机 WKWebView 三形态定向测试 `arrival-notch` / `arrival-plain` / `arrival-capsule` 全部通过（`expanded_inplace`、`compact_pinch`、`compact_bloom` 零关闭回撤、零重叠），已重启测试应用（PID 23441，隔离资料 `release-artifacts/macos-profiles/default`）供用户实机试手感。
- **另一端待同步事项（Windows）**：未修改 `windows/` 目录；Windows 端后续重建 `shared/ui` 时可同步复验现有队列逻辑与新增 `queued_remaining` 实时同步，所有 Mac 专用物理与令牌仅在 `isMacPopup` 下生效，不影响 Windows 原有弹簧路径。

## 2026-12-04 小金毛待机循环裁切修复（80 帧自然首尾衔接）

- **范围**：`shared` / `macos` / `docs`（`windows/` 只读未改）。
- **根因与修复**：全量 124 帧像素矩阵（48/96px）实测原 `xiaojinmao-idle.svg` 尾段 `113–123` 为导出器拼接的 11 帧人造桥接（含 6 帧停滞漂移、`118→119` 25→57 路径硬切 MAD 3.96 及 5 帧回移），首段 `0–32` 为 57→29 路径过渡导入；原素材内完整的自然晃腿循环恰为连续 80 帧（原 `110–112` + `33–109`，`112→33` 衔接 MAD 2.19 与正常晃腿步幅一致）。已逐路径原样保留该 80 帧（60fps / 1.3333s，不合成插值、不反排），以干净正坐帧 `110` 作为 0 帧与 `xiaojinmao-idle-still.svg`，同步 `manifest.json`（SHA-256 `400fcf22…ed2f1` / `46ff28eb…875bd`，体积 3.79 MB → 2.30 MB）、`svgCompanionAnimation.ts`、`svg-companions.test.mjs`、`macos/tools/verify-ui.swift` 与 `UI设计规范.md`。
- **另一端待同步事项（Windows）**：Windows 端后续重建 `shared/ui` 即可自动生效最新 80 帧小金毛待机素材。

## 2026-12-04 展开态待读徽标位置优化（A 方案）、macOS 胶囊自动识别与设置兜底及预览文案统一

- **范围**：`shared` / `macos` / `docs`（`windows/` 严格只读，未修改任何 Windows 文件）。
- **核心改动**：
  1. **展开态待读余量徽标（A 方案）**：将 `.dp-island-queue-badge` 从左侧发件人标签内迁至标题行右侧相对时间旁（`.dp-island-header-meta`），并将三语文案由 `+N` 改为「还有 N 条 / 還有 N 則 / N more」，与发件人名称彻底解耦，避免多联系人排队来信时被误读为同一发件人连续多条；发件人行保持独立省略不与右侧碰撞，保留弹性脉冲动效。
  2. **macOS 胶囊形态自动识别 + 本机设置兜底**：
     - `macos/src-tauri/src/native.m`：`dp_popup_shape()` 改为按 `PopupShapeForFrames` 判定，`NSScreen.auxiliaryTopLeftArea/RightArea` 距屏幕顶边存在留空（`rawTop > 0.5pt`）时自动返回 `2`（`capsule`），贴顶挖孔返回 `1`（`notch`），无挖孔返回 `0`（`plain`）。
     - `shared/core`、`shared/tauri-core`、`macos/src-tauri/src/platform.rs`、`SettingsModal.tsx`：新增向后兼容（`#[serde(default)]`）且仅本机保存（不跨设备同步）的 `popup_display_shape` 偏好（`auto / plain / notch / capsule`），在 macOS 设置「通知与弹窗」中新增「顶部形态 / 頂部形態 / Top shape」下拉项（复用 `112px` `SelectDropdown sm`，Windows 隐藏）；切换后即时重排弹窗并推送 `EVENT_POPUP_LAYOUT`；无真实物理相机的普通屏手动选 `capsule` / `notch` 时不伪造 `185×32` 相机空洞（仅 `DEARPING_DISPLAY_SHAPE` 测试环境变量维持模拟）；`PlatformAdapter::set_preferred_popup_shape` 提供默认空实现保证 Windows 零改动兼容。
  3. **默认预览文案统一**：将形象预览默认弹窗文案由 `记得喝水!!!` 统一改为与发送页占位文案一致的 `记得喝水！`（`shared/core/src/service.rs`、`shared/ui/src/api.ts`）。
- **关键文件**：`UI设计规范.md`、`shared/ui/src/{types.ts,api.ts,styles.css,i18n/index.ts}`、`shared/ui/src/components/{PopupCard.tsx,SettingsModal.tsx}`、`shared/core/src/{domain.rs,platform.rs,service.rs,service/devices_tests.rs}`、`shared/tauri-core/src/{commands.rs,lib.rs}`、`macos/src-tauri/src/{native.m,platform.rs}`、`macos/tools/native-smoke.m`、`shared/ui/tests/i18n-history.test.mjs`。
- **验证**：`tsc --noUnusedLocals --noUnusedParameters` 0 错、`vite build`（`index-ymJN705w.js` / `index-CLBpN8Xh.css`）通过、UI 单测 **144/144**、Rust 单测（`dearping-core` 119 + `dearping-tauri-core` 16 + `dearping-macos` 8）全部通过；Clang `-Wall -Wextra -Werror` 编译并运行 `native-smoke --geometry-only` 通过（含 plain/notch/capsule 及超高 safeTop 胶囊判定）；WKWebView 视觉截图核对设置页（418×534 中深/英浅，3 个下拉均 112px、零横溢）及展开态 A 方案标题行与 `记得喝水！` 预览通过；真实 macOS 原生 `DEARPING_AUDIT_FULL_ARRIVAL=1` 验收通过（`DearPing native flow: passed`）；已重启隔离测试版应用（PID 25226，`DEARPING_DISPLAY_SHAPE=auto`）。
- **另一端待同步事项（Windows）**：未修改 `windows/` 目录；`PlatformAdapter::set_preferred_popup_shape` 已有默认空实现，`AppPreferences.popup_display_shape` 带 `#[serde(default)]` 且设置项仅在 `data-platform="macos"` 显示，Windows 端后续直接重建 `shared` 即可零改动兼容并同步获得 A 方案标题行与统一预览文案。

## 2026-12-04 移除设置顶部形态手动选项与修复菜单栏二次点击隐藏

- **范围**：`shared` / `macos` / `docs`（`windows/` 严格只读未改）。
- **核心改动**：
  1. **移除「顶部形态」手动选项**：按用户要求移除设置页「顶部形态」下拉与 `popup_display_shape` 偏好字段（保留 `macos/src-tauri/src/native.m` 的 `PopupShapeForFrames` 全自动 `NSScreen` 普通 / 刘海 / 悬浮胶囊识别，及测试环境变量 `DEARPING_DISPLAY_SHAPE`）。
  2. **修复菜单栏图标二次点击不隐藏**：主小窗显示时点击菜单栏图标，AppKit 在 `MouseDown` 阶段会先令主小窗失焦触发 `WindowEvent::Focused(false)` 并抢先 `hide()`，随后的 `MouseUp` 看到 `is_visible() == false` 反而立即重新打开窗口。现采用双层协同修复：① `macos/src-tauri/src/native.m` 扩展 `TrayItemScreenFrame` 覆盖完整 `statusWindow.frame`，左键点菜单栏图标时记录 `LastTrayLeftDownTime` 并通过 `PlatformAdapter::is_tray_click_active()` 通知失焦逻辑暂不抢先隐藏（右键与切应用 `Cmd+Tab` 不受影响）；② `shared/tauri-core/src/lib.rs` 新增 `PopoverTrayToggle` 状态机协调 `Focused(false)` 与 `TrayIconEvent::Click` 的 `Down/Up` 完整手势，兼顾快轻点与慢长按且无二次打开冷却延迟。
- **关键文件**：`UI设计规范.md`、`shared/ui/src/{types.ts,api.ts,i18n/index.ts}`、`shared/ui/src/components/SettingsModal.tsx`、`shared/core/src/{domain.rs,platform.rs,service/devices_tests.rs}`、`shared/tauri-core/src/{commands.rs,lib.rs}`、`macos/src-tauri/src/{native.m,platform.rs}`、`shared/ui/tests/i18n-history.test.mjs`。
- **验证**：`tsc --noUnusedLocals --noUnusedParameters` 0 错、`vite build` 通过、UI 单测 **144/144**、Rust 单测（`dearping-core` 119 + `dearping-tauri-core` 17 含 `tray_click_hides_visible_or_blur_hidden_popover_without_reopening` + `dearping-macos` 8）全部通过；Clang `-Wall -Wextra -Werror` 编译 `native-smoke --geometry-only` 通过；`cargo build` 零告警；已重启测试版应用（PID 25778）。
- **另一端待同步事项（Windows）**：未修改 `windows/` 目录；`PlatformAdapter::is_tray_click_active` 具备默认返回 `false` 的向后兼容实现，`PopoverTrayToggle` 状态机在 Windows 重建 `shared/tauri-core` 时自动生效，亦一并消除 Windows 托盘二次点击闪开竞态。

## 2026-12-04 全软件 21 项 UI 审查问题全量修复与主小窗动效审查

- **范围**：`shared` / `macos` / `docs`（`windows/` 严格只读，未改动任何 Windows 文件）。
- **核心改动（全量修复 21 项 UI 审查问题）**：
  1. **布局与溢流防裁切**：`CreateView.tsx` 引入可滚动 `.dp-create-body`（纳入 `useScrollFades` 监测）与固定 `.dp-create-footer`，保护 `.dp-time-section` 最小高度，编辑模式隐藏「最近发送」；单条每日时间槽折叠禁用 `⊖` 按钮实现满宽右齐且兼容滚动对齐检测；`PeopleView.tsx` 英文/长文好友请求改为「头像+信息 / 右对齐操作」双行卡片；`SettingsModal.tsx` 静态说明行改为 `.dp-setting-row-note` 自适应多行高度；`.dp-settings-toast` 改为 `min-height` 防英文两行裁切；`.dp-empty-state` 居中并限宽 `240px` + `text-wrap: balance` 消除中文孤字与悬尾开引号。
  2. **对比度、禁用态与毛玻璃修正**：新增 `--danger-fill` / `--danger-hover` / `--text-on-danger`（浅 5.40:1 / 深 5.15:1）、提升 `--text-muted` 与 `--island-text-muted` 至 ≥ 4.5:1；新增 `--bg-card-hover` 与 `--ring-cutout` 修复毛玻璃悬停透明与头像/红点描边丢失；主/更新按钮禁用态改用 `--text-muted` 与可点次按钮明确区分，全站 8 类控件补齐 `:disabled` 样式与 `:not(:disabled)` 悬停/按压守卫；`.dp-ios-switch.on .dp-ios-switch-thumb` 改用 `background-color` 彻底修复 Windows 与网页预览开关开启态滑块变胖问题；虚线添加按钮提亮底色至 8%。
  3. **浮层菜单、键盘无障碍与表单细节**：`RemindersView.tsx` 与 `HistoryView.tsx` 卡片 `···` 菜单迁入 `<OverlayPortal>` 自动上下翻转，修复外点关闭与滚动裁切，移除 `.has-open-menu` 撑底 hack，并补齐 `-webkit-backdrop-filter`；`SelectDropdown`、卡片菜单、`ConfirmSheet`、`TimeCardInput`、`DateCardInput` 补齐方向键导航、焦点环防裁切（`outline-offset: -2px`）、对话框 `aria-modal` / 焦点陷阱与关闭焦点恢复，且打开时间/日期浮层不再透出下层 `.focused` 光环、统一日历标题分割线。
  4. **状态一致性、文案与原生置顶**：`ToastBanner` 支持 `variant: "error"` 红色错误态且不再显示绿色对勾，统一改用 `<Collapse>`；`PeopleView` 切 Tab 保留昵称未保存提醒并支持远端昵称同步；`AvatarEditor` 未改动时禁用「完成」；`CreateView` 发送后 1.6s 完成态按类型锁定并在输入/切换时立即清除；`SettingsModal` 加密通道端口改字符串编辑可自由清空校验、`i18n` 与 `ContactEditor` 清理旧「配对口令 / DPF-」术语、清理 `showFeedback` 定时器竞态；`MyDevicesView` 补齐分隔线、右齐补偿、本机标签防折行、状态点映射与按钮统一左齐；`PopupCard` 向上翻转稍后菜单应用 `.flip-up` 并为发件人加 `title`；`UpdateActionButton` 扩宽至 `96px` 并同步令牌；`PlatformAdapter::set_popover_pinned_raw` 同步至 `macos/src-tauri/src/native.m`（`MainPopoverPinned`），解决切窗口复制好友码时外点误隐藏主小窗；同步更新 `UI设计规范.md`（变更记录 58）并清理 10 个废弃 CSS 类。
  5. **主小窗动效专项审查**：完成主小窗（`native.m` 显隐生命周期、`PopoverApp` 路由导航、全部控件与无障碍/后台绘制）11 项可落地动效优化排查并输出分级报告待用户决策。
- **关键文件**：`UI设计规范.md`、`shared/ui/src/{types.ts,styles.css,i18n/index.ts,utils/useScrollFades.ts}`、`shared/ui/src/components/{CreateView,RemindersView,HistoryView,SelectDropdown,ConfirmSheet,TimeCardInput,DateCardInput,PeopleView,ToastBanner,AvatarEditor,ContactEditor,SettingsModal,MyDevicesView,UpdateActionButton,PopupCard}.tsx`、`shared/core/src/platform.rs`、`shared/tauri-core/src/commands.rs`、`macos/src-tauri/src/{native.m,platform.rs}`、`macos/tools/{native-smoke.m,verify-ui.swift}`。
- **验证**：`tsc --noUnusedLocals --noUnusedParameters` 0 错、`vite build`（`index-B93IT9in.js` / `index-BlDicBy0.css`）通过、UI 单测 **144/144**、Rust 单测（`dearping-core` 119 + `dearping-tauri-core` 17 + `dearping-macos` 8）全部通过；Clang `-Wall -Wextra -Werror` `native-smoke --geometry-only`（含 `dp_set_popover_pinned` 外点防隐藏断言）通过；WKWebView `verify-ui` 三组套件 **29/29**（`review` 5 + `post-audit` 5 + `release-edges` 19）零错误通过；24 屏 WKWebView 截图逐屏人工复核通过；原生到达流烟测 `DearPing native flow: passed`；已重启隔离调试应用（PID 40481）。
- **另一端待同步事项（Windows）**：未修改 `windows/` 目录；`PlatformAdapter::set_popover_pinned_raw` 具备默认空实现（向后兼容），Windows 端重建 `shared/ui` 与 `shared/tauri-core` 后即可自动获得全部前端 UI / 对比度 / 开关滑块 / 菜单 Portal 修复（Windows 主窗外点隐藏由 Tauri `Focused(false)` 走 `SharedAppState.popover_pinned` 控制，无需额外原生适配）。

## 2026-12-04 主窗口 10 项界面动画与手感全量升级

- **范围**：`shared` / `macos` / `docs`（`windows/` 严格只读，未改动任何 Windows 文件）。
- **核心改动**：
  1. **macOS 原生毛玻璃窗纯淡入淡出与后台停帧（#1、#9a）**：`PlatformAdapter` 新增默认向后兼容方法 `show_popover_window_raw`、`hide_popover_window_raw`、`is_popover_visible_raw`、`set_popover_visibility_handler`；`macos/src-tauri/src/native.m` 通过 `NSAnimationContext` + `QuartzCore`（`build.rs` 显式链接）驱动 `MainPopoverWindow` 整窗纯淡入淡出（按用户实机反馈去掉内容 4px 位移，收敛为开 `130ms` ease-out / 关 `100ms` ease-in、`MainPopoverAnimGen` 支持淡出中途无缝反转、遵循 `accessibilityDisplayShouldReduceMotion`），并去掉 macOS 冷启动空放的 `dp-popover-appear`；`shared/tauri-core/src/lib.rs` 统一经 `show_main_popover / hide_main_popover / is_main_popover_visible` 广播 `dearping://popover-visibility`，主窗隐藏时前端立即暂停 `PeopleView` / `AvatarEditor` 中的 60fps `AvatarFigure` 与 `SvgCompanionFigure`。
  2. **方向化路由/Tab/顶栏切换与消除叠加动画（#2、#8）**：`PopoverApp.tsx` 按 `push / pop` 方向提供单层 `.dp-route-stage`（`±8px`）入场，移除全部子页重复的 `.dp-view-enter` / 静态 `.dp-panel-fade`；顶栏返回/右栏/标题对称 `150ms` 淡入，提醒计数徽标仅在数量变化时弹跳；`RemindersView` 与 `PeopleView` 切 Tab 随分段滑块方向做水平 `±6px` 轻淡入；`CreateView` 仅对新增时间槽播放 `.dp-item-pop` + `<Collapse>` 展开并按提交序号刷新底栏状态条。
  3. **零重渲染池化滚轮与单段 FLIP 删除（#3、#4）**：`WheelPicker.tsx` 改用 7 槽位 DOM ref 池化直写 `translate3d` / 纵深 `scale` / `opacity`（动画期零 React 重渲染），结合触控板尾速缩短吸附等待（`55ms`）与连续临界阻尼解析弹簧；`motion.ts` 的 `useFlip` 在离开首帧（`data-flip-leaving="true"`）即按原位脱离文档流，消除 160ms 空洞停顿让下方卡片立即同步平滑上滑；`MyDevicesView` 修正 FLIP trigger 并改用伪元素分割线避免删除留残线。
  4. **头像去黑闪、可逆折叠、渐变插值、开关零延迟乐观切换与微交互/无障碍修正（#5、#6、#7、#8、#9b、#10）**：`AvatarFigure.tsx` 增加模块级图集缓存、底层常驻静态图并在 `useLayoutEffect` 同步绘制首帧彻底消除切换黑闪，取消本地打包静态头像全局冗余淡入；`styles.css` 通过 CSS `@property` 对主按钮与更新按钮双色标实现禁用↔可用↔悬停平滑渐变，并将更新对勾改为单一曲线过冲；`Collapse.tsx` 升级为可逆 CSS `grid-template-rows + opacity` 过渡并补全 `CreateView` / `SettingsModal` 挂载 `animateIn` 守卫；`SettingsModal.tsx` 为偏好与自启开关加入按字段令牌隔离的 0ms 乐观更新（失败自动回滚），彻底消除关闭开关松手等待磁盘落盘期间滑块先向右回弹再左滑的卡顿感，同步开关开启态按压 `width/transform` 时长并支持整行点击联动；`DateCardInput` 固定 6 行最小高度（`202px`）防切月跳高并加水平翻月淡入；`SelectDropdown` 遮罩关闭立设 `pointer-events: none` 不吞点击并补菜单方向微移；移除 `.dp-sheet` 冗余内层模糊、`SegmentedPill` 仅在 `value` 变更时启用滑块过渡；`prefers-reduced-motion` 下 `usePresence` / `usePresenceList` 退出延时降为 `0`、时间槽滚动改 `auto`、更新加载图标切换为温和透明呼吸脉冲；同步更新 `UI设计规范.md`（变更记录 59–60）。
- **关键文件**：`UI设计规范.md`、`shared/core/src/platform.rs`、`shared/tauri-core/src/{lib.rs,commands.rs}`、`macos/src-tauri/{build.rs,src/native.m,src/platform.rs}`、`macos/tools/native-smoke.m`、`shared/ui/src/{api.ts,PopoverApp.tsx,styles.css,utils/motion.ts}`、`shared/ui/src/components/{Collapse,WheelPicker,AvatarFigure,SegmentedPill,CreateView,RemindersView,HistoryView,SelectDropdown,DateCardInput,PeopleView,AvatarEditor,ContactEditor,SettingsModal,MyDevicesView}.tsx`。
- **验证**：`tsc --noUnusedLocals --noUnusedParameters` 0 错、`vite build`（`index-BbnjpCVU.js` / `index-DBLQh6dE.css`）通过、UI 单测 **144/144**、Rust 单测 **144/144**（`dearping-core` 119 + `dearping-tauri-core` 17 + `dearping-macos` 8）与 `cargo build` 零告警；Clang `-Wall -Wextra -Werror` `native-smoke` 通过几何检查及真实 AppKit 主小窗动画/置顶/淡出中断反转/可见性回调断言（`fadeOutInterruptPreserved=1 visibilityEvents=4`）；WKWebView `verify-ui` 三组套件 **29/29** 零错误通过、实屏截图抽检通过；原生到达流烟测 `DearPing native flow: passed`；已重启调试版应用（PID 42064）。
- **另一端待同步事项（Windows）**：未修改 `windows/` 目录；`PlatformAdapter` 新增的 4 个弹窗显隐/可见性方法均带默认向后兼容实现，Windows 端沿用既有 `win.show()/hide()` 并同步收到 `dearping://popover-visibility` 后台停帧事件，重建 `shared/ui` 与 `shared/tauri-core` 后即可零改动获得全部前端动效与无障碍升级。

## 2026-12-04 彻底修复开关（尤其关闭方向）手感卡顿与主线程阻塞

- **范围**：`shared` / `docs`（`windows/` 严格只读，未改动任何 Windows 文件）。
- **根因定位与核心改动**：
  1. **前端 CSS 跨线程相移与左右不对称修复（`shared/ui/src/styles.css`）**：原 `.dp-ios-switch-thumb` 同时动画 `transform`（CoreAnimation GPU 线程）与 `width`（WebKit 主线程），在关闭（`ON → OFF`）按压期间产生右缘微抖、快点松手 `transform` 中断回跳（`+0.10px`）以及释放首帧右缘 `-5.32px` 双倍叠冲（对比开启态 `+2.39px`）。现改为在 `contain: layout style` 的 `52×24` 固定轨道内用对称 `left`/`right` 定位驱动（切换 `280ms spring`、按压 `120ms ease-out`、滑块颜色 `220ms ease`），实测 WKWebView 逐帧轨迹实现开/关双方向完全镜像（`80ms` 按压 `dL/dR` 严格对称 `3.22/4.25` vs `3.23/4.25`，`30ms` 快点零回跳，右缘按压全程 `52.00px` 零漂移）。
  2. **后端偏好/自启写入脱离主 UI 线程与副作用按字段门控去重（`shared/tauri-core/src/{commands.rs,lib.rs}`）**：将 `patch_preferences`、`update_preferences`、`set_autostart_enabled` 改为 `pub async fn` 并通过 `tokio::task::spawn_blocking` 执行磁盘序列化与 `F_FULLFSYNC` 落盘，避免每次拨动开关阻塞 macOS AppKit 主线程；`apply_preference_side_effects` 改为仅在 `theme_mode` / `language|dnd_enabled` / `hide_popup_when_screen_sharing` 实际变化时才通过 `run_on_main_thread` 读取最新状态并执行对应原生副作用；`SharedAppState` 新增 `applied_tray_prefs` 去重锁，消除切勿扰/语言时重复重建 `NSMenu` 的开销。
  3. **规范同步**：更新 `UI设计规范.md` §10.2 / §10.3 及变更记录（61）。
- **关键文件**：`shared/ui/src/styles.css`、`shared/tauri-core/src/{commands.rs,lib.rs}`、`UI设计规范.md`。
- **验证**：`tsc --noUnusedLocals --noUnusedParameters` 0 错、`vite build`（`index-DR7GQyHN.js` / `index-DuJTXQtu.css`）通过、UI 单测 **144/144**、Rust 单测 **144/144**（`dearping-core` 119 + `dearping-tauri-core` 17 + `dearping-macos` 8）与 `cargo build` 零告警；WKWebView 逐帧轨迹验证（`ON→OFF` / `OFF→ON` 80ms、30ms 及整行点击）零回跳且双方向镜像；WKWebView `verify-ui` 三组套件 **29/29** 零错误通过且实图复核清晰；真实 macOS 原生 `DEARPING_AUDIT_DND=1` 验收通过（`DearPing native flow: passed`）；`windows/` 零改动；已启动最新调试版应用（PID 44990）。
- **另一端待同步事项（Windows）**：未修改 `windows/` 目录；上述 CSS 与 `shared/tauri-core` 异步落盘/副作用门控改造完全跨平台兼容，Windows 端重建 `shared` 即可零改动受益。

## 2026-12-04 · macOS Apple Silicon 1.1.0 发行

- **清理与构建（shared / macos）**　删除 Vite 缓存、Finder 元数据及重复的独立 Cargo 构建缓存。`macos/tools/package.mjs` 在临时目录生成安装背景 HTML 和测量数据，并以锁定依赖构建。干净目录按锁文件重装的前端产物与工作区一致。
- **交互与文案（shared）**　修复中文候选键误发送或误保存、慢速提交吞掉新草稿、旧历史占位混入英文、内置预览消息无法随语言切换。实际用户消息保持原文。关键入口为 `CreateView.tsx`、`MyDevicesView.tsx`、`PopupCard.tsx` 和 `i18n/index.ts`。
- **存储与通知（shared）**　私密状态文件收紧权限，独立临时文件原子替换。修复删除正在显示的提醒后还会留在屏上、保存失败提前撤下通知，以及 MQTT 重连将纯本机提醒收回。隐私轮询改为只读取所需字段。更新检查只选同一标签下可用的平台安装包，Mac 单独查找最高稳定匹配版本。关键入口为 `storage.rs`、`service.rs`、`platform.rs` 和 `updater.rs`。
- **原生与显示器（macos / shared）**　菜单栏主窗跟随托盘锚点，通知根据系统主显示器定位。扩展桌面、镜像、远端系统共享及本机录屏分别处理。镜像保留未读，解除最后一项隐藏条件后恢复。调试诊断先检查资料身份并取得实例锁。关键入口为 `macos/src-tauri/src/native.m`、`platform.rs` 与 `shared/tauri-core/src/lib.rs`。
- **安装窗口（macos / docs）**　660×280 安装背景只保留暖灰底、白色圆角拖放区和一枚蓝色箭头。Finder 提供真实应用图标和「应用程序」链接。移除品牌标题、架构徽标、中英提示和页脚，构建时检查背景正文字符数为零，并在挂载后复核背景摘要。设计源与验收在 `macos/packaging/installer-artwork.tsx`、`macos/tools/render-installer-review.mjs` 和《UI设计规范》§2.1.1。
- **状态文件边界（shared）**　拒绝把符号链接、断链或多重硬链接当作旧资料读取或保存。收紧 Unix 文件权限前校验内容和打开的文件身份。8 项存储回归连续运行 12 轮，96/96 通过。关键文件为 `shared/core/src/storage.rs`。
- **另一端待同步事项（Windows）**　Windows 安装包继续 1.0.0。Windows 原生目录与 v1.0.0 一致。84 个独立检查项覆盖视觉、动效、缺陷、覆盖升级、回退、WebView2、DWM、DPI、镜像与远程共享。[Windows 升级交接](WINDOWS_1.0.0_TO_1.1.0.md)
- **验收（docs）**　168 项 Rust 与 MQTT 测试、147 项前端用例均通过。10 项显示隐私场景、5 轮本地采集、三种顶部形态、1,200 轮 AppKit、300 轮 ASan/UBSan 以及三语界面实图均已复验。实际主副屏切换和真实第二台设备远程观看仍待设备复验。[macOS 发行验收](MACOS_TESTING.md)
- **发布复核（docs）**　[GitHub v1.1.0](https://github.com/NCFXZ/DearPing/releases/tag/v1.1.0) 已公开，源码提交为 `165cbe83851362cd54deedb0ed68ffc1db38a903`。匿名下载核对了 DMG、校验文件以及源码归档中全部 313 个文件的内容和模式。Mac 更新器从 1.0.0 找到 1.1.0 DMG，Mac 1.1.0 与 Windows 1.0.0 均显示已是最新版。GitHub 的 Latest 仍指向 Windows 1.0.0。
- **测试收尾**　12:06 UTC 确认临时亮屏进程已退出，测试前后的系统电源配置逐字节一致。本轮独立构建和前端复验用的临时副本已清理。

## 2026-12-04 · Windows 对齐 macOS 1.1.0（普通屏通知）

- **范围**：`windows` / `shared` / `docs`（`macos/` 只读，未改动）。依据 [Windows 升级交接](WINDOWS_1.0.0_TO_1.1.0.md)。
- **通知外形与动效（windows）**：Windows 适配器的 `popup_layout()` 固定返回 `PopupShape::Plain`，共享界面因此走与 Mac 相同的普通屏路径：紧凑态贴顶、悬停微鼓、点击展开、移出保留阅读、外点收回保留未读、稍后菜单、处理后原地换下一条及界面计时的收回。不使用刘海 / 胶囊，也不读取相机安全区。弹窗尺寸仍为 520×224，主窗仍为 366×482 原生框。
- **Win32 输入层（windows，新文件 `src/popup_native.rs`）**：对应 Mac 的 NSPanel 输入轮廓。弹窗常驻 `WS_EX_LAYERED`，按指针是否在可见外壳 / 菜单上切换 `WS_EX_TRANSPARENT`，透明画布把点击和拖动交还下层窗口。后台线程每 16ms 上报画布坐标的指针位置；弹窗可见期间安装 `WH_MOUSE_LL` 钩子计数每次按下，短于一个采样周期的点按（触控板轻点、合成输入）也能触发外点收回。钩子在隐藏时卸载。弹窗显隐改由适配器 `ShowWindow(SW_SHOWNOACTIVATE / SW_HIDE)` 完成，避免 tao 重写扩展样式。输入区域与 Mac 相同：贴顶外壳只裁底部圆角，凹形耳朵不可点。
- **镜像与隐私（windows）**：`popup_privacy_state()` 用 `QueryDisplayConfig` 报告复制 / 镜像拓扑（同一源驱动多个活动目标），镜像始终延后通知并保留未读；显示拓扑每 500ms 比对一次并通知宿主重新定位。修正 1.0.0 的误抑制：`SHQueryUserNotificationState` 在本机仅因 GPU 叠加层即返回 `QUNS_BUSY`，导致普通桌面上通知一直被延后。现在 `QUNS_BUSY` / `QUNS_RUNNING_D3D_FULL_SCREEN` 只在前台窗口（不含桌面 / 任务栏）铺满所在显示器时才算全屏；RDP 与演示模式不变。
- **共享宿主门控（shared，向后兼容）**：新增 `PopupLayout::uses_reference_motion()`（普通屏或带相机宽度）与 `tauri-core` 内部的 `uses_reference_popup()`（macOS 或上述布局）。输入区域上报、原地换条命令、退出前等待通知收回及收回兜底时长改用该判定；macOS 行为不变，其余仅 macOS 的分支（托盘菜单、材质、预热、初始捕获排除）未动。
- **版本（windows）**：`tauri.conf.json`、`Cargo.toml` 与 `Cargo.lock` 的 Windows 应用条目升到 1.1.0；`com.dearping.app`、产品名、安装范围和数据路径保持不变。`windows/tools/test-installed.ps1` 默认版本改为 1.1.0。新增 windows-sys 特性 `Win32_Devices_Display`、`Win32_Graphics_Gdi`、`Win32_UI_HiDpi`、`Win32_UI_Input_KeyboardAndMouse`、`Win32_System_LibraryLoader`，无新第三方依赖。
- **关键文件**：`windows/src-tauri/src/{popup_native.rs,platform_windows.rs,main.rs}`、`windows/src-tauri/{Cargo.toml,Cargo.lock,tauri.conf.json}`、`shared/core/src/platform.rs`、`shared/tauri-core/src/{lib.rs,commands.rs}`、`windows/README.md`。
- **验证**（Windows 11 Pro 10.0.26300 x64，WebView2 158.0.4370.45，Rust 1.100.1 MSVC，Node 24.23.0，基于提交 `9dac3d2` 的未提交工作树）：
  - Rust 166/166：`dearping-core` 127 + MQTT 回环 14 + `dearping-tauri-core` 17 + `dearping-windows` 8。前端 147/147，`npm audit` 0 漏洞。`cargo clippy --all-targets` 仅 1 条警告，位于未改动的 1.0.0 注册表读取代码（Rust 1.100 新增的 `chunks_exact_to_as_chunks`）。
  - NSIS：`windows/src-tauri/target/release/bundle/nsis/DearPing_1.1.0_x64-setup.exe`，10,482,007 字节，SHA-256 `A24FFFE3D0E187EFF5FA6BC345F52016A666390FE5FB01DB6529E1EAB5C2EA07`，未签名（已被下一条的重建包取代）。`DearPing.exe` 版本资源 1.1.0，SHA-256（含 NSIS 标记）`CC4217AC5333DCA062EFD125E52B77F68BC862C0219619A457543A834027A6CB`。
  - 隔离资料（`APPDATA` / `LOCALAPPDATA` / `WEBVIEW2_USER_DATA_FOLDER` 均指向临时目录）实机：调试版逐项截图确认紧凑态贴顶居中、悬停、点击展开、稍后菜单、两次外点（先关菜单再收回且保留「新消息」）、知道啦后贴顶收回并隐藏窗口、两条连发显示「2 条新消息」及「还有 1 条」并原地换条、稍后 10 分钟收回；指针在透明画布时 `WS_EX_TRANSPARENT` 开启、在外壳上关闭。发行版直接运行 30 秒存活（约 39MB，响应正常），同资料第二实例以 0 退出。
- **未执行 / 待办**：
  - 未运行 `windows/tools/test-installed.ps1`：本机登记的 DearPing 是 `release-artifacts/native-acceptance/install-test` 下的 1.0.0，且真实资料在其安装后仍有写入，该脚本会在同一位置覆盖安装并两次卸载。需确认后再跑，或换一台测试机；1.0.0→1.1.0 带数据覆盖升级同样待做。
  - 硬件与场景：C14–C18（扩展、改主屏、镜像、RDP / 会议共享、捕获可见性）、独占全屏游戏与视频、Win+D、锁屏 / 睡眠唤醒、不同 DPI 与负坐标多屏、两台物理设备互通。
  - 共享 `title` 提示：紧凑态发件人名截断时悬停会出现 WebView2 原生提示框，展开后可能短暂停留在卡片上（Mac 非激活面板通常不显示）。属共享界面行为，未改。
  - 未提交、未发布；GitHub Latest 仍为 Windows 1.0.0。
- **另一端待同步事项（macOS）**：无需改动。共享判定对 macOS 恒为真，Mac 重建即可，行为与 1.1.0 一致。

## 2026-12-04 · Windows 托盘对齐 macOS 菜单栏（双心图标、勿扰着色、右键菜单）

- **范围**：`windows` / `shared` / `docs`（`macos/` 只读，未改动）。
- **托盘图标（windows，新文件 `src/tray_artwork.rs`）**：复制 Mac 的三张菜单栏模板遮罩为 `windows/src-tauri/icons/tray-{template,back-template,front-template}.png`，按系统小图标尺寸（`SM_CXSMICON` @ 系统 DPI，最大 36px）面积平均缩放后着色。双心颜色跟随任务栏 `SystemUsesLightTheme`：浅色任务栏为黑、深色为白；勿扰开启时后心保持该色，前心使用共享 `styles.css` 中 `--dnd` 令牌（浅 `:root`、深 `:root[data-theme="dark"]`），与 Mac 前心着色一致。后台线程以 `RegNotifyChangeKeyValue` 监听任务栏深浅变化并重绘，不轮询。
- **右键菜单（shared）**：`tray_menu_entries` / `build_tray_menu` / 菜单事件 / 偏好变更后的托盘重建改用 `uses_menu_bar_tray_menu`（macOS 与 Windows），Windows 右键菜单与 Mac 相同：「开启 / 关闭勿扰」「设置」、分隔线、「退出」，三语文案沿用 Mac。原「打开心念面板 / 预览顶部提醒弹窗 / 退出心念」仅保留给其他平台。左键仍为开关主窗。
- **共享契约（shared，向后兼容）**：`PlatformAdapter` 新增默认空实现的 `tray_artwork(dnd) -> Option<TrayArtwork>` 与 `set_tray_artwork_change_handler`；宿主在建托盘、勿扰 / 语言变化和适配器通知时调用 `refresh_tray_artwork`。macOS 返回 `None`，继续使用原生模板图与前心叠层。
- **关键文件**：`windows/src-tauri/src/{tray_artwork.rs,platform_windows.rs,main.rs}`、`windows/src-tauri/icons/tray-*.png`、`shared/core/src/platform.rs`、`shared/tauri-core/src/lib.rs`、`windows/README.md`。
- **验证**：Rust 169/169（`dearping-core` 127 + MQTT 14 + `dearping-tauri-core` 17 + `dearping-windows` 11，新增前心着色像素、令牌解析和缩放覆盖率测试）；clippy 仍仅 1 条未改动代码的既有警告。隔离资料实机（浅色任务栏，175%）：关勿扰为黑色双心；以勿扰开启启动为黑后心 + `#5856d6` 前心；在设置里关 / 开勿扰，托盘图标即时切换。右键菜单由单测覆盖（桌面控制工具无法在任务栏右键），实机点按待用户确认；深色任务栏仅单测覆盖。
- **安装包（重建）**：`windows/src-tauri/target/release/bundle/nsis/DearPing_1.1.0_x64-setup.exe`，10,511,820 字节，SHA-256 `D777D6FECF59404014D981861AF6596BDE6CD88A9D21B88560EB198D39F4D690`，未签名；`DearPing.exe` 版本 1.1.0，SHA-256（含 NSIS 标记）`7F75C79175614598FE578A3B903A4AFC6D9E4983BFF8A506680CE217E50A4362`（已被下一条的重建包取代）。
- **测试中发现**：主窗被缩成 158×26 的细条，已在下一条修复。
- **另一端待同步事项（macOS）**：无需改动；新钩子对 macOS 为空实现，菜单判定对 macOS 不变。可选：将 Mac 的菜单栏遮罩迁至 `shared/` 与 Windows 共用一份资源。

## 2026-12-04 · Windows 主窗最小化后变成细条（修复）

- **范围**：`windows` / `shared` / `docs`（`macos/` 只读，未改动）。
- **现象与原因**：主窗没有任务栏按钮，被「显示桌面 / 全部最小化 / 系统菜单最小化」后，Windows 把它画成桌面左下角 158×26 的最小化标题条。1.0.0 的失焦收起在最小化途中隐藏窗口，tao 重写窗口样式时去掉了 `WS_MINIMIZE`，窗口以这个 158×26 的框退出最小化；下次从托盘打开只移动位置、不恢复尺寸，于是显示成细条。若窗口仍处于最小化，从托盘「隐藏的图标」浮层里还原（`SW_RESTORE`）时，焦点会被浮层立即抢回，主窗随失焦又被收起，看起来像点了没反应。
- **修复（shared，`tauri-core/src/lib.rs`）**：主窗收到 `Resized` 且已最小化、仍可见时直接收起，桌面上不再留下标题条。显示前的 `restore_popover_frame`：仍最小化就先经 tao 隐藏，再 `unminimize()`；窗口已非最小化时这一步只清掉 tao 缓存的「已最小化」标记（不调用 Win32），否则 `set_focus` 会被跳过、主窗打开却拿不到焦点。尺寸与配置（380×490）相差超过 1 逻辑点就恢复配置尺寸。`is_main_popover_visible` 不再把最小化窗口算作可见，托盘点击会打开它而不是收起。
- **修复（windows，`platform_windows.rs`）**：实现 `position_popover_window_raw`（仍返回 false，定位交给共享宿主）。窗口隐藏且仍最小化时，按 `GetWindowPlacement` 的常规框清除 `WS_MINIMIZE` 并 `SetWindowPos(SWP_NOACTIVATE)`，下次打开与普通打开同为 `SW_SHOW`，不经还原动画，不会被浮层抢回焦点。可见的最小化窗口交给共享宿主经 tao 隐藏，避免 tao 的可见标记与实际状态不一致而让 `show()` 变成空操作。`tauri.conf.json` 主窗加 `"minimizable": false, "maximizable": false`，去掉 `WS_MINIMIZEBOX` / `WS_MAXIMIZEBOX`。
- **关键文件**：`shared/tauri-core/src/lib.rs`、`windows/src-tauri/src/platform_windows.rs`、`windows/src-tauri/tauri.conf.json`。共享契约无变化。
- **验证**：Rust 170/170（新增尺寸漂移判定测试），clippy 仍仅 1 条未改动代码的既有警告。隔离资料实机（托盘图标位于「隐藏的图标」浮层，175%）逐帧追踪窗口状态与前台窗口：
  - 打开后 `ShowWindow(SW_MINIMIZE)`：立即隐藏，桌面无标题条；托盘打开为 380×490，主窗取得前台。
  - 打开后 `WM_SYSCOMMAND SC_MINIMIZE`（tao 记为已最小化）：隐藏且保持最小化；托盘打开经适配器退出最小化，380×490，主窗取得前台。
  - 修复后的版本里，再点托盘收起、点桌面空白处收起均正常。
  - 修复前的对照：最小化后托盘重开，主窗约 15–50ms 后被浮层抢回焦点并收起。
- **安装包（重建）**：`windows/src-tauri/target/release/bundle/nsis/DearPing_1.1.0_x64-setup.exe`，10,515,018 字节，SHA-256 `DAD9BA3FAE2B183CEC911F27D238444181283AB22AA0727FB358B6DB9E4ADE0C`，未签名；`DearPing.exe` SHA-256（含 NSIS 标记）`FDCAEFB1FC2E9D9DE335E515E022FE8469F62DA5DF658FF79DE88AB75F42801B`。
- **未验证**：真实 Win+D / Win+M 快捷键（桌面控制工具无系统快捷键权限，以上两种消息模拟其效果）；托盘图标固定在任务栏而非浮层时的同一流程；可见且被 tao 记为最小化的窗口在托盘打开时仍走 `SW_RESTORE`，在浮层里可能仍被抢回焦点（正常使用中失焦或 `Resized` 会先把它收起）。
- **另一端待同步事项（macOS）**：无需改动。macOS 由原生面板定位和显示，不经过 `restore_popover_frame`；新增的 `Resized` 收起只对已最小化的主窗生效，Mac 面板不会进入该状态。

## 2026-12-04 · 托盘图标放大、Windows 滚动渐隐、删除「我的昵称」、按备注显示对方、GIF 头像

- **范围**：`windows` / `shared` / `docs`（`macos/` 只读，未改动）。
- **托盘图标（windows，`tray_artwork.rs`）**：Mac 的 36px 遮罩四周有留白（双心实际约 30×25），直接缩到 16–32px 后显得偏小。现在先按双心内容外扩 1px 裁成正方形（36px 素材裁为 32px），再缩放着色，三张图层用同一裁切框保持对位。新增单测验证裁切框与覆盖列。
- **滚动渐隐（shared，`styles.css` / `PopoverApp.tsx`）**：`useScrollFades` 与 `[data-scroll-fade]` 连续 mask 不再限定 macOS，Windows 的设置、编辑、列表、时间容器同样上下 24px 渐隐，通知长文 16px。旧的 `fade-top/bottom/both` 离散遮罩只在连续 mask 未挂载时兜底。
- **我的形象（shared，`PeopleView.tsx` / `PopoverApp.tsx` / `i18n`）**：删除「我的昵称」输入框和底部保存栏，页面只剩预览卡和形象入口，因此离开页面不再有未保存的资料（原先切到「伴侣与亲友」再返回会找不到保存按钮）。预览标题固定为「来自 自己」。删除 `myNicknameLabel` / `myNicknamePlaceholder` / `saveProfile` 三语文案。形象编辑页的放弃修改确认保持不变。
- **按备注显示对方（shared，`core/src/service.rs`）**：收到的即时消息、对方的定时提醒、离线补发、弹窗「来自 X」、历史记录，以及对方点「知道啦 / 稍后」的回执，都改用我给该联系人的备注（`Contact.name`）；只有找不到联系人时才用对方上报的名字。修改备注后，已存的收到提醒和消息同步改名。自己给自己的提醒和预览弹窗显示「来自 自己」（`PopupCard.tsx` 按 `origin_contact_id === "self"` 判断）。线上格式不变，对方仍会收到我的 `display_name`（旧值，默认「我」）。
- **GIF 头像（shared）**：
  - 界面（`customAvatar.ts` / `AvatarEditor.tsx` / `i18n`）：上传接受 GIF，读取 GIF 头部尺寸后按原文件保存（不经 canvas，保留动画），上限 393,198 字节，保证 data URL 不超过现有 512KB 同步上限；超过时提示「GIF 动图不能超过 380KB」。头像框用 `object-fit: cover` 显示中心区域。
  - 核心（`validation.rs` / `sync/mod.rs` / `service.rs` / `contact_requests.rs`）：`valid_custom_avatar` 接受 `data:image/gif;base64,`。旧版对端校验失败会丢弃整条状态快照 / 即时消息 / 好友请求，所以 GIF 放在新的可选字段 `sender_animated_avatar_url`（`WireStateSnapshot`、`WireLiveEvent::InstantPing` / `ProfileUpdated`、好友请求元数据），原 `sender_custom_avatar_url` 此时为空；新版收到后合并回 `custom_avatar_url`。旧版对端会显示该用户的预设形象，消息照常送达。
- **测试调整**：`snooze_wire_preserves_the_actual_choice_and_receipt_titles_support_old_peers` 的回执标题预期从线上名「Peer」改为本地备注「TA」。
- **关键文件**：`windows/src-tauri/src/tray_artwork.rs`；`shared/ui/src/{styles.css,PopoverApp.tsx,components/PeopleView.tsx,components/PopupCard.tsx,components/AvatarEditor.tsx,avatar/customAvatar.ts,i18n/index.ts}`、`shared/ui/tests/custom-avatar.test.mjs`；`shared/core/src/{service.rs,validation.rs,sync/mod.rs,service/contact_requests.rs}` 及测试；`UI设计规范.md`（变更记录 64）。
- **验证**：Rust 173/173（`dearping-core` 129 + MQTT 回环 14 + `dearping-tauri-core` 18 + `dearping-windows` 12；新增 GIF 线上拆分 / 合并、备注显示与改名同步断言），前端 148/148，`tsc --noEmit` 通过。Windows crate clippy 仍只有 1 条未改动代码的既有警告。安装包（重建）：`windows/src-tauri/target/release/bundle/nsis/DearPing_1.1.0_x64-setup.exe`，10,519,751 字节，SHA-256 `ECE4077693312A1235981A300556ACD2BF9F5944BDD1879273F6EAB40588CA6E`，未签名；`DearPing.exe` SHA-256（含 NSIS 标记）`38B5C4B0DAD43E5D9504ECCB8CB37128D59A9755C8EC52C162A5EA79FBD624F0`（已被下一条的重建包取代）。
- **未验证**：按用户要求本轮不做桌面控制实机测试，界面改动（托盘图标观感、Windows 渐隐、「我的形象」页、GIF 上传与播放）没有截图验证，需要用户实机确认。两台设备之间的备注显示、GIF 传输和与旧版（Mac 1.1.0 / Windows 1.0.0）互通只有单测覆盖。
- **另一端待同步事项（macOS）**：
  - 重建即可获得上述共享改动（备注显示、GIF、渐隐 CSS 对 macOS 本来就开启，行为不变）。
  - GIF 头像需要双方都升级后才能看到动画；本人的其他设备若仍是旧版，会跳过含 GIF 的资料同步记录（其余记录正常）。
  - `macos/tools/verify-ui.swift` 第 268 行用超长 `display_name` 加预览弹窗检查发件人省略；预览现在固定显示「来自 自己」，该检查需改为用收到的消息或长备注触发。
- **后续可做**：好友请求里显示的仍是对方的 `display_name`（多数用户为默认「我」），删除昵称后可考虑在接受请求时直接填写备注（已在下一条完成）。

## 2026-12-04 · 同意好友请求时填写对方称呼

- **范围**：`shared` / `docs`（`macos/`、`windows/` 代码未改动，仅重建 Windows 安装包）。
- **背景**：删除「我的昵称」后，多数好友请求带的是默认名「我」，直接同意会生成一个叫「我」的联系人。
- **界面（shared/ui）**：「伴侣与亲友」里点请求卡片的「同意」，先弹出确认浮层「同意好友请求」，内含一行对方称呼输入框（预填对方名字并全选，最多 16 字，占位沿用「例如：老公 / 老婆 / 妈妈」）。称呼为空时「同意」禁用；Enter 确认、Esc / 点遮罩取消。同意后的提示显示填写的称呼。`ConfirmSheet` 新增可选 `tone="primary"`、`confirmDisabled` 和 `children`（有输入框时聚焦并全选它），默认仍是危险确认，现有调用不变。三语新增 `friends.acceptTitle` / `friends.acceptDesc`。通知弹窗里的「同意」仍直接接受，联系人沿用对方名字，之后可在对象详情里改。
- **核心与命令（shared，向后兼容）**：新增 `DearPingService::accept_contact_request_as(request_id, remark)`，原 `accept_contact_request` 等同于不带备注。备注去掉首尾空白、最多 40 字；为空则沿用对方名字。已有同一配对的联系人只在提供备注时改名，并同步已收到的提醒和消息。Tauri 命令 `accept_contact_request` 增加可选参数 `name`，旧前端不传时行为不变；`api.acceptContactRequest(id, name?)`、设备实验台映射与 `examples/device_lab.rs` 同步。
- **关键文件**：`shared/ui/src/components/{PeopleView.tsx,ConfirmSheet.tsx}`、`shared/ui/src/{api.ts,i18n/index.ts,dev/deviceLabApi.ts}`、`shared/core/src/service/contact_requests.rs`（及测试）、`shared/core/examples/device_lab.rs`、`shared/tauri-core/src/commands.rs`、`UI设计规范.md`（§9.13、变更记录 65）。
- **验证**：Rust 174/174（`dearping-core` 130 + MQTT 回环 14 + `dearping-tauri-core` 18 + `dearping-windows` 12；新增「带备注同意 / 空白备注沿用对方名字」测试），前端 148/148，`tsc --noEmit` 通过。安装包（重建）：`windows/src-tauri/target/release/bundle/nsis/DearPing_1.1.0_x64-setup.exe`，10,518,665 字节，SHA-256 `C40807B15759B905F46C4B53754C592F5C6D84F9C1E702D9835FB3D11558E089`，未签名；`DearPing.exe` SHA-256（含 NSIS 标记）`086D775533CF36E2B84F8AD7E637EBDB9B9CC47D6A9240B0FF560082ABF65166`。
- **未验证**：按用户要求不做桌面控制实机测试，浮层外观、聚焦全选和中文输入法下的 Enter 都没有截图验证；两台设备真实互加只有单测覆盖。
- **另一端待同步事项（macOS）**：重建即可，命令参数可选，Mac 前端与后端同源更新。

## 2026-12-04 · Windows A / B 双用户交互点测

- **范围**　Windows 本机验证。以两个独立资料目录运行 DearPing 1.1.0，A 为左侧浅色窗口，B 为右侧深色窗口，通过独立的本机 MQTT 中转同步。Windows 宿主来自 `windows/src-tauri/target/release/DearPing.exe`，中转复用 `shared/core/examples/support/mqtt_broker.rs`。
- **验证**　确认双方已配对，分别发送 A → B 和 B → A。两次均由收件人的原生普通屏灵动岛在桌面顶部弹出，点击紧凑态后可查看正文，点击「知道啦」后弹窗收起，发送方收到回执。
- **点测结束**　按用户要求关闭两个主窗和专用中转。测试资料保存在 `release-artifacts/ab-interaction-20261204-143111/`。

## 2026-12-04 · 恢复个人昵称、独立好友备注与一键同意

- **界面（shared）**　「我的形象」恢复旧版「我的昵称」输入框和「保存资料」底栏。切换页签或离开前可处理未保存的昵称草稿。「编辑对象」改用「备注名」，已配对联系人可清空备注。请求卡的「同意」直接添加好友并显示成功反馈，默认使用对方昵称，之后可在对象编辑页修改备注。三语界面及设计规范已同步。
- **核心（shared）**　好友请求使用本人昵称；消息、提醒、灵动岛和回执读取接收方备注，空备注时回退到对方昵称。已存的名称沿用为备注，后续可清空。新增存储字段支持旧资料，沿用现有好友同步消息格式。
- **关键文件**　`shared/ui/src/components/{PeopleView,ContactEditor}.tsx`、`shared/ui/src/PopoverApp.tsx`、`shared/ui/src/api.ts`、`shared/ui/src/i18n/index.ts`、`shared/core/src/{domain,service}.rs`、`shared/core/src/service/contact_requests.rs`、`UI设计规范.md` §9.13 与变更记录 66。
- **验证（shared / windows）**　前端 149 项、Rust 177 项通过。单窗口浏览器核对 6 张 418×534 截图及昵称保存、输入法 Enter、离开确认、一键同意、填入和清空备注。Windows 本地构建位于 `windows/src-tauri/target/release/DearPing.exe`。A、B 互动点测保持结束状态。
- **另一端待同步事项（macOS）**　重建共享前端和核心后验证原生主窗与灵动岛。

## 2026-12-04 · 名称显示与头像上传复核

- **名称显示（shared）**　核心回归验证收件方备注优先，清空备注后，消息弹窗和回执使用对方设置的昵称。好友请求携带发件人昵称，已有名称沿用为备注。
- **头像上传（shared/ui）**　7 项上传测试通过。使用单窗口浏览器从「编辑形象」实际上传并保存 PNG 和两帧 GIF，核对保存后的 GIF 与上传文件字节一致，资料预览实测播放两帧。
- **接收方灵动岛与时长（shared）**　从发送方头像页上传后，使用独立本机加密 MQTT 发送即时消息。接收方的紧凑态和展开态均实测播放 GIF 的红、蓝两帧，接收字节与上传文件一致。另用总时长 120 秒的样本验证上传、同步和接收端解码，两个 60 秒帧的时长均保留。头像上传校验尺寸、文件大小和解码结果，播放节奏与循环取自 GIF 原文件。

## 2026-12-04 · DearPing 1.1.1 整理与发布验收

- **整理（docs / windows）**　将根文档移至 `docs/`，保留协作入口和 Mac 旧构建路径。保存用于覆盖升级的旧安装包，清除测试浏览器缓存。Windows 与共享前端版本调到 1.1.1。
- **测试中修复（shared）**　去重设备同步中重复的 GIF 数据，修正异常时钟阻塞昵称同步，处理 Windows 并发原子写盘的瞬时争用，同步 DPF2 三语提示与预览版本。各项问题均有对应回归。
- **安装视觉和语言（windows / shared）**　安装器接入官方双心图标和自有页眉、侧栏。页眉和侧栏使用三倍密度的高清位图，并由 NSIS 等比显示，修复高 DPI 拉宽和模糊。简繁维护页及 Windows 开始菜单、安装登记和原生窗口使用「心念」，其他系统使用「DearPing」。
- **最终复测（windows）**　在 175% 缩放的简体中文沙盒保留首次安装、覆盖升级和同版本维护的逐页原图。安装、升级退出码均为 0。旧资料、原生 WebView2 通知回执、两条最小化路径、托盘恢复、单实例、快捷方式和卸载隔离验证通过。
- **发行记录**　[1.1.1 更新日志](CHANGELOG_1.1.1.md) · [验收报告](RELEASE_VALIDATION_1.1.1.md) · [macOS 1.1.1 交接](MACOS_1.1.1_HANDOFF.md)。

## 2026-12-04 · macOS 1.1.1 对齐与验收

- **宿主和打包（macos）**　Cargo 包、锁文件根包、Tauri 配置和安装清单同步至 1.1.1。`Info.plist` 和三套 `InfoPlist.strings` 使 Finder 和系统使用本地化显示名，`DearPing.app` 和 `com.dearping.app` 继续用于安装。真实通知面板采用共享宿主设置的本地化标题。打包从 `docs/` 读取许可正文，并在临时目录剥离文件提供程序附加的扩展属性后严格验签，将干净的 App 副本写入 DMG。
- **共享业务（shared / macos）**　在 Apple Silicon、macOS 27.2.1 上，前端 149 项、锁定的 Rust 181 项（含 15 项隔离 MQTT）及 Clippy 通过。近上限 GIF 用例在调试构建中超过原等待时限，延长该用例的分阶段等待后，全量与两次定向复跑通过。同一组锁定依赖的优化构建用时 0.74 秒。用 `v1.1.0` 源码编译的旧版核心与新版验证好友申请、双向消息和提醒、回执、离线补收，以及旧设备转发 15 条历史后新版补回完整 GIF。npm 在线审计 134 项，报告 0 条已知漏洞。OSV 查询 463 个 Rust 锁定依赖版本，唯一结果为 Chrono 维护状态的 INFO 公告。
- **界面（macos）**　WKWebView 完成 116 个界面场景、15 个通知形态场景和 12 个更新专项。按 418×534 主窗及 520×224 通知复核三语、深浅主题和减少动态效果。隔离 MQTT 验证了好友直接同意、备注优先与清空回到昵称、静态图和 GIF 上传、非法及超限 GIF 拒绝、重启与离线恢复、定时提醒、稍后重弹、回执和切回预设。紧凑态与展开态分别采到红蓝两帧。长昵称夹具使用真实好友消息，核对可见省略和完整辅助标签。
- **原生（macos）**　真实内置刘海屏回归菜单栏小窗、非抢焦点、点击穿透、勿扰、展开后移出保持阅读、外点保留未读、换条和稍后。普通屏、真实刘海及模拟胶囊通过原生流程与动效复核，分别采样 375、375、374 帧。普通屏前两次分别在稍后前的展开和悬停断言中断，验收增加有界等待和末帧诊断，复跑通过。录制测试应用自己的窗口采到 3 帧，原通知保持可见。注入镜像、远程观看和勿扰状态的 10 项交叉转换通过，解除最后一个限制后恢复同一条未读。128 条本机 IPC 通知均逐条确认。API 和原生退出分别在 0.587 秒和 0.600 秒完成收回并保留未读。通过独立进程验证简中、繁中、英语及法语环境的窗口标题和菜单栏提示，交叉使用不同的应用内语言。
- **候选回读与升级（macos）**　`DearPing_1.1.1_aarch64.dmg` 为 12,929,352 字节，SHA-256 为 `0b4f465bf8f28d61e2aaa176583ffbcfadfd1ba55037d546a38c689a76e0f161`。基线 `04b94adb62656c7e7c2795c20871973ac553d56b` 及构建时工作区文件摘要见 `release-artifacts/release-1.1.1/macos-package/build-provenance.json`。从只读 DMG 核对 Finder 拖放布局、签名、两份许可、图标、arm64 和最低 macOS 13。简体系统实测 Finder 显示「心念」，独立进程核对繁中及英文资源和法语回退。在临时「应用程序」目录由真实 1.1.0 DMG 覆盖升级，保留好友码、配对、2 条提醒、2 条消息、2 条回执与 5 条历史，重启复验及同资料重复实例排除通过。候选使用 ad-hoc 签名和 hardened runtime，Apple 公证状态为未公证。
- **与 Windows 1.1.1 对照（docs）**　`v1.1.1` 的 Windows 每日及单次提醒、即时消息、好友请求、昵称备注、GIF 和设备同步与 Mac 共用生产核心及界面。双端均可从托盘或菜单栏恢复主窗、启用勿扰并保留未读。Windows 支持应用内安装更新和通知捕获排除，Mac 通过发行页更新，依据显示器镜像和 Apple 远程观看信号控制通知。Mac 提供刘海和胶囊布局，Windows 使用普通屏布局。Windows 原生结果引用已发布版本的验收记录。[Windows 1.1.1 验收](RELEASE_VALIDATION_1.1.1.md)
- **实机待验**　Mac 与 Windows 双机公网收发、物理胶囊屏、多显示器镜像和第二台设备发起的 Apple 屏幕共享仍待实机验证。真实中文输入法及 macOS 13 真机也待复验。墙纸「显示桌面」的通知收回顿挫仍按既有问题记录。[屏幕兼容性](../macos/SCREEN_COMPATIBILITY.md) · [DP-MAC-001](../macos/KNOWN_ISSUES.md)

## 2026-12-04 · 灵动岛快捷回复、记录页回复与开机自启开关顺滑优化

- **范围**：`shared` / `macos` / `docs`（`windows/` 只读，未改动）。
- **灵动岛快捷回复（shared / macos）**：
  - 弹窗展开态操作区改为「稍后 10 分钟 ▾」「回复」「知道啦」三项同排（展开宽度调至 `448px`，macOS 弹窗画布高度调至 `520×308`）。点击「回复」后，顶行固定不动，灵动岛沿普通屏 / 刘海屏 / 胶囊屏既有弹簧曲线与光学模糊过渡向下方平滑延展，显示「回复 原消息」、单行输入框与发送按钮，支持中文输入法 `Enter` 发送与 `Esc` 逐层收起，并与稍后菜单互斥。
  - 收到回复消息时，弹窗眉标由「来自 xxx」自动替换为「回复 xxx」（`xxx` 为被回复的原消息，单行省略并在悬停提示展示完整内容，稍后提醒保留 `· 稍后提醒` 后缀）。核心协议新增可选字段 `reply_to_id` / `reply_to_message`（向后兼容旧版），`DearPingService::reply_popup` 原子完成原消息确认、回执与回复发送（支持给自己、好友及预览态，落盘失败自动回滚）。
  - macOS 原生面板新增 `dp_set_popup_focusable`（对应 `PlatformAdapter::set_popup_focusable` 默认空实现），仅在回复抽屉开启期间允许 `DearPingNotificationPanel` 成为键窗口并激活 `WKWebView` 接收键盘与中文输入法输入，退出回复或弹窗隐藏时仅在应用仍为活跃且主面板未打开时归还前一个前台应用焦点，常态通知继续严格非抢焦点。
- **记录页回复与发送页回复条（shared）**：「提醒与记录 › 记录」对收到的消息在 `...` 菜单中「删除记录」上方新增「回复」。点击后返回「发送」根页、自动选中发件人与「现在」模式、聚焦输入框，并显示可关闭的 `32px`「回复 原消息」上下文条，发送后携带 `reply_to_id` 与 `reply_to_message`。
- **开机自启开关顺滑度修复（macos / shared）**：移除 `macos/src-tauri/src/native.m` 中 `dp_autostart_supported` / `dp_autostart_enabled` / `dp_set_autostart` 的 `OnMain(...)` 主线程同步阻塞，改为在后台阻塞线程池配合 `@autoreleasepool` 执行 `SMAppService` XPC；前端 `SettingsModal.tsx` 接入 `createCoalescingToggleQueue` 合并连续切换并立即乐观切换开关，与「请勿打扰」等偏好开关保持一致的顺滑手感。
- **关键文件**：`shared/core/src/{domain.rs,platform.rs,service.rs,sync/mod.rs}`、`shared/tauri-core/src/{commands.rs,lib.rs}`、`shared/ui/src/{types.ts,api.ts,styles.css,PopoverApp.tsx,i18n/index.ts,dev/deviceLabApi.ts}`、`shared/ui/src/components/{Icons.tsx,PopupCard.tsx,HistoryView.tsx,RemindersView.tsx,CreateView.tsx,SettingsModal.tsx}`、`shared/ui/src/utils/{historyActions.ts,preferenceQueue.ts}`、`macos/src-tauri/src/{native.m,platform.rs,smoke.m}`、`macos/src-tauri/tauri.conf.json`、`macos/tools/verify-ui.swift`、`docs/UI设计规范.md`（变更记录 68）。
- **验证（shared / macos）**：前端 154/154 用例与 `tsc` + Vite 生产构建通过；Rust 183/183（`dearping-core` 140 + 隔离 MQTT 15 + `dearping-tauri-core` 19 + `dearping-macos` 9）与 `cargo build --offline --locked` 全部通过（0 警告）；真实 macOS WKWebView（`DEARPING_UI_REPLY_REVIEW=1`）13/13 场景通过并逐图核对普通屏 / 刘海屏 / 胶囊屏展开与向下延展回复抽屉、收件端「回复 xxx」省略、记录页菜单、发送页深浅主题回复条与设置页开关。
- **另一端待同步事项（Windows）**：
  1. 将 `windows/src-tauri/tauri.conf.json` 中通知弹窗画布高度由 `224` 调整为 `308`，为普通屏向下延展回复抽屉与长消息留足底部阴影余量（共享前端已按当前窗口高度动态夹紧，未升级前不溢出，但建议尽快同步）。
  2. 在 `windows/src-tauri/src/platform_windows.rs` 实现 `PlatformAdapter::set_popup_focusable(bool)`：进入回复态时临时移除 `WS_EX_NOACTIVATE` 并聚焦 WebView2 接收输入，退出或隐藏时恢复 `WS_EX_NOACTIVATE`。
  3. 重新构建 Windows 安装包以同步共享核心、回复协议、记录页回复与自启开关合并队列改动。

## 2026-12-04 · 新增回复与快捷发送审查

- **范围（shared / macos）**　审查灵动岛与记录页回复、全局快捷发送、快捷键录制、开机自启开关、原生窗口焦点和新旧版本资料同步。本轮验证当前工作区，原 macOS 1.1.1 DMG 对应之前的构建。
- **已复现（shared / macos）**　生产前端在隔离浏览器接收模拟宿主事件后，确认默认收件人会在已有草稿时随同步消息记录改变，发送命令实际使用更新后的对象。未配对联系人也显示「已发送」，核心验证只有本地落盘。快速关闭、重开时，上一笔发送会清空新草稿，延迟到达的关闭命令也可清掉已重开的宿主状态。带 `isComposing` 的 Esc 会收起快捷发送。
- **回复和原生边界**　一次性提醒的回复回执被归入每日记录。历史回复会引用提醒编辑后的标题。旧设备先转发时，后到的同版本完整记录无法恢复回复引用。启动或退出录制时快捷键注册冲突未通过界面反馈。独立 AppKit 烟测需追加 Carbon 框架链接，追加后通过几何用例。
- **本轮验证**　160 项前端、187 项 Rust（含 15 项隔离 MQTT）、TypeScript 和 Vite 生产构建通过。Rust 初次复用构建缓存时未找到 `dom_query` 的 rlib，改用新构建目录后通过。结果在 `release-artifacts/claude-review-2026-12-04/`。实体键盘热键、真实输入法、共享切换时焦点恢复和 Windows 原生入口需实机复验。
- **另一端待同步事项（Windows）**　Windows 宿主的通知键盘焦点与全局快捷键仍需对应原生实现后再验收。

## 2026-12-04 · 灵动岛输入与双设备消息修复

- **输入法与焦点（macos）**　把截图中的「上面」按前后层级处理。弹窗 WebView 向 AppKit 报告当前面板层级，供系统输入法排列候选窗。遇到镜像或远程观看隐藏弹窗时，先释放回复焦点。窗口尺寸、输入框位置和样式沿用现有界面。
- **单机在线（shared）**　设备握手与完整记录使用各自的 MQTT 保留主题，重连时保留已保存的消息和回执。应用启动时恢复本地待发内容，设备和联系人核验通过后继续收发。已读、稍后及回复优先同步给同帐号设备。已配对电脑可使用旧版保留的握手资料继续同步，新设备入组仍需完整资料确认。
- **稍后提醒（shared）**　发送端保留回执和历史。只有接收端或发给自己的提醒进入本地稍后队列，从旧资料恢复时清理误存的发件弹窗。
- **快捷发送与回复（shared / macos）**　打开快捷发送时固定草稿收件人，实际发送前检查配对状态。按会话版本拦截旧的关闭请求和发送结果。输入法组词时保留编辑器。快捷键启动或恢复时遇到占用，沿用设置页原有错误提示。记录回复引用当时的标题，一次性回执按一次性记录归类。收到旧设备转发的回复后，根据相同记录版本补回缺失引用并原位更新弹窗。
- **关键文件**　`macos/src-tauri/src/native.m`、`macos/tools/native-smoke.m`、`shared/core/src/{device_sync.rs,service.rs,service/devices.rs,sync/mqtt.rs}`、`shared/tauri-core/src/{commands.rs,lib.rs}`、`shared/ui/src/components/{PopupCard.tsx,SettingsModal.tsx}`、`shared/ui/src/utils/{quickSend.ts,historyActions.ts}`。
- **回归与构建**　162 项前端、196 项 Rust（含 16 项隔离 MQTT）、9 个生产前端交互用例及 TypeScript / Vite 构建通过。5 项设备 MQTT 用例连续并行通过 4 轮，包含两台设备轮流冷启动、待发补传和已读回执。修复前后各完成 11 个 WKWebView 场景，截图差异出现在回复头像动画帧。原生通过 36 组几何用例、Carbon 快捷键占用及恢复、真实宿主点击穿透与未读保留。当前简体拼音组合输入期间，实测 AppKit 读取到面板层级 26。开发测试版已更新，结果在 `release-artifacts/reply-sync-fixes-2026-12-04/`。
- **实机验收范围**　候选窗在实体键盘输入时的前后顺序及两台实际电脑使用公网代理的持续收发仍待复测。Windows 安装包需重新构建才能带上共享修复。

## 2026-12-04 · 全量代码审查

- **审查范围**　以 `04b94ad` 和当前工作区为准，覆盖共享核心及前端、设备与联系人同步、macOS 和 Windows 宿主、Tauri 权限、资料保存、安装及更新。应用代码保留原状。
- **优先问题**　普通发送在收件人消失时可能把同一草稿投给别人。设备合并处理联系人 ID 冲突时，待弹通知仍持有旧 ID，回复存在误投风险。修改定时提醒的收件人后，旧端仍可能执行该提醒。Windows 安装更新只验证文件位置和名称，缺少启动前的完整性复验。
- **稳定性**　剩余问题涉及关闭同步后本机提醒被阻塞、静态头像使设备快照超过 MQTT 上限、离线未读快照的 30 条约束、一次性改期与每日稍后混用旧回执、同一好友请求重复建联系人、旧版转发后引用恢复、空闲调度重复扫描，以及编辑回包覆盖较新的状态。真实核心和隔离浏览器分别复现对应路径。
- **平台和交互**　排查了预览污染历史、中文组词时点击岛外会丢失快捷发送草稿、快捷键录制顺序、主窗读状态失败、原生退出和登录项状态。Windows 回复焦点仍属既有待同步项。Windows 原生、实体候选窗和系统注销效果需对应环境复验。
- **验证证据**　162 项前端和 196 项 Rust 回归通过（含 16 项回环 MQTT），TypeScript 检查通过。隔离前端复核刘海及胶囊模型下长昵称的安全区。纯内存优化构建中，一万条消息和回执的空闲调度中位数约 180 毫秒。npm 扫描 134 项依赖，Rust 锁文件去重查询 473 个版本。唯一公告为 Chrono 停止维护。审查输出在 `release-artifacts/full-audit-2026-12-04/`。[RustSec 公告](https://rustsec.org/advisories/RUSTSEC-2026-0543.html)

## 2026-12-04 · 全量审查修复与 macOS 测试版

- **设置与菜单（shared / macos）**　设置首页的「快捷键」行只保留导航箭头。录制按钮使用 28px 中性胶囊，录制及键盘焦点环也使用中性色。AppKit 菜单追踪期间暂停通知指针轮询和旁路鼠标处理，菜单关闭后立即重新取样。与上一个测试版比较，快捷键相关选择器之外的生产 CSS 一致。按 §14 复核 418×534 的设置页及录制页，覆盖深浅主题。
- **收件人与编辑（shared）**　草稿固定收件人，联系人消失或设备合并后同 ID 代表另一个对象时要求重新选择。宿主在提交事务内复验同一对象。同步合并会一并更新待弹通知的收件人引用，回复根据原消息或提醒路由。提醒换人向旧收件人发布取消，提醒与联系人编辑仅写入修改字段。同步设置、设备改名和快捷键录制按操作顺序保存。
- **消息与提醒（shared）**　联系人离线未读按加密主题分页，兼容旧客户端的 30 条主快照。可见通知队列满时，剩余未读的消息仍会逐条呈现。回环测试在发送方离线期间补收了 55 条，重连后清除对应保留分页。另修复关闭同步后的本地提醒、一次性提醒改期、每日多个时点的稍后、好友请求去重、旧版转发后的回复引用、静态头像同步体积与预览写入历史。优化构建下，一万条消息和回执的空闲调度中位数由约 180 毫秒降至约 0.02 毫秒。
- **安全与宿主（shared / macos）**　通知窗和全局状态事件隐藏代理凭据和配对口令。更新按平台挑选稳定发行，下载后保存校验信息，启动安装程序前复验同一文件。应用为本地资料保留私有备份，主文件损坏时先保存原件再恢复。处理更新回包顺序、启动状态重试、输入法组词期间外点、菜单键盘导航、系统退出及系统登录项待批准状态。隔离资料禁用系统登录项读写。
- **验证**　166 项前端、214 项 Rust（含 17 项回环 MQTT）、TypeScript、Vite 和 macOS 构建通过。最终前端通过 20 个隔离浏览器交互场景及 11 个 WKWebView 场景。真实 AppKit 菜单与宿主验证通过，覆盖通知窗凭据隔离、损坏资料恢复、输入穿透和系统发起退出。已用原隔离资料打开新版。结果存于 `release-artifacts/hardening-2026-12-04/`。
- **实机与另一端待验**　当前授权范围为共享代码和 macOS。Windows 宿主的捕获保护失败处理及原生焦点与快捷键仍待同步，Windows 安装器与共享更新链路需在 Windows 实机验收。两台实体电脑经公网代理收发、真实候选窗操作及设备上的菜单悬停手感留作实机复验。

## 2026-12-04 · 1.2.0 首发全量验收

- **工作区（macos / shared）**　删除约 6.9 GiB 的过期编译缓存、重复调试程序与 Finder 元数据，并移除已无调用的单一 Latest 地址常量。保留源码、隔离资料、验收证据及升级所需旧包。独立安装锁定前端依赖后重建，生产 JavaScript、CSS 和素材逐文件一致。
- **测试中修复（shared）**　改期后撤下原发生时段的弹窗。隔离预览与真实提醒的身份，统一确认、稍后及回复的历史分类。动画切换期间的旧操作结果按实际待显示提醒核对，延迟隐藏按原生展示代次核验。异常快捷键值、英文默认收件人和重连提示、英文快捷发送说明、三语「自己」重复标签均复验。鼠标打开稍后菜单时保持前台应用焦点，键盘路径继续支持首末项、方向键及关闭时归还焦点。
- **原生（macos）**　清除或替换热键后忽略 Carbon 已排队的旧回调，替换失败时保留先前注册。12 组 AppKit 探针通过，覆盖 36 组几何、真实输入命中、菜单、组词、登录审批、退出及自有窗口录制。1,200 轮正常显隐及 300 轮 ASan／UBSan 循环无窗口累积或分析器错误。Clang 严格检查和静态分析通过。
- **依赖与安全**　npm 审计检查 134 个依赖，返回零已知漏洞。OSV 查询三份锁文件中 474 个不同的 registry 包版本，返回 Chrono 停止维护公告。另检查 crates.io 的撤回状态，将共享核心和 Mac 锁定的 `pin-project-lite` 由 0.2.18 升到 0.2.19，并同步 Mac 安装包许可清单。Windows 端的锁更新及实际安装交接见 Windows 文档。 [RustSec 公告](https://rustsec.org/advisories/RUSTSEC-2026-0543.html) · [pin-project-lite 修复版本](https://github.com/taiki-e/pin-project-lite/releases/tag/v0.2.19)
- **共享验证**　169 项前端测试和 216 项 Rust 测试通过，含 17 项回环 MQTT。另进行 51 项重复 MQTT 验证和 40 项跨时区调度验证。分别重编译 `v1.1.1` 核心作混合测试，覆盖 GIF、签名好友批准、离线补收、旧版能读回复正文、同账号确认回执及升级后补回回复引用。浏览器完成 42 项行为与布局检查，WKWebView 核对 140 个场景，其中 72 个有生产静态资源，68 个使用开发预览的相机或系统能力夹具。
- **完整宿主验收（macos）**　macOS 27.2.1、Apple Silicon 上的最终调试宿主通过 6 项启动守卫、生产 CSP、通知凭据隔离、点击穿透、损坏资料恢复和普通／刘海／胶囊三种形态流程与动作轨道，共 1,124 个主流程动画采样。刘海为实机，普通和胶囊使用同一实体显示器上的模拟几何。128 条真实 IPC 消息全部确认，原生窗口数维持 8 个，清空后动画完整收回。密码与配对口令隔离、语言切换、预览文案、系统发起退出及应用内退出另有专项结果。
- **安装包（macos）**　`DearPing_1.2.0_aarch64.dmg` 为 13,062,019 字节，SHA-256 为 `cf366681ddeb5238471719a574cf2d9bad02b0744befbfc63467328ed58f9dc0`。只读挂载核对 Finder 拖放布局、背景、两份许可、三语显示名、arm64 与 macOS 13 最低部署版本。保留应用标识 `com.dearping.app`，签名使用 ad-hoc 和 hardened runtime，Apple 公证待具备对应凭据。以公开 1.1.0 DMG 及本地 1.1.1 候选执行隔离覆盖升级，身份、联系人配对、提醒、消息、回执和历史均保留，两个版本各自验证重启与重复实例拒绝。
- **交接范围**　面向使用者的[中英文更新日志](CHANGELOG_1.2.0.md)沿用用户指定的五条内容。Windows 的捕获保护失败、WebView2 编辑焦点、全局热键、画布尺寸、DPI 和安装交接见 [Windows 1.1.1 → 1.2.0](WINDOWS_1.1.1_TO_1.2.0.md)。
- **证据**　本机报告位于 `release-artifacts/release-1.2.0/`。Windows 原生验收、实体胶囊屏、多屏镜像、远程观看及两台实体电脑的公网收发需在对应环境复验。 [macOS 已知问题](../macos/KNOWN_ISSUES.md)

## 2026-12-04 · 1.2.0 重发与 Mac 应用内更新

- **发行与清理**　原 `v1.2.0` 发行先转为草稿，原 DMG、校验值、标签与发布记录保存在本机。1.1.0 和 1.1.1 仍可从 GitHub 获取。清理了旧调试程序副本、临时浏览器资料目录、Swift 模块缓存和中断的镜像，释放约 258 MiB。去除 Mac 的占位安装实现。
- **更新入口**　现有检查按钮在已验证的正式包中打开 Sparkle，现有「自动下载更新」仍由心念本机偏好管理。Sparkle 更新窗口改变该设置时，保存到同一份资料。保存失败时恢复已存值。隔离 WKWebView IPC 验证了检查按钮、两端开关同步及失败恢复。开发裸程序继续使用发行页。已对照前端源码、生产资源与三语深浅模式截图，前端产物与首发版逐字节相同。
- **签名与资产**　锁定 Sparkle 2.10.1 归档 SHA-256。加载前验证应用封装和内嵌代码，用已签名应用中的公钥校验 Mac 更新清单、DMG 和增量文件，验签失败保持拒绝状态。Mac 清单独立发布在 `macos-update-feed` 分支。Windows 仍按发布资产筛选，混合发行和 Mac-only 发行均有 Rust 夹具。构建使用本机 ad-hoc 签名与 hardened runtime，加载嵌入框架所需 entitlement 限定于应用，Apple 公证待 Developer ID 凭据。结合上游公告核对，本次更新仅使用 DMG 中的应用和增量文件。 [Sparkle 安全公告](https://github.com/sparkle-project/Sparkle/security/advisories)
- **新增验证**　隔离 AppKit 更新器实测差异包下载后替换并重启、增量损坏时回退到签名整包、整包更新、后台下载及退出安装。同构建重复检查、清单被改和整包被改会保留当前应用。复验缺少或篡改的框架、错误归档哈希和错误签名密钥。全包和两个历史构建的增量用实际发布包回放，重建应用后比对文件、权限、符号链接和代码签名。
- **发布资产**　构建 1201 的 Apple Silicon DMG 为 13,964,000 字节，SHA-256 为 `38599e0f465fd97d7e0cb4e1ddf4565f22028a1c2ac558a7b497473290c6ea35`。从旧 1.1.0 和已下架的首发 1.2.0 重建分别需要 2,400,946 和 1,383,206 字节的差异包。两个旧版自身需先手动覆盖安装新版，已接入 Sparkle 的后续构建间可直接使用匹配增量。 [Mac 签名清单](https://raw.githubusercontent.com/NCFXZ/DearPing/macos-update-feed/appcast.xml)
- **测试问题**　Tauri 的中间镜像等待 Finder 布局挂起，改为只有最终镜像运行布局，给 Finder 子进程明确的超时和清理路径。File Provider 给生成目录附加的 FinderInfo 影响签名，已在干净临时目录签名并限定清理生成包的附加属性。测试包重启时系统可能将 `/private/tmp` 表示成 `/tmp`，已统一解析真实路径再进入不同 ID 的调试资料。真机首次采集超时，关闭同步并以全新隔离资料重跑后通过。
- **全量回归**　169 项前端、217 项 Rust、42 项 Chromium、140 个 WKWebView 场景通过。另通过 51 项重复 MQTT 和 40 项跨时区调度验证。原生三形态共核对 1,124 帧，128 条 IPC 消息全部确认。1,200 轮普通及 300 轮 ASan／UBSan 检查通过。电源设置核对和实机证据在本机 `release-artifacts/release-1.2.0-update/`。
- **Windows 交接**　保留 1.1.1 至 1.2.0 的所有功能项与先前捕获保护、WebView2、热键和 DPI 等待修项，追加双平台同发行验证和本轮发现。Windows 原生目录沿用 v1.1.1，实体 Windows 与双机公网组合留待对应环境。 [Windows 1.1.1 → 1.2.0](WINDOWS_1.1.1_TO_1.2.0.md)

## 2026-12-04 · Mac 灵动岛输入焦点和候选栏

- **候选栏**　保留 WebKit 返回的真实光标位置，候选栏按系统默认间距显示。开始组词时将当前编辑面板降到候选窗以下，组词之间保持层级，关闭编辑或隐藏面板时恢复原层级。回复和快捷发送共用此机制，普通通知及非文本菜单沿用原层级。早期把候选栏移出岛的办法增加了与文字的距离，本次实测改为叠放处理。
- **焦点**　回复和快捷发送等待原生焦点请求完成。Mac 同时等待 WebKit 所在的窗口获得键盘焦点，再聚焦输入框。过期请求与已关闭的快捷发送会话不再聚焦，收件人菜单保留自己的键盘焦点。现有输入框样式和布局保留。
- **验证**　真实宿主在刘海屏、模拟普通屏和模拟胶囊屏上分别执行回复与快捷发送。六组均用内置简体拼音完成 `ni hao` 组词和「你好」选词，确认候选窗在岛前、紧邻输入行，编辑结束恢复层级。WKWebView 和 Chromium 各通过 8 项焦点及组词回归，169 项前端测试和 34 项 Rust 宿主测试通过。可在已选系统简体拼音的隔离调试资料中用 `DEARPING_AUDIT_COMPOSER=quick` 或 `reply` 运行原生复验。

## 2026-12-04 · 灵动岛更新提醒与发送后错位修复

- **范围：macos / shared / docs**　Windows 目录只读未改，没有打包、发布或提交。
- **发送后错位（macos）**　组词期间面板降到菜单栏以下的层级，AppKit 会把此时重新定位的面板压到菜单栏下方并保持错位，回复自己、回复他人和快捷键立即发送都会出现。`DearPingNotificationPanel` 覆写 `constrainFrameRect:toScreen:`，按宿主计算的贴顶位置原样放置。修复前真实宿主快捷发送与回复的面板顶边均从 674 落到 641，修复后两条路径均保持 674，层级恢复，候选栏仍紧邻输入行（间距 −4 / −2pt）。模拟普通屏（顶边 642）和模拟胶囊屏（674）的快捷发送与回复也各自保持原位。原生复验：`DEARPING_AUDIT_COMPOSER=quick|reply` 加 `DEARPING_AUDIT_COMPOSER_SEND=1`。
- **更新提醒（shared）**　`PopupSourceKind` 新增 `update_available` / `update_ready`，由 `service/updates.rs` 管理。提醒只在本机运行时存在，不写入记录、回执或同步，排在未读消息、勿扰和共享屏幕隐藏之后。全展开显示版本号、「1 天后提醒我 ▾」（1 / 3 / 5 / 7 天）与「下载 / 安装」，半展开显示「新版本 / 可安装」，是否自动展开跟随「自动展开通知」。头像位换成软件图标，紧凑态 20px 居中于原 24px 头像位。延后写入 `update_reminder {version, remind_at_ms}`，同一版本在到期前不再提示，到期后由 2 秒调度循环重新询问更新器。用户手动检查或自己点了下载时总会提示。新命令 `resolve_update_notice` 处理「下载 / 安装 / N 天后提醒」，`PlatformAdapter` 新增带默认实现的 `set_native_update_handler`、`answer_native_update`、`remind_native_update`。
- **Mac 更新器（macos）**　Sparkle 改用自定义 `SPUUserDriver`：发现新版本、下载进度、可安装、安装中和结束都转给共享核心，不再弹 Sparkle 标准窗口。开启「自动下载更新」时不提示下载，下载完成后直接提示安装。选择延后时向 Sparkle 回复暂不处理，提醒到期后再次提示。Sparkle 准备退出时安装时，同样先在灵动岛询问。
- **未改动画**　`styles.css` 只为图标新增静态样式，灵动岛的弹簧、时序和过渡令牌均未改动。
- **关键文件**　`macos/src-tauri/src/{native.m,updater.m,platform.rs,smoke.m}`、`shared/core/src/{domain.rs,service.rs,service/updates.rs,service/devices.rs,platform.rs,device_sync.rs}`、`shared/tauri-core/src/{updates.rs,commands.rs,lib.rs}`、`shared/ui/src/{components/PopupCard.tsx,components/Icons.tsx,api.ts,types.ts,i18n/index.ts,styles.css,assets/app-icon/}`，规范见 [UI 设计规范 §9.12](UI设计规范.md)。
- **验证**　169 项前端测试、TypeScript 严格检查和生产构建（`index-BgaX8yjC.js` / `index-Cjv89_9j.css`）通过。Rust 共 222 项通过（核心 170、回环 MQTT 17、`dearping-tauri-core` 25、Mac 10）。`DEARPING_AUDIT_UPDATE=expanded|compact` 在本机刘海屏、模拟普通屏和模拟胶囊屏（`DEARPING_TEST_CAMERA=112,24,8`）各跑两场，共 6 场：发现、菜单 3 天延后写入、到期前隐藏、已下载提示、1 天延后、半展开两态及结束收回均通过，并核对图标已加载、无人物头像。截图由 ScreenCaptureKit 采集应用自己的灵动岛窗口，保存在本机 `release-artifacts/update-notice-review-2026-12-04/`（刘海屏在根目录，普通屏和胶囊屏在 `plain/`、`capsule/`）。实体胶囊屏未验证。
- **下载进度**　灵动岛不显示下载进度：点「下载」后提醒收起，进度只在设置页更新按钮上显示（原有圆环和百分比），下载完成再弹「安装」。按用户决定不加岛上进度。
- **未验证**　原生场景从 `dp_test_report_native_update` 注入更新器事件，直接进入 Rust 处理链，没有经过 Sparkle 真实的检查、下载与安装。自定义 `SPUUserDriver` 的应答、自动下载分支和退出时安装尚未用签名测试包和本地清单端到端回放，延后到期后的再次检查也只有单元测试覆盖。
- **另一端待同步事项（Windows）**
  - 共享层已有两个新的提醒类型与 `update_reminder` 字段，旧版本读取时会忽略。Windows 的共享更新流程（`spawn_update_check` / `spawn_update_download`）还不会弹出灵动岛提醒，接入时在发现新版本和下载完成后调用 `service.show_update_notice`。
  - `resolve_update_notice` 的非原生路径（可用时调用 `spawn_update_download`，可安装时调用 `install_update`）只有代码路径，尚未在 Windows 实机验证。
  - `PopupCard` 的更新提醒界面与图标样式为共享代码，Windows 接入后需按 520 × 224 画布截图复核。

## 2026-12-04 · Sparkle 真更新与回复位置复验

- **真实更新（macos）**　在 Apple Silicon 刘海屏上，以独立签名、独立应用标识及临时资料，从测试构建 1201（1.2.0）升级到 1202（1.3.0）。Sparkle 请求本机签名清单、完整下载约 22.9 MB 的签名 DMG 并替换应用。手动下载的全展开和半展开、自动下载后点「安装」、自动下载后正常退出安装均通过。前两种下载方式点「安装」都会重启新构建，退出安装会替换应用并保持退出。四组都复核了安装签名与测试资料保留。
- **灵动岛（macos / shared）**　自动展开分别开启与关闭时，两种提醒的初始形态符合设置。两个全展开提醒均核对版本号、操作按钮及 1 / 3 / 5 / 7 天菜单。开启自动下载时直接展示安装提醒。本轮延期检查覆盖真实更新的菜单，跨日再提醒沿用已有受控测试。动画代码复核通过。
- **输入与位置（macos）**　在临时资料创建真实自发消息，使用系统简体拼音组词并回复「你好」。候选栏在灵动岛前，收到带原消息引用的新回复后，AppKit 面板顶边仍是 982 pt，窗口恢复通常层级。
- **证据（docs）**　请求、签名测试结果、回复窗口坐标和真机截图见本机 `release-artifacts/sparkle-live-verification-2026-12-04/verification.json` 及其记录的原始文件。本轮验证范围为本机签名测试包与回环服务器。

## 2026-12-04 · 1.2.1 发布验收

- **工作区（macos / shared）**　清理约 4.52 GiB 的过期编译缓存与 Finder 元数据。去除两份共 40,403 字节的重复 SVG，灵动岛直接使用共用源图。全新安装锁定前端依赖后重建，产物逐文件一致。
- **修复（shared / macos）**　更新提醒动作回包按通知窗口权限脱敏，更新动作同时核对单次提醒、版本和阶段。Sparkle 忙时保留到期提醒，安排重试。修复失效的退出安装回调、手动检查不重新显示已下载更新、无效的忙碌期应答、写盘失败丢失暂存提示。更新提醒按本机自动展开、勿扰和共享设置显示，并允许联系人仍在同步时显示。修复半展开更新提醒的三语读屏标签。保留原动画。
- **共享验证**　170 项前端和 227 项 Rust 测试通过。Rust 含 174 项核心、17 项回环 MQTT、26 项共享宿主和 10 项 Mac 宿主。额外通过 51 项重复 MQTT、40 项跨时区调度和 13 项 1.1.1 兼容用例。严格 TypeScript、生产构建、Mac Clippy 和 AppKit 静态分析通过。npm 审计核对 134 个依赖、零已知漏洞。OSV 核对三份 Cargo 锁中 474 个不同依赖版本，仅提示 Chrono 停止维护。 [RustSec 公告](https://rustsec.org/advisories/RUSTSEC-2026-0543.html)
- **原生与视觉（macos）**　复验 36 组几何、普通／刘海／胶囊流程的 1,125 个原生动画采样、6 组真实简体拼音候选栏和发送、128 条原生 IPC 消息、本地捕获与显示隐藏、启动守卫及两种退出入口。刘海在实体屏验证，普通与胶囊使用模拟几何。原生测试工具显式激活后，1,200 轮常规窗口显隐和 300 轮 ASan／UBSan 通过。另核对 74 个生产资源 WKWebView 画面、48 项 Chromium 更新和界面场景、42 项行为用例及 72 项子页场景，覆盖三语和深浅主题。
- **应用内更新（macos）**　使用独立签名测试包和回环服务器，验证真实清单检查、手动下载与重启、自动下载与重启、自动下载及正常退出安装。复验后台下载后延期 3 天、再从设置打开、拒绝旧动作和隐去测试凭据。正式清单、DMG 及增量的改动副本均被验签拒绝，从构建 1201 的 1,173,742 字节增量重建后，应用文件及签名与正式 1202 构建匹配。
- **安装包（macos）**　1.2.1（1202）Apple Silicon 安装包为 14,013,283 字节，SHA-256 为 `f763588ad5c906a8429a4cb8d51a04f3d1c867efaaa448b1f7d011583050dc0f`。支持 macOS 13 及以上，保留 hardened runtime 与 ad-hoc 签名，Apple 公证待 Developer ID 凭据。Mac 继续使用独立的签名清单和更新资产。 [Mac 更新清单](https://raw.githubusercontent.com/NCFXZ/DearPing/macos-update-feed/appcast.xml)
- **升级复验（macos）**　只读挂载校验 Finder 拖放布局、三语应用名、两个通知及许可文件、Sparkle 框架、代码签名和 arm64。用临时资料分别从 1.1.0、1.1.1 和 1.2.0 正式构建覆盖安装，设备身份、联系人配对、提醒、消息及历史保留，重启和重复启动门禁通过。 [1.2.1 发行](https://github.com/NCFXZ/DearPing/releases/tag/v1.2.1)
- **交接（docs）**　按要求保留七条中英文更新内容。Windows 手册汇总 1.1.1 起的共享改动、Windows 专属待修项和本轮验收发现。Windows WebView2、系统输入法、热键、捕获保护、实体 DPI 和 NSIS 实机验收在 Windows 平台执行。本轮证据存于 `release-artifacts/release-1.2.1/`。 [双语更新日志](CHANGELOG_1.2.1.md) · [Windows 1.1.1 → 1.2.1](WINDOWS_1.1.1_TO_1.2.1.md)

## 2026-12-04 · Windows 1.2.1 功能对齐与验收

- **Windows 宿主**　NSIS x64、Cargo 和 Tauri 版本统一到 1.2.1，Windows 锁定的 `pin-project-lite` 升至 0.2.19。全局快捷发送默认 `Ctrl+Shift+Space`，支持录制、清除、恢复和冲突反馈。Win32 注册按代次处理排队消息，改键失败保留原组合。通知使用 520×308 逻辑画布。普通通知与鼠标菜单保留前台焦点，快捷发送和回复把焦点交给 WebView2，结束编辑时按原前台状态归还。
- **Windows 更新提醒（shared）**　GitHub 检查和下载分别连接「发现新版本」和「新版本已下载」。设置保留下载进度，延期提供 1 / 3 / 5 / 7 天，到期后复查。从设置检查可重新显示暂缓的已下载更新，重启后依据发布元数据复验暂存文件。更新动作核对发生时段、版本和阶段，启动 NSIS 前重验文件并保持共享读取句柄。候选筛选涵盖正式版、Windows 架构及同版本的 macOS 发布资产。
- **应用行为**　170 项前端和 233 项 Rust 测试通过，含 17 项本机加密 MQTT 回环。另运行 2 项实际 Win32 热键测试。严格 TypeScript 和生产构建通过。Clippy 仅报告旧注册表代码的 `chunks_exact` 写法建议。以独立目录编译 `v1.1.1` 核心，与新版通过同一本机代理完成 DPF2 同意、旧消息与新回复正文互通、新版原文引用、已读、离线补收和稍后回执。发件端保留回执和历史，未安排发给收件人的消息重弹。
- **WebView2 实测**　Windows 11（26300.10075）、WebView2 158.0.4370.61、175% 缩放通过 8 组隔离测试。全局组合键从独立前台窗口打开快捷发送，Esc 归还焦点。微软拼音组词并选择「你」，再按 Enter 只写一条消息。回复保留原文与单次回执，弹窗顶边维持原位。已核对普通通知、稍后菜单和取消结束会话。实测 GDI 在捕获排除开启时只记录专用测试背景，关闭后可记录测试弹窗。100% 至 200%、负坐标和顶部任务栏另经几何用例覆盖。
- **三语界面**　复用既有提示行区分本机录屏与共享屏幕隐藏。检查 418×534 设置页、Windows 默认键帽和录制胶囊，以及 520×308、480×308 的更新提醒。截图和键盘测试覆盖深浅主题、半展开、全展开、1 / 3 / 5 / 7 天选单、提醒名称和失败提示。证据在 `release-artifacts/windows-1.2.1/` 和 `release-artifacts/windows-1.2.1-native/`。
- **最终 NSIS 候选**　`DearPing_1.2.1_x64-setup.exe` 为 11,040,433 字节，SHA-256 为 `2a5c1b5d3269c8dbe7698789a151d67b91a3ef67b86e33f3408436cdc1047df3`，Authenticode 状态为未签名。在断网 Windows Sandbox（26100，WebView2 158.0.4370.45）通过全新安装、正式 1.1.1 覆盖升级、同版维护、卸载与重装。覆盖升级从持有共享读取句柄的安装器启动，旧身份、联系人、提醒、消息回执和偏好均保留。损坏主文件时从备份恢复身份，并保留损坏原件。核对卸载自启清理、重复实例、托盘恢复、开始菜单、桌面快捷方式、语言和安装目录许可说明。Windows 依赖许可汇编仍属发行前检查。最终报告在 `release-artifacts/windows-1.2.1-sandbox/results-final/installer-report.json`。
- **安装版退出**　提取最终安装包实际安装的程序，以独立资料在宿主 WebView2 158.0.4370.61 验证正常退出。两次退出码均为 0，重启后保留同一条未读和发生时段，可以确认一次。隔离环境仍记录了托盘图标和 WebView2 的退出清理告警。生产 WebView2 读取的内嵌 `THIRD_PARTY_NOTICES.txt` 和安装目录的 `THIRD_PARTY_NOTICES.md` 均与对应源文件匹配。报告在 `release-artifacts/windows-1.2.1-sandbox/final-quit/quit-report.json`。
- **与 macOS 1.2.1 对照**　快捷发送、通知及历史回复、更新提醒与延期、输入法编辑、离线补收和稍后回执均已接入 Windows，实测范围见上。macOS 的签名增量、退出时安装及刘海／胶囊几何属于 Sparkle 和 AppKit。Windows 使用 GitHub 整包 NSIS、托盘和主显示器工作区。
- **后续验收**　公开发行目前缺少更新的 Windows 安装资产，真实 GitHub 检查、下载到安装的正向链路待联测。待复验的还包括两台实体 Windows／macOS 设备经公网收发、繁体输入法、Narrator、实体多屏及 RDP、实际注销或关机、系统启动应用管理器中的禁用状态。在线 npm 审计的自动审批拒绝发送依赖清单。本轮保留本地锁与既有发行审计记录，未生成新的在线报告。 [Win32 捕获行为](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowdisplayaffinity) · [公开发行](https://github.com/NCFXZ/DearPing/releases/tag/v1.2.1)

## 2026-12-05 · Windows 1.2.1 试用反馈修正

- **快捷发送（shared）**　消息通知先于发送回执到达时，通知数据可能在快捷输入框仍挂载时更新。输入框移除后重新测量正文溢出、紧凑态及展开态，让灵动岛继续使用原有动画。确定性浏览器夹具在修复前复现三项停滞，修复后两种事件顺序的六项场景均通过。Windows 普通屏与 macOS 共用通知组件，本轮实际宿主复验覆盖 Windows。
- **设置（shared）**　Windows 开关滑块在浅色、深色的开启和关闭状态均为纯白。快捷键胶囊、录制预览和可访问名称用两侧带空格的加号连接，中文默认显示 `Ctrl + Shift + 空格`。过长组合右对齐换行。复用设计令牌并按 §14 检查 418×534 预览和 366×482 的 Windows 布局。三语默认、录制与长组合共 18 项布局检查通过。
- **Windows 复验**　真实 WebView2 158.0.4370.61 通过 6 次自发和 1 次本机配对发送，覆盖 Enter、发送按钮、长消息、紧凑与展开，以及一次写入和已读回执。170 项前端测试、严格 TypeScript、生产构建和 NSIS 打包通过。已保留原试用资料并打开修复版。报告在 `release-artifacts/windows-1.2.1-quick-send/`，截图和未签名 NSIS 候选在 `release-artifacts/windows-1.2.1-feedback/`。

## 2026-12-05 · Windows 1.2.1 发布验收

- **工作空间**　清理旧增量编译缓存、过时程序副本、临时源码归档与扫描器缓存，共 10,264,126,136 字节。保留可用于对照的安装包和测试证据。
- **代码审查与修复**　保留快捷发送交接修复及已有动画参数，按最新宿主通知完成交接。四处分段控件支持方向键循环以及 Home、End，并为读屏提供本地化名称。Windows WebView2 的权限按窗口收敛。自动更新仅启动通过复验的 NSIS 整包，跳过大小或 SHA-256 元数据不完整的候选，其他格式通过受信 GitHub 发行页手动获取。
- **依赖与存储**　使用公开 OSV 公告库离线核对 473 个不同 crates.io 依赖版本与 134 个 npm 依赖。结果仅包含 Chrono 的停止维护公告。Windows 安装配置补入第三方依赖许可文本。共享核心完成三轮额外 MQTT 回归、八轮存储复验和 1.1.1 与当前核心的双版本回环。 [RustSec 公告](https://rustsec.org/advisories/RUSTSEC-2026-0543.html)
- **自发交接（shared）**　Windows WebView2 上，自发通知事件先于 `send_quick_ping` 回执到达。快捷输入框因此把它当作输入期间到达的通知，先显示 340ms「已发送」，再硬切成通知。现在发送进行中到达的通知单独暂存，回执后按 macOS 回执在先的路径交接：输入框立即收起，正文从 0 淡入。发送失败或未交接时，通知仍排在输入框下方。发给配对对象的「已发送」提示不变。关键文件为 `shared/ui/src/components/PopupCard.tsx`。
- **Windows 复验**　120Hz、WebView2 158.0.4370.61 实测，修复前 4 轮都在约 365ms 后硬切，修复后展开与紧凑各轮在 20–36ms 内交接。复用 WebView2 资料时，帧间隔稳定在 8.5ms。全新资料首次启动时，第一条通知有 66–175ms 掉帧，这是 GPU 着色器缓存首次填充，修复前后相同。原生回归 7 项（6 次自发、1 次配对）、两种到达顺序的 6 项浏览器夹具、170 项前端测试和严格 TypeScript 均通过。`target/release/DearPing.exe` 已更新，旧版另存为 `DearPing.before-handoff.exe`，NSIS 未重新打包。桌面试用已用原资料切换到修复版，15 条消息、设备身份和 `Ctrl+Shift+Space` 均保留。证据在 `release-artifacts/windows-1.2.1-quick-send-arrival/`。
- **另一端待同步**　macOS 回执先到，不进入新分支，行为应不变。仍需在 Mac 实机复看自发通知，以及输入期间到达通知的交接。

### Windows 正式包复验

- **双账号交接修复**　收件通知在快捷发送面板退场时到达，会打断退场完成回调。收到新通知时立即卸载已关闭的输入面板，避免挡住紧凑或展开的通知。现有动画参数沿用。修复前后使用相同事件顺序复验。10 项浏览器交接测试通过，另外 4 组动画采样均无「已发送」提示闪现。
- **界面和翻译**　严格 TypeScript、170 项前端测试和 192 个布局场景通过。视觉矩阵覆盖 Windows 366×482 和共享 418×534、深浅主题、三种语言及通知动作。简体中文、繁體中文和英文各核对 399 个翻译键，其中 54 个包含计算文案。Windows 开关滑块两态均为白色，快捷键用 ` + ` 连接键名。
- **代码与回归**　177 项共享核心、17 项本机 MQTT 集成、28 项共享 Tauri 宿主和 15 项 Windows 测试通过。另有 2 项原生全局热键测试单独运行通过。重复 MQTT 51 项、存储 72 项和混合版本 9 项通过。测试覆盖损坏资料恢复、过期操作、重复回执、收件人变化、更新包元数据校验与本地文件重校验。固定源码归档的 261 份文本未命中常见凭据格式。
- **构建与校验**　Windows x64 NSIS 来自源码标签 `windows-v1.2.1`，提交 `79521bf2c7381bf9b49dabd927cab349b93070f2`。使用锁定依赖离线构建，工具为 Rust 1.100.1、Node 24.23.0、npm 11.21.3、Tauri CLI 2.13.0 和 NSIS 3.13。安装器大小 11,049,054 字节，SHA-256 为 `75dd539a4ca514205e207754182bbdc7bb3587de541cf9bc332224e20b504938`，Authenticode 状态为 `NotSigned`。
- **实际安装**　Windows 沙箱构建 26100 使用 WebView2 158.0.4370.45，通过全新安装、1.1.1 覆盖升级、同版维护、卸载、重装和损坏资料恢复。升级保留设备身份、联系人、提醒、历史和回执，卸载保留资料和非本应用的自启记录。校验了安装后的两份第三方说明、窗口最小化恢复，以及 175% DPI 的 NSIS 安装向导。
- **实际交互**　从安装包取出的程序通过 11 项 Windows 原生检查，包括 `Ctrl + Shift + 空格` 的 8 次自发、输入法组词、原文引用回复、焦点和截图保护。WebView2 双账号回环通过 9 项测试，涵盖双向收发、回执及发送结束时收到新消息。托盘退出和重启后恢复相同的未读通知，确认后正常退出。三种语言和两种主题在原生 175% DPI 下均通过设置页白色滑块和快捷键布局核验。
- **平台与检查边界**　Windows 与 macOS 1.2.1 共用消息、提醒、回复、同步和更新提示行为。Clippy 默认检查通过，严格模式仍有既有告警。Windows WebView2 退出时曾记录清理警告，应用退出码为 0。双物理设备跨系统联网、多屏镜像、真实重启登录自启和 RDP 属于后续实体环境复验范围。
- **发行文件**　Windows 安装器、独立 SHA-256 清单和构建记录加入现有 `v1.2.1` 发行，沿用已有更新日志。 [发行页](https://github.com/NCFXZ/DearPing/releases/tag/v1.2.1) · [Windows 源码](https://github.com/NCFXZ/DearPing/tree/windows-v1.2.1)

## 2026-12-11 · macOS 本地开发环境

- **环境（macos / shared）**　使用 Apple Silicon Mac 上已有的 Node.js 24.23.0、npm 11.21.3、Rust 1.94.0 和含 macOS SDK 27.2 的 Command Line Tools。按 `shared/ui/package-lock.json` 安装前端依赖（含 Tauri CLI 2.13.0），并按 `macos/src-tauri/Cargo.lock` 缓存 arm64 Rust 依赖。
- **验证（macos / shared）**　前端生产构建、170 项前端测试和 232 项 Rust 测试通过，含 17 项本机 MQTT 集成测试。以 macOS 13 为部署目标完成离线锁定构建，arm64 开发版已用临时资料验证启动。日常测试入口为 `macos/开始测试.command`。

## 2026-12-11 · macOS 通知跨桌面显示

- **顶部通知（macos）**　`macos/src-tauri/src/native.m` 将通知面板标为可跨空间、跨应用呈现的浮层。切换桌面或弹出时发现面板不在当前空间，会在主线程下一轮检查后重新排列同一个窗口，保留前台应用的键盘焦点。恢复显示沿用镜像和远程共享检查，已关闭的面板保持隐藏。
- **验证（macos / shared）**　arm64 开发版、38 项宿主 Rust 测试、170 项前端测试、AppKit 冒烟和真实宿主通知流程通过。以独立应用的全屏空间验证往返切换，WindowServer 确认已有通知与新通知可见、窗口 ID 一致、关闭后隐藏、前台应用保留焦点。
- **三个普通桌面复验（macos）**　用户实际切换三个普通桌面并回到起始桌面，隔离的 DearPing 开发版在三个桌面均经真实 IPC 收到新通知。切换和返回后保留同一条已显示通知和同一个原生窗口，确认后的窗口从 WindowServer 可见列表消失，通知面板未取得键盘焦点。
- **屏幕保护复验（macos / shared）**　本机实际采集测试窗口时，原通知仍显示并保留未读。隔离宿主的 10 组镜像、Apple 远程共享设置和应用内勿扰组合均通过，两项共享核心排队测试通过。真实外接屏热插拔、实体镜像和第二台设备连接 Apple 屏幕共享仍待实机验证。

## 2026-12-11 · 1.2.1 功能审查

- **一次性提醒（shared）**　使用隔离资料和真实 `DearPingService` 复现漏发。勿扰期间先让一条一次性提醒到期，再发送 50 条即时消息。解除勿扰并逐条确认后，50 条消息全部送达，一次性提醒已被停用，再次调度也没有补回。优先修复 `shared/core/src/service.rs` 的队列淘汰逻辑。
- **提醒状态（shared）**　一次性提醒选择「稍后」后，核心有下次触发时间，`RemindersView.tsx` 却显示「已暂停」和「恢复提醒」。隔离核心将稍后设为 1 分钟，依次恢复、暂停并等待 61 秒，仍收到稍后弹窗。另一条已经确认的一次性提醒点击恢复后显示启用，核心没有下次时间。涉及 `service.rs` 和 `service/devices.rs`。另外，每日提醒在勿扰期间到期，随后暂停或改标题，解除勿扰时仍会补弹原内容；产品需明确这类已到期通知应否跟随编辑。
- **发送页（shared）**　在隔离浏览器打开生产构建，输入文字、选择「某天」，从「发给」进入「管理对象」后返回，文字和排期均重置。另用受控时钟在 09:00 打开发送页，10:00 首次选择「某天」，默认时间仍为 09:30，核心会拒绝这个时间。涉及 `CreateView.tsx` 和 `PopoverApp.tsx`。
- **显示器切换期间的快捷发送（macos）**　在真实 AppKit 窗口和 WKWebView 上模拟显示器配置回调。配置切换期间首次唤起快捷发送，`native.m` 在面板隐藏时丢弃焦点请求。恢复显示后输入框可见，测试字符 `x` 进入了原窗口。对照组在面板可见后发起相同请求，`x` 进入快捷发送框。物理显示器插拔时的复现频率待测。
- **更新提醒（macos / shared）**　用原生更新器替身模拟应用重启后重新检查，`updater.m` 在后台检查启动、尚未提供更新时就返回成功。使用真实宿主处理函数、临时 JSON 以及模拟的断网回调，确认 `shared/tauri-core/src/updates.rs` 提前删除已到期的更新提醒，检查失败后该条记录没有恢复。
- **回归范围**　在 macOS 上通过 170 项前端测试和 232 项 Rust 测试，含 17 项本机 MQTT 集成测试。上述问题在独立复现中发现，产品修复待办。

## 2026-12-11 · 提醒投递、发送草稿与 macOS 更新修复

- **排队与重启（shared）**　`shared/core/src/service/reminder_queue.rs` 在 50 个完整弹窗的队列达到上限后，保留一次性提醒的时段引用。真实 macOS 宿主在勿扰期间先收到到点提醒，随后收到 50 条即时消息。重启后解除勿扰，逐条确认了 51 条不同通知。另测 53 条一次性提醒全部投递。旧资料无需迁移操作，旧版已经丢失且没有待发记录的提醒无法可靠追溯。
- **暂停与改期（shared）**　一次性提醒选择「稍后」后可直接暂停。通过真实宿主 IPC 将其延后 1 分钟，暂停并重启，等待 64 秒后仍无补弹。已完成的提醒通过编辑改期。已过期的暂停项也可改期，未来的手动暂停项仍可恢复。勿扰期间已到期的每日提醒在暂停后撤下，修改标题后首次弹出使用新标题。同账号两个服务的测试另覆盖旧快照重放。
- **发送页（shared）**　`PopoverApp.tsx` 保留发送草稿和收件人身份。`CreateView.tsx` 在选择「某天」时按当下时间生成默认值，并保留手选排期。隔离浏览器完整验证管理对象往返、收件人身份变更后的重选、09:00 打开而 10:00 选择时显示 10:30，以及一次性提醒状态菜单。按 418×534 视口核对六张截图。另验证夏令时回拨和当前分钟的最后一毫秒。真实宿主 WKWebView 也复测了显式选择「自己」与「现在」，推进测试时钟一小时，再选「某天」、管理对象并返回，最终通过页面按钮成功写入正文、原对象与预期排期。
- **显示器重配（macos）**　`macos/src-tauri/src/native.m` 在重配间保留显式编辑焦点请求。`macos/tools/native-smoke.m` 使用真实 AppKit、WKWebView 和测试按键验证连续重配后输入进入快捷发送框，普通通知、取消输入、隐藏、镜像与远端共享都保留原窗口焦点。完整原生冒烟通过。此次模拟显示器回调与隐私状态，实体插拔仍待验证。
- **更新提醒（macos / shared）**　`shared/tauri-core/src/updates.rs` 保留已到期的提醒，按分钟重试。`updater.m` 接收后台检查的无更新回调。在嵌入 Sparkle 2.10.1 的签名测试宿主上，本机服务第一次返回 HTTP 503，磁盘保留原期限。同一进程自动重试后收到测试版本 1.2.2 的签名清单，通过真实 WebView IPC 选择三天后提醒，弹窗关闭，新期限写盘。另一组重启后收到同版清单，清除到期记录。两组均无安装包请求。
- **回归与交接**　macOS arm64 开发版构建通过。174 项前端测试和 239 项 Rust 测试通过，其中含 17 项本机 MQTT 集成测试。产品版本仍为 1.2.1。Windows 使用共享修复，Windows 原生宿主未在本轮运行。

## macOS 1.2.2 发布验收

- **发行范围**　macOS 13 及以上的 Apple Silicon，版本 1.2.2（1203）。更新后的源码包含共享 Rust 核心、Tauri 宿主和 React 界面。Windows x64 安装程序保持在 1.2.1，适配人员可从两版源码标签和逐项用例开始。[Windows 1.2.2 适配说明](WINDOWS_1.2.1_TO_1.2.2.md) · [双语更新日志](CHANGELOG_1.2.2.md)
- **修复后复测**　另一台设备的稍后回执在截止后才同步时，更新已排队弹窗的文案并保留原时段。用两个隔离服务实际等待 61 秒验证，确认后无重复通知。英文和繁体历史卡片保留昵称中的「 · 回复 」与引用正文尾部的「 · 稍后提醒」。另将 53 条提醒压力测试的创建时间固定，消除跨分钟误报。
- **代码与安全**　核对 IPC 的窗口权限、通知快照脱敏、发布 CSP、受信更新地址及存储恢复。macOS 与共享核心锁定的 serde_json 从 1.0.154 升到 1.0.157，消除三条公告。对 macOS 锁中的 463 个 crates.io 包版本重查 OSV，仅剩 chrono 的停止维护公告。npm audit 无命中。Clippy 运行成功，Clang 对原生面板与更新器均无分析诊断。源码文本按常见令牌与私钥标记扫描，未命中。[serde_json 公告](https://osv.dev/vulnerability/RUSTSEC-2026-0650) · [chrono 维护状态](https://rustsec.org/advisories/RUSTSEC-2026-0543.html)
- **业务与稳定性**　最终 Rust 测试 240 项通过，含核心 185、本机 MQTT 17、共享 Tauri 宿主 28 和 macOS 宿主 10。39 项重点断言在伦敦、洛杉矶、上海时区各通过一轮。真实宿主逐条收发并确认 128 条消息。AppKit 完成 1,200 轮显隐、4,800 次输入区更新，窗口数稳定，隐藏后定时器停止。
- **界面与翻译**　175 项前端测试、严格 TypeScript 和生产构建通过。简体中文、繁体中文、英语各核对 345 个静态文案和 54 个动态函数。在 18 组语言、主题和宿主尺寸组合中完成 210 项界面检查，覆盖主窗、提醒列表、历史、设置和顶部弹窗。Windows 尺寸使用隔离浏览器模拟，WebView2 实机结果留给 Windows 适配。
- **原生与边界**　真实普通桌面与其他进程的全屏 Space 往返可见，普通通知保留原窗口焦点。验证本应用窗口的实际屏幕采集，以及镜像、远端共享、勿扰的模拟转换。应用内和系统退出后重启均恢复原未读。普通屏悬停首轮有一次未保持，其后三次完整复测通过，首次缺少指针坐标，原因未定。大头像 MQTT 用例在高负载首轮超时，隔离测试、全量及额外复测通过。实体外接屏插拔及第二台电脑的实际屏幕共享未在本轮执行。
- **安装与更新**　从只读卷宗复制正式应用，在隔离目录内实测 1.2.1（1202）覆盖升级到 1.2.2（1203）、重启、单实例锁、资料权限和调试入口在发行版中禁用。设备身份、联系人、历史、未读、提醒和偏好保留。Finder 实测窗口 660×280、图标 80，应用和 Applications 图标坐标分别是 (180,112) 和 (480,112)。DMG 及应用 ad-hoc 签名校验通过，未做 Apple 公证。Sparkle 原公钥验证整包、更新清单及从 1202 的增量签名，并对应用增量重建成果逐文件比对。
- **发行文件与清理**　整包 14,050,341 字节，SHA-256 为 `ac00ab07191bd97c79e42fee1b3b75c3f73fb11a5075030fdbbb811004f423e3`。1202 增量为 1,431,818 字节。清理了 2,701,844 KiB 的可再生 Rust 增量缓存、两份临时下载，并移除了发送页冗余路由分支。安装包、必要开发环境和验证记录保存在本机。[GitHub 发行](https://github.com/NCFXZ/DearPing/releases/tag/v1.2.2)
- **2026-12-12 发布复核（macos / shared / docs）**　通过 GitHub CLI 正式发布 `v1.2.2`（`4d1b220`），重新下载的五个附件均与本机构建逐字节一致。公开源码归档的 358 个条目与本地标签一致。以未登录方式从 Sparkle 配置的正式地址读取签名清单，并下载验证 1203 整包和从 1202 升级的增量包。Windows 交接文档已随标签和发行附件发布。[更新清单提交](https://github.com/NCFXZ/DearPing/commit/5bafa0a34f77a5cdd198224c3ff86fa377c6df7f) · [Windows 适配说明](https://github.com/NCFXZ/DearPing/blob/v1.2.2/docs/WINDOWS_1.2.1_TO_1.2.2.md)

## 2026-12-12 · Windows 1.2.2 功能对齐与测试

- **基线与范围（windows / shared / docs）**　按 [1.2.2 交接](WINDOWS_1.2.1_TO_1.2.2.md) 对比 `windows-v1.2.1`（`79521bf`）和 macOS `v1.2.2`（`4d1b220`）。工作区基线 `343f4f0` 相对后者只多一条进度记录。两端共用提醒调度、回执、Tauri 命令和 React 界面。保留 Win32、WebView2 和 NSIS，未改动 `macos/`。
- **版本与依赖（windows）**　将 `windows/src-tauri/{Cargo.toml,tauri.conf.json,Cargo.lock}` 的宿主版本同步到 1.2.2，`serde_json` 锁定 1.0.157，与共享核心和 macOS 校验值一致。Cargo 将 `cssparser-macros` 的 syn 引用解析为已有的 2.0.119，与 macOS 一致。同步 `windows/packaging/THIRD_PARTY_LICENSES.txt` 标题和依赖条目。
- **更新提醒（shared）**　Windows 的 GitHub 更新检查在暂存或展示通知时就清除了到期记录。此时重启又断网，原提醒无法再触发重试。`shared/tauri-core/src/updates.rs` 现在等用户答复、重新约定或确认无新版才处理期限。已有待显示或正在展示的更新通知时不重复检查。用真实 Tauri 调度和 JSON 存储对比修改前后，模拟版本响应、缓存和平台并加速定时等待。断网重启后恢复网络，原版重试 0 次，修复版在首个 60 秒重试点重新提示 1 次，下次不重复，重新约定三天后写盘成功。无更新时清除到期期限。macOS 的 Sparkle 路径未改。

| 交接项目 | Windows 实测及结论 |
| --- | --- |
| 长队列与重启 | WebView2 通过真实 IPC 在勿扰时先触发 1 条一次性提醒，再发送 50 条即时消息。另一组触发 53 条一次性提醒。磁盘各保留 50 个完整弹窗，其余分别保留 1 个消息 ID 和 3 条提醒时段引用。两组退出重启后解除勿扰，逐个核对 51 和 53 个不同 ID 并确认，再重启均无补弹。 |
| 稍后、暂停和改期 | 一次性提醒稍后 1 分钟后可见下次时间，暂停并重启，实际等到约 66 秒无补弹。已触发项直接恢复被拒，改期后启用，未来时间的手动暂停项可以恢复。 |
| 勿扰期间编辑 | 两条每日提醒到期后暂停一条，另一条从「会议室 A」改为「会议室 B」，解除勿扰只收到「会议室 B」。共享核心双服务验证旧快照不会复活已取消的通知。 |
| 延迟回执 | 两个同账号本地服务通过内存传输交换序列化快照，真实等约 60.5 秒再投递稍后回执。直接关勿扰及先重启再关勿扰都仅显示一次「稍后提醒」，保留原时段。确认后重放旧快照和延迟快照，再次重启无重复。 |
| 草稿和收件人 | WebView2 手选明天、切换模式、管理对象往返，正文、自己和日期时间保留，按保存按钮后核对落盘。隔离 Edge 另测已配对对象、解除配对和同 ID 换人，身份变化时阻止点击及回车提交，重选后可保存。 |
| 一次性时间 | 控制时钟在 09:00 打开、10:00 首选「某天」得到 10:30，跨午夜、伦敦夏令时回拨和当前分钟最后 1 毫秒通过。Windows 宿主接受当前分钟，拒绝上一分钟。 |
| 历史与翻译 | WebView2 使用隔离历史数据复测简中、繁中、英语及深浅主题。昵称里的「 · 回复 」和正文、引用末尾的「 · 稍后提醒」保持原样，系统标签跟随语言。历史省略时悬停文本完整，回复能回到正确对象并聚焦输入框。 |

- **快捷发送与窗口（windows / shared）**　WebView2 158.0.4370.61，系统缩放 175%。主窗配置 366×482，实际报告 367×483 CSS 像素，顶部窗口 520×308。普通通知保留独立 Win32 编辑框前台，临时测试组合键唤起快捷发送，可输入中文，Esc 后焦点归还。首轮辅助窗口被隐藏，修正为可见窗口后通过。实测自发只写入一条、关闭时输入框尚在退场便收到新消息，通知可见且无遮挡。隔离 Edge 另测通知先到和回执先到等 7 种交接顺序。输入法组词采用合成事件。
- **1.2.1 资料兼容（windows）**　核对 1.2.1 正式包 SHA-256 后，分别从两版 NSIS 提取主程序，先用旧程序写入隔离资料，再由新程序读取。设备身份、联系人、历史、1 条未读、1 条待发、稍后时间、快捷键、语言和主题均保留，自启状态一致。两条通知确认后再次重启未复弹。另在 `shared/core/src/service/runtime_tests.rs` 固化无新增字段的资料兼容和两组队列重启回归。旧版已丢弃且未留下记录的通知无法可靠恢复。
- **回归与构建**　前端 175 项、严格 TypeScript 与生产构建通过。Windows 锁定构建下的 Rust 187 项核心、17 项本地 MQTT、29 项共享 Tauri、15 项 Windows 测试通过，另行串行运行的 2 项 Win32 全局快捷键测试通过。Clippy 通过，保留 `platform_windows.rs` 既有一条 `chunks_exact` 建议。隔离 Edge 32 组场景、64 张截图，覆盖 418×534 和 366×482，两档缩放模拟及三语深浅色。证据在 `release-artifacts/qa-122/` 和 `windows/src-tauri/target/qa-ui-122/`。
- **本地测试包与待验范围**　锁定依赖构建 `DearPing_1.2.2_x64-setup.exe`，11,064,485 字节，SHA-256 为 `b7b84201aa0a1e83bdd359f2733b44fb24e20ffc51728af3007d205125cb3986`，未签名。已检查 NSIS CRC、x64 架构、两份许可文件及程序字节（仅 Tauri 包类型标记不同）。沙盒只做环境预检即关闭，未运行安装器、覆盖安装、卸载、在线更新或发布。尚未实测 Windows 虚拟桌面跟随、实体多屏重配与镜像、实时共享屏幕、原生 100% DPI、真实中文输入法、双物理设备或 Mac 原生宿主。Windows 使用自身的显示与焦点逻辑，尚无实测依据确认与 macOS Spaces 和重配焦点行为完全一致。

### 2026-12-12 · Windows 1.2.2 弹窗流畅度诊断

- **范围（windows / shared / docs）**　在本机用 1.2.2 测试包中提取的主程序和隔离资料做了 25 次通知采样，WebView2 158.0.4370.61，系统缩放 175%。Windows 普通屏和 macOS 共用 `PopupCard.tsx` 的解析弹簧。`shared/tauri-core/src/lib.rs` 目前只在启动时短暂显示透明空窗。记录的是弹窗 SVG 外形更新间隔，不能直接折算为显示器实际呈现帧率。本轮未在 Mac 上做同负载对照。
- **新资料首绘**　两轮新资料首次展开普通人物通知的最大更新间隔分别为 184.6 和 199.0 ms，第三次为 8.8 和 8.7 ms。第二轮跟踪到 GPU 进程的 Skia 渲染任务最长 174.3 ms，单次动画回调最长约 2 ms。尚未分离着色器编译、图层建立和滤镜绘制各自的影响。
- **角色预解码对照**　复用已预热的资料，每轮重启进程，交替测试小白和小金毛。正常按需加载时四次展开的最大间隔为 80.0、87.0、88.4、77.4 ms。在弹窗文档提前解码对应 SVG 并保留图像引用时为 26.6、8.9、8.8、8.9 ms。解码自身耗时 100–124 ms，适合移到空闲期。证据见本机 `release-artifacts/qa-122/motion-1797035435971/` 和 `motion-1797035499628/`。
- **后续验证**　预解码仅在隔离测试中执行，未修改应用代码或动画参数。后续可分别验证常用角色缓存与同渲染表面首绘预热，检查角色是否从正确帧起播、内存和后台功耗，以及是否出现闪窗或抢焦点。

### 2026-12-12 · Windows 1.2.2 弹窗逐项优化

- **基准（windows / shared / docs）**　同一台 Windows 主机，WebView2 158.0.4370.61，175% 缩放。每版使用两份全新隔离资料，启动稳定 4.3 秒后，依次自发首条、第二条、第三条、长消息、两个不同动物角色和紧凑通知。第二轮调换动物顺序。下文间隔均取每次展开期间 SVG 外轮廓更新间隔的最大值，起播延迟按发起自发至首次更新计算。该方法不测 DWM 实际呈现帧率。各阶段记录在本机 `release-artifacts/qa-122/measure-*`。
- **① 角色预加载（shared / Windows 弹窗）**　`popupPreload.ts` 空闲时准备至多三个内置角色，跳过自定义头像，减少动态效果时跳过动画。人物预解码图集。排除直接预解码动态 SVG 的试验版，因离屏 1.4 秒后小白从第 0 帧跳到第 92 帧。保留版本改为离线解析原始 SVG，`SvgCompanionFigure.tsx` 挂载时从零启动原有 SMIL。独立 Edge 测试四段素材 24 个同帧样本像素一致，首挂载和再次挂载共 40 次时钟采样通过。前端 175 项、类型检查和 Windows release 构建通过。
- **① 对照（base → s1b）**　动物角色的 4 次展开最长间隔从 90.3、84.5、74.8、88.4 ms 降到 27.8、21.5、19.4、28.5 ms，紧凑从 63.6、162.7 降到 11.4、19.2 ms。代价是 SVG 节点挂载和样式计算增加，4 次起播延迟中位数从 46.1 到 58.0 ms。新资料首条仍有 196.9、192.8 ms，第二条也有 186.1、192.8 ms 的停顿。
- **② GPU 预热（shared / Windows 弹窗）**　`PopupWarmup.tsx` 在原有不激活的透明窗口内，用内置人物画布、真实 SVG 裁切、阴影、文字和按钮逐档绘制展开及收回的滤镜。最终合成层用全透明遮罩隔离，无输入区域，不读通知内容。最多绘制 39 帧，前端以 2.3 秒兜底，`shared/tauri-core/src/lib.rs` 在 2.6 秒后检查空窗。真实通知、快捷发送、退出和减少动态效果会取消预绘。没有为通知增加等待时间。
- **② 对照（s1b → s2e）**　两轮首条最长间隔从 196.9、192.8 降到 17.9、31.1 ms，第二条从 186.1、192.8 降到 9.3、9.6 ms。首条超过 20 ms 的间隔共从 16 次降到 1 次。该轮系统响应波动较大，首条起播用时 69.1、111.5 ms，首次收回仍有 41.7、41.4 ms 间隔。单纯预绘空轮廓的试验未改善首绘，未采用。前端 175 项与生产构建通过，Edge 预热 39 帧完全透明，原动画 63 个采样的状态与截图一致。启动即发消息实测通过，启动即触发快捷发送在迭代期间有一次卡在初始帧，后续将对迟到的布局单独验证。
- **③ 首帧准备（shared / Windows 弹窗）**　`PopupCard.tsx` 在布局就绪后才允许 Windows 起播，复用消息、回复区、头像和快捷发送的首帧测量及 ResizeObserver 更新实际内容高度，避免每帧写入样式后读取高度。延迟返回原生布局时，旧分支会消耗起播标记，普通通知和快捷发送进度均停在 0。现在两项均到达 1，输入区宽度 448。另把 SVG 节点转移与不参与内部绘制的模糊变量隔离放在空闲期。未改实际弹簧、曲线、时长、轮廓、模糊、阴影、角色帧或帧率。
- **③ 对照（s2e → s3）**　每版 14 次展开，逐次最长更新间隔的中位数从 16.45 降至 10.4 ms，超过 20 ms 的间隔数从 7 降到 5。普通第二、第三条和长文的样式重算次数中位数从 129.5 降到 86，动物角色约 1 秒采样的样式重算耗时中位数从 199.87 降到 59.24 ms。首条的最长间隔反而从 17.9、31.1 到 36.2、58.7 ms，不能据此认定每种场景都更快。各阶段完整数据见本机 `release-artifacts/qa-122/windows-popup-122.csv`。
- **视觉及逻辑回归**　最终版同资源、同时间点的 63 组动画参数、位置、命中区与截图均与原版相同，预绘 39 帧透明度全零。SVG 四段动画的 24 个同帧样本逐像素一致，40 次起播采样最大偏差在截图请求中点的 19 ms 内。前端 175 项、TypeScript、Windows 生产构建、Rust 248 项和串行 Win32 热键 2 项均通过。隔离 Edge 的 32 个界面与交接场景通过，覆盖 418×534、366×482、三语、深浅色。使用隔离资料验证启动即触发普通通知和快捷发送均可正常展开、收起，预热层无残留。
- **四版交替复测与交付（windows / docs）**　再用 8 份隔离资料，按原版至最终版及逆序各跑一轮，每份测前三条和一种动物，最终版从 NSIS 提取。合并分步测试共 88 次展开及收回，每版 22 次。逐次展开最大间隔的中位数依次为 86.45、72.80、17.40、11.80 ms，超过 20 ms 的间隔数依次为 56、47、12、9。首条中位数从原版 177.05 降到最终版 42.75 ms，第三项高于第二项的 31.95 ms。最终版 4 次首条均有超过 20 ms 的间隔，收回仍有 7 次超过 20 ms。合并起播延迟中位数从 55.65 到 104.25 ms，单看同一时段交替复测为 104.45 和 106.90 ms，不能确认起播提速。证据见 `release-artifacts/qa-122/windows-popup-122.md` 和同名 CSV。
- **最终测试包**　Windows x64 NSIS 为 `DearPing_1.2.2_x64-setup.exe`，11,065,537 字节，SHA-256 为 `992d2afc2359fa56f5199e99ada73d6a5ee9cbee296e465b6b13c5685153cb0a`，取代上述优化前测试包。已校验 CRC、架构、许可文件和主程序字节。提取后验证语言、主题、草稿、历史回复、快捷发送和退场来信。首次前台测试的辅助编辑框未获焦点，待程序启动稳定后独立复测，普通通知保留前台，测试快捷键聚焦输入框，Esc 恢复原窗口。没有安装、签名、发布、使用虚拟机或修改 `macos/`。尚未测量 DWM 呈现、后台能耗和其他 GPU、缩放与刷新率。

### 2026-12-12 · Windows 1.2.2 弹窗第二轮优化试验

- **范围（windows / shared / docs）**　以此前优化包为本轮基准 r0。在同机 175% 缩放、隔离资料与本地自发下，每版按上轮两组七场景比较。保留原动画的弹簧、滤镜、时长及角色素材。时间指标均按每次弹窗 SVG 路径更新计算，不能代替显示器呈现时间。证据保存在本机 `release-artifacts/qa-122/`。
- **① 精确预绘（已回退）**　`PopupWarmup.tsx` 分别按 60 Hz 及滤镜段 120 Hz 采样原始弹簧和独立内容曲线，透明预绘短文、长文及紧凑三层。基准前两条最长间隔上限 44.3 ms，r1 和 r1b 分别出现 80.4 和 85.0 ms，首次收回改善到 18.4–20.6 ms。再试 39 帧原预热加 21 帧重点采样 r1c，首次展开 16.7、41.6 ms，另一次跟踪在补绘前到达预热上限，首次展开与收回各 37.7、41.6 ms。后两版分别验证 85、60 帧全透明，63 个可见时刻均与原版相同。没有稳定改善，恢复本轮开始时的 39 帧预热，不延长后台工作。
- **② 分开更新内容图层（保留）**　仅 Windows 的 `PopupCard.tsx` 将相同的模糊值直接交给已有头像、标题、文字、按钮和快捷发送图层，不再每帧通过父层变量影响整棵子树；轮廓、阴影、角色时钟和可交互区域仍实时更新。r0 → r2，常规通知的样式重算时间中位数从 37.15 降到 18.58 ms，动物从 60.20 降到 40.16 ms。14 次展开的最大间隔中位数从 12.15 降到 10.95 ms，超过 20 ms 的间隔两版均为 5 次，收回从 3 次变为 4 次。前端 175 项、生产构建及 63 组动画状态和像素对照通过。
- **③ WebView2 可绘制时开始（保留）**　`api.ts`、`PopupCard.tsx` 和 `shared/tauri-core/src/lib.rs` 在 Windows 从隐藏唤醒时使用一次性票据，在弹窗布局就绪且能运行帧回调后放行，原 24 / 95 ms 转为超时上限。分别 6 次唤醒，布局到通知事件中位数从 r2 的 35.30 降到 r3 的 11.00 ms，均只触发一次。14 次展开的最大间隔中位数从 10.95 降到 9.70 ms，超过 20 ms 的展开间隔从 5 到 4 次，收回均为 4 次。长文收回在约 190 ms 仍有 25–28 ms 停顿。前端 175 项、Tauri 30 项、63 组动画状态及像素、启动期间的通知及快捷发送通过。两轮发送前期的耗时也有波动，不能将全部起播差值归给可绘制信号。
- **④ 退场后释放内容（已回退）**　仅 Windows 通知将透明且已禁用的内容保留到外框收完，快捷发送及紧凑切换照旧。r3 → r4 分步测试收回最大间隔中位数从 9.95 到 9.55 ms，超过 20 ms 的收回间隔从 4 次到 3 次。63 组画面像素全部一致，6 组有透明子节点的预期差异，未发现焦点、输入、其他动画状态变化。交替顺序 r3、r4、r4、r3 再测 4 份新资料，每份连续发 3 条长文。两版长文各 6 次收回都出现 2 次超过 20 ms 的间隔，最大间隔中位数分别为 9.65、9.75 ms，恢复原卸载时点。最终保留②③，有可重复的计算和起播收益，依用户条件未启用或试验 Windows 原生合成。
- **送达顺序（shared）**　检查③的边缘情况后，将 Windows 唤醒后的最终校验和发送放回处理显示、替换和撤回的同一 UI 线程，若唤醒时显示条件变为受限则复用原有暂存流程。前端与 r3 一致，原有隐私设置及 macOS 通知时序不变。
- **最终安装包交替复测（windows / shared / docs）**　r0、最终包、最终包、r0 各用独立资料，合计 20 次，另有 98 次分步及 24 次退场复测。两版各 10 次，发起通知到首帧的中位数 52.60 → 24.85 ms，布局至通知事件 32.75 → 8.55 ms，常规样式重算 30.74 → 15.56 ms。展开最大间隔中位数 9.30 → 8.85 ms，首条 30.35 → 31.20 ms，收回最大间隔中位数 12.15 → 12.25 ms。超过 20 ms 的间隔展开 3 → 4 次、收回 4 → 3 次。响应提速可以复现，播放中长间隔未见稳定下降。详见本机 `release-artifacts/qa-122/windows-popup-122-round2.md` 及同名 CSV。
- **验证与交付**　前端 175 项、Rust 249 项、两项独立 Win32 热键用例通过。第一次 Rust 测试与 Vite 重建同时读取资源导致缺图，待构建完成后重跑全套通过。Clippy 只报告已有 `chunks_exact` 建议。32 组 UI、64 张截图，63 个动画时刻逐像素与状态一致，39 帧预热全透明，延迟布局、启动期间通知与快捷发送通过。隔离验收中，推迟帧回调 150 ms 后仍按超时送达，迟到和重复回调没有重发。安装包提取程序的草稿、语言主题、历史回复、快捷发送和退场来信通过。首次前台用例的编辑框未获焦点，单独复测普通通知不抢焦点，快捷键聚焦及 Esc 归还通过。新版 Windows x64 测试安装包共 11,081,277 字节，SHA-256 为 `5d0abfff99e1ad6c6124b1b36e65f5d568283fcd600f264fba9225f81ffbaff6`，取代本轮基准包。已核验 CRC、架构、许可文件及主程序。未安装、签名、发布或修改 `macos/`，未测显示器最终呈现和 Mac 实机。
- **2026-12-12 手动体验（windows）**　用最终包提取的 1.2.2 主程序打开独立的「动画测试」资料，确认「心念」主窗口可见且响应正常。测试资料关闭同步、开启通知自动展开，供本机给自己发送消息体验。

### 2026-12-12 · Windows 1.2.2 全量回归与发布准备

- **清理与审查（windows / shared / docs）**　清除自动化 WebView2 缓存、临时浏览器资料和旧实验程序副本，首批约 1.20 GB。保留手动测试版及其资料。核对命令权限、Windows 关闭请求、配对撤销、过期回执、调度时间边界、文案、交互及锁文件。清理 `updates.rs` 中无调用方使用的下载返回值。
- **修复（shared / windows）**　修复系统关闭快捷发送后不能再接收通知、解除配对残余稍后和溢出标记、一次性提醒边界、连续添加每日时段重复及最后一行不可见。补齐错误提示和引用原文，新增队列、调度、唤醒、时段及三语回归。Windows 保留原通知动画。验证过程及剩余限制见 [Windows 1.2.2 验证记录](RELEASE_VALIDATION_1.2.2.md)。
- **结果与版本**　前端 181 项、Rust 253 项、38 组 UI、70 张截图和 63 个固定动画时间点通过。默认全局快捷键被手动测试版占用，冲突测试及替代快捷键焦点测试通过。最终未签名 x64 安装包 11,079,818 字节，SHA-256 为 `8808f2aeaf11e4763f44e47a7b61568e7298231dec9b13205f6e7313b3038b82`。本次按要求将源码提交到 main，沿用既有 v1.2.2 发行并保留标签指向及 macOS 资产，只添加 Windows 安装包和独立校验文件。
- **另一端待同步事项**　未修改 macos/，Mac 需在下次构建复测共享调度、解除配对、每日时段及文案。
- **发布后复核（windows / docs）**　2026-12-12 通过 Git CLI 推送源码 `82f4533`，用 gh CLI 在原有 [v1.2.2 发行](https://github.com/NCFXZ/DearPing/releases/tag/v1.2.2) 追加安装包和校验文件。原 5 个附件的编号、名称、大小和摘要不变，标签仍指向 `4d1b220`。两份新增附件重新下载后与本地哈希一致。旧版 1.2.1 内置更新器下载并校验通过，1.2.2 显示已是最新版本。手动测试版退出后，默认热键注册与替换冲突两项均通过，合计 Rust / Win32 255 项、前端 181 项。已确认无残留实例，未重新启动。

### 2026-12-12 · 仓库首页双语介绍（docs）

- **内容**　`docs/README.md` 使用居中的双心图标、标题和中英文简介。移除「负责任使用」提示框和语言分区标题，中英文正文以分隔线隔开，均从主要功能开始，随后介绍使用步骤和数据隐私。中英文下载入口均指向 GitHub Releases 列表页，移除版本说明、构建命令和验收记录。
- **验证**　本地检查浅色、深色两种外观下的桌面与窄屏排版，图标和标题均居中，页面无横向溢出。下载页可访问，包含 Windows 和 macOS 安装包。无应用代码变更，另一端无需适配。
