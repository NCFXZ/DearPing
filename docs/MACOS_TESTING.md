# macOS 1.1.0 全面测试记录

## 2026-12-04 · Apple Silicon 1.1.0 发行验收

本轮在 macOS 27.2.1（26B131，arm64）验证共享核心、Tauri 宿主、界面、AppKit 和发布安装包。最低部署版本为 macOS 13。全量 Rust 与 MQTT 测试 168/168 通过（128 项核心、14 项回环 MQTT、9 项 Mac 宿主、17 项共享宿主）。前端 147/147 通过，两组均无跳过。Windows x64 继续使用 v1.0.0。Windows 的差异、可复现步骤及升级交接见[逐项说明](WINDOWS_1.0.0_TO_1.1.0.md)。以下较早的记录用于追溯当时的测试版本。

### 工作区与构建

清除独立核心 Cargo 构建缓存（Cargo 报告 8,256 个文件、1.6 GiB），以及根 Vite 缓存、Finder 元数据和两个安装背景中间文件。安装背景 HTML、测量 JSON 改在打包临时目录生成。依赖锁文件、源素材、运行中开发实例的资料与测试证据分别保留。干净目录执行 `npm ci` 后的生产构建与工作区 `dist/` 逐文件一致。生产前端排除了头像与设备实验室入口。

### 安全、边界输入与依赖

本轮重测消息去重、跨联系人回执归属、迟到或无效的配对数据、房间撤销、写入失败回滚、头像校验和更新来源校验。状态文件在 Unix 上以 `0600` 权限保存，并发写入各用一个临时文件。旧实现打开指向其他文件的 `state.json` 时可能改动目标权限，遇到断链时可能生成新身份。现在载入或保存都检查资料项，拒绝符号链接和多重硬链接。修复旧文件权限前先确认内容有效，再核对打开的文件与路径是否仍指向同一项。安装包同时接受了测试资料和调试入口检查。

`npm audit --include=dev` 核对 134 个依赖，返回 0 条漏洞。OSV 覆盖三份 Cargo.lock 的 473 个不同 crate 名称与版本组合（核心 164，macOS 463，Windows 473），唯一命中为 Chrono 0.4.45 停止维护的 INFO 公告，目前没有已修补版本。[RustSec 公告](https://rustsec.org/advisories/RUSTSEC-2026-0543.html)

发行文件清单共 313 项。对其中 226 个文本文件检查常见凭据和私钥格式，命中 0 项。清单也排除了运行资料、开发用配置、编译缓存和安装包。

### 稳定性、错误恢复与代码审查

- MQTT 在隔离资料和回环 TCP broker 上处理好友申请、解绑及自己的设备同步。14 个集成用例额外重复 10 轮，140/140 通过。8 项调度测试在 UTC、纽约、伦敦、上海、阿皮亚五个时区独立运行，40/40 通过。8 项状态存储测试另外重复 12 轮，96/96 通过。
- 修复了无其他设备或联系人的本机提醒会在 MQTT 断线重连后被收回的问题。删除正在显示的提醒时，写盘成功才撤下弹窗，失败可以重试。隐私轮询只读取所需状态，避免每 250 毫秒复制整份历史、联系人及头像。
- 好友与设备同步、错误恢复、更新器、Tauri 命令、AppKit 资料锁、显示与退出路径均经过代码审查。调试宿主识别真实资料目录的符号链接，且在取得实例锁后才启动诊断。CLI 的 6 个路径和锁竞争场景通过。核心 Clippy 退出 0，保留风格及类型大小提示；宿主和原生 Clippy 按警告作错误运行，另做 Clang 静态分析。
- 原生窗口经历 1,200 次显隐、命中区更新和恢复；后半段窗口与子视图数量稳定，宿主 RSS 增长 80 KiB。ASan/UBSan 另跑 300 次。刘海、普通和胶囊三种顶部形态分别核对 375、375、374 帧，内置刘海屏额外完成 128 条消息的逐条确认。两个正常退出入口均约 0.592 秒完成收回。普通屏和胶囊在同一台机器上通过几何夹具验证。

### 英文翻译、界面与交互

- 最终 UI 用例覆盖三语词条、历史格式、默认预览、头像、弹窗交接和表单。中文输入法确认候选字时会误发、慢速发送完成后会清空下一条草稿，这两项通过同一组浏览器断言分别在修前、修后验证。9 项断言中修前 8 项失败，修后 9/9 通过。
- 历史记录里的旧占位语不再混入英文。英文界面的内置预览显示 “Remember to drink water!”，用户输入的同文中文消息保留原文。检查了简体、繁体及英文在浅深主题下的文字、菜单、键盘焦点、滚动和禁用态。
- 使用 §14 清单逐屏复核。WebKit 有 116 张场景截图（77 张 418×534 主窗，39 张 520×224 通知）。Chromium 检查了 171 个独立场景，其中 22 个因后台动画节流在单个活动页重跑通过；另有 72 个 366×482 Windows 原生边框布局模拟。Windows WebView2、DWM 与真正的 Windows 输入法仍需独立验收。[设计自检清单](UI设计规范.md#14-新增--修改-ui-自检清单)
- 共享检测能力不足时的设置提示改用三语系统能力说明。完整设置页另测 3 种语言 × 2 种主题 × 2 种能力状态，共 12 个场景。最终生产资源为 `index-aMJqcjW-.js` 和 `index-E3ozC-Ur.css`。与原生界面矩阵所用版本逐文件比对，JavaScript 和图片字节一致，CSS 只更改了两项安装窗口专用尺寸。

### 主副屏、镜像与远程共享

- 扩展桌面时，通知跟随系统主屏。菜单栏小窗仍可在点击它的屏幕打开。几何测试切换主副屏顺序、负坐标和主屏位置，同时覆盖仅两块副屏彼此镜像的情况。
- 任意显示器进入镜像时都隐藏通知。Apple 屏幕共享服务有远端观看者且用户开启共享保护时也会隐藏。镜像、远端共享和勿扰交叉切换的 10 项宿主断言全部通过，包括保留原提醒以及最后一项限制解除后的恢复。
- 在真实 AppKit 宿主中使用 ScreenCaptureKit 只采集测试程序自己的窗口，最终宿主采到 4 帧时同一条未读通知仍可见。独立采集测试另跑了 5 轮，每轮 16 帧，均未误判为远程共享。显示拓扑和远端连接切换使用可控测试输入。物理外接屏和真实远端观看者仍待设备实测。第三方会议软件的共享无法普遍识别。[系统信号与复验步骤](../macos/SCREEN_COMPATIBILITY.md)

### 安装方式与验证边界

DMG 安装背景为 660×280，暖灰底配白色圆角卡片。背景正文字符数为零，只有一个方向箭头。Finder 显示可以拖动的应用图标和真实「应用程序」链接，沿用系统标题栏和文件名。打开安装包后，将 `DearPing.app` 拖入「应用程序」。发行包启用 hardened runtime，采用 ad-hoc 签名，未经 Apple 公证。

最终镜像 `DearPing_1.1.0_aarch64.dmg` 为 12,895,896 字节，SHA-256 为 `199b9ce4d0ba498cb02168f1b83c2ad5499e2c0ac5f6e319cf0fc69fb9d1635f`。只读挂载后核对了真实 Finder 窗口、两个图标位置及背景摘要。从该镜像复制到临时「应用程序」目录后，签名、架构、最低系统版本及许可文件均通过检查。应用持续运行、拒绝同资料重复启动，退出后重启保留设备身份。

发布后使用匿名连接重新下载 [v1.1.0](https://github.com/NCFXZ/DearPing/releases/tag/v1.1.0) 的 DMG、校验文件和源码。安装包字节数及 SHA-256 与本地一致，313 个源码文件与标签提交 `165cbe8` 逐项一致。Mac 1.0.0 的更新查询选中该 DMG，Mac 1.1.0 和 Windows 1.0.0 均未提示升级。12:06 UTC 核对本轮临时亮屏断言已释放，系统电源配置与测试前一致。

已知在实际点击墙纸进入「显示桌面」时，通知收回仍可能顿挫。其他机型的热插拔、真实 Windows↔Mac 公网双机、物理睡眠唤醒、数天持续运行及系统全新账号首次登录启动仍需对应条件。[已知问题](../macos/KNOWN_ISSUES.md) · [屏幕兼容性](../macos/SCREEN_COMPATIBILITY.md)

本机留存的证据位于 `release-artifacts/v1.1.0-final/`、`release-artifacts/v1.1.0-display/`、`release-artifacts/v1.1.0-native/` 和 `release-artifacts/v110-qa-ui/`。这些目录含运行记录，源码发行排除了它们。

## 2026-12-03 · 当时暂停发布的本地测试版

- **交付**：1.1.0，资源 `index-BGG6OmOk.js` / `index-g7T8PKU8.css`，debug SHA-256 `ce9eb44d0ff84ca5a986ab518e55f05215b4a19e25fe1bef3456daaa51a9f562`。只处理恢复小金毛原动作、通知替换复用收回；不提交、推送、上传安装包或发布。
- **小金毛**：撤销此前反排和重新插值的动作，idle / still 与 Git HEAD 原始素材逐字节相同；完整保留124帧、60fps、原顺序、镜像及2.0666667秒周期。idle SHA `be8d944b1d2d52b45f6ad0e391b4baf9140919102f0ae8c535653d3c403ce8a6`，still SHA `dadb546f1a305b908c7b797c965f6ac00f0c863ab1133fda1503fa05bfa8797e`。没有合入临时透明混合候选。原素材内部模板跳变及循环观感仍需后续核验，本轮恢复原动作不能视为已证明卡点修复。
- **新通知替换**：Mac完整或半展开的旧A收到fresh B，走与「知道啦」相同的closing / 单标量收回轨迹，A到origin并完成后才挂载B；关闭期间紧凑文字始终隐藏。A保留未读，fresh marker防止A立即反抢；动作、菜单、退出、身份及事务守卫保留，Windows原排队行为保持。
- **验证**：139项UI、strict TypeScript/noUnused及debug编译通过，独立只读二审无发现。原生真实核心测试包括ACK参考和无外部点击的新消息替换，共266帧，半/全内容同时可见0帧；两轨迹按相同标量拟合最大尺寸残差0.060pt。A完成收回后13ms才出现B首帧；两条均未读，A在B之后保留且不会抢回。测试均使用独立资料，未向真实联系人发送消息。
- **证据与边界**：`release-artifacts/release-1.1.0/final-two-fixes/quiet-rerun/`。前次运行B确已完整展开入场、随后被另一次收回操作转为紧凑，未把该次超时记为通过；加入被动输入日志后，在无其他GUI测试的一轮中全部通过，`inputs`为空，未屏蔽合法外点或强制B保持展开。原桌面卡顿DP-MAC-001继续按用户要求跳过。
- **运行**：最新二进制已以原隔离资料 `release-artifacts/macos-profiles/default` 打开，PID19353持有资料锁。诊断日志和无阴影开关关闭；临时亮屏保持收尾释放，不改系统电源设置。当前源码未上传，Windows文件未修改；另一端需在Windows环境重建共享UI后回归。

## 前轮三处定向修订（历史测试版，已由上节覆盖）

- **交付**：1.1.0，资源`index-COTHtMDT.js` / `index-DwCxiUc8.css`，debug SHA-256 `1a97f9c4d3bebaf947af98fdec56b121e1b1da9904754a5286dc3c96ad40379c`；仅处理本轮通知换条显隐、鉴权文字对齐及新增的小金毛待机循环，未打包/发布，Windows文件未改。
- **完整通知交接**：Mac新身份进入前同步隐藏旧compact，camera/普通compact节点在JSX默认opacity0，避免新挂载节点在第一帧回调前默认可见；正常半展开→点击的交叉淡入仍保留。修前未稳定复现用户原截图，确认了新DOM挂载前opacity1的防护缺口，不宣称已证明原截图唯一根因。10场独立WK、1004个B帧compactOpacity0；最终真实宿主4场（auto-full / compact点击full，各ack/snooze）经实际收B排队、生产按钮handler、核心IPC、B首次提交及后续帧，共70个B样本compactOpacity0，消息身份/回执/未读和非激活面板均通过。首次快测因fixture把mode错误传undefined超时，已修正参数并在新二进制重新通过，不当作产品失败或成功证据。
- **鉴权文字对齐**：恢复leading的−8px光学偏移，文字回到16px内容线；仅含该按钮的设置滚动区左借12px并等量补padding，容纳完整胶囊与3px焦点环，其他控件和右条槽保持原线。418×534独立WK中英×展开/收起4张截图通过：卡片x26，文字x42，胶囊x34，滚动视口x30；恢复默认文字右缘与输入框右缘x376一致，无横向溢出。
- **小金毛待机循环**：原118→119有轮廓模板硬切，92px矢量栅格均差3.861/255。仅将原帧重排0…58、57…1，116帧/60fps（1.9333s），保留原路径、镜像、viewBox、still及其他clip；避开硬切并在首次相同极值回程，不重复端点。修后115→0及0→1均差0.0301/255；转折两侧保留原相邻帧同幅步进。实际WK `<img>` 6.2s/373次rAF，最大19ms；3次循环端点、4次转折各占1采样，无额外停留。GIF以20ms量化展示帧序，非真实60fps录屏；真实时序另有WK原始记录。
- **验证**：136项UI、严格TS/noUnused、production build及Clang/diff检查通过。本轮未重跑无改动的核心全量Rust/安全审查；前轮记录保留，已知桌面卡顿未继续处理。
- **证据**：`release-artifacts/two-ui-fixes-review/final-report.json`；`auth/after/`、`full-swap/`及`goldie/`分别保存截图、实际交接帧和循环GIF/像素/时序；可复用交接fixture为`shared/ui/tests/fixtures/popup-expanded-replacement.browser.mjs`。正常入口沿用原隔离资料，修复版PID1998已重启并持有profile锁；临时亮屏保持已于23:06 UTC释放，pmset确认无本轮caffeinate及显示器闲置保持断言，未改电源设置。

以下为前轮结果与历史边界。

## 前轮：输入、语言切换、控件与菜单栏前心配色

- **交付**：1.1.0；`index-Dcbnmzv_.js` / `index-DcZCfO3X.css`；debug SHA-256 `738c242155793853b5298fb0adaad87e5b717d88534ad460ccdfdfe4f790b42f`。未打包、安装或发布，Windows目录无改动。
- **菜单栏勿扰**：取消月亮，复用原双心的两片矢量轮廓；仅前心使用浅/深色`--dnd`，后心保留系统template颜色，关闭恢复原图。实际宿主浅色/深色/选中检查通过：image22×22pt、item38pt均不变，前心mask与原glyph完全重合，点击仍由同一`TaoTrayTarget`接收。独立截图sRGB采样前心紫色、后心无紫色；100次切换不增子视图。首次宿主检查误把原生框架接收层当成遮挡，已修正断言并在新二进制重跑通过；旧二进制测试目录明确标为stale，不作当前证据。
- **窗口拖动**：通知仅在实时可见外壳/菜单区域接收鼠标，外部发起的拖动全程穿透。真实WK命中under/panel/under与用户实际拖动反馈均通过。前端输入区域串行合并、清空屏障与原生有限值/边界校验覆盖隐藏、换条和关闭。
- **语言切换**：Mac弹簧目标跟随已重测的当前布局更新，从当前姿态重新定向；同一通知ID连续中→英→中，三形态半展开/全展开/菜单共9场景无截字。半展开宽度plain235→280→235、notch352→397→352、capsule267→312→267；未缩小字号。Windows旧路径不变。
- **通知过渡/菜单**：自动全展开首帧和新消息替换收回阶段同步隐藏compact内容，避免两套文字叠加；6个动态WK场景覆盖自动入场、4种替换组合和菜单。非激活面板通过原生指针与一次测量的行矩形更新悬浮态；实际5行依次唯一高亮，离开清空，点击外壳下方第5行成功延迟120分钟并保留焦点/正确消息身份。
- **主窗控件/滚动**：实际滚动区预留4px轨道及内容间距，fit与overflow不横跳；下拉菜单按用户要求取消额外预留。Mac开关thumb恢复padding-box；鉴权展开按钮取消导致裁切的负边距；主按钮在渐变下保留实色底，避免hover第一帧透黑。上下渐隐按距端点连续变化，主窗24px、通知16px；底部内部16px留白及固定按钮保留。
- **已知问题**：真实点击墙纸进入“显示桌面”时通知收回仍顿挫，关闭SVG阴影的对照版也未解决；用户明确要求先跳过，记为[DP-MAC-001](../macos/KNOWN_ISSUES.md)。恢复正常阴影，未继续实验，也不以DOM/自动录制顺滑声称此问题已修复。

### 最新验证与证据

- 151项Rust通过（114core +14本机MQTT +16host +7Mac）；最后前心变更后定向7Mac重跑通过。135项UI、strict TypeScript/noUnused、production build通过；最终Clang/diff检查通过。原先安全、稳定性、对抗和翻译审查的范围/边界见后文，不把当前定向复验写成全部硬件认证。
- 正常阴影下三形态原生完整流程1118帧（notch373 / plain373 / capsule372）及运动核验通过，悬浮至少2秒、外点保留未读、再次展开、确认直接消失、替换和延迟均覆盖。plain/capsule模拟、本机notch实际安全区；这组录制使用前心变更前的相同通知逻辑，当前菜单栏外观以最新DND定向宿主截图为准。
- API/system退出动画分别0.759/0.756秒，进程退出0.772/0.765秒，真实完成token与未读保留检查通过，非2秒兜底。
- 最新前心实际截图：`release-artifacts/dnd-front-heart-review/host/dnd-double-heart-{light,dark,highlighted,off}.png`及`native-host.json`；独立像素/原轮廓对齐在同目录`../native/`。语言切换、控件、按钮首帧分别见`popup-locale-review`、`control-visual-review`、`primary-hover-review`；汇总`mac-final-review/final-report.json`。
- 清理448个未被当前HTML/JS/CSS引用的编号生成副本（362125936字节），保留原资源、源码和用户资料；清单`mac-final-review/front-heart/generated-cleanup.json`。正常测试入口使用原隔离资料，关闭诊断日志和无滤镜对照开关。测试中的临时亮屏断言未改电源设置，已于22:43 UTC释放；`pmset`确认无本轮caffeinate及防显示器闲置熄屏断言。最终测试版PID95454沿用原资料运行，profile lock确认持有。

以下为前轮记录，旧资源、月亮标识及待反馈文字均以本节和已知问题记录为准。

## 前轮屏幕适配、桌面恢复、纯黑底与连续渐隐

- **交付资源**：`index-BrEb272i.js` / `index-CYGql8Is.css`；版本1.1.0，debug二进制SHA-256 `fe1248ac276ffab3d9bf37a79e7eeba597b7657d6e717137f3177b36092ea216`。原测试资料保留，修复版已重新打开；无打包、安装或发布。
- **屏幕适配依据**：原生从每块屏的`NSScreen.frame`、`safeAreaInsets.top`、`auxiliaryTopLeftArea/RightArea`计算刘海宽、高、中心和安全带，不以Air/Pro型号写死尺寸；普通屏自动选择plain。现有36组原生几何和80组UI相机组合及本机刘海实测，不代表逐台Air/Pro认证。胶囊布局/动效已实现，但当前需显式选择或模拟；公共安全区API未提供相机轮廓，不宣称已自动识别真实胶囊硬件。显示中热插拔异宽相机屏的UI几何更新仍待完善/实机回归。
- **桌面恢复修复**：Mac原先将每帧elapsed截为最多25ms，系统停帧会丢时间、拖慢剩余收回。现按相同CSS弹簧k/c解析推进真实elapsed，时间戳归属flight，同目标effect重建也不丢时；不调整响应/阻尼/内容曲线，Windows旧积分保留。原生通知面板alpha显式为1，关闭AppKit额外推断动画，补齐popup自己的occlusion/Space/wake恢复，不重载、不抢焦点、不改Stationary。独立原生测试模拟公开通知路径，不冒充真实点墙纸触发WindowServer效果。
- **勿扰月亮**：8pt放大为12pt，独立令牌`--menu-dnd-badge-size`复用`--sp-12`；仍内叠原双心右下角，沿用浅/深紫色，真实菜单占位38→38pt，原image宽22→22pt，关闭后隐藏。
- **纯黑底**：用户截图半展开空白区域12000个像素及既有全展开样本1400个像素原已纯黑，不把反馈误记为已证实半透明。Mac声明层进一步明确`--island-camera-fill`、fillOpacity1，并不生成Windows旧渐变/rim；半/全/过渡保持纯黑。最终独立WK六种半/全状态每种160/160壳内样本为RGBA(0,0,0,255)，检查祖先opacity/mask/backdrop；有意的抗锯齿和阴影边缘不在纯黑采样区。
- **上下滚动渐隐**：按用户明确选择加宽上下范围，所有主窗实际滚动区域16→24px，通知长文保持16px。上下强度随距边界的隐藏内容连续变化，不再跨1px就切换整张mask；到端点/弹性越界该端恢复完整可见。极短视口把每端范围限制到半高，避免渐变stop交叉。标题/固定按钮不蒙版；16px内部底留白不变。mutation observer忽略popup SVG/home/头像外部每帧style，避免为遮罩重复全树测量。

### 本轮验证

- Rust149、UI123项通过；strict TypeScript/noUnused、production build和diff检查通过，Windows文件未改。MQTT回归使用本机临时broker及隔离资料，沙箱禁止监听后在已授权的本机测试权限下重跑全过。
- 13个独立WK场景0错误：6种半/全纯黑、3种真实主线程阻塞300ms恢复、设置/形象/通知滚动边界、32px短视口。解析弹簧单测另覆盖60/120Hz、0.6/1.25/2秒与三种阻尼。六场黑底采样的实际衬底为彩色预览壁纸；原raw metadata误标品红，保留原日志并在verified manifest/results纠正。
- 原生12pt徽标深/浅/高亮各252紫色像素，template/点击穿透/占位保持；模拟occlusion/Space/wake后WK继续tick，source仍隐藏、焦点不变，Clang无诊断。NSWindow模型alpha1不等同测量WindowServer瞬时合成alpha。
- 最终宿主三形态流程1118帧（plain373 / notch372 / capsule373）及运动核验通过：悬停、外点保留未读、换条、确认/延迟、0影末态均回归。普通/胶囊为模拟，本机刘海为真实安全区。
- API退出收回0.754s、退出0.768s；系统退出收回0.759s、退出0.773s。两路径真实完成token、未读保留、末态与时限检查通过，不以2秒兜底作成功。
- 用户后续确认真实“完全展开后点墙纸显示桌面”仍卡顿，前轮自动长帧/恢复测试未覆盖此问题；继续排查，不能据前轮测试宣称修复。前轮亮屏断言已释放；新一轮按最新要求重新使用临时`caffeinate`，结束释放，未修改电源设置。

证据入口：`release-artifacts/desktop-badge-review/`、`black-surface-fix/{results.json,verified-manifest.json}`、`macos-flow-review/`、`macos-quit-review/`。下面为更早记录；当前资源与菜单栏标识以上方最新修订为准。

## 前轮动画、徽标、滚动和退出修订

- **当前资源**：`index-BpMEQ0K9.js` / `index-CrYfuCiF.css`；二进制SHA-256 `47fc09e45b9a974fce93cbfb914abc031bdc5d9a1b8d9ef11a7dd4632e858aad`，版本继续1.1.0。修复版已以原隔离资料运行，按用户要求保持亮屏功能关闭。
- **入场轨迹**：等实际文字/内容尺寸测量就绪，再从物理边框/相机原点沿一个frame进度同步改变位置、宽高和圆角；移除Mac旧95ms DWM等待，避免临时fallback先下后横。
- **阴影与收回**：实际滤镜透明度连续降到0，SVG黑壳保持不透明。发现并修复:root继承custom-property提前固化fallback导致computed filter仍为0.7的问题；进度表达式移到SVG作用域，验证读取真实computed filter而非只看dataset。Mac不再固定440ms切断native窗口，改为UI收敛回执后隐藏，2s仅作失败兜底。
- **新通知**：Mac半展开A时新的B到来，事务保存A到未读队列，A先收至原点再显示B；纯运行时fresh marker只在真正新入队时设置/成功后消费，防旧A来回抢占。已全展开阅读态继续既有队列行为。相同id的occurrence、过期expected、预览/DND/共享/写盘失败均有core回归，Windows不自动调用新换条API。
- **正常退出**：设置/菜单退出及系统NSApp terminate都等收回后结束，不ack/不snooze。Tao没有applicationShouldTerminate，原生terminate会绕过Tauri ExitRequested；采用仅本应用的公开NSApplicationDelegate forwarding proxy，把系统请求接到同一流程，保留原delegate其它selector。带token的完成回执与普通close回执分开；2s兜底不能假作正常通过。强制终止进程无法播放退出动画，未对此作承诺。
- **勿扰标记**：既有双心右下角内叠8pt月亮，原image/template保持，item占位38→38pt，颜色取浅/深--dnd（#5856d6/#7d7aff），关闭隐藏，点击穿透。实际本应用NSStatusBarButton截图为`macos-flow-review/notch/dnd-heart-badge.png`。
- **主窗**：按最新要求恢复16px内部底留白；头像/设置/长列表的真实滚动区域在尚有内容端动态渐隐，到端点取消相应mask，固定标题/取消/完成不蒙版。原生外窗52px透明底不变，通知卡片左右/底仍12px、普通半展开组距仍100px。

### 修订回归结果

- Rust **149通过**（112 core +14 MQTT +16 host +7 Mac），UI **117通过**，strict TypeScript/noUnused及production build/diff检查通过；原生delegate转发/取消/恢复和Clang分析通过。
- 9个定向WK覆盖6页底边距/mask和3形态运动；另3形态各349个rAF样本验证实际computed alpha 0..0.7，首末0、黑壳opacity1。保存/关闭/退出期间同步动作guard及disabled语义覆盖键盘/a11y旧动作。
- 最终原生3flow **1118帧**（notch 373 / plain 372 / capsule 373）；实际frame四轴、notch Q控制点/capsule半径共享flight，残差<0.012pt；滤镜误差<0.005，确认/延迟末态为0影，旧A完成退出后新B才出现，两条均未读。
- API退出：收回0.888s、退出0.901s；系统退出：收回0.876s、退出0.889s。均token1，末bbox为185×32相机范围，computed alpha0，原通知未读；<1.9s排除2s兜底。
- 普通流state是在WK截图前读取，可与栅格相差一帧；退出末帧在真实UI完成后、放行原IPC前截图。测试fetch observer保留原请求，只拦截诊断实例的完成请求以保存末帧，不修改产品动作/动画。

### 查看与复验

汇总`release-artifacts/motion-revision/final-report.json`；UI截图/manifest在`motion-revision/`，实际滤镜补测在`shadow-scope-fix/`。三形态各有`full-flow.gif/mp4`、`replacement-flow.gif`、`snooze-flow.gif`和`motion-verification.json`；API/system退出有`macos-quit-review/{api,native}/quit-flow.gif`及验证JSON。修前恒定0.7阴影和0.003s直接退出的关键JSON已保留作反例。

```sh
node macos/tools/verify-host.mjs
node macos/tools/verify-quit.mjs
node macos/tools/verify-quit.mjs --motion release-artifacts/macos-flow-review/notch
./macos/开始测试.command auto
```

当前可运行二进制保留在仓库约定位置，编译缓存移到/private/tmp保持工作区清爽；若用外部CARGO_TARGET_DIR重建，需把新debug二进制复制回测试入口，或向退出验证工具通过DEARPING_TEST_EXECUTABLE显式指定可执行路径（普通流程使用仓库入口）。上一次全面审查记录如下，旧SHA/零底padding/旁边月亮等行为以本节为准。

## 前轮全面审查基线

## 当前测试版与环境

- macOS 27.2.1（26B131）、arm64、SDK 27.2、Rust 1.94、Node 24.23；声明部署目标macOS13，未冒充macOS13/Intel真机认证。
- 最终二进制：`macos/src-tauri/target/debug/DearPing`；SHA-256 `7d7dfad55eb33f366043dccc1739e505bde4d5f5c6d8a1ca081aaba747181beb`。
- 最终前端：`index-CXyhA-o7.js` / `index-DSZp13UU.css`。实际原生宿主三种形态及清缓存后新启动均读取版本1.1.0和此资源。
- 测试版已以原隔离资料 `release-artifacts/macos-profiles/default` 重新运行。此前使用`caffeinate`保持亮屏，已按用户后续要求关闭；未改系统电源偏好。
- 双击 `macos/开始测试.command` 可再次运行。左键双心开/关主窗；右键依次勿扰、设置、分隔线、退出，勿扰开启显示月亮。

## 工作区清理

删除旧验证图集/失败中间产物、重复GIF别名、.DS_Store、重复core构建缓存及Cargo编译缓存；保留最终可独立运行的debug二进制。删除105行（2555B）零引用的旧customizer/color-swatch CSS，取消重复GIF生成。保留全部引用的头像/动画、源码、Node依赖、前端构建、当前资料和最新证据。工作区现约350MB（含.git、依赖和本轮证据）。

清单：`release-artifacts/full-audit/cleanup.json`。其中bytes是逻辑文件大小，硬链接可能重复计数；部分记录附有删除前du磁盘量。缓存清理后重新启动隔离实例，菜单、界面、版本、事件和CSP检查再次通过；将来重建会从源码重新生成Cargo target。

## 安全测试

- 状态及临时文件使用Unix0600，读取旧文件时修复权限；实际运行资料state.json权限已核对600。损坏JSON拒绝加载且不覆盖，失败替换保留旧状态/已校验下载文件。
- 生产WK实际阻止eval、Function、内联脚本、data iframe和越权loopback fetch；策略违规均符合预期，注入标记保持0。导航对脚本/data/文件URL、凭据混淆、伪本地域名、端口/IPv6等负例拒绝。
- Mac框架IPC只保留事件订阅/取消、拖动及自动双击处理4项权限。自动双击命令在不可调整窗口中无操作，实际维持418×534；无用框架app version命令被ACL拒绝。自定义业务命令继续按现有本地调用机制开放，本次没有宣称逐条业务ACL授权。
- 好友收件箱限制发送者标识及密封元数据，保留最大合法512KiB头像；恶意密文/上下文、旧请求/重放、设备撤销和重连门禁等由核心单测及本机MQTT覆盖。
- PNG/JPEG/WebP在上传和显示解码前校验头部维度，复用40MP上限；外链/SVG/过长URL、零尺寸、伪装/损坏内容回退。没有实际展开巨大位图来冒险耗尽用户机器内存，头部检查不代替完整图像编解码器验证。
- 非忽略源码及文档141个文本文件，特定AWS/PEM/GitHub/Slack凭据格式扫描0命中；未扫描Git历史、忽略的用户资料或所有可能的密钥格式。

证据：`full-audit/host/csp-probe/`、`post-clean-check/`、`secret-scan.json`，以及core和UI的定向测试记录。

### 依赖安全查询

npm官方全依赖audit 0项；OSV按Mac Cargo.lock核对463个registry依赖，命中1项INFO：chrono 0.4.45停止维护，全部版本受此维护公告影响，无补丁版本。见[官方RustSec公告](https://rustsec.org/advisories/RUSTSEC-2026-0543.html)。这是保留的维护风险，本轮没有为消除INFO而大范围替换日期库/改变时区和协议；后续替换需双端回归。查询时锁文件中的依赖版本未变更。

原始数据：`full-audit/host/npm-audit.json`、`osv-request.json`、`osv-response.json`、`chrono-advisory.json`。这些查询仅覆盖数据库当时已知记录。

## 稳定性测试

- 原生窗口1200循环，52.997s，预热后窗口10/主root子视图3保持不变；隐藏后30Hz计时器停止。宿主RSS136.6MB→142.0MB→143.1MB，后600次仅增长1.08MB；不包含WebKit辅助进程RSS。
- ASan/UBSan另跑300循环，未见内存访问或未定义行为诊断；插桩分配器/quarantine的RSS不与普通进程阈值混用。
- leaks工具200循环报告3项96B，0循环同程序和纯WK最小程序也均3项96B，栈都在WebKit初始化AtomString；未发现相对基线增加。
- 最终完整宿主做4批×32条真实IPC自发/确认：发送128、确认128，无重复active ID，结束原生面板隐藏，窗口8→8。按每批32避开产品已有50项通知队列上限。
- 历史版本用五轮 ScreenCaptureKit 自有窗口采集测试共享检测，当时本地录制会触发隐藏。本次发行已移除这项判定，单独录制自己的窗口应持续显示通知。镜像及远端共享的现行验收见本文开头和[屏幕兼容性记录](../macos/SCREEN_COMPATIBILITY.md)。
- 14个真实本机MQTT集成额外重复5轮，共70次通过；最终统一回归再跑14项通过。

修复隐藏/直接orderOut残留轮询、cold hide提前搬WK、取后来的鼠标位置导致点击误判、勿扰重复重建、锁争用与IO错误混淆，以及IO失败错误退出0。测试入口拒绝真实Application Support资料、符号链接别名和无效输出路径。

证据：`full-audit/native/summary.json`、`stability-1200.log`、`sanitizers-300.log`、`leaks-*.log`、`screen-share-5.log`、`cli-negative-cases.json`；IPC结果在`macos-flow-review/notch/native-host.json`。

## 对抗性与失败恢复测试

覆盖畸形密文/认证上下文/重放、好友请求及大字段、成员撤销和离线恢复、未知目标与陈旧通知确认、消息洪泛去重和有界队列、日期/时间校验、更新源/路径/大小/摘要、写盘失败/损坏JSON、相同提醒不同occurrence，以及预览与真实消息交错。

本轮修复并补回归：

1. 更新最终替换失败先删旧文件，改为原子替换保留旧版本。
2. 共享结束flush写盘失败仍弹出，改为事务回退并允许下一次轮询重试。
3. 同提醒不同时间槽被误当重复，改用包含occurrence的popup_key。
4. 预览覆盖未读投递，改为暂存原通知并在预览确认/延迟后恢复。
5. 64容量事件广播溢出丢trigger/dismiss，改为从最终snapshot恢复，并避免旧snapshot回滚UI。
6. 旧dismiss晚于新消息到达会关掉新消息，改在main线程按当前active决定显示/收起，保留延迟hide门禁。
7. 设备名并发保存/Enter+blur重复/A→B→A丢最终值，改为串行合并写入。
8. 旧编辑保存回调清新草稿/回滚新偏好，改为先核对route身份；对象及个人昵称保存期间锁定输入。

仅在隔离资料和本机broker运行；没有向真实联系人发测试消息。

## 英文翻译检测

中/繁/英词条和插值结构一致性回归通过；英文与两种中文的深浅主题逐页检查。修复html.lang不随语言切换、更新失败tooltip暴露原始后端文本；未知错误使用已有本地化回退。用户自己保存的昵称/消息保持原文。

## 代码审查与构建检查

- Rust统一143项通过：108 core、14本机MQTT、15共享宿主、6Mac；0失败/忽略。
- UI108项通过；TypeScript包含noUnusedLocals/noUnusedParameters，生产构建通过；diff检查通过。
- Clang ARC/blocks静态分析0诊断；Clippy分别检查core、独立shared host及Mac。仍保留既有map_or、枚举体积、Error::other等非阻断建议，没有把Clippy成功写成零警告，也未全量格式化未涉及文件。
- release仅编译检查通过，没有生成发行安装包。检查复现本机Rust1.94/macOS27 strip导致proc-macro LINKEDIT错位；Mac Cargo的release.build-override设置strip=false后通过。此设置只保留编译工具调试信息，不改变应用最低系统或协议。来源：[Rust编译器上游问题](https://github.com/rust-lang/rust/issues/157750)。前后日志在`full-audit/host/release-*`。

## UI视觉对齐

108个去重WK场景通过：104场矩阵（72主窗、24三形态弹窗及8错误/减少动态/日期时间场景），加4个定向安全/竞态场景。中/繁/英、深浅、418×534主画布和520×224通知画布，固定页脚/日期时间浮层/G3边界、长文滚动、相机文字Range、黑壳不透明收起均核对。逐格人工查看contact sheets；一个旧fixture错路由和一个旧日期选择器已经修正、只补跑对应场景。

矩阵后最后的保存守卫改动以定向WK复验，CSS资源保持一致，最终构建及原生宿主使用上述最终JS/CSS。独立WK是内存mock资料；真实IPC/材质/菜单另由原生宿主验证。减少动态用matchMedia模拟，不改系统偏好；小金毛两帧头像区域2304像素均不变。

证据：`full-audit/ui/audit-results.json`、`verified-manifest.json`及原图/contact sheets。

## 最终三形态真实宿主流程

| 场景 | GIF帧数 | 时长 | 悬停总增量（宽×高） |
|---|---:|---:|---:|
| 普通屏（模拟） | 250 | 12.70s | 8×4pt |
| 刘海屏（本机） | 251 | 12.75s | 8×4pt |
| 胶囊屏（模拟） | 250 | 12.69s | 8×4pt |

每段：收到→半展开→悬停超过2秒→点击展开→移出仍展开→外点收回未读→再悬停/中央点击→知道啦直接消失；另测延迟、勿扰标记、CSP、主窗贴菜单栏和外点、共享恢复。

真实输入为CGWarp移动系统指针、NSEvent坐标桥与自己窗口的AppKit点击；不冒充物理HID注入。原生WindowServer命中查询及两相机中央点击端到端通过。普通/胶囊为模拟，本机刘海为runtime安全区185×32pt；32/37/40/48等合成几何不代表逐台Pro/Air认证。

输出：`release-artifacts/macos-flow-review/{plain,notch,capsule}/`中的full-flow.gif、12Mbps全彩full-flow.mp4、半/全展开截图和native-host.json。录制使用不透明底消除此前透明背景/GIF量化灰带，实机阴影未为此改变；GIF/MP4帧数/时长、PNG全图alpha255、壳不透明和关闭阶段无标签复活另由verify-recording.swift通过。原生截图不冒充包含桌面材质的录屏。

## 当前交互和验证边界

主画布418×534，卡片366×482，顶0/左右透明26/底透明52；内容底padding0，外透明区用于阴影。G3遮罩原生behindWindow材质及单层CSS阴影，减少透明度回退。用户此前已手工确认“显示桌面”后输入和切页恢复正常，本轮没有替用户再次执行该系统手势。

普通半展开名称/新消息间距100px；Mac悬停只微鼓，点击全展开；完整态左右/底12px，相机屏顶部贴安全带，文字不进入物理区。开机启动裸测试版不可用且有说明，无LaunchAgent/登录项改动。共享watcher是动态私有符号，缺失会关闭此能力，某些系统内部采集可能豁免。

仍需对应环境：Windows真机重建/回归、真实Windows↔Mac公网双机、其他Pro/Air/胶囊及Intel、物理多屏热插拔/全屏Spaces/睡眠唤醒、实际.app安装后的启动项、长时间持续负载及断电恢复。当前结果是本机有限时长验证，不是独立密码学审计或所有输入/平台的穷举证明。

## 复验入口

缓存已清理，重建先生成UI：

```sh
npm --prefix shared/ui test
npm --prefix shared/ui run build
CARGO_HOME=/private/tmp/dearping-toolchain/cargo MACOSX_DEPLOYMENT_TARGET=13.0 cargo test --offline --locked --manifest-path macos/src-tauri/Cargo.toml --all-targets -p dearping-core -p dearping-tauri-core -p dearping-macos
CARGO_HOME=/private/tmp/dearping-toolchain/cargo MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --offline --locked --manifest-path macos/src-tauri/Cargo.toml
DEARPING_AUDIT_STRESS=1 node macos/tools/verify-host.mjs
./macos/开始测试.command auto
```

详细命令与结果在`release-artifacts/full-audit/`，该目录不进入版本控制。正常复验保持隔离数据，测试流程成功后删除临时profile；复用工具和真实用户测试资料保留。
