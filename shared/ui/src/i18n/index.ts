import React, { createContext, useContext, useEffect, useMemo } from "react";
import type {
  AppLanguage,
  HistoryStatus,
  HistoryEntry,
  PopupPayload,
  RelationKind,
  ResolvedLanguage,
  SyncConnectionState,
  ThemeMode,
} from "../types";

export interface AvatarEditorMessages { upload: string; replace: string; customAvatar: string; unsupported: string; tooLarge: string; gifTooLarge: string; unreadable: string; }

export interface MyDeviceMessages {
  title: string; description: string; name: string; addAnother: string;
  generate: string; showCode: string; pairingCode: string; copy: string; copied: string;
  privateCode: string; joinLabel: string; join: string; working: string; devices: string;
  thisDevice: string; notLinked: string; offline: string; ready: string; syncing: string;
  waiting: string; failed: string; errors: Record<string, string>;
  removed: string; removedHelp: string;
  removeDevice: (name: string) => string;
  confirmRemoveTitle: (name: string) => string;
  confirmRemoveDesc: string; confirmRemove: string;
}

/** 好友码与好友请求（UI设计规范 §9.13「好友请求」） */
export interface FriendMessages {
  codeLabel: string; codeHint: string; copy: string; reset: string;
  resetTitle: string; resetDesc: string; resetConfirm: string;
  requestsTitle: string;
  /** 有新请求时，已添加对象列表的分组标题 */
  addedTitle: string;
  /** 请求卡片副标题，如「想添加你为挚友」 */
  wantsToAdd: (relation: RelationKind) => string;
  accept: string; ignore: string; waiting: string;
  /** 同意请求时填写对方称呼的浮层 */
  inputLabel: string; inputHint: string; send: string; resend: string;
  withdraw: string; withdrawTitle: (name: string) => string; withdrawDesc: string;
  sent: string; added: (name: string) => string; withdrawn: string;
  badgeAria: (count: number) => string;
  popupHeader: string;
  popupRequest: (name: string, relation: RelationKind) => string;
  popupAccepted: (name: string) => string;
  popupLater: string; popupCompact: string;
  errors: Record<string, string>;
}

const ZH_CN_RELATION: Partial<Record<RelationKind, string>> = { partner: "伴侣", family: "家人", friend: "挚友" };
const ZH_TW_RELATION: Partial<Record<RelationKind, string>> = { partner: "伴侶", family: "家人", friend: "摯友" };
const EN_RELATION_PHRASE: Partial<Record<RelationKind, string>> = { partner: "their partner", family: "family", friend: "a friend" };

export interface Messages {
  backendErrors: Record<string, string>;
  myDevices: MyDeviceMessages;
  friends: FriendMessages;
  appName: string;
  appTitle: string;
  loadingApp: string;
  back: string;

  // Topbar
  settings: string;
  encryptedChannel: string;
  allHistory: string;
  peopleNavTitle: string;

  // 导航（单一「发送」根页 + 二级 / 三级页）
  navActivity: string;
  navPeople: string;
  navRemindersBtn: string;
  navRemindersAria: (active: number) => string;
  navPairAria: (peer?: string | null) => string;
  titleAddContact: string;
  titleEditContact: string;
  titleEditAvatar: string;
  titleEditReminder: string;
  tabReminders: string;
  tabHistory: string;
  labelWhen: string;
  whenNow: string;
  whenDaily: string;
  whenOnce: string;
  manageContacts: string;
  sentDone: string;
  savedDone: string;
  saveChanges: string;
  toastReminderUpdated: string;
  emptyReminders: string;
  avatarRowLabel: string;
  changeAvatar: string;
  discardTitle: string;
  discardDesc: string;
  discardConfirm: string;
  keepEditing: string;

  // Sync status tooltips & labels
  syncConnectedTooltip: (rooms: number) => string;
  syncConnectingTooltip: string;
  syncErrorTooltip: string;
  syncLocalTooltip: string;
  syncShort: Record<SyncConnectionState, string>;
  syncLong: {
    disabled: string;
    idle: string;
    connecting: string;
    connected: (rooms: number) => string;
    error: string;
  };

  // CreateView
  modeScheduled: string;
  modeInstant: string;
  labelContent: string;
  labelTarget: string;
  labelRepeat: string;
  replyLabel: string;
  cancelReplyAria: string;
  placeholderScheduled: string;
  placeholderInstant: string;
  repeatDaily: string;
  repeatOnce: string;
  dailyTimesTitle: string;
  addTime: string;
  removeTimeKeepOne: string;
  removeTimeTooltip: string;
  recentSentTitle: string;
  removeRecentMessage: (message: string) => string;
  processing: string;
  saveReminder: string;
  sendNow: string;
  actionFailed: string;
  unpairedHintPrefix: (name: string) => string;
  unpairedHintAction: string;
  selfTooltip: string;
  pairedTooltip: (name: string) => string;
  unpairedTooltip: (name: string) => string;
  dndSuffix: string;
  relations: Record<RelationKind, string>;

  // Time & Date pickers
  timeCaption: string;
  dateCaption: string;
  selectTimeAria: string;
  selectDateAria: string;
  done: string;
  hoursLabel: string;
  minutesLabel: string;
  prevMonth: string;
  nextMonth: string;
  today: string;
  tomorrow: string;
  dayAfterTomorrow: string;
  weekdays: string[];

  // Toast notifications after create/send
  toastSavedUnpairedTitle: string;
  toastSavedUnpairedSub: (name: string) => string;
  toastGoPair: string;
  toastSavedRemoteTitle: string;
  toastSavedLocalTitle: string;
  toastSavedSub: (name: string, nextLabel?: string | null) => string;
  toastSavedDone: string;
  toastPingUnpairedTitle: string;
  toastPingUnpairedSub: (name: string) => string;
  toastPingRemoteTitle: string;
  toastPingLocalTitle: string;
  toastPingSub: (name: string, content: string) => string;

  // RemindersView
  closeNoticeAria: string;
  fromPeer: (name: string) => string;
  toPeer: (name: string) => string;
  pausedLabel: string;
  nextTriggerPrefix: (label: string) => string;
  triggeredLabel: string;
  acknowledgedTag: string;
  moreActionsAria: string;
  menuPause: string;
  menuResume: string;
  menuDelete: string;
  reminderDeleteTitle: string;
  reminderDeleteDesc: string;
  reminderDeleteConfirm: string;

  // HistoryView
  historyAll: string;
  historyEmpty: string;
  historyResend: string;
  historyReply: string;
  historyDelete: string;
  historyDeleteTitle: string;
  historyDeleteDesc: string;
  historyMessageMissing: string;
  historyReplyMessageMissing: string;
  historyRecipientUnavailable: string;
  historyStatus: Record<HistoryStatus, string>;
  /** 后端以简体中文持久化的记录说明，在界面层按模式翻译（见 localizeHistoryDetail） */
  historyDetail: {
    sentTo: (name: string) => string;
    repliedTo: (name: string) => string;
    replied: string;
    acked: string;
    snoozedFor: (minutes: number) => string;
    queued: (header: string) => string;
    shown: (header: string) => string;
    receivedFrom: (name: string) => string;
    fromPeerReply: (name: string, msg: string) => string;
    peerAcked: string;
    peerAckedTitle: (name: string) => string;
    peerSnoozedTitle: (name: string, minutes: number) => string;
    remindAgain: (when: string, isClock: boolean) => string;
  };

  // SettingsModal tabs & contacts
  tabContacts: string;
  tabProfile: string;
  peerDndTitle: string;
  pairedStatus: string;
  unpairedSecret: string;
  edit: string;
  remove: string;
  unpairContact: string;
  confirmUnpairTitle: (name: string) => string;
  confirmUnpairDesc: string;
  confirmUnpairBtn: string;
  feedbackUnpairedContact: string;
  addContact: string;
  contactNameLabel: string;
  contactNamePlaceholder: string;
  contactRemarkPlaceholder: string;
  relationLabel: string;
  copied: string;
  cancel: string;
  saveContact: string;
  confirmRemoveDesc: string;
  confirmRemoveContactTitle: (name: string) => string;
  feedbackSavedContact: string;
  feedbackRemovedContact: string;
  feedbackProfileUpdated: string;
  feedbackCopyManual: string;
  feedbackSyncSaved: string;
  feedbackSaveFailed: string;
  feedbackDeleteFailed: string;
  feedbackUpdateFailed: string;
  feedbackAutostartFailed: string;
  feedbackPrefsFailed: string;

  // Profile tab
  myNicknameLabel: string;
  myNicknamePlaceholder: string;
  saveProfile: string;
  peerPopupPreviewLabel: string;
  previewBtn: string;
  avatarLabels: Record<string, string>;

  // General settings categories & items
  groupAppearanceGeneral: string;
  groupNotifications: string;
  groupSyncAbout: string;
  themeLabel: string;
  themes: Record<ThemeMode, string>;
  languageLabel: string;
  autostartLabel: string;
  autostartUnavailable: string;
  dndLabel: string;
  autoExpandLabel: string;
  hideOnShareLabel: string;
  captureProtectionUnavailable: string;
  captureProtectionLimited: string;
  versionLabel: string;
  autoDownloadUpdatesLabel: string;
  checkUpdatesBtn: string;
  checkingUpdates: string;
  upToDateLabel: string;
  updateAvailableLabel: (ver: string) => string;
  downloadUpdateBtn: string;
  downloadingProgress: (pct: number | null) => string;
  readyToInstallLabel: (ver: string) => string;
  installUpdateBtn: string;
  openReleasePageBtn: string;
  updateFailedLabel: string;
  updateRetryBtn: string;
  quitApp: string;

  // Sync sub-page
  enableE2eeSync: string;
  publicRelayLabel: string;
  resetDefault: string;
  useTlsLabel: string;
  collapseAuth: string;
  expandAuth: string;
  usernamePlaceholder: string;
  passwordPlaceholder: string;
  saveAndReconnect: string;

  // Dynamic Island Popup
  popupCompactNewMsg: string;
  popupCompactNewMsgs: (count: number) => string;
  popupCompactAria: (name: string) => string;
  popupQueueRemaining: (remaining: number) => string;
  popupSnooze: string;
  popupSnoozeMoreAria: string;
  popupSnoozeOption: (minutes: number) => string;
  /** 灵动岛更新提醒 */
  popupUpdate: {
    availableHeader: string;
    readyHeader: string;
    availableMessage: (version: string) => string;
    readyMessage: (version: string) => string;
    compactAvailable: string;
    compactReady: string;
    expandAria: (heading: string) => string;
    remind: (days: number) => string;
    remindMoreAria: string;
    download: string;
    install: string;
  };
  popupAck: string;
  popupReply: string;
  popupReplyPlaceholder: string;
  popupReplySend: string;
  popupReplyContextAria: string;
  popupReplyHeader: (message: string) => string;
  popupReplySnoozeHeader: (message: string) => string;
  popupQuickSendTo: string;
  popupQuickSendPlaceholder: (name: string) => string;
  popupQuickSendTargetAria: string;
  popupQuickSendCloseAria: string;
  popupQuickSendUnpaired: string;
  popupScheduledHeader: string;
  popupScheduledSnoozeHeader: string;
  popupFromSnoozeHeader: (name: string) => string;
  timeNow: string;
  timeMinutesAgo: (mins: number) => string;
  timeHoursAgo: (hours: number) => string;
  timeYesterday: string;
  timeTwoDaysAgo: string;

  // Update morphing button
  updateNowBtn: string;
  updateDownloadShort: (ver?: string | null) => string;

  // Shortcuts 3rd-level settings page
  shortcuts: {
    title: string;
    quickSendLabel: string;
    quickSendHint: string;
    pressKeys: string;
    notSet: string;
    resetDefault: string;
    clearShortcut: string;
    needModifier: string;
    needWindowsModifier: string;
    windowsSpaceLabel: string;
    keypadUnsupported: string;
    saved: string;
    cleared: string;
    unsupported: string;
    recordAria: (current: string) => string;
  };

  // 3D 形象
  avatarEditor: AvatarEditorMessages;
}

export const LANGUAGE_OPTIONS: { value: ResolvedLanguage; label: string }[] = [
  { value: "zh-CN", label: "简体中文" },
  { value: "zh-TW", label: "繁體中文" },
  { value: "en", label: "English" },
];

const ZH_CN: Messages = {
  backendErrors: {
    "请输入提醒内容": "请输入提醒内容", "请输入想说的话": "请输入想说的话",
    "昵称不能为空": "昵称不能为空", "提醒对象名称不能为空": "提醒对象名称不能为空",
    "不能删除「自己」": "不能删除「自己」", "对方设置的提醒不能修改": "对方设置的提醒不能修改",
    "公共同步通道地址不能为空": "请输入加密通道地址", invalid_custom_avatar: "头像无效或过大，请重新上传",
    pairing_code_revoked: "此配对已解除，请生成新口令重新配对",
    pairing_change_requires_unpair: "请先解除现有配对，再使用新口令重新配对",
    autostart_change_failed: "无法更改系统自启设置，请重试",
    autostart_requires_approval: "请在系统设置的登录项中允许心念开机启动",
    autostart_save_failed: "设置未保存，系统自启已恢复原状，请重试",
    autostart_restore_failed: "设置未保存，请检查系统的启动应用设置",
    update_in_progress: "正在处理更新，请稍后再试",
    update_check_failed: "无法检查更新，请重试",
    update_download_failed: "更新下载失败，请重试",
    update_install_failed: "无法启动安装，请重新检查更新",
    "当前没有可回复的提醒": "当前没有可回复的提醒",
    "该提醒已关闭或已切换": "该提醒已关闭或已切换",
    "好友请求无法直接回复": "好友请求无法直接回复",
    "该对象当前无法回复": "该对象当前无法回复",
    "未找到对应的提醒对象": "找不到该对象，请重新选择",
    "未找到该提醒": "未找到该提醒",
    "请至少添加一个有效的提醒时间（HH:MM）": "请至少添加一个有效的提醒时间",
    "请选择有效的日期（YYYY-MM-DD）": "请选择有效的日期",
    "请选择有效的时间（HH:MM）": "请选择有效的时间",
    "请选择有效的提醒时间": "请选择有效的提醒时间",
    invalid_update_reminder: "请重新选择更新提醒时间",
    autostart_unavailable: "当前环境不支持开机自动启动",
    invalid_shortcut: "快捷键无效，请重新录制",
    reminder_recipient_changed: "提醒对象已在另一台电脑上变更，请重新选择",
    recipient_changed: "收件人已变更，请重新选择",
    once_time_in_past: "请选择当前或将来的提醒时间",
    shortcut_registration_failed: "该快捷键已被系统或其他应用占用，请换一个组合",
  },
  appName: "心念",
  appTitle: "DearPing · 心念",
  loadingApp: "加载心念中...",
  back: "返回",

  settings: "设置",
  encryptedChannel: "加密通道",
  allHistory: "全部记录",
  peopleNavTitle: "情侣与亲友",

  navActivity: "提醒与记录",
  navPeople: "我们",
  navRemindersBtn: "提醒",
  navRemindersAria: (n) => (n > 0 ? `提醒与记录（${n} 个进行中）` : "提醒与记录"),
  navPairAria: (peer) => (peer ? `我们：我和 ${peer}` : "我们：添加伴侣或亲友"),
  titleAddContact: "添加对象",
  titleEditContact: "编辑对象",
  titleEditAvatar: "编辑形象",
  titleEditReminder: "编辑提醒",
  tabReminders: "提醒",
  tabHistory: "记录",
  labelWhen: "时间",
  whenNow: "现在",
  whenDaily: "每天",
  whenOnce: "某天",
  manageContacts: "管理对象…",
  sentDone: "已发送",
  savedDone: "已保存",
  saveChanges: "保存修改",
  toastReminderUpdated: "提醒已更新",
  emptyReminders: "还没有定时提醒。在发送页选「每天」或「某天」即可设置",
  avatarRowLabel: "弹窗形象",
  changeAvatar: "更换",
  discardTitle: "放弃未保存的修改？",
  discardDesc: "离开后，本页的修改不会保存。",
  discardConfirm: "放弃修改",
  keepEditing: "继续编辑",

  syncConnectedTooltip: (rooms) => `端到端加密已连接（${rooms} 个房间）`,
  syncConnectingTooltip: "正在连接加密同步通道...",
  syncErrorTooltip: "加密同步通道重连中，点击查看",
  syncLocalTooltip: "本地模式（点击配置加密配对）",
  syncShort: {
    disabled: "已关闭",
    idle: "待配对",
    connecting: "连接中",
    connected: "已连接",
    error: "重连中",
  },
  syncLong: {
    disabled: "已关闭外网同步（仅本机）",
    idle: "待配对（添加好友码配对后自动连接）",
    connecting: "正在加密连接公共通道...",
    connected: (rooms) => `已端到端加密连接（${rooms} 个配对房间）`,
    error: "连接失败，正在重连…",
  },

  modeScheduled: "定时提醒",
  modeInstant: "立即发送",
  labelContent: "内容",
  labelTarget: "发给",
  labelRepeat: "提醒方式",
  replyLabel: "回复",
  cancelReplyAria: "取消回复",
  placeholderScheduled: "记得喝水！",
  placeholderInstant: "记得喝水！",
  repeatDaily: "每天重复",
  repeatOnce: "仅一次",
  dailyTimesTitle: "每天提醒时间",
  addTime: "添加时间",
  removeTimeKeepOne: "至少保留一个提醒时间",
  removeTimeTooltip: "删除该时间点",
  recentSentTitle: "最近发送",
  removeRecentMessage: (message) => `移除最近发送：${message}`,
  processing: "处理中...",
  saveReminder: "保存提醒",
  sendNow: "立即发送",
  actionFailed: "操作失败，请重试",
  unpairedHintPrefix: (name) => `「${name}」尚未配对，`,
  unpairedHintAction: "添加好友码即可跨设备送达",
  selfTooltip: "提醒自己（本机弹窗）",
  pairedTooltip: (name) => `${name}（已加密配对）`,
  unpairedTooltip: (name) => `${name}（尚未配对）`,
  dndSuffix: " · 请勿打扰",
  relations: {
    self_user: "自己",
    partner: "伴侣",
    family: "家人",
    friend: "挚友",
  },

  timeCaption: "时间",
  dateCaption: "日期",
  selectTimeAria: "选择时间",
  selectDateAria: "选择日期",
  done: "完成",
  hoursLabel: "小时",
  minutesLabel: "分钟",
  prevMonth: "上个月",
  nextMonth: "下个月",
  today: "今天",
  tomorrow: "明天",
  dayAfterTomorrow: "后天",
  weekdays: ["一", "二", "三", "四", "五", "六", "日"],

  toastSavedUnpairedTitle: "已保存提醒（对方尚未配对）",
  toastSavedUnpairedSub: (name) => `为 ${name} 设好后，配对即自动同步`,
  toastGoPair: "去配对",
  toastSavedRemoteTitle: "已保存跨设备定时提醒",
  toastSavedLocalTitle: "已保存本地定时提醒",
  toastSavedSub: (name, nextLabel) =>
    nextLabel ? `发给 ${name} · 下次 ${nextLabel}` : `发给 ${name}`,
  toastSavedDone: "已生效",
  toastPingUnpairedTitle: "已记录消息（对方尚未配对）",
  toastPingUnpairedSub: (name) => `填写 ${name} 的好友码，对方同意后即可送达`,
  toastPingRemoteTitle: "已发送跨设备即时提醒",
  toastPingLocalTitle: "已弹出即时提醒",
  toastPingSub: (name, content) => `发给 ${name} · ${content}`,

  closeNoticeAria: "关闭提示",
  fromPeer: (name) => `来自 ${name}`,
  toPeer: (name) => `发给 ${name}`,
  pausedLabel: "已暂停",
  nextTriggerPrefix: (label) => `下次 ${label}`,
  triggeredLabel: "已触发",
  acknowledgedTag: " · 已知道",
  moreActionsAria: "更多操作",
  menuPause: "暂停提醒",
  menuResume: "恢复提醒",
  menuDelete: "删除",
  reminderDeleteTitle: "删除这个提醒？",
  reminderDeleteDesc: "删除后不再按时提醒，且无法恢复。",
  reminderDeleteConfirm: "删除提醒",

  historyAll: "全部",
  historyEmpty: "还没有收发记录",
  historyResend: "再次发送",
  historyReply: "回复",
  historyDelete: "删除记录",
  historyDeleteTitle: "删除这条记录？",
  historyDeleteDesc: "从我的设备中删除此记录，消息和提醒不受影响。",
  historyMessageMissing: "原消息已不可用，无法再次发送",
  historyReplyMessageMissing: "原消息已不可用，无法回复",
  historyRecipientUnavailable: "对象未配对或已移除",
  historyStatus: {
    scheduled: "已设定",
    sent: "已发送",
    delivered: "已弹出",
    snoozed: "稍后提醒",
    acknowledged: "已知道",
  },
  historyDetail: {
    sentTo: (name) => `立即发送给 ${name}`,
    repliedTo: (name) => `回复 ${name}`,
    replied: "已回复",
    acked: "已点击「知道啦」",
    snoozedFor: (m) => `稍后 ${m} 分钟再提醒`,
    queued: (h) => `已暂存待补发 · ${h}`,
    shown: (h) => `已弹出提醒 · ${h}`,
    receivedFrom: (name) => `收到来自 ${name} 的即时消息`,
    fromPeerReply: (name, msg) => `来自 ${name} · 回复 ${msg}`,
    peerAcked: "对方已确认收到",
    peerAckedTitle: (name) => `${name} 已点击「知道啦」`,
    peerSnoozedTitle: (name, minutes) => `${name} 选择了稍后 ${minutes} 分钟`,
    remindAgain: (when) => `将于 ${when} 再次提醒`,
  },

  tabContacts: "伴侣与亲友",
  tabProfile: "我的形象",
  peerDndTitle: "对方已开启请勿打扰",
  pairedStatus: "已配对",
  unpairedSecret: "未配对",
  edit: "编辑",
  remove: "移除",
  unpairContact: "解除配对",
  confirmUnpairTitle: (name) => `解除与「${name}」的配对？`,
  confirmUnpairDesc: "双方将移除彼此，停止消息与提醒同步。历史记录保留。",
  confirmUnpairBtn: "确认解除",
  feedbackUnpairedContact: "已解除配对",
  addContact: "添加伴侣或亲友",
  contactNameLabel: "备注名",
  contactNamePlaceholder: "例如：老公 / 老婆 / 妈妈",
  contactRemarkPlaceholder: "留空时使用对方昵称",
  relationLabel: "关系分类",
  copied: "已复制",
  cancel: "取消",
  saveContact: "保存对象",
  confirmRemoveDesc: "从列表移除此对象，历史记录保留。",
  confirmRemoveContactTitle: (name) => `移除「${name}」？`,
  feedbackSavedContact: "已保存提醒对象",
  feedbackRemovedContact: "已移除对象",
  feedbackProfileUpdated: "个人资料已更新",
  feedbackCopyManual: "请手动选中复制口令",
  feedbackSyncSaved: "加密通道配置已保存并重连",
  feedbackSaveFailed: "保存失败",
  feedbackDeleteFailed: "删除失败",
  feedbackUpdateFailed: "更新失败",
  feedbackAutostartFailed: "设置开机自启失败",
  feedbackPrefsFailed: "保存偏好设置失败",

  myNicknameLabel: "我的昵称",
  myNicknamePlaceholder: "例如：CR / do",
  saveProfile: "保存资料",
  peerPopupPreviewLabel: "对方弹窗显示效果",
  previewBtn: "预览",
  avatarLabels: {
    girl_warm: "温柔女孩",
    boy_beanie: "冷帽男生",
    boy_sunny: "阳光男生",
    girl_glasses: "文艺女孩",
    family_elder: "亲友长辈",
    girl_long: "长发女孩",
    girl_curly: "卷发女孩",
    boy_clean: "清爽男生",
    boy_scholar: "书卷男生",
    elder_grandpa: "慈祥爷爷",
    xiaobai: "小白",
    xiaojinmao: "小金毛",
  },

  groupAppearanceGeneral: "外观与通用",
  groupNotifications: "通知与弹窗",
  groupSyncAbout: "更新与应用",
  themeLabel: "外观主题",
  themes: {
    system: "跟随系统",
    light: "浅色",
    dark: "深色",
  },
  languageLabel: "界面语言",
  autostartLabel: "开机自动启动心念",
  autostartUnavailable: "未打包测试运行暂不支持开机启动，正式应用可设置",
  dndLabel: "请勿打扰",
  autoExpandLabel: "自动展开通知",
  hideOnShareLabel: "共享屏幕时不显示弹窗",
  captureProtectionUnavailable: "当前系统无法检测远程屏幕共享。",
  captureProtectionLimited: "检测到共享时可隐藏通知。本机录屏可能显示通知。",
  versionLabel: "软件版本",
  autoDownloadUpdatesLabel: "自动下载更新",
  checkUpdatesBtn: "检查更新",
  checkingUpdates: "检查中...",
  upToDateLabel: "已是最新",
  updateAvailableLabel: (ver) => `发现 v${ver}`,
  downloadUpdateBtn: "下载更新",
  downloadingProgress: (pct) => (pct !== null ? `下载中 ${pct}%` : "下载中..."),
  readyToInstallLabel: (ver) => `v${ver} 已就绪`,
  installUpdateBtn: "安装更新",
  openReleasePageBtn: "前往下载",
  updateFailedLabel: "更新失败",
  updateRetryBtn: "重试",
  quitApp: "退出心念",

  enableE2eeSync: "启用跨设备加密同步（AES-256-GCM）",
  publicRelayLabel: "公共实时中继地址（免服务器）",
  resetDefault: "恢复默认",
  useTlsLabel: "使用 TLS 安全传输（8883）",
  collapseAuth: "收起自定义通道鉴权",
  expandAuth: "自定义私有 Broker 鉴权（可选）",
  usernamePlaceholder: "用户名（可选）",
  passwordPlaceholder: "密码（可选）",
  saveAndReconnect: "保存并重连",

  popupCompactNewMsg: "新消息",
  popupCompactNewMsgs: (count) => `${count} 条新消息`,
  popupCompactAria: (name) => `来自 ${name} 的新消息，点击展开`,
  popupQueueRemaining: (remaining) => `还有 ${remaining} 条`,
  popupSnooze: "稍后 10 分钟",
  popupSnoozeMoreAria: "选择稍后提醒时长",
  popupSnoozeOption: (m) => (m >= 60 && m % 60 === 0 ? `${m / 60} 小时后` : `${m} 分钟后`),
  popupUpdate: {
    availableHeader: "发现新版本",
    readyHeader: "新版本已下载",
    availableMessage: (v) => `心念 v${v} 可以下载了`,
    readyMessage: (v) => `心念 v${v} 已下载，可以安装了`,
    compactAvailable: "新版本",
    compactReady: "可安装",
    expandAria: (heading) => `${heading}，展开查看详情`,
    remind: (d) => `${d} 天后提醒我`,
    remindMoreAria: "选择几天后再提醒",
    download: "下载",
    install: "安装",
  },
  popupAck: "知道啦",
  popupReply: "回复",
  popupReplyPlaceholder: "回复消息...",
  popupReplySend: "发送",
  popupReplyContextAria: "回复原消息",
  popupReplyHeader: (message) => `回复 ${message}`,
  popupReplySnoozeHeader: (message) => `回复 ${message} · 稍后提醒`,
  popupQuickSendTo: "发给",
  popupQuickSendPlaceholder: (name) => `发消息给 ${name}...`,
  popupQuickSendTargetAria: "选择发送对象",
  popupQuickSendCloseAria: "关闭快捷发送",
  popupQuickSendUnpaired: "未配对",
  popupScheduledHeader: "定时提醒",
  popupScheduledSnoozeHeader: "定时提醒 · 稍后提醒",
  popupFromSnoozeHeader: (name) => `来自 ${name} · 稍后提醒`,
  timeNow: "现在",
  timeMinutesAgo: (m) => `${m} 分钟前`,
  timeHoursAgo: (h) => `${h} 小时前`,
  timeYesterday: "昨天",
  timeTwoDaysAgo: "前天",

  updateNowBtn: "现在更新",
  updateDownloadShort: (ver) => (ver ? `下载 v${ver}` : "下载更新"),

  shortcuts: {
    title: "快捷键",
    quickSendLabel: "快捷发送消息",
    quickSendHint: "点击右侧快捷键后按下组合键即可修改，按 Esc 取消、Delete 清除。全局按下可从顶部灵动岛快速发消息。",
    pressKeys: "按下快捷键…",
    notSet: "未设置",
    resetDefault: "恢复默认",
    clearShortcut: "清除",
    needModifier: "请包含 Control、Option 或 Command 键",
    needWindowsModifier: "请包含 Ctrl、Alt 或 Win 键",
    windowsSpaceLabel: "空格",
    keypadUnsupported: "请使用主键盘上的按键",
    saved: "快捷键已更新",
    cleared: "快捷键已清除",
    unsupported: "当前平台暂不支持全局快捷键。",
    recordAria: (current) => (current ? `修改快捷发送消息快捷键，当前为 ${current}` : "设置快捷发送消息快捷键"),
  },

  myDevices: { title: "我的设备", description: "多台电脑同步数据，一处已读，其他不再提醒。", name: "这台电脑的名称", addAnother: "添加另一台电脑", generate: "生成我的设备配对码", showCode: "显示我的设备配对码", pairingCode: "我的设备配对码", copy: "复制配对码", copied: "已复制", privateCode: "配对时请保持两台电脑在线。", joinLabel: "输入已有电脑的配对码", join: "加入我的设备", working: "正在处理", devices: "已加入的设备", thisDevice: "这台电脑", notLinked: "尚未添加其他设备", offline: "离线，等待同步", ready: "已同步", syncing: "正在同步设备与已读记录", waiting: "两台电脑需使用相同的加密通道。", failed: "操作未完成，请重试。", removed: "此设备已移除", removedHelp: "重新配对后可继续同步。", removeDevice: (name) => `移除 ${name}`, confirmRemoveTitle: (name) => `移除「${name}」？`, confirmRemoveDesc: "移除后，这台电脑将停止同步消息和提醒。已有记录会保留。", confirmRemove: "确认移除", errors: { cannot_remove_current_device: "无法在这里移除这台电脑。", device_not_linked: "这台电脑尚未加入设备组。", device_not_found: "未找到此设备，请刷新后重试。", device_removed: "这台电脑已移除，请重新配对。",  invalid_device_code: "配对码无效，请复制完整的 DP-MY 配对码。", invalid_device_name: "请输入 1–40 个字的设备名称。", device_already_linked: "这台电脑已经加入另一组设备。", device_sync_pending: "正在等待已有电脑同步，请稍后重试。", device_preview_link: "请使用双设备测试网页验证配对与同步。" } },
  friends: {
    codeLabel: "我的好友码",
    codeHint: "对方输入这个码向你发出请求，你同意后即可互发提醒。",
    copy: "复制",
    reset: "重置",
    resetTitle: "重置好友码？",
    resetDesc: "旧好友码将失效，已收到的请求不受影响。",
    resetConfirm: "重置好友码",
    requestsTitle: "新的请求",
    addedTitle: "已添加",
    wantsToAdd: (r) => `想添加你为${ZH_CN_RELATION[r] ?? "挚友"}`,
    accept: "同意",
    ignore: "忽略",
    waiting: "等待对方同意",
    inputLabel: "对方的好友码",
    inputHint: "对方可在「我们 › 伴侣与亲友」底部找到好友码。",
    send: "发送请求",
    resend: "重新发送",
    withdraw: "撤回请求",
    withdrawTitle: (name) => `撤回发给「${name}」的请求？`,
    withdrawDesc: "对方将不再看到这条请求。",
    sent: "请求已发送",
    added: (name) => `已添加「${name}」`,
    withdrawn: "已撤回请求",
    badgeAria: (n) => `${n} 个新的好友请求`,
    popupHeader: "好友请求",
    popupRequest: (name, r) => `${name} 想添加你为${ZH_CN_RELATION[r] ?? "挚友"}`,
    popupAccepted: (name) => `${name} 已同意，可以互发提醒了`,
    popupLater: "稍后",
    popupCompact: "好友请求",
    errors: {
      invalid_friend_code: "好友码格式不正确，请复制完整的 DPF2 好友码。",
      own_friend_code: "这是你自己的好友码。",
      friend_request_pending: "已向这个好友码发送请求，正在等待对方同意。",
      friend_request_not_found: "这条请求已失效。",
      invalid_relation: "请选择关系分类。",
    },
  },
  avatarEditor: { upload: "上传头像", replace: "更换头像", customAvatar: "自定义头像", unsupported: "请选择 PNG、JPG、WebP 或 GIF 图片。", tooLarge: "图片不能超过 10MB。", gifTooLarge: "GIF 动图不能超过 380KB。", unreadable: "无法读取此图片，请换一张重试。" },
};

const ZH_TW: Messages = {
  backendErrors: {
    "请输入提醒内容": "請輸入提醒內容", "请输入想说的话": "請輸入想說的話",
    "昵称不能为空": "暱稱不能為空", "提醒对象名称不能为空": "提醒對象名稱不能為空",
    "不能删除「自己」": "不能移除「自己」", "对方设置的提醒不能修改": "對方設定的提醒不能修改",
    "公共同步通道地址不能为空": "請輸入加密通道位址", invalid_custom_avatar: "頭像無效或過大，請重新上傳",
    pairing_code_revoked: "此配對已解除，請產生新口令重新配對",
    pairing_change_requires_unpair: "請先解除現有配對，再使用新口令重新配對",
    autostart_change_failed: "無法變更系統自動啟動設定，請重試",
    autostart_requires_approval: "請在系統設定的登入項目中允許心念自動啟動",
    autostart_save_failed: "設定未儲存，系統自動啟動已恢復原狀，請重試",
    autostart_restore_failed: "設定未儲存，請檢查系統的啟動應用程式設定",
    update_in_progress: "正在處理更新，請稍後再試",
    update_check_failed: "無法檢查更新，請重試",
    update_download_failed: "更新下載失敗，請重試",
    update_install_failed: "無法啟動安裝，請重新檢查更新",
    "当前没有可回复的提醒": "目前沒有可回覆的提醒",
    "该提醒已关闭或已切换": "此提醒已關閉或已切換",
    "好友请求无法直接回复": "好友請求無法直接回覆",
    "该对象当前无法回复": "此對象目前無法回覆",
    "未找到对应的提醒对象": "找不到此對象，請重新選擇",
    "未找到该提醒": "找不到此提醒",
    "请至少添加一个有效的提醒时间（HH:MM）": "請至少新增一個有效的提醒時間",
    "请选择有效的日期（YYYY-MM-DD）": "請選擇有效的日期",
    "请选择有效的时间（HH:MM）": "請選擇有效的時間",
    "请选择有效的提醒时间": "請選擇有效的提醒時間",
    invalid_update_reminder: "請重新選擇更新提醒時間",
    autostart_unavailable: "目前環境不支援開機自動啟動",
    invalid_shortcut: "快捷鍵無效，請重新錄製",
    reminder_recipient_changed: "提醒對象已在另一台電腦上變更，請重新選擇",
    recipient_changed: "收件人已變更，請重新選擇",
    once_time_in_past: "請選擇目前或將來的提醒時間",
    shortcut_registration_failed: "此快捷鍵已被系統或其他應用佔用，請換一組",
  },
  appName: "心念",
  appTitle: "DearPing · 心念",
  loadingApp: "載入心念中...",
  back: "返回",

  settings: "設定",
  encryptedChannel: "加密通道",
  allHistory: "全部紀錄",
  peopleNavTitle: "情侶與親友",

  navActivity: "提醒與紀錄",
  navPeople: "我們",
  navRemindersBtn: "提醒",
  navRemindersAria: (n) => (n > 0 ? `提醒與紀錄（${n} 個進行中）` : "提醒與紀錄"),
  navPairAria: (peer) => (peer ? `我們：我和 ${peer}` : "我們：新增伴侶或親友"),
  titleAddContact: "新增對象",
  titleEditContact: "編輯對象",
  titleEditAvatar: "編輯形象",
  titleEditReminder: "編輯提醒",
  tabReminders: "提醒",
  tabHistory: "紀錄",
  labelWhen: "時間",
  whenNow: "現在",
  whenDaily: "每天",
  whenOnce: "某天",
  manageContacts: "管理對象…",
  sentDone: "已傳送",
  savedDone: "已儲存",
  saveChanges: "儲存修改",
  toastReminderUpdated: "提醒已更新",
  emptyReminders: "還沒有定時提醒。在傳送頁選「每天」或「某天」即可設定",
  avatarRowLabel: "彈窗形象",
  changeAvatar: "更換",
  discardTitle: "放棄未儲存的修改？",
  discardDesc: "離開後，本頁的修改不會儲存。",
  discardConfirm: "放棄修改",
  keepEditing: "繼續編輯",

  syncConnectedTooltip: (rooms) => `端對端加密已連線（${rooms} 個房間）`,
  syncConnectingTooltip: "正在連線加密同步通道...",
  syncErrorTooltip: "加密同步通道重新連線中，點擊檢視",
  syncLocalTooltip: "本機模式（點擊設定加密配對）",
  syncShort: {
    disabled: "已關閉",
    idle: "待配對",
    connecting: "連線中",
    connected: "已連線",
    error: "重連中",
  },
  syncLong: {
    disabled: "已關閉外部同步（僅本機）",
    idle: "待配對（新增好友碼配對後自動連線）",
    connecting: "正在加密連線公共通道...",
    connected: (rooms) => `已端對端加密連線（${rooms} 個配對房間）`,
    error: "連線失敗，正在重新連線…",
  },

  modeScheduled: "定時提醒",
  modeInstant: "立即傳送",
  labelContent: "內容",
  labelTarget: "傳給",
  labelRepeat: "提醒方式",
  replyLabel: "回覆",
  cancelReplyAria: "取消回覆",
  placeholderScheduled: "記得喝水！",
  placeholderInstant: "記得喝水！",
  repeatDaily: "每天重複",
  repeatOnce: "僅一次",
  dailyTimesTitle: "每天提醒時間",
  addTime: "新增時間",
  removeTimeKeepOne: "至少保留一個提醒時間",
  removeTimeTooltip: "刪除此時間點",
  recentSentTitle: "最近傳送",
  removeRecentMessage: (message) => `移除最近傳送：${message}`,
  processing: "處理中...",
  saveReminder: "儲存提醒",
  sendNow: "立即傳送",
  actionFailed: "操作失敗，請重試",
  unpairedHintPrefix: (name) => `「${name}」尚未配對，`,
  unpairedHintAction: "加入好友碼即可跨裝置送達",
  selfTooltip: "提醒自己（本機彈窗）",
  pairedTooltip: (name) => `${name}（已加密配對）`,
  unpairedTooltip: (name) => `${name}（尚未配對）`,
  dndSuffix: " · 請勿打擾",
  relations: {
    self_user: "自己",
    partner: "伴侶",
    family: "家人",
    friend: "摯友",
  },

  timeCaption: "時間",
  dateCaption: "日期",
  selectTimeAria: "選擇時間",
  selectDateAria: "選擇日期",
  done: "完成",
  hoursLabel: "小時",
  minutesLabel: "分鐘",
  prevMonth: "上個月",
  nextMonth: "下個月",
  today: "今天",
  tomorrow: "明天",
  dayAfterTomorrow: "後天",
  weekdays: ["一", "二", "三", "四", "五", "六", "日"],

  toastSavedUnpairedTitle: "已儲存提醒（對方尚未配對）",
  toastSavedUnpairedSub: (name) => `為 ${name} 設好後，配對即自動同步`,
  toastGoPair: "去配對",
  toastSavedRemoteTitle: "已儲存跨裝置定時提醒",
  toastSavedLocalTitle: "已儲存本機定時提醒",
  toastSavedSub: (name, nextLabel) =>
    nextLabel ? `傳給 ${name} · 下次 ${nextLabel}` : `傳給 ${name}`,
  toastSavedDone: "已生效",
  toastPingUnpairedTitle: "已記錄訊息（對方尚未配對）",
  toastPingUnpairedSub: (name) => `填寫 ${name} 的好友碼，對方同意後即可送達`,
  toastPingRemoteTitle: "已傳送跨裝置即時提醒",
  toastPingLocalTitle: "已彈出即時提醒",
  toastPingSub: (name, content) => `傳給 ${name} · ${content}`,

  closeNoticeAria: "關閉提示",
  fromPeer: (name) => `來自 ${name}`,
  toPeer: (name) => `傳給 ${name}`,
  pausedLabel: "已暫停",
  nextTriggerPrefix: (label) => `下次 ${label}`,
  triggeredLabel: "已觸發",
  acknowledgedTag: " · 已知道",
  moreActionsAria: "更多操作",
  menuPause: "暫停提醒",
  menuResume: "恢復提醒",
  menuDelete: "刪除",
  reminderDeleteTitle: "刪除此提醒？",
  reminderDeleteDesc: "刪除後不再按時提醒，且無法復原。",
  reminderDeleteConfirm: "刪除提醒",

  historyAll: "全部",
  historyEmpty: "還沒有收發紀錄",
  historyResend: "再次傳送",
  historyReply: "回覆",
  historyDelete: "刪除紀錄",
  historyDeleteTitle: "刪除此紀錄？",
  historyDeleteDesc: "從我的裝置中刪除此紀錄，訊息和提醒不受影響。",
  historyMessageMissing: "原訊息已無法使用，不能再次傳送",
  historyReplyMessageMissing: "原訊息已無法使用，不能回覆",
  historyRecipientUnavailable: "對象未配對或已移除",
  historyStatus: {
    scheduled: "已設定",
    sent: "已傳送",
    delivered: "已彈出",
    snoozed: "稍後提醒",
    acknowledged: "已知道",
  },
  historyDetail: {
    sentTo: (name) => `立即傳送給 ${name}`,
    repliedTo: (name) => `回覆 ${name}`,
    replied: "已回覆",
    acked: "已點擊「知道啦」",
    snoozedFor: (m) => `稍後 ${m} 分鐘再提醒`,
    queued: (h) => `已暫存待補發 · ${h}`,
    shown: (h) => `已彈出提醒 · ${h}`,
    receivedFrom: (name) => `收到來自 ${name} 的即時訊息`,
    fromPeerReply: (name, msg) => `來自 ${name} · 回覆 ${msg}`,
    peerAcked: "對方已確認收到",
    peerAckedTitle: (name) => `${name} 已點擊「知道啦」`,
    peerSnoozedTitle: (name, minutes) => `${name} 選擇了稍後 ${minutes} 分鐘`,
    remindAgain: (when) => `將於 ${when} 再次提醒`,
  },

  tabContacts: "伴侶與親友",
  tabProfile: "我的形象",
  peerDndTitle: "對方已開啟請勿打擾",
  pairedStatus: "已配對",
  unpairedSecret: "未配對",
  edit: "編輯",
  remove: "移除",
  unpairContact: "解除配對",
  confirmUnpairTitle: (name) => `解除與「${name}」的配對？`,
  confirmUnpairDesc: "雙方將移除彼此，停止訊息與提醒同步。歷史紀錄保留。",
  confirmUnpairBtn: "確認解除",
  feedbackUnpairedContact: "已解除配對",
  addContact: "新增伴侶或親友",
  contactNameLabel: "備註名",
  contactNamePlaceholder: "例如：老公 / 老婆 / 媽媽",
  contactRemarkPlaceholder: "留空時使用對方暱稱",
  relationLabel: "關係分類",
  copied: "已複製",
  cancel: "取消",
  saveContact: "儲存對象",
  confirmRemoveDesc: "從列表移除此對象，歷史紀錄保留。",
  confirmRemoveContactTitle: (name) => `移除「${name}」？`,
  feedbackSavedContact: "已儲存提醒對象",
  feedbackRemovedContact: "已移除對象",
  feedbackProfileUpdated: "個人資料已更新",
  feedbackCopyManual: "請手動選取複製口令",
  feedbackSyncSaved: "加密通道設定已儲存並重新連線",
  feedbackSaveFailed: "儲存失敗",
  feedbackDeleteFailed: "刪除失敗",
  feedbackUpdateFailed: "更新失敗",
  feedbackAutostartFailed: "設定開機自動啟動失敗",
  feedbackPrefsFailed: "儲存偏好設定失敗",

  myNicknameLabel: "我的暱稱",
  myNicknamePlaceholder: "例如：CR / do",
  saveProfile: "儲存資料",
  peerPopupPreviewLabel: "對方彈窗顯示效果",
  previewBtn: "預覽",
  avatarLabels: {
    girl_warm: "溫柔女孩",
    boy_beanie: "冷帽男生",
    boy_sunny: "陽光男生",
    girl_glasses: "文藝女孩",
    family_elder: "親友長輩",
    girl_long: "長髮女孩",
    girl_curly: "捲髮女孩",
    boy_clean: "清爽男生",
    boy_scholar: "書卷男生",
    elder_grandpa: "慈祥爺爺",
    xiaobai: "小白",
    xiaojinmao: "小金毛",
  },

  groupAppearanceGeneral: "外觀與一般",
  groupNotifications: "通知與彈窗",
  groupSyncAbout: "更新與應用",
  themeLabel: "外觀主題",
  themes: {
    system: "跟隨系統",
    light: "淺色",
    dark: "深色",
  },
  languageLabel: "介面語言",
  autostartLabel: "開機自動啟動心念",
  autostartUnavailable: "未封裝測試執行暫不支援開機啟動，正式應用可設定",
  dndLabel: "請勿打擾",
  autoExpandLabel: "自動展開通知",
  hideOnShareLabel: "共享螢幕時不顯示彈窗",
  captureProtectionUnavailable: "目前的系統無法偵測遠端螢幕共享。",
  captureProtectionLimited: "偵測到共享時可隱藏通知。本機錄影可能顯示通知。",
  versionLabel: "軟體版本",
  autoDownloadUpdatesLabel: "自動下載更新",
  checkUpdatesBtn: "檢查更新",
  checkingUpdates: "檢查中...",
  upToDateLabel: "已是最新",
  updateAvailableLabel: (ver) => `發現 v${ver}`,
  downloadUpdateBtn: "下載更新",
  downloadingProgress: (pct) => (pct !== null ? `下載中 ${pct}%` : "下載中..."),
  readyToInstallLabel: (ver) => `v${ver} 已就緒`,
  installUpdateBtn: "安裝更新",
  openReleasePageBtn: "前往下載",
  updateFailedLabel: "更新失敗",
  updateRetryBtn: "重試",
  quitApp: "結束心念",

  enableE2eeSync: "啟用跨裝置加密同步（AES-256-GCM）",
  publicRelayLabel: "公共即時中繼位址（免伺服器）",
  resetDefault: "恢復預設",
  useTlsLabel: "使用 TLS 安全傳輸（8883）",
  collapseAuth: "收起自訂通道驗證",
  expandAuth: "自訂私有 Broker 驗證（選填）",
  usernamePlaceholder: "使用者名稱（選填）",
  passwordPlaceholder: "密碼（選填）",
  saveAndReconnect: "儲存並重連",

  popupCompactNewMsg: "新訊息",
  popupCompactNewMsgs: (count) => `${count} 則新訊息`,
  popupCompactAria: (name) => `來自 ${name} 的新訊息，點擊展開`,
  popupQueueRemaining: (remaining) => `還有 ${remaining} 則`,
  popupSnooze: "稍後 10 分鐘",
  popupSnoozeMoreAria: "選擇稍後提醒時長",
  popupSnoozeOption: (m) => (m >= 60 && m % 60 === 0 ? `${m / 60} 小時後` : `${m} 分鐘後`),
  popupUpdate: {
    availableHeader: "發現新版本",
    readyHeader: "新版本已下載",
    availableMessage: (v) => `心念 v${v} 可以下載了`,
    readyMessage: (v) => `心念 v${v} 已下載，可以安裝了`,
    compactAvailable: "新版本",
    compactReady: "可安裝",
    expandAria: (heading) => `${heading}，展開查看詳情`,
    remind: (d) => `${d} 天後提醒我`,
    remindMoreAria: "選擇幾天後再提醒",
    download: "下載",
    install: "安裝",
  },
  popupAck: "知道啦",
  popupReply: "回覆",
  popupReplyPlaceholder: "回覆訊息...",
  popupReplySend: "傳送",
  popupReplyContextAria: "回覆原訊息",
  popupReplyHeader: (message) => `回覆 ${message}`,
  popupReplySnoozeHeader: (message) => `回覆 ${message} · 稍後提醒`,
  popupQuickSendTo: "傳給",
  popupQuickSendPlaceholder: (name) => `傳訊息給 ${name}...`,
  popupQuickSendTargetAria: "選擇傳送對象",
  popupQuickSendCloseAria: "關閉快捷傳送",
  popupQuickSendUnpaired: "未配對",
  popupScheduledHeader: "定時提醒",
  popupScheduledSnoozeHeader: "定時提醒 · 稍後提醒",
  popupFromSnoozeHeader: (name) => `來自 ${name} · 稍後提醒`,
  timeNow: "現在",
  timeMinutesAgo: (m) => `${m} 分鐘前`,
  timeHoursAgo: (h) => `${h} 小時前`,
  timeYesterday: "昨天",
  timeTwoDaysAgo: "前天",

  updateNowBtn: "立即更新",
  updateDownloadShort: (ver) => (ver ? `下載 v${ver}` : "下載更新"),

  shortcuts: {
    title: "快捷鍵",
    quickSendLabel: "快捷傳送訊息",
    quickSendHint: "點擊右側快捷鍵後按下組合鍵即可修改，按 Esc 取消、Delete 清除。全域按下可從頂部靈動島快速傳訊息。",
    pressKeys: "按下快捷鍵…",
    notSet: "未設定",
    resetDefault: "恢復預設",
    clearShortcut: "清除",
    needModifier: "請包含 Control、Option 或 Command 鍵",
    needWindowsModifier: "請包含 Ctrl、Alt 或 Win 鍵",
    windowsSpaceLabel: "空格",
    keypadUnsupported: "請使用主鍵盤上的按鍵",
    saved: "快捷鍵已更新",
    cleared: "快捷鍵已清除",
    unsupported: "目前平台暫不支援全域快捷鍵。",
    recordAria: (current) => (current ? `修改快捷傳送訊息快捷鍵，目前為 ${current}` : "設定快捷傳送訊息快捷鍵"),
  },

  myDevices: { title: "我的裝置", description: "多台電腦同步資料，一處已讀，其他不再提醒。", name: "這台電腦的名稱", addAnother: "新增另一台電腦", generate: "產生我的裝置配對碼", showCode: "顯示我的裝置配對碼", pairingCode: "我的裝置配對碼", copy: "複製配對碼", copied: "已複製", privateCode: "配對時請保持兩台電腦連線。", joinLabel: "輸入既有電腦的配對碼", join: "加入我的裝置", working: "處理中", devices: "已加入的裝置", thisDevice: "這台電腦", notLinked: "尚未新增其他裝置", offline: "離線，等待同步", ready: "已同步", syncing: "正在同步裝置與已讀紀錄", waiting: "兩台電腦需使用相同的加密通道。", failed: "操作未完成，請重試。", removed: "此裝置已移除", removedHelp: "重新配對後可繼續同步。", removeDevice: (name) => `移除 ${name}`, confirmRemoveTitle: (name) => `移除「${name}」？`, confirmRemoveDesc: "移除後，這台電腦將停止同步訊息和提醒。既有紀錄會保留。", confirmRemove: "確認移除", errors: { cannot_remove_current_device: "無法在這裡移除此電腦。", device_not_linked: "此電腦尚未加入裝置群組。", device_not_found: "找不到此裝置，請重新整理後重試。", device_removed: "此電腦已移除，請重新配對。",  invalid_device_code: "配對碼無效，請複製完整的 DP-MY 配對碼。", invalid_device_name: "請輸入 1–40 個字的裝置名稱。", device_already_linked: "這台電腦已加入另一組裝置。", device_sync_pending: "正在等待既有電腦同步，請稍後重試。", device_preview_link: "請使用雙裝置測試網頁驗證配對與同步。" } },
  friends: {
    codeLabel: "我的好友碼",
    codeHint: "對方輸入這個碼向你發出請求，你同意後即可互傳提醒。",
    copy: "複製",
    reset: "重設",
    resetTitle: "重設好友碼？",
    resetDesc: "舊好友碼將失效，已收到的請求不受影響。",
    resetConfirm: "重設好友碼",
    requestsTitle: "新的請求",
    addedTitle: "已新增",
    wantsToAdd: (r) => `想新增你為${ZH_TW_RELATION[r] ?? "摯友"}`,
    accept: "同意",
    ignore: "忽略",
    waiting: "等待對方同意",
    inputLabel: "對方的好友碼",
    inputHint: "對方可在「我們 › 伴侶與親友」底部找到好友碼。",
    send: "傳送請求",
    resend: "重新傳送",
    withdraw: "撤回請求",
    withdrawTitle: (name) => `撤回傳給「${name}」的請求？`,
    withdrawDesc: "對方將不再看到這則請求。",
    sent: "請求已傳送",
    added: (name) => `已新增「${name}」`,
    withdrawn: "已撤回請求",
    badgeAria: (n) => `${n} 則新的好友請求`,
    popupHeader: "好友請求",
    popupRequest: (name, r) => `${name} 想新增你為${ZH_TW_RELATION[r] ?? "摯友"}`,
    popupAccepted: (name) => `${name} 已同意，可以互傳提醒了`,
    popupLater: "稍後",
    popupCompact: "好友請求",
    errors: {
      invalid_friend_code: "好友碼格式不正確，請複製完整的 DPF2 好友碼。",
      own_friend_code: "這是你自己的好友碼。",
      friend_request_pending: "已向這個好友碼傳送請求，正在等待對方同意。",
      friend_request_not_found: "這則請求已失效。",
      invalid_relation: "請選擇關係分類。",
    },
  },
  avatarEditor: { upload: "上傳頭像", replace: "更換頭像", customAvatar: "自訂頭像", unsupported: "請選擇 PNG、JPG、WebP 或 GIF 圖片。", tooLarge: "圖片不能超過 10MB。", gifTooLarge: "GIF 動圖不能超過 380KB。", unreadable: "無法讀取此圖片，請換一張重試。" },
};

const EN: Messages = {
  backendErrors: {
    "请输入提醒内容": "Enter reminder text", "请输入想说的话": "Enter a message",
    "昵称不能为空": "Enter a nickname", "提醒对象名称不能为空": "Enter a contact name",
    "不能删除「自己」": "You cannot remove yourself", "对方设置的提醒不能修改": "Reminders from others cannot be edited",
    "公共同步通道地址不能为空": "Enter the encrypted sync server address", invalid_custom_avatar: "This avatar is invalid or too large. Upload it again.",
    pairing_code_revoked: "This pairing has ended. Generate a new code to pair again.",
    pairing_change_requires_unpair: "Unpair first, then use a new code to pair again.",
    autostart_change_failed: "Unable to change startup settings. Please try again.",
    autostart_requires_approval: "Allow DearPing in System Settings under Login Items.",
    autostart_save_failed: "Settings were not saved. Startup was restored. Please try again.",
    autostart_restore_failed: "Settings were not saved. Check this app in your system's startup settings.",
    update_in_progress: "An update is in progress. Try again in a moment.",
    update_check_failed: "Could not check for updates. Try again.",
    update_download_failed: "Could not download the update. Try again.",
    update_install_failed: "Could not start the installer. Check for updates again.",
    "当前没有可回复的提醒": "There is no active notification to reply to",
    "该提醒已关闭或已切换": "This notification has closed or changed",
    "好友请求无法直接回复": "Friend requests cannot be replied to directly",
    "该对象当前无法回复": "This contact is not available for replies",
    "未找到对应的提醒对象": "Contact not found. Choose a recipient again.",
    "未找到该提醒": "Reminder not found.",
    "请至少添加一个有效的提醒时间（HH:MM）": "Add at least one valid reminder time.",
    "请选择有效的日期（YYYY-MM-DD）": "Choose a valid date.",
    "请选择有效的时间（HH:MM）": "Choose a valid time.",
    "请选择有效的提醒时间": "Choose a valid reminder time.",
    invalid_update_reminder: "Choose when to be reminded about the update.",
    autostart_unavailable: "Launch at startup is unavailable here.",
    invalid_shortcut: "Invalid shortcut. Record it again.",
    reminder_recipient_changed: "The recipient changed on another computer. Choose a recipient again.",
    recipient_changed: "The recipient changed. Choose a recipient again.",
    once_time_in_past: "Choose the current minute or a future reminder time.",
    shortcut_registration_failed: "That shortcut is already in use. Try another combination.",
  },
  appName: "DearPing",
  appTitle: "DearPing",
  loadingApp: "Loading DearPing...",
  back: "Back",

  settings: "Settings",
  encryptedChannel: "Encrypted Sync",
  allHistory: "History",
  peopleNavTitle: "People",

  navActivity: "Reminders & History",
  navPeople: "Us",
  navRemindersBtn: "Reminders",
  navRemindersAria: (n) => (n > 0 ? `Reminders & History (${n} active)` : "Reminders & History"),
  navPairAria: (peer) => (peer ? `Us: me and ${peer}` : "Us: add a partner or friend"),
  titleAddContact: "Add Person",
  titleEditContact: "Edit Person",
  titleEditAvatar: "Edit Avatar",
  titleEditReminder: "Edit Reminder",
  tabReminders: "Reminders",
  tabHistory: "History",
  labelWhen: "When",
  whenNow: "Now",
  whenDaily: "Daily",
  whenOnce: "Once",
  manageContacts: "Manage People…",
  sentDone: "Sent",
  savedDone: "Saved",
  saveChanges: "Save Changes",
  toastReminderUpdated: "Reminder updated",
  emptyReminders: "No scheduled reminders yet. Pick \"Daily\" or \"Once\" on the Send page to add one.",
  avatarRowLabel: "Popup avatar",
  changeAvatar: "Change",
  discardTitle: "Discard unsaved changes?",
  discardDesc: "Changes on this page won't be saved.",
  discardConfirm: "Discard",
  keepEditing: "Keep Editing",

  syncConnectedTooltip: (rooms) => `E2EE connected (${rooms} paired)`,
  syncConnectingTooltip: "Connecting to encrypted relay...",
  syncErrorTooltip: "Reconnecting to encrypted relay",
  syncLocalTooltip: "Local mode (click to pair)",
  syncShort: {
    disabled: "Off",
    idle: "Unpaired",
    connecting: "Connecting",
    connected: "Connected",
    error: "Reconnecting",
  },
  syncLong: {
    disabled: "External sync disabled (local only)",
    idle: "Add a friend code to connect automatically",
    connecting: "Connecting to public encrypted relay...",
    connected: (rooms) => `E2EE connected (${rooms} paired room${rooms === 1 ? "" : "s"})`,
    error: "Connection failed. Reconnecting…",
  },

  modeScheduled: "Scheduled",
  modeInstant: "Send Now",
  labelContent: "Message",
  labelTarget: "To",
  labelRepeat: "Repeat",
  replyLabel: "Reply",
  cancelReplyAria: "Cancel reply",
  placeholderScheduled: "Remember to drink water!",
  placeholderInstant: "Remember to drink water!",
  repeatDaily: "Daily",
  repeatOnce: "Once",
  dailyTimesTitle: "Daily times",
  addTime: "Add Time",
  removeTimeKeepOne: "Keep at least one time",
  removeTimeTooltip: "Remove time",
  recentSentTitle: "Recent",
  removeRecentMessage: (message) => `Remove recent message: ${message}`,
  processing: "Working...",
  saveReminder: "Save",
  sendNow: "Send Now",
  actionFailed: "Something went wrong. Please retry.",
  unpairedHintPrefix: (name) => `"${name}" isn't paired yet. `,
  unpairedHintAction: "Add their friend code",
  selfTooltip: "Remind yourself (this device)",
  pairedTooltip: (name) => `${name} (Paired E2EE)`,
  unpairedTooltip: (name) => `${name} (Not paired)`,
  dndSuffix: " · Do Not Disturb",
  relations: {
    self_user: "Me",
    partner: "Partner",
    family: "Family",
    friend: "Friend",
  },

  timeCaption: "Time",
  dateCaption: "Date",
  selectTimeAria: "Select Time",
  selectDateAria: "Select date",
  done: "Done",
  hoursLabel: "Hour",
  minutesLabel: "Minute",
  prevMonth: "Previous month",
  nextMonth: "Next month",
  today: "Today",
  tomorrow: "Tomorrow",
  dayAfterTomorrow: "In 2 Days",
  weekdays: ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"],

  toastSavedUnpairedTitle: "Saved (not yet paired)",
  toastSavedUnpairedSub: (name) => `Will sync automatically once paired with ${name}`,
  toastGoPair: "Pair Now",
  toastSavedRemoteTitle: "Cross-device reminder saved",
  toastSavedLocalTitle: "Local reminder saved",
  toastSavedSub: (name, nextLabel) =>
    nextLabel ? `To ${name} · Next ${nextLabel}` : `To ${name}`,
  toastSavedDone: "Active",
  toastPingUnpairedTitle: "Saved (not yet paired)",
  toastPingUnpairedSub: (name) => `Add ${name}'s friend code to deliver`,
  toastPingRemoteTitle: "Instant ping sent",
  toastPingLocalTitle: "Instant ping shown",
  toastPingSub: (name, content) => `To ${name} · ${content}`,

  closeNoticeAria: "Dismiss notice",
  fromPeer: (name) => `From ${name}`,
  toPeer: (name) => `To ${name}`,
  pausedLabel: "Paused",
  nextTriggerPrefix: (label) => `Next ${label}`,
  triggeredLabel: "Triggered",
  acknowledgedTag: " · Seen",
  moreActionsAria: "More actions",
  menuPause: "Pause",
  menuResume: "Resume",
  menuDelete: "Delete",
  reminderDeleteTitle: "Delete this reminder?",
  reminderDeleteDesc: "It won't remind you again. This can't be undone.",
  reminderDeleteConfirm: "Delete Reminder",

  historyAll: "All",
  historyEmpty: "No history yet.",
  historyResend: "Send Again",
  historyReply: "Reply",
  historyDelete: "Delete Record",
  historyDeleteTitle: "Delete this record?",
  historyDeleteDesc: "Deletes this record from your devices. Messages and reminders stay.",
  historyMessageMissing: "The original message is no longer available.",
  historyReplyMessageMissing: "The original message is no longer available.",
  historyRecipientUnavailable: "Contact is unpaired or no longer available",
  historyStatus: {
    scheduled: "Scheduled",
    sent: "Sent",
    delivered: "Shown",
    snoozed: "Snoozed",
    acknowledged: "Seen",
  },
  historyDetail: {
    sentTo: (name) => `Instant message to ${name}`,
    repliedTo: (name) => `Replied to ${name}`,
    replied: "Replied",
    acked: "Tapped \"Got It\"",
    snoozedFor: (m) => `Snoozed for ${m} min`,
    queued: (h) => `Held for later · ${h}`,
    shown: (h) => `Shown · ${h}`,
    receivedFrom: (name) => `Instant message from ${name}`,
    fromPeerReply: (name, msg) => `From ${name} · Reply to ${msg}`,
    peerAcked: "They got it",
    peerAckedTitle: (name) => `${name} tapped "Got It"`,
    peerSnoozedTitle: (name, minutes) => `${name} snoozed for ${minutes} min`,
    remindAgain: (when, isClock) =>
      isClock ? `Reminds again at ${when}` : `Reminds again ${when.toLowerCase()}`,
  },

  tabContacts: "People",
  tabProfile: "My Avatar",
  peerDndTitle: "Do Not Disturb is on",
  pairedStatus: "Paired",
  unpairedSecret: "Not paired",
  edit: "Edit",
  remove: "Remove",
  unpairContact: "Unpair",
  confirmUnpairTitle: (name) => `Unpair with "${name}"?`,
  confirmUnpairDesc: "Removes you from each other's lists and stops message and reminder sync. History stays.",
  confirmUnpairBtn: "Unpair",
  feedbackUnpairedContact: "Pairing ended",
  addContact: "Add Partner or Loved One",
  contactNameLabel: "Contact alias",
  contactNamePlaceholder: "e.g., Honey / Mom / Alex",
  contactRemarkPlaceholder: "Leave blank to use their nickname",
  relationLabel: "Relationship",
  copied: "Copied",
  cancel: "Cancel",
  saveContact: "Save",
  confirmRemoveDesc: "Removes this contact from your list. History stays.",
  confirmRemoveContactTitle: (name) => `Remove "${name}"?`,
  feedbackSavedContact: "Contact saved",
  feedbackRemovedContact: "Contact removed",
  feedbackProfileUpdated: "Profile updated",
  feedbackCopyManual: "Please copy the code manually",
  feedbackSyncSaved: "Sync settings saved & reconnecting",
  feedbackSaveFailed: "Save failed",
  feedbackDeleteFailed: "Delete failed",
  feedbackUpdateFailed: "Update failed",
  feedbackAutostartFailed: "Failed to update launch at startup",
  feedbackPrefsFailed: "Failed to save preference",

  myNicknameLabel: "My nickname",
  myNicknamePlaceholder: "e.g., Alex / CR",
  saveProfile: "Save Profile",
  peerPopupPreviewLabel: "How they see your popup",
  previewBtn: "Preview",
  avatarLabels: {
    girl_warm: "Cozy Girl",
    boy_beanie: "Beanie Boy",
    boy_sunny: "Sunny Boy",
    girl_glasses: "Bookish Girl",
    family_elder: "Elder",
    girl_long: "Long Hair",
    girl_curly: "Curly Girl",
    boy_clean: "Fresh Boy",
    boy_scholar: "Scholar",
    elder_grandpa: "Grandpa",
    xiaobai: "Snowy",
    xiaojinmao: "Goldie",
  },

  groupAppearanceGeneral: "Appearance & General",
  groupNotifications: "Notifications",
  groupSyncAbout: "Updates & App",
  themeLabel: "Theme",
  themes: {
    system: "System",
    light: "Light",
    dark: "Dark",
  },
  languageLabel: "Language",
  autostartLabel: "Launch at startup",
  autostartUnavailable: "Launch at startup is unavailable in this unpackaged test run. It can be enabled in the full app.",
  dndLabel: "Do Not Disturb",
  autoExpandLabel: "Auto-expand notifications",
  hideOnShareLabel: "Hide while screen sharing",
  captureProtectionUnavailable: "This system can’t detect remote screen sharing.",
  captureProtectionLimited: "Screen sharing can hide notifications. Local recordings may still show them.",
  versionLabel: "Version",
  autoDownloadUpdatesLabel: "Auto-download updates",
  checkUpdatesBtn: "Check",
  checkingUpdates: "Checking...",
  upToDateLabel: "Up to date",
  updateAvailableLabel: (ver) => `v${ver} available`,
  downloadUpdateBtn: "Download",
  downloadingProgress: (pct) =>
    pct !== null ? `Downloading ${pct}%` : "Downloading...",
  readyToInstallLabel: (ver) => `v${ver} ready`,
  installUpdateBtn: "Install",
  openReleasePageBtn: "Open Release",
  updateFailedLabel: "Update failed",
  updateRetryBtn: "Retry",
  quitApp: "Quit DearPing",

  enableE2eeSync: "Enable E2EE sync (AES-256-GCM)",
  publicRelayLabel: "Public realtime relay (serverless)",
  resetDefault: "Reset",
  useTlsLabel: "Use TLS encryption (8883)",
  collapseAuth: "Hide Private Broker Auth",
  expandAuth: "Private Broker Auth (Optional)",
  usernamePlaceholder: "Username (optional)",
  passwordPlaceholder: "Password (optional)",
  saveAndReconnect: "Save & Reconnect",

  popupCompactNewMsg: "New message",
  popupCompactNewMsgs: (count) => `${count} new`,
  popupCompactAria: (name) => `New message from ${name}, click to expand`,
  popupQueueRemaining: (remaining) => `${remaining} more`,
  popupSnooze: "Snooze 10m",
  popupSnoozeMoreAria: "Choose snooze duration",
  popupSnoozeOption: (m) => (m >= 60 && m % 60 === 0 ? `In ${m / 60} hr` : `In ${m} min`),
  popupUpdate: {
    availableHeader: "New version",
    readyHeader: "Update downloaded",
    availableMessage: (v) => `DearPing v${v} is ready to download`,
    readyMessage: (v) => `DearPing v${v} is ready to install`,
    compactAvailable: "Update",
    compactReady: "Install",
    expandAria: (heading) => `${heading}. Show update details`,
    remind: (d) => (d === 1 ? "Remind me tomorrow" : `Remind me in ${d} days`),
    remindMoreAria: "Choose when to remind me",
    download: "Download",
    install: "Install",
  },
  popupAck: "Got It",
  popupReply: "Reply",
  popupReplyPlaceholder: "Write a reply...",
  popupReplySend: "Send",
  popupReplyContextAria: "Replying to message",
  popupReplyHeader: (message) => `Reply to ${message}`,
  popupReplySnoozeHeader: (message) => `Reply to ${message} · Snoozed`,
  popupQuickSendTo: "To",
  popupQuickSendPlaceholder: (name) => `Message ${name}...`,
  popupQuickSendTargetAria: "Choose recipient",
  popupQuickSendCloseAria: "Close quick send",
  popupQuickSendUnpaired: "Not paired",
  popupScheduledHeader: "Reminder",
  popupScheduledSnoozeHeader: "Reminder · Snoozed",
  popupFromSnoozeHeader: (name) => `From ${name} · Snoozed`,
  timeNow: "Now",
  timeMinutesAgo: (m) => `${m}m ago`,
  timeHoursAgo: (h) => `${h}h ago`,
  timeYesterday: "Yesterday",
  timeTwoDaysAgo: "",

  updateNowBtn: "Update Now",
  updateDownloadShort: (ver) => (ver ? `Get v${ver}` : "Download"),

  shortcuts: {
    title: "Shortcuts",
    quickSendLabel: "Quick Send Message",
    quickSendHint: "Click the shortcut and press a new combination. Press Esc to cancel or Delete to clear. Use the shortcut to send from the Dynamic Island.",
    pressKeys: "Press shortcut…",
    notSet: "Not Set",
    resetDefault: "Reset Default",
    clearShortcut: "Clear",
    needModifier: "Include Control, Option, or Command",
    needWindowsModifier: "Include Ctrl, Alt, or Win",
    windowsSpaceLabel: "Space",
    keypadUnsupported: "Use a key on the main keyboard.",
    saved: "Shortcut updated",
    cleared: "Shortcut cleared",
    unsupported: "Global shortcuts are not supported on this platform.",
    recordAria: (current) => (current ? `Change Quick Send shortcut, currently ${current}` : "Set Quick Send shortcut"),
  },

  myDevices: { title: "My Devices", description: "Sync across your computers. Read once, dismiss everywhere.", name: "This computer's name", addAnother: "Add another computer", generate: "Create Device Pairing Code", showCode: "Show Device Pairing Code", pairingCode: "Device pairing code", copy: "Copy Code", copied: "Copied", privateCode: "Keep both computers online while pairing.", joinLabel: "Code from an existing computer", join: "Link This Computer", working: "Working", devices: "Linked devices", thisDevice: "This computer", notLinked: "No other devices linked", offline: "Offline, waiting to sync", ready: "Synced", syncing: "Syncing devices and read receipts", waiting: "Both computers must use the same encrypted channel.", failed: "Unable to finish. Please try again.", removed: "This device was removed", removedHelp: "Pair again to resume syncing.", removeDevice: (name) => `Remove ${name}`, confirmRemoveTitle: (name) => `Remove “${name}”?`, confirmRemoveDesc: "This computer will stop syncing messages and reminders. Existing records will be kept.", confirmRemove: "Remove Device", errors: { cannot_remove_current_device: "You cannot remove this computer here.", device_not_linked: "This computer has not joined a device group.", device_not_found: "Device not found. Refresh and try again.", device_removed: "This computer was removed. Pair again to sync.",  invalid_device_code: "Enter the complete DP-MY device pairing code.", invalid_device_name: "Use a device name with 1–40 characters.", device_already_linked: "This computer already belongs to another device group.", device_sync_pending: "Waiting for the existing computer to sync. Try again shortly.", device_preview_link: "Use the two-device test page to try pairing and sync." } },
  friends: {
    codeLabel: "My friend code",
    codeHint: "Others enter this code to send you a request. Accept it to start sharing reminders.",
    copy: "Copy",
    reset: "Reset",
    resetTitle: "Reset friend code?",
    resetDesc: "Your old code stops working. Requests you already received stay.",
    resetConfirm: "Reset Code",
    requestsTitle: "New requests",
    addedTitle: "Added",
    wantsToAdd: (r) => `Wants to add you as ${EN_RELATION_PHRASE[r] ?? "a friend"}`,
    accept: "Accept",
    ignore: "Ignore",
    waiting: "Waiting for approval",
    inputLabel: "Their friend code",
    inputHint: "They can find it at the bottom of Us › People.",
    send: "Send Request",
    resend: "Resend",
    withdraw: "Withdraw",
    withdrawTitle: (name) => `Withdraw your request to "${name}"?`,
    withdrawDesc: "They will no longer see this request.",
    sent: "Request sent",
    added: (name) => `Added ${name}`,
    withdrawn: "Request withdrawn",
    badgeAria: (n) => `${n} new friend request${n === 1 ? "" : "s"}`,
    popupHeader: "Friend request",
    popupRequest: (name, r) => `${name} wants to add you as ${EN_RELATION_PHRASE[r] ?? "a friend"}.`,
    popupAccepted: (name) => `${name} accepted. You can now send each other reminders.`,
    popupLater: "Later",
    popupCompact: "Request",
    errors: {
      invalid_friend_code: "Enter the complete DPF2 friend code.",
      own_friend_code: "That's your own friend code.",
      friend_request_pending: "A request to this code is already waiting for approval.",
      friend_request_not_found: "This request is no longer available.",
      invalid_relation: "Choose a relationship.",
    },
  },
  avatarEditor: { upload: "Upload", replace: "Replace", customAvatar: "Custom", unsupported: "Choose a PNG, JPG, WebP or GIF image.", tooLarge: "Choose an image under 10MB.", gifTooLarge: "Choose a GIF under 380KB.", unreadable: "Unable to read this image. Please try another." },
};

const DICT: Record<ResolvedLanguage, Messages> = {
  "zh-CN": ZH_CN,
  "zh-TW": ZH_TW,
  en: EN,
};

/**
 * 首次启动自动语言识别：
 * - 简体中文（zh-CN / zh-SG / zh-Hans / zh）→ zh-CN
 * - 繁体中文（zh-TW / zh-HK / zh-MO / zh-Hant）→ zh-TW
 * - 其他任意语言 → en
 */
export function detectSystemLanguage(): ResolvedLanguage {
  if (typeof navigator === "undefined") return "en";
  const candidates =
    navigator.languages && navigator.languages.length > 0
      ? navigator.languages
      : [navigator.language || "en"];

  const primary = (candidates[0] || "en").toLowerCase();
  if (primary.startsWith("zh")) {
    if (
      primary.includes("tw") ||
      primary.includes("hk") ||
      primary.includes("mo") ||
      primary.includes("hant")
    ) {
      return "zh-TW";
    }
    return "zh-CN";
  }
  return "en";
}

export function resolveLanguage(pref?: AppLanguage | null): ResolvedLanguage {
  if (pref === "zh-CN" || pref === "zh-TW" || pref === "en") {
    return pref;
  }
  return detectSystemLanguage();
}

export interface I18nContextValue {
  lang: ResolvedLanguage;
  t: Messages;
  localizeError: (error: unknown, fallback: string) => string;
  formatIsoDate: (iso: string) => string;
  formatMonthYear: (year: number, monthIndex: number) => string;
  formatEpochShort: (ms: number) => string;
  formatEpochDateTime: (ms: number) => string;
  formatPopupRelativeTime: (timestampMs: number, nowMs?: number) => string;
  localizeNextTrigger: (raw?: string | null) => string | null;
  localizeHistoryDetail: (raw: string, peerName?: string) => string;
  localizeHistoryTitle: (item: HistoryEntry) => string;
  localizePopupMessage: (payload: PopupPayload) => string;
  localizePopupHeader: (
    raw: string,
    senderName: string,
    isSnooze: boolean,
    isScheduled: boolean,
    replyToMessage?: string | null
  ) => string;
  localizeTimezone: (raw: string) => string;
}

const I18nContext = createContext<I18nContextValue | null>(null);

function buildI18nValue(lang: ResolvedLanguage): I18nContextValue {
  const t = DICT[lang];
  const localeTag = lang;
  const localizeNextTrigger = (raw?: string | null): string | null => {
    if (!raw) return null;
    if (lang === "zh-CN") return raw;
    if (lang === "zh-TW") {
      return raw.replace("后天", "後天");
    }
    // English: translate backend Chinese relative prefix ("今天 11:00", "明天 09:00", "后天 12:00", "12月3日 10:00")
    if (raw.startsWith("今天 ")) return `Today ${raw.slice(3)}`;
    if (raw.startsWith("明天 ")) return `Tomorrow ${raw.slice(3)}`;
    if (raw.startsWith("后天 ")) return `In 2 days ${raw.slice(3)}`;
    const mdMatch = /^(\d{1,2})月(\d{1,2})日\s+(.+)$/.exec(raw);
    if (mdMatch) {
      const m = Number(mdMatch[1]);
      const day = Number(mdMatch[2]);
      const md = new Intl.DateTimeFormat("en-US", {
        month: "short",
        day: "numeric",
      }).format(new Date(2000, m - 1, day));
      return `${md} ${mdMatch[3]}`;
    }
    return raw;
  };
  /** 后端头部标签（「定时提醒」「来自 X」「回复 X」及其「 · 稍后提醒」变体）→ 当前语言 */
  const localizeHeaderLabel = (raw: string, peerName?: string): string => {
    // History also stores the peer separately. Match it before interpreting
    // separators that can legitimately appear in a name or quoted message.
    if (peerName) {
      const from = `来自 ${peerName}`;
      if (raw === from) return t.fromPeer(peerName);
      if (raw === `${from} · 稍后提醒`) return t.popupFromSnoozeHeader(peerName);
      const reply = `${from} · 回复 `;
      if (raw.startsWith(reply)) return t.historyDetail.fromPeerReply(peerName, raw.slice(reply.length));
    }
    const peerReply = /^来自 (.+?) · 回复 (.+)$/s.exec(raw);
    if (peerReply) {
      return t.historyDetail.fromPeerReply(peerReply[1], peerReply[2]);
    }
    const suffix = " · 稍后提醒";
    const snooze = raw.endsWith(suffix);
    const base = snooze ? raw.slice(0, -suffix.length) : raw;
    if (base === "定时提醒") {
      return snooze ? t.popupScheduledSnoozeHeader : t.popupScheduledHeader;
    }
    if (base.startsWith("回复 ")) {
      const msg = base.slice(3);
      return snooze ? t.popupReplySnoozeHeader(msg) : t.popupReplyHeader(msg);
    }
    if (base.startsWith("来自 ")) {
      const name = base.slice(3);
      return snooze ? t.popupFromSnoozeHeader(name) : t.fromPeer(name);
    }
    return raw;
  };

  return {
    lang,
    t,
    localizeError(error: unknown, fallback: string): string {
      const raw = typeof error === "string" ? error : "";
      for (const messages of [t.backendErrors, t.myDevices.errors, t.friends.errors]) {
        if (Object.prototype.hasOwnProperty.call(messages, raw)) return messages[raw];
      }
      return fallback;
    },
    formatIsoDate(iso: string): string {
      const parts = iso.split("-");
      if (parts.length !== 3) return iso;
      const y = Number(parts[0]);
      const m = Number(parts[1]);
      const d = Number(parts[2]);
      if (!y || !m || !d) return iso;
      const date = new Date(y, m - 1, d);
      if (!Number.isFinite(date.getTime()) || date.getFullYear() !== y || date.getMonth() !== m - 1 || date.getDate() !== d) return iso;
      if (lang === "en") {
        return new Intl.DateTimeFormat("en-US", {
          month: "short",
          day: "numeric",
        }).format(date);
      }
      return `${m}月${d}日`;
    },
    formatMonthYear(year: number, monthIndex: number): string {
      if (lang === "en") {
        return new Intl.DateTimeFormat("en-US", {
          month: "long",
          year: "numeric",
        }).format(new Date(year, monthIndex, 1));
      }
      return `${year}年${monthIndex + 1}月`;
    },
    formatEpochShort(ms: number): string {
      const d = new Date(ms);
      if (!Number.isFinite(d.getTime())) return "";
      const now = new Date();
      const hm = `${String(d.getHours()).padStart(2, "0")}:${String(
        d.getMinutes()
      ).padStart(2, "0")}`;
      if (
        d.getFullYear() === now.getFullYear() &&
        d.getMonth() === now.getMonth() &&
        d.getDate() === now.getDate()
      ) {
        return `${t.today} ${hm}`;
      }
      if (lang === "en") {
        const md = new Intl.DateTimeFormat("en-US", {
          month: "short",
          day: "numeric",
        }).format(d);
        return `${md} ${hm}`;
      }
      return `${d.getMonth() + 1}月${d.getDate()}日 ${hm}`;
    },
    formatEpochDateTime(ms: number): string {
      const d = new Date(ms);
      if (!Number.isFinite(d.getTime())) return "";
      const hm = `${String(d.getHours()).padStart(2, "0")}:${String(
        d.getMinutes()
      ).padStart(2, "0")}`;
      if (lang === "en") {
        const md = new Intl.DateTimeFormat("en-US", {
          month: "short",
          day: "numeric",
        }).format(d);
        return `${md} ${hm}`;
      }
      return `${d.getMonth() + 1}月${d.getDate()}日 ${hm}`;
    },
    formatPopupRelativeTime(timestampMs: number, nowMs: number = Date.now()): string {
      if (!Number.isFinite(new Date(timestampMs).getTime()) || !Number.isFinite(new Date(nowMs).getTime())) return "";
      const diffMs = nowMs - timestampMs;
      if (diffMs < 60_000) {
        return t.timeNow;
      }
      const diffMins = Math.floor(diffMs / 60_000);
      if (diffMins < 60) {
        return t.timeMinutesAgo(diffMins);
      }
      const diffHours = Math.floor(diffMs / 3_600_000);
      if (diffHours < 3) {
        return t.timeHoursAgo(diffHours);
      }

      const d = new Date(timestampMs);
      const now = new Date(nowMs);
      const pad2 = (n: number) => String(n).padStart(2, "0");
      const hm = `${pad2(d.getHours())}:${pad2(d.getMinutes())}`;

      const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
      const startOfMsgDay = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
      const dayDiff = Math.round((startOfToday - startOfMsgDay) / 86_400_000);

      if (dayDiff === 0) {
        return hm;
      }
      if (dayDiff === 1) {
        return `${t.timeYesterday} ${hm}`;
      }
      if (dayDiff === 2 && t.timeTwoDaysAgo) {
        return `${t.timeTwoDaysAgo} ${hm}`;
      }

      const mm = pad2(d.getMonth() + 1);
      const dd = pad2(d.getDate());
      if (d.getFullYear() === now.getFullYear()) {
        return `${mm}/${dd} ${hm}`;
      }
      return `${d.getFullYear()}/${mm}/${dd} ${hm}`;
    },
    localizeNextTrigger,
    localizeHistoryTitle(item: HistoryEntry): string {
      // Message bodies can contain the same words. Only exact native receipt records qualify.
      if (item.direction !== "outgoing") return item.title;
      if (item.status === "acknowledged" && item.detail === "对方已确认收到" && item.title === `${item.peer_name} 已点击「知道啦」`) {
        return t.historyDetail.peerAckedTitle(item.peer_name);
      }
      const snoozePrefix = `${item.peer_name} 选择了稍后 `;
      if (item.status === "snoozed" && item.title.startsWith(snoozePrefix)) {
        const match = /^([1-9]\d{0,2}) 分钟$/.exec(item.title.slice(snoozePrefix.length));
        const minutes = match ? Number(match[1]) : 0;
        const nativeDetail = /^将于 (?:[01]\d|2[0-3]):[0-5]\d 再次提醒$/.test(item.detail)
          || item.detail === `将于 ${minutes} 分钟后 再次提醒`;
        if (minutes >= 1 && minutes <= 120 && nativeDetail) {
          return t.historyDetail.peerSnoozedTitle(item.peer_name, minutes);
        }
      }
      return item.title;
    },
    localizeHistoryDetail(raw: string, peerName?: string): string {
      if (lang === "zh-CN" || !raw) return raw;
      const d = t.historyDetail;
      let m: RegExpExecArray | null;
      if ((m = /^发给 (.+) · 下次 (.+)$/.exec(raw))) {
        // The core uses this status when no next time is available.
        return t.toastSavedSub(m[1], m[2] === "已设定" ? null : localizeNextTrigger(m[2]));
      }
      if ((m = /^立即发送给 (.+)$/.exec(raw))) return d.sentTo(m[1]);
      if (raw === "已回复") return d.replied;
      if ((m = /^回复 (.+)$/.exec(raw))) return d.repliedTo(m[1]);
      if (raw === "已点击「知道啦」") return d.acked;
      if ((m = /^稍后 (\d+) 分钟再提醒$/.exec(raw))) return d.snoozedFor(Number(m[1]));
      if ((m = /^已暂存待补发 · (.+)$/s.exec(raw))) return d.queued(localizeHeaderLabel(m[1], peerName));
      if ((m = /^已弹出提醒 · (.+)$/s.exec(raw))) return d.shown(localizeHeaderLabel(m[1], peerName));
      if ((m = /^收到来自 (.+) 的即时消息$/.exec(raw))) return d.receivedFrom(m[1]);
      if (raw.startsWith("来自 ")) return localizeHeaderLabel(raw, peerName);
      if (raw === "对方已确认收到") return d.peerAcked;
      if ((m = /^将于 (.+) 再次提醒$/.exec(raw))) {
        const mins = /^(\d+) 分钟后$/.exec(m[1]);
        return mins
          ? d.remindAgain(t.popupSnoozeOption(Number(mins[1])), false)
          : d.remindAgain(m[1], true);
      }
      return raw;
    },
    localizePopupMessage(payload: PopupPayload): string {
      if (payload.source_kind === "contact_request") return t.friends.popupRequest(payload.sender_name, payload.relation ?? "friend");
      if (payload.source_kind === "contact_accepted") return t.friends.popupAccepted(payload.sender_name);
      if (payload.source_kind === "update_available") return t.popupUpdate.availableMessage(payload.message);
      if (payload.source_kind === "update_ready") return t.popupUpdate.readyMessage(payload.message);
      if (payload.is_preview && payload.is_default_preview) return t.placeholderScheduled;
      return payload.message;
    },
    localizePopupHeader(
      raw: string,
      senderName: string,
      isSnooze: boolean,
      isScheduled: boolean,
      replyToMessage?: string | null
    ): string {
      const replyText = replyToMessage?.trim();
      if (replyText) {
        return isSnooze ? t.popupReplySnoozeHeader(replyText) : t.popupReplyHeader(replyText);
      }
      if (!isScheduled) {
        const suffix = " · 稍后提醒";
        const base = isSnooze && raw.endsWith(suffix) ? raw.slice(0, -suffix.length) : raw;
        if (base.startsWith("回复 ") || base.startsWith("回覆 ")) {
          const msg = base.slice(3).trim();
          if (msg) return isSnooze ? t.popupReplySnoozeHeader(msg) : t.popupReplyHeader(msg);
        }
      }
      if (isScheduled) {
        return isSnooze ? t.popupScheduledSnoozeHeader : t.popupScheduledHeader;
      }
      if (isSnooze) {
        return t.popupFromSnoozeHeader(senderName);
      }
      if (raw.startsWith("来自 ") || raw.startsWith("來自 ") || raw.startsWith("From ")) {
        return t.fromPeer(senderName);
      }
      return raw;
    },
    localizeTimezone(raw: string): string {
      try {
        const parts = new Intl.DateTimeFormat(localeTag, {
          timeZoneName: "shortOffset",
        }).formatToParts(new Date());
        const tzPart = parts.find((p) => p.type === "timeZoneName")?.value;
        if (lang === "en" || lang === "zh-TW") {
          return tzPart || raw;
        }
      } catch {
        // fallback to raw
      }
      return raw;
    },
  };
}

export const I18nProvider: React.FC<{
  language: ResolvedLanguage;
  children: React.ReactNode;
}> = ({ language, children }) => {
  const value = useMemo(() => buildI18nValue(language), [language]);
  useEffect(() => { document.documentElement.lang = language; }, [language]);
  return React.createElement(I18nContext.Provider, { value }, children);
};

export function useI18n(): I18nContextValue {
  const ctx = useContext(I18nContext);
  if (!ctx) {
    return buildI18nValue(detectSystemLanguage());
  }
  return ctx;
}
