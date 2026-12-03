# PROGRESS.md — DearPing（心念）开发进度

记录项目的阶段性进展、已完成任务及跨平台待同步事项。每次完成任务后须及时更新本文件。

---

## 当前状态

- **阶段**：Windows **1.0.0** 已完成全量回归、隔离安装 / 卸载验收及 GitHub 源码 / 安装包发布，实际下载资产哈希回验通过；最新范围和限制见 `RELEASE_VALIDATION.md`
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
- [ ] **[macOS 端待同步]** 在 macOS 环境下新增 `macos/src-tauri/`（仅需实现 `MacosPlatformAdapter`：Menu Bar 定位、刘海屏 `NSPanel` 置顶悬浮与 `SMAppService` 开机自启，直接复用 `shared/core`、`shared/tauri-core` 与 `shared/ui`）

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
