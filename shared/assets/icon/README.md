# App 图标（双心玻璃）

| 文件 | 用途 |
|---|---|
| `app-icon.svg` | 正式稿（浅色），1024 画布，已套 iOS 26 风格连续曲率超椭圆遮罩（n = 4.6） |
| `app-icon-dark.svg` | 深色外观 |
| `app-icon-small.svg` | ≤32 px 专用简化版（无模糊/高光，前心描边），用于托盘、任务栏、资源管理器小图标 |
| `icon-composer/` | macOS 26 / iOS 26 Icon Composer 分层素材：全出血、无遮罩、无阴影 |
| `tools/export-icons.js` | 导出 PNG 与多尺寸 `icon.ico`（无 npm 依赖，需本机 Chrome 或 Edge） |
| `app-icon-preview.html` | 前后对比、浅色/深色与多尺寸预览 |
| `concepts/` | 前两轮候选方案存档 |

灵动岛更新提醒直接使用这里的正式稿和小尺寸稿。更新此处的源文件即可同步两种显示状态。

## 导出 Windows 图标

```sh
node shared/assets/icon/tools/export-icons.js windows/src-tauri/icons
```

生成 `32x32.png`、`128x128.png`、`icon.ico`（16/20/24/32/40/48/64/96/128/256 px）。≤32 px 用 `app-icon-small.svg` 渲染，其余尺寸用 `app-icon.svg`。

## Icon Composer（macOS 26）

把 `icon-composer/` 下的文件按编号导入：

1. `0-background.svg`：背景（深色外观用 `0-background-dark.svg`）
2. `1-heart-back.svg`：粉心，实色层
3. `2-heart-front.svg`：白心，打开 Liquid Glass，调高半透明度

高光、阴影和玻璃折射由 Icon Composer 自动生成，素材本身不带这些效果。
