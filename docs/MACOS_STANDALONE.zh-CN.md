# QuotaBar macOS 安装与使用

这是独立菜单栏应用，正式发布状态以 GitHub Release 为准。当前安装包使用本地签名，未经过 Developer ID 公证。声明最低 macOS 14、Apple Silicon；本次实机验证环境为 macOS 27.0 arm64。Windows 路线另见开发进度文档。

## 使用

QuotaBar 安装包中的应用名为 **QuotaBar.app**，正式图标沿用额度图标；历史 v0.5.1 及更早安装包仍使用 Codex Quota 名称。退出后，在 Finder 按 `Command + Shift + G`，输入 `/Applications`，双击 **QuotaBar.app** 重新开启；也可通过 Spotlight 搜索 QuotaBar。双击已运行的应用会打开设置。启用“登录时启动”可在下次登录系统时自动开启，不会阻止本次手动退出。

应用安装在全局目录 `/Applications/QuotaBar.app`。启动后常驻菜单栏，分两行显示周期剩余比例和重置日期；点击显示原额度详情卡，右键提供刷新、设置和退出。双击已运行的应用可打开设置。关闭设置窗口继续常驻；退出或 Cmd-Q 会清理内嵌采集子进程。

默认同时显示可自由拖动的悬浮额度按钮，沿用原图标、两行额度和重置日期。菜单栏右键菜单中的“显示悬浮按钮”默认开启，勾选状态对应显示状态，关闭立即隐藏并记住状态；拖动位置也会保存。悬停可看详情，点击固定，未锁定时再次点击收起；锁按钮控制保持打开。菜单栏入口继续保留。设置里的“菜单栏显示额度”默认开启，开启时显示两行额度和日期，关闭时只显示透明单色额度图标，由系统适配深浅色；图标仍可点击详情或右键打开菜单，显示模式会保存。 鼠标移入悬浮按钮时，右侧显示关闭按钮；点击后隐藏浮窗并保存关闭状态，不退出应用。菜单栏右键“显示悬浮按钮”可以重新开启。

设置支持 OpenAI 官方浏览器登录、取消、登出、刷新、重新加载运行时、系统/浅色/深色主题、系统/简中/繁中/英文语言和可选登录启动。系统要求批准登录启动时，按设置窗口提示操作。后台约一分钟查询，失败退避最长约五分钟；休眠暂停，唤醒及网络恢复尝试刷新。服务端提供的额度与重置时间为准；Token 不用于估算额度或现金余额。

账户保留在 `~/Library/Application Support/CodexUsageSidebar/CodexHome`，由官方运行时管理凭据。独立账户可以与 Codex 桌面版不同。应用不复制桌面版凭据，不需要 Codex 插件或预装 CLI。详情卡使用 AppKit 鼠标事件来关闭外部点击，未安装键盘全局监控或扫描宿主窗口；[Apple 事件监控文档](https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/EventOverview/MonitoringEvents/MonitoringEvents.html)说明了键盘事件的辅助功能权限限制。

## 下载与安装

从对应 GitHub Release 下载 `codex-quota-vX.Y.Z-macos-arm64.dmg`，用同页 `CODEX-QUOTA-SHA256SUMS.txt` 校验。打开 DMG，将 `QuotaBar.app` 复制到全局 /Applications 文件夹后启动。应用内已包含官方运行时，不需要预装 Codex CLI。

已安装旧插件或希望保留可恢复升级记录时，建议下载同页 `install-macos-standalone.py`，在装有 Python 3 的终端运行以下命令，路径替换为 DMG 中应用的实际路径：

```bash
python3 install-macos-standalone.py install --candidate '/Volumes/QuotaBar/QuotaBar.app'
```

此方式负责将用户目录中的 QuotaBar.app 或旧名 Codex Quota.app 迁移到 `/Applications/QuotaBar.app`、停用旧入口并保留各版本的可恢复备份，同时保留账户、显示选项、悬浮位置和登录启动。若改名中断，会先恢复原路径；回退或卸载随后重新定位活动应用。手动复制应用不会自动迁移旧插件；迁移前应停止旧插件以免重复常驻。首次打开若被 macOS 拦截，需要由用户在系统“隐私与安全性”中检查并允许该应用；未公证包没有自动通过 Gatekeeper 的保证。

安装账号需要拥有 `/Applications` 写入权限。安装器会在迁移应用前检查权限。应用内更新要求安装包带有全局路径兼容标记，旧用户目录版本需使用新安装器迁移。

## 构建与可恢复安装

在仓库根目录执行：

```bash
bash scripts/build-macos-standalone.sh
python3 scripts/install-macos-standalone.py install --candidate '/完整路径/QuotaBar.app'
```

构建要求本机 Xcode、Apple Silicon、固定版本 Rust 工具链（`rust/rust-toolchain.toml`，Rust `1.100.1`）和固定官方 CLI `codex-cli 0.144.1`，也可用 `CUS_RUNTIME_BINARY` 指向已验证的同版本程序。产物包含 app、DMG、许可、来源及源码快照、校验摘要，安装后的应用只使用自身内嵌运行时。

安装器默认停用旧插件 enabled flag 和 LaunchAgent，并停止旧 companion；只修改目标插件的 flag，不删除插件缓存或覆盖整个 Codex 配置。私有备份与恢复日志保存在数据根目录的 `.StandaloneBackups` 及 `standalone-*.json`。安装中断后再次执行安装器会先恢复未完成事务。

```bash
python3 scripts/install-macos-standalone.py rollback
python3 scripts/install-macos-standalone.py uninstall
```

`rollback` 回到前一独立候选，保留账户。`uninstall` 注销登录启动并把应用移入恢复备份，保留账户；旧插件继续停用。当前源码不再提供恢复旧插件的动作。卸载不删除凭据；需要清除登录时先在应用中登出，不直接删除整个历史数据根目录。

## 当前边界

本地签名和 DMG 校验通过，不等于 Developer ID 公证通过。发布版本仅由 Release Please 生成，正式资产从对应版本 tag 构建。Developer ID 公证、干净设备、最低支持系统和长期兼容矩阵尚未完整验收。无多账号同时监控、历史趋势、自动更新安装或自动兑换 Bank。

详细状态和待验证项见[开发进度](PROJECT_PROGRESS-standalone-app.md)及[实机验收记录](validation/macos-standalone.md)。

## 设置、提醒与消息中心

设置采用**账户、显示、提醒、手机推送、关于应用**五个侧栏页面。提醒页提供五类事件 × 三渠道（气泡、系统通知、可选 Bark 手机推送）矩阵及可增删阈值；已保存的关闭选择保持。消息中心在同一时间线中展示未读与已读历史，支持单条已读、全部已读（不删除历史）、**单条删除**与**清理已读**。悬浮角色 28pt，恢复为紫色星星眼及局部星光；恢复提醒或庆祝任一开启，同次事件只发一条系统通知。预览同步示例通知，不改真实基线。浮窗右键隐藏包含锁定状态的详情，移出再进入后恢复悬停。

2026-10-21用户确认macOS及Windows实机测试通过；该反馈不代替最低系统、VoiceOver、自然账户事件及长期设备矩阵的逐项证据。
