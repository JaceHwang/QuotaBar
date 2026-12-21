# QuotaBar troubleshooting

## Windows settings and update preparation

Preferences saves retain atomic replacement by default. Only
`ERROR_INVALID_HANDLE` (`0x80070006`) enables a compatibility copy, retaining
the previous settings in `%LOCALAPPDATA%\QuotaBar\preferences.json.backup`.
An interrupted copy is restored when possible. If restoration fails, subsequent
saves are blocked; an invalid primary with an existing backup is also protected
when the compatibility path is retried after restart. Exit the app, preserve
copies of both files, and restore the valid backup manually. The compatibility
copy is not atomic and its backup can predate the latest attempted setting.

After downloading, the Windows update helper rechecks hashes and extracts the
package before signaling readiness. It now has up to 120 seconds instead of 10,
measured with a monotonic clock; cancellation and early process exit still stop
the wait. This does not skip package verification or change installation rollback.
The old generic failure or rollback message alone does not identify the failing
stage; it must not be treated as proof that the new app crashed.

## Windows message history: invalid handle

If opening an unread message or choosing “Mark all read” reports an invalid
handle, the filesystem may be rejecting the final rename of the saved history.
The message store first tries its normal atomic rename. Only Windows error 6
(`ERROR_INVALID_HANDLE`) enables a compatibility copy, with the previous complete
document retained as `%LOCALAPPDATA%\QuotaBar\message-center.json.backup`.
Other I/O and permission failures still fail without marking messages read.

The compatibility copy is not atomic. If a write is interrupted, or both the
write and restoration fail, the damaged primary and complete backup are retained.
Further writes are blocked while the primary cannot be loaded, so retries cannot
overwrite the good backup. To recover, exit QuotaBar, preserve a separate copy of
both files, and restore the valid backup to `message-center.json`, then restart.
Do not delete message history or account data to clear the error. A backup may
represent the state before the latest attempted read or message append.

Updated: 2026-12-21.

| Symptom | Check or action |
| --- | --- |
| Missing in Finder Applications | Standard installation path is `/Applications/QuotaBar.app`. Press Command + Shift + G → `/Applications` → QuotaBar.app (older installs in `~/Applications` are migrated automatically by `install-macos-standalone.py`). |
| Reopen after Quit | Double-click QuotaBar.app; opening an already running app shows settings. Closing settings keeps the app running. |
| Menu bar shows only an icon | Enable Settings → “Show quota information in menu bar” to restore two quota/date lines. Icon mode is a transparent system-tinted symbol. |
| Floating button absent | Right-click the menu bar item → enable “Show floating button”. This option is no longer in settings. |
| Button position unsuitable | Drag it. Position persists; removed-display recovery clamps it into a visible work area. Full multi-display unplug acceptance remains pending. |
| Details remain open | Unlock the pin button. Clicking a pinned floating button again dismisses it until the pointer exits; unlocked outside clicks dismiss it. |
| No quota | Complete official login in settings, then refresh. The isolated account can differ from the desktop account. |
| Offline/stale quota | Check connectivity, refresh or reload runtime. A cached percentage does not prove a successful current query. |
| First launch blocked | Packages are locally signed, not Developer ID notarized. Inspect source/signature and allow through macOS Privacy & Security if appropriate. |
| Duplicate old name | Use the transaction installer. It detects Codex Quota.app and migrates to QuotaBar.app. If both active paths exist, resolve the duplicate before installing; do not delete account data. |
| Interrupted rename/update | Rerun the installer; its journal restores the original path first. Rollback/uninstall then uses the recovered active path. |
| Login startup unavailable | Check macOS Login Items approval. Settings reflects actual Service Management status, not just a saved toggle. |
| Runtime process remains after Quit | Report version and reproduction; app and bundled runtime should exit together. Closing settings is not Quit. |
| Build license download fails | Retry packaging after connectivity recovers. Do not bypass source/runtime/signature verification. |

Include app version, macOS version/architecture and reproduction. Omit credentials, personal account details and unrelated screenshots. See [installation](MACOS_STANDALONE.zh-CN.md) and [validation](validation/macos-standalone.md).

## Settings, reminders, and message center

Settings uses five sidebar pages: **Account**, **Display**, **Reminders**, **Mobile push**, and **About app**. The **Reminders** page provides a 5×3 matrix combining five event categories (exhausted, recovered, editable low-quota percentages, editable Bank expiry hours, and software updates) with three independent channels (bubbles, system notifications, and optional Bark mobile push); saved off choices remain off. macOS requests notification permission if undecided and system notifications are enabled; denied permission must be changed in system settings. A mood is based on unrounded usage; displayed 0% can mean a fraction remains. Gray/question-mark means data is unavailable or stale, not depleted. Recovery takes a second fresh read (15–120 seconds) to confirm; a countdown reaching zero alone never notifies. A still-depleted second window remains a limit.

Enable system notifications for QuotaBar and check OS Focus/Do Not Disturb if a test message is not visible. Preview celebration works only while the floating indicator is already visible. Bank reminders require known available credits with a future expiry, and notify at the configured hour thresholds. Missing/cached Bank details never trigger alerts. A write failure suppresses alerts until local state can be saved; do not delete the isolated account folder to reset a notification.

## 角色气泡与本地消息提醒

- 在“提醒”页分别开启气泡、系统或手机总开关，并在对应 5×3 矩阵列选择类别。关闭的渠道列不可编辑；升级保留原选择、跳过版本和稍后提醒记录。
- 气泡不要求系统通知权限。系统／两者模式被系统拒绝时，检查系统通知设置；两者模式的气泡仍可工作。
- 浮窗隐藏、锁屏、休眠、拖动、右键菜单或额度详情展开时不主动冒泡；从菜单／托盘或设置打开“消息提醒”，在单时间线统一列表中查看本地保存的未读与已读历史消息。点击单条自动标为已读，“全部已读”不删除历史；如需手动整理，可使用详情页的“删除”进行单条删除，或使用顶栏的“清理已读”批量清除已读记录。气泡展示队列与持久消息档案独立，档案跨重启保留且默认不自动删除。所有气泡在额度不变时持续显示，新的完整查询确认原始使用率变化后收起；活跃气泡不按24小时清理，仍可主动关闭。历史Bank快照不代表权益仍可用。
- 可“暂停气泡1小时”，重启保留暂停截止时间；系统免打扰不自动控制应用内气泡。
- “预览气泡”是主动示例展示，可在暂停或关闭自动提醒时测试；请先显示浮窗并收起详情。它不会重置真实去重记录。
- “知道了”只处理本条消息，不等于关闭浮窗、跳过版本或兑换Bank。“查看Bank”只打开详情；“查看更新”打开关于应用；明确点击“立即更新”才下载和安装。

## Bark 手机推送

在设置“手机推送”页填写 Device Key（不是完整 URL），保存、显式发送测试，再开启自动手机推送。保存不自动启用；空输入不清除旧值，请使用“清除 Key”。眼睛按钮可显式查看 Key，切页或窗口失焦会重新遮掩。无需手机号、邮箱或 Apple Device Token，不要在 issue 或聊天中粘贴 Key。

“服务已接受”只说明 Bark 的 HTTP/业务响应成功，请在手机确认实际显示。检查 iPhone 的 Bark 通知权限、网络和专注模式；超时显示结果未知，避免重复请求，因此失败不自动重试。手动测试不修改真实提醒基线。

手机自动推送默认关闭且仍受原类别开关/确认、Bank 新鲜度、更新跳过/稍后策略限制；桌面关闭、隐藏、锁屏或暂停气泡不阻挡手机，真正休眠/退出无法处理。启用、更换 Key 或重启不补发旧事件。安全存储不可用时不降级明文，请检查系统 Keychain/Credential Manager 状态。收据写入失败只抑制手机发送，请检查数据目录可写性，不要删除账户目录。详见[完整配置说明](BARK_MOBILE_PUSH.zh-CN.md)。

手机提醒收据损坏时会保留原文件、持久化恢复标记并关闭自动手机推送，避免重启重播。请在设置重新开启；开启时会抑制当前已知提醒，只接收此后的新事件。

## 应用内更新失败

先确认已手动安装首个包含更新助手的版本，并从标准安装目录运行（macOS `/Applications/QuotaBar.app`，Windows `%LOCALAPPDATA%\Programs\QuotaBar`）。API限流、缺失摘要、来源不符、断网或磁盘不足时当前版本继续运行，可重试或点“查看更新内容”进入正式发布页手动安装。助手就绪后无法取消；启动失败会恢复旧版。系统授权提示照常处理，不需关闭安全机制。保留更新目录与安装备份供排查，勿上传凭据/Key。参见[应用内更新](IN_APP_UPDATES.zh-CN.md)。
