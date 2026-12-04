# macOS 运行与打包

心念 1.2.0 提供 Apple Silicon 的 DMG，最低系统版本为 macOS 13。菜单栏、窗口和系统集成使用 AppKit，核心和界面与 Windows 共用。[下载安装包](https://github.com/NCFXZ/DearPing/releases/tag/v1.2.0)

## 应用内更新

从 1.1.x 或最初发布的 1.2.0 升级时，先退出心念，将新版 DMG 中的应用拖到「应用程序」并选择替换。重新发布的 1.2.0 从构建号 1201 开始具备应用内更新，覆盖安装保留账户资料。

在设置里点击软件版本旁的检查按钮。开启「自动下载更新」后，Sparkle 可在后台下载并准备安装。用户退出时可应用准备好的更新，也可在更新窗口中安装并重启。匹配当前构建的增量包优先下载，缺少适用增量或增量无法校验和应用时使用签名整包。

## 运行开发版

在本次已编译的工作目录中，双击 [`开始测试.command`](开始测试.command) 即可运行，启动后仅显示菜单栏图标。菜单栏双心图标左键展开/收起，右键依次提供开启/关闭勿扰、设置、分隔线和退出；勿扰开启时仅将前面的心改为勿扰紫色，后面的心保持系统颜色，不显示月亮。测试资料保存在忽略的 `release-artifacts/macos-profiles/default`，与正式 Application Support 资料隔离。

```sh
# 退出已有测试进程后切换顶部外壳，沿用同一份隔离资料
./macos/开始测试.command plain
./macos/开始测试.command notch
./macos/开始测试.command capsule
# auto 根据当前显示器的安全区选择外壳
./macos/开始测试.command auto
```

自动检测能识别顶部遮挡安全区，无法从公开 API 可靠推断遮挡轮廓；胶囊形态暂用显式参数。刘海卡片保持贴顶，正文位于相机安全区之下；普通屏沿屏顶使用相同轮廓，胶囊完整卡片维持同一浮动外壳，正文贴安全区下缘。刘海半展开与相机连成一体，左右根据内容收紧；胶囊为一体浮动灵动岛，半展开同样显示头像、名称和新消息文字。鼠标进入仅小幅鼓起并保持，点击才完整展开；展开后移出鼠标不会收回，点击外部收回并保留未读，知道啦或稍后则直接收回中央并消失。普通屏名称与新消息组间距100px；三种Mac完整态左右 / 底部12px，并按内容收紧壳高。主窗可见左缘对齐菜单栏图标按钮，顶部紧接菜单栏底线。当前真机为内置 2× Retina 刘海屏，其他硬件不冒充已验。进入“显示桌面”时通知收回顿挫按用户要求暂缓，见 [`KNOWN_ISSUES.md`](KNOWN_ISSUES.md)。

## 重新编译

需要 macOS、Command Line Tools、Rust（本次使用 1.94）、Node.js ≥22.18。首次从干净 checkout 开始先安装锁定前端依赖：

```sh
npm ci --prefix shared/ui
node macos/tools/test.mjs --rebuild
# 独立资料目录用于双进程测试
node macos/tools/test.mjs --shape capsule --profile second
```

`--rebuild` 用于生成开发版。需要热更新时，可在 `macos/` 下运行锁定的 Tauri CLI `dev`。

## 生成安装包

在 Apple Silicon Mac 的仓库根目录执行：

```sh
npm ci --prefix shared/ui
MACOSX_DEPLOYMENT_TARGET=13.0 node macos/tools/package.mjs --build
```

安装包位于 `macos/src-tauri/target/release/bundle/dmg/`。打包时下载并校验固定版本的 Sparkle 发行归档，保留框架内的签名和许可。离线打包可将 `DEARPING_SPARKLE_ARCHIVE` 指向本地归档的绝对路径，仍须通过相同的 SHA-256 校验。[Sparkle 发行记录](https://github.com/sparkle-project/Sparkle/releases/tag/2.10.1)

打包只在最终镜像上应用 Finder 布局，超过 45 秒会退出并卸载本次暂存镜像。已生成应用和 Tauri 镜像辅助脚本时，可用 `node macos/tools/package.mjs --dmg-only` 重新制作镜像。

应用保留 hardened runtime，使用 ad-hoc 签名。为加载没有 Team ID 的 Sparkle，只有主程序带有 `com.apple.security.cs.disable-library-validation`。主程序在加载前核对内嵌框架路径和应用签名。Apple 公证需要 Developer ID 签名。本次 DMG 支持 macOS 13 及以上的 Apple Silicon。

### 准备应用内更新文件

对每次发行递增 `tauri.release.conf.json` 的 `bundle.macOS.bundleVersion`，用户可见版本沿用 `tauri.conf.json`。用与 `Info.plist` 中公钥对应的私钥签名。私钥须存为仅构建者可读的 base64 种子文件，并单独备份。

```sh
DEARPING_SPARKLE_KEY_FILE=/absolute/private/sparkle.key \
  node macos/tools/prepare-update.mjs \
  --dmg /absolute/build/DearPing_1.2.0_aarch64.dmg \
  --out /absolute/new-release-directory \
  --previous-dmg /absolute/previous/DearPing_1.2.0_aarch64.dmg
```

每个 `--previous-dmg` 对应一个精确基线版本。脚本验证增量能重建逐文件相同且签名有效的应用，再签名完整 DMG、增量和 `appcast.xml`。在 GitHub 发行中上传 DMG、增量与校验文件后，将已签名的 `appcast.xml` 发布到 `macos-update-feed` 分支根目录。[Sparkle 增量格式](https://sparkle-project.org/documentation/delta-updates/)

Mac 从独立分支读取更新清单。Windows 安装包可以附在同一 GitHub 发行中，并由 Windows 更新器按平台选择。将两个平台的文件校验值都保留在发行的校验清单中。 [Mac 更新清单](https://raw.githubusercontent.com/NCFXZ/DearPing/macos-update-feed/appcast.xml)

## 验证

完整命令、真实通过结果与未验项见根目录 [`MACOS_TESTING.md`](../MACOS_TESTING.md)。`tools/verify-host.mjs` 以真实系统指针和AppKit点击录制完整流程；`tools/native-smoke.m` 验证原生 panel/焦点/屏幕几何；`tools/verify-ui.swift` 使用独立 WKWebView 截图，不代表真实宿主 IPC 通过。

扩展桌面时，顶部通知定位在系统指定的主显示器。进入显示器镜像后，通知隐藏并保留未读。结束镜像并解除其他隐藏条件后，恢复原提醒。Apple 屏幕共享服务报告有远端观看者时，应用遵循「共享屏幕时不显示弹窗」设置。本地录屏可以继续接收通知。其他会议或远控软件的共享状态可能无法自动识别。[显示器与共享验证](SCREEN_COMPATIBILITY.md)

开发二进制在隔离资料中运行，更新操作打开本仓库相应版本的 HTTPS 发行页。登录项由正式应用管理。
