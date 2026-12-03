# macos/

存放 **DearPing（心念）** 仅能在 **macOS** 平台使用的原生能力适配、系统集成与构建打包配置。

## 权限与隔离规则
- **在 Windows 环境下开发时，本目录为只读（Read-Only）**，严禁新增、修改、删除或重命名本目录下任何文件（除非用户明确授权）。
- 不在本目录重复编写业务逻辑，所有业务规则与跨设备同步逻辑归属 `shared/`。

## 职责范围
- macOS Menu Bar 状态栏图标与 Popover 窗口定位适配
- macOS 刘海屏 / 屏幕顶部悬浮动态弹窗适配（`NSPanel` 全屏置顶、不抢焦点）
- macOS 开机自启（LaunchAgent / SMAppService）、应用权限与系统路径适配
- macOS 代码签名、公证、DMG 打包与平台专属构建配置
