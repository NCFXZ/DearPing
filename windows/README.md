# windows/

存放 **DearPing（心念）** 仅能在 **Windows** 平台使用的原生能力适配、系统集成与构建打包配置。

## 权限与隔离规则
- **在 macOS 环境下开发时，本目录为只读（Read-Only）**，严禁新增、修改、删除或重命名本目录下任何文件（除非用户明确授权）。
- 不在本目录重复编写业务逻辑，所有业务规则与跨设备同步逻辑归属 `shared/`。

## 职责范围
- Windows 系统托盘（Tray Icon）与主弹出小窗定位适配；自 1.1.0 起托盘使用与 macOS 菜单栏相同的双心图标（随任务栏深浅色、勿扰时前心变为 `--dnd` 色，见 `src/tray_artwork.rs`）和右键菜单（开启 / 关闭勿扰、设置、退出）
- Windows 顶部居中悬浮动态弹窗适配（置顶、无边框、不占任务栏、不抢焦点）；自 1.1.0 起固定使用与 macOS 相同的「普通屏」外形与动效（不使用刘海 / 胶囊），`src/popup_native.rs` 负责透明区域点击穿透、悬停 / 点击 / 外点上报和显示器镜像检测
- Windows 开机自启、本地数据目录及系统通知适配
- Windows 打包、安装程序与平台专属构建配置

## 构建与运行（Windows）
1. 安装并构建双端共享前端（首次或修改前端后）：
   ```powershell
   npm --prefix shared/ui install
   npm --prefix shared/ui run build
   ```
2. 运行单元测试（核心业务、端到端加密与调度器）：
   ```powershell
   cargo test --manifest-path windows/src-tauri/Cargo.toml -p dearping-core
   ```
3. 启动 Windows 桌面端（开发运行）：
   ```powershell
   cargo run --manifest-path windows/src-tauri/Cargo.toml
   ```
4. 构建发布版可执行文件：
   ```powershell
   cargo build --release --manifest-path windows/src-tauri/Cargo.toml
   ```
