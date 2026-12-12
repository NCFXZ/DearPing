# 心念 1.2.2 · Windows

适用于 Windows x64，使用 WebView2。

- 顶部通知在窗口准备好后更快展开。使用系统关闭命令关闭快捷发送后，仍能正常接收通知。
- 勿扰期间积压大量消息时，一次性提醒也会补发。选择「稍后」后可查看下次提醒时间或暂停，已触发的提醒也能重新安排。
- 修改已排队的每日提醒会更新通知内容，暂停后不再补发。连续添加多个提醒时间时，新增时间不再重复，列表会滚动到最新一行。
- 从「管理对象」返回会保留草稿、收件人和排期。解除配对后，已暂缓的消息不再重新弹出。
- 修正部分英文和繁体中文提示。历史记录和回复通知中，联系人名称与引用内容会保留原文。

## What's new on Windows

For Windows x64 with WebView2.

- Notifications open sooner when the window is ready. Closing Quick Send with the system close command no longer prevents later notifications.
- One-time reminders survive a full Do Not Disturb queue. You can see when a snoozed reminder will return, pause it or reschedule a completed reminder.
- Editing a queued daily reminder updates its text. Pausing it cancels the pending notification. Each new time gets a distinct suggestion and scrolls into view.
- Managing recipients preserves the draft, recipient and schedule. Snoozed messages stop resurfacing after you unpair a contact.
- English and Traditional Chinese prompts are clearer. History and reply notifications preserve names and quoted text.

# 心念 1.2.2 · macOS

适用于 macOS 13 及以上的 Apple Silicon Mac。

- 在桌面空间之间切换时，顶部通知会跟随当前桌面。显示器正在重新配置时打开快捷发送，配置完成后可以直接打字。
- 一次性提醒在勿扰期间遇到大量新消息时仍会补发。选择「稍后」后能看到下次提醒时间，也能直接暂停。已触发的提醒可以编辑改期。
- 每日提醒在勿扰期间到期后，暂停会撤下待发通知，修改正文后会显示新内容。设备重新上线时也会处理其他设备送来的稍后回执。
- 从发送页进入「管理对象」再返回，会保留正文、收件人和排期。选择「某天」时按当前时间生成默认值，手选过的时间会保留。
- 约定的更新提醒遇到网络中断时会自动重试。修复了部分英文和繁体中文历史记录对联系人名称和回复正文的显示问题，并更新了 JSON 解析依赖。

## What's new

For Apple Silicon Macs running macOS 13 or later.

- Notifications follow you between desktop Spaces. Quick Send regains keyboard focus after a display reconfiguration.
- One-time reminders survive a full Do Not Disturb queue and an app restart. Snoozed reminders show their next delivery time and can be paused. Completed reminders can be rescheduled.
- Pausing a daily reminder withdraws its pending notification. Editing its text updates the queued notification. Devices also honor snooze receipts received after reconnecting.
- Managing recipients preserves the message, recipient and schedule. Opening the date option uses the current time and keeps dates and times you picked.
- Deferred update checks retry after connection failures. This release also fixes English and Traditional Chinese history text and updates the JSON parser.
