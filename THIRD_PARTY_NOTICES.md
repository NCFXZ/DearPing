# Third-party references and notices

## DynamicNotchKit — notch silhouette

The notification silhouette in `shared/ui/src/utils/` adapts the quadratic-curve geometry of `NotchShape.swift` from [DynamicNotchKit](https://github.com/MrKai77/DynamicNotchKit), commit `cd0b3e52d537db115ad3a9d89601f20e0bee8d27`.

Copyright (c) 2025 Kai Azim

MIT License

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Boring Notch — behavior and parameter reference

At the user's request, notification behavior and animation parameters were checked against [TheBoredTeam/boring.notch](https://github.com/TheBoredTeam/boring.notch), commit `b7611bbf32c627a3427408fc142486900d71a23f`:

- `boringNotch/ContentView.swift`: interaction response 0.38 / damping 0.8; opening 0.42 / 0.8; closing 0.45 / 1; blend duration 0.
- `boringNotch/models/Constants.swift`: default hover delay 0.3 seconds.
- `boringNotch/ContentView.swift`: pointer-leave delay 0.1 seconds.
- `boringNotch/sizing/matters.swift`: closed top/bottom corner radii 6/14; open 19/24.
- `ContentView.swift` and `NotchHomeView.swift`: whole-content 350ms transition, top-anchored 0.8→1 scale, closed home/header blur 30/20.

The immediate hover growth shown in the older demo was separately verified in commit [`61267368e6552237735f1a5967a7400874acf401`](https://github.com/TheBoredTeam/boring.notch/tree/61267368e6552237735f1a5967a7400874acf401): closed height +8 points; its music layout adds approximately 26 points of total width. DearPing independently adapts these as +8 points of height and min(26 points, 8% of the compact width) horizontally, keeping shorter layouts subtle without adding a separate scale; it does not claim a universal source scale. These adjustments were explicitly removed in [`b7c501c483b4bfe332d4308cbe166833e256419f`](https://github.com/TheBoredTeam/boring.notch/commit/b7c501c483b4bfe332d4308cbe166833e256419f); the older demo behavior takes precedence for this user request.

Boring Notch is GPL-3.0 licensed. Its `NotchShape.swift` identifies DynamicNotchKit as the original source; the geometry used here comes from the separately verified MIT upstream above. This project does not copy Boring Notch's SwiftUI views, media/calendar implementation, assets, names or icons. Spring motion is independently implemented with the standard damped-oscillator equations and the referenced parameters. DearPing's original content dimensions and notification business logic are retained.

## Fluent UI System Icons

The icon paths in `shared/ui/src/components/Icons.tsx` come from [Microsoft Fluent UI System Icons](https://github.com/microsoft/fluentui-system-icons).

MIT License

Copyright (c) 2020 Microsoft Corporation

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
