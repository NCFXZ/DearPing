# macOS 显示器、远程共享与屏幕安全区

## 通知在哪块屏幕显示

| 桌面状态 | 顶部通知 |
| --- | --- |
| 单屏，或多块显示器分别显示不同内容 | 在系统主显示器顶部显示。移动鼠标、切换到副屏应用或点击副屏菜单栏，均保留主屏定位。菜单栏主小窗仍跟随所点击的托盘图标。 |
| 任意两块在线显示器组成镜像，包括主屏扩展而两块副屏互相复制 | 隐藏当前通知，新到的提醒继续排队。此规则独立于远程共享设置。 |
| Apple 屏幕共享服务报告远端观看者已连接 | 按「共享屏幕时不显示弹窗」设置处理。 |
| 本地录屏、窗口截图或单窗口采集 | 可以继续显示通知。 |
| 镜像结束或远端断开 | 其余隐藏条件解除后重新展示同一条未读提醒。勿扰期间继续排队。 |

应用以 `CGMainDisplayID` 对应的 `NSScreen` 确定顶部位置、相机遮挡和安全区。改变系统主屏或拔下屏幕时，当前提醒会随新的主屏布局更新。输入位置通过通知面板与 WebView 的坐标转换获得。[Apple 主显示器文档](https://developer.apple.com/documentation/coregraphics/cgmaindisplayid%28%29)

镜像检测遍历 Core Graphics 的在线显示器列表，并查询各显示器的软硬件镜像关系。这个列表包含硬件复制模式下无法单独绘制的输出。Core Graphics 的配置变更回调在切换期间暂缓面板显示，AppKit 在屏幕参数更新后重算位置。[在线显示器列表](https://developer.apple.com/documentation/coregraphics/cggetonlinedisplaylist%28_%3A_%3A_%3A%29) · [显示器配置回调](https://developer.apple.com/documentation/coregraphics/cgdisplayregisterreconfigurationcallback%28_%3A_%3A%29)

## 远程共享的识别范围

macOS 适配器检查系统 `screensharingd` 进程持有的活动电源断言。当前系统中，对应的断言类型为 `PreventSystemSleep`，名称为 `Remote user is connected`。应用核对断言的进程路径、类型、名称和等级。启用共享隐藏设置时，后台每秒采样一次，在通知显示前再次检查。检测期间只查询系统状态。[Apple IOKit 电源断言查询](https://developer.apple.com/documentation/iokit/1557130-iopmcopyassertionsbyprocess)

断言名称取自本机 macOS 27.2.1 的 Apple 屏幕共享服务，其他系统版本可能使用不同信号。第三方会议、浏览器或远控应用可能将自己的捕获流发送到远端而未向系统公开接收方。遇到这类软件，可开启心念的勿扰。ScreenCaptureKit 可以把采集内容用于多种用途，单独检测录制流无法判断是否存在远端观看者。[Apple ScreenCaptureKit](https://developer.apple.com/documentation/screencapturekit)

## 验证范围

- 真实内置刘海屏验证原生窗口呈现、AppKit 输入及 WebKit 布局。ScreenCaptureKit 仅录制应用自己创建的测试窗口，检查实际收到图像帧时原提醒继续可见、保留未读。
- 在隔离原生宿主中注入镜像和远程状态，覆盖运行中遮挡、关闭远程隐藏偏好、混合隐藏条件、解除镜像时仍有远端观看者、勿扰继续拦截、恢复后提醒 ID 一致。
- 屏幕列表和几何夹具覆盖双屏扩展、系统主屏切换、显示器移除、副屏镜像组、负坐标、不同安全区和相机轮廓。本次设备仅连接一块物理显示器。外接显示器实际切换、物理热插拔和第二台设备发起的真实远程观看仍待真机验证。

## 安全区与胶囊

2026-12-03核对苹果公开文档与本机SDK。AppKit坐标为逻辑point，不能与Retina物理像素混用。

- 普通屏、刘海屏：当前自动路径读取每屏`NSScreen.frame`、`safeAreaInsets`和`auxiliaryTopLeftArea/RightArea`，不按Air/Pro产品名写死相机宽度。内置刘海屏有实际验证；其他机型/缩放/多屏仍需真机回归。
- 苹果已发布带Dynamic Island的PROLED MacBook Pro。官方产品规格确认该能力，但本轮核对的规格、NSScreen文档及macOS27.2 SDK头文件未提供统一的硬件胶囊宽高或公开的胶囊轮廓矩形属性。不能用产品图估算后声称官方尺寸。
- 现有`capsule`模式及112×24pt、上偏8pt属于显式测试几何；宽度不是官方规格。本机是刘海屏，不把模拟测试升格为真实胶囊硬件适配通过。软件半展开外壳包含两侧头像/名称/状态，外壳总宽与物理遮挡宽是两个不同测量项。
- 系统Live Activities通过WidgetKit/SwiftUI/ActivityKit由系统决定呈现尺寸；当前自定义Tauri/AppKit通知不是系统Live Activity，不套用iPhone尺寸表宣称Mac开孔规格。原生Live Activities扩展及新胶囊真机验证属于后续独立适配工作。

官方依据：

- [PROLED MacBook Pro技术规格](https://www.apple.com/macbook-pro/proled-xdr-display/specs/)
- [NSScreen.safeAreaInsets](https://developer.apple.com/documentation/appkit/nsscreen/safeareainsets)
- [NSScreen.auxiliaryTopLeftArea](https://developer.apple.com/documentation/appkit/nsscreen/auxiliarytopleftarea-uglc)
- [Displaying live data with Live Activities](https://developer.apple.com/documentation/activitykit/displaying-live-data-with-live-activities)
- [Bring Live Activities to Mac](https://developer.apple.com/videos/play/tech-talks/111467/)
