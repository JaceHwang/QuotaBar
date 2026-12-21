(function () {
  'use strict';

  var STORAGE_LANG = 'quotabar.site.lang';
  var STORAGE_THEME = 'quotabar.site.theme';
  var ALLOWED_RELEASE_PREFIX = 'https://github.com/JaceHwang/QuotaBar/releases/';
  var FALLBACK_VERSION = '2.0.0';

  var I18N = {
    'zh-CN': {
      pageTitle: 'QuotaBar — Codex 还剩多少额度，抬眼就能看见',
      pageDescription:
        '独立运行的 macOS 与 Windows 原生 Codex 额度应用：内嵌官方 Codex 0.144.1 运行时，隔离账户实时查看额度、自定义多渠道提醒，并将消息历史保存在本机。',
      skipToContent: '跳到正文',
      navLabel: '主导航',
      navFeatures: '核心特性',
      navPreview: '界面预览',
      navDownload: '下载与安装',
      navPrivacy: '隐私与文档',
      themeToggleAria: '切换浅色或深色主题',
      themeToggleTitle: '切换外观主题（自动 / 浅色 / 深色）',
      themeAuto: '自动',
      themeLight: '浅色',
      themeDark: '深色',
      langSwitchAria: '语言切换',
      githubAria: '打开 QuotaBar GitHub 仓库',
      heroEyebrow: 'macOS 14+ & Windows 11 x64 原生独立应用',
      heroTitle: 'Codex 还剩多少额度，抬眼就能看见。',
      heroSubtitle:
        '独立运行的 macOS / Windows 额度应用：内嵌官方 Codex 0.144.1 运行时，通过隔离账户实时查询周期额度、自定义多渠道提醒，并在本机安全保存消息历史。',
      heroDownloadCta: '下载 v{version}',
      heroGithubCta: '查看 GitHub 源码',
      trustRuntime: '无需单独安装 CLI 或旧插件',
      trustIndependent: '关闭 Codex 桌面版仍持续刷新',
      trustPrivacy: '账号隔离 · 不扫描宿主窗口 · 无遥测',
      heroFloatingLabel: '自由悬浮按钮',
      heroStageCaption:
        '实拍自原生 macOS 界面（v1.0.1 桌面裁剪，账户底栏已裁去；缺失字段不当作零，Bank 仅只读展示）。',
      zoomAria: '放大查看原图',
      altFloating: 'QuotaBar 悬浮按钮：显示双周期剩余额度与重置时间',
      altDetails: 'QuotaBar 原生额度详情卡：展示双周期剩余额度、Token 用量与 Bank 只读明细',
      altMenubar: 'macOS 菜单栏双行剩余额度与重置日期',
      altReminders: 'macOS 原生提醒矩阵：渠道总开关、列全选、可编辑额度百分比与 Bank 到期小时',
      altMessages: 'QuotaBar 统一消息列表：同时展示未读与已读历史记录和快照详情',
      altDisplay: 'Windows 原生显示设置：主题、语言、悬浮按钮与背景透明度滑块',
      altUpdates: 'Windows 原生应用内更新下载进度与取消按钮（示例版本号）',
      featuresKicker: '核心能力',
      featuresTitle: '为日常高强度使用 Codex 而设计',
      featuresDesc:
        '原生轻量常驻、隔离读取、灵活提醒与可靠校验，把额度状态变得清晰克制、触手可及。',
      featPlatformTitle: 'macOS & Windows 双端原生',
      featPlatformDesc:
        'macOS 采用 Swift 6 / AppKit，支持菜单栏双行额度或透明单色图标；Windows 采用共享 Rust 核心 + 原生 Win32 UI（零 .NET 运行时依赖）与彩色托盘提示。两端均提供可自由拖动并记住位置的悬浮按钮。',
      featRuntimeTitle: '内嵌官方 Codex 运行时',
      featRuntimeDesc:
        '安装包直接内嵌固定版本官方 Codex 0.144.1 运行时并通过 stdio 通信，无需预装 CLI 或旧插件；后台约每 60 秒自动刷新并在失败时指数退避，关闭 Codex 桌面版仍照常工作。',
      featIsolationTitle: '独立账号隔离，零宿主侵入',
      featIsolationDesc:
        '通过官方浏览器流程登录，凭据保存在独立的 CodexHome 目录，不复制或干扰 Codex 桌面端账号，不扫描宿主窗口，也无需授予系统辅助功能权限。',
      featAlertsTitle: '5×3 可配置多渠道提醒',
      featAlertsDesc:
        '五类事件（额度耗尽、额度恢复、可增删低额度百分比、可增删 Bank 到期小时、新版本）与气泡、系统通知、可选 Bark 手机推送自由组合，关闭总开关仍保留原有勾选。',
      featHistoryTitle: '本机消息历史 & Bank 只读明细',
      featHistoryDesc:
        '未读与已读提醒按时间统一列表保存在本地并跨重启保留，打开单条自动标记已读且不删除历史；详情卡展示双周期限额、重置倒计时、Token 用量及 Bank 只读到期信息。',
      featUpdatesTitle: '校验式应用内更新与透明度定制',
      featUpdatesDesc:
        '点击“立即更新”后校验官方安装包大小、SHA-256 与来源再交接重启，异常自动回退；支持系统/浅/深主题、浮窗背景透明度滑块及默认关闭的内测体验通道。',
      previewKicker: '原生界面预览',
      previewTitle: '每一个细节都来自真实的原生界面',
      previewDesc:
        '切换下方视图查看 macOS AppKit 与 Windows 原生界面的真实控件渲染（当前源码采用共享 Rust 核心 + 原生 Win32 UI），支持点击放大查看细节。',
      galleryTabsAria: '界面截图切换',
      tabOverview: '菜单栏与浮窗',
      tabReminders: '提醒矩阵',
      tabMessages: '本机消息历史',
      tabDisplay: '外观与透明度',
      tabUpdates: '应用内更新',
      shotMenubarTag: 'macOS 菜单栏双行额度',
      shotFloatingTag: '双端可拖动悬浮控制',
      panelOverviewTitle: '悬停预览、点击固定，也可以锁定常开',
      panelOverviewBody:
        'macOS 菜单栏默认居中显示两行剩余额度与重置日期，也可切换为 18pt 透明单色模板图标；Windows 使用彩色托盘图标与悬停提示。双端浮窗均支持自由拖动、悬停显示关闭按钮，并跨重启保存位置。',
      panelOverviewPt1: '详情卡包含双周期限额、重置倒计时、Token 用量与只读 Bank 到期明细',
      panelOverviewPt2: '字段缺失或离线状态明确提示，不把缺失数据伪造为 0%',
      panelOverviewPt3: '关闭设置窗口后应用继续常驻后台，选择“退出”才停止内嵌运行时',
      panelRemindersTitle: '提醒内容与接收渠道，自由组合',
      panelRemindersBody:
        '将五类关键事件与气泡通知、系统通知、Bark 手机推送组成清晰矩阵。三列各自拥有独立总开关与“全选”快捷键，暂时关闭渠道开关不会丢失你原有的勾选配置。',
      panelRemindersPt1: '自由增删额度偏低百分比（如 30%、20%、10%）与 Bank 到期小时数',
      panelRemindersPt2: '支持按已开启渠道发送示例测试通知，不污染真实提醒基线',
      panelRemindersPt3: '可选 Bark 手机推送默认关闭，Device Key 仅存于系统凭据库',
      panelMessagesTitle: '未读提醒与历史消息，完整留在本机',
      panelMessagesBody:
        '所有真实产生的提醒按时间统一收纳，未读项以醒目粗体和阴影卡片区分；点击阅读单条只标记该条已读，“全部已读”不会清除历史，预览与测试通知也不会混入档案。',
      panelMessagesPt1: '每条记录完整保留触发时的额度或 Bank 快照与通知渠道',
      panelMessagesPt2: '跨重启本地持久化，不自动删除历史，也不上传云端',
      panelMessagesPt3: '内置存储异常保护与重试机制，详情页可一键跳转当前额度或更新',
      panelDisplayTitle: '让悬浮控制自然融入你的桌面',
      panelDisplayBody:
        '外观支持跟随系统、浅色与深色模式，语言支持跟随系统、简体中文、繁体中文与英文。“背景透明度”滑块仅调节浮窗底板透明度，确保数字与图标始终清晰可读。',
      panelDisplayPt1: '五大清晰设置分页：账户、显示、提醒、手机推送、关于应用',
      panelDisplayPt2: '支持按需开启登录时启动，拖动位置与显示偏好跨重启保留',
      panelDisplayPt3: '断开外接显示器后自动约束浮窗到可见屏幕工作区，避免“找不到窗口”',
      panelUpdatesTitle: '在应用内下载、校验、安装并自动重启',
      panelUpdatesBody:
        '启动约 10 秒后自动检查更新，成功后每 24 小时检查一次，绝不静默自动安装。点击“立即更新”后校验官方 GitHub 资产的大小、SHA-256 与来源证明，交接前随时可取消，异常自动回退旧版本。',
      panelUpdatesPt1: '支持稍后提醒（24 小时）或跳过指定版本，完全尊重用户节奏',
      panelUpdatesPt2: 'v2.0.0 包含默认关闭的“内测体验”，需二次确认才接收公开 Beta 提示',
      panelUpdatesPt3: '保留隔离账户与所有设置，标准安装路径下即可平滑原地升级',
      galleryFootnote:
        '说明：提醒矩阵、消息历史、显示设置与更新截图取自原生界面渲染并使用示例测试数据（如 1.0.0 / 999.0.0 为测试夹具；当前源码 Windows 端已切换至共享 Rust 核心 + 原生 Win32 UI），不代表真实账户信息。',
      downloadKicker: '获取应用',
      downloadTitle: '下载 QuotaBar 最新正式版',
      downloadDesc:
        'macOS 与 Windows 共用统一版本，直接从 GitHub Releases 分发，附带完整 SHA-256 校验与来源证明。',
      feedStaticNotice: '正在读取 ./updates.json 最新版本信息（已内置 GitHub Releases 兜底链接）…',
      feedLoadedText: '已同步 ./updates.json 实时公开清单 · 发布于 {date}',
      feedFallbackText: '当前展示内置稳定版兜底链接（GitHub Releases 最新版本入口可用）',
      viewReleaseNotes: '查看发布说明',
      allReleasesLink: 'GitHub 最新发布页',
      betaNoticeText: '公开预发布 {version} 可用（需在应用“设置 → 关于应用”二次确认开启内测体验）',
      betaViewLink: '查看预发布详情',
      detectedDevice: '当前系统',
      macosCardTitle: 'macOS Apple Silicon',
      macosMinOs: 'macOS 14+ (arm64)',
      macosCardNote:
        '包含官方 Codex 0.144.1 运行时，本地签名（未经过 Developer ID 公证），标准安装位置为 /Applications/QuotaBar.app。',
      macosDownloadBtn: '下载 macOS DMG 安装包',
      macosDownloadBtnVer: '下载 macOS DMG (v{version})',
      windowsCardTitle: 'Windows 11 x64',
      windowsMinOs: 'Windows 11 x64',
      windowsCardNote:
        '共享 Rust 核心 + 原生 Win32 UI（零 .NET 运行时依赖），内嵌官方 Codex 0.144.1 运行时（未代码签名），每用户安装到 %LOCALAPPDATA%\\Programs\\QuotaBar，无需管理员权限。',
      windowsDownloadBtn: '下载 Windows ZIP 安装包',
      windowsDownloadBtnVer: '下载 Windows ZIP (v{version})',
      checksumAndAssets: '校验文件与完整资产',
      macosGuideLink: 'macOS 安装指南',
      windowsGuideLink: 'Windows 安装指南',
      releaseNotesSummary: '展开当前版本更新摘要（来自 updates.json）',
      installTitle: '简明安装指引',
      installTabsAria: '安装平台切换',
      installMacStep1: '从上方或发布页下载 DMG 并核对 CODEX-QUOTA-SHA256SUMS.txt。',
      installMacStep2:
        '打开 DMG，使用同发布页附带的事务安装脚本安装到 /Applications/QuotaBar.app（推荐，自动保留账户并支持回退）：',
      installMacTip:
        '提示：安装包为本地签名，未完成 Developer ID 公证；首次打开若被系统拦截，请在“隐私与安全性”中确认允许。低于 v1.4.0 的旧版需先手动安装一次以获得应用内更新助手。',
      installWinStep1:
        '下载 ZIP 后核对 QUOTABAR-WINDOWS-SHA256SUMS.txt，并将整个压缩包完整解压到用户目录（不要只复制单个 exe）。',
      installWinStep2:
        '双击运行 QuotaBar/setup/QuotaBar.Setup.exe，或在 PowerShell 中执行以下命令安装到 %LOCALAPPDATA%\\Programs\\QuotaBar：',
      installWinTip:
        '提示：安装包未代码签名，请通过校验文件确认来源完整；升级同样会保留隔离账户和偏好设置，应用内更新需使用标准每用户安装目录。',
      copyCmd: '复制命令',
      copiedCmd: '已复制',
      privacyKicker: '架构与透明承诺',
      privacyTitle: '隐私边界清晰，所有行为可审计',
      trustCard1Title: '无遥测、无自建中转服务器',
      trustCard1Body:
        '额度与身份信息直接由内嵌的官方 Codex 运行时获取，凭据仅存在本机隔离目录。Bark 手机推送默认关闭，启用时 Device Key 仅存于 macOS Keychain 或 Windows Credential Manager。',
      trustCard2Title: '开源验证与公开更新源',
      trustCard2Body:
        '所有正式版资产与 SHA-256 校验、来源证明一同公开于 GitHub Releases，双平台原生 CI 覆盖界面、安装事务与更新回退。本站点同时托管客户端公开更新源 updates.json。',
      trustCard3Title: '文档与技术资源',
      docIndex: '完整文档索引',
      docArch: '系统架构与边界',
      docPrivacy: '隐私与数据说明',
      docUpdates: '应用内更新与回退',
      docBark: 'Bark 手机推送配置',
      docTrouble: '故障排查与恢复',
      footerLicense: '开源独立桌面工具 · MIT License',
      footerReleases: 'Releases',
      footerIssues: '反馈问题',
      footerFeed: 'updates.json',
      lightboxAria: '图片大图预览',
      lightboxCloseAria: '关闭预览'
    },
    en: {
      pageTitle: 'QuotaBar — Keep your Codex quota in sight',
      pageDescription:
        'An independent native macOS and Windows quota app for Codex: bundled official Codex 0.144.1 runtime, isolated account reading, configurable reminders, and local message history.',
      skipToContent: 'Skip to content',
      navLabel: 'Primary navigation',
      navFeatures: 'Features',
      navPreview: 'Preview',
      navDownload: 'Download',
      navPrivacy: 'Privacy & Docs',
      themeToggleAria: 'Toggle light or dark appearance',
      themeToggleTitle: 'Switch appearance (Auto / Light / Dark)',
      themeAuto: 'Auto',
      themeLight: 'Light',
      themeDark: 'Dark',
      langSwitchAria: 'Language switcher',
      githubAria: 'Open QuotaBar on GitHub',
      heroEyebrow: 'Native Standalone App for macOS 14+ & Windows 11 x64',
      heroTitle: 'Keep your Codex quota in sight.',
      heroSubtitle:
        'An independent quota app for macOS and Windows. Bundles the official Codex 0.144.1 runtime to read isolated-account quota, send multi-channel alerts, and store message history locally.',
      heroDownloadCta: 'Download v{version}',
      heroGithubCta: 'View on GitHub',
      trustRuntime: 'No separate CLI or legacy plugin required',
      trustIndependent: 'Keeps refreshing when Codex desktop is closed',
      trustPrivacy: 'Isolated account · No window scanning · Zero telemetry',
      heroFloatingLabel: 'Draggable Floating Control',
      heroStageCaption:
        'Captured from native macOS UI (historical v1.0.1 desktop crop with account footer removed; missing fields are never shown as zero, and Bank is read-only).',
      zoomAria: 'View full-size screenshot',
      altFloating: 'QuotaBar floating control showing remaining quota and reset times',
      altDetails: 'QuotaBar native detail card showing dual-period quotas, Token usage, and read-only Bank expiry details',
      altMenubar: 'macOS two-line menu bar item displaying remaining quota and reset dates',
      altReminders: 'Native macOS reminder matrix with channel switches, per-column select-all, and editable quota/Bank thresholds',
      altMessages: 'QuotaBar unified local message list showing unread and read reminders with snapshot details',
      altDisplay: 'Native Windows Display settings with theme, language, floating control, and background transparency slider',
      altUpdates: 'Native Windows in-app update download progress and cancel button using fixture versions',
      featuresKicker: 'Capabilities',
      featuresTitle: 'Built for everyday Codex power users',
      featuresDesc:
        'Native desktop polish, isolated quota collection, flexible alert routing, and verifiable updates in one focused utility.',
      featPlatformTitle: 'Native macOS & Windows',
      featPlatformDesc:
        'Built on a shared Rust core with Swift 6 / AppKit on macOS (two-line menu bar quota or monochrome template icon) and native Win32 UI on Windows (zero .NET runtime, colored tray icon & tooltip), both with a draggable floating pill.',
      featRuntimeTitle: 'Bundled Official Codex Runtime',
      featRuntimeDesc:
        'Ships with the pinned official Codex 0.144.1 binary over stdio JSON-RPC. No separate CLI install or old plugin needed; refreshes roughly every 60s with backoff even when Codex desktop is closed.',
      featIsolationTitle: 'Isolated Account, Zero Intrusion',
      featIsolationDesc:
        'Uses official browser OAuth inside a dedicated CodexHome directory. Never copies desktop credentials, never scans host windows, and requires zero Accessibility permissions.',
      featAlertsTitle: '5×3 Configurable Alert Matrix',
      featAlertsDesc:
        'Combine five reminder types (exhausted, recovered, editable low-quota %, editable Bank expiry hours, updates) across bubbles, OS notifications, and optional Bark mobile push without losing selections.',
      featHistoryTitle: 'Local History & Read-Only Bank',
      featHistoryDesc:
        'Unified chronological list persists unread and read reminders locally across restarts without auto-deletion. Detail cards display quota windows, reset countdowns, Token usage, and read-only Bank info.',
      featUpdatesTitle: 'Verified In-App Updates & Styling',
      featUpdatesDesc:
        'Explicit Update now verifies GitHub release size, SHA-256, and provenance before restarting, with automatic rollback. Customize System/Light/Dark themes, floating background opacity, and opt-in Beta updates.',
      previewKicker: 'Native Interface',
      previewTitle: 'Every view rendered by real native controls',
      previewDesc:
        'Explore real macOS AppKit and Windows native UI captures below (current source uses a shared Rust core + native Win32 UI). Click any screenshot to inspect it full-size.',
      galleryTabsAria: 'Interface screenshot tabs',
      tabOverview: 'Menu Bar & Pill',
      tabReminders: 'Alert Matrix',
      tabMessages: 'Message History',
      tabDisplay: 'Display & Opacity',
      tabUpdates: 'In-App Updates',
      shotMenubarTag: 'macOS Two-Line Menu Bar',
      shotFloatingTag: 'Draggable Floating Control',
      panelOverviewTitle: 'Hover to preview, click to pin, or lock open',
      panelOverviewBody:
        'macOS displays centered two-line remaining quota and reset dates in the menu bar or switches to an 18pt transparent monochrome template icon. Windows pairs a colored tray icon with quota tooltips, and both share a hover-closable floating control.',
      panelOverviewPt1: 'Detail cards show dual-period limits, reset countdowns, Token usage, and read-only Bank expiries',
      panelOverviewPt2: 'Offline or missing fields are surfaced honestly instead of being rendered as 0%',
      panelOverviewPt3: 'Closing settings keeps QuotaBar running in the background; Quit stops the bundled runtime cleanly',
      panelRemindersTitle: 'Choose what alerts you, and where',
      panelRemindersBody:
        'Pair five reminder categories with three independent delivery channels: in-app bubbles, system notifications, and optional Bark mobile push. Per-column select-all shortcuts and master toggles preserve your saved cells.',
      panelRemindersPt1: 'Add, edit, or remove custom low-quota percentages (e.g. 30%, 20%, 10%) and Bank expiry hours',
      panelRemindersPt2: 'Send explicit sample test notifications across enabled channels without altering real baselines',
      panelRemindersPt3: 'Optional Bark mobile push starts off; its Device Key lives only in OS secure credential storage',
      panelMessagesTitle: 'Unread alerts and local history, kept on your machine',
      panelMessagesBody:
        'Unread and read alerts live in one chronological list. Unread items stand out with bold typography and shaded cards; opening a message marks only that item read, and Mark all read never deletes history.',
      panelMessagesPt1: 'Each record retains the original quota or Bank snapshot and configured channels',
      panelMessagesPt2: 'Persists locally across restarts with no automatic expiry and no cloud sync',
      panelMessagesPt3: 'Protected storage error handling with retry, plus one-click jump to live quota or updates',
      panelDisplayTitle: 'A floating control that fits your desktop',
      panelDisplayBody:
        'Switch between System, Light, and Dark appearance and choose English, Simplified Chinese, Traditional Chinese, or system language. The background transparency slider adjusts only the pill backdrop so numbers stay crisp.',
      panelDisplayPt1: 'Five focused settings pages: Account, Display, Reminders, Mobile push, and About app',
      panelDisplayPt2: 'Optional launch at login with persistent drag position and display preferences across restarts',
      panelDisplayPt3: 'Automatically clamps floating position back onto visible screens when external displays disconnect',
      panelUpdatesTitle: 'Download, verify, install, and restart in-app',
      panelUpdatesBody:
        'Automatic checks run ~10 seconds after launch and every 24 hours after success without ever auto-installing. Update now verifies official release size, SHA-256, and provenance with cancellation before handoff and rollback on failure.',
      panelUpdatesPt1: 'Supports 24-hour snooze and skipping a specific version at your own pace',
      panelUpdatesPt2: 'v2.0.0 includes an opt-in Beta experience (off by default, requires two confirmations)',
      panelUpdatesPt3: 'Preserves your isolated account and preferences across standard-path upgrades',
      galleryFootnote:
        'Note: Reminder matrix, message history, display, and update screenshots are native UI renderings captured with synthetic fixture data (such as 1.0.0 / 999.0.0; current Windows source uses a shared Rust core + native Win32 UI), not live account evidence.',
      downloadKicker: 'Get QuotaBar',
      downloadTitle: 'Download the latest stable release',
      downloadDesc:
        'macOS and Windows share unified releases distributed on GitHub Releases with SHA-256 checksums and build provenance.',
      feedStaticNotice: 'Loading latest release metadata from ./updates.json (built-in GitHub Releases fallback ready)…',
      feedLoadedText: 'Live data synced from ./updates.json · Published {date}',
      feedFallbackText: 'Showing built-in stable fallback links (GitHub Releases latest page available)',
      viewReleaseNotes: 'Release notes',
      allReleasesLink: 'GitHub Latest Release',
      betaNoticeText: 'Public prerelease {version} is available (opt-in via Settings → About app with two confirmations)',
      betaViewLink: 'View prerelease',
      detectedDevice: 'Your OS',
      macosCardTitle: 'macOS Apple Silicon',
      macosMinOs: 'macOS 14+ (arm64)',
      macosCardNote:
        'Bundles official Codex 0.144.1 runtime. Locally signed (not Developer ID notarized). Standard location: /Applications/QuotaBar.app.',
      macosDownloadBtn: 'Download macOS DMG',
      macosDownloadBtnVer: 'Download macOS DMG (v{version})',
      windowsCardTitle: 'Windows 11 x64',
      windowsMinOs: 'Windows 11 x64',
      windowsCardNote:
        'Shared Rust core + native Win32 UI (zero .NET runtime) with bundled official Codex 0.144.1 runtime (unsigned package). Per-user install to %LOCALAPPDATA%\\Programs\\QuotaBar.',
      windowsDownloadBtn: 'Download Windows ZIP',
      windowsDownloadBtnVer: 'Download Windows ZIP (v{version})',
      checksumAndAssets: 'Checksums & release assets',
      macosGuideLink: 'macOS install guide',
      windowsGuideLink: 'Windows install guide',
      releaseNotesSummary: 'Show release notes summary (from updates.json)',
      installTitle: 'Quick installation guide',
      installTabsAria: 'Installation platform tabs',
      installMacStep1: 'Download the DMG above or from the release page and verify CODEX-QUOTA-SHA256SUMS.txt.',
      installMacStep2:
        'Open the DMG and install to /Applications/QuotaBar.app with the release installer script (preserves account & supports rollback):',
      installMacTip:
        'Note: Locally signed and not Developer ID notarized; if macOS blocks first launch, allow it in System Settings → Privacy & Security. Versions before v1.4.0 need one manual install to obtain the update helper.',
      installWinStep1:
        'Verify QUOTABAR-WINDOWS-SHA256SUMS.txt and extract the entire ZIP archive to a user directory (keep the full folder layout).',
      installWinStep2:
        'Run QuotaBar/setup/QuotaBar.Setup.exe or install via PowerShell to %LOCALAPPDATA%\\Programs\\QuotaBar:',
      installWinTip:
        'Note: Unsigned package; verify the checksum before installing. Upgrades preserve your isolated account and settings. Standard per-user path is required for in-app updates.',
      copyCmd: 'Copy',
      copiedCmd: 'Copied',
      privacyKicker: 'Architecture & Trust',
      privacyTitle: 'Clear privacy boundaries, auditable by design',
      trustCard1Title: 'Zero telemetry, no relay server',
      trustCard1Body:
        'Quota and account state come straight from the bundled official Codex runtime inside an isolated local folder. Optional Bark push stores its Device Key only in macOS Keychain or Windows Credential Manager.',
      trustCard2Title: 'Open verification & public update feed',
      trustCard2Body:
        'Every release ships with SHA-256 sums, source provenance, and native dual-platform CI covering UI, install transactions, and update rollback. This site also hosts the client updates.json feed.',
      trustCard3Title: 'Documentation & resources',
      docIndex: 'Documentation index',
      docArch: 'Architecture overview',
      docPrivacy: 'Privacy & data handling',
      docUpdates: 'In-app updates & rollback',
      docBark: 'Bark mobile push setup',
      docTrouble: 'Troubleshooting guide',
      footerLicense: 'Open-source desktop utility · MIT License',
      footerReleases: 'Releases',
      footerIssues: 'Issues',
      footerFeed: 'updates.json',
      lightboxAria: 'Full-size screenshot preview',
      lightboxCloseAria: 'Close preview'
    }
  };

  var state = {
    lang: 'zh-CN',
    themeMode: 'auto', // 'auto' | 'light' | 'dark'
    feedData: null,
    feedStatus: 'loading' // 'loading' | 'loaded' | 'fallback'
  };

  function safeStorageGet(key) {
    try {
      return window.localStorage.getItem(key);
    } catch (_) {
      return null;
    }
  }

  function safeStorageSet(key, val) {
    try {
      if (val === null) {
        window.localStorage.removeItem(key);
      } else {
        window.localStorage.setItem(key, val);
      }
    } catch (_) {}
  }

  function detectInitialLang() {
    var saved = safeStorageGet(STORAGE_LANG);
    if (saved === 'zh-CN' || saved === 'en') {
      return saved;
    }
    var candidates = [];
    if (Array.isArray(navigator.languages)) {
      candidates = candidates.concat(navigator.languages);
    }
    if (navigator.language) {
      candidates.push(navigator.language);
    }
    for (var i = 0; i < candidates.length; i++) {
      var code = String(candidates[i] || '').toLowerCase();
      if (code.indexOf('zh') === 0) {
        return 'zh-CN';
      }
      if (code.indexOf('en') === 0) {
        return 'en';
      }
    }
    return 'en';
  }

  function detectInitialThemeMode() {
    var saved = safeStorageGet(STORAGE_THEME);
    if (saved === 'light' || saved === 'dark') {
      return saved;
    }
    return 'auto';
  }

  function detectUserOS() {
    var ua = (navigator.userAgent || '').toLowerCase();
    var platform =
      (navigator.userAgentData && navigator.userAgentData.platform) ||
      navigator.platform ||
      '';
    var p = String(platform).toLowerCase();
    if (p.indexOf('mac') !== -1 || ua.indexOf('macintosh') !== -1 || ua.indexOf('mac os') !== -1) {
      return 'macos';
    }
    if (p.indexOf('win') !== -1 || ua.indexOf('windows') !== -1) {
      return 'windows';
    }
    return null;
  }

  function t(key, vars) {
    var dict = I18N[state.lang] || I18N.en;
    var value = Object.prototype.hasOwnProperty.call(dict, key) ? dict[key] : key;
    if (vars) {
      Object.keys(vars).forEach(function (k) {
        value = value.replace('{' + k + '}', String(vars[k]));
      });
    }
    return value;
  }

  function isAllowedReleaseUrl(url) {
    return typeof url === 'string' && url.indexOf(ALLOWED_RELEASE_PREFIX) === 0;
  }

  function isDarkEffective() {
    if (state.themeMode === 'dark') return true;
    if (state.themeMode === 'light') return false;
    return !!(window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches);
  }

  function syncThemeIcons() {
    var dark = isDarkEffective();
    var icons = document.querySelectorAll('img[data-icon-light][data-icon-dark]');
    icons.forEach(function (img) {
      var nextSrc = dark ? img.getAttribute('data-icon-dark') : img.getAttribute('data-icon-light');
      if (nextSrc && img.getAttribute('src') !== nextSrc) {
        img.setAttribute('src', nextSrc);
      }
    });
  }

  function applyTheme(mode, persist) {
    state.themeMode = mode;
    var root = document.documentElement;
    if (mode === 'light' || mode === 'dark') {
      root.setAttribute('data-theme', mode);
      if (persist) safeStorageSet(STORAGE_THEME, mode);
    } else {
      root.removeAttribute('data-theme');
      if (persist) safeStorageSet(STORAGE_THEME, null);
    }

    var toggle = document.getElementById('theme-toggle');
    var label = document.getElementById('theme-toggle-label');
    if (toggle) {
      toggle.setAttribute('data-theme-mode', mode);
    }
    if (label) {
      var key = mode === 'light' ? 'themeLight' : mode === 'dark' ? 'themeDark' : 'themeAuto';
      label.setAttribute('data-i18n', key);
      label.textContent = t(key);
    }
    syncThemeIcons();
  }

  function formatDate(isoString) {
    if (!isoString) return '';
    var d = new Date(isoString);
    if (isNaN(d.getTime())) return '';
    try {
      return new Intl.DateTimeFormat(state.lang === 'zh-CN' ? 'zh-CN' : 'en-US', {
        year: 'numeric',
        month: 'short',
        day: 'numeric'
      }).format(d);
    } catch (_) {
      return isoString.slice(0, 10);
    }
  }

  function compareSemver(a, b) {
    if (!a || !b) return 0;
    function parse(v) {
      var parts = String(v).split('-');
      var nums = parts[0].split('.').map(function (n) {
        return parseInt(n, 10) || 0;
      });
      var betaMatch = parts[1] ? /^beta\.(\d+)$/.exec(parts[1]) : null;
      return {
        major: nums[0] || 0,
        minor: nums[1] || 0,
        patch: nums[2] || 0,
        isStable: !betaMatch,
        beta: betaMatch ? parseInt(betaMatch[1], 10) : 0
      };
    }
    var pa = parse(a);
    var pb = parse(b);
    if (pa.major !== pb.major) return pa.major - pb.major;
    if (pa.minor !== pb.minor) return pa.minor - pb.minor;
    if (pa.patch !== pb.patch) return pa.patch - pb.patch;
    if (pa.isStable !== pb.isStable) return pa.isStable ? 1 : -1;
    return pa.beta - pb.beta;
  }

  function renderFeedState() {
    var feed = state.feedData;
    var stable = feed && feed.stable ? feed.stable : {};
    var beta = feed && feed.beta ? feed.beta : {};
    var mac = stable['macos-arm64'] || null;
    var win = stable['windows-x64'] || null;

    var primaryVersion = FALLBACK_VERSION;
    if (mac && win) {
      primaryVersion = compareSemver(mac.version, win.version) >= 0 ? mac.version : win.version;
    } else if (mac && mac.version) {
      primaryVersion = mac.version;
    } else if (win && win.version) {
      primaryVersion = win.version;
    }

    var headerChip = document.getElementById('header-version-chip');
    var feedBadge = document.getElementById('feed-version-badge');
    var heroDlLabel = document.getElementById('hero-download-label');
    if (headerChip) headerChip.textContent = 'v' + primaryVersion;
    if (feedBadge) feedBadge.textContent = 'v' + primaryVersion;
    if (heroDlLabel) heroDlLabel.textContent = t('heroDownloadCta', { version: primaryVersion });

    // macOS card binding
    var macVerEl = document.getElementById('macos-version');
    var macBtn = document.getElementById('macos-download-btn');
    var macBtnLabel = document.getElementById('macos-download-label');
    var macRelLink = document.getElementById('macos-release-link');
    if (mac && mac.version) {
      if (macVerEl) macVerEl.textContent = 'v' + mac.version;
      if (macBtn && isAllowedReleaseUrl(mac.downloadURL)) {
        macBtn.setAttribute('href', mac.downloadURL);
      }
      if (macBtnLabel) {
        macBtnLabel.textContent = t('macosDownloadBtnVer', { version: mac.version });
      }
      if (macRelLink && isAllowedReleaseUrl(mac.releaseNotesURL)) {
        macRelLink.setAttribute('href', mac.releaseNotesURL);
      }
    } else {
      if (macBtnLabel) macBtnLabel.textContent = t('macosDownloadBtn');
    }

    // Windows card binding
    var winVerEl = document.getElementById('windows-version');
    var winBtn = document.getElementById('windows-download-btn');
    var winBtnLabel = document.getElementById('windows-download-label');
    var winRelLink = document.getElementById('windows-release-link');
    if (win && win.version) {
      if (winVerEl) winVerEl.textContent = 'v' + win.version;
      if (winBtn && isAllowedReleaseUrl(win.downloadURL)) {
        winBtn.setAttribute('href', win.downloadURL);
      }
      if (winBtnLabel) {
        winBtnLabel.textContent = t('windowsDownloadBtnVer', { version: win.version });
      }
      if (winRelLink && isAllowedReleaseUrl(win.releaseNotesURL)) {
        winRelLink.setAttribute('href', win.releaseNotesURL);
      }
    } else {
      if (winBtnLabel) winBtnLabel.textContent = t('windowsDownloadBtn');
    }

    // Primary release notes link & live feed status text
    var primaryEntry = (mac && (!win || compareSemver(mac.version, win.version) >= 0)) ? mac : win;
    var notesLink = document.getElementById('feed-release-notes-link');
    if (notesLink && primaryEntry && isAllowedReleaseUrl(primaryEntry.releaseNotesURL)) {
      notesLink.setAttribute('href', primaryEntry.releaseNotesURL);
    }

    var statusEl = document.getElementById('feed-status-text');
    if (statusEl) {
      if (state.feedStatus === 'loaded' && primaryEntry) {
        var dateText = formatDate(primaryEntry.publishedAt) || primaryEntry.publishedAt || '';
        statusEl.textContent = t('feedLoadedText', { date: dateText });
      } else if (state.feedStatus === 'fallback') {
        statusEl.textContent = t('feedFallbackText');
      } else {
        statusEl.textContent = t('feedStaticNotice');
      }
    }

    // Release notes plain-text preview (inert textContent only)
    var notesBox = document.getElementById('release-notes-box');
    var notesPre = document.getElementById('release-notes-content');
    if (notesBox && notesPre) {
      var rawNotes = primaryEntry && typeof primaryEntry.releaseNotes === 'string'
        ? primaryEntry.releaseNotes.trim()
        : '';
      if (state.feedStatus === 'loaded' && rawNotes) {
        notesPre.textContent = rawNotes;
        notesBox.hidden = false;
      } else {
        notesBox.hidden = true;
      }
    }

    // Optional newer Beta channel notice
    var betaBanner = document.getElementById('beta-banner');
    var betaText = document.getElementById('beta-banner-text');
    var betaLink = document.getElementById('beta-banner-link');
    if (betaBanner && betaText && betaLink) {
      var betaEntry = beta['macos-arm64'] || beta['windows-x64'] || null;
      if (
        beta['macos-arm64'] &&
        beta['windows-x64'] &&
        compareSemver(beta['windows-x64'].version, beta['macos-arm64'].version) > 0
      ) {
        betaEntry = beta['windows-x64'];
      }
      if (betaEntry && betaEntry.version && compareSemver(betaEntry.version, primaryVersion) > 0) {
        betaText.textContent = t('betaNoticeText', { version: 'v' + betaEntry.version });
        if (isAllowedReleaseUrl(betaEntry.releaseNotesURL)) {
          betaLink.setAttribute('href', betaEntry.releaseNotesURL);
        }
        betaBanner.hidden = false;
      } else {
        betaBanner.hidden = true;
      }
    }
  }

  function applyLanguage(lang, persist) {
    state.lang = lang === 'en' ? 'en' : 'zh-CN';
    document.documentElement.lang = state.lang;
    if (persist) {
      safeStorageSet(STORAGE_LANG, state.lang);
    }

    document.title = t('pageTitle');
    var metaDesc = document.querySelector('meta[name="description"]');
    if (metaDesc) {
      metaDesc.setAttribute('content', t('pageDescription'));
    }

    document.querySelectorAll('[data-i18n]').forEach(function (el) {
      var key = el.getAttribute('data-i18n');
      if (key === 'heroDownloadCta' || key === 'feedStaticNotice' || key === 'macosDownloadBtn' || key === 'windowsDownloadBtn') {
        return; // Managed by renderFeedState() to preserve dynamic versions
      }
      el.textContent = t(key);
    });

    document.querySelectorAll('[data-i18n-aria]').forEach(function (el) {
      el.setAttribute('aria-label', t(el.getAttribute('data-i18n-aria')));
    });

    document.querySelectorAll('[data-i18n-title]').forEach(function (el) {
      el.setAttribute('title', t(el.getAttribute('data-i18n-title')));
    });

    document.querySelectorAll('[data-i18n-alt]').forEach(function (el) {
      el.setAttribute('alt', t(el.getAttribute('data-i18n-alt')));
    });

    // Swap localized native app screenshots (-zh.png <-> -en.png)
    document.querySelectorAll('img[data-src-zh][data-src-en]').forEach(function (img) {
      var nextSrc = state.lang === 'en' ? img.getAttribute('data-src-en') : img.getAttribute('data-src-zh');
      if (nextSrc && img.getAttribute('src') !== nextSrc) {
        img.setAttribute('src', nextSrc);
      }
    });

    // Update language toggle buttons
    document.querySelectorAll('[data-lang-btn]').forEach(function (btn) {
      var active = btn.getAttribute('data-lang-btn') === state.lang;
      btn.classList.toggle('is-active', active);
      btn.setAttribute('aria-pressed', active ? 'true' : 'false');
    });

    // Sync theme label text & live feed text in the newly selected language
    applyTheme(state.themeMode, false);
    renderFeedState();
  }

  function setupTabs(tabAttr, panelAttr) {
    var tabs = Array.prototype.slice.call(document.querySelectorAll('[' + tabAttr + ']'));
    var panels = Array.prototype.slice.call(document.querySelectorAll('[' + panelAttr + ']'));
    if (!tabs.length) return function () {};

    function activate(name) {
      tabs.forEach(function (tab) {
        var active = tab.getAttribute(tabAttr) === name;
        tab.classList.toggle('is-active', active);
        tab.setAttribute('aria-selected', active ? 'true' : 'false');
      });
      panels.forEach(function (panel) {
        var active = panel.getAttribute(panelAttr) === name;
        panel.classList.toggle('is-active', active);
        panel.hidden = !active;
      });
    }

    tabs.forEach(function (tab) {
      tab.addEventListener('click', function () {
        activate(tab.getAttribute(tabAttr));
      });
    });

    return activate;
  }

  function setupCopyButtons() {
    document.querySelectorAll('[data-copy-text]').forEach(function (btn) {
      btn.addEventListener('click', function () {
        var text = btn.getAttribute('data-copy-text') || '';
        var finish = function () {
          btn.textContent = t('copiedCmd');
          window.setTimeout(function () {
            btn.textContent = t('copyCmd');
          }, 1800);
        };
        if (navigator.clipboard && navigator.clipboard.writeText) {
          navigator.clipboard.writeText(text).then(finish, function () {
            fallbackCopy(text);
            finish();
          });
        } else {
          fallbackCopy(text);
          finish();
        }
      });
    });
  }

  function fallbackCopy(text) {
    var ta = document.createElement('textarea');
    ta.value = text;
    ta.setAttribute('readonly', '');
    ta.style.position = 'fixed';
    ta.style.left = '-9999px';
    document.body.appendChild(ta);
    ta.select();
    try {
      document.execCommand('copy');
    } catch (_) {}
    document.body.removeChild(ta);
  }

  function setupLightbox() {
    var box = document.getElementById('lightbox');
    var boxImg = document.getElementById('lightbox-img');
    var boxCaption = document.getElementById('lightbox-caption');
    if (!box || !boxImg || !boxCaption) return;

    function openLightbox(img) {
      boxImg.setAttribute('src', img.getAttribute('src') || '');
      boxImg.setAttribute('alt', img.getAttribute('alt') || '');
      boxCaption.textContent = img.getAttribute('alt') || '';
      box.hidden = false;
      document.body.style.overflow = 'hidden';
    }

    function closeLightbox() {
      box.hidden = true;
      document.body.style.overflow = '';
    }

    document.querySelectorAll('[data-lightbox-trigger]').forEach(function (trigger) {
      trigger.addEventListener('click', function () {
        var img = trigger.querySelector('img');
        if (img) openLightbox(img);
      });
    });

    box.querySelectorAll('[data-lightbox-close]').forEach(function (el) {
      el.addEventListener('click', closeLightbox);
    });

    document.addEventListener('keydown', function (ev) {
      if (ev.key === 'Escape' && !box.hidden) {
        closeLightbox();
      }
    });
  }

  function loadUpdateFeed() {
    if (typeof window.fetch !== 'function') {
      state.feedStatus = 'fallback';
      renderFeedState();
      return;
    }
    window
      .fetch('./updates.json', { cache: 'no-cache' })
      .then(function (resp) {
        if (!resp.ok) {
          throw new Error('HTTP ' + resp.status);
        }
        return resp.json();
      })
      .then(function (data) {
        if (!data || data.schemaVersion !== 1 || typeof data.stable !== 'object') {
          throw new Error('Invalid feed schema');
        }
        state.feedData = data;
        state.feedStatus = 'loaded';
        renderFeedState();
      })
      .catch(function () {
        state.feedData = null;
        state.feedStatus = 'fallback';
        renderFeedState();
      });
  }

  function init() {
    // Theme toggle
    var themeToggle = document.getElementById('theme-toggle');
    if (themeToggle) {
      themeToggle.addEventListener('click', function () {
        var next =
          state.themeMode === 'auto'
            ? (isDarkEffective() ? 'light' : 'dark')
            : state.themeMode === 'light'
              ? 'dark'
              : 'auto';
        applyTheme(next, true);
      });
    }

    if (window.matchMedia) {
      var mq = window.matchMedia('(prefers-color-scheme: dark)');
      if (mq.addEventListener) {
        mq.addEventListener('change', syncThemeIcons);
      }
    }

    // Language toggle
    document.querySelectorAll('[data-lang-btn]').forEach(function (btn) {
      btn.addEventListener('click', function () {
        applyLanguage(btn.getAttribute('data-lang-btn'), true);
      });
    });

    // Gallery & install tabs
    setupTabs('data-gallery-tab', 'data-gallery-panel');
    var activateInstallTab = setupTabs('data-install-tab', 'data-install-panel');

    // Subtle OS detection for download card highlight & default install tab
    var detectedOs = detectUserOS();
    if (detectedOs === 'macos' || detectedOs === 'windows') {
      var card = document.getElementById('card-' + detectedOs);
      var tag = document.getElementById('detected-' + detectedOs);
      if (card) card.classList.add('is-recommended');
      if (tag) tag.hidden = false;
      activateInstallTab(detectedOs);
    }

    setupCopyButtons();
    setupLightbox();

    // Apply initial theme & language
    state.themeMode = detectInitialThemeMode();
    applyLanguage(detectInitialLang(), false);

    // Fetch live ./updates.json (with graceful fallback)
    loadUpdateFeed();
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', init);
  } else {
    init();
  }
})();
