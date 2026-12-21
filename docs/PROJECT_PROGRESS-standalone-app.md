# 独立额度应用开发进度

### 2026-12-21 v2.0.0 正式发布证据与双平台资产发布

基于 Stage 5 发版流程，`PR #90`（`chore(main): release 2.0.0`）squash 合入 `main` 产生发布提交 `840b3560604bce4119dcb553249c0319a47f1d99`（`github-actions[bot]`，无 `(#NN)` 后缀，沿用 `452ee33` 惯例），Release Please 据此创建轻量标签 **`v2.0.0`**（指向同一提交）与草稿 Release `v2.0.0`（`isPrerelease=false`）。`check-release-ci.py` 门禁要求标签提交上的 `CI` 工作流（macOS + Windows）双端 `completed/success`；因 GitHub `macos-26` 托管运行器容量紧张，CI macOS 作业在前 5 次 15 分钟获取窗口均被取消（`runner=null`）后，以约 7 分钟间隔耐心重试，于第 6 次成功获取运行器并通过（CI 运行 `50861119918` attempt 6，macOS + Windows 双端 `success`，`head_sha` 精确为 `840b356`）。随后严格顺序触发 `publish-platform.yml` 双平台构建发布（严禁并发，防止 Release Notes 状态表被覆写）：

- **macOS `macos-arm64` 资产**（`publish-platform.yml` 运行 `50879092018`，attempt 3 `success`，同样经 `macos-26` 运行器耐心重试）上传 5 个资产：
  - `codex-quota-v2.0.0-macos-arm64.dmg` — 体积 `117,960,723 B`（`112.55 MiB`），SHA-256 `5b9de0f8c9d6b032bd83a556661cbdcbbfc3417570e30dc1ab0ee7a37674eb62`
  - `CODEX-QUOTA-PROVENANCE.json`（`913 B`）、`CODEX-QUOTA-INSTALL.zh-CN.md`（`7,033 B`）、`install-macos-standalone.py`（`16,324 B`）、`CODEX-QUOTA-SHA256SUMS.txt`（`384 B`）
- **Windows `windows-x64` 资产**（`publish-platform.yml` 运行 `50887910341`，`success`，`windows-latest` 一次获取运行器）上传 5 个资产：
  - `QuotaBar-2.0.0-windows-x64.zip` — 体积 `125,465,901 B`（`119.70 MiB`），SHA-256 `ef3499ac5b17ca2dc2964b26700352f5e3c9c8949aaa41568b9864dd9a2fabf9`
  - `QUOTABAR-WINDOWS-PROVENANCE.json`（`15,936 B`）、`QUOTABAR-WINDOWS-INSTALL.zh-CN.md`（`7,647 B`）、`QUOTABAR-WINDOWS-VERIFICATION.json`（`397 B`）、`QUOTABAR-WINDOWS-SHA256SUMS.txt`（`401 B`）
- **Release `v2.0.0` 状态**：10 个资产全部上传后 `isDraft=false`、`isPrerelease=false`，已作为公开 Latest Release 发布；链接 `https://github.com/JaceHwang/QuotaBar/releases/tag/v2.0.0`。
- **Pages 更新源验证**：Windows 资产发布完成后 `workflow_run` 自动触发 `Publish update feed`（`update-feed.yml` 运行 `50888349981`，`completed/success`；此前对应失败发布尝试的两次触发按 `workflow_run.conclusion == 'success'` 条件正确 `skipped`）；线上 `https://jacehwang.github.io/QuotaBar/updates.json` 实测 `stable["macos-arm64"].version == "2.0.0"` 且 `stable["windows-x64"].version == "2.0.0"`，双端 `downloadURL` 分别指向 `codex-quota-v2.0.0-macos-arm64.dmg` 与 `QuotaBar-2.0.0-windows-x64.zip`，`publishedAt` `2026-12-21T19:59:47Z`，Release Notes 状态表双端 `available`。
- **历史 PR 清理**：发版前关闭 6 个陈旧开放 PR — `#93`（macOS 通知气泡崩溃修复）、`#75`（Windows beta 设置持久化与设备草稿同步）、`#67`（通知气泡保留至确认）、`#59`（v1.4.0 发布证据）、`#41`（v1.0.1 跨平台发布证据）、`#10`（macOS 额度详情控件），均于 `2026-12-21T16:22–16:23Z` 关闭；发版时活动 PR 仅 `#112`（已合入 `660fc99`）与 `#90`（已合入 `840b356`）。
- **本步骤同步**：将 `README.md`、`README.zh-CN.md`、`site/index.html`、`site/assets/js/main.js`（`FALLBACK_VERSION = '2.0.0'`）及 `scripts/test-pages-site.py` 中的公开稳定版下载链接与版本号从 `1.7.0` 更新为 `2.0.0`（沿用 `452ee33` 惯例，历史 `1.6.0`/`1.4.0` 功能引入说明保持不变）。

### 2026-12-21 Windows 11 实机验收与 200% DPI / 浮窗倒计时修复

基线为 Stage 4 PR #114 合入提交 `5e8136f`，开发分支为 `codex/fix/win-hidpi-settings-clamp`（PR #112）。在 Windows 11 25H2 Build `26200.9168` x64、单屏 `3000×2000` **200% DPI（192 DPI）** 物理机实机验收中发现并修复三项缺陷：

- **200% DPI 窗口默认尺寸与布局裁切修复**：在 `quotabar-win::view_model` 新增跨平台纯函数 `scaled_top_level_bounds`，将 `SettingsWindow::new`（逻辑 `1100×780`）与 `MessagesWindow::new`（逻辑 `900×600`）按显示器 DPI 缩放并适配工作区居中（200% DPI 下实测默认 `2200×1560` / `1800×1200`），同步按 DPI 缩放设置页子 `EDIT` 控件字体。
- **高 DPI / 窄宽 `.clamp()` panic 修复**：新增 `clamped_span` 防御 `min > max` panic，修复 `settings.rs:3329`（「关于应用」在 200% DPI 默认尺寸下 `min=216 > max=173` 触发 `0xc0000409` 必现闪退）、`widgets.rs`（滚动条滑块）与 `bubble.rs`（分类徽标）。
- **浮窗倒计时参数顺序修复**：修复 `view_model.rs` `build_floating_rows` 调用 `QuotaResetCountdownFormatter::format(now, window.resets_at, language)` 参数传反导致全语言浮窗倒计时恒显 `· <1m` 的问题，并补充 100%/150%/200% DPI、窄宽 clamp 与中英文浮窗倒计时单元测试。
- **物理 Windows 11 实机复测证据**：
  - 候选包来源：CI Run `50829495974`（源码提交 `571c690d7aefb3fa56c8ce9dea6ee074918de744`），`QuotaBar-1.7.0-windows-x64-candidate.zip` SHA-256 `0c002ac3584af9db627b3bb6caeb977fd7805db21050985d8faa03fd3fe2a08a`（含 `1,024 B` `QuotaBar.dll` 兼容桩）。
  - 覆盖安装、开始菜单快捷方式重开、账号与偏好保留、`standalone-state.txt`（`mode=standalone phase=Ready has_quota=true`）、正常退出清理内嵌 `codex.exe`、`rollback` / `uninstall` / 重装均通过；200% DPI 下设置默认 `2200×1560`（消息中心 `1800×1200`）5 页无裁切重叠，「关于应用」直接打开与缩窄至 `900×700` 均零闪退；浮窗正确显示真实剩余时间（如 `0天1小时` / `6天10小时`）且透明文字清晰。
  - 未覆盖环境项：多屏 / 负坐标 / 拔插、100%/125%/150% DPI 动态切换、休眠唤醒与断网恢复；物理 macOS 端验证待同源提交确认。

### 2026-12-21 Stage 4（P3）— 官网、文档、社区模板与工程配置全面同步

基线为 Stage 3 PR #113 合入提交 `e2b8d824c5b4ca343f408e0eef7617ca7cf7859f`（脉络衔接：Phase 4 PR #100 完成 Windows 原生 Rust/Win32 重写与 `.NET` 下线；PR #103 `e0e1831` 对齐 Win32 视觉与 WPF/macOS 设计；PR #106 `7212839` 精修悬浮条关闭按钮与详情手型光标；PR #109 `fc8f55a` 将 `v2.0.0-beta.3` Rust 重构基线提升为 `main` 稳定发布准备；Stage 1 PR #110、Stage 2 PR #111、Stage 3 PR #113 依次完成 `v1.7.0` 跨代升级桩、运行时自愈与双端界面修复、包体瘦身与消息中心对齐）。开发分支为 `codex/docs/v2-rust-architecture-sync`，不修改 `version.txt` 或产品版本号，保留 `v1.7.0` 公开回退下载链接直至 `v2.0.0` 正式发版。

- **4A — GitHub Pages 官网同步**：更新 `site/index.html` 与 `site/assets/js/main.js`（`zh-CN` / `en` 双语 `featPlatformDesc`、`previewDesc`、`galleryFootnote`、`windowsCardNote`）至共享 Rust 核心 + 原生 Win32 UI（零 `.NET` 运行时依赖），保留 `v1.7.0` 静态回退链接与 `FALLBACK_VERSION = '1.7.0'`。
- **4B — 安装文档与中英文 README 同步**：更新 `docs/WINDOWS_STANDALONE.zh-CN.md`（原生 `QuotaBar.exe` + `setup/QuotaBar.Setup.exe` + `QuotaBar.dll` 1.x 升级兼容桩 + `runtime/codex.exe`，移除 `.NET` 构建命令并补充 v1.7.0 → v2.0.0 演进说明）、`docs/MACOS_STANDALONE.zh-CN.md`（补充 `rust/rust-toolchain.toml` Rust `1.100.1` 构建依赖、5 页设置与消息中心单条删除/清理已读）及 `README.md` / `README.zh-CN.md`。
- **4C — 架构、治理、排障、隐私与路线图全面刷新**：同步 `AGENTS.md`、`docs/DEVELOPMENT_SYNC.zh-CN.md`、`docs/ARCHITECTURE.md`、`docs/IN_APP_UPDATES.zh-CN.md`、`docs/TROUBLESHOOTING.md`、`docs/GOVERNANCE.md`、`docs/UPDATE_FEED_OPERATIONS.zh-CN.md`、`docs/NOTIFICATION_SETTINGS.zh-CN.md`、`docs/BARK_MOBILE_PUSH.zh-CN.md`、`docs/PRIVACY.md`、`docs/README.md`、`docs/UPDATE_NOTIFICATIONS.zh-CN.md`（补充历史归档说明），并刷新本路线图下方常驻基线摘要。
- **4D — 社区文件、GitHub 模板与工程细节收口**：更新 `CONTRIBUTING.md`、`SUPPORT.md`、`SECURITY.md`、`CODE_OF_CONDUCT.md`、`.github/ISSUE_TEMPLATE/{config,bug_report}.yml`、`.github/pull_request_template.md`、`.github/workflows/update-feed.yml`、`rust/crates/quotabar-win/assets/IconSource/README.md` 与 `.gitignore`（移除误伤 Rust `src/bin/` 的 `**/bin/` 与 `**/obj/`）；删除零引用过期文件 `releases/platform-release-catalog.json` 与 `scripts/test-development-sync.py` 未使用的 `dotnet()` mock；新增 `.governance/project/format-staged` 并在 `.governance/policy.sh` 绑定 `FORMAT_STAGED_ADAPTER` 检查暂存 `rust/**/*.rs` 格式。
- **验证**：本机 macOS 完成 `./governance doctor`、`./governance check staged`、`./governance check all`、`python3 scripts/test-pages-site.py`、`python3 scripts/test-update-feed.py`；GitHub 双端 CI（8/8）随 PR 验证；物理 Windows 11 与 macOS 公开发布验收尚未执行。

### 2026-12-21 Stage 3（P2）— 安装包体积瘦身、遗留代码去重与消息中心双端对齐

基线为 PR #111 合入提交 `93401d9`。开发分支为 `codex/refactor/slim-and-cleanup`，本阶段范围为 macOS 与 Windows 安装包瘦身、遗留重复/死代码清理、FFI 热路径优化及 macOS 消息中心能力对齐。

- **3A — Windows 独立包 `docs/` 裁剪与零引用截图清理**：`scripts/build-windows-standalone.py` 改为仅向 `package/docs/` 复制顶层 `docs/*.md` 用户文档（排除 `superpowers/`、`validation/`、`releases/`、`images/` 子目录）并同步修正 `INSTALL.zh-CN.md` 相对链接，`scripts/verify-windows-standalone.py` 新增子目录回归断言。Windows 展开包内 `docs/` 体积由 `15,266,067 B`（`14.56 MiB`，116 文件）降至 `388,422 B`（`0.37 MiB`，17 文件），净减 **`-14,877,645 B`（`-14.19 MiB`，`-97.5%`）**。同时删除 `docs/images/` 8 张零引用废弃截图（共 `917,380 B` / `0.87 MiB`）并同步更新 `docs/images/README.md`。
- **3B — macOS `QuotaBarUpdater` 静态链接瘦身**：在 `native/Package.swift` 抽离零 `CQuotaBarFFI` 依赖的纯 Swift 模块 `QuotaUpdaterCore`（使用 `CryptoKit.SHA256`、`JSONSerialization`/`JSONDecoder` 与纯 Swift `ProductVersion`/`UpdateChannelStore`/`TrustedUpdateRelease`/`MacUpdatePackage`/`ApplicationUpdateTransaction`），由 `QuotaCore` `@_exported import QuotaUpdaterCore` 保持全量向后兼容，`QuotaBarUpdater` 仅依赖 `QuotaUpdaterCore` 且不链接 `-lquotabar_ffi`。Release + `-dead_strip` + `strip` 后 `QuotaBarUpdater` 体积由 `4,227,936 B`（`4.03 MiB`，未 strip `8,720,000 B`）回落至 **`257,264 B`（`0.25 MiB`，未 strip `462,576 B`）**，净减 **`-3,970,672 B`（`-3.79 MiB`，`-93.9%`）**，远优于 `<= 2.2 MiB` 目标。
- **3C — Rust `quotabar-updater` 去重、Swift 死代码清理与 FFI 热路径优化**：
  - `rust/crates/quotabar-updater` 引入 `quotabar-policy`，将重复实现的 `ProductVersion`/`UtcTimestamp`/`is_lowercase_hex`/`is_valid_guid`/`TrustedUpdateRelease`/`UpdateAsset`/`allowed_download_redirect`/`UpdateChannelStore` 统一复用自 `quotabar-model`/`quotabar-policy`/`quotabar-store`，并消除 `rust/crates/quotabar-win/src/updates.rs` 中的逐字段转换胶水代码（Rust 去重净减约 `735` 行）。
  - 清理 `native/Sources/` 中零生产调用的 `QuotaReferenceTiboOutlineView`、`QuotaSettingsNavigationCell`、`onCheckUpdates`/`updateTitle`/`checkUpdates`、`statusDisplayChanged`、`NSBox.separator()`、`QuotaInformationLinkButton.swift`、`QuotaExternalLinkActivator.swift` 及 2 个孤立单测文件。
  - `RustFFIBridge.swift` 引入线程安全复用的 `RFC3339DateCodec` 消除每次编解码实例化 `ISO8601DateFormatter` 开销；`QuotaLocalization.swift` 为静态无参本地化键增加会话级线程安全内存缓存。
- **3D — macOS 消息中心对齐单条删除与清理已读**：在 `rust/crates/quotabar-ffi/src/engines.rs`（`MessageCenterStoreCommand`）补充 `delete` 与 `clearRead` 命令，接入 `QuotaCore.MessageCenterStore`、`AppNotificationRouter` 与 `MessageCenterView`（顶栏新增 `messages.clearRead`“清理已读 / Clear read / 清理已讀”按钮，详情页新增 `messages.delete`“删除 / Delete / 刪除”按钮，仅在存在已读/选中记录且无本地存储错误时启用），并补充 `QuotaCoreTests` 与 `CodexQuotaTests` 单元测试。
- **验证**：本机 macOS 完成 `./governance doctor`、`./governance check all`、`/usr/bin/python3 scripts/test-macos-in-app-update.py`（15/15 场景）与 `/usr/bin/python3 scripts/test-pages-site.py`（6/6 测试）。GitHub 双端 CI（8/8）随 PR 验证；Windows 物理设备验证与公开发布未执行。当前仓库不含 `.project-board/board.md` 且无看板工具，进度直接记录于本路线图。

### 2026-12-21 Stage 2（P1）— 运行时自愈与双端界面修复

基线为 PR #110 合入提交 `866e5e9`。开发分支为 `codex/fix/runtime-and-ui-bugs`，本阶段范围为 macOS 与 Windows 的实现、测试和 PR 验证。

- **macOS 更新下载**通过 Rust FFI 增量报告字节数。取消会关闭专用 HTTP agent 的连接，唤醒阻塞读取并保留可续传的部分文件。回环 HTTP 测试覆盖分块进度和服务器停发时的取消。
- **运行时**在初始化成功后恢复自动重启预算。连续握手前崩溃仍受退避上限约束。stdout 使用固定块和 1 MiB 行限制；Windows 定时器处理 20 秒请求超时，双端运行时刷新本地时区偏移。
- **界面**补齐三语单段倒计时分词，保留日期的独立第二行。Windows 修复透明文字混合、两秒庆祝状态、更新缓存磁盘空间、详情锚点、Bank 半选、气泡按钮悬停高亮及自启动状态。角色提醒气泡持续显示，直至用户显式操作或生命周期取消。回归测试覆盖离开悬停后超过十秒仍保持显示。macOS 刷新五个主菜单项、保存详情高度并显示完整版本。
- **验证**治理预检通过，两份 C 头文件逐字节一致，基于回环服务器的 Swift FFI 测试和 Windows x64 MSVC 目标的全工作区 Clippy 通过。本机 macOS 的 `./governance check all` 通过，含 Rust workspace、225 项 QuotaCore 和 193 项 CodexQuota Swift 测试、安装夹具与签名检查。GitHub 双端 CI 待 PR 验证。Windows 物理设备验证与公开发布均未执行。

### 2026-12-21 Stage 1（P0）— Windows `v1.7.0` 跨代在线升级兼容与运行时校验解耦

基于 `main`（`fc8f55a`，PR #109 `v2.0.0` Rust 重构正式版）完成 Stage 1（P0）两项发布前阻断修复，不修改 `version.txt` 或产品版本号，并保持当前内置 `codex` 运行时继续锁定 `0.144.1`（确保存量 `v1.7.0` 客户端顺利升级到 `v2.0.0`）。

#### 1. 修复内容与设计取舍

- **Windows `<= v1.7.0`（.NET）→ `v2.0.0`（纯 Rust）在线升级兼容（`QuotaBar.dll` 纯元数据兼容桩）**：
  - 根因：存量 `v1.7.0` `UpdateStaging.VerifyPackage` 在目标为 Beta 或存在 `PRODUCT-VERSION.json` 时，强制要求 `package.json` 包含 `"QuotaBar.dll"` 并以 `.NET` `PEReader`/`MetadataReader` 校验 `IsAssembly == true`、`Name == "QuotaBar"`、`Version.ToString(3) == numericVersion`。
  - 实现：`scripts/build-windows-standalone.py` 新增确定性纯 Python 生成器 `build_managed_identity_stub`，为每个 Windows 独立包生成 `1,024 B`（`<= 4,096 B`）的纯元数据 PE32+（`Machine=0x8664`、`Characteristics=0x2022`、COR20 `ILONLY`、BSJB `#~` 含 `Module` `0x00` + `Assembly` `0x20` 表、`#Strings`/`#GUID`/`#Blob` 堆，零可执行代码、零 `.NET` 运行时依赖）兼容桩 `QuotaBar.dll` 并纳入 `package.json` 的 `files` 清单。
  - 双重校验：`rust/crates/quotabar-updater/src/staging.rs` 在包内存在 `QuotaBar.dll` 时校验托管程序集身份；若 `QuotaBar.exe` 为真实 PE（以 `b"MZ"` 开头）则**同时**校验其原生 PE `RT_VERSION` 身份（保留对既有纯文本 `QuotaBar.exe` 单测夹具的兼容，同时确保真实 Windows 包双端身份均受保护）。
  - 打包校验与真 `.NET` 实测：`scripts/verify-windows-standalone.py` 将 `.dll` 断言收敛为仅允许唯一兼容桩 `["QuotaBar.dll"]`（`<= 8,192 B`、PE32+ `0x8664`），并在 Windows 环境下通过 `pwsh` 调用真实 `.NET` `System.Reflection.PortableExecutable.PEReader` + `System.Reflection.Metadata.MetadataReader` 实测解析 `QuotaBar.dll` 并打印 `IsAssembly`、`Name`、`Version`。
- **双端更新校验器解除 `codex 0.144.1` 硬编码锁死（为 `v2.1.0` 升级 `codex-cli 0.179.0+` 解锁通道）**：
  - `native/Sources/QuotaCore/MacUpdatePackage.swift`：新增 `isValidRuntimeVersion`，将 `proof.runtimeVersion` 校验从严格等于 `"codex-cli 0.144.1"` 放宽为 `"codex-cli "` + 严格三段 ASCII 数字 SemVer（继续强制 `embedded.runtimeVersion == proof.runtimeVersion`、`updateProtocol == 1` 与全量二进制 SHA-256 一致）。
  - `rust/crates/quotabar-updater/src/package.rs`：新增 `is_valid_runtime_version`，将 `manifest.runtime_version` 校验放宽为严格三段 ASCII 数字 `MAJOR.MINOR.PATCH`。
  - `scripts/install-macos-standalone.py`：将 `Contents/Helpers/codex --version` 校验放宽为 `^codex-cli [0-9]+\.[0-9]+\.[0-9]+$`；当 `Contents/Resources/PROVENANCE.json` 存在时额外校验其 `runtimeVersion` 与实际输出完全一致。
  - 补充单测：`MacUpdatePackageTests`、`quotabar-updater/tests/updater_tests.rs` 与 `scripts/test-macos-standalone-install.py` 均新增高版本 SemVer（`0.179.0`）放行、畸形/空值/后缀拒绝以及双身份校验测试。

#### 2. 验证证据与未运行项

- **已完成（本机 macOS）**：
  - `./governance doctor`（`hooks=active`）；
  - `./governance check all` 全绿通过（`check-fast`、`check-rust` 含 `quotabar-updater` 双身份与运行时 SemVer 单测、`QuotaCoreTests` + `CodexQuotaTests` 全量 Swift 单测、`test-macos-standalone-install.py` 15 项、`test-macos-startup-cleanup.py` 3 项、`test-signing-identity.sh`）。
- **待运行 / CI 跟进**：
  - GitHub Actions 双端 CI（macOS + Windows 含真实 `.NET` `PEReader`/`MetadataReader` 解析 `QuotaBar.dll` + Governance）将在推送 PR 后全程跟进至全绿；
  - 物理 Windows 11 设备 `v1.7.0` → `v2.0.0` 在线升级实测待双端 CI 绿灯后执行（不以 CI 替代实机验收）。
- **看板限制说明**：当前仓库不含 `.project-board/board.md` 且本会话未提供进度看板工具，已直接在本路线图记录状态与证据，未手工生成看板文件。

### 2026-12-06 方案 A Rust 重构 — Phase 4（Windows 原生 Rust/Win32 UI 重写与 .NET 下线）

在已合入 `main`（`b5adc73`，PR #99）的 Phase 3 之上，完成 Phase 4 核心交付：以纯 Rust + `windows-sys` 原生 Win32 客户端 `quotabar-win` 完整重写 Windows 客户端并彻底下线 `windows/` C#/.NET 10 工程，保持 `QuotaBar.exe`、`setup/QuotaBar.Setup.exe`、`%LOCALAPPDATA%\QuotaBar` 数据目录（及 macOS `CodexUsageSidebar` 兼容常量）、偏好/消息历史/Bark（`bark-deliveries.json`）/通知矩阵/更新通道 JSON Schema、Windows Credential Manager 键名（`QuotaBar/Bark/DeviceKey` / `UserName = QuotaBar`）、`HKCU\...\Run\QuotaBar` 注册表自启动键名、以及应用内更新握手协议 100% 向后兼容；保持 `rust/rust-toolchain.toml` 固定为 Rust `1.100.1`，严格零 `.NET`、零 `tokio`、零 Electron/WebView2 依赖，不修改 `version.txt` 或产品版本号。

#### 1. `quotabar-win` 原生 Rust/Win32 架构与功能对齐

- **跨平台安全核心层（全模块 `unsafe_code = "deny"`，macOS 与 Windows 双端跑 `cargo test`）**：
  - `paths.rs`：冻结 Windows 1.x 向后兼容路径（`%LOCALAPPDATA%\QuotaBar`、`%LOCALAPPDATA%\Programs\QuotaBar`、`CodexHome`、`Updates`、`bark-deliveries.json`、`updates.json`、`standalone-state.txt`、`shutdown-state.txt`）与基于 `PROVENANCE.json` / `package.json` 的版本身份解析（`InstalledVersionInfo`）。
  - `health.rs`：CLI 参数解析（`--quit`、`--update-health <job-dir> <nonce>`）、更新后健康确认回执写入（`health.json`）、120s 单调时钟助手就绪等待（`wait_for_helper_readiness`）以及兼容 `test-windows-standalone-startup.py` 的 PascalCase 诊断输出。
  - `secrets.rs`：可注入的 `BarkSecretStore` 抽象（无明文落盘回退），Windows 生产端直连 Credential Manager。
  - `notifications.rs`：零 FFI 直连 `quotabar-policy` / `quotabar-store` / `quotabar-runtime::RestrictedHttpClient`，实现通知策略矩阵、消息中心持久化（含单条/全部已读、单条删除、清理已读）、角色气泡队列与环境门控、经验/情绪/低额动态阈值/Bank 到期提醒与后台 Bark 推送。
  - `updates.rs`：零 FFI 直连 `UpdateFeed`（ETag/304、24h 周期与指数退避）、`BetaConsent` 二次确认与挂起/关闭状态机、`UpdateDownloadCache`（Range 断点续传/SHA-256 校验）、`verify_package`、`job.json` 落盘与 `QuotaBar.Setup.exe update` 120s `ready.json` → `handoff.json` 完整交接。
  - `view_model.rs` & `coordinator.rs`：`AppCoordinator` 集中驱动全部命令与 `AppServerClient` 事件路由，导出严格可 `PartialEq` 比对的 `FloatingRenderState` / `TrayRenderState` / `DetailRenderState` / `BubbleRenderState` / `SettingsRenderState` 视图模型（实现**无状态变化零无效重绘**）。
- **Win32 隔离边界层（仅 `#[cfg(windows)] pub mod win32` 局部允许 `unsafe`，逐块附 `// SAFETY:` 注释）**：
  - `win32/mod.rs`：Per-Monitor V2 DPI 感知、单实例命名互斥锁（`Local\QuotaBar.Standalone`）、命名自动重置事件（`Local\QuotaBar.Shutdown` / `Local\QuotaBar.ShowSettings`）唤醒与优雅退出、`AppServerClient` + Windows Job Object 进程树托管、`TaskbarCreated` 托盘自愈及锁屏/休眠/主题/显示变化监听。
  - `win32/tray.rs`：`Shell_NotifyIconW` 托盘图标、动态提示、系统气球通知与完整三语右键菜单（额度详情、刷新、消息提醒未读数、显示悬浮按钮、检查更新、官方网站、登录/重载运行时、设置、退出）。
  - `win32/dib.rs` & `win32/floating.rs`：32 位预乘 BGRA DIB + `UpdateLayeredWindow` 无焦点透明置顶悬浮条（`WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST`），支持状态差异重绘、Per-Monitor DPI、4px 拖拽阈值与坐标持久化、透明度 0% 时保持 `alpha=2` 可命中底色、悬停 `×` 关闭按钮与 `QuotaColorScale` 色阶。
  - `win32/detail.rs`：附着式详情卡弹窗（5h/7d 进度条与色阶、7 天 Token 用量柱状图、倒计时、Bank 权益明细、滚轮滚动、底部拖拽调高并持久化、底栏账户/Tibo/GitHub/设置入口，以及仅在弹窗可见时挂载的 `WH_MOUSE_LL` 外部点击收起钩子）。
  - `win32/bubble.rs`：由 `NotificationBubbleLayout::place` 定位的角色通知气泡（类别标签、角色图标、主操作与“知道了”确认按钮）。
  - `win32/messages.rs`：基于原生虚拟列表 `SysListView32`（`LVS_OWNERDATA` + `LVN_GETDISPINFOW`）的消息中心窗口，O(1) 流畅展示 10,000+ 条历史记录，支持未读计数、单条/全部标为已读、单条删除、清理已读与存储故障重试。
  - `win32/settings.rs`：完整 5 页设置窗口（账户与额度、显示与登录自启动、提醒策略矩阵与动态阈值、Bark 手机推送与安全密钥显隐/测试、关于应用含版本/更新操作/二次 `MessageBoxW` Beta 确认/GitHub/问题反馈/官方网站入口）。
  - `win32/credentials.rs` & `win32/platform.rs`：`CredReadW`/`CredWriteW`/`CredDeleteW`（退出前挥发性清零敏感缓冲）、`HKCU\...\Run\QuotaBar` 注册表自启动、深色主题检测与 `ShellExecuteW` 安全链接打开。
  - **原生 PE32+ `RT_VERSION` 身份嵌入与校验**：在 `quotabar-win/build.rs` 与 `quotabar-updater/build.rs` 使用零第三方依赖纯 Rust 生成 `.res` 资源（嵌入 `VS_VERSION_INFO`、`PerMonitorV2` + Common Controls v6 清单与 `QuotaBar.ico`），并在 `quotabar-updater::pe_identity` 新增安全纯 Rust PE `.rsrc` `RT_VERSION` 解析器——兼容校验旧版 `.NET` `QuotaBar.dll` 及新版原生 Rust `QuotaBar.exe`（无任何 `.dll`）。

#### 2. 打包、CI 切换与 `.NET` 工程彻底下线

- 彻底移除 `windows/` C#/.NET 解决方案与全部 8 个 `.csproj` 工程（`QuotaBar.Core`、`QuotaBar.Windows`、`QuotaBar.Setup`、`QuotaBar.Core.Tests`、`QuotaBar.Windows.Tests`、`BarkPortable.Tests`、`TactilePortable.Tests`、`QuotaBar.IdentityFixture`/`Mismatch`），静态图标与通知角色素材迁移至 `rust/crates/quotabar-win/assets/`。
- 更新 `scripts/build-windows-standalone.py`（仅调用 `cargo build --locked --release --bin QuotaBar --bin quotabar-setup`，打包原生 `QuotaBar.exe` + `setup/QuotaBar.Setup.exe` + `assets/` + `runtime/codex.exe`）、`scripts/verify-windows-standalone.py`（强制断言包内零 `.dll` 文件）、`scripts/test-windows-standalone-startup.py`（增加冷启动耗时与进程工作集内存实测输出）、`scripts/validate-standalone-repo.py`（断言 `windows/` 已彻底下线）、`.governance/project/check-full` / `check-local`、`scripts/test-development-sync.py`、以及 `.github/workflows/{ci,governance,publish-platform}.yml`（全面移除 `actions/setup-dotnet` 与 `.NET` 测试步骤）。

#### 3. Windows 体积与启动/内存实测对比（GitHub Windows CI 实测，来源提交 `5d101f2`，CI 运行 `47645371191` / 作业 `146068970433`）

| 指标 | 基线（`v1.7.0` .NET 10） | Phase 1（仅 Setup Rust 化） | Phase 4（全原生 Rust/Win32 实测） | 变化说明 |
| --- | --- | --- | --- | --- |
| Windows 主程序（`QuotaBar.exe`） | 自包含 `.NET 10`/WPF（含大量运行时 `.dll`） | 自包含 `.NET 10`/WPF | **`1,673,728 B`（`1.60 MiB`）** | 彻底消除 `.NET 10` 运行时与全部 `.dll`（包内零 `.dll`） |
| Windows 安装更新助手（`setup/QuotaBar.Setup.exe`） | 自包含 `.NET 10` 第二份运行时 | `547,328 B`（`0.52 MiB`） | **`648,704 B`（`0.62 MiB`）** | 嵌入 `VS_VERSION_INFO`、清单与 `QuotaBar.ico` |
| 内置 `runtime/codex.exe`（`0.144.1`） | 官方 x64 PE | 官方 x64 PE | **`341,200,688 B`（`325.39 MiB` 未压缩）** | 占总未压缩载荷 >99.3%（`QuotaBar.exe` + `Setup.exe` 仅 `2.22 MiB`） |
| Windows 独立压缩包（`.zip`） | `247,461,004 B`（`236.00 MiB`） | `211,666,320 B`（`201.86 MiB`） | **`138,393,945 B`（`131.98 MiB`）** | 较 `v1.7.0` 削减 **`-104.02 MiB`（`-44.1%`）**；较 Phase 1 削减 **`-69.88 MiB`（`-34.6%`）** |
| Windows CI 隔离冷启动耗时（至 `phase=NeedsLogin`） | — | — | **`3.812 s`**（含官方 `codex.exe` 握手） | `test-windows-standalone-startup.py` 实测 |
| Windows CI 进程内存：`QuotaBar.exe` | — | — | **Private `3.68 MiB`**（`3,858,432 B`）/ WorkingSet `23.96 MiB`（`25,124,864 B`） | 纯原生 Win32 + DIB，零 CLR/WPF 托管堆 |
| Windows CI 进程内存：`codex.exe` 子进程 | — | — | Private `13.08 MiB`（`13,713,408 B`）/ WorkingSet `32.63 MiB`（`34,217,984 B`） | 受 Windows Job Object 进程树托管，退出零残留 |

#### 4. 验证状态、未运行项与发布准备清单

- **已完成（本机 macOS）**：
  - `./governance doctor`（`hooks=active`）；
  - `./governance check all` 全绿通过（含 `check-fast`、`check-rust` **87 项** Rust 测试零告警全通含 `quotabar-win` 6 项端到端/脏区/万级消息测试与 `quotabar-updater` 原生 PE `RT_VERSION` 校验测试、macOS **415 项** Swift 测试、安装/清理/签名测试）；
  - 因彻底清理 `.NET` 依赖，本机 macOS 现已可直接运行完整 `./governance check local` / `./governance check sync`（标准 `git push`，无需草稿绕过）。
- **已完成（GitHub 双端 CI，来源提交 `5d101f2`）**：
  - **Windows 作业（`windows-latest`，CI 运行 `47645371191` / 作业 `146068970433`）全绿**：
    - `check-fast` 与 `check-rust`（`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 共 **88 项** Rust 测试零告警全通，含 `quotabar-win` 7 项含 Windows 边界测试）；
    - `build-windows-standalone.py`（纯 Cargo 编译 `QuotaBar.exe` `1.60 MiB` + `quotabar-setup.exe` `0.62 MiB`，打包 `131.98 MiB` 独立 ZIP）与 `verify-windows-standalone.py`（断言零 `.dll` 文件、PE x64、runtime 摘要、来源与校验和全通）；
    - `test-windows-standalone-startup.py`（`3.812 s` 达成 `phase=NeedsLogin`，`QuotaBar.exe` Private `3.68 MiB` / WorkingSet `23.96 MiB`，`--quit` 优雅退出且 `codex.exe` 子进程零残留）；
    - `test-windows-standalone-install.py`（真实安装、COM 开始菜单快捷方式、升级、回退、卸载、用户数据保留全通）；
    - `test-windows-in-app-update.py` 全部 **9 种**应用内更新 E2E 模式（`receipt-failure`、`cancel`、`happy`、`rollback`、`corrupt`、`expired`、`beta-happy`、`beta-denied`、`beta-revoked`）基于新原生 Rust `QuotaBar.exe` 全部绿灯通过。
  - **macOS 与 Governance 作业**：`macOS build and verification`（`./governance check all` + 15 个原生更新助手场景 + 独立 DMG 打包与启动烟测）与 Governance 策略/工程校验全部通过。
- **未运行项（不以 CI 结果替代实机验收）**：
  - Windows 11 物理机实机验收（高 DPI / 多屏拖拽与位置持久化、系统托盘菜单与悬浮条交互、真实 OAuth 登录与刷新、Windows Credential Manager Bark 推送实发、覆盖安装既有 1.x 数据迁移与在线升级回退验收）；
  - macOS 物理机完整 OAuth 实机验收（待 Phase 4 PR #100 合入后与 Release Please 发布流水线一并执行）。
- **看板限制说明**：当前仓库不含 `.project-board/board.md` 且本会话未提供进度看板工具，已直接在本路线图记录状态与证据，未手工生成看板文件。

### 2026-12-06 方案 A Rust 重构 — Phase 3（Runtime 与 FFI 桥接，macOS AppKit 无感切核）

在已合入 `main`（`63d7c47`，PR #98）的 Phase 2 之上，完成 Phase 3 核心交付：落地 `quotabar-runtime` 与手写稳定 C ABI `quotabar-ffi`，并将 macOS `QuotaCore` / `CodexQuota` 底层模型、策略、存储、运行时与受限 HTTPS 网络层平滑切换至 Rust 核心，保持 Swift + AppKit UI、用户数据目录（`CodexUsageSidebar`）、Bundle ID（`com.jace.codex-quota`）、偏好/消息历史/Bark JSON Schema 与 macOS Keychain 键名 100% 向后兼容；保持 `rust/rust-toolchain.toml` 固定为 Rust `1.100.1`，严格零 `tokio` 依赖，不修改产品版本或 `version.txt`。

#### 1. 架构实现与向后兼容契约

- **`crates/quotabar-runtime`（零 `tokio`，基于 `std::thread` + `std::sync::mpsc` + OS 原生 TLS）**：
  - **`codex 0.144.1 app-server` stdio JSON-RPC 客户端与确定性协议状态机（`protocol.rs`、`client.rs`）**：完整对齐 `native/Sources/CodexQuota` 与 `windows/QuotaBar.Core` 的握手（`initialize` / `initialized`）、请求序号、并发读合并（`rateLimits` / `tokenUsage` / `account/read`）、流式通知增量合并（不回退更新鲜通知并排队后续重读）、登录/登出防串数据抑制、20s 请求超时探测与失败回调。
  - **进程树生命周期管理与有界退避重启（`process_tree.rs`、`client.rs`）**：全部 `unsafe` 集中隔离于 `process_tree.rs` 并附 `// SAFETY:` 注释——Unix 使用 `setpgid(0, 0)` + `SIGTERM` → `SIGKILL` 进程组终止，Windows 使用 `CREATE_NO_WINDOW` + `CreateJobObjectW`（`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`）与 `TerminateJobObject` 确保关闭/崩溃后零僵尸 `codex` 子进程；剥离 `OPENAI_API_KEY` / `CODEX_API_KEY`（除非显式覆写）并支持有界指数退避重连。
  - **受限同步 HTTPS 适配器（`http.rs`）**：引入极简同步 `ureq 3`（`default-features = false, features = ["native-tls-no-default"]`，macOS 复用 `Security.framework` / Windows 复用 `SChannel`，零 `tokio`），严格执行禁止自动重定向（`max_redirects = 0`）、前置 `Content-Length` + 流式双层响应体字节上限、明确连接/读/总超时、零自动重试、默认仅允许 HTTPS（仅测试显式开启 loopback HTTP），并实现 `UpdateFeed`（ETag/304）、Bark 推送、GitHub Release 元数据与受信任重定向校验 + Range 断点续传/416 回退/SHA-256 校验下载。
- **`crates/quotabar-ffi`（稳定手写 C ABI 静态库，零 UniFFI proc-macro 依赖）**：
  - 导出 28 个稳定 C ABI 符号（`quotabar_ffi_abi_version`、`quotabar_ffi_string_free`、通用 JSON-DTO 调度 `quotabar_ffi_invoke` 及 `InstanceLock`、`DownloadCache`、`Protocol`、`RuntimeClient`（含 C 回调）、`WarningEngine`、`ExperienceEngine`、`PresentationState`、`MessageCenterStore`、`BarkDeliveryStore` 不透明句柄与显式释放函数）。
  - 全部 `unsafe` 严格隔离于 `quotabar-ffi/src/abi.rs`，逐块标注 `// SAFETY:`，全入口防御空指针并通过 `std::panic::catch_unwind` 阻断 panic 跨 FFI 边界。
  - 受检 C 头文件与模块映射位于 `rust/crates/quotabar-ffi/include/{quotabar_ffi.h,module.modulemap}` 并同步至 `native/Sources/CQuotaBarFFI/include/`，已接入 `scripts/validate-standalone-repo.py` 强制一致性校验。
- **macOS AppKit 无感切核与重复 Swift 清理**：
  - 新增 `scripts/build-rust-ffi.sh` 与 `native/Sources/CQuotaBarFFI/`，将 `native/Package.swift`、`scripts/build-macos-standalone.sh`（增加 `-Xlinker -dead_strip` 与打包前 `strip` 裁减静态库未引用符号）、`scripts/test-macos-in-app-update.py`、`.governance/project/check-rust` 及 `.github/workflows/publish-platform.yml` 完整接入 `libquotabar_ffi.a` 构建与链接。
  - 新增 `native/Sources/QuotaCore/RustFFIBridge.swift`（284 行）作为薄 FFI 桥接层；将 `QuotaCore` 41 个文件中的重复业务实现（模型解码、三语本地化、格式化、颜色/布局/交互计算、预警/体验/消息中心/通知矩阵/更新源/受信任发布策略、本地持久化与单实例锁、JSON-RPC 与 `AppServerClient` 子进程管理，以及 `CodexQuota` 中 `BarkPushClient` / `QuotaUpdateController` 生产网络请求）平滑切换至 `quotabar-ffi`，净清理重复 Swift 业务逻辑 `3,189` 行（43 文件合计 `+2,482 / -3,189`，`native/Sources/**/*.swift` 总行数由基线 `11,975` 降至 `11,552`；例如 `QuotaLocalization.swift` 由 428 行精简至 110 行，`JSONRPC.swift` 删除 `ProcessLineTransport`）。
  - 保持全部既有 `QuotaCoreTests` + `CodexQuotaTests` 接口与测试夹具完整覆盖，并新增 `RustFFIBridgeTests`（3 项），同时修正 `quotabar-model` 中 IEEE-754 `i64::MAX as f64` 精度溢出边界。

#### 2. macOS 切核前后体积、冷启动与内存实测对比（2026-12-06，Apple M4 Pro / macOS 27.0）

| 指标 | Phase 0 基线（`de41c68` / `v1.7.0`） | Phase 3 切核实测（`-dead_strip` + `strip`） | 变化说明 |
| --- | --- | --- | --- |
| `CodexQuota` 主程序体积（签名后） | `3,937,192 B`（`3.75 MiB`） | `5,236,128 B`（`4.99 MiB`） | `+1.24 MiB`（静态链接完整 Rust 核心 + `ureq`/TLS；未 `strip` 前为 `9.93 MiB`，经 `strip` 削减 `50%`） |
| `QuotaBarUpdater` 更新助手体积（签名后） | `2,222,880 B`（`2.12 MiB`） | `4,202,128 B`（`4.01 MiB`） | `+1.89 MiB`（当前仍通过 `QuotaCore` 链接 `libquotabar_ffi.a`） |
| `CodexQuota_CodexQuota.bundle` 资源包 | `7,064 KiB`（`6.90 MiB`） | `7,064 KiB`（`6.90 MiB`） | `0 B`（无变化） |
| `QuotaBar.app` 展开包总体积 | `267,448 KiB`（`261.2 MiB`） | `270,648 KiB`（`264.3 MiB`） | `+3.1 MiB`（`+1.2%`，内嵌 `Helpers/codex` 仍占 `246.9 MiB`） |
| macOS 独立安装映像（`.dmg`） | `117,693,711 B`（`112.2 MiB`，`v1.7.0`） | `119,543,646 B`（`114.0 MiB`） | `+1.76 MiB`（`+1.57%`） |
| 隔离冷启动：首次写入 `standalone-state.txt`（3 次中位数） | `2.946s`（`3.121 / 2.946 / 2.877s`） | `3.084s`（`2.211 / 3.503 / 3.084s`） | `+0.138s`（与 ad-hoc 签名首次启动抖动持平） |
| 隔离冷启动：至 `phase=needsLogin`（含 Rust `codex app-server` 握手，3 次中位数） | `3.030s`（`3.416 / 3.030 / 2.974s`） | `3.172s`（`2.301 / 3.604 / 3.172s`） | `+0.142s`（握手增量 `0.088–0.101s` 与基线 `0.084–0.097s` 一致） |
| 冷启动即时 RSS：`CodexQuota`（`needsLogin + 0.5s`，3 次中位数） | `137.6 MiB`（`140,944 / 146,192 / 133,712 KiB`） | `146.5 MiB`（`150,576 / 149,984 / 145,600 KiB`） | `+8.9 MiB`（Rust 线程与 FFI 常驻工作集） |
| 冷启动即时 RSS：`codex` 子进程（3 次中位数） | `48.2 MiB`（`49,264 / 49,392 / 49,456 KiB`） | `48.4 MiB`（`49,616 / 49,568 / 49,504 KiB`） | `+0.2 MiB`（基本持平） |

#### 3. 验证状态与 Phase 4 衔接说明

- **已完成（本机 macOS）**：
  - `./governance doctor`（`hooks=active`）；
  - `./.governance/project/check-rust`（`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 共 **81 项** Rust 测试零告警全通：`quotabar-model` 17 项、`quotabar-policy` 24 项含 12 组契约夹具、`quotabar-store` 9 项、`quotabar-runtime` 13 项含假 `codex app-server` stdio 握手/退避重启/强杀与回环受限 HTTP 安全测试、`quotabar-updater` 11 项、`quotabar-ffi` 6 项含头文件符号校验/空指针防御/C 回调运行、`quotabar-win` 1 项）；
  - `./.governance/project/check-fast` 全通（含 `validate-standalone-repo.py` 新增 C ABI 头文件同步校验、`test-development-sync.py` 16 项及全部脚本测试）；
  - macOS 全量 Swift 测试 **415 项**全通（`QuotaCoreTests` 223 项 + `CodexQuotaTests` 192 项，0 失败）；
  - `scripts/test-macos-standalone-install.py`（14 项）、`scripts/test-macos-startup-cleanup.py`（3 项）、`tests/test-signing-identity.sh`、`/usr/bin/python3 scripts/test-macos-in-app-update.py`（15 个更新事务场景）全通；
  - `scripts/build-macos-standalone.sh` Release 候选构建、深层签名校验、`scripts/test-macos-standalone-startup.py`（独立包隔离启动 + 官方 `codex-cli 0.144.1` 握手 + 优雅退出）与 DMG 校验全通；
  - 本机无 `.NET 10 SDK`，Windows 原生 Rust/Job Object/SChannel 编译与 `.NET 10` 全套验证交由 GitHub 双端 CI 执行。
- **Phase 4（`quotabar-win` 原生 Win32 UI 重写与 `.NET` 下线）前置注意事项**：
  1. `quotabar-runtime` 的 Windows Job Object（`process_tree.rs`）与 `ureq` + `SChannel`（`http.rs`）已就位，Phase 4 的 `quotabar-win` 可直接以 Rust crate 形式零 FFI 开销消费 `quotabar-model` / `quotabar-policy` / `quotabar-store` / `quotabar-runtime`；
  2. macOS 端 `QuotaBarUpdater` 当前仍依赖 `QuotaCore`（进而静态链接完整 `libquotabar_ffi.a`）；若后续希望进一步压缩 `QuotaBarUpdater`（`4.01 MiB`）与 `CodexQuota`（`4.99 MiB`）体积，可在 Phase 5 将 `quotabar-ffi` 按 feature 拆分或让 `QuotaBarUpdater` 直接复用 `quotabar-updater`；
  3. 本机 macOS 27 下使用 Homebrew/Miniconda Python 3.13 运行 `test-macos-in-app-update.py` 的 `interrupted` 模式时，`shutil.copytree` 跨 `.app` 复制 `com.apple.provenance` xattr 可能触发 macOS App Management `EPERM`，系统 `/usr/bin/python3` 及 CI 环境无此问题；
  4. 本机未运行真实已登录 OAuth 账号实机刷新验证（避免触碰真实用户凭据），也不以 CI 结果替代 Windows 11 物理设备实机验收。
- **待完成**：推送分支 `codex/feat/rust-runtime-ffi-phase3`、开启 PR 并盯至 GitHub macOS & Windows 双端 CI + Governance 8/8 绿灯就绪，待审阅合入后启动 Phase 4。
- **看板限制说明**：当前仓库不含 `.project-board/board.md` 且本会话未提供进度看板工具，已直接在本路线图记录状态与证据，未手工生成看板文件。

### 2026-12-06 方案 A Rust 重构 — Phase 2（核心纯逻辑与持久化 Rust 化）

在已合入 `main`（`0adfe04`，PR #97）的 Phase 1 之上，完成 Phase 2 核心交付：将领域模型、纯业务策略引擎与向后兼容本地持久化完整迁移至 Rust（`quotabar-model`、`quotabar-policy`、`quotabar-store`），保持 `rust/rust-toolchain.toml` 固定为 Rust `1.100.1`、零新增第三方依赖（复用 `serde` / `serde_json` / `sha2`，严禁 `tokio`）、三个核心 crate 全量零 `unsafe`（`unsafe_code = "deny"`），不修改产品版本或 `version.txt`，不破坏既有 macOS Swift 与 Windows `.NET 10` 代码与契约。

#### 1. 架构实现与向后兼容契约

- **`crates/quotabar-model`（零 I/O、零 `unsafe`）**：
  - 冻结兼容标识与产品常量：`compat`（`CodexUsageSidebar`、`com.jace.codex-quota`、Keychain/Credential Manager 键名、schema=1）、`product_links`（官网 `https://jacehwang.github.io/QuotaBar/`、仓库、Issues、更新源、Tibo X 主页）、`ProductVersion`（stable/beta 排序）、`ProductIdentity`（release 与 local-development-candidate 来源校验）。
  - 确定性时间与模型：`UtcTimestamp`（RFC 3339 编解码 + 兼容 Swift `JSONEncoder` Apple Reference Date 浮点秒解码）、`TimeZoneOffset`、公历转换、`AllowanceSnapshot` / `QuotaWindowSnapshot` / `BankResetSummary` / `TokenUsageSnapshot` / `AccountIdentity` 及 `RateLimitDecoder` / `TokenUsageDecoder` / `TokenUsageWindow` / `AccountIdentityDecoder`。
  - 三语本地化与展示计算：`CodexLanguageResolver`、`QuotaLocalization`（`zh-CN` / `zh-TW` / `en`）、`QuotaColorScale`（HSB 4 段渐变与插值）、`QuotaCountdownSegmenter`、`QuotaResetCountdownFormatter`、`RelativeIntervalFormatter`、`ResetFormatter`、`QuotaDetailFormatter`。
  - 交互状态机与几何布局：`QuotaDetailInteractionState`、`TrayClickGate`、`QuotaDetailLayout`、`AttachedPanelLayout`、`NotificationBubbleLayout`、`WorkArea`。
- **`crates/quotabar-policy`（零 I/O、零 `unsafe`）**：
  - 完整落地全部纯业务引擎：`RefreshState`（60s 稳态刷新 + 15s→300s 指数退避）、`QuotaWarningEngine`（多级动态阈值 + 兼容旧标量阈值、固定锚点漂移保护、15s~120s 恢复重装填）、`NotificationPolicy` / `NotificationPolicyMigration` / `NotificationDeliverySnapshot`（只收紧不扩张资格快照）、`NotificationPresentationState` / `ExperienceNotificationQueue` / `ExperienceCopy`、`MessageCenterRules`（不可变快照合并、渠道并集、字段边界校验与确定性排序）、`QuotaExperienceEngine`（情绪判定、双确认恢复、SHA-256 Bank 到期分阶段回执与待基线抑制）、`BarkPayload` / `BarkResponse`（设备 key 校验、3000 字节字素簇安全截断、HTTP/JSON 分类）、`UpdateFeed` / `UpdateReminderPolicy`、`TrustedUpdateRelease`（受信任发布与 CDN 重定向校验）以及 `BetaConsent`（二次确认与停用挂起状态机）。
- **`crates/quotabar-store`（全库零 `unsafe`、`unsafe_code = "deny"`）**：
  - 100% 兼容 1.x 数据目录 `CodexUsageSidebar` 与全部既有文件名及双端 JSON Schema（同时兼容 Windows PascalCase + RFC 3339/整型枚举与 macOS Swift camelCase + Apple Reference Date 时间戳）。
  - 原子写入（新建临时文件 + `sync_all()` + 原子 `rename`）与 Windows `ERROR_INVALID_HANDLE (0x80070006)` 专用兼容回退：仅对 `0x80070006` 触发 `.backup` 备份 + 复制写入 + 失败回滚；若回滚也失败则锁定 `recovery_required`（`update-channel.json` 额外落盘 `.recovery-required` 事务标记）并在重试与重启后拒绝覆盖唯一有效 `.backup`；无关错误（如 `0x80070005` / `0x80070020`）绝不绕过。
  - 完整交付：`SingleInstanceLock`（Unix `File::try_lock()` / Windows `share_mode(0)` 零 `unsafe`）、`PreferencesStore`、`NotificationPolicyStore`、`QuotaWarningStore`、`QuotaExperienceStore`、`MessageCenterStore`、`BarkDeliveryStore`、`UpdateChannelStore`（实现 `BetaChannelPersistence`）与 `UpdateDownloadCache`（排他 `download.lock`、符号链接/重解析点拦截、SHA-256 校验、旧 GUID 任务目录导入与 64 MiB 磁盘余量检查）。

#### 2. 12 组 `contracts/` 契约夹具全量覆盖清单

`quotabar-policy/tests/contracts.rs` 通过清单元测试断言覆盖 `contracts/` 目录下全部 12 组 JSON 夹具（共 282 项契约断言，无遗漏或静默跳过）：

| # | 契约夹具路径 | 覆盖引擎 | 用例数 | 状态 |
| --- | --- | --- | --- | --- |
| 1 | `contracts/bark/scenarios.json` | `BarkPayload` / `BarkResponse` | 18（3 有效 key + 8 无效 key + 7 响应分类） | 通过 |
| 2 | `contracts/experience/recovery-sequences.json` | `QuotaExperienceEngine` | 7 组多步恢复序列 | 通过 |
| 3 | `contracts/in-app-updates/release-cases.json` | `TrustedUpdateRelease` | 24 组发布/标签/资产安全用例 | 通过 |
| 4 | `contracts/notifications/dynamic-bank-cases.json` | `QuotaExperienceEngine` | 7 组动态 Bank 阈值序列 | 通过 |
| 5 | `contracts/notifications/dynamic-warning-cases.json` | `QuotaWarningEngine` | 15 组动态低额阈值/旧回执迁移/重启序列 | 通过 |
| 6 | `contracts/notifications/matrix-cases.json` | `NotificationPolicy` | 54 组类别×渠道矩阵用例 | 通过 |
| 7 | `contracts/notifications/message-center-cases.json` | `MessageCenterRules` & `MessageCenterStore` | 3 条持久化记录（加载、不可变合并、排序、已读） | 通过 |
| 8 | `contracts/notifications/migration-cases.json` | `NotificationPolicyMigration` | 128 组旧偏好组合迁移用例 | 通过 |
| 9 | `contracts/notifications/presentation-sequences.json` | `NotificationPresentationState` | 2 组显隐队列用例 | 通过 |
| 10 | `contracts/notifications/warning-cases.json` | `QuotaWarningEngine` | 22 组标量预警/重装填/重启序列 | 通过 |
| 11 | `contracts/rate-limits/read-response.json` | `RateLimitDecoder` / `QuotaObservation` | 1 组完整双周期+Credits+Bank 响应 | 通过 |
| 12 | `contracts/rate-limits/updated-notification.json` | `RateLimitDecoder` | 1 组增量更新通知 | 通过 |

#### 3. 1 万条消息历史压测与 Windows `0x80070006` 恢复回归实测

- **10,000 条消息历史压测（`stress_ten_thousand_message_history_round_trip`，Apple M4 Pro 本机实测）**：
  - 落盘文件大小：`2,093,415 B`（约 `2.00 MiB`，10,000 条完整记录无裁剪，无遗留 `.tmp`）；
  - Release 模式：10,000 条原子写入 `37ms`、500 条重复捕获去重与渠道合并写回 `21ms`、全量解析校验排序重载 `11ms`、全部标为已读并写回 `16ms`；
  - Debug 模式：写入 `112ms`、500 条去重合并 `81ms`、重载 `56ms`、全部已读 `81ms`。
- **Windows `ERROR_INVALID_HANDLE (0x80070006)` 恢复与防覆盖回归**：
  - 覆盖 `PreferencesStore`、`MessageCenterStore`、`NotificationPolicyStore`、`QuotaWarningStore`、`QuotaExperienceStore`、`BarkDeliveryStore` 与 `UpdateChannelStore` 全部 7 个持久化存储；
  - 验证：正常原子写不创建 `.backup`；`0x80070006` 触发备份与兼容写并保留上一版 `.backup`；`0x80070005`/`0x80070020` 等无关错误不走兼容路径；半写损坏自动由 `.backup` 恢复；写与恢复均失败时锁定重试并阻断重启后的新实例覆盖 `.backup`；`UpdateChannelStore` 保留 `.recovery-required` 标记使未提交的有效 JSON 也不会误启用 Beta。

#### 4. 验证状态与下一步

- **已完成（本机 macOS）**：
  - `./governance doctor`（`hooks=active`）；
  - `./.governance/project/check-rust`（`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 共 64 项测试零告警全通：`quotabar-model` 17 项、`quotabar-policy` 24 项含 12 组契约夹具、`quotabar-store` 9 项、`quotabar-updater` 11 项、`quotabar-runtime`/`quotabar-ffi`/`quotabar-win` 各 1 项）；
  - `cargo build --locked --workspace --release` 与 `--release` 10,000 条消息压测通过；
  - `./.governance/project/check-fast` 全通；
  - macOS Swift 单元测试 192 项、`scripts/test-macos-standalone-install.py`（14 项）、`scripts/test-macos-startup-cleanup.py`（3 项）与 `tests/test-signing-identity.sh` 全通；
  - 本机无 `.NET 10 SDK`，Windows 原生编译/测试及双端全量 CI 交由 GitHub CI 验证。
- **待完成**：推送分支 `codex/feat/rust-core-phase2` 并等待 GitHub macOS & Windows 双端 CI + Governance 全部绿灯后待审阅合入，随后进入 Phase 3（`quotabar-runtime` + `quotabar-ffi` + macOS AppKit 无感切核）。
- **看板限制说明**：当前仓库不含 `.project-board/board.md` 且本会话未提供进度看板工具，已直接在本路线图记录状态与证据，未手工生成看板文件。

### 2026-12-06 方案 A Rust 重构 — Phase 1（Windows 安装更新助手 Rust 化）

在已合入 `main`（`5c1dd90`）的 Phase 0 骨架之上，完成 Phase 1 核心交付：以跨平台安全 Rust 库 `quotabar-updater` 与独立原生 Windows 二进制 `quotabar-setup.exe` 替代 Windows 独立包中需要重复携带第二份自包含 `.NET 10` 运行时的 `windows/QuotaBar.Setup`，保持 `rust/rust-toolchain.toml` 固定为 Rust `1.100.1`，不修改产品版本或 `version.txt`，不破坏 `QuotaBar.Windows` 与既有双端契约。

#### 1. 架构实现与向后兼容契约

- **最小化核心依赖（零 `tokio`）**：在 `rust/Cargo.toml` 仅引入 `serde`、`serde_json`、`sha2`、`zip`（`default-features = false, features = ["deflate"]`，纯 Rust 解压，无 C 工具链依赖）及仅限 Windows 目标的 `windows-sys`。
- **`crates/quotabar-updater` 核心库（全库 `unsafe_code = "deny"`）**：
  - `version` / `trusted`：`ProductVersion`（stable/beta 排序与边界）、RFC 3339 时间戳解析/格式化、`TrustedUpdateRelease::parse`（对齐 `contracts/in-app-updates/release-cases.json` 全部用例）、受信任重定向与文件/来源 SHA-256 校验。
  - `package` / `pe_identity` / `staging`：`package.json` 逐文件 SHA-256 清单与未列文件/符号链接/重解析点拒绝、纯安全 Rust ECMA-335 PE/CLI `Assembly` 元数据校验（核验 `QuotaBar.dll` 名称与 `Major.Minor.Build`）、安全 ZIP 解压（路径遍历、大小写冲突重复路径、Windows 保留设备名/ADS、中央目录原始 `external_file_attributes` 符号链接与重解析点拦截、可用磁盘空间校验）、`verify_staged` 与受信任归档一致性复核。
  - `channel` / `legacy`：`update-channel.json` 严格 `schema = 1` 读取、`.recovery-required` / `.backup` 保护与损坏隔离；`~/.codex/config.toml` 既有旧插件 `enabled` 标志原子迁移与恢复。
  - `file_ops` / `installer` / `transaction`：跨进程排他锁（Windows `share_mode(0)` 对齐 C# `FileShare.None`，Unix `File::try_lock`）、Windows 共享/锁定冲突 `0x80070020`/`0x80070021` 有界重试（20 次 × 250ms）与 `ERROR_INVALID_HANDLE` (`0x80070006`) 日志化复制-校验-删除回退、`TransactionInstaller` 原子安装/升级/回退/卸载/中断恢复、`UpdateInstallJob` / `UpdateHandoffReservation` / `run_update_transaction` 完整应用内更新就绪握手与健康失败自动回退。
- **独立 `quotabar-setup.exe` 二进制（`crates/quotabar-updater/src/setup_cli/`）**：
  - 严格对齐原 `windows/QuotaBar.Setup` 全部 CLI 子命令（`install [--candidate folder] [--no-launch]`、`update <job-dir>`、`rollback`、`uninstall`、`recover`）、退出码、活跃目录防护、相对路径继承 CWD 解析、`helper-context.log`、`preparing` 阶段 `failure.json` 落盘、`Local\QuotaBar.Shutdown` 优雅停机、用户数据目录（`CodexUsageSidebar` / `QuotaBar`）零破坏。
  - 全部 Win32/COM FFI 严格隔离于 `#[cfg(windows)] mod win32`（`RtlGetVersion` + `GetNativeSystemInfo` Windows 11 x64 检查、`SHGetKnownFolderPath`、`GetDiskFreeSpaceExW`、`HKCU` Run/Uninstall 注册表、`IShellLinkW` + `IPersistFile` 开始菜单快捷方式、ToolHelp32 进程树停机），每个 `unsafe` 块严格单一操作并附 `// SAFETY:` 注释；采用 `opt-level = "s"`、`lto = "fat"`、`codegen-units = 1`、`strip = true`、`panic = "abort"` 裁剪策略。
- **打包、校验与发布流程接入**：
  - 更新 `scripts/build-windows-standalone.py`：`source_snapshot()` 纳入 `rust/`（排除 `target/`）；使用 `cargo build --locked --release --bin quotabar-setup` 编译并打包至 `QuotaBar/setup/QuotaBar.Setup.exe`（保持与存量 `v1.7.0` 在线升级清单校验、`QuotaBar.Windows` 启动调用、卸载注册表与所有安装/更新 E2E 脚本 100% 兼容），彻底消除 `setup/` 中第二份自包含 `.NET 10` 运行时。
  - 更新 `scripts/verify-windows-standalone.py`：断言 `setup/` 仅包含单个原生 `setup/QuotaBar.Setup.exe`，防止重复 `.NET` DLL 回流。
  - 更新 `.github/workflows/publish-platform.yml`：Windows 发布作业补充 Rust 工具链就位步骤；保留既有 `windows/QuotaBar.Setup` 工程以兼容现有 `.governance/project/check-full` / `check-local` 与 `QuotaBar.Windows`（待 Phase 4 统一替换）。

#### 2. 验证状态与体积对比

| 指标 | 基线（`v1.7.0` 公开包） | Phase 1 实测（CI `47612541927` / 提交 `3f61b9d`） | 变化 |
| --- | --- | --- | --- |
| Windows 安装更新助手（`setup/`） | 自包含 `.NET 10` `QuotaBar.Setup`（携带第二份完整 `.NET 10` 运行时 DLL） | 单个原生 Rust `quotabar-setup.exe`（打包路径 `setup/QuotaBar.Setup.exe`）：`547,328 B`（`0.52 MiB`） | 彻底消除第二份 `.NET 10` 运行时 |
| Windows 独立压缩包（`.zip`） | `247,461,004 B`（`236.00 MiB`） | `211,666,320 B`（`201.86 MiB`） | **`-35,794,684 B`（`-34.14 MiB` / `-14.46%`）** |

- **已完成（本机 macOS）**：
  - `./governance doctor`（`hooks=active`）；
  - `./.governance/project/check-rust`（`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 共 17 项测试：7 项 crate 单测 + 10 项 `quotabar-updater` 跨平台集成测试覆盖发布夹具、PE 元数据、ZIP 安全、channel/legacy、共享冲突重试、`ERROR_INVALID_HANDLE` 事务恢复及应用内更新全路径 E2E，全部零告警通过）；
  - `cargo build --locked --workspace --release` 通过；
  - `./.governance/project/check-fast`（仓库治理、宿主隔离、update-feed 14 项、pages-site 6 项、release-tag-routing 4 项、development-sync 16 项、release-ci 10 项全通）；
  - macOS Swift 单元测试 192 项全通、`scripts/test-macos-standalone-install.py`（14 项）、`scripts/test-macos-startup-cleanup.py`（3 项）、`tests/test-signing-identity.sh` 与 `scripts/test-macos-in-app-update.py`（15 个场景）全通；
  - 本机无 `.NET 10 SDK`，`.governance/project/check-full` 中的 `dotnet` 部分与 Windows 原生构建/测试交由 GitHub 双端 CI 执行。
- **已完成（GitHub 双端 CI，来源提交 `3f61b9de62b6bfdbad1bcdad74ef5e336f684682`）**：
  - CI 运行 `47612541927`（PR）/ `47612538708`（push）与 Governance 运行 `47612541947`（PR）/ `47612538717`（push）双端全绿通过（8/8）：
    - **Windows 作业（`windows-latest`）**：`check-fast`、`check-rust`（`fmt` / `clippy -D warnings` / `cargo test --workspace` 共 18 项测试零告警全通，含 `quotabar-win` Windows 边界单测与 10 项 `quotabar-updater` 集成测试）、`.NET 10` `QuotaBar.Core.Tests`、`QuotaBar.Windows.Tests`、`build-windows-standalone.py`（编译 Rust `quotabar-setup.exe` `547,328 B` 并打包出 `211,666,320 B` 候选 ZIP）、`verify-windows-standalone.py`（确认 `setup/` 仅含单个原生 PE x64 `setup/QuotaBar.Setup.exe` 与全量来源/摘要一致）、`test-windows-standalone-startup.py`、`test-windows-standalone-install.py`（安装、COM 开始菜单快捷方式、升级、回退、卸载、用户数据保留）及 `test-windows-in-app-update.py` 全部 9 个模式（`receipt-failure`、`cancel`、`happy`、`rollback`、`corrupt`、`expired`、`beta-happy`、`beta-denied`、`beta-revoked`）全通。
    - **macOS 作业（`macos-26`）**：`./governance check all`（含 Rust、Swift 192 项、.NET 10 Core/Portable 测试与 Windows 工程交叉编译）、`scripts/test-macos-in-app-update.py` 与独立 DMG 候选构建/校验全通。
- **未运行项**：Windows 11 物理设备实机安装/升级/回退验收尚未运行（待后续 Windows 11 实机补充，不以 CI 结果替代实机验收）。
- **下一步**：PR #97 审阅合入 `main` 后，等待主人授权进入 Phase 2（按 `contracts/` 夹具将 `quotabar-model`、`quotabar-policy`、`quotabar-store`、`quotabar-runtime` 核心领域逻辑与存储契约迁移至 Rust）。
- **看板限制说明**：当前仓库不含 `.project-board/board.md` 且本会话未提供进度看板工具，已直接在本路线图记录状态与证据，未手工生成看板文件。

### 2026-12-06 方案 A Rust 重构 — Phase 0（基线测量、Workspace 骨架与治理/CI 接入）

围绕方案 A（Rust 共享核心 + Windows 原生 Rust/Win32 壳 + macOS 保留 Swift/AppKit 薄壳）完成 Phase 0 基础设施落地，基线提交为 `de41c68`（`main`），工作分支为 `codex/refactor/rust-workspace-phase0`。本阶段不修改产品版本、不改动现有 macOS Swift 与 Windows .NET 10 业务逻辑、不改动发布资产。

#### 1. macOS 端基线实测数据（2026-12-06，Apple M4 Pro / macOS 27.0 Build 26A428 / 24 GiB RAM）

| 指标类别 | 实测对象与方法 | 实测结果 |
| --- | --- | --- |
| 常驻运行内存（UI 进程） | 本机运行中 `/Applications/QuotaBar.app`（`1.7.1-beta.2`，来源提交 `dacbfe98`，已连续运行 4 天 12 小时+） | `CodexQuota` `ps` RSS 采样 `43,184–54,032 KiB`（约 `42.2–52.8 MiB`）；`top` `MEM` 约 `77 MiB` |
| 常驻运行内存（采集子进程） | 同上，`Contents/Helpers/codex app-server --stdio`（`codex-cli 0.144.1`） | `codex` `ps` RSS 采样 `21,184–27,712 KiB`（约 `20.7–27.1 MiB`）；`top` `MEM` 约 `30 MiB` |
| 冷启动耗时（隔离未登录态） | 复制 `/Applications/QuotaBar.app` 至临时目录并注入独立 `CFBundleIdentifier` + `CFFIXED_USER_HOME` 连续 3 次实测（不触碰真实用户目录） | 首次写入 `standalone-state.txt`：`3.121s / 2.946s / 2.877s`（中位数 `2.946s`）；至 `phase=needsLogin`（含 `codex app-server --stdio` 握手就绪）：`3.416s / 3.030s / 2.974s`（中位数 `3.030s`） |
| 冷启动即时 RSS（隔离未登录态） | 同上，达到 `phase=needsLogin` 后静置 `0.5s` 采样 3 次 | `CodexQuota`：`140,944 / 146,192 / 133,712 KiB`（中位数 `137.6 MiB`）；`codex`：`49,264 / 49,392 / 49,456 KiB`（中位数 `48.2 MiB`） |
| `de41c68` Swift Release 二进制体积 | `xcrun swift build -c release --arch arm64 --package-path native` | `CodexQuota` `3,937,192 B`（`3.75 MiB`）；`QuotaBarUpdater` `2,222,880 B`（`2.12 MiB`）；`CodexQuota_CodexQuota.bundle` `7,064 KiB`（`6.90 MiB`） |
| macOS `.app` 展开包体积 | 本机 `/Applications/QuotaBar.app`（`1.7.1-beta.2`） | 总计 `267,448 KiB`（`261.2 MiB`），其中内嵌 `Helpers/codex` 占 `247 MiB`（`94.6%`）、`Resources` `8.4 MiB`、`MacOS/CodexQuota` `3.8 MiB`、`Helpers/QuotaBarUpdater` `2.1 MiB` |
| 公开 `v1.7.0` 发布产物对照 | GitHub Release `v1.7.0` 实查 | `codex-quota-v1.7.0-macos-arm64.dmg` `117,693,711 B`（`112.2 MiB`）；`QuotaBar-1.7.0-windows-x64.zip` `247,461,004 B`（`236.0 MiB`，含自包含 `.NET 10`/WPF 与 `codex.exe`） |
| 现有源码规模对照（`de41c68`） | `wc -l` 统计 | `native/Sources/**/*.swift` 共 `11,975` 行；`windows/**/*.cs` 共 `8,382` 行 |

未测项与边界说明：本机无 Windows 11 物理设备，Windows 端冷启动耗时与 RSS 基线尚未在本机实测，待 Windows 实机补充；macOS 隔离冷启动仅测量未登录态至 `phase=needsLogin`，未覆盖真实 OAuth 账号首次联网刷新延迟（避免访问或修改用户真实凭据目录）。

#### 2. Rust Workspace 骨架与 100% 向后兼容契约

- 在 `rust/` 下建立 `rust/rust-toolchain.toml`（固定 `channel = "1.100.1"`、`profile = "minimal"`、`components = ["rustfmt", "clippy"]`）与 `rust/Cargo.toml`（Edition 2024，resolver 3，零第三方依赖、不引入 `tokio`）。
- 建立 7 个最小可编译/可测试骨架 crate：`quotabar-model`、`quotabar-policy`、`quotabar-store`、`quotabar-runtime`、`quotabar-updater`、`quotabar-ffi`（`rlib` + `staticlib`）、`quotabar-win`（Win32 边界严格经 `#[cfg(windows)]` 隔离，确保 macOS 与 Windows 双端均可无警告通过全工作区检查）。
- Workspace Lints：全工作区默认 `unsafe_code = "deny"`、`unsafe_op_in_unsafe_fn = "deny"`、`clippy::all = "deny"`、`clippy::undocumented_unsafe_blocks = "deny"`、`clippy::multiple_unsafe_ops_per_block = "deny"`、`clippy::unwrap_used = "deny"`、`clippy::expect_used = "deny"`、`clippy::panic = "deny"`；仅在 `quotabar-ffi::abi` 与 `#[cfg(windows)] quotabar-win::win32` 边界局部允许 `unsafe_code` 并强制 `// SAFETY:` 注释。
- Release Profile：`opt-level = "s"`（注释预留热点 crate override 入口）、`lto = "fat"`、`codegen-units = 1`、`strip = true`、`panic = "abort"`。
- 100% 向后兼容契约已固化在 `quotabar-model::compat` 与单元测试中：数据目录名 `CodexUsageSidebar`、macOS Bundle ID `com.jace.codex-quota`、macOS Keychain `QuotaBar.Bark` / `device-key`、Windows Credential Manager `QuotaBar/Bark/DeviceKey`（`UserName = QuotaBar`），以及 `notification-policy.json`、`message-center.json`、`bark-delivery.json`、`update-channel.json`、`updates.json` 的 `schemaVersion = 1` 契约。

#### 3. 治理与双端 CI 接入

- 新增 `.governance/project/check-rust`（在 `rust/` 目录内依次执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 并汇总非零退出码），接入 `.governance/project/check-full`（macOS 全量验证）与 `.governance/project/check-local`（Windows 本机验证），并在 `scripts/validate-standalone-repo.py`、`tests/test-repository-governance.sh`、`scripts/test-development-sync.py` 补齐结构校验、宿主隔离扫描与同步策略回归测试。
- 更新 `.github/workflows/ci.yml`（macOS `verify` 与 Windows `windows` 作业）与 `.github/workflows/governance.yml`（`project-verification` 作业），使用 `rustup show active-toolchain` 按 `rust/rust-toolchain.toml` 自动就位并结合固定 SHA 的 `actions/cache` 缓存 Cargo 索引与 `rust/target/`，同时完整保留既有 macOS Swift（192 项测试）与 Windows `.NET 10` 全套构建/测试/打包流水线。

#### 4. 验证状态与下一步

- 已完成（本机 macOS）：`./governance doctor`、`./.governance/project/check-rust`（7 个 crate 共 7 项单元测试、fmt、clippy `-D warnings` 与 `cargo build --workspace --release` 全通零警告）、`scripts/validate-standalone-repo.py`、`scripts/test-development-sync.py`（16 项全通）、macOS Swift 单元测试（192 项全通）、安装事务（14 项）、启动清理（3 项）、签名选择与原生更新助手事务测试全通；本机未安装 `.NET 10 SDK`，`.governance/project/check-full` 中的 `dotnet` 检查及 Windows 原生编译/测试/打包交由 GitHub macOS/Windows CI 全量验证。
- 待完成：GitHub 双端 CI 全绿通过与 PR 审阅合并；Windows 11 实机冷启动/RSS 基线补测；确认 Phase 1（优先将 `quotabar-model` + `quotabar-policy` + `quotabar-store` 按现有 `contracts/` 夹具逐项落地并与双端契约对齐）授权后推进实施。
- 看板限制说明：当前仓库不含 `.project-board/board.md` 且本会话未提供进度看板工具，已直接在本路线图记录状态与证据，未手工生成看板文件。

### 2026-11-30 设置界面启用官方网站入口（macOS & Windows 双端）

将已上线的 QuotaBar 官网地址 `https://jacehwang.github.io/QuotaBar/` 接入双端设置界面“关于应用 / 相关链接”区域，替换此前的“待上线”禁用占位项，保持双端视觉层级、三语本地化（zh-CN / zh-TW / en）与外部链接安全打开行为一致：

- 共享常量：分别在 `native/Sources/QuotaCore/ProductLinks.swift` 与 `windows/QuotaBar.Core/ProductLinks.cs` 收敛 `OfficialWebsite`（`https://jacehwang.github.io/QuotaBar/`）、`OfficialWebsiteDisplay`（`jacehwang.github.io/QuotaBar`）、`Repository` 与 `Issues` 常量，并在双端 Core 单元测试中校验。
- macOS 端：`SettingsLinks.website` 与 `AboutSettingsView` 启用 `about.website` 入口（文案为“官方网站 ↗ / 官方網站 ↗ / Official website ↗”，副标题为 `jacehwang.github.io/QuotaBar`，悬停提示为完整官网 URL），点击复用 `NSWorkspace.shared.open` 在默认浏览器打开，并在 `SettingsGuideTests` 补充三语文案与点击打开回归断言。
- Windows 端：`SettingsWindow` 的“关于应用 / 相关链接”卡片启用 `settings-website` 入口，与 GitHub / 问题反馈共享同一 `Link(...)` 按钮样式与排版（副标题为 `jacehwang.github.io/QuotaBar`，Tooltip 为完整官网 URL），复用 `Platform.OpenUrl`（补充绝对 `http`/`https` 协议校验后再调用 `Process.Start` `UseShellExecute = true`），并在 `QuotaBar.Windows.Tests` 更新并补充三语文案及点击打开回归断言。

状态：本机 macOS 已完成快速治理检查、macOS Swift 单元测试（192 项全通，含新增官网链接三语/点击测试与设置界面渲染截图）、安装事务（14 项）、启动清理（3 项）与签名选择测试；本机未安装 .NET 10 SDK，Windows 编译与原生 UI 测试（含 `QuotaBar.Core.Tests`、`TactilePortable.Tests` 与 `QuotaBar.Windows.Tests`）交由 GitHub macOS/Windows CI 全量验证。不修改产品版本、不改动发布资产、不自动合并 PR；双端实机安装验收待 CI 通过及后续发布/实机验证。当前仓库不含 `.project-board/board.md` 且会话未提供进度看板工具，已直接在本路线图记录状态与边界，未手工生成看板文件。

### 2026-11-30 GitHub Pages 纯静态产品介绍页集成

在保持 `updates.json` 生成逻辑、路径与 schemaVersion=1 校验零破坏的前提下，新增 `site/` 纯静态中英双语产品介绍页（支持浏览器语言自动检测与手动持久化切换、自动/浅/深主题切换、原生 AppKit/WPF 界面预览图集、`./updates.json` 实时版本读取与 GitHub Releases 静态兜底链接、macOS/Windows 简明安装指引），全部本地资源使用相对路径以兼容 `https://jacehwang.github.io/QuotaBar/` 子路径部署。

新增 `scripts/build-pages-site.py` 与 `scripts/test-pages-site.py`（已接入 `.governance/project/check-fast`），更新 `.github/workflows/update-feed.yml` 保留 `Publish release platform` 完成后自动触发与手动 `workflow_dispatch`，补充默认分支静态站点路径推送触发并继续受仓库变量 `QUOTABAR_UPDATE_FEED_ENABLED == 'true'` 控制。

状态：本地静态组装、`scripts/test-update-feed.py`（14 项）、`scripts/test-pages-site.py`（6 项）、快速治理检查、macOS Swift 单元测试（192 项）、macOS 安装事务/启动清理/签名测试与 `/QuotaBar/` 本地子路径无头浏览器端到端验证均通过；本机未安装 .NET 10 SDK，`.governance/project/check-full` 中的 `dotnet` 检查未在本机执行，交由 GitHub macOS/Windows CI 全量验证。不修改产品版本、不改动客户端安装包资产、不自动合并 PR，公网 Pages 上线待 PR 审阅合并至 `main` 后由 `update-feed.yml` 执行。当前仓库不含 `.project-board/board.md` 且会话未提供进度看板工具，已直接在本路线图记录状态与边界，未手工生成看板文件。

### 2026-11-02 Windows 设置保存与更新助手等待修复

用户授权把本机验证的改动提交远程草稿。消息已读兼容修复已随 PR62 合并；
本轮在现有 PR64 的下载进度/安装交接优化上补齐偏好保存和助手就绪等待，
不提交本机二进制、测试版本标签、诊断日志或账号数据，不合并或发布。

设置正常仍使用原子重命名；仅 HRESULT 0x80070006 时备份旧设置并兼容复制，
部分写入失败恢复原文，恢复失败阻止重试，重启后兼容路径遇到损坏主文件与
已有备份也拒绝覆盖备份。该复制不是原子写入，恢复步骤见故障排查文档。

实机诊断捕获 Update helper not ready：助手启动后约10秒被主程序终止。
独立校验耗时约9.1秒；仅将本地等待延长至120秒后用户确认在线更新成功。
源码采用相同120秒有界等待，并用单调时钟替代墙上时钟；校验、取消、助手
提前退出和事务回退保留。此前另一次通用回退提示未取得原始异常，不能据此
认定也是同一原因，亦不归因于安全驱动。

回归已先分别复现无效句柄保存失败和旧10秒等待超时，再验证修复。完整
.NET10 Release Core 测试通过，包含设置连续保存/重载、其他字段保留、
无关错误不绕过、部分写入恢复、恢复失败后的重试/重启备份保护，以及助手
慢就绪、120秒上限、提前退出、取消。治理 doctor 与快速检查通过。
Windows应用/安装器/原生测试工程Release构建均零警告错误；独立审阅无重要项。
完整治理已尝试，快速部分通过，macOS步骤因本机无xcrun而未执行。沿用用户
此前远程草稿例外授权仅跳过本次推送钩子，仓库规则和CI保持；后续在macOS
运行完整检查再合并。Windows原生UI本轮仅编译，未运行；正式候选与CI待验证。
当前无看板文件及对应工具，未手工生成看板。实机成功基于局部测试补丁，
不等同于本轮源码新候选已安装验收；需要后续 CI/候选验证。

### 2026-11-02 Windows 消息历史无效句柄修复

用户授权将本机兼容补丁落实到源码并提交 Git。本轮仅修复 Windows
MessageCenterStore 的消息持久化，不改产品版本、不发布安装包、不修改
已安装程序。正常仍原子重命名；仅 ERROR_INVALID_HANDLE (6) 时保留完整
旧档案备份并兼容复制。写失败尝试恢复；恢复也失败时阻止后续写入，避免
重试覆盖唯一有效备份。异常中断需要保留主文件并从备份人工恢复，已写入
故障排查文档，不将非原子兼容复制宣称为原子写入。

回归覆盖单条已读、全部已读及重载、首次创建、备份、无关错误不绕过、
部分写入后的恢复、恢复失败后的重试和重启保护。新增恢复失败用例先观察到
真实断言失败，再修复；.NET 10.0.403 Release 完整核心测试通过，含一万条
消息历史及安装事务。独立审阅发现的备份重试覆盖问题已修正，复审无重要项。
治理 doctor 已通过。未运行 macOS 原生测试或 Windows 消息窗口人工验收，
未公开发布；下一步运行提交检查并提交源码，后续由 CI/候选进行设备复验。

当前提交不含 `.project-board/board.md`，且本会话未提供进度看板技能工具；
已读取现有详细路线图并在此记录证据与限制，没有手工生成看板文件。

最近更新：2026-12-21（Asia/Shanghai）
当前阶段：v1.7.0 为当前最新公开正式版；`main` 源码已完成方案 A 共享 Rust 核心重构（Phase 0–4、PR #103/#106/#109）及 Stage 1–4 收口，准备 v2.0.0 双端实机验收与正式发布。
当前授权：授权双端维护、候选打包/安装测试与文档工程同步；公开发布仍须明确授权并通过 Release Please 精确 tag 流程执行，不得覆盖既有已发布资产。
下一步：待 Stage 4 PR 独立审阅与 8/8 CI 绿灯合入后，执行物理 macOS 与 Windows 11（含 `v1.7.0` → `v2.0.0` 在线升级）实机验收。

## 每次开发的恢复与记录

1. 开始开发、继续、修复、验证、发布或交接前，读取本文件和 `AGENTS.md`（本文件为主路线图与恢复快照；如存在 `.project-board/` 与配套工具再通过工具同步）。
2. 对照当前代码、Git 状态和验证证据选择实际可执行任务；历史完成状态不代表当前版本完成。
3. 里程碑、中断和结束前更新状态、决策、文件、验证、阻塞与下一动作。
4. 区分计划、实现、本地验证、CI、实机和发布。未执行的检查不能标为通过。
5. 当前用户授权优先。版本仅由 Release Please 管理；禁止覆盖已发布资产。

## 目标与当前边界

独立应用通过内嵌官方运行时查询额度，使用隔离账户和官方登录，不依赖 Codex 桌面 UI、插件 hook、宿主窗口扫描或辅助功能定位。双端共享 Rust 核心（`rust/crates/`，固定工具链 `rust/rust-toolchain.toml` / Rust `1.100.1`，零 `tokio`）。

当前 macOS：Swift 6 / AppKit（`native/Sources/{CQuotaBarFFI,QuotaUpdaterCore,QuotaCore,QuotaBarUpdater,CodexQuota}`）静态链接 `libquotabar_ffi.a`，标准安装路径 `/Applications/QuotaBar.app`，内置官方 Codex `0.144.1` app-server 与 Service Management 登录启动。声明 macOS 14+ Apple Silicon，实测 macOS 27.0。公开包为本地签名，未完成 Developer ID 公证。

当前 Windows 独立版：纯 Rust + `windows-sys` 原生 Win32 UI（`rust/crates/quotabar-win`，零 `.NET` 运行时依赖）、原生安装更新助手 `setup/QuotaBar.Setup.exe`（`quotabar-updater`）、`QuotaBar.dll` 1.x 纯元数据升级兼容桩、官方 `runtime/codex.exe`（`0.144.1`）与独立账号目录 `%LOCALAPPDATA%\QuotaBar`，每用户安装至 `%LOCALAPPDATA%\Programs\QuotaBar`。契约样例位于 `contracts/`。

## 全周期路线

| 阶段 | macOS 状态与交付 | Windows 计划与估算 | 验收门槛 |
| --- | --- | --- | --- |
| P0 需求与技术方案 | 已记录，沿用原详情卡设计 | 0.5–1 天：核对原生托盘、运行时与系统支持 | 明确信息展示、账户隔离、关闭与退出 |
| P1 独立采集验证 | 已实现并实机验证；宿主关闭仍刷新 | 1–2 天：隔离登录、额度/账号、刷新延迟及占用 | 无宿主 UI 查询成功，不用 Token 估算额度 |
| P2 数据边界 | 已实现；解码、状态、超时、退避和有界恢复 | 2–3 天：协议会话、状态契约、超时与恢复测试 | 空字段/非法响应局部降级，无请求或进程风暴 |
| P3 原生入口 | 菜单栏、详情、设置、语言/主题、启动与退出已验证 | 2–3 天：托盘、独立详情和设置、Explorer 恢复 | 关闭窗口继续常驻，退出清理子进程 |
| P4 安装与迁移 | 自包含 app/DMG；事务安装、升级、回退和卸载已测试 | 2–3 天：每用户安装、启动机制、旧入口停用 | 无预装 CLI 要求，无重复常驻，失败恢复 |
| P5 加固与实机验收 | 本机验收完成；最低系统/多屏/休眠与长期矩阵、公证仍待补齐 | 2–4 天：Windows 11 x64、DPI/多屏、断网/代理、崩溃与签名 | 各平台分别记录实机证据；不能以另一平台代替 |
| P6 发布与维护 | v0.6.0 已发布，精确 tag 和公开下载验证通过 | 1–2 天：独立候选、签名、Release Please 与下载复核 | 精确 tag、源码/运行时摘要、签名、下载验证 |

估算为有效开发日，账户验证、证书和设备等待不计入；阶段必须以前置验证证据推进。Windows初轮约11–18天；2026-10-12最新目标已授权实施，以下历史计划状态以最新Windows实施记录为准。

## 当前代码与交互契约

- `rust/crates/{quotabar-model,quotabar-policy,quotabar-store,quotabar-runtime,quotabar-updater,quotabar-ffi,quotabar-win}`：跨平台共享核心、运行时/HTTP、更新校验与 Windows 原生 Win32 客户端。
- `native/Sources/{CQuotaBarFFI,QuotaUpdaterCore,QuotaCore,QuotaBarUpdater,CodexQuota}`：macOS FFI 桥接、精简纯 Swift 更新助手与 AppKit 桌面前端。
- `native/Tests`：macOS 协议、FFI、更新、账户、状态、格式、布局与界面测试。
- `scripts/`：构建、事务安装、打包、来源验证、Pages 站点组装与仓库校验。
- `contracts/`：脱敏协议与策略契约样例；无旧插件源代码或旧 `.NET` 工程。
- 额度是账户周期额度，不是 API 现金余额。字段缺失不能转成零；Bank 只读。
- 后台约 60 秒刷新，失败退避最长 300 秒；打开详情、唤醒、网络恢复可触发查询。
- 菜单栏保留双周期剩余额度与重置日期，两行完整且垂直居中已由用户实机确认。
- 原详情卡视觉沿用用户批准的设计，跳过效果图；清理不改变其外观与交互。
- 凭据继续保存在既有隔离 `CodexHome`。兼容目录名沿用，不复制普通 Codex 账户。
- 默认跟随系统语言/主题，支持简中、繁中和英文；关闭设置继续常驻。
- 安装器保留停用旧入口及失败恢复的迁移保护；不再提供恢复旧插件的动作。
- 不提供多账号并行、历史趋势、自动安装更新或自动兑换 Bank。

## 证据与状态

| 项目 | 状态与证据 |
| --- | --- |
| v0.5.0 公开发布 | Release Please PR #24；tag commit `fee843145fa6a5ab2b782a3e987eea66a1b76177`；[发布页](https://github.com/JaceHwang/codex-usage-sidebar/releases/tag/v0.5.0) |
| 已发布包验证 | 准确 tag 构建 345 项历史完整测试通过；签名、DMG、运行时/应用摘要、源码快照及公开下载验证通过 |
| 实机验收 | 登录及真实额度读取；关闭 Codex 持续刷新；双行完整、垂直居中；退出/崩溃恢复；安装、升级、回退、卸载及迁移 |
| 当前本地清理 | 旧插件已卸载；旧源码/文档/产物/回退备份已移出工作区；仅保留当前应用和登录数据 |
| 重构测试 | 独立版 142 项保留测试通过；治理、7 项安装事务、签名选择、完整 app/DMG 构建及签名验证通过。数量减少来自删除旧宿主、旧安装器和旧位置模式对应测试，未删改保留功能的断言 |
| CI 边界 | 本次重构 PR #26 和版本 PR #27 的精简 CI 全部通过；Windows 独立版未实施 |
| 未完成项 | Developer ID 公证、最低系统/多屏/休眠与长期实机矩阵、Windows 独立版 |

## 2026-10-11 清理决定

用户明确选择“也重构仓库，删除旧插件相关内容”。保留正在运行的 v0.5.0、隔离登录数据、当前公开安装包、Git 历史和 GitHub 既有发布；移除本地旧插件缓存、旧安装应用、启动脚本、回退备份、历史构建产物与历史文档。

删除旧插件目录及发布流程，将仍被独立版使用的能力迁入 `native/`。保留详情面板屏幕边界算法、主题转换、数据解码、语言映射和实际使用的资源，不以删除历史实现为由删除独立版必需能力。验证入口改为对当前产品的源码隔离、文档、协议、安装事务、签名与 release tag 完整校验。

清理结束时重构为本地未发布变更；后续 v0.5.1 发布情况见下节，不修改 v0.5.0 的历史事实。

### 清理验收

`./governance check all` 通过；`native/` 的完整 release 构建、资源复制、严格签名及 DMG 校验通过。只读审查未发现重要问题。当前公开 v0.5.0 五项资产重新下载并通过 SHA256 核对；正在运行的已安装版本仍为 ready、has_quota=true、host_ui=false。仅保留当前公开安装包，验证候选与构建缓存完成检查后清除。本次未安装重构候选、未提交推送、未发布新版本；新的 CI 和扩展实机矩阵未执行。

## 2026-10-11 v0.5.1 发布

用户授权“提交推送并发布”。重构 PR #26 全部检查通过，合并为 `7a40d3d91097d8eeaec383aa2d6a1a580e323883`；Release Please PR #27 仅生成 0.5.1 manifest、version.txt 和 changelog，全部 CI 通过后合并。正式 tag 为 `2989a834eecc0bd888a73f49723b0ab57b0619c5`。

精确 tag 的 142 项 Swift 测试、完整 app/DMG 构建、资源、严格签名、运行时/应用摘要和 tag 源码快照验证通过。正式五项资产已上传并公开为 latest；未覆盖旧发布。本机仍运行 v0.5.0，v0.5.1 未进行安装或完整实机验收，不以旧版本验收替代。本地签名、公证及扩展实机矩阵边界不变。

公开下载复核：从 GitHub 下载 v0.5.1 五项资产，`verify-macos-standalone-release.py` 对下载件的 SHA256、DMG、严格签名、版本、运行时/应用摘要与准确 tag 源码快照全部通过。GitHub latest API 确认为 v0.5.1，draft=false，prerelease=false，资产完整。

## 2026-10-12 默认开启的自由悬浮按钮

用户要求设置新增“显示悬浮按钮”，默认开启，显示原插件自由移动按钮。沿用此前明确批准的原设计并跳过效果图；保持两行额度和重置日期、原图标、11pt 字体及百分比强调，保留菜单栏和独立采集。自由拖动记住位置，断开屏幕后约束到可见屏幕；点击和悬停使用现有详情卡，开关即时生效并持久化。仅恢复独立 UI 能力，不恢复旧插件目录、宿主扫描或辅助功能定位。当前实施和本地安装验收，不自动发布新版本。

状态：已实现、完整本地测试及安装验收通过；未提交、未推送、未发布，未执行新的 CI。

验证：155 项 Swift 测试（含 6 项新增按钮/字体测试和 7 项恢复的纯详情交互测试）、7 项安装事务、签名选择及治理检查通过。最终候选完整 release 构建、资源复制、严格签名、DMG 校验通过；已安装并读取真实额度。实测默认开启、关闭即隐藏、关闭状态重启保持、重新开启、自由拖动保存位置、点击及再次点击收起、菜单栏切换详情收起、退出清理采集子进程通过。再次启动后按钮和保存位置恢复。只读审查提出的入口显示状态及解锁追踪遗漏已修复并复核通过。原菜单栏保留，独立运行时及账户目录不变。

边界：断开显示器与负坐标恢复由单元测试覆盖，当前未进行多显示器实机拔插；悬停与锁定纯交互已回归测试，完整多屏/休眠/长期矩阵仍未完成。候选产品版本维持 0.5.1，来源标为本地未提交开发候选，不覆盖公开 v0.5.1。

## 2026-10-12 QuotaBar 名称与应用图标

用户明确选择名称 QuotaBar、沿用现有额度图标制作正式应用图标；按现有设计直接打包，不生成新的视觉方案。应用文件名、显示名、设置标题和退出菜单同步修改，bundle ID、可执行文件和账户目录保持兼容。macOS icns 从现有图标提供标准 16–1024 像素尺寸，并在 Info.plist 配置正式图标。

安装器兼容原 Codex Quota.app，事务恢复回原路径，保留启动设置、账号和悬浮位置。新增旧名选择、改名失败恢复以及恢复后卸载的回归测试。退出后的重新开启方式已写入使用说明。状态：实现、155 项 Swift 测试和 10 项安装/迁移测试通过；严格签名及 DMG 构建验证通过。已安装 QuotaBar，旧名应用移入可恢复备份，没有两个活动安装。Finder 正式图标和名称、设置及退出菜单已实测；退出后通过 Finder 双击 QuotaBar.app 成功重新开启，真实额度、登录启动、悬浮开关及拖动位置保留。未提交、未推送、未执行新的 CI、未发布。

## 2026-10-12 菜单栏显示与悬浮开关位置

用户要求将“显示悬浮按钮”从设置移至菜单栏右键菜单，同时在设置新增“任务栏显示额度信息”。沿用现有菜单、额度双行和 QuotaBar 图标，按用户明确提供的现有 UI 直接调整；不生成新视觉方案。新选项默认开启以保留现有显示，关闭后只显示 18pt 应用额度图标，开启后恢复完整两行额度/日期和垂直居中；悬浮按钮状态和菜单栏显示状态独立保存。右键菜单使用勾选状态，点击即时生效，图标模式继续提供原详情与设置入口。

状态：实现及完整治理检查通过，157 项 Swift 和 10 项安装/迁移测试通过；本地完整构建、严格签名和DMG校验通过，已安装。设置已实测不再包含悬浮开关，只包含新额度显示开关；切换图标模式、独立悬浮状态不受影响、重启保存及恢复额度文字通过。右键菜单勾选/选择器经代码复核；未在自动化中点击菜单栏右键的悬浮项。未提交、未推送、未发布、未执行新的CI。

## 2026-10-12 菜单栏单色图标

用户提供其他软件菜单栏参考截图，要求修改任务栏图标。按参考使用透明单色矢量轮廓，保留 QuotaBar 圆环、眼睛和额度波形，去掉原 PNG 白色方形底板；设置 NSImage 模板属性，由系统适配浅色、深色及高亮状态。保持 18pt，应用正式图标和额度文字模式不变。沿用既有直接按参考实施的视觉选择，不生成新的效果图。

回归先确认旧图标模板属性和不透明边角失败，再实现模板矢量图标；透明边角、有可见图形和额度文字模式测试通过。当前完整治理检查通过：158 Swift、10 安装/迁移测试。矢量预览检查通过；打包许可下载首次遇到 TLS 短暂失败，重试已成功完成 app/DMG 及严格签名校验，已本机安装，安装载荷与当前源码指纹一致。保持现有图标显示模式及悬浮开关，真实额度读取正常；系统深浅色适配使用 NSImage 模板机制，未做完整系统主题切换实机矩阵。本次不提交、推送或发布。

## 2026-10-12 全文档同步及 QuotaBar 发布

本轮重新核对 README、中英说明、docs 全部现有文档及贡献/支持/安全说明。新增文档索引，补齐菜单栏单色图标/额度切换、右键悬浮开关、原详情语义、用户 Applications 与系统 Applications 区别、退出后重开、旧名迁移与回退。历史发布文档仅补当前文档指引，不改写原验收事实。上文各里程碑的未发布/未推送状态是当时记录，最终状态以顶部和本轮发布记录为准。

当前：累计功能已经本地验证，文档已更新；新的 CI 和正式 tag/安装资产验证尚待执行。发布后同步最终版本链接、目录和验收证据。不覆盖既有安装包，不把未执行的 Windows/公证/扩展设备矩阵标为完成。

### v0.6.0 完成证据

功能与全文档 PR #29 合并为 `55c8461592500cb8b3224c7e9f3a73cb9532f2a7`；Release Please PR #30 仅更新 manifest、version.txt 和 changelog，全部 CI 通过后创建 `v0.6.0`，commit `b308da8f7d26b3d6f6728f82977e3ded025fa10b`。精确 tag 的 158 Swift 测试、完整 app/DMG 构建和签名、图标、运行时/应用摘要及 tag 源码快照通过，10 安装/迁移测试通过。

五项正式资产上传为 latest，未覆盖旧资产。公开下载件完整验证通过，latest API 为 v0.6.0、非草稿、非预发行、五项资产齐全。本机已升级精确 tag 的正式 0.6.0，登录启动为 enabled；账户初次报告未登录，随后官方登录状态与真实额度、详情恢复正常，未复制桌面凭据。README、文档索引、发布目录及验收记录已同步最终版本。

未验证项仍保留：右键悬浮项未自动点击，完整主题/最低系统/多屏拔插/休眠/长期矩阵及公证、Windows 独立版未完成。发布结果见 [v0.6.0](releases/macos-standalone-v0.6.0.md)。

## 2026-10-12 悬停关闭悬浮按钮

按当前截图在按钮右侧内置关闭控件，常态隐藏、移入显示，预留宽度保证显示时不挤压两行额度。关闭区域独立命中，不触发拖动或详情；关闭持久化浮窗禁用状态并收起浮窗来源详情，菜单栏右键可恢复。沿用现有设计，当前仅本地实现与安装，不发布或改版本。

已实现；新增回归在旧代码上因缺少控件失败，实现后6项浮窗聚焦测试通过。完整治理检查通过：159项Swift和10项安装迁移测试；完整构建、严格签名与DMG校验通过，候选candidate-20261012-173435已安装，真实额度phase=ready。只读代码审查未发现重要问题。安装后截图确认关闭控件常态隐藏；自动化鼠标操作未可靠触发悬停/点击，因此不宣称实机悬停关闭验收通过，此项待用户正常鼠标确认。未提交、推送、公开发布或运行新CI。

## 2026-10-12 当前功能基线与 Windows 迁移改进指南

本节是下一轮 Windows 独立版开发的需求和恢复入口，取代对已删除旧插件源码的依赖。以当前 `native/`、`contracts/` 和实际测试为事实来源。Windows 各项以下均为计划；macOS 的实现、CI 或设备结果不能证明 Windows 已完成。现有有效开发日估算仍为 11–18 天，托盘宽文本原型若需要替代设计应重新估算。

### 版本与验收边界

| 基线 | 包含能力 | 可用证据 |
| --- | --- | --- |
| 已发布 v0.6.0 | 独立采集、QuotaBar 名称与正式图标、菜单栏额度/单色图标切换、自由浮窗与右键开关、详情和设置、事务安装 | PR #29/#30/#31、准确 tag、158 Swift 和10安装测试、公开下载验包及本机真实额度 |
| 当前未提交本地候选 | 上述能力，加右侧悬停关闭浮窗按钮 | 159 Swift 和10安装测试、签名/DMG、已安装候选；截图确认常态隐藏，实际鼠标悬停及关闭待用户确认；未运行新CI、未发布 |
| Windows 独立版 | 以下对齐目标与平台适配计划 | 尚无源码实现、构建、CI、设备或发布证据 |

新开发先看 Git 差异，关闭按钮在未提交代码中，不能只检出公开 v0.6.0 后认定已有该功能。不要把测试数量直接移植为 Windows 验收门槛，应按场景重新建立测试。

### 功能与行为对齐清单

| 能力 | 当前 macOS 明确行为 | Windows 迁移要求 |
| --- | --- | --- |
| 独立后台 | 内嵌官方 Codex 0.144.1 app-server，stdio JSON-RPC；关闭 Codex 桌面仍刷新 | 内嵌经版本与许可证核验的官方 codex.exe，独立会话，不调用宿主UI或要求预装CLI |
| 账号 | 官方浏览器登录、取消、退出账号；隔离 CodexHome；账号名/头像用于详情 | 统一登录事件及取消语义，退出立即清空账号、额度与Token缓存；不复制桌面登录数据 |
| 周期额度 | 双周期剩余百分比和重置日期；按返回周期时长格式化，不把5小时/7天写死 | 同样处理可选次周期、时区、缺失值；缺失不能显示0%，不能用Token估算账户额度 |
| 顶部入口 | 菜单栏默认双行额度/日期，文字垂直居中；设置可切换18pt透明单色图标 | 托盘先落实可靠常驻入口；宽文本显示单独验证，不能假设NotifyIcon直接支持 |
| 入口菜单 | 额度详情、刷新、显示悬浮按钮（勾选）、设置、退出 | 托盘右键保持相同动作和开关位置；菜单勾选始终从持久状态生成 |
| 浮窗 | 默认开启，非激活30pt高面板，原彩色图标、两行额度/日期，11pt标签/12pt强调百分比 | WPF独立非激活浮窗，按DIP适配，保持排版语义；不按macOS点数直接套设备像素 |
| 浮窗拖动 | 移动达到4pt后按拖动处理，不再触发详情；保存屏幕坐标，约束可见工作区 | 独立鼠标拖动阈值及事件路由；DPI/负坐标/断屏恢复；启动显示可访问位置 |
| 浮窗关闭（候选） | 右侧20pt点击区，仅浮窗鼠标移入显示；预留24pt宽度，悬停不改变窗口大小 | 关闭控件有独立命中、普通指针、可访问名称；点击不冒泡到拖动/详情；区域显隐不挤压文字 |
| 隐藏与恢复 | 关闭按钮保存浮窗禁用，收起浮窗来源详情并清理悬停计时器；托盘入口和采集继续；右键重新开启 | 共用一个设置状态源，不能仅Hide窗口导致下次刷新重新出现；恢复后位置保留，关闭控件默认隐藏 |
| 详情内容 | 周期额度、重置倒计时、套餐、Token用量展示、Bank可用次数/到期明细、Credits、更新信息、账号页脚 | 按字段可用性生成视图；Bank只读，明细按到期时间稳定排序、未知到期后置；不新增兑换或余额操作 |
| 详情窗口 | 菜单栏与浮窗共用详情卡，锚点跟随入口；受当前屏幕工作区约束，可调高度 | 独立详情窗口与布局算法，长内容用屏幕约束/滚动，不恢复旧插件固定高度或宿主定位依赖 |
| 设置 | 主题（系统/浅/深）、语言（系统/简中/繁中/英文）、任务栏显示额度信息、登录时启动；登录和刷新等动作 | 悬浮开关仍在右键菜单，不能重新塞进设置；显示模式与浮窗状态独立持久化；跟随Windows主题，图标含高对比验证 |
| 启动与退出 | 关闭设置继续运行；退出关闭面板、计时器、监控和自有runtime；应用可从安装目录重开 | 明确设置窗口关闭与退出两条路径；托盘退出清理子进程，开始菜单/快捷方式可重开；单实例 |
| 安装与身份 | QuotaBar名称与正式应用图标；旧名迁移保留账号、偏好、位置和登录启动 | 制作多尺寸ico及稳定应用身份；每用户安装、开始菜单入口、旧入口停用和事务恢复；不继承旧插件发布资产 |

Token展示依赖来源实际可用性，缺失或无法访问时展示不可用状态；它不是多账号历史趋势系统。页脚、主题、语言和卡片样式以当前原生实现为参考，不读取Codex桌面主题。现有应用不提供多账号并行、自动安装更新、自动兑换Bank。

### 必须一致的详情状态机

以 `QuotaDetailInteractionState.swift` 为纯逻辑基准，Windows建议移植为无UI依赖的状态类型并测试：

1. 是否显示 = 锁定，或固定，或（鼠标在浮窗/其详情内且未禁止悬停）。
2. 初次悬停预览；指针从按钮进入其详情仍算在同一交互区域，不因穿过边界立即闪退。
3. 点击切换固定。再次点击取消固定时，若鼠标仍在区域内，暂时禁止悬停重新打开，直到真正移出。
4. 锁定与固定分开：上锁清除固定；解锁清除悬停禁止并恢复指针追踪。锁定本身不阻止应用退出或浮窗关闭。
5. 外部交互清除固定/悬停，但保留锁定。入口切换时协调器清理另一入口状态，避免一个详情卡被两套状态争抢。
6. 关闭/禁用浮窗重置其全部交互状态和计时器；浮窗来源详情即使锁定也收起。菜单栏来源详情不应被无关的浮窗禁用动作误关。

Windows若用MouseLeave替代指针追踪，需要将按钮和详情视为联合区域；不能只依赖按钮MouseLeave。先测试纯状态再测试窗口事件、重叠窗口和真实鼠标。

### 数据、刷新和恢复契约

- 状态枚举：loading、ready、offline、needsLogin、signingIn、unsupported。登录失效、网络失败和不支持协议要分开显示，不能统统变成0额度。
- 收到额度后约60秒安排下一次查询；协调器5秒tick检查调度。请求20秒超时、单次额度请求并发保护；失败退避15/30/60/120/240/300秒封顶，成功重置。
- 休眠停止主动刷新，唤醒、网络恢复和主动刷新可触发查询；needsLogin/signingIn/unsupported不持续自动请求。保留上次成功时间与旧数据的新鲜度提示。
- 接收账号清空/退出事件立即清空展示；身份、Token、额度分别解码，局部缺失不能让整个UI崩溃。支持请求响应和额度更新通知，对照 `contracts/rate-limits/`。
- 会话由应用负责启动、退出和有界恢复；Windows建议用专属进程树管理（例如Job Object）确保退出不残留，不扫描/杀死其他Codex进程。实现选择需在Windows验证。
- 日志只记录阶段、错误类别、请求时间与非敏感诊断；不输出OAuth凭据、原始账号响应或完整认证文件。

### Windows平台差异与实施前决策

标准 `NotifyIcon.Icon` 是通知区域图标，`NotifyIcon.Text` 是悬停提示，不是任意宽度双行任务栏标签。来源：[Microsoft NotifyIcon概览](https://learn.microsoft.com/en-us/dotnet/desktop/winforms/controls/notifyicon-component-overview-windows-forms)、[Text属性](https://learn.microsoft.com/en-us/dotnet/api/system.windows.forms.notifyicon.text)。因此直接设置Text不能完成macOS“图标/具体额度信息”视觉对齐。

W0须做原型并记录结果：标准托盘图标+额度tooltip作为基础能力；若要求常驻宽文本，可研究单独的任务栏邻近信息窗，但它是替代显示方式，涉及自动隐藏、全屏、多屏与系统版本适配，不能默认为已满足用户原需求，也不应重新绑定Explorer内部UI结构。完成原型后明确设置项语义及用户认可的等价方案，再继续该项实现。浮窗开关与托盘可用性不依赖这个决策。

Windows路径计划使用每用户应用数据目录下独立的QuotaBar/CodexHome；格式与路径将在实施时确定。优先原子写入带schema版本的偏好文件，迁移失败保留旧文件。macOS现有键可作为语义映射：`standalone.floating.enabled`默认true、`standalone.floating.origin`有限坐标、`standalone.status.showsQuota`默认true、`standalone.theme`与`standalone.language`默认system。不要求Windows读取macOS UserDefaults或复制其绝对路径。详情固定/锁定属于当前会话状态，不能误加为永久启动选项。

### Windows开发顺序与交付门槛

| ID / 顺序 | 计划工作与产物 | 开始前依赖 | 完成证据（当前均未完成） |
| --- | --- | --- | --- |
| W0 | 核对受支持.NET LTS与Windows版本；托盘宽文本原型、线程/UI/进程边界设计、偏好schema | Windows实施授权 | 技术决策文档及Windows原型截图，显示模式语义确定 |
| W1 | 官方运行时自包含启动、隔离登录、账户/额度/Token解析及契约测试 | W0基础方案 | 关闭Codex后真实额度仍更新；登录/取消/退出/缺失字段测试 |
| W2 | 刷新状态机、请求超时、并发保护、退避、网络/休眠恢复、单实例和进程退出 | W1 | 故障注入、时间控制测试；自有子进程退出实测 |
| W3 | 托盘图标/右键菜单、详情/设置、主题语言、启动注册；实现W0批准的额度模式 | W2 | Windows截图与真实菜单点击；Explorer重启后入口恢复，设置关闭仍常驻 |
| W4 | 自由浮窗、位置恢复、两行排版、详情状态机、悬停关闭和恢复 | W3 | 显隐/拖动/命中/锁定单测；实机鼠标、重启保存、多DPI多屏验证 |
| W5 | 每用户安装、旧入口迁移、升级/回退/卸载、签名与自包含打包 | W1–W4 | Windows独立安装事务测试、无CLI机器安装；账号/启动设置保留，无重复入口 |
| W6 | Windows CI、设备矩阵、准确tag产物和公开下载验证 | W5及发布授权 | Windows构建和测试、实机记录、摘要/来源/签名、发布资产完整下载通过 |

### 迁移参考文件与验收清单

| 对照源码 | Windows需要移植的职责 |
| --- | --- |
| `native/Sources/CodexQuota/StandaloneCoordinator.swift` | 生命周期、菜单/设置动作、刷新与各窗口交互协调 |
| `native/Sources/CodexQuota/FloatingQuotaButton.swift` | 浮窗外观、点击/拖动分离、hover关闭、偏好和屏幕恢复 |
| `native/Sources/CodexQuota/StatusItemDisplay.swift` | 图标/额度显示模式语义及单色图标参考 |
| `native/Sources/CodexQuota/QuotaDetailPanel.swift` | 当前卡片布局、锚点、锁定、屏幕约束及高度调整 |
| `native/Sources/QuotaCore/QuotaDetailInteractionState.swift` | 独立可测试的详情状态机 |
| `native/Sources/QuotaCore/StandaloneState.swift` | 刷新状态、认证错误、调度及退避 |
| `native/Sources/QuotaCore/`中的协议/解码/格式化模块 | JSON-RPC、账户、额度、Token、Bank、语言时区与缺失处理 |
| `native/Tests/`、`contracts/`、`scripts/test-macos-standalone-install.py` | 行为场景与事务测试参考；测试平台调用重新实现 |

Windows验收至少记录：Windows版本/架构、运行时版本、构建来源、DPI（100/125/150/200%）、深浅色/高对比、任务栏自动隐藏和多屏、负坐标/拔插、Explorer重启、休眠唤醒、断网恢复、登录失效、运行时崩溃、退出清理、重启偏好与安装事务。不同Windows版本只测试实际声明支持的矩阵；没有设备证据不能写“跨平台完成”。

悬停关闭专项：初始隐藏→移入显示且宽度不变→关闭区域不拖动/不固定详情→浮窗和其详情隐藏→主进程/托盘/采集存活→重启仍隐藏→托盘勾选状态一致→重新开启恢复原位置；再验证纯图标/额度模式切换不会误改浮窗开关。

本轮文档状态：已按当前源码核对并写入完整基线、平台差异和W0–W6门槛；未修改产品源码、未开始Windows开发，未打包或运行新的产品测试，也未提交/推送/发布。后续开发必须逐项补证据，不将本节计划表当作完成清单。

## 2026-10-12 Windows实施进度

用户已授权Windows功能开发，按上文完整基线实施。显示决策：托盘只图标，额度放提示与自由浮窗；设置“任务栏显示额度信息”控制提示中的额度，不开发任务栏邻近宽文本窗口。视觉沿用现有QuotaBar，跳过效果图。支持目标为Windows 11 x64，.NET 10 LTS；官方运行时固定0.144.1。

已新增 `windows/QuotaBar.Core`（模型、解码、交互/刷新状态、偏好、JSON-RPC、自有进程和事务安装）、`QuotaBar.Windows`（WPF/NotifyIcon、浮窗关闭/拖动、详情和设置、系统事件、登录启动、单实例/退出）、`QuotaBar.Setup`（每用户安装、快捷方式、应用卸载入口）及Core/原生UI测试。构建脚本提供跨主机自包含ZIP、官方archive固定SHA256、许可证、来源指纹与逐文件摘要。Windows CI定义已加入，未运行。

已验证：.NET SDK 10.0.401；Core 7个行为场景、协议生命周期（登录/取消、退出晚到响应、超时及3次恢复上限）、安装事务（首次/升级/回退、激活失败、失败回退、篡改拒绝、卸载恢复）通过；WPF、Setup和Windows原生测试工程在macOS交叉编译零警告。首次自包含候选已生成，后续源码审查修改需重新打包。原生UI测试仅编译，没有在macOS伪称执行。

待完成：最终只读审查、稳定源码重打包与完整验包、Windows原生UI/安装/运行时版本执行、用户设备真实账户与鼠标/DPI/Explorer/休眠矩阵。用户确认有Windows 11设备可安装候选。安装器保留账号与偏好；最新迁移实现仅停用已知旧插件enabled标志、已知旧托管目录进程及其匹配启动项，事务失败恢复原状态，未知配置不猜测改写。候选尚未签名、公证或公开发布；产品版本未变。

设计与实施计划：[Windows设计](superpowers/specs/2026-10-12-windows-standalone-design.md)、[实施计划](superpowers/plans/2026-10-12-windows-standalone.md)；[Windows候选说明](WINDOWS_STANDALONE.zh-CN.md)。

### Windows只读审查及回归修复

审查发现并修复：取消登录A后登录B时校验完成通知loginId；authMode:null清空账号缓存；旧额度请求超时不得覆盖退出状态；全局mousedown与托盘MouseClick共用一次关闭语义，防止第二次点击重开；事务恢复先停止自有应用再移动目录。三个账号回归在旧代码实际失败、修复后通过，安装中断恢复及失败rollback另加覆盖。通知到达时保存新额度世代，旧read结果不能倒退显示并排队补查；刷新不会拆除被按下的浮窗关闭按钮，详情鼠标捕获期间推迟重建。

当前8个纯行为场景、协议生命周期、账号回归和安装事务通过；Windows UI测试工程仍仅交叉编译，实际鼠标/系统/账号验收尚待Windows设备。未提交、推送或发布。

### Windows本地验证与CI交付准备

当前9项纯行为测试、协议生命周期、账号交错回归和安装事务通过；官方0.144.1的macOS运行时与C# ProcessTransport完成真实stdio握手、隔离未登录额度错误分类及退出子进程检查。这是同协议的macOS主机验证，不是Windows实机证据。

完整治理已加入.NET核心及Windows工程交叉编译，Swift159与macOS安装10项通过，WPF/Setup/Windows原生UI测试工程零警告编译通过。Windows CI增加原生UI显隐/关闭/双主题渲染、真实官方runtime启动与退出以及完整包/源码摘要核验。准备提交开发分支并运行CI；不合并main、不生成Windows公开发行。Windows设备验收仍待用户安装候选后反馈。

### 首次Windows原生CI反馈

开发提交c137efe已推送并建立草稿PR #32。Windows核心测试在Windows runner通过；原生UI测试发现详情卡第二次刷新时复用ScrollViewer仍属于旧DockPanel，触发logical child异常。已修复为在新容器挂载前从旧容器移除；保留原双主题重复渲染回归，等待下一次Windows CI确认。首次Windows包/启动测试因前置UI失败未执行，不标为通过。

### Windows旧入口事务迁移

增加 `LegacyPluginFlag` 对已知插件段的窄范围enabled变更，保留其他TOML和文件权限；Setup捕获旧标志、旧目录进程是否运行及已知匹配启动项，停用后安装。失败恢复会恢复原标志/启动项，并在原来运行时重开已知旧托管应用；不保存原始配置或认证数据，不扫描或停止普通Codex进程。成功安装/卸载不自动重新启用旧插件。新增纯配置保留与失败迁移恢复测试；当前10项纯行为场景及协议/账号/安装事务通过，Windows迁移实机仍待验收。

迁移审查补充：持续快捷方式/启动服务故障不能阻止旧插件注册恢复。已新增“已有安装升级后，旧版本激活仍失败”的真实失败回归；Recover分别尝试Legacy、QuotaBar入口和history恢复，任何步骤未成功保留journal并报告组合错误，不假称完整恢复。修复后回归通过。Windows原生详情逻辑父级修复待下一轮CI；Core与交叉编译通过。

### Windows源码换行与UI回调世代

第二轮Windows CI发现CRLF源文件中的raw string夹具再次替换LF产生CRCRLF，已在macOS通过临时CRLF源文件复现同一失败，再以规范化夹具验证修复。仓库新增.gitattributes统一文本LF和图标二进制处理，保留真实CRLF配置测试。增加UI队列回调的AccountEpoch检查，取消后排队的旧登录URL/账号事件不能在UI线程迟到生效；新回归通过。补齐整型小数JSON解析与长周期标签测量，避免跨平台数据/排版差异。下一步推送修复并继续Windows原生UI、包和真实runtime启动/退出CI。

### Windows候选交付前验证（2026-10-12）

源码 `f529fe3b718117ff23b6f93a99fc5a4abd3dc7f1` 的 [CI 38253022055](https://github.com/JaceHwang/codex-usage-sidebar/actions/runs/38253022055) 中 Windows 与 macOS job 均成功。Windows 已通过核心/协议/安装事务、原生WPF渲染、完整包与来源校验、真实独立runtime启动和正常退出，以及实际每用户安装、升级、回滚、卸载、数据保留测试。CI运行环境不是用户Windows 11实机，不等同真实账号、鼠标、DPI、多屏及休眠验收。

同源码本地候选 `.dist/standalone-windows/candidate-20261012-130346/QuotaBar-0.6.0-windows-x64-candidate.zip` 已通过完整文件、PE x64、官方runtime摘要、来源和ZIP校验；SHA256为 `0a3ae4ed736a289cc2ecad8ca22721789f02c73cebf93364cb8f4e4f63d5de03`。包为未签名开发候选，产品版本未提升，PR #32仍为draft，尚未公开发布。

用户已确认拥有Windows 11电脑并可安装验收。下一步交付候选，按 `WINDOWS_STANDALONE.zh-CN.md` 验收真实登录、关闭Codex持续刷新、悬停关闭/拖动/右键恢复和重启持久化、DPI及退出清理；逐条记录设备证据后再判断W4–W6完成状态。

### Windows 11反馈与详情卡视觉回归（2026-10-13）

用户明确报告当前Windows 11验证已通过，并指出展示需要优化；后续澄清“浮窗内部UI”指展开的额度详情卡，不是双行悬浮按钮。初始候选设备通过按用户报告记录，不推断具体DPI、多屏、睡眠等逐项证据。

视觉方向沿用已批准的现有设计与跳过效果图决定。以历史v0.4.1的WpfOverlaySurface/OverlayVisualMetrics为来源恢复详情卡内布局：360px卡宽、Segoe UI、28px图标、18px标题/版本徽标、28px额度数值、4px全轨道渐变裁切、紧凑Token带、126px明细标签列、32/46px明细行、右对齐数值及数字突出倒计时、固定头像底栏和细拖动手柄。保留独立版关闭、设置、锁定、Tibo入口及补充Token统计；短高度提供整体滚动。仅复用视觉实现，不引入插件宿主依赖。双行悬浮按钮不改。

Windows托盘按用户要求重新上色，透明矢量蓝色轮廓和橙色眼睛/波形，深色主题采用较浅蓝色保证辨识度；高对比度仍采用系统色。新增托盘浅深色PNG和小高度连续刷新原生UI验证。下一步运行治理/Windows原生CI、核对截图并打包新候选。

验证结果：`./governance check all` 通过；源码8668d60的CI [38338201837](https://github.com/JaceHwang/codex-usage-sidebar/actions/runs/38338201837) 和38338205116两轮均通过Windows/macOS jobs，包括新详情连续刷新、小高度整体滚动、彩色图标导出、完整候选包校验、真实runtime正常启动/退出及安装全生命周期。已实际查看 `.dist/windows-ui-8668d60/detail-light.png`、`detail-dark.png`、`tray-light.png` 和 `tray-dark.png`，核对旧版布局、对齐、颜色与底栏。

本地同源码新候选：`.dist/standalone-windows/candidate-20261013-024713/QuotaBar-0.6.0-windows-x64-candidate.zip`，已通过完整文件、PE x64、runtime摘要、来源快照及ZIP核验；SHA256见同目录SHA256SUMS.txt。仍为未签名开发候选；新版外观待用户安装查看，不将旧候选实机结果冒充新外观验收。

未定位的验证波动：早一轮379dd56在两个Windows runner中均出现正常退出等待10秒超时（界面和包核验通过）。8668d60加入仅PID/阶段的退出诊断后，两轮退出检查均通过，未复现；没有修改超时阈值或关闭检查，也未宣称根因已修复。后续若再次出现，检查隔离数据目录shutdown-state.txt中的阶段并继续定位。

### Windows第二轮详情与图标调整（2026-10-13）

用户指定截图圆形图案作为Windows托盘与程序图标，所有主题同一资源。内置imagegen按截图重建高清图案，原稿保存于windows/QuotaBar.Windows/Assets/IconSource，原生圆形资源编译生成1024px透明PNG及16/20/24/32/40/48/64/128/256多尺寸ICO，剔除边缘杂点并保留白色圆底。应用exe、安装器exe、开始菜单及设置窗口使用该资源；托盘不再根据主题改色。双行浮窗图案和macOS资源不变。

详情卡按最新要求删除累计/最高单日Token、最长运行时长、连续/最长连续天数行，保留周期Token图表；重置和Bank到期行上方为xxx天xxx小时，下方为本地yyyy/MM/dd HH:mm，不足1小时显示0天0小时，到期后钳制0；英文/繁中单位对应本地语言，不影响原提示格式。Tibo移至账号与GitHub之间，显示X标志＋Tibo；X标志形态及黑白配色参考官方品牌指南。顶部额度条间距收紧，详情右上关闭按钮移除，保留锁定及原收起规则。

当前图标资源及交叉编译已完成，新增倒计时单位/边界与既有提示不变的行为验证。下一步Windows原生截图和安装/退出CI、包核验。

第二轮原生截图已实际检查，浅深色托盘PNG像素一致，图案透明圆边、详情时间上下顺序、同行X＋Tibo、统计行/顶部关闭移除均通过。源码25dcc14的Windows UI与包核验通过，但退出测试复现此前超时，诊断为runtime-disposing，不交付该轮包。

补充真实子进程回归：父进程退出、子进程继承stderr仍持有管道时，ProcessTransport原先无限等待drain。旧实现4秒超时失败，修复为最多等1秒后关闭自有stderr读取器后同一回归通过；保留正常父进程退出/自有Job清理，不提高10秒安装验收退出阈值。添加transport子阶段诊断用于Windows原生确认，未将一般管道回归直接等同全部CI问题均修复。下一步重跑原生CI并替换候选。

最终验证：源码60a11de的 [CI 38342929096](https://github.com/JaceHwang/codex-usage-sidebar/actions/runs/38342929096) 中Windows/macOS均成功；另一轮38342925629的Windows job也成功。Windows已通过11项行为、协议/账号/安装事务、真实继承管道清理回归、原生UI/同图标像素检查、完整包/源码核验、真实官方runtime启动/正常退出和实际安装/升级/回滚/卸载。测试夹具Windows目录释放有短暂延迟，清理改为等待子进程退出并进行有限重试；退出验收10秒上限及产品检查未放宽。

实际查看原生浅深色详情与托盘截图，确认两主题同一圆形图案；详情不再显示五项统计行，重置/Bank时间上方天数小时、下方完整日期，底栏X＋Tibo同行，右上无关闭按钮。候选通过CI后以该运行的quotabar-windows-candidate交付，版本仍0.6.0未签名候选，PR #32保持draft。最新UI尚未取得新的Windows 11实机外观反馈，不将之前的设备通过报告重复充当本次验收。

### Windows正式发布授权（2026-10-13）

用户报告全部Windows功能及第二轮UI验证通过，并明确授权推送打包发布。验收依据为用户完整反馈，不虚构具体机器/DPI日志。发布前补齐Windows staged平台支持：精确tag/干净检出、自包含ZIP、来源及摘要文件、Windows native启动退出与安装全生命周期门禁。版本只能通过Release Please PR产生；不覆盖v0.6.0资产。正式二进制未单独实机测试，用户验收针对功能源候选，正式包在原生CI验证，来源说明分开记录。

### Windows v0.7.0正式发布完成（2026-10-13）

PR #32合并为dbecd098，Release Please生成PR #33，仅更新version.txt、manifest和CHANGELOG至0.7.0。四项发布PR检查通过后合并，准确tag为v0.7.0，指向65286812ddc335b97d15fa35b1932cbc344394da。

[发布工作流38345901775](https://github.com/JaceHwang/codex-usage-sidebar/actions/runs/38345901775) 在Windows runner从该tag构建，完整包/源码、实际runtime启动退出、实际安装升级回滚卸载及正式来源报告均通过，上传五项不可覆盖资产并公开。发布页：[QuotaBar v0.7.0 — Windows standalone](https://github.com/JaceHwang/codex-usage-sidebar/releases/tag/v0.7.0)，已设为最新版本；macOS本次not-targeted，仍使用v0.6.0。

公开资产已重新下载至.dist/published-windows-v0.7.0，在干净准确tag检出上运行verify-windows-standalone-release.py通过：ZIP及每文件摘要、PE x64、runtime固定摘要、来源/版本/tag、原生验证记录全部匹配。主ZIP SHA256：5451992bf76a834da6fa764df1cb798abfe0bc0277fc91c10bfe75712c35787d。用户验收来自正式升版前功能源候选；准确升版二进制原生CI验证，未冒充单独实机重验。详见docs/releases/windows-standalone-v0.7.0.md。


### macOS 详情页底栏 X＋Tibo（2026-10-13）

用户要求参考 Windows 详情页底栏新增 Tibo 的 X 按钮，并明确选择直接沿用 Windows 样式、跳过效果图。当前授权为 macOS 功能实现及本地验证，不沿用此前 Windows 公开发布授权。

视觉简报：以 Windows 同行黑白 X＋Tibo 及现有 macOS 底栏为依据，保持简洁克制、现有高度与悬停样式；放在账号和 GitHub 之间，账号过长截断；固定 360pt 详情卡，三语言提示/无障碍标签，使用原生按钮键盘操作及现有链接打开路径。跳过原因是用户要求沿用 Windows 现有样式。

实现：QuotaDetailPanel.swift 将 informationEntry 接入底栏，复用通用 QuotaFooterLinkButton；X 使用 Windows 同一矢量路径，随浅深色显示黑白，目标为 https://x.com/thsottiaux。既有 macOS 其他详情内容保留。新增底栏实际点击转发和同行位置回归，并更新既有视觉控件计数。

验证：新增集成断言在未实现时因找不到 Tibo 按钮失败，实现后完整 Swift 159 项测试通过，release 构建通过。导出简中/繁中/英文浅深色及悬停共 12 张原生截图，实际查看简中浅深色，确认 X＋Tibo 同行且无重叠。首次测试使用 CommandLineTools 缺少 XCTest，改用仓库规定的 /Applications/Xcode.app/Contents/Developer 后正常。governance check all 的 Swift、10 项 macOS 安装事务及签名检查通过，Windows 阶段因 dotnet: command not found 停止；不标为全量通过。

状态：源码实现及本地测试完成；未安装、未实机点击浏览器、未执行新 CI、未提交/推送/发布，版本不变。下一步补充安装实机验收；Windows 全量检查需具备 .NET SDK 的环境。


### macOS 底栏提交与本机安装授权（2026-10-13）

用户明确“推送提交代码，暂不发布，本机安装”。范围为提交并推送开发分支、构建和本机安装候选，不发布、不合并版本 PR、不修改产品版本。找到既有 SDK $HOME/.local/share/quotabar-dotnet/dotnet 后，PATH=$HOME/.local/share/quotabar-dotnet:$PATH ./governance check all 完整通过，补齐此前未运行的 Windows Core 行为测试及 Windows 应用/安装器/UI 测试项目编译；Windows 原生 UI 不在 macOS 上执行。下一步从源码提交构建签名候选并事务安装，核对进程与额度状态。


本机安装结果：功能提交 cc3e660 已推送至 codex/feat/macos-tibo-footer，draft PR #35。最终候选 .dist/standalone-macos/candidate-20261013-144046 的来源是干净 cc3e660，版本仍为 0.7.0 开发候选；完整 Swift 测试、release 构建、严格签名和 DMG 校验通过。事务安装至用户 Applications/QuotaBar.app；安装件与候选可执行文件逐字节一致，来源提交/干净状态及严格签名复核通过。应用 pid=85476，phase=ready、has_quota=true、host_ui=false、floating_visible=true，现有账号可继续查询额度，回退备份和登录数据保留。首次候选标记提交前 dirty 来源，已由干净提交候选重新安装替换；不作为最终交付。

未执行真实浏览器点击及新平台实机矩阵；draft PR 待 CI/审查，不合并、不公开发布。当前本机安装与提交推送目标完成，后续按用户授权处理审查或发布。


### 跨平台远程更新通知分析（2026-10-13）

用户要求分析 macOS/Windows 远程更新通知，没有授权实现或部署。已核对两端源码、发布工作流、v0.7.0/v0.6.0 公开资产及官方通知文档，方案见 docs/UPDATE_NOTIFICATIONS.zh-CN.md。推荐第一阶段平台清单＋低频检查＋本地通知，明确退出后不接收；实时 SSE/WebSocket 和 APNs/WNS 作为不同需求的选项。平台版本错位是必要边界：Windows latest 0.7.0 不得误报为 macOS 正式更新。规划需将候选/正式来源、通知权限、去重、失败回退和平台独立验证纳入。当前仅完成分析，未实现、未运行通知实机测试、未部署服务、未发布。下一步按用户选择细化实施范围与 UI，保持既有暂不发布要求。


### GitHub Pages 更新通知实施（2026-10-13）

用户授权按 GitHub Pages updates.json 方案开发，查看三种效果图后选 A。视觉决定：现有设置底部增加分隔线、原生复选框、当前/可用版本与状态、小按钮和同行操作；保留其他设置与图标，短屏滚动。默认自动检查开启、系统提醒关闭；macOS 用户开启提醒时请求权限。当前范围为功能开发、候选验证，不发布产品或启用远程 Pages。

已实现：Swift/C# 平台清单解析、稳定版本数字比较/minOS/严格 HTTPS 发布页校验、去重/跳过/24h 稍后策略；两端独立异步请求、15–20 秒超时、256KiB 限制、ETag/304、6 小时带抖动检查、失败退避和手动节流；AppKit UserNotifications 与 NotifyIcon 显示事件确认；A 设置、手动菜单入口和可滚动布局。发布生成器遍历公开发布，按完整平台资产、来源提交/版本/tag/干净状态、摘要及 Windows 原生验证报告筛选，避免跨平台 latest 错位。Pages 工作流串行、固定 action SHA、执行默认分支代码，只在 QUOTABAR_UPDATE_FEED_ENABLED=true 时运行，当前未启用。

审查修复：Windows 中断响应体 IOException 可恢复；macOS 通知提交完成保留新 snooze，并在请求权限/发送/退出时检查生命周期；Windows 退出立即取消更新且可重复 dispose，实际 BalloonTipShown 才标记已提醒，未显示保留 30 分钟重试资格。macOS 未打包宿主不调用需 app bundle 的通知 API，保留 UI 降级。短屏 document flipped 保证设置从顶部开始。

证据：Swift 原生更新界面/并发检查失败恢复/完整短窗口可滚动并显示新版本操作测试通过；已查看浅深色更新区域与短屏可用更新截图。生成器 4 项测试通过，并从真实公开资产读取证明与摘要，得到 macOS 0.6.0、Windows 0.7.0。Windows Core 测试、应用/原生UI测试跨编译通过；新增原生测试覆盖中断响应流、显示设置和可用更新动作，待 Windows CI 实际执行。部分 GitHub metadata 请求遇 EOF，生成器有界重试成功；失败时不替换已部署清单。

尚未启用 Pages、未真实发送系统通知、未安装本轮候选、未产品发布。下一步最终完整治理与候选验证、draft PR 原生 CI、实机通知权限/点击验收；远程清单启用需要单独确认，不以当前官方通知 API 及 mock 网络测试代替设备验收。

源码 1ceb939 的 CI 38417722724 两平台通过：Windows 原生更新设置/发现新版/响应流中断恢复、完整候选/来源验证、实际运行时启动退出和安装全生命周期均通过；macOS完整测试/签名包验证通过。干净提交候选 candidate-20261013-225618 已本机事务安装，pid=99654、phase=ready、has_quota=true，既有账号可用。实际打开更新设置，默认自动检查开启/提醒关闭；手动检查在 Pages 尚未部署时正确提示失败且额度继续刷新。未触发用户系统通知权限对话框或发送真实更新通知。

本机原生截图发现固定高度留白偏多，追加修整为按设置内容自动调整高度、更新区和分隔线全宽，内容变化重新计算可滚动高度。166 项 Swift 测试与短屏动作测试通过。下一步补齐该修整最终治理/候选/CI及安装；仍不启用 Pages 或发布产品。

追加实机布局修复：设置的账户状态在显示后从一行扩展为三行，紧凑窗口需要随额度状态渲染重新计算内容高度；否则检查按钮会落到初始视口下方。已将重排接入 render 与重新打开设置，仅在高度改变时调整窗口，并在测试中模拟三行账户状态，验证初始检查按钮完整可见与短屏滚动。浅深色 Windows CI 截图已下载并实际核对，含可用版本和三项操作，无重叠。

最终补齐候选来源显示：两端设置依据随包 PROVENANCE 标明“开发候选”，版本比较仍使用纯数字版本，避免将本机候选误认作正式发布；未知来源保守显示为候选。Windows 还为损坏本地更新策略的 null 值恢复默认策略，原生测试覆盖这种恢复后跳过版本的路径。


最终实施验证（源码634e5b7）：CI 38420826360 两端全部通过，包含 Windows 原生新版本操作/候选标识/损坏策略恢复/中断响应流测试、完整候选与来源检查、真实运行时启动退出及实际安装全生命周期；macOS 166 项 Swift 测试、签名 app/DMG 候选核验通过。PR #36 仍为 draft，基于未合并的 #35。

本机最终安装 candidate-20261013-231737，来源为干净634e5b7，可执行文件与候选一致、严格签名通过；pid=2329、phase=ready、has_quota=true。实际打开最终设置核对开发候选标识、自动检查默认开/提醒默认关、账户三行状态加载后检查按钮完整可见，版本清单未部署时提示检查失败且额度继续正常查询。系统通知权限/真实提醒与点击、Windows 用户设备验收仍未执行；不将 CI mock网络或已发布旧版本验收替代这些证据。

源码实现、提交推送、两端 CI 和本机候选安装目标完成。Pages API 返回404，尚未启用站点或部署文件；工作流开关未启用，未发布产品。远程激活需合并关联 draft PR 并在 GitHub Pages 配置 Actions 发布来源，当前保持关闭，操作和验收步骤见 docs/UPDATE_FEED_OPERATIONS.zh-CN.md。
### PR #35/#36 合并授权（2026-10-14）

用户明确合并两项功能 PR，继续保留暂不发布的边界。#35 与 main 仅进度文档冲突，保留 Windows 正式发布记录与 macOS Tibo 实现/安装证据；不删除任何功能代码或已发布记录。#36 原先基于 #35，将在 #35 合并后对齐 main 并重新核对 CI。自动生成的 Release Please PR 保留未合并；Pages 工作流开关保持未启用。


PR #35 已合并为 f9208cfa4e315c89d4974254f9f556e6d959ecfb；同步源353770f的两轮CI与治理全部通过。GitHub GraphQL短暂EOF后，REST重新确认merged=true与准确合并提交，未重复合并。#36已自动改为main基分支；本地同步合并后的main，仅进度文档冲突，保留更新通知全部实施、CI和实机记录。下一步运行完整治理并重新执行原生CI，再合并#36。版本仍0.7.0，不合并任何版本PR，不启用Pages。

合并完成：#36 最终源 c932fe6 的 CI 38433985378、38433975183 两端原生检查及治理全部通过；按精确 head 守卫 squash 合并为 f7ef206954597a34999638073153453d5f55a4a3，REST 确认 merged=true、base=main。#35/#36 均已关闭并合并。Release Please PR #37 保持未合并，未启用 Pages，未发布新安装包。本轮仅更新合并状态，未再次安装候选或执行真实通知设备验收。
### HTTPS 更新说明扩展（2026-10-14）

用户要求在静态 HTTPS 文件保存更新内容并随提醒显示，明确沿用 A、跳过新效果图。新增可选 summary/releaseNotes，生成器从公开稳定 Release 正文提取纯文本，macOS/Windows 系统提醒显示摘要，现有可滚动更新设置显示全文或摘要回退。兼容旧清单，字段有长度限制，版本、URL 和资产来源验证边界保持。

本地完整治理通过：Swift 167 项、清单生成器 6 项、既有安装/治理检查及 Windows Core 行为测试通过；Windows 应用及原生测试跨编译零警告错误。已查看 macOS 原生短窗口截图，说明与三项动作无重叠。独立代码审查未发现阻塞问题，补强说明内容与 Unicode 长度测试。Windows 原生执行、实际系统通知设备投递尚待验证；未启用 Pages、未发布产品。

最终验证：功能源19e734e的CI 38436516419两端通过，包括Windows原生更新说明渲染、候选/来源核验、运行时启动退出及安装升级回滚卸载；浅深色截图已实际查看。干净macOS候选candidate-20261014-011101已本机事务安装，来源19e734e、二进制一致、严格签名通过、phase=ready且has_quota=true。草稿PR #38已推送，保持不合并、不启用Pages、不发布产品；真实系统通知设备投递和Windows用户设备验收仍未执行。

### 启动与每日更新检查（2026-10-14）

用户要求两端每次启动检查且每日一次，并明确失败保留短间隔重试。启动仍延迟约30秒，去除上次成功记录对新进程的启动抑制；成功后等待完整24小时，去除成功间隔随机抖动；既有失败指数退避、开关、手动节流和单请求合并保持。注入时钟用于直接验证真实控制器的时间边界。

本地完整治理通过：169项Swift测试（新增启动/24小时边界、失败5/10分钟退避、自动关闭与手动检查回归）、6项清单测试及Windows Core检查通过；Windows应用及新增原生调度测试跨编译零警告错误。旧调度在启动与每日间隔断言上先失败，修复后通过。Windows原生执行和本轮候选安装待完成；不以跨编译代替设备/CI。

最终调度验证：功能源a07de5c的CI 38440792346、38440784711两端全部通过，含169项Swift测试、Windows原生启动/24小时/失败退避/开关测试、候选来源验证、运行时启动退出及安装升级回滚卸载。独立代码审查无阻塞问题。干净macOS候选candidate-20261014-014232已事务安装，来源a07de5c、二进制匹配、严格签名通过，phase=ready且has_quota=true。PR #38保持draft，未启用Pages或发布产品；真实通知设备投递和Windows用户设备验收仍未执行。

### Pages 首次正式部署（2026-10-14）

用户明确启用部署Pages。部署工作流只执行main；为包含此前批准的更新说明与每日/启动调度，#38在最新c35eca9两端CI及治理全部通过后，以精确head守卫合并为f321da6238ae28d16e684f3f3ff792f6bca7e90f。Pages原站点不存在，已设workflow构建、HTTPS开启、github-pages环境只允许main；仓库开关QUOTABAR_UPDATE_FEED_ENABLED=true。

工作流38441971437构建和部署成功，公网updates.json成功读取且与本地预生成一致，macOS 0.6.0与Windows 0.7.0各自包含更新摘要及完整说明。本机安装0.7.0候选的检查按钮实测恢复为“未发现更新版本”，不推荐降级，额度继续正常。未发布新版安装包、未覆盖资产、Release Please #37保持未合并；真实新版通知设备投递和Windows设备联网验收仍待执行。本轮部署记录保存在独立文档分支，未直接修改main。

### v1.0.0 发布与 macOS 启动阻塞（2026-10-14）

Release Please PR #37从0.8.0更新为1.0.0，生成版本文件及manifest，原生CI与治理全部通过后合并为31220290077a39feee778743165853b61ae3b2ba；v1.0.0准确tag指向此提交。macOS发布38495305538、Windows发布38495644357成功，10项资产公开且下载后标签/源码/摘要验证通过；Windows含原生运行时启动退出及安装生命周期证明。Pages38495916549已推进两平台1.0.0。

重要实机阻塞：公开macOS DMG安装后1.0.0进程在Bundle.module初始化处SIGTRAP；Xcode26.5生成的SwiftPM访问器寻找app根目录的资源包与CI构建目录，而打包器将资源放在标准Contents/Resources。现有签名/摘要验证未运行实际App，也未隔离CI构建目录，未发现该问题。公开WindowsZIP复核通过。已回滚本机至既有可用候选，保留账号设置；发布页标注macOS已知故障，资产未覆盖。当前不能认定两端可用发布目标完成。

### macOS 资源与启动门禁修复（2026-10-14）

已确认Xcode26.5生成的Bundle.module绝对构建路径掩盖了安装件错误。新资源定位器优先读取标准AppKit资源目录，已安装App不执行SwiftPM模块访问器，开发/测试宿主保留模块回退。实际smoke脚本先在旧公开1.0.0上复现失败，并在可用本机候选上通过，证实不是测试环境假失败；新增真实进程清理测试覆盖没有诊断的启动挂起、App已退出而运行时忽略SIGTERM的情况。

构建与发布验证增加隔离用户目录、隐藏整个构建目录后的真实App/官方运行时启动退出；生成器要求macOS外部来源记录包含nativeMacOSStartupExit=true。没有证明的旧macOS包不再推荐，允许仅保留有效Windows条目；CLI入口和单平台输出有直接回归测试。源码版本保持1.0.0，修复候选属于开发候选，禁止覆盖已公开v1.0.0资产。代码审查发现的单平台输出KeyError与早期启动失败进程清理问题已修正，最终治理与CI继续验证。


### 原生进程识别核对（2026-10-14）

Xcode26.5 CI中的资源修复App已进入needsLogin，但原先基于ps comm的子进程路径检查失败。改为libproc读取内核可执行路径并规范化，保留直接父子关系和App Helpers边界；失败时输出相关进程路径以继续定位。新增长路径/符号链接真实进程测试，3项清理测试通过。候选App隐藏构建目录后的启动、官方运行时连接、正常退出与目录恢复通过；完整governance检查通过。此次脚本修复仍需原生CI验证，不能据此宣布CI故障已解决。

### 修复合并与安全清单部署（2026-10-14）

PR #39以81564ea合并；d34e335上的push与PR两轮CI均通过macOS Xcode26.5真实App启动、内嵌官方运行时、退出及Windows原生打包安装验证，治理全部通过。Pages部署38501099501成功，公网updates.json复核schemaVersion=1、仅windows-x64=1.0.0；macOS缺少原生启动证明的公开包已撤回推荐。Release Please生成PR #40版本1.0.1，等待用户选择两端统一或仅Mac修复版，尚未合并或公开发布新版本。CI候选下载仍在进行，尚未本机验证安装；本机保持之前回滚的可用候选。

### 双平台 v1.0.1 正式发布（2026-10-14）

用户明确授权两端统一1.0.1。生成PR #40的原生CI与治理全部通过，合并600e6d1c0d28b98d8fbd0bc4c8afefeed6be89cb，准确tag为v1.0.1。macOS发布38507194654及Windows发布38507461430均成功；保留历史v1.0.0资产及Mac故障说明，不覆盖tag或安装包。macOS公网DMG下载后摘要/签名/源码/官方运行时/实际启动退出全部通过，事务安装至本机，PID29955、phase=ready、has_quota=true，账户设置保留。Windows公网ZIP完整复核通过：准确tag/源码、全部摘要、PE x64、运行时、载荷及原生启动退出和安装生命周期证明一致，未新增Windows实机人工验收声明。最终Pages部署38507914521后的公网GET已验证两平台均为1.0.1、下载链接与更新说明正确，无pending状态。


### 双语 README 图文介绍（2026-10-19）

本次授权为中英文 README 改写，参考 iCode 的功能分节与图文说明方式；不涉及产品功能、安装或新版本发布。两版增加常驻入口、额度详情、隔离运行时与原生设置的介绍，补齐已实现的更新检查行为。新增三张仓库内 SVG 功能示意图，正文和图内均标注为示意及示例数据，不作为实机截图或设备验收证据。

公网 HTTPS 更新清单确认 macos-arm64 和 windows-x64 均为 1.0.1，README 下载入口从旧版本同步至对应正式资产。保留 macOS 本地签名未公证、Windows 未签名，以及 Windows 人工验收和 CI/下载验证的不同边界。改动文件为 README.md、README.zh-CN.md 和 docs/images/ 下三张 SVG；本记录同步维护。

验证：`python3 scripts/validate-standalone-repo.py` 通过；三张 SVG 经 rsvg-convert 渲染并逐张检查，无文字截断；`git diff --check` 通过。纯文档与配图改动，未运行产品构建、Swift/.NET 测试或新增设备验收。下一动作：按需审阅并提交文档分支；最低系统、多屏及长期运行验收继续独立跟踪。


### README 替换为真实运行截图（2026-10-19）

用户明确要求将功能示意图换成软件实际运行截图。通过原生 UI 工具捕获本机正式 QuotaBar v1.0.1 的真实悬浮按钮及原生设置；设置截图按功能裁出偏好区和更新区，排除账户邮箱，未替换额度或合成界面。中英文 README 共用三张 PNG，明确平台为 macOS、界面为简体中文，不声称 Windows 截图。删除上一轮三张 SVG 示意图，详情交互仍以文字说明。

验证：逐张检查 PNG，确认可读且不包含邮箱；`python3 scripts/validate-standalone-repo.py`、`git diff --check` 和看板校验通过。仅修改文档及截图，未运行产品构建、Swift/.NET 测试或新增 Windows 实机验收。下一动作：审阅并按需提交当前文档分支；后续取得 Windows 原生截图时另行补充。


### README 分语言截图与详情、两行菜单栏补齐（2026-10-19）

按用户最新要求，中文和英文 README 分别使用真实简中/英文界面，新增额度详情卡和 macOS 菜单栏两行数据截图。共十张 PNG，覆盖悬浮、菜单栏、详情、设置与更新；通过真实设置切换语言并临时开启菜单栏额度，无合成、改字或数据替换。设置裁去账户状态区，详情裁去含账户信息的底栏；截图来源与裁剪范围记录于 docs/images/README.md。英文详情保留真实的既有文案截断及 Token 不可用提示，未改产品实现。两版明确 macOS 平台，不声称 Windows 截图。拍摄后恢复原跟随系统语言、菜单栏图标模式，关闭设置。

验证：十张 PNG 逐张目检，确认语言匹配、无账户邮箱、菜单栏两行完整，英文既有详情文案截断如实保留；文档本地链接/HTML 图片引用、PNG 格式、`git diff --check` 与看板校验通过。未运行产品构建或 Swift/.NET 测试，本次不修改产品或发布。下一动作：审阅并按需提交当前文档分支。


### 图文 README 提交推送验证（2026-10-19）

用户授权提交推送本次双语 README 及十张脱敏实机截图。初次完整治理检查在 Windows 阶段因 PATH 缺少 dotnet 停止；找到已有 SDK 后，使用 `PATH="$HOME/.local/share/quotabar-dotnet:$PATH" ./governance check all` 完整通过，包含 Swift、安装事务、启动清理、签名选择、Windows Core 行为/协议测试及 Windows 应用、安装器和 UI 测试项目编译。macOS 上未执行 Windows 原生 UI 实机测试，不据此扩大验收声明。

本次仅提交文档与截图，不改产品版本、不发布安装包。下一动作：推送 codex/docs/visual-readme 分支并创建文档 PR，等待远程 CI 与审阅；不自动合并。

## 2026-10-21 额度表情与提醒（实施中）

用户批准完整设计与开发计划，双平台四项独立可选功能：B软萌电池表情、确认恢复提醒、局部2秒庆祝、Bank72/24小时提醒；默认全部关闭，不授权公开发布。工作分支codex/feat/quota-moods-reminders，隔离工作区实施。

已实现首轮源码：原始完整查询与UI合并快照分离；Swift/C#恢复候选确认与Bank分阶段去重；版本化原子状态存储；两端设置、通知路由、静态角色与可取消局部星光。Bank仍只读，未新增服务/API/运行时版本。

验证阶段：初始Swift/C#缺少接口的失败测试已观察；首轮共享恢复序列、Bank边界/替换库存、存储/队列及Swift既有回归通过，Windows工程和原生测试工程本地交叉编译0警告。新增角色原生PNG已生成并开始视觉检查。完整治理、原生CI、候选包与实机验收尚待完成，不宣称上线。

关键决定：角色仅20pt图标，不照搬概念图放大的浮窗；恢复只消费完整新鲜查询并两次确认；写入提醒收据失败不通知；Bank发送前核验原权益仍存在；不从显示缓存推导到期提醒。

下一步：收集升级反馈，补充未逐项执行的DPI、多屏、最低系统和读屏器矩阵；本轮发布已完成。

本地完整治理检查正在复跑。旧Bank缺失明细断言按已批准的新文案更新，未删除数据缺失与零权益区分测试；新增发送前权益替换核验、首见24小时跳过72阶段、账户/套餐/时长变化抑制、两主题原生渲染与四开关持久化覆盖。

### 实施与审查修复证据

四项功能源码、三语言设置与详细规格/计划已完成。142项Swift Core、46项AppKit及C#核心/协议/安装事务、Windows应用/Setup/原生UI测试工程交叉构建通过，完整governance通过。独立审查两项P2已先复现后修复：排队Bank通知复核availableCount；恢复必须有明确套餐和正数周期时长。另补充坏状态文件先见未知Bank明细时的抑制基线回归。两主题原生角色PNG和Windows设置截图已检查。

原生CI39543168371（67a4dcb）、39543546995/39543627047（82bd495）双平台通过，含Windows原生UI、候选打包、启动退出和安装事务。审查后补充的最新损坏状态回归将由下一准确HEAD CI验证，不能用旧CI代替。草稿PR #43，不合并、不发布。

本地macOS候选82bd495完整构建、严格签名和DMG校验通过。隔离启动的产品启动/子进程退出检查已通过，但第一次操作误把native源码目录作为隐藏构建目录并与测试并行，恢复发生竞争；源码从保留目录完整恢复，git状态复核无丢失，单元测试重新通过。该次脚本整体不计通过，将使用native/.build串行重跑。

待补：系统通知权限/真实点击、真实账户自然恢复及Bank临期、Windows100/150/200%DPI/多屏、两端长期运行矩阵。未进行候选覆盖正式版安装；未公开发布。

### 最终功能提交f821129验证

原生CI39544046401在f82112909440633d28ad3ea929863f592e1180e7双平台成功，PR43全部8项检查成功，含Windows原生UI/完整包/实际运行时退出/具体安装升级回退卸载。此项与交叉编译结果分开记录。

本地最终候选candidate-20261021-122702来源f821129、clean、本地开发候选、版本仍1.0.1。完整构建、严格签名、DMG校验通过；使用native/.build串行执行隔离启动脚本全程通过，清理恢复成功，无隐藏源码目录遗留。最终原生表情3项渲染/交互测试重新通过并检查深色表情对比度。此前目录竞争失败已由此正确复跑覆盖，不隐瞒原始失败。

开发规格与计划、隐私/排错/双语README已同步。保留Draft PR43，不合并，不公开发布。系统真实通知权限/点击、自然额度恢复和真实Bank临期、Windows DPI/多屏、两端长期占用仍待人工验收。应用不额外播放声音；Windows托盘提示音遵循系统设置。

## 2026-10-21 默认开启调整

- 用户最新决定：额度表情、恢复提醒、小庆祝、Bank 到期提醒全部默认开启，覆盖原规格默认关闭的决定。
- 无保存配置及缺失字段默认开启；已有显式关闭值保持关闭；不改变浮窗可见性、恢复确认、Bank 去重或只读边界。
- macOS 在任一提醒开启时检查通知权限，仅未决定时请求；拒绝后提供系统设置提示。Windows 沿用托盘能力。
- 实现与本地验证：已完成；完整治理通过（Swift Core142 + AppKit47，Windows Core及原生UI交叉编译）。6b5786e 的原生 CI39548520391 双平台通过，含原生UI、候选载荷、运行时启动退出和Windows安装生命周期；更新候选已上传该CI。本次变更前的本地候选不含默认开启调整，勿混用。
- 公开发布仍未授权；真实系统通知、自然账户事件及设备矩阵继续单独验收。

## 2026-10-21 B 方案界面与交互优化

- 用户选择：完全按 B 效果图，见 `docs/superpowers/specs/assets/quota-settings-concept-b.png`。本次视觉门禁已通过；保留原品牌资产、实际周期文案和全部账户/更新操作。
- 范围：左侧账户/显示/额度表情与管理/更新导航、绿色开关、行内五种图例、通知与Bank图示、底部账户/外观/通用区域；支持三语言与浅深色。窗口可滚动，避免小屏无法访问。
- 浮窗角色28pt（原20pt），保留30pt高度；恢复改为紫色星星眼、举手、张嘴和金色星光，区别于绿色充足微笑。
- 恢复通知规则调整：恢复提醒或小庆祝任一开启，同一确认事件只通知一次；庆祝预览同步发送明确示例通知，不改真实基线/收据。浮窗隐藏时仍不主动显示动画。
- 右键先清除详情固定/锁定并隐藏，菜单期间禁止悬停计时重开；离开再进入后恢复悬停。
- 已实现：两端源码；Swift144 Core＋54 AppKit测试通过，三语言浅深色截图已生成并核对；Windows13/13核心行为回归及原生工程交叉编译通过。审查发现macOS重复设置不同步与账户摘要过期，已用失败用例复现并修复。
- 本机候选：a9cdb65 clean，`candidate-20261021-152834` 构建、签名、DMG及隔离启动退出通过；已事务替换 `~/Applications/QuotaBar.app` 并核对安装路径进程。原生UI可访问性树确认四项开启、五状态图例和B设置页可见。Windows原生CI39562148342通过，截图已检查；发现默认方角按钮与B不符后补圆角/暗色样式，补丁交叉编译通过，最终312a84d原生CI39562702421两端成功，Windows圆角暗色截图已复核；安装后的macOS实际导航切换通过。Windows设备矩阵及真实自然恢复继续单独记录。本次不公开发布。

- 最终macOS通知错误提示修复1920c64：198项Swift测试通过，`candidate-20261021-153943` clean构建、签名、DMG及隔离运行时启动退出通过；已事务安装到`~/Applications/QuotaBar.app`并核对源码来源和安装路径进程。1920c64原生CI39563449006双平台成功（含候选、运行时及Windows安装生命周期）；Windows源码与已通过312a84d一致。

## 2026-10-21 双端实机通过与发布授权

用户明确反馈两端实机测试通过，并要求更新版本与README后推送发布。将该反馈记录为用户设备验收，不推断未提供的Windows版本/DPI、自然恢复、VoiceOver和长期矩阵明细。两端统一读取Release Please管理的version.txt，不手工修改产品版本。发布从新版本准确tag构建，资产不可覆盖；公开下载、来源校验、两端版本和更新清单均需验收后才记完成。

已准备：中英文README的新功能、默认值、庆祝通知关联、B侧栏设置说明和脱敏原生渲染；双平台安装说明及验收状态同步中。当前发布尚未完成。

发布前检查发现仓库更名为QuotaBar后旧Pages路径404，新路径正常返回两端1.0.1。两端客户端及清单生成器仍固定旧名称，会阻止更新。Swift/C#/Python回归先验证失败，现修正为新入口与新资产路径；客户端保留新旧两个精确发布页白名单，旧包不覆盖。需要新源码CI通过后再合并发布，旧版本用户需手动更新。

发布前更新地址修复验证：完整治理通过（Swift145 Core＋54 AppKit，Windows14/14行为、协议/安装回归及原生工程交叉构建零警告）；清单生成器10项通过，实际读取公开Release生成两端1.0.1预检清单成功。当前补丁仍需准确HEAD原生CI后合并，不以旧候选替代。

## 2026-10-21 双平台 v1.1.0 正式发布

- 用户确认两端候选实机通过并授权发布。PR #43准确功能源6614e9f的两轮原生CI与治理全部通过（39571412660/39571421128、39571412730/39571421144），合并d36fe5f。发布前补修仓库更名后的更新地址404，Swift199项、Windows14/14行为与协议/安装回归、清单生成器10项及完整治理通过。
- Release Please生成PR #44，统一version.txt/manifest至1.1.0；检查39573032930/39573032869成功后合并6b511f4f83e244af43b842cab8ebe028af79a996，准确tag为v1.1.0。未手改产品版本，未覆盖历史tag或资产。
- macOS发布39574187572、Windows发布39574723747成功，10项正式资产公开，两端availability均available。公开DMG下载后摘要/签名/版本/源码/官方运行时以及隔离构建目录的真实启动退出通过；Windows公开ZIP下载后完整载荷、PE x64、版本/源码/摘要及原生启动退出和安装升级回退卸载证明复核通过。Windows包未在此macOS主机上执行，不扩大用户设备反馈的覆盖范围。
- Pages39575070102部署成功，公网GET https://jacehwang.github.io/QuotaBar/updates.json 确认两端1.1.0、准确发布链接、摘要与更新说明。旧版v1.0.1的10项资产ID、大小、摘要与发布前一致。旧更新地址已404，旧客户端需手动安装新版恢复更新检查。
- 本轮未再次覆盖本机已验收候选；公开DMG实际启动使用隔离账户，不改变用户登录和设置。最低系统、逐项DPI/多屏、VoiceOver、自然恢复/真实Bank临期与长期矩阵仍不声称通过。详细记录见docs/releases/quota-experiences-v1.1.0.md。

### v1.1.0 本机正式版安装（2026-10-21）

用户要求卸载本地旧版并安装公开v1.1.0。已校验公开下载摘要及严格签名，用同页安装器卸载旧1.0.1候选（移入可恢复备份、保留账户设置），再安装至~/Applications/QuotaBar.app并恢复原登录启动。安装后版本1.1.0，应用及内嵌运行时摘要与公开provenance完全一致；PID52820，phase=ready、has_quota=true，startup-status=1。DMG已卸载。未清除认证目录、未修改公开资产；本条为本机安装记录，不新增Windows设备验收声明。

## 2026-10-22 macOS 悬浮按钮日期数字裁切修复

- 用户截图中的重置时间末位裁切已复现：NSAttributedString.size()不包含NSTextFieldCell的绘制内边距，原中文文字区域174pt而实际需要177pt；英文同样短3pt。按实际cellSize计算文字宽度，独立预留关闭按钮槽位，并去掉304pt的任意上限，仍通过工作区约束保持屏内。
- 用户确认沿用已选B风格直接修复；保留28pt角色、30pt浮窗高度、两行字体与原交互。未新增产品版本或修改公开v1.1.0资产。
- 回归先在原实现出现6次预期断言失败，修复后8项浮窗测试通过；完整Swift145 Core＋56 AppKit通过。新增简/繁/英文100%及双位月份日期、浅深色、悬停关闭间距与长状态文案覆盖，原生截图已核对。
- 本机candidate-20261022-113932为local-development-candidate（未提交源码）；构建、严格签名、DMG校验和隔离运行时启动退出通过。通过事务安装器替换~/Applications/QuotaBar.app，保留账户、设置、备份与登录启动；安装后应用/运行时摘要匹配候选，startup-status=1。此次只改macOS，Windows原生验收及CI未运行；尚未公开发布此修复。

## 2026-10-22 设置子页面UI调研

用户要求结合四页截图调研GitHub现代/苹果风格；明确先给调研和文字方案、暂不生图。已对照AppKit源码并检查Ice、Stats、Pearcleaner、sindresorhus/Settings公开设置页源码与说明；建议保留B侧栏和角色，统一设置行/右侧控件/按钮层级/弱分隔线，清理跨页重复设置，账户按状态呈现动作。详细提案：docs/superpowers/specs/2026-10-22-settings-ui-research.md。当前仅调研完成，设置页代码未改、未构建新设置UI、未新增发布授权；待用户确认文字方向后实施。此前浮窗裁切修复及本地候选保持。

## 2026-10-22 设置优化开发（进行中）

用户已要求按调研提案开发，覆盖macOS/Windows四个子页。保留B侧栏、电池角色与现有功能/偏好；采用共同设置行、右侧控件、弱分隔、受限正文宽度；账户动作按状态呈现，重载归入故障排查；删除跨页重复设置和重复预览；更新页保留现有策略并增加检查进度。macOS使用NSSwitch，Windows保持WPF可访问开关，不改版本和公开资产。

首次新回归在旧实现出现14次预期失败，覆盖重复项、开关位置、正文宽度及账户状态。macOS现已通过145Core＋59AppKit；另新增24种三语言/主题/页面原生渲染及最小窗口滚动检查，4项聚焦通过。渲染测试修正为使用AppKit alignment rect而非含绘制扩展的frame；修复初始document零宽导致约束冲突。Windows已实现同等信息组织，UI项目交叉构建零警告，原生CI和截图仍待验证。完整治理首轮通过，直接更新视图的旧测试固定高度与新布局冲突正在修正。独立审查进行中；当前不声明本轮候选安装/CI/实机/发布完成。

设置优化验证里程碑：完整治理最新通过（Swift145Core＋60AppKit、Windows14/14核心行为与协议/安装回归，原生UI工程交叉编译零警告）。24种页面渲染核对与840pt最小窗口边界/末项滚动回归通过，日志无布局冲突。独立审查发现Windows通知失败提示在Build后丢失及缺少通知设置入口，已保存可本地化的状态并补充ms-settings:notifications按钮和重建回归；补齐WPF末项滚动完整可见断言。Windows原生CI待本轮提交运行。

### 设置优化最终交付（2026-10-22）

- 源码1cc9971原生CI39721503294双端全程成功（含UI、候选、官方运行时启动退出、Windows安装升级回退卸载），治理39721503231成功；Draft PR46全部4项源码检查成功，保留草稿，不合并/发布。
- 本地完整治理通过：Swift145Core＋62AppKit，共207项；Windows14/14核心行为及协议/认证/安装回归，Windows原生项目交叉构建零警告。24种Mac页面渲染、840/900/1400pt布局、三语言浅深色和滚动末项检查通过；Windows最后源码原生UIA、三语言/主题/页面及滚动断言通过，截图已下载复核。
- 曾真实失败的WindowsUIA开关不保存回归已修复为状态事件保存；权限提示与更新结果采用语言中立状态，切换语言重建不保留旧文案。独立审查重要问题已全部修复并复核关闭。失败记录保留在验收文档，不把旧失败run写成通过。
- Mac候选candidate-20261022-121349：2dc2319 clean，本地开发候选，版本1.1.0。签名、DMG及隔离启动退出通过；事务安装完成，账号/偏好/登录启动保留，PID69467 ready且真实额度可用。应用/运行时摘要匹配，84个原生来源文件与最终Windows专属视觉补丁后的源码逐项一致。
- 本机真实AX检查已验证原生switch角色/标签/当前值、导航、五状态、测试与通知设置入口；未将API辅助技术调用当成完整VoiceOver/Narrator语音或全部键盘/系统设置矩阵。Windows结果为原生CI而非新的用户Windows设备反馈。详见docs/validation/2026-10-22-settings-ui-polish.md。

## 2026-10-22 设置优化实机通过与发布授权

用户明确反馈实机测试通过并要求推送合并发布。记录为用户设备验收，不推断未提供的逐项DPI/读屏/最低系统矩阵。PR46与main的冲突仅在进度与文档索引；保留新设置记录及主分支既有发布证据，功能源码无冲突。准备重新执行治理与准确HEAD原生CI，再合并功能PR、审查Release Please版本PR，从准确tag分别发布两端并复核公开资产和更新清单。

## 2026-10-22 双平台 v1.2.0 正式发布

- 功能PR [#46](https://github.com/JaceHwang/QuotaBar/pull/46)与安装指南PR [#48](https://github.com/JaceHwang/QuotaBar/pull/48)已合并；准确功能提交38ce4ec和指南168da51各8项原生CI/治理检查成功。
- Release Please重新生成版本PR [#49](https://github.com/JaceHwang/QuotaBar/pull/49)，准确head87d01d9的[原生CI39751460486](https://github.com/JaceHwang/QuotaBar/actions/runs/39751460486)与[治理39751460343](https://github.com/JaceHwang/QuotaBar/actions/runs/39751460343)全部成功。旧PR47的GitHub自动合并标题超过72字符导致治理失败，已关闭并保留记录；没有绕过门禁或人工修改版本。
- 准确tag：`v1.2.0` → `eae7c1cc69dbeaa37aee9e447059be56d639a1c3`；共享version.txt和manifest为1.2.0，由[Release Please39752079744](https://github.com/JaceHwang/QuotaBar/actions/runs/39752079744)生成。
- [macOS发布39752176428](https://github.com/JaceHwang/QuotaBar/actions/runs/39752176428)与[Windows发布39752647890](https://github.com/JaceHwang/QuotaBar/actions/runs/39752647890)成功，10项资产全部公开，两端availability均available。
- 公开DMG重新下载后通过SHA256、严格签名、版本、准确tag源码快照、内嵌运行时，以及隐藏构建目录后的隔离账户真实启动退出。Windows公开ZIP通过完整文件、PE x64、来源、摘要及原生CI启动退出/安装升级回退卸载证明核验；本Mac主机没有执行Windows程序。
- [Pages39753040666](https://github.com/JaceHwang/QuotaBar/actions/runs/39753040666)成功；[公网更新清单](https://jacehwang.github.io/QuotaBar/updates.json)GET确认两端1.2.0、准确发布链接及非空摘要/更新说明。全部10文件大小和SHA256与GitHub资产元数据一致，v1.1.0全部资产ID/大小/摘要保持不变。
- 复核命令：`python3 scripts/verify-macos-standalone-release.py v1.2.0 <assets>`、`python3 scripts/verify-windows-standalone-release.py v1.2.0 <assets>`，均在准确tag HEAD成功。日志与公开文件保存在本机`.dist/release-download/v1.2.0`及临时发布验证日志中，不提交安装包或私人账户数据。

详见[完整发布记录](releases/settings-ui-v1.2.0.md)。以上草稿/未授权状态为历史阶段，已被本次明确发布授权与实际发布证据取代。

## 2026-10-22 C角色对话气泡通知

用户选择C效果图并要求优化现有通知。当前授权涵盖macOS/Windows实现；不包含新增低额度预警、公开发布或替换已安装版本。使用分支`codex/feat/character-notification-bubbles`，基于main `f9264be`。

已核对macOS体验路由与更新独立投递、Windows统一NotifyIcon队列。详细规格见[角色对话提醒设计](superpowers/specs/2026-10-22-character-notification-bubbles-design.md)，选定C概念图已归档；规格包含渠道迁移、未读、队列与有效性、非激活窗口、屏幕布局、权限和双端验收。视觉选择已确认，详细规格依据brainstorming架构变更流程待用户审阅后进入实施计划。

证据：`./governance doctor`通过（hooks active）；MemoraX聚焦查询无记忆上下文，当前行为以现场源码为准。本阶段仅文档，未执行产品代码变更、原生CI、设备或安装验证，不将过去v1.2.0验证当作新功能通过。

规格阶段基线验证：`./governance check all`首轮因当前PATH缺少dotnet退出127，配置既有本地.NET路径后完整重跑通过；现有Swift Core/AppKit、Windows Core 14/14及协议/账户/安装事务检查通过。以上仅证明改造前基线正常，新气泡功能尚未实现或验证。

用户随后明确要求“实施开发”，视为详细规格确认。已据此完成[实施计划](superpowers/plans/2026-10-22-character-notification-bubbles.md)，包含6项可独立验证任务、共享接口、失败测试与回归命令。writing-plans要求计划审阅及执行方式确认后才进入产品代码；已提出当前会话原生执行建议，当前待该确认。没有新增代码、安装或发布。

用户已明确确认实施计划并选择当前会话原生执行。已完成共享展示状态/布局及两端Core测试；macOS统一路由、投递回执、账户取消测试通过。macOS原生角色气泡、未读入口及浮窗生命周期已接入，三语言/浅深色渲染进行中；Windows WPF气泡与统一路由已接入，跨编译通过。设置迁移、全部回归、独立审查和候选仍未完成；未发布或覆盖已安装应用。

C气泡实现收尾：统一bubble/system/both/off渠道、默认气泡、未读32条/24小时、暂停1小时、两动作导航、可取消被动窗口及生命周期门控均完成。完整本地治理通过150Core＋76AppKit、Windows Core/协议/安装事务与原生工程跨编译。独立审查发现的重复动作、旧回调确认新消息、失败后不能显式重试、右键菜单门控及桌面检查滞后已修复；进一步视觉回归修复四行正文裁切、Mac主按钮对比和窄宽按钮重叠，均有失败复现。

最新产品源码`e627683`（Windows原生字体测量修复），Mac候选基于`1fe4fa4`，93相关源摘要与最新树一致；macOS候选`candidate-20261022-230141`签名、DMG、隔离启动退出、93项源码摘要与干净来源通过。Windows原生CI39800869895发现四行正文60 DIP不足并阻断候选；改用原生FormattedText测量和200 DIP容器后重新运行CI，结果随后补充。详细证据与人工未执行项见[气泡验收记录](validation/2026-10-22-character-notification-bubbles.md)。本机日常安装未变，PR51保留Draft，公开仍v1.2.0。

最终候选核验：Windows源码e627683的[原生CI39801818414](https://github.com/JaceHwang/QuotaBar/actions/runs/39801818414/job/119904267455)成功，含UI/非空图像/四行字体回归、实际启动退出与安装升级回退卸载。下载candidate-20261022-150902后完整payload、PE x64、固定运行时、59源码摘要、准确提交及ZIP校验通过；三语言两主题六组图片抽查通过。Mac对应1fe4fa4原生job119900832793成功，93相关源码与最终树一致，230141候选通过；随后确认e627683的Mac job119904266972同样success，39801818414双端原生job均成功。后续纯文档提交的完整检查以PR状态为准。

当前交付：[Draft PR51](https://github.com/JaceHwang/QuotaBar/pull/51)、两端开发候选与验收文档。未替换日常安装，未合并或发布；Windows物理DPI/多屏/虚拟桌面、Mac最低系统/多Space、锁屏休眠、读屏器、长期占用及自然真实事件仍待人工验证。

## 2026-10-22 气泡按额度变化收起及本机安装

用户明确选择所有气泡（恢复、Bank、更新、示例）取消固定6/10秒收起。沿用已批准C外观，本次仅修改通知状态逻辑；不新增视觉方向。新鲜完整查询确认任一已知周期原始使用率变化时收起，时间戳、倒计时、局部通知、失鲜/旧序号响应不当作变化；缺失可选周期不当作0。新认证上下文重建比较基线，账户消息继续由epoch取消。

活跃气泡免于24小时未读清理；非活跃未读仍限32条/24小时。主动操作和隐藏/拖动/右键/详情/锁屏休眠/退出等关闭条件保留，Bank失效或权限/开关取消仍可安全收起；系统通知的停留时间由操作系统决定。有效性检查从每0.25秒降至每1秒，不再执行气泡时长倒计时。用户已明确授权本机安装，覆盖上一阶段“不替换日常安装”的边界；使用现有事务安装器保留登录和回退备份。

失败测试已先观察缺失observeQuota接口，随后完整本地治理通过；追加四种消息的原生路由同额度保留/变化收起断言。构建、本机安装和Windows原生结果随后记录，不以跨编译替代Windows原生。

追加审查：独立审查发现展示比较接受了>100%的异常值，已先用四种消息复现12次失败，再将两端主/次周期校验统一为0–100并补充无效响应不覆盖基线回归；Windows补齐次周期缺失/重新出现、认证上下文变化及stop语义。审查复核确认重要问题关闭；完整治理152Core＋77AppKit、WindowsCore及原生工程跨编译通过。正在从干净提交打包并安装本机。

本机安装已完成：从干净`c648ce3`构建`candidate-20261022-234359`，93项源码摘要、签名、DMG和隔离启动退出通过；事务安装到用户Applications/QuotaBar.app，保留凭据和旧应用回退备份。实际进程路径匹配新安装，diagnostic为ready/has_quota=true，CUA看到新版C设置与真实双周期额度刷新。额外AppKit真实面板+路由测试显示12秒后仍可见，同额度查询保留，20→21使用率变化后收起；仅示例验证，不冒充自然恢复事件。c648ce3的Windows原生CI39807579376已success，Mac重跑尚在执行。无合并或公开发布。

最终追加结果：产品源c648ce3的原生CI39807579376双端job均success；新增真实12秒窗口测试后完整本地治理为152Core＋78AppKit及WindowsCore/跨编译全通过。已安装候选仍准确c648ce3；后续提交仅测试和文档，实际编译源码与安装包一致，93项归档源码摘要逐项对照该准确Git提交通过，严格签名复核通过。实际新路径进程保持ready/has_quota=true。已完成本次开发与本机安装，无公开发布。

## 2026-10-23 Bark手机推送设计

用户要求增加Bark手机推送与设置Key子页，已明确沿用现有视觉直接设计，并选择“有效提醒产生就推送，独立于气泡”。已核对官方POST /push、JSON Key及响应源码，和两端现有桌面off/共享shown回执。设计要求独立手机队列、分渠道去重与一次语义回执、系统安全凭据、固定官方HTTPS端点、示例测试及三语言第五页；锁屏/隐藏/气泡暂停不能阻挡手机。

[详细设计](superpowers/specs/2026-10-23-bark-mobile-push-design.md)已完成，待用户规格审阅后进入开发计划；目前仅文档，无产品代码、真实推送、Key读取或安装变更。治理doctor通过（hooks active）。未把此前气泡CI当作新Bark功能验证。

## 2026-10-23 Bark 手机推送

已批准[设计](superpowers/specs/2026-10-23-bark-mobile-push-design.md)与[实施计划](superpowers/plans/2026-10-23-bark-mobile-push.md)；用户授权直接多智能体并行实施。共享Core、macOS和Windows独立通道、安全凭据、第五设置页已实现，提交分别为`4dc9c33`、`a3ed104`、`e3d9580`。本地完整治理及Windows可移植假传输测试通过，独立审查三项持久化边界已有失败复现、修复和复核。

手机默认关闭，Key仅系统安全保存，既有类别策略与气泡保留；独立于桌面渠道/锁屏/隐藏/暂停。保存Key不自动开启或发送，桌面示例不自动转发手机；显式测试与真实事件基线分离。损坏收据保留文件、持久标记并暂停手机自动推送，用户重新开启建立基线。

详见[验收记录](validation/2026-10-23-bark-mobile-push.md)和[配置说明](BARK_MOBILE_PUSH.zh-CN.md)。最终产品bb97083全部8检查成功，原生CI39824657314/39824670435两端通过，Mac候选014050的102源码摘要/签名/DMG/隔离启动和Windows下载候选70源码摘要/PE/ZIP通过；Windows用户实际设备/真实iPhone送达仍未执行，不能把CI等同用户设备。无公开发布、主分支合并或本机安装；此前持续气泡安装保持原状。

## 2026-10-23 C参考图气泡视觉复刻

用户明确要求按照所附C角色对白设计直接改造，不再生成方向变体；参考图为唯一视觉基准。保留真实数据及现有提醒触发/持续/Bark行为，改造两端独立角色素材、分类胶囊、标题正文、深浅按钮和紧凑间距，按实际行数增高而非预留四行空白。低额度场景仅视觉样例，无新增触发条件。

使用新的隔离工作区和`codex/fix/character-bubble-reference`分支，macOS/Windows并行实现；四张同字节透明角色PNG，运行时裁去透明边距、保留原资源。布局和键盘焦点已有失败复现与修复，最终验证见[C参考气泡验收](validation/2026-10-23-character-bubble-reference.md)。尚无本轮用户设备验收、安装、合并或公开发布。

产品提交`1d27df5`的8项CI检查全部成功（PR运行39882305825、push运行39882181568及治理）；Windows原生UI/DPI渲染与实际安装生命周期已通过，下载截图已检查。macOS本地候选`candidate-20261023-090717`的106项来源指纹、4PNG、摘要、签名及隔离启动通过。本轮用户设备和真实手机测试仍待进行。

## 2026-10-23 本机安装与换行回归

用户明确授权安装实机验证。通过事务安装器安装候选090717（产品1d27df5），程序字节一致，旧包备份存在，凭据与设置保留。安装后真实账户额度刷新成功，设置第五页入口和C角色示例气泡可打开。初次启动短暂请求失败后已正常刷新，未重新登录。

实机示例正文发现字符串测量与NSTextField原生折行规则不一致：420点气泡正文框18点，实际需要32点，尾部被裁掉。新增原生cell测量回归先失败，再改为使用相同配置的原生文本cell测量标题/正文；12项气泡测试通过，截图末尾“示例。”完整。完整治理通过（158Core+101AppKit、WindowsCore及原生工程构建）；下一步重打包并安装修复候选复验。未公开发布、未合并，未发送真实Bark测试。

本机最终安装：干净提交`08f13b1`、候选`candidate-20261023-102728`。106项源码指纹、程序/运行时摘要、严格签名、DMG CRC及隔离启动全部通过，安装程序与候选逐字节一致，仅1个主应用进程及其官方运行时。通过实际UI重新触发“预览气泡”，确认“仅为示例。”末尾完整显示且无按钮遮挡；“知道了”关闭成功，真实额度已更新。手机推送页可打开，显示未配置，未读取/填写Key或发送真实手机消息。未验证自然恢复、Bank真实到期、Windows用户设备或长期矩阵；不以本机预览替代。

## 2026-10-23 关于应用与手机推送视觉方案

用户要求“更新”侧栏改为“关于应用”，保留更新功能，增加GitHub/反馈及官网入口，未上线链接灰色禁用；手机推送新增Key明文切换、Bark安装及Key获取图文指引，优化排布。用户明确选择先看3种效果图，视觉选定前不改产品代码。Bank安装说明结合上下文按Bark手机应用理解。

已生成并展示3张概念图，每张包含关于应用和手机推送两个页面：A原生分组、B配置与教程双栏、C连接向导。图中使用虚构DEMO示例Key与操作示意，未读取真实Key；Bark步骤依据官方项目说明。概念图不作为真实应用截图，最终操作/隐私文案将在实施时精校。下一步等待用户选择方向或组合，随后固定视觉简报并实施两端页面；当前本机安装保持08f13b1，不因概念预览改变。

## 2026-10-23 C设置方案实施

用户已选C并明确授权按图实施，同时覆盖图中的原顺序：关于应用必须是最后一个页签，手机推送提前一位。沿用已隔离工作区，新分支`codex/feat/settings-about-bark-guide`；两端并行实现，不修改产品版本。视觉与验收见[C设置方案记录](validation/2026-10-23-settings-about-bark-guide.md)。

已实现关于应用品牌/版本与更新/相关链接分组，GitHub与反馈可用，官网灰色禁用并标注待上线；更新检查、更新提醒、发布说明、稍后、跳过保留。Bark配置卡、眼睛显隐、原生手机与示例Key截取图、三步教程和官方链接已实现；保存Key仍不会自动开启/发送。只在显式点击时读取已保存Key，切页/失焦遮掩并清空明文控件，草稿与已保存Key隔离。

Mac行为测试已观察原缺失控件/顺序的失败并修复；更新页索引回归按新最后页签调整，短窗口的更新操作通过滚动仍可到达。独立复核发现动态状态需同步滚动高度，已连入并补充失败/草稿/生命周期测试。Windows便携Core与WPF交叉构建通过，不能替代Windows原生UI/实机证据。尚未本机安装本轮新UI、未发送真实Bark、未合并发布。

C最终产品提交`8ac7ce1`：Windows原生CI39896122629的UI smoke/render、候选打包、升级/回滚/卸载全部通过，三语言及96/192 DPI截图已检查并归档。修复真实截图发现的深色次按钮黑字，同时保留主按钮白字；教程箭头对准DEMO_KEY，复制路径说明兼容不同测试消息。本地完整治理158Core+106AppKit及Windows检查通过，独立审查发现的只读Key误保存已补失败回归并修复。Mac最终CI39896122629候选检查也已通过。下一步由用户评审Draft PR54，若需要可另行安装本机新UI；本轮未替换本机08f13b1、未真实手机推送、未合并/发布。

## 2026-10-23 C设置本机安装

用户明确要求安装并继续安装。由干净f297c5c构建candidate-20261023-140413（版本1.2.0开发候选），Swift测试/发布构建、签名、来源指纹、隔离启动与DMG校验通过；仓库安装器替换~/Applications/QuotaBar.app，旧版可恢复备份1792735498456407000.app，登录和设置保留。安装后程序/运行时/来源字节与候选一致，严格签名通过。真实设置页已确认关于应用最后、更新功能与GitHub/灰色官网；手机推送页Key保持掩码、显隐按钮和三步图文向导存在。未读取明文Key或执行测试推送，未合并或公开发布。

## 2026-10-23 设置按钮与品牌一致性

用户功能验收通过后要求两处品牌复用详情圆环，所有子页按钮以获取Bark为准，并明确直接实施。Mac/Windows已统一30高、13半粗体、7圆角、12横向内边距、最小100文字自适应、蓝底白字/灰色禁用，图标按钮30方形；导航/开关/下拉框保持语义。Mac回归已观察失败后通过，原生三语言浅深色截图检查，独立复核无P1/P2；完整治理及Windows原生CI进行中。未安装本轮新样式，本机仍f297c5c。

## 2026-10-23 统一按钮候选本机安装

用户授权安装。干净77f37ef构建candidate-20261023-144418，签名/来源指纹/隔离启动/DMG通过，安装器已备份旧应用1792737894418123000.app并替换~/Applications/QuotaBar.app，安装后字节及严格签名验证通过，凭据保留。真实进程44157启动后等待KeychainBarkSecretStore.read的SecItemCopyMatching系统授权，SecurityAgent已运行；CUA明确拒绝操作系统安全窗口。已请用户自行完成钥匙串确认，不读取/记录密码，界面实机验证尚未完成，不能将隔离启动当作真实账户启动证明。

用户已完成系统钥匙串授权；应用恢复正常响应，实际关于页截图确认侧栏与关于圆环及统一蓝色/禁用灰色按钮，手机推送页正常显示且Key保持掩码。未点击显隐或发送测试推送；用户正在操作设置，未继续干扰，真实额度刷新未单独读取，不将Bark服务接受状态当作手机送达证据。安装及基础UI验证完成，未合并/发布。

## 2026-10-23 双端正式发布授权与准备

用户明确授权Windows检查、文档更新和打包发布。最新77f37ef的CI39912641396、推送CI39912637030及治理均成功，Windows包含真实WPF、候选来源、官方运行时启动与安装/升级/回滚/卸载。本机macOS已完成用户钥匙串授权后基础UI验证；不声称Windows用户设备或真实手机送达验收。串联PR51-54的完整实现以PR54统一面向main合并，其他草稿在成功整合后标记被替代；版本由Release Please生成，当前未发布。

## 2026-10-23 v1.3.0 发布完成

Windows最终原生截图与全部CI检查通过，整合PR54和Release Please版本PR55已依次合并。准确tag40909c95023c560d8345385428f96d42ff40dfb9，双端原生发布39933265991/39933271404成功，10文件全部公开且摘要/来源验证通过；v1.2.0旧资产ID/大小/SHA256未变。公网更新清单两端均1.3.0，详细证据见[发布记录](releases/character-reminders.md)。Windows用户设备/真实自然事件/手机送达/完整多屏长期矩阵仍未新增验收，不将CI或服务接受当作用户设备证据。

## 2026-10-23 应用内更新规划

用户选择第一种“点击后下载并安装”，确认沿用现有蓝色按钮/卡片直接实现，视觉门禁完成。现有Windows事务安装器可复用，Mac需要随包原生助手避免系统Python依赖。GitHub官方API提供公开asset size/digest/下载URL，用固定仓库/版本/tag和逐包来源校验，不加入服务器或GitHub凭据。已经落盘[规格](superpowers/specs/2026-10-23-in-app-updates-design.md)和[计划](superpowers/plans/2026-10-23-in-app-updates.md)，包括取消/晚到隔离、安全暂存、更新助手/健康回执/回退、原生双端端到端、三语言UI和旧feed兼容。writing-plans明确要求计划审阅后才能进入产品实现，目前未写产品代码或测试。用户需要先安装一个包含助手的版本，此后可一键更新；不假定v1.3.0自动获得能力。

用户已确认计划并选择当前会话原生执行。任务1使用contracts/in-app-updates共享fixture（沿用现有.NET自动复制目录）实现官方release/tag/资产校验；双端先出现缺少契约类型的失败，再通过同批24个有效/拒绝样例及重定向策略，完整治理160Core+107AppKit与Windows检查通过。GitHub凭据不参与下载，旧feed模型不修改。

### 应用内更新实施（2026-10-23）

- `7b23045`：双端24组官方元数据/来源/摘要/URL共享样例通过。
- `31ade76`：受控下载、晚到取消、摘要/来源拒绝、ZIP路径/链接/大小写冲突/磁盘检查与Mac包身份检查通过。完整治理通过（163 Core、107 AppKit；Windows Core与工程交叉构建），未作为Windows原生验收。
- 下一步：原生助手真实进程就绪、失败回退、打包与界面；未安装新候选、未公开发布。

- `22314de`：原生Mac助手与Windows setup update命令、10秒就绪/20秒父进程等待、15秒启动回执/2秒存活、事务失败回退；Mac真实进程happy/rollback/corrupt/expired及重放拒绝通过。
- `64baae7`：关于页与明确气泡“立即更新”、进度/取消/重试、系统通知打开关于页、三语言状态与结果读取已接线。Mac 24份分语言/主题/阶段渲染及真实按钮通过。
- 任务5：只读DMG集成暴露并修复校验日志落入只读卷问题；启动后再次读取结果回执、固定下载目标版本、Windows对照原始ZIP核对暂存清单，均已加入RED→GREEN回归。Windows原生CI、精确源码候选打包、独立整分支复核仍待执行，未安装或发布新版本。


### 2026-10-24 应用内更新最终复核修复

- e25cd9b的macOS/Windows原生CI39970006140、39970014258以及治理39970014020、39970006220均成功，Mac候选candidate-20261023-223042来源/签名/隔离启动通过。
- 最终独立复核接受三项重要问题：结果回执失败不能误报回退，恢复前停止中断新版的主进程和内嵌运行时，Windows正常退出等待更新取消清理。回归先复现失败，再实施修复。
- 新Mac真实助手八场景（含回执写入失败和活进程中断恢复）本地通过；Windows Core通过，新增实际Quit无运行时子进程检查及回执失败原生夹具，等待新HEAD Windows原生CI，交叉编译不作为原生通过证据。
- 暂缓次要项：失败详情仍为通用本地化文案。真实用户跨版本更新、Windows设备矩阵、Bark授权及真实推送不属于本次自动化证明。

- 原生CI52c6ae8的Mac通过；Windows回执失败/取消/成功更新通过后卸载暴露已退出进程模块读取竞争（Win32 299）。已补失败回归并修复，仅确认进程退出后忽略该错误，新的Windows原生证据待重跑。

产品52c6ae8的原生CI40003242174双端成功；Mac最终候选candidate-20261024-022754的119来源、签名、摘要、隔离启动、DMG及包内助手八场景通过。Windows退出竞争加固的准确提交原生结果见PR57检查和项目看板；本轮未安装、合并、发布。


### 应用内更新开发交付完成（2026-10-24）

- 最终产品提交86f9e22，双端原生CI40005106916成功，治理40005106920/40005100307成功；包括Windows进程退出竞争修复后的Core、实际Quit、WPF UI、候选、安装升级回退卸载和更新助手六场景。
- Mac精确来源候选candidate-20261024-024025：119项源码、签名/摘要、隔离启动退出、DMG及包内真实助手八场景全部通过。168Core+113AppKit、WindowsCore与编译完整治理通过。
- 独立复核三项重要问题已通过失败回归修复；一个次要项暂缓：失败详情仍为通用本地化提示。规格、计划、验收和PR一致。
- 未安装用户真实应用、未合并、未公开发布。真实设备与自然官方跨版本更新、不同网络/磁盘和授权矩阵仍需后续验收。旧v1.3.0需一次手动安装首个带助手的版本。


### 2026-10-24 v1.4.0发布执行

用户明确授权v1.4.0。PR57合并da12c60；Release Please PR58只修改manifest、version.txt至1.4.0和对应应用内更新CHANGELOG。机器人PR原生工作流经差异审阅后批准，未修改工作流或弱化检查。v1.3.0现有资产保持原样。

版本PR58的双端原生CI40044001358及治理40044001366全部通过，已按用户授权合并，等待Release Please创建v1.4.0准确tag与草稿发布。主分支一次Windows退出检查失败正在原样复跑，未修改代码或断言，也未确认根因。

v1.4.0准确tag已生成，指向PR58合并提交3c1bdf537e05f118175a9a886d2c809342f30c0b。双端正式发布工作流已启动，仍待原生构建、公开资产与更新清单验证。主分支原样复跑的实际启动退出检查已通过，不据此推断首次失败根因。


### v1.4.0正式发布完成

- 发布页：https://github.com/JaceHwang/QuotaBar/releases/tag/v1.4.0 。准确tag/sourceCommit为3c1bdf537e05f118175a9a886d2c809342f30c0b；用户授权范围内完成PR57/PR58合并与双端公开发布。
- 正式macOS40044924316、Windows40044929435均成功；10项公开资产无认证下载后逐一核对大小/SHA256，双端updateProtocol=1且sourceCommit/tag/version一致。
- 下载后的Mac DMG签名/来源/摘要/实际隔离启动退出，Windows ZIP完整清单/PE x64/来源指纹/运行时摘要/原生验证记录均通过；Windows真实执行证据来自Windows CI，不将本地静态验证当作设备验收。
- Pages更新源部署40045146717/40045215998成功，公开两端version均为1.4.0，releaseNotesURL正确且包含首次升级提示。v1.3.0原tag和全部10项资产摘要/大小保持不变。
- 辅助主分支da12c60 CI40043979214第一次出现Windows退出子进程断言；原样复跑通过原步骤，随后在helper就绪等待中超时。没有修改/放宽断言，根因未确认；不能声称所有辅助CI通过。版本PR1.4.0和正式包原生验证已通过，详细证据见发布验收文档。
- 本轮没有替换用户本机应用；真实设备/后续自然跨版本更新和手机接收不以CI夹具替代。v1.3.0首次升级需手动安装v1.4.0。


## 2026-10-24 通知固定分类矩阵规划

用户选择固定分类矩阵并要求详细设计及实施任务。本轮仅规划：恢复、Bank72/24小时、更新及新增偏低/耗尽，共6分类×气泡/系统/手机3渠道；动画解耦、升级不扩大通知范围、创建时渠道快照、分渠道收据和耗尽内部恢复重新武装已明确。

设计见[详细设计](superpowers/specs/2026-10-24-notification-category-matrix-design.md)，计划见[7项实施任务](superpowers/plans/2026-10-24-notification-category-matrix.md)。独立builder审阅5项边界全部纳入，设计及计划仍待用户审阅。未修改产品、未执行产品测试或新增CI/设备验证，未安装、提交、推送或发布。下一动作：用户确认设计后，先完成设置视觉审阅，再按计划实施双端功能。


### 通知矩阵核心实施启动

用户确认按计划实施并要求先生成三种效果图，已展示A紧凑矩阵/B分类卡片/C渠道分栏，等待明确选择，不实现UI。复用隔离工作树，doctor hooks active。新增双端纯分类/渠道策略、事件分类字段、54组共享矩阵与128组迁移fixture、独立原子策略存储；Swift新增6项聚焦测试及.NET Core通过，首次全量Swift172Core+113AppKit通过（存储新增后的全量待跑）。均先确认缺失类型失败再实现。系统默认工具链缺XCTest，使用DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer修正测试环境，未修改断言。尚未将策略接入路由/平台设置，未实现新增预警或UI，不声称产品功能已完成。未安装、推送、发布或新增CI/设备验收。下一动作：接入策略存储与渠道路由，等待视觉选择后实现矩阵界面。


### 通知矩阵双端实现与A视觉选择

用户最新更正为A紧凑矩阵，B不再使用。已接入双端分类策略/独立渠道/原子迁移/路由/偏低耗尽检测与状态存储、Bank阶段分类、更新分类和原生矩阵。macOS异步读取Keychain避免启动阻塞并兼容旧关闭状态的Key。独立审阅3项P2和损坏提示缺口已复现修正；额外修复Bank重新启用首次库存及重启前基线抑制。

前一轮完整治理181Core+124AppKit及.NET Core、Windows全部项目交叉构建通过；其后Bank持久化抑制新增聚焦通过，最终完整治理与候选验证待跑。六张本地原生矩阵渲染已生成，英文说明裁切有失败断言并修复。未声称Windows原生CI、设备手机送达或候选安装通过，未安装/推送/发布。下一动作：最终全量验证、复核与隔离候选打包；取得双端原生CI证据。


### 通知矩阵本地最终验证

完整治理通过182Core+125AppKit、.NET Core及Windows应用/安装器/UI工程跨编译，零警告错误。独立审阅重要问题均已失败回归修复；Bank只在完整合法库存消费待基线，摘要缺明细/计数不一致、重启及首次读取前启用均有回归。同generation取消后重新入队不重复投递、新generation可投递也有真实路由回归。

用户最新A矩阵方向已落盘；Mac六张原生控件渲染经文字高度断言及目检（简中/英文、浅深）确认可读。Windows既有原生设置断言同步改为18矩阵+2独立外观开关，增加真实更新分类/手动检查接线测试，待WindowsCI执行。当前目标包括原生CI与候选交付；不替换本机应用、不合并或公开发布。


### 通知矩阵候选与首轮原生CI

功能b00980f已推送至隔离分支并创建草稿PR60。干净Mac候选candidate-20261024-225456完成127项精确提交源码指纹、签名/运行时/助手摘要、隔离实际启动退出及DMG；包内更新助手8场景通过，未安装。首轮原生WindowsCI40104601199/40104580049已通过Core和新矩阵/预警/更新接线，随后既有设置无障碍断言失败：暂停按钮动态Content更新而AutomationProperties.Name仍为空。已补初始/暂停后名称与文案一致断言并同步更新名称，跨编译通过，等待修复HEAD原生CI。其他检查按各自结果跟踪，不能将此前Mac候选等同于Windows完成。


### 2026-10-25 跨重启耗尽恢复边界

5dfee52的Windows原生CI40104972990与40104966332均通过全部UI/候选/运行时/安装生命周期；Mac push40104966332通过，PR40104972990在既有ApplicationUpdateServiceTests.testStartupReadsReceiptCreatedAfterHealthAcknowledgement出现idle/succeeded时间断言失败，未放宽检查或修改无关逻辑。干净Mac候选candidate-20261024-230129通过构建、签名、隔离启动退出及DMG。

最终补验发现耗尽状态重启后丢失恢复比较基线会误挡后续耗尽，双端共享序列先失败再修复内部可用确认；同样先复现并拒绝99.9%微小波动。18组预警fixture通过，涵盖>=1%可用、15–120秒确认及不足/超时；不补发恢复通知，不重武装偏低。新产品HEAD完整治理、原生CI及精确候选仍待完成。


### 通知固定分类矩阵开发交付

产品c2f44f2的PR原生CI40143345319双端全部通过，治理40143345266通过；包含Windows原生矩阵交互、预警/手动更新分类、打包/运行时/安装生命周期及更新助手。Mac干净候选candidate-20261025-073545的127源码/摘要/签名/隔离启动/DMG和包内助手8场景通过。独立复核闭环，三语言与浅深原生渲染已检查。软件实施交付完成；[详细验收](NOTIFICATION_MATRIX_VALIDATION.md)。

本机应用未替换，PR60保持草稿，不合并或公开发布。真实手机接收、自然账号事件、Windows用户设备及长期矩阵未声明完成。Push Windows原样重跑结果见工作流；PR同产品完整原生验证已通过，历史时序问题不据此宣布修复。


### 2026-10-25 本机安装 A 矩阵候选

用户授权“本机安装”后，使用事务安装器安装干净候选candidate-20261025-073545至用户 Applications 目录中的 QuotaBar.app，保留账号、设置和旧版回退备份。安装器退出0，事务已提交；安装后二进制摘要与候选一致，来源为产品c2f44f269664f3fea79bc68077ef15820ddafbc8。standalone-state.txt显示phase=ready、has_quota=true、status_quota=true、floating_visible=true，CUA实际应用窗口显示真实5小时及7天额度。

本次已验证本机安装、启动和真实额度读取；未发送手机测试推送，未新增Windows设备验收。未合并PR60或公开发布；设置页交互仍以既有原生UI测试和渲染证据为准。下一动作：用户使用A紧凑矩阵设置，真实手机和自然事件验收另行跟踪。


### 2026-10-25 A 矩阵渠道滑块及测试前移

用户明确要求沿用 A、跳过效果图并实施。macOS 顶部改为原生滑块；Windows 复用既有滑块样式。关闭渠道后对应列灰置不可编辑，保留勾选；所有渠道关闭时测试按钮禁用。测试按钮移到矩阵正下方，示例按已开启渠道发送，不受分类勾选影响，手机走专用测试API。庆祝预览保持本地，不调用手机测试。

已用失败回归复现旧渠道判断与缺少滑块，并补专用Bark假传输、控制器接线及权限失败不阻挡其他渠道测试。原生三语言浅深渲染已生成并检查简中浅色；独立静态审阅未发现P1/P2。最终完整回归、本机候选更新及Windows原生CI结果后续追加，不将跨编译视为Windows实机完成。

最终完整治理检查通过：182 Core + 128 AppKit、安装/清理/签名夹具、.NET Core，以及Windows应用/安装器/UI测试工程编译零警告错误。庆祝预览专用失败回归已修正，6项提醒设置回归通过；无真实推送。准备干净提交候选更新本机，Windows原生CI独立跟踪。


渠道滑块产品提交f30f04f已更新草稿PR60。干净候选candidate-20261025-082645完成签名摘要、隔离实际启动退出及DMG校验，事务安装成功，备份及账号设置保留；安装后二进制与候选一致、事务已提交、ready且has_quota=true。实际本机提醒页AX确认三个渠道为switch、测试按钮紧接18格矩阵；气泡关闭时6格disabled且勾选保留，恢复开启后6格可编辑，已恢复用户原三个总开关开启状态。未点击真实发送测试。Windows原生CI40146654929尚在运行，不据此声明通过。

构建验证备注：首次候选隔离验证在已成功启动后，因与推送钩子并行创建构建目录而收尾失败；两份缓存均保留，不完整候选移至incomplete-20261025-082440，随后顺序完整重跑通过。候选隔离验证与其他Swift构建/推送检查不得并行。

Windows原生CI40146654929已通过Core、Native Windows UI smoke and rendering（含本次联动/按钮路由回归）、候选源码完整性、实际启动、安装升级回退卸载；最终更新握手步骤和macOS CI仍进行中，未宣称整轮CI完成。本次实施与本机安装验收已完成；合并/发布前仍需检查最终必需CI状态，未合并或发布。


### 2026-10-25 紧凑开关、同排阈值与自定义

按用户进一步调整，沿用A及既有明确跳过效果图决定：顶部渠道名与滑块间距8pt；额度偏低标题和下拉同排。预设10/20/30保留，新增自定义1–99整数，原生输入对话框验证范围，取消不改变设置，保存显示自定义百分比。双端策略解码与预警引擎同步支持范围，不改schema。

共享1/15/99预警和策略回读先失败后通过；原生几何回归先复现44–49pt间距及54pt错行，修改后3语言浅深均通过。完整治理通过183 Core+129 AppKit、安装清理签名夹具、.NET Core及Windows三工程交叉编译。额外WPF重复编辑P2已修正并独立复核无P1/P2，最终Windows测试工程编译通过；本次Windows原生执行与候选本机更新尚待记录。

前一产品f30f04f的PR原生CI40146654929双端最终通过；push40146651566在更新握手清理安装目录AccessDenied失败，未修改无关逻辑或宣称该历史时序问题已修复。


b008e2f已推送草稿PR60，候选candidate-20261025-085445的干净来源、签名摘要、隔离实际启动退出和DMG通过，事务安装完成并与候选二进制一致；进程ready且has_quota=true。实际提醒页验证8pt紧凑滑块及同排阈值，自定义15保存、同项再次编辑、100越界拒绝、取消保留15均通过，已恢复用户原30%及其余三个渠道和18格选择。未发送真实推送。双端源代码实现、本地回归与本机验收完成；新Windows原生CI40148633632尚在运行，Windows新增自定义交互不以跨编译宣称设备验收完成。未合并或公开发布。


### 2026-10-25 矩阵全选和首次安装默认

沿用已批准A和跳过效果图决定。矩阵卡片右上新增全选，一次设置6类×3渠道18格，包括关闭渠道的列；保留总开关、阈值、暂停及历史。新安装通过无legacy参数初始化全选规则；已有policy优先，旧偏好仍沿用128组迁移行为。默认渠道总开关仍独立，系统/手机不自动开启或请求权限。

先复现缺少快捷按钮与fresh规则未全选，聚焦通过后完整治理通过184Core+130AppKit、安装清理签名夹具、.NET Core及Windows三工程编译；独立复核无P1/P2。补实际打包fresh启动文件断言和Windows真实Coordinator fresh断言，待候选与原生CI执行。

上轮b008e2f的PR原生CI40148633632：Mac通过，Windows自定义保存/显示组合断言失败。已拆分保存与显示断言，并将ComboBox自定义显示延后至原生SelectionChanged同步完成，保护后续新选择不被旧回调覆盖；新增消息泵及后续预设回归，独立静态复核无P1/P2、Windows交叉编译通过，实际原生运行待本轮CI确认，未宣称旧CI通过。


全选de98537首轮验证：Mac CI40150614020通过；Windows新增自定义保存/显示测试已越过，随后旧设置页断言仍要求update规则关闭及仅3格默认勾选而失败，已改为18格默认选中。Mac本地新fresh断言发现CFFIXED_USER_HOME未隔离cfprefsd偏好域，读到了已有用户legacy配置；仅为可丢弃测试副本改唯一bundle ID并重新临时签名，隔离文件、账号与偏好后同一产品实际启动验证18项全选通过，不改安装应用或用户默认值。Windows最终编译通过，修正后原生CI待重跑。

用户追加Bank及quota-low动态阈值需求，并明确先看3种效果图。A紧凑标签、B展开分组、C侧栏编辑已生成展示，B排版错误已修正，以最后修正版为准。当前等待A/B/C选择，尚未开始动态阈值架构/编码/测试；旧Bank分阶段渠道不同的兼容处理留待选定方向后设计。原全选开发继续收尾。


### 2026-10-25 A动态阈值与独立列全选

用户选A，指定总开关名“气泡通知/系统通知/手机推送通知”，矩阵每列各有全选且只改本列；替代旧全局全选入口。已实现5类15格，额度偏低紧邻Bank前；两个Bank阶段合并成一行，支持1–8760小时、低额度1–99%可编辑增删标签，每类最多32项，空列表禁用事件但保留渠道。

旧scalar及Bank72/24分项渠道通过可选字段兼容，混合状态可见，新增Bank小时继承交集；精确threshold元数据进入路由和snapshot，删除旧阈值会取消待投递事件。Bank与warning核心分别实施并隔离验证，独立review发现scalar重启编辑兼容及清空Bank渠道回落两项P2，均先失败回归修复并复核ADDR。WPF焦点、反向Tab及键盘删除问题修正，真实窗口断言待WindowsCI执行。

完整本地治理通过192Core+136AppKit、安装/清理/签名夹具、.NET Core全套和Windows应用/安装器/UI工程跨编译。三语言浅深6张原生图检查无裁切；11项设置和3项controller/router聚焦包括实际阈值路由、保存失败/Escape/32项布局已通过。最终整支复核、干净来源候选、本机更新及新原生CI仍待完成；当前本机仍是b008e2f候选，不把源码完成等同已安装。未发送真实手机测试，未合并或公开发布。


### 2026-10-25 动态阈值最终整合修正

用户继续后，最终整支review确认两项P2：读取间隔移除再加回low阈值会补发，以及WPF删除保存失败后finished未复位导致编辑锁住。单一修复wave已补立即记录每次低额度配置变化的低级别待基线，保留耗尽/恢复比较和已消费记录；双端实际controller覆盖移除/再加、规则关闭/再启用与同次耗尽。WPF失败删除恢复原文和可编辑状态，补失败→取消→恢复保存窗口回归。Swift真实controller及.NET共享fixture均有修正前red，修正后完整治理通过192Core+138AppKit、安装清理签名夹具、.NET Core行为/生命周期及Windows三工程Release交叉编译；原生WPF仍待新CI。

a252c9b的PR原生CI40171868585 Mac完整通过，Windows UI在自定义Bank12测试期望失败：测试新增12阶段未先消费完整库存基线。已在本wave让测试先输入完整空库存，断言无发送后再验证新credit的12System与24Mobile路由，不放宽生产baseline。新修正尚待scoped复核、CI和干净候选安装；当前本机仍b008e2f，未宣称已更新。未发送真实手机测试或公开发布。


最终修正a5a98a4已提交并推送，原两项review P2复核ADDR。Scoped复核额外发现pending低级别只累加会消费已删除的未读取阈值；同一修复wave已补配置及observe双重当前集合裁剪，保证之后重加仍可正常触发，并统一先去重后32项限制。Swift/.NET共享case均先red再green；覆盖Swift6 warning+21 controller/router、.NET Core行为/生命周期全套通过，最后scoped确认和新HEAD原生CI待完成。本机仍未替换为新动态候选。


### 2026-10-25 动态提醒本机安装验收

f4488e0最终scoped review全部ADDR，无新增P1/P2；pre-push完整治理通过192Core+138AppKit及.NET/Windows跨编译。干净候选candidate-20261025-204450来源f4488e0、workingTreeDirty=false，隔离实际启动退出（含fresh全选断言）、签名与DMG通过；事务安装成功，凭据及备份保留。安装后二进制摘要与候选一致，ready且has_quota=true。实际提醒页AX和截图确认5类15格、三个准确总开关命名、每列全选、百分比与Bank小时编辑/增删标签及矩阵下测试按钮。未发送真实推送。

Windows原生CI的通用样式断言仍统一期望30px，遗漏已批准24px紧凑按钮。f7256da仅修正测试，分别断言24/30高度、最小高度、宽度及padding，保留字体、颜色、圆角和可访问性校验；完整本地治理再次通过。Windows原生重跑待确认，未将跨编译当成实机通过。已安装产品源码与此测试提交一致；未合并或公开发布。

Windows原生CI40194686867的Native Windows UI smoke and rendering已通过，动态阈值/焦点/失败恢复及紧凑样式回归完成；候选打包和升级整轮CI仍进行中，不宣称Windows物理设备验收或整轮CI通过。本机气泡关闭后5格与本列全选disabled、勾选保留，恢复开启后可编辑已实际验证并恢复原状态。


### 2026-10-25 新增阈值与列全选修复

用户报告两个新增按钮无效及列全选缺少取消行为。沿用用户已批准A、既有直接实施/跳过效果图授权，保留布局与按钮样式；仅恢复新增输入交互，并使已全选的列点击后全部取消，部分选中时点击全选，保留其他列/阈值/总开关。通过systematic-debugging及TDD，实际本机复现空列表点击加号后输入框消失；带真实窗口及事件循环的失败回归确认。调用makeFirstResponder后再field.selectText会立即触发空白结束编辑，自行删除draft。改为事件完成后聚焦并只在已获得的field editor上selectAll；13项AppKit设置回归通过，覆盖空列表两类新增提交与列选择切换。双端同步列切换核心及UI，Windows原生回归新增三次点击和其他列保留。完整治理、候选及本机更新尚待完成，未真实推送或发布。

本次独立代码复核无P1/P2，完整治理通过192Core+140AppKit及.NET行为/生命周期、安装清理签名夹具与Windows三工程Release编译零警告错误。上一轮f7256da的完整原生CI40194686867已成功。本次新增修复的原生CI与干净候选本机更新待完成。

修复3a9923f已推送（首次GitHub TLS中断，正常重试成功）；干净候选candidate-20261025-210853的来源、签名、隔离真实启动退出及DMG校验通过，事务安装完成，安装摘要一致且ready/has_quota=true。实际本机从两类空列表点击＋，输入框保持焦点；15%及12小时回车保存，切到显示再返回仍保留；气泡列连续全选按钮执行全取消→全选，其他两列保持选中。验收用15/12已删，恢复用户测试前空列表和全选状态。未发送真实通知。192Core+140AppKit完整治理及独立无P1/P2；新原生CI40196405902仍运行，不宣称最新Windows原生执行通过。


### 2026-10-25 双端测试包交付

按用户要求保留草稿PR60并提供双端安装候选。最新产品3a9923f的完整原生CI40196405902双端成功，Windows包含原生UI、独立启动、安装升级回退卸载及应用内更新健康回退。Windows artifact12600616989、Mac artifact12599887526链接已添加草稿PR；需登录GitHub，有效至2027-01-23。已下载Windows候选，内层ZIP CRC正常、SHA256为6bb9dedcd6d9037764bad104f8fe024eb41b39fd0e56c58b657b751c5a9fffa6与SHA256SUMS一致，确认包含QuotaBar/setup/QuotaBar.Setup.exe。来源cb104049为GitHub PR测试合并提交（父包含3a9923f），101份源码摘要全部与当前产品匹配。Windows实机等待用户测试反馈，不以CI代替用户设备验收；未合并、未公开发布。


### 2026-10-26 Windows实机界面缺失调查

用户反馈提供的Windows候选安装后整个设置界面仍与旧版相同，尚未确认根因，不再把CI通过等同用户设备通过。已直接核验下载artifact内QuotaBar.dll SHA256为ed3c60e0ff211a69eeb3b611ef97980d87e55bd2aa9e2cc29f57e3d1a675b0aa，与package.json一致，二进制包含气泡通知/手机推送通知/notification.selectAll./Bank到期提醒代码；候选来源已验证。当前源码Program使用跨目录Local\QuotaBar.Standalone单实例锁，新副本启动时若旧副本已持锁只发ShowSettings并退出；Setup.StopOwned仅关闭安装目标路径的QuotaBar，所以其他目录旧副本是待证实假设。另一路径为LoadPolicy IO/权限错误会让PolicyActive=false而展示旧版提醒UI。已询问Windows任务管理器当前进程的“打开文件所在位置”完整路径；未拿到设备路径/来源/策略错误证据前不归因于用户操作或贸然改安装器。MemoraX focused search无结果，使用实时源码与包内容。


### 2026-10-26 Windows通知配置失败恢复

用户提供的安装目录及DLL SHA与候选一致，并确认看到了迁移失败提示，排除磁盘包过旧；隐藏矩阵原因是PolicyActive=false时切回旧UI。沿用已批准A与既有直接实施授权，不改变矩阵布局，增加原生错误说明/重试恢复状态。先提交真实Windows窗口回归8af6acd，CI40214945923 job121233946943在“failed policy load must keep matrix visible”失败，复现用户分支；不把本机交叉编译视为Windows执行。

修复已实现：失败时保留store/迁移输入，保存和渠道切换在未读入原配置前拒绝，避免旧代码load失败后store=null而ConfigurePolicy仅内存成功；UI始终矩阵，读取失败时只读并显示OS错误，重试成功重新读取原阈值和渠道后解锁，保持加载失败期间原运行行为。增加独占文件锁失败→重试仍失败→解锁恢复、原文件逐字保留，以及首次迁移写入阻塞→恢复→持久化fresh默认的原生回归，生成失败/恢复PNG。完整本地治理192Core+140AppKit及.NET行为/生命周期和Windows三工程Release编译零警告错误通过，独立代码复核无P1/P2；最新修复Windows原生执行和候选安装包尚待CI。用户设备具体IO错误尚未取得，不宣称其文件权限/占用已被修复，不删除原配置。

fd32e20交付验证：完整双端push CI40215404024成功，Windows原生UI加载恢复/原配置保留和首次迁移恢复通过，失败/恢复PNG已实际检查；独立代码审阅无P1/P2。PR CI40215408105首轮更新happy通过后的卸载清理目录AccessDenied失败，原样重跑中，保留失败证据，不声称相关安装目录时序问题已修复。

新Windows artifact12607945907已下载检查：候选ZIP CRC正常、SHA256为c8fffbe95541a184eda29846c43e61a8ec131676cc855fb341ff2a6d0228de40，与SHA256SUMS一致；PROVENANCE来源fd32e20、dirty=false，所有源码摘要匹配，包含setup，DLL摘要a0b6ba2b352bfb155fa78cf53d9cd62f185465540bc479b89c5850f48089ede9与manifest一致且包含新恢复控件。草稿PR60下载地址已替换为该修复包及同轮Mac artifact12607227194；Windows用户新包实机复验待反馈，实际文件占用/权限原因仍需新版错误详情，不删除原配置或改ACL。Mac本机仍3a9923f（本次只改Windows），未宣称本机安装fd32e20，未合并或公开发布。


### 2026-10-26 消息提醒与本地历史需求

用户要求用“消息提醒”替换未读提醒入口，包含“未读提醒”和“历史消息”两个子页签，数据本地保存。按当前双端范围梳理现有入口：菜单栏/浮窗菜单/提醒设置按钮，当前独立UnreadPanel/Window使用气泡presentation内存队列，最多32条、非活跃超过24小时清理，退出及账号epoch取消会移除，不具备消息历史或重启恢复。旧版退出后已丢失记录无法补回。

已读取AGENTS、恢复看板、对照实时源码；本轮MemoraX focused search无结果。按frontend-ui-visual-gate询问先看3种效果图，或沿用现有样式直接设计实施，当前等待用户选择；未开始新增UI架构、实现或测试。视觉选择后继续明确消息收录/已读/历史保留及账号切换语义，设计本地持久化与双端行为，再进入实施。既有Windowsfd32e20用户实机复验仍待反馈，不把新需求当作旧实机验证通过。

用户同意先看三种效果图。imagegen已生成并展示A紧凑列表、B分类卡片、C列表详情，保持消息提醒窗口/未读与历史页签/本地保存提示相同。C生成正文错误推断可用时长，已定向修正为历史额度快照，以最后C修正版为准。建议C便于查看历史长消息，用户选择待回复；仍未开始产品架构、代码或测试。预览保留在默认generated_images目录，不作为已实施UI或品牌资产。

用户已明确选择C列表详情修正版并确认实施，唯一修正为打开详情自动标记当前消息已读。双端原子JSON档案、五类真实事件归档、历史不重放及安全当前页面动作已实施（1a57778、53fcb50、ef1739b、ac0c203）。最终审阅的Mac同条历史重开问题和明确类别标签已由失败回归验证后修复（d938468、a9d4b6e）。本地完整197Core+154AppKit及.NET/Windows三工程通过，Mac消息UI11项通过。产品a9d4b6e的PR CI40275365757双端完整通过；Windows105来源/ZIP/PE/runtime/setup/DLL摘要已验证，三语言浅深截图检查通过。Mac干净候选20261026-134046的135来源/签名/隔离启动/DMG通过并已本机事务安装，账号及提醒配置摘要保持，真实消息已读及重启历史保留实际验证通过。详情见docs/MESSAGE_CENTER_VALIDATION.md。推送CI的更新助手后卸载AccessDenied保留记录，同源码PR全流程成功，未宣称修复该时序问题。当前交付范围为已实施、CI验证和Mac本机验收的候选，未合并或公开发布；Windows用户设备、真实屏幕缩放及手机送达仍待用户验收。下一步按草稿PR60中的候选链接进行Windows实机测试，按反馈继续迭代。

### 2026-10-30 本机安装复验

用户再次要求安装到本地。检查时目标应用不存在，原账号、提醒配置和消息历史仍保留。重新核验a9d4b6e候选20261026-134046的135项来源和可执行文件摘要后，通过既有事务安装器安装至用户Applications。安装成功，账号、通知策略和历史文件摘要逐字不变；新进程进入ready并读取真实额度。未修改产品源码、版本或公开发布状态；Windows实机验收仍待用户反馈。

补充复核：首次安装后发现目标和工作区展开的候选App目录均不再存在，移除原因未证实，不能据此归因于更新流程。原始DMG摘要仍匹配，已从只读挂载的原始DMG重新事务安装，并卸载挂载盘；当前安装文件摘要匹配，原账号/策略/历史保持，实际应用UI显示正常额度。未更改安全设置或删除回收站内容。

### 2026-10-30 悬浮背景透明度及窗口交互

用户要求双端背景透明度滑块、Mac设置最小化及Windows自由拖动修复；已明确选择沿用现有样式直接实施。开发者默认20%透明度，0%=不透明/100%=透明，仅背景随浅/深色呈白/黑，拖动滑块实时保存。透明度双端偏好及Mac原生背景/hover/设置滑块测试从缺失接口和缺失控件失败后实现；Mac最小化能力回归先失败后修复。目前10项相关AppKit测试通过，.NET默认/校验/保存通过，Windows原生测试工程交叉编译通过。Windows拖动追踪发现ReleaseMouseCapture同步触发LostMouseCapture→DragFinished→按旧设置Render，可能导致保存前回弹；新增原生捕获释放顺序/坐标回归，先运行CI确认旧代码失败，再修复。当前未完成Windows原生验收，未打包或安装本轮改动，未公开发布。

Windows原生失败已确认：51df329的CI41020142953/job123945353199报“finished,position,finished”，证明同步捕获丢失先结束再保存且重复结束。现已统一指针结束入口，先保存最终物理坐标，清除状态后释放捕获，最后只通知一次；意外捕获丢失也保存位置且不误触单击。新增释放/刷新保持、意外丢失及普通单击区分回归；本地交叉编译通过，完整治理与修复后的原生CI待结果。

悬浮控件最终候选a347861：CI41022057506双端完整成功，Windows释放捕获回弹、意外丢失、普通点击区分及100%透明时真实鼠标按下/移动/释放回归通过。独立审阅唯一重要项为全透明像素鼠标穿透，先以2ec0d59真实鼠标失败复现，再用2/255不可察觉交互底层修复，保留背景视觉透明与可拖动性。本地完整197Core+156AppKit/.NET/Windows三工程通过。Mac候选20261030-155334的136来源/签名/隔离启动/DMG通过并已安装；账号、策略与历史摘要保持；实际滑块65%→20%反馈和最小化按钮可见已确认，原生测试覆盖可最小化能力。安装前许可证下载DNS临时失败，未改源码重试通过。详见docs/validation/2026-10-30-floating-controls.md。Windows实机混合DPI/多屏与读屏长期交互仍待设备反馈；未合并或公开发布。

### 2026-10-30 设置窗口Dock生命周期修复

用户确认按“设置打开/最小化显示Dock，关闭后隐藏，点击Dock恢复”修改。定位为启动固定accessory且设置窗口缺少关闭生命周期。新增原生回归先观察4项真实激活策略/窗口身份失败，再在设置展示时临时切换regular，保持最小化Dock，重开明确取消最小化；仅当前设置关闭时清理并延迟恢复accessory，内部重建或立即重开不闪退Dock。9项相关AppKit测试通过，额外关闭/快速重开竞争回归通过；完整治理与新候选安装待完成。保留菜单栏后台启动、悬浮按钮及账号/通知/历史数据，不改版本或公开发布。

Dock修复f35ffd2交付：本地完整197Core+157AppKit/.NET/Windows三工程通过，macOS CI41025631659完整job通过；Windows本轮未改源码。干净候选20261030-162032的137来源/签名/隔离启动/DMG通过，已本机事务安装，实际设置关闭及重开确认；账号与策略摘要保持，历史仍有效并保留原已读时间，期间真实提醒追加使历史文件摘要变化，不声称历史逐字不变。独立审阅无重要/严重项，留有一项非阻塞“无关窗口关闭断言前可排空runloop”的测试加强建议。Dock自动化读取3种入口均超时，未伪造Dock视觉检查；真实AppKit激活/最小化/恢复/关闭/竞争回归已通过。详情见docs/validation/2026-10-30-settings-dock.md。未合并或公开发布。

### 2026-10-30 正式发布准备

用户明确授权推送、双端打包并公开发布。草稿09e58b5双端产品CI通过，但两项治理检查分别出现Dock最小化状态固定100ms等待失败及更新取消测试固定延时不可靠；原样重跑后Dock等待再次失败。已将测试改为有界等待实际窗口状态，并以显式同步控制更新任务启动和取消顺序，保留所有原断言；本地对应AppKit和.NET行为测试通过。新提交仍需完整治理和CI后方能合并，再由Release Please计算版本及正式打包；尚未发布。

追加一次CI证据：2e11fdc的macOS原生检查在关闭设置后的accessory状态固定等待50ms处失败，属于同一异步窗口状态边界。测试改为在5秒内等待真实激活策略，超时仍失败；本地针对性回归已通过，完整治理重新运行，最终CI须验证此改动。

### 2026-11-02 双端修复候选与草稿交付

用户授权打包并提交草稿。以远端main的PR62合并提交5b1bde3为基线，整合已在Mac实机完成过官方升级的进度、退出与诊断修复，并补齐双端10秒首次检查门槛；不覆盖正式1.5.0资产。Windows消息兼容复制修复继承自main，本轮不把另一工作区未提交的旧诊断覆盖到该修复。当前目标为准确来源双端候选和草稿PR，不公开发布。完整整合验证及候选构建进行中；Windows更新100%失败仍未取得设备根因，消息已读修复仍需用户设备复验。原bubble-reference工作区未提交内容保留。


### 2026-11-02 合并修复、文档截图与1.6.0发布

用户确认Windows实机相关问题已修复，并明确授权合并PR64、补充doc和README功能截图，最终打包公开双端1.6.0。本轮以最新655a3dc为证据，不把旧e2c62dc候选当作最新验证；Mac全治理和原生截图测试通过，Windows功能图来自最新原生CI。准备中英文README、更新/安装/故障文档及截图来源说明，版本通过Release Please的Release-As生成，不手改产品版本。现阶段未完成正式标签与公开资产验证。


### 2026-11-02 v1.6.0正式发布完成

PR64修复合并9744fd4，README/doc/8张原生功能图通过PR65合并ebb242f；Release Please PR63生成统一1.6.0并合并0a81d85164d5a9129eb3e88db87825d559ce4d88，tag准确。版本PR41424652479及正式tag主分支CI41426220314双端成功。Mac正式发布41426290322、Windows正式发布41427011881均成功，公开10资产；本地重新完整下载并核对10摘要、校验清单、来源与tag，Mac签名/完整源码/DMG/隔离真实启动退出和Windows完整payload/PE/runtime/109源码/原生记录/ZIP CRC通过。feed部署41427481470成功，公开两平台均1.6.0；公开下载HTTP200，旧1.5.0资产ID/大小/digest未变。发布前Windows实机反馈与本轮正式包原生CI分开记录，未宣称用户正式1.6.0设备复验。完整证据见docs/releases/v1.6.0.md。保留原bubble-reference工作区和临时保存的候选交付路线图stash，不覆盖旧版资产或用户数据。

## 2026-11-04 气泡持续显示直到处理

用户要求气泡一直显示，直到点击“知道了”或“查看详情”，本轮覆盖之前按额度变化收起的决定。基于 origin/main 的 1.6.0 源码，在独立分支实现 macOS/Windows：额度变化、外部点击不再关闭；锁屏、休眠、菜单和其他暂不可展示状态暂时隐藏并在可展示时恢复；新预览不能覆盖已显示提醒；过期的同账号提醒打开当前详情。明确取消提醒、退出登录或关闭应用仍按会话安全规则清理；临时故障或休眠只保留已显示气泡，同时取消旧会话待发送的通知。预览不变更真实提醒记录。

验证进展：macOS 路由回归已复现原先额度变化与隐藏后不恢复的问题，修改后通过；新增失效动作、预览覆盖、会话取消回归通过。Windows Core 行为测试 15/15 通过，Windows 应用及 UI 测试工程已跨编译通过；Windows 原生 UI 和用户设备尚未验证。完整最新治理检查、macOS 候选构建安装及实际交互验证待执行；尚未公开发布。

完整治理 `PATH="$HOME/.local/share/quotabar-dotnet:$PATH" DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer ./governance check all` 通过：macOS 199 Core + 164 AppKit 测试、Windows Core 15/15、安装和签名夹具及 Windows 应用/安装器/UI 测试工程跨编译通过；Windows 原生界面及实机未执行。随后新增重复预览回归单测单独通过。独立审查提出的过期动作、预览覆盖、临时故障及待发送投递安全问题已修改并有 macOS 回归；等待中的过期提醒仍保留消息历史，未承诺补发失效提醒。

开发候选 `candidate-20261104-142848` 基于未提交工作树构建（provenance 标记 dirty，版本号仍为 1.6.0），签名、源码摘要、隔离启动退出及 DMG CRC 验证通过。仓库事务安装器安装至 `~/Applications/QuotaBar.app`，确认候选可执行文件摘要一致；发现 `/Applications/QuotaBar.app` 的正式版仍在运行，已正常退出它并显式启动用户目录候选，PID 24082、ready、has_quota=true。真实示例预览在关闭设置窗口后仍显示，等待超过 16 秒仍显示；点击“知道了”关闭，重新预览后点击“查看详情”，诊断确认 detail_visible=true。原 `/Applications/QuotaBar.app` 正式版保留；之后如果从该路径启动，会回到旧行为，不能将候选视为公开发行或替换该正式安装。未验证锁屏/休眠实际恢复、Windows 用户设备或长时间真实提醒；无真实手机测试推送。当前未提交、未推送或发布。

用户授权提交并推送本次气泡修改；本次范围为代码分支交付，不包括合并或公开发布。Windows 原生 CI 与设备验收以实际结果另行记录；本机候选和 `/Applications` 正式版仍为不同安装。

提交前重新运行完整治理检查通过：macOS 199 Core + 165 AppKit、Windows Core 15/15，Windows 应用、安装器和 UI 测试工程编译通过；Windows 原生执行和用户设备验收仍未完成。

已将气泡修复提交 `0db2f6ad62754286ddbb819f55dc023f72adfabf` 推送至 `codex/fix/persistent-notification-bubbles`，创建 [草稿 PR 67](https://github.com/JaceHwang/QuotaBar/pull/67)。提交及推送钩子检查通过；远端 CI 已启动，结果待确认。未合并或公开发布。下一动作：跟踪 PR 的双平台 CI，并独立安排 Windows 设备和 macOS 锁屏/休眠验收。

## 2026-11-04 消息中心统一列表

用户要求将未读提醒与历史消息合并，未读字体加粗并有背景阴影，点击后变成默认已读样式；经三张概念图对比，用户选择 C 圆角阴影卡片，详见 [设计](superpowers/specs/2026-11-04-unified-message-list-design.md)。新分支 `codex/feat/unified-message-list` 从气泡修复 PR67 的 68e118a 建立，保留当前 Mac 候选的气泡行为；PR67 仍为独立草稿，后续集成需处理分支依赖。

当前源码已在 macOS 和 Windows 将双页签改为时间倒序单列表，保留未读数量、详情、全部已读、窄窗口返回和失败重试。未读标题/摘要加粗、圆角阴影卡片，已读恢复常规字体及平面背景，选中边框与未读状态分开；写入失败保留未读外观，程序恢复选择不触发连锁已读。Windows 列表刷新时维持选中消息可见；Windows 浅/深色、系统高对比及键盘/虚拟化仍需原生验证。README 文字与双语 AppKit 测试夹具截图更新，新截图为示例数据而非用户账户记录。

验证进行中：macOS 原生消息界面回归曾先复现原双页签及读后移除，现统一列表通过；补充浅/深色字体阴影、卡片边缘、保存失败和三语言图像测试。Windows Core 基线 15/15、Windows 三项目中的 UI 测试工程交叉编译通过；新 WPF 原生交互及截图无法在 macOS 执行，尚未有 Windows CI 或用户设备结果。全量治理、最终候选打包安装及实际界面验收待执行；尚未提交、推送或公开发布。

### 2026-11-05 验证与 macOS 候选安装

完整 `./governance check all` 通过：macOS Core 199 项及 AppKit 168 项，Windows Core 15/15，Windows 应用、安装器和原生 UI 测试工程跨编译通过。macOS 测试使用隔离消息数据验证点击后原位已读、读写失败、三种语言、浅深色、长列表及卡片外观；Windows 新增原生交互、样式及长列表测试已编译但尚未在 Windows 执行。

本机候选 `candidate-20261104-164627` 来源于未提交工作树（基线 68e118a，版本 1.6.0，provenance 标记 dirty），源码快照 137 个文件与当前源码一致，签名、隔离启动、DMG 校验通过。使用仓库安装器安装至 `~/Applications/QuotaBar.app`，可执行文件摘要一致，独立进程 ready 且额度可用；实际打开消息中心确认历史消息汇入单列表，当前未读数为 0，未改变用户消息状态。未读卡片及点击变化的验证来自隔离测试，并非当前账户实测。`/Applications/QuotaBar.app` 中的正式版未替换；Windows 原生 CI、Windows 设备和新功能公开发布均未完成。实现仍为未提交工作树，后续需处理对 PR67 的分支依赖并安排 Windows 原生验证。

## 2026-11-05 内测体验设计调研

用户要求内测体验默认关闭，必须多次手动确认后开启；开启后可收到内测安装包更新，GitHub 区分内测与正式包。用户选择先看稳重可信的效果图，已生成 A 融入现有设置、B 独立卡片、C 分步侧栏三种概念，等待用户选择；公开仓库中的内测安装包是否允许公开下载也待用户确认。

用户随后选定 B 独立内测卡片，并确认 GitHub 公开预发布、应用仅向主动开启内测的用户提供内测更新。概念图保存在 `docs/superpowers/specs/assets/beta-experience-b.png`；同一清单分渠道与独立清单两种更新方案已展示，等待选择。

用户随后选择同一清单分开 `stable` 与 `beta` 渠道。已保存[视觉简报](superpowers/specs/2026-11-05-beta-experience-visual.md)与[完整设计初稿](superpowers/specs/2026-11-05-beta-experience-design.md)，包含双次确认、禁用后的已安装 Beta 行为、双平台完整版本身份、清单兼容、并发及 GitHub 预发布验证；正在独立审阅，尚待用户批准。未改产品源码、发布设置或公开资产。

独立设计审阅完成：明确了偏好保存失败不能在重启后被凭空识别，内测设置损坏不得覆盖其他偏好；补齐完整 Beta 身份缺失时拒绝回退、已安装版本的更新助手必须支持 Beta、Windows 版本分量边界，以及正式版→Beta→正式版的端到端验收。设计已据此修订，等待用户审阅；未进行实现、候选打包或发布。

用户已确认按设计实现。首个里程碑：双平台核心代码新增严格产品版本比较、同清单双渠道筛选及独立内测偏好存储；缺失/损坏偏好默认关闭，损坏文件隔离，保存失败可观察。正式版覆盖同数字 Beta 的回归在两端先失败后通过；筛选与持久化回归也已通过。macOS `UpdateFeedTests` 10 项通过，Windows Core 行为 18/18 通过；尚未接入界面、下载信任校验、更新助手或发布流程，不代表内测功能可用。保留消息中心的未提交改动，尚无新发布。

后续实现进展：双端信任解析和下载已有内测授权及 GitHub prerelease 标记校验，更新助手交接前会重新检查授权；新增完整产品版本身份规则。macOS B 卡片、两次确认、退出内测、进行中正式更新保留以及内测包签名校验已有聚焦回归；浅/深色测试截图发现文案被挤窄，修复后实际渲染及宽度回归通过。Windows 设置界面与 GitHub 清单/打包发布链路尚未完成；全链路、Windows 原生测试和新候选安装均未执行，不能视为功能完成。编码记忆查询返回 `MemoraX HTTP 401`，依据当前源码与文档继续；未公开发布。

只读调研发现现有 Pages 更新清单与双端客户端仅接受正式版；虽已有 Release Please beta 配置和预发布工作流，当前 staged 打包适配器仍拒绝预发布标签，且客户端、安装信任校验只解析三段数字版本。未开始产品实现或修改发布配置，未公开发布；消息中心未提交改动及 Windows 原生验证待办保持不变。下一步根据用户选择确定界面和下载权限，再形成可审阅设计。

### 2026-11-05 内测体验实现与独立审阅

按用户确认的 B 卡片及同清单双渠道方案，已接入双端设置、两次确认、持久化、版本选择、下载授权、安装助手、发布标签和清单生成；保留统一消息列表未提交改动。独立审阅发现的身份绑定、清单损坏、撤销授权后重启、保存失败提示及首个 Beta 版本号问题已补充回归并修复。最新聚焦验证：Mac 清单 12 项、内测设置写入失败与重试通过，Mac 真实助手隔离环境的允许、拒绝、交接后撤销三条路径通过；Windows Core 20/20、归档程序集身份篡改拒绝通过；14 项清单测试和 3 项标签路由测试通过，真实 GitHub 只读生成结果仍为双平台正式版 1.6.0。以锁定 Release Please 17.3.0 实际演算正式版到 beta.1、beta.2、beta.3 及正式分支版本；未创建标签或发布。

后续仍需最新源码的完整治理检查、macOS 候选构建和安装验收，以及 Windows 原生 UI/安装助手 CI 或设备验证；跨编译不代表 Windows 实机通过。Windows 原生脚本已补充内测授权与撤销场景，但本机非 Windows 尚未执行。公开发行仍须用户明确授权；未公开发布或覆盖已发布资产。MemoraX 查询仍返回 HTTP 401，使用仓库证据继续。

### 2026-11-05 内测候选本机验收

完整治理检查通过：macOS Core 209 项、AppKit 176 项，Windows Core 20/20，Windows 应用、安装器及 UI 测试工程跨编译通过。随后修正 Windows 原生测试夹具，使 Beta 分支也使用与程序集一致的数字身份；脚本语法及最新快速检查通过。Mac 真实助手的全部隔离事务场景通过，包含授权允许/拒绝/交接后撤销，以及同一安装目录正式版→beta.1→beta.2→同数字正式版，保留测试用户数据。锁定 Release Please 17.3.0 版本序列演算、14 项清单及 4 项标签/治理路由测试通过；以真实公开 GitHub 资产只读生成清单，结果仍为双平台正式版 1.6.0，没有部署。

Mac 开发候选 candidate-20261105-110930 基于当前未提交工作树（基线 68e118a、版本仍为 1.6.0），141 项源码摘要一致，签名、隔离真实启动退出和 DMG 校验通过，已事务安装至 ~/Applications/QuotaBar.app，进程 PID 62079。实际界面检查 B 内测卡片默认关闭，两步确认均正常，第二步取消后仍关闭；没有替用户开启内测。安装及界面检查前后账号、通知策略和渠道偏好摘要一致。候选明确显示“开发候选”。

当前状态为双端实现、本地核心验证及 Mac 候选验收完成。Windows 原生 UI、安装助手新增内测场景及用户设备尚未执行；不能用跨编译替代，待 Windows CI 或设备验证。当前未提交、推送、合并或公开发布；保留统一消息列表工作树以及对 PR67 的依赖。下一步为 Windows 原生验证和用户后续授权的分支交付。

### 2026-11-05 Beta 发布授权与准备

用户明确授权将当前版本提交、推送并发布测试版本。范围包含当前统一消息列表与内测更新功能，走专用 Beta 分支及 Release Please 版本 PR，不发布正式版。发布前最新完整治理检查通过；后续需等待双平台原生 CI、生成并核验 Beta 版本 PR，再按精确标签构建发布，保留正式版及既有资产。

### 2026-11-05 v1.7.0-beta.1 测试版公开完成

用户授权提交推送并发布测试版。功能eea0e51及标题修复e330721已推送，功能草稿PR68保留；Release Please版本PR69生成1.7.0-beta.1并合并a4e2f91，精确tag一致。最新版本PR双端完整CI41989518850及治理41989525413成功，补齐Windows原生UI和内测助手场景。Mac发布41991141192、Windows41991147544成功，10项公开资产，预发布且非latest，正式latest仍1.6.0。校验清单与GitHub全部digest、元数据和来源证明一致；大包本地重复下载慢而停止，不宣称本地完整重验。详见docs/releases/v1.7.0-beta.1.md。

首次测试从发布页安装；默认分支尚未集成双渠道生成器，线上清单仍正式渠道。本次未合并功能到main、未发布支持Beta的正式版、未将本机开发候选替换为公开Beta。后续安排线上生成器集成、支持Beta的正式客户端及设备反馈。

### 2026-11-05 Beta 在线发现修复与部署

用户反馈本机开启内测仍检测不到，实查本机偏好为true、版本1.6.0开发候选，线上schema1仅stable。用户授权处理后，真实资产新生成器输出双端stable1.6.0、beta1.7.0-beta.1，14项测试通过；PR68双端CI41992057033及41992050049、治理均成功后合并main为626b6002bc45ff82e10e56cfdcc3f393bb736eb2。Pages41993697193构建部署成功，公网两平台渠道版本核验通过。本机实际点击检查更新显示「可用更新 内测版1.7.0-beta.1」和立即更新按钮，没有发起安装。同步修正Beta发布说明并重新生成清单，以移除已过时的未部署说明；未发布正式安装包，latest仍1.6.0。MemoraX查询超时，使用源码和部署证据继续。

### 2026-11-05 本机Beta更新失败诊断

用户反馈更新失败。实际界面错误为downloading: NSURLErrorDomain(-1001)，当前仍运行1.6.0开发候选；失败在下载阶段，尚未进入安装。源码下载请求等待超时30秒、资源总时限900秒；Beta DMG117641362字节。随后对同一官方资产的1MiB范围请求返回HTTP206，3.20秒完成、约327KB/s，证明此刻链路可用但不证明完整包持续下载可靠。没有依据将失败归因版本、签名或安装助手；不修改安全校验、不自动重试安装。下一步可用户点击重试；若持续超时，采集持续下载证据再评估空闲超时、断点续传与有界重试。

### 2026-11-05 消息列表选中文字不可见修复

用户确认跳过效果图，按现有 C 阴影卡片设计修复：选中行使用淡蓝背景、蓝色边框，文字保持随浅深主题变化的语义颜色；保留未读加粗和阴影，点击后标为已读的行为不变。原因是自定义行只绘制蓝框，却沿用 AppKit 深色选中背景语义，导致文字变白。新增回归先复现失败，再通过重写行的 interiorBackgroundStyle 修复。消息中心 15 项测试通过；实际查看简体中文浅/深色渲染，标题、摘要、时间清晰，三语言截图均已生成；强调及非强调状态断言通过。仅修改 macOS 源码，Windows 未改、未重测；尚未打包安装、提交或发布，此前公开 Beta 不包含本次修复。

本机生效验收补充：用户反馈未生效后，将修复构建为 candidate-20261105-171717，完整 macOS 测试、发布构建、签名、隔离启动及 DMG 校验通过。事务安装至 ~/Applications/QuotaBar.app 并重启，安装后可执行文件与候选一致；账号、通知策略及内测偏好指纹均保持。实际打开消息中心并选中用户截图中的 Beta 更新消息，截图确认淡蓝底、蓝框及标题/摘要/时间清晰可见；本机修复已生效。未提交或公开发布。

### 2026-11-05 Windows 内测开关实机反馈

用户报告两次确认后仍关闭。检查发现设置开关在 Checked 属性变更调用栈内重置 IsChecked 并进入模态确认，存在属性变更/嵌套消息循环重入风险；原原生测试仅直接调用控制器，未覆盖实际 Checked 路径。本轮将确认流程延后到 WPF 属性变更结束，并对重复交互加锁；原生回归改为触发实际开关、运行嵌套 dispatcher、检查两步确认及持久化。Windows 测试工程跨编译通过；本机为 macOS，尚未执行 Windows 原生回归，不据此宣称实机修复。待完整治理检查及 Windows CI 验证，未发布新安装包。MemoraX 查询返回 HTTP401，继续依据源码。

Windows 开关修复验证补充：提交 275787d 已推送 codex/fix/notification-selection-beta-toggle（包含此前已在 Mac 安装验收的消息选中态修复）。本地完整治理检查通过；CI42009067852的 Windows「Native Windows UI smoke and rendering」步骤成功，新增真实 Checked 路径、两次确认、重入刷新和持久化断言已在 Windows 执行通过。该 CI 后续打包及安装事务尚在运行；未发布新 Beta，用户设备未安装修复包，不宣称用户实机已解决。

### 2026-11-05 v1.7.0-beta.2 已发布

用户明确授权发布测试版。Release Please PR71自动生成1.7.0-beta.2，精确标签a1cb8d3；版本PR双端CI42028831601及治理42028837938全部成功。此前功能CI卸载清理访问拒绝在原任务重跑后全流程成功。Mac42030841425、Windows42030846908发布成功，10项公开资产摘要及元数据来源一致；大包未本地重复完整下载。Pages42031512408部署成功，公网双平台beta1.7.0-beta.2、stable1.6.0，latest仍1.6.0。新包包含Windows内测开关确认时序和Mac消息选中态修复；未自动替换本机为公开Beta，Windows用户设备新版本验收待用户安装。详见docs/releases/v1.7.0-beta.2.md。

### 2026-11-06 macOS 全局安装迁移

用户明确要求将安装位置改为全局 /Applications。安装器默认目标及生产更新助手固定目标已统一为 /Applications/QuotaBar.app；用户目录旧名/新名副本迁移到私有备份，已存在的全局版分别保留。新增全局优先、双副本迁移、迁移失败恢复及旧安装包拒绝回归。安装包的签名Info.plist增加CUSInstallLocation标记，更新校验在替换前拒绝缺少全局路径能力的旧包。账号及配置目录继续使用原有用户数据根。

安装回归14项通过，Swift Core210和AppKit177项通过，快速治理、签名、启动、DMG及141项来源摘要核验通过。完整原生助手夹具测试覆盖成功、取消、超时、回滚、被中断恢复、内测授权/撤销及stable→beta.1→beta.2→stable链。为避免测试触碰真实全局应用，仅助手夹具使用QUOTABAR_UPDATE_TESTING编译标记，将全局目录布局映射到隔离根；生产构建不启用此标记且固定/Applications。Windows源码未改，未重测。

candidate-20261106-110830已通过仓库安装器事务安装到/Applications/QuotaBar.app，PID91540及采集子进程91544路径均来自全局应用。用户目录旧副本已备份并迁出，既有全局版备份仍在。安装二进制与候选一致；账号、通知策略和内测偏好指纹相同。实际界面显示额度充足及当前额度，运行正常。当前和备份应用启动状态查询均返回3，未将其解读成已启用登录启动。此次为已安装的开发候选，产品版本未手改；全局路径适配尚待新版本公开发布。代码尚未提交或推送。MemoraX查询401，依据代码与本机证据完成。

### 2026-11-06 全局迁移后旧Beta包校验失败

用户报告verifying: QuotaCore.UpdatePackageError(4)。核对本机/Applications候选的CUSInstallLocation=/Applications/QuotaBar.app；已下载并解包的公开1.7.0-beta.2缺少该标记。当前校验明确抛invalidIdentity，对应此次错误，尚未进入替换。原因是此前仅本机安装全局适配候选，公开Beta2仍为用户目录旧安装链。修复交付需要发布已验证全局适配的新测试版，保留包身份校验；已向用户请求下一版（预计beta.3）公开发布授权，依据AGENTS公开发布要求。此轮未修改源码或发布。

### 2026-11-06 全局适配测试版发布授权

用户明确确认发布新的测试版。当前目标为通过Release Please生成下一Beta（预计1.7.0-beta.3），包含已在本机验证的全局安装/更新路径、可恢复迁移和签名路径能力标记。先执行最新完整治理和版本PR双端CI，再按精确tag构建两平台公开包及核验线上清单。旧公开Beta仍使用用户目录，首次迁移需新安装器；本机已有全局候选可直接使用新包的应用内更新。

### 2026-11-06 v1.7.0-beta.3 全局路径适配已发布

用户明确授权后，生成Release Please版本PR。PR72自动更新分支产生的超长合并标题被治理拒绝并重建；PR73暴露原取消测试固定延时竞态，改为显式同步门闩后本地6项通过。最终PR74的完整双端CI42156566946及治理42156566858成功，合并/精确tag598ea573。Mac42158062253、Windows42158065544发布成功，10项公开资产摘要及来源核验通过；Mac发包直接校验DMG中的全局路径标记。Pages42158518014部署成功，公网双端beta1.7.0-beta.3、stable1.6.0，latest仍1.6.0。本机实际检查已发现beta.3，保留上次beta.2失败记录，点击重试将使用最新available版本；没有代用户点击安装。公开大包未本机重复下载/安装，CI原生证据与用户设备验收分开记录。详见docs/releases/v1.7.0-beta.3.md。

### 2026-11-06 v1.7.0-beta.3 发布完成与账户页新需求

用户明确授权发布全局适配测试版。全局实现caa9a9b在Beta分支为dc92478，另补发包路径标记断言及取消测试显式同步。GitHub更新PR分支的默认合并标题触发治理限制后关闭PR72重建；PR73发现既有固定延时取消测试竞态，修正后从最新分支生成PR74。PR74版本文件同步1.7.0-beta.3，CI42156566946双端完整成功、治理42156566858成功，合并/tag598ea57395b3aded3709d73cc2beb71f0790ef40。Mac发布42158062253及Windows42158065544成功，10项公开资产摘要与两份校验清单、下载的元数据及来源commit一致；发布验证器已检查DMG内CUSInstallLocation=/Applications/QuotaBar.app。Pages42158518014成功，公网双端beta均1.7.0-beta.3、stable1.6.0，latest1.6.0。大包未本地重复完整下载；本机仍为已验证全局候选，公开beta.3安装验收待实际更新。

用户随后要求将额度详情浮窗部分或全部信息同步到账户设置页，全新UI设计、开发方案及实现。用户明确选择先生成效果图再选择方案。当前按完整额度信息为设计范围收集上下文，兼顾macOS及Windows、浅深主题和现有账号操作；尚未进入新界面编码。详情已有QuotaDetailContent/QuotaDetailFormatter（周期、重置、Bank、Credits、Token及数据时间），账户页当前主要是身份、状态和操作。MemoraX本轮账户复用查询401，使用当前源码继续。

账户页视觉进展：imagegen已生成A清晰概览（双额度卡片、Token/Bank并排）、B信息台账（紧凑对齐表格）和C状态工作台（身份列+状态工作区）三张概念图，均以完整额度详情和现有导航/账号动作为范围，使用示例数据。用户选择问题已发出，等待明确方向；尚未编码或为新页面编写测试。发布记录已保存至docs/releases/v1.7.0-beta.3.md。

### 2026-11-06 账户与额度A概览实现

用户选定A清晰概览，按原始设计并实施请求继续开发。已保存选定概念图、视觉设计和开发计划。macOS将QuotaDetailContent补充分组字段并保留原有rows，以同一格式化快照驱动浮窗和账户页；Windows共用浮窗Token/Bank呈现逻辑。双周期额度、重置时间、当前周期Token统计、全部Bank明细和Credits已接入，缺失第二周期、无Token、离线/过期及退出清除已有处理。宽度不足760pt时下方分区改为纵向，账户页最大960pt，其他页维持640pt。

Mac聚焦回归覆盖正常设置入口、三语言/深浅主题、双/单周期、20条Bank、账号数据清理及窄宽布局，生成并检查隔离数据渲染。完整只读审阅发现Windows按钮主次层级被通用样式覆盖及高对比度额度色问题，已修复。另保留Mac统一30pt按钮规格并提供次级/无填充样式。最新完整governance check all通过，Swift Core211、AppKit180、Windows Core20/20和三工程跨编译通过。Windows新增原生账户页测试已编译，原生CI待运行。Mac新候选尚未安装，本机仍为此前全局候选。此轮未发布新安装包。

账户概览候选验收补充：实现66c47ce已推送，随后合入已发布beta.3基线为86df989，避免开发候选使用旧产品版本号。最新完整治理再次通过。candidate-20261106-221114基于86df989，143项来源、签名、独立启动与DMG通过，已事务安装至/Applications/QuotaBar.app，完整版本1.7.0-beta.3且标记开发候选。真实设置账户页已显示当前周期额度、Token统计和全部Bank/Credits，滚动到下方确认操作与明细可达。可执行文件与候选一致，账号、通知策略和内测偏好指纹保持。Windows CI42231430516原生账户页测试成功，其后完整安装更新事务仍在运行；治理42231430603成功。隔离Mac截图已人工检查；Windows测试截图已下载并人工查看浅/深色布局，发现浅色额度/当前日标签偏亮，已进一步调深新账户页数字并统一展开图表柱条；Windows用户设备验收另行记录。此次账户页功能尚未公开发布。

最终颜色与候选补充：浅色账户页额度数字采用加深的同色系，深色适当提亮；展开图表统一蓝色柱条并使用语义文字，Windows原生测试增加大号数字至少3∶1对比度验证。修正7e1c2ec已推送。最新本地完整检查211 Core/180 AppKit及Windows Core/跨编译均通过。candidate-20261106-222232（143项来源、签名、启动、DMG通过）已更新安装到/Applications/QuotaBar.app，并实际查看真实账户页的两档额度、Token和Bank。可执行文件及账号/通知策略/内测偏好指纹保持一致。主体86df989的完整CI42231430516双端成功；最终7e1c2ec的CI42233179603 Windows原生UI和对比度回归成功，完整作业仍运行，治理42233179946成功。旧主体CI的Windows浅/深色截图已下载并人工检查布局，最终颜色源变化由新增对比度回归验证。公开发行尚待后续授权。

账户概览最终交付：7e1c2ec的[完整CI42233179603](https://github.com/JaceHwang/QuotaBar/actions/runs/42233179603)双端全部成功，包括原生界面、独立启动、候选来源/完整载荷、安装/升级/卸载及应用内更新/健康回退；治理42233179946成功。A方案的设计、开发计划、双端实现、Mac全局候选安装及真实数据验收已完成。当前安装为1.7.0-beta.3开发候选，Token沿用浮窗的当前额度周期统计口径。Windows用户设备验收尚待实际使用反馈，本轮交付的原生验证来自Windows CI。下一步为用户体验设置账户页，后续公开发布依据新的明确授权执行。

最终Windows原生CI的浅/深色账户页截图已下载并逐张检查，大号额度数字、蓝色Token柱图和Bank明细清晰可读，卡片布局与选定A方向一致。开发计划检查项及项目看板已更新并通过校验。

### 2026-11-07 Windows 实机草稿修复集成

用户要求查看远端3f16313对应的Windows实机修复草稿PR，并合入当前账户概览版本。当前分支codex/feat/account-quota-overview，HEAD7e1c2ec；上轮验收文档有两项未提交变更，继续保留。governance doctor通过，hooks active。已fetch origin并核对全部远端分支、PR及提交接口，当前JaceHwang/QuotaBar未找到3f16313，GitHub提交接口返回422。已请求草稿PR链接、编号或正确完整提交号，取得来源后审阅全部改动及依赖，解决与账户页的冲突并执行完整验证。当前尚未修改产品源码或合入其他修复。
### 2026-11-06 Windows 内测设置保存兼容修复

用户在 Windows 安装 beta.2 后报告“无法保存内测设置”，明确授权修改并在本机生效。范围为 UpdateChannelStore 保存和损坏文件隔离对 ERROR_INVALID_HANDLE (0x80070006) 的兼容，使用既有偏好存储的备份复制策略，保留正常原子替换和其他错误传播。覆盖失败恢复原文件，恢复失败保留有效备份并阻止后续覆盖；重启保持关闭，不自动恢复旧的内测授权。

基于 v1.7.0-beta.2 的独立分支 codex/fix/beta-channel-save。定向错误注入测试先复现保存失败，再通过兼容处理；新增覆盖部分写入、首次保存失败、备份失败、恢复失败后的重试/重启、外部恢复后再次保存和损坏文件隔离失败。独立审阅发现“新文件完整但复制报错、恢复失败”时需要持久恢复标记，先失败回归后修复；标记在兼容写入前刷盘，失败恢复保留，读取保持关闭并保护旧备份。最终复核无新增问题。

完整 Windows Core 套件通过，包括 20/20 行为测试、存储兼容、下载/信任、生命周期及安装事务测试。Windows 实际 WPF 开关开启、关闭、重新开启及错误恢复的原生聚焦测试通过。全量原生 UI 套件未全过，退出测试子进程的浮窗指针拖动断言失败（floating controls: native pointer drag moves transparent background），导致 actual Quit awaits updater cleanup without a runtime 失败，未修改该无关逻辑。Mac 测试未在本机执行。

本地候选 .dist/beta-channel-save/QuotaBar 基于已核验的官方 beta.2 包，仅替换应用和 setup 的 QuotaBar.Core.dll，重新生成本地开发来源及包摘要。Core SHA256 为 17c061802af0af0aa952a5d3c6b1a660fdde449252f9722587f562ca8594fcf4。官方安装器仍因安装事务重命名返回“句柄无效”，采用先完整备份再复制替换，安装后所有文件摘要一致。实际设置界面关闭内测成功，再开启后显示“已开启”，正式设置为 true，兼容备份为之前的 false，未残留恢复标记。已重启验证持久化。旧程序备份在 .dist/beta-channel-save/previous-installation。

项目进度工具不可用，当前检出未包含 .project-board/board.md，依据此路线图和实际源码继续，未生成或手改项目看板。governance doctor 的 hooks、分支和完整快速检查通过。此次只交付本地开发修复候选，不修改产品版本或公开发行记录。

用户追加授权提交、推送并创建远程草稿 PR，目标为当前 codex/prerelease/beta 分支。推送前执行 governance check all，快速检查、14 项更新清单和 4 项标签路由测试通过，完整检查因 Windows 缺少 macOS xcrun 在 Swift 测试入口停止。保留完整 Core 和内测开关原生验证证据，以及全量 Windows UI 的浮窗拖动失败记录，不宣称跨平台全通过。草稿交付不包含合并或发布授权。

2026-11-07集成结果。用户补充远端分支codex/fix/beta-channel-save后，已取得3f16313575d5f33d37e1f1d8e498a6de27495061并审阅，cherry-pick为e6b7924。仅路线图追加记录发生冲突，双方记录均保留，产品源码自动合并。该分支另有9ca7c18的开发同步治理改动，本轮按指定Windows实机修复范围选取3f16313。最新完整governance check all通过，包含新增内测存储错误注入回归、Swift测试与Windows三工程跨编译。当前Mac环境未执行新的Windows原生测试，来源分支的实机证据按历史记录保留。修复已进入当前账户概览分支，后续候选构建及公开发布按授权推进。

2026-11-07用户明确授权发布当前最新功能测试版。范围为账户概览和Windows内测设置保存修复，使用Release Please生成下一Beta版本，执行双平台原生CI、准确标签打包及公开更新源核验。
### 2026-11-07 双实机代码同步工作流

用户授权按平台执行本地检查、显式草稿同步和远程双平台合并/发布门槛。新增 check local/sync，草稿模式仍要求快速检查成功，拒绝 CI、主分支、预发布分支和标签。本机 Core、应用/安装器构建通过，原生 UI 测试存在 initial floating close hidden 失败，草稿同步明确报告该失败。新增同步/平台路由和精确提交发布 CI 核验测试，补齐 Windows 原生 Python/Git Bash 兼容。操作指南及 PR 实机证据模板已更新。远程规则和草稿 PR 随交付核对，跨平台 CI 与 Mac 实机结果待远程执行。

### 2026-11-07 Windows beta.4 本机更新回滚排查与恢复

用户报告本机下载并安装后显示新版未能正常启动、恢复旧版。最新更新目录 bdd0a945cf284e0eb93f1ab16dbe6f33 对应官方 1.7.0-beta.4（2281d6be3bf127eb6057758c3ab503afdb733571），存在 ready/handoff/rolledBack 回执，无 health 回执，当前安装仍为本地兼容修复的 beta.2。在安装事务目录内用隔离空目录调用 System.IO.Directory.Move，复现 IOException“句柄无效”；事务替换依赖相同调用，通用 rolledBack 文案将安装阶段失败描述为启动失败。原助手未持久化具体异常，无法从该次回执单独恢复原始异常堆栈。

本轮使用已下载官方 beta.4 包恢复本机。核验 ZIP 和外部来源文件的长度与 SHA256、解包来源文件一致性、785 项包文件摘要。完整备份并逐文件核验旧安装至 %LOCALAPPDATA%/Programs/.QuotaBar-install/manual-backup-20261107-180821，随后复制替换安装目录并移除旧版独有文件，安装后全部清单摘要一致。启动 PID31512 来自标准安装路径，运行超过12秒，standalone-state 为 Ready、has_quota=True、floating_visible=True，内测授权仍为 true。

本轮为本机安装恢复，未修改安装器源码。自动更新所依赖的目录重命名兼容问题仍需后续修复及错误注入/事务恢复回归，未据此宣称自动更新链已修复。项目进度技能工具不可用，检出缺少 .project-board/board.md，依据路线图与本机证据记录，未生成看板。

### 2026-11-07 Windows 安装器无效句柄兼容修复

用户明确要求执行安装器修复。沿用现有隔离工作区，创建 codex/fix/windows-installer-handle，基于 9ca7c18；Core 和 Setup 修复前内容与官方 beta.4 一致，保留既有路线图修改。governance doctor 通过。进度技能工具不可用，缺少 .project-board/board.md，继续按路线图和实证记录。

InstallationFileOperations 对 0x80070006 启用带文件摘要清单的复制事务，记录 copy-move.json，在完整副本刷盘及校验完成后记录 complete 并删除源。重启时先恢复复制，再恢复既有安装事务，其他重命名错误继续传播。InstallationState 保留中断写入后的有效临时记录，逻辑删除先删最终文件、后删临时记录。更新任务/回执写入复用无效句柄兼容提交，助手新增 failure.json，包含 preparing/installation/startup 阶段、错误码及异常堆栈。安装与恢复同时失败时保留两项异常。

错误注入回归先复现安装失败，再验证首次安装、升级、健康失败回滚、卸载恢复、备份复制失败重试、复制中断、源清理中断、恢复失败重启、校验损坏及受管路径拒绝。独立审阅发现并修复原始异常被恢复异常覆盖、临时历史残留、健康成功后阶段未重置，以及临时日志过早删除；后者通过实际 Windows 文件独占锁先失败后通过。最终审阅无遗留问题。完整 governance check local 退出 0，包括 Core 全套、20/20 行为测试、应用/安装器构建及原生 Windows UI 套件；本轮浮窗和真实 Quit 测试通过。未在本机执行 Mac 或远程 CI。

本地候选 .dist/installer-handle/QuotaBar 基于校验过的官方 beta.4，替换应用与 setup 的 Core DLL、Setup 可执行文件和程序集，保留官方 beta.4 其余界面及运行时。来源明确标为 local-development-candidate，并分别记录原发行来源和修复源码摘要，未修改产品版本。Core SHA256 为 91f3bda21b82a10052b0ad12edd9251e5cc88d18fe8f22a6ccf0f831dd02a7be。旧安装完整备份于 %LOCALAPPDATA%/Programs/.QuotaBar-install/installer-repair-backup-20261107-185810。修复后的 Setup.exe 已实际完成安装，785 项文件摘要一致，应用 Ready 且额度可用。

实机更新助手第一次使用未修改的官方 beta.4 包。交接及目录替换成功，随后旧 Core 在健康回执的 File.Move 留下完整临时回执，应用未提交 health.json 并退出。新助手正确记录 startup 失败、完成回滚并恢复修复候选，偏好摘要一致。此探测失败记录保留，不能宣称未修改的旧官方包更新成功。正在使用包含两条兼容修复的本地夹具验收完整助手链路；夹具合成发布元数据仅用于现有受信任务入口测试，标记 localTestOnly，不作为公开发行包交付。最终安装将恢复带本地开发来源的候选。源码未提交或推送，未公开发布。

验收完成补充：本地修复夹具的真实 Setup update 入口在当前设备获得 ready、handoff、health、succeeded 回执，助手退出 0，无 rolledBack；包含两条修复的包完成目录替换并持续运行。随后再次通过修复后的 Setup install 恢复带 local-development-candidate 来源的候选，785 项文件摘要及偏好摘要全部一致，最终 PID38756，状态 Ready、has_quota=True、floating_visible=True。验证记录位于 .dist/installer-handle/verification.json，testKind=local-repair-fixture；旧官方包失败探测单独保存在 official-probe-verification.json。最新快速治理检查通过，独立审阅全部问题已关闭。当前为已安装的本机修复候选，未提交、推送或公开发布；未来正式包需同时包含目录与启动回执两条兼容修复，不能把旧官方包探测失败写成更新成功。

### 2026-11-07 安装器修复本地提交授权

用户明确授权提交本次修复。提交范围为安装器/更新回执兼容处理、故障日志、回归测试、修复计划及实机验收记录。提交前 governance doctor 与快速治理检查通过，沿用已完成的完整 Windows 本地检查和修复夹具实机健康回执证据。当前交付为 codex/fix/windows-installer-handle 分支的本地 Git 提交，发行状态为本机开发候选。

### 2026-11-10 在线更新工作目录最小修复与实机验收

用户批准按最小方案实施并实际测试。基于官方 beta.5（d57e8963dcbf1045f9ffc26ce30bd3a915f8fd4b）创建 codex/fix/windows-update-working-directory。治理 doctor 在配置既有 Python/Git Bash 适配后通过。进度技能工具及 .project-board/board.md 不可用，依据路线图、源码及实际回执继续。

客户端显式指定复制助手所在目录为 WorkingDirectory；Setup 的 update 分支在解析任务后规范化原始参数，再切换到自身目录，记录 PID、继承及生效 CWD。恢复旧应用时显式使用安装目录作为应用工作目录。目录移动仅对错误32/33增加20次250ms延迟，错误6继续走既有可恢复复制，其他错误传播。failure.json 补充进程、CWD、移动路径和次数；通用回滚文案改为更新失败。原生助手测试改为父进程和助手均从安装目录启动，并传入相对任务路径，验证准备失败的日志。

短暂占用回归先失败后通过，覆盖32/33释放后成功以及持续占用21次调用、最多5秒延迟后安全失败。独立审阅发现外层 catch 在切换CWD后重新解析相对任务导致日志丢失，使用实际过期相对任务命令先复现，再规范化参数修复，现可返回 preparing 失败日志。审阅复核无剩余问题。完整 Core、Windows应用/安装器构建及原生UI套件通过，包括账户总览、浮窗、退出等待更新清理。governance check all 的快速检查通过，完整检查在 Windows 缺少 xcrun 处退出127；Mac及远程CI尚无本轮结果。

完整备份当前安装至 %LOCALAPPDATA%/Programs/.QuotaBar-install/cwd-repair-backup-20261110-175148，逐文件摘要一致。为首次在线更新，在已安装beta.4中部署修复助手并更新本地来源和包摘要，保留旧客户端。通过真实设置页“立即更新”获取官方beta.5，任务3f76cdab632b4c4c9e2587c084707049获得 ready/handoff/health/succeeded，全部安装文件摘要与官方包一致，偏好摘要一致。助手PID6780日志确认继承CWD为安装目录，生效CWD为更新缓存的current-setup，验证此次自占用路径已解除。官方包来源为release，精确源提交d57e896；此验收使用正式包，非合成发布夹具。证据在 .dist/update-cwd/online-verification.json。

随后通过修复后的安装器部署包含客户端保护、助手保护、有限重试及新文案的beta.5本地开发候选，最终启动和文件核验正在完成。Core SHA256为84b5c32b116ee6c439fa6033d11ff5497e1a0903e373c00f1ce4409bd4d2b46e。当前范围为源码修复和本机安装测试。

验收完成：最终beta.5本地候选安装完成，786项文件摘要和偏好摘要一致，PID4544，standalone-state为Ready、has_quota=True、floating_visible=True。实际设置界面显示beta.5开发候选，账户页确认额度已更新。最终证据在 .dist/update-cwd/final-verification.json。当前修复源码位于codex/fix/windows-update-working-directory，尚未提交、推送或公开发布。真实在线升级验收对应官方beta.5，最终常驻安装对应包含本轮改动的本地候选，两者证据分开保存。原生助手全模式脚本为干净测试账号设计，本轮修改其继承目录和相对任务回归，用户账号以真实在线升级验证主链路；其余恢复分支通过Core回归验证。

设置页另观察到“无法保存提醒状态，本次未发提醒”，记录为独立的提醒状态持久化问题；本轮提醒偏好文件摘要一致，在线更新收到成功回执。

### 2026-11-10 工作目录修复远端提交授权

用户授权将本次改动提交远端。交付包含工作目录双层保护、目录占用有限重试、诊断文案和回归测试及实机证据。beta.5基线推送钩子要求本机执行macOS xcrun，当前Windows无法完成；集成仓库已有9ca7c18原生设备同步工作流，以Windows完整检查和远端双平台CI继续验证。既有在线实机验收结果保持按候选和官方包分别记录。

远端提交验证补充：修复已形成23301dd，既有原生设备同步工作流9ca7c18已集成为17adf7c，路线图冲突核对后保留全部现有记录并去除重复条目。首次普通推送的Core及构建通过，但原生浮窗断言“native pointer down reaches fully transparent dimmed padding”失败，钩子阻止推送。同一二进制完整原生UI套件复跑退出0，包括账户总览、浮窗和真实Quit；随后重新执行普通推送检查。此记录保留首次失败和复跑证据。

### 2026-11-10 Windows 断点续传与安装失败缓存复用

用户要求增加断点续下载，使断网及安装报错后的重试复用已有数据。在codex/feat/resumable-windows-updates实现，基于已推送的工作目录修复分支。governance doctor通过；进度技能工具和.project-board/board.md仍不可用，按路线图和实证记录。

下载资产以官方SHA256为身份保存在Updates/downloads，与每次新建的GUID安装工作目录分离。文件锁覆盖缓存下载、校验及工作目录复制，阻止并发写入。每次重新解析官方发布和tag元数据，完整资产重新校验长度/摘要，来源仍验证版本、标签和提交。取消、传输中断和任务清理保留缓存；安装失败重试获得全新任务目录和凭据。旧版GUID目录中的有效包/来源文件可导入复用。损坏完整文件被删除重取，损坏断点在最终校验失败后清除，允许下次完整重试。

HTTP续传使用Range，严格校验206的起点、终点和总长度；范围单位大小写不敏感。200完整响应重置文件，416后尝试无Range请求。拒绝不匹配范围、压缩响应和不受信重定向；最终摘要和来源校验继续强制执行。公开IUpdateTransport签名保持兼容。

测试先复现缺少Range请求和安装失败重复下载，再验证续传、200重启、416恢复、错误范围、取消保留、截断响应、受信重定向、缓存复用、新任务隔离、旧包导入、缓存损坏恢复及并发写入拒绝。独立审阅无阻塞问题，补充损坏短前缀最终校验失败后可完整重试回归。完整Core和Windows应用/安装器构建、原生UI套件通过，含账户总览、浮窗和真实Quit；范围单位大小写回归先失败再修正，之后完整Core再次通过。Mac未在本机执行。

实网组件验收通过实际UpdateDownloadClient入口解析官方beta.5元数据，导入既有失败更新包；清理自身GUID工作目录后重试，安装包/来源数据请求均为0。独立实网缓存以已校验的1MiB前缀起步，真实下载主动取消后保留3159738字节；新操作确实发送Range bytes=3159738-，完成247401951字节，并核验官方SHA256 b9080a491ba26ff6afa19bba74ee4a018894a6367f010c4d6795daa344614213及发布来源。完成后再次创建新操作，资产数据请求为0。模拟截断覆盖断网语义，实网使用主动取消避免中断设备整体网络。记录位于.dist/resume-probe/results/verification.json。

部署沿用beta.5本地候选和既有工作目录/回执兼容，替换应用与setup的Core DLL，重建本地开发来源及包摘要；产品版本保持beta.5。整份安装已备份到%LOCALAPPDATA%/Programs/.QuotaBar-install/resume-backup-20261110-183445，安装和最终启动核验进行中。当前范围为Windows实现、本机测试和候选部署。

验收完成：断点续传Core已部署到本机beta.5开发候选，PID18632，Ready、has_quota=True、floating_visible=True，786项安装文件及偏好摘要一致。应用与setup的Core SHA256为8ffecef1a2acb46948bcf4550f77f39ef6e9270ddffbfac31a1688a672c45a70。记录位于.dist/resumable-updates/verification.json；当前源码在codex/feat/resumable-windows-updates，尚未提交、推送或公开发布。

### 2026-11-10 断点续传远端提交授权

用户授权提交远端并确认继续。范围为Windows下载续传、已校验资产缓存复用、回归测试、方案及本机验收记录。提交前governance doctor与快速检查通过，已有完整Windows测试和真实GitHub Range续传、零资产重复下载实测证据；普通推送再次执行完整Windows检查。当前按功能分支同步源码，发行状态为本机开发候选。

### 2026-11-10 Windows 更新修复本地整合

用户要求将工作目录修复和断点续传两次提交整合到本地。获取远端后核对，f808161已包含23301dd及设备同步工作流17adf7c，因此以f808161建立本地分支codex/feat/integrate-windows-updates，无需重复合并；未修改main或推送本地分支。该基线同时包含既有beta.5历史。

本机macOS执行 `PATH="$HOME/.local/share/quotabar-dotnet:$PATH" ./governance check local` 通过，包含Swift测试、安装与启动清理、Windows Core行为和安装事务测试，以及Windows应用、安装器和原生测试项目跨编译；本次未在Windows设备运行原生UI或安装验收。f808161的远端治理作业42809202607通过；CI作业42809202662的Windows阶段在快速校验时失败：Python调用bash命中未安装发行版的WSL，后续Windows原生作业被跳过；macOS阶段查询时仍在运行。下一步需修复Windows CI的Git Bash解析并重新验证，不能以本机跨编译或历史设备证据代替本次CI。

### 2026-11-10 macOS 更新断点续传与缓存复用

用户要求分析Windows提交f808161并在macOS实现相同功能。在本地整合分支实现按官方SHA-256保存更新包和来源文件，重新读取并校验发布和标签元数据；取消、传输中断和安装失败后可复用缓存，每次安装仍创建独立任务目录。支持精确Range续传、200重启、416回退、缓存损坏删除、已验证旧任务导入，以及文件锁防止并发写入；继续校验重定向、包长度、摘要和来源。取消后立即重试会等待旧任务释放缓存锁。

Range和缓存重试回归在旧代码上先失败，修复后通过；审查发现立即重试竞态，新增回归先失败再修复并复核。14项下载测试和7项更新服务测试通过，覆盖主动取消、截断后续传、错误范围、损坏缓存、旧任务导入、并发锁与重试清理。实际GitHub重定向后的产品端到端续传、候选安装和新提交的远端CI尚未执行，不将模拟网络测试等同实机在线安装。当前为本地源码改动，未提交、推送或发布。

本机完整验证：`PATH="$HOME/.local/share/quotabar-dotnet:$PATH" ./governance check all` 退出0，Swift Core 220项、AppKit 181项通过，安装/启动夹具、Windows Core行为和安装事务检查通过，Windows应用、安装器及UI测试项目跨编译通过。原生Windows UI本次未在Mac执行。下一步可基于准确源码构建候选，实际验证GitHub在线续传及安装后重试；远端Windows CI的Git Bash解析问题仍独立待修复。

### 2026-11-10 续传测试版发布准备

用户授权发布测试版进行实机测试。范围包含Windows工作目录保护与断点续传、macOS断点续传和缓存复用，按仓库规则通过Release Please生成beta版本，不覆盖历史资产。发布前需同一源码提交的两端实机结果与候选摘要，以及准确tag的双平台CI；此前Windows实机结果和macOS本地测试不等同于新整合提交的双端验收。

已定位f808161的Windows CI失败：原生Python调用bash时找到System32的WSL bash。Windows CI快速校验步骤将Git Bash的/usr/bin置于PATH前端，校验脚本显式解析shell完整路径以避免Windows进程搜索顺序命中系统目录，保留全部检查；此调整仍需远端Windows CI验证。当前准备提交、构建候选与验证，尚未发布。

提交准备：加入CI路径调整后，在macOS重新执行 `PATH="$HOME/.local/share/quotabar-dotnet:$PATH" ./governance check all` 退出0。下一步生成准确源码提交并同步开发分支，以获取双平台CI候选；正式发布前还需分别记录同提交的两端实机结果。

开发分支bcfb447已推送并创建草稿PR #80，macOS候选candidate-20261110-200403按该提交干净构建、签名和隔离启动通过，DMG SHA256为1d64af374cbaa738d99432fa1b32cb3767cf68898646fdb8ec206d6830643ac3。该候选尚未安装；后续CI修正会使其源码提交落后，不能作为后续提交的实机证据。远端Windows CI42812562691通过了原先失败的仓库校验，但下一组发布标签测试失败；原测试未输出子进程错误，怀疑仍与直接调用bash有关。现已将同步和发布测试的shell调用也改为显式解析并输出失败详情，待重新验证。

新提交b667c0f已推送，完整本机治理与推送检查通过。macOS候选candidate-20261110-200851来自干净b667c0f25aa264e5fd453a767d4bb70ec4c6ea0b，DMG SHA256为7c47670650a178af87d13234221d3d08c236306498cdd929ce341dfb11f0bc77；签名及隔离启动通过，已事务安装至本机并保留旧版备份，安装可执行文件摘要与候选一致，进程90582处于ready、has_quota=true。此证据仅证明本机安装和额度读取，真实GitHub中断续传及安装重试仍待实测。远端CI42813305315在记录时Windows快速检查和Core测试通过，原生UI及完整打包仍运行；同提交Windows实机尚未验收，测试版尚未发布。

macOS真实网络组件补充：使用当前QuotaCore的UpdateHTTPTransport读取官方beta.5元数据和来源文件，验证来源后保留128字节前缀重新请求，确认经GitHub重定向后从该偏移续传并恢复927字节完整内容，SHA256为3bdfea9903453120a00b3364ca8538f537eddccfde792097347691769a273b7d。此为来源文件的真实Range链路验证，并非完整DMG断网或安装失败后重试验收。

远端CI42813305315的macOS通过；Windows原生UI、候选载荷验证、启动退出与安装升级回退卸载通过，但应用内更新原生夹具在happy模式等待ready.json时超时，作业失败且候选未上传。日志显示助手当时仍在运行，未保留助手日志，不能确定是准备耗时还是卡住。夹具等待20秒，而应用内助手就绪预算为120秒；另一轮同提交CI仍在执行，不能将已有运行视为通过。正在进一步核查，尚未发布。

另一轮同提交CI42813312447最终双平台通过。Windows原生应用内更新覆盖receipt-failure、cancel、happy、rollback、corrupt、expired及三种beta授权情况，候选包已上传至该运行的quotabar-windows-candidate产物；Actions外层产物ZIP SHA256为65064341d8fc1557c4442c01f735755a710df937a2edb159547aa3fbf75c7a44，内层候选ZIP摘要以产物内SHA256SUMS为准。前一轮超时记录保留，未确认其根因。macOS候选已安装并读取额度；同提交Windows候选仍待用户设备验收，准确标签的CI及测试版发布尚未执行。

用户随后明确指示直接发布测试版，再由其手动进行Windows实机测试；本次测试版依用户最新指示将Windows用户设备验收调整为发布后，不能标记为发布前通过。仍执行双平台CI、Release Please和准确标签门槛；Windows助手20秒超时的首次失败记录保留，正在复跑该失败作业。

复跑完成：CI42813305315第2次尝试的Windows完整作业通过，与另一轮CI42813312447均为双平台成功；首次等待超时的根因仍未确认。功能PR #80以精确head b667c0f合并至beta分支，合并提交9f1bcde9da745688e782b1d7389097fd71c6cbd4。Release Please及该合并提交CI正在执行；尚未生成准确版本标签或发布候选。

2026-11-13续接：功能合并提交的双平台CI42817401903与治理42817401709通过。Release Please生成PR #81，版本与manifest均为1.7.0-beta.6、更新日志对应PR #80；自动创建的PR检查为action_required且无作业。已对PR准确head 6860dda82dae6c8d047eaa9b5899972b5a1af277手动触发CI43348431079与治理43348431796，等待完成；尚未合并版本PR或发布。

版本PR治理43348431796通过。CI43348431079的macOS完整governance检查中签名DMG装载测试通过，但打包脚本第二次执行同一测试时返回commandFailed；具体外部命令的stderr未保留，原因未确认。Windows作业仍运行，待完成后复跑失败的macOS作业；保留原失败证据，不以其他提交结果代替版本PR检查。

版本head的CI43348431079第2次尝试双平台通过，治理43348431796通过；第一次macOS DMG命令失败记录保留、原因未确认。GitHub未将手动workflow_dispatch检查关联到版本PR的必需PR事件状态，因此以用户身份关闭并立即重新打开同一个PR #81，head/base均未变化，触发PR事件CI43351062993及治理43351062876；等待这些必需检查后按精确head合并。

PR事件CI43351062993和治理43351062876均通过；版本PR #81以head 6860dda精确守卫合并，合并提交dc7e9a5eea00d1c3414d721983769598e657c23e。Release Please已生成v1.7.0-beta.6草稿及准确tag，tag指向该提交，暂无发行资产。准确提交的双平台CI43352745294正在执行，必须通过后才能按平台构建和发布；Windows用户设备验收按用户要求在测试版发布后执行。

准确tag的双平台CI43352745294及治理43352745286通过。Windows发布作业43354185136通过，beta.6已公开为prerelease且Windows平台可用，ZIP的官方摘要为4a7d38cfd87887e5710524754fb8852caddc997c3a6b0c4480c1bfdd56c73c76；公网SHA256SUMS与发布API一致，公网ZIP的Range首字节GET返回206，发布验证记录指向准确提交并包含Windows原生启动退出和安装生命周期证明。未重新完整下载247MB ZIP，本次Windows用户设备仍待验收。macOS发布作业43354669719进行中。

2026-11-13发布完成：macOS发布作业43354669719通过，beta.6公开页两端均为available；macOS DMG官方SHA256为ba6ef86c4c0418aea1510008c7fc9f9436f27ff5140d28e6634b109474cf3bc0。两平台公开SHA256SUMS与GitHub资产摘要一致，包地址的Range首字节GET均返回206；Windows验证文件和macOS来源文件实际下载后摘要与API一致，记录准确tag及源码dc7e9a5，分别含原生安装生命周期与macOS启动退出证明。未在本机重新完整下载Windows ZIP或macOS DMG，不将远程构建与首字节响应表述为完整公网包复核。

Pages更新作业43355065796通过，公网updates.json的beta通道两平台均为1.7.0-beta.6且链接正确，stable两平台及GitHub latest保持1.6.0。此前macOS本机安装并读取额度的是b667c0f开发候选，不等同已发布beta.6正式资产的安装验收；Windows beta.6用户设备测试按用户指示在发布后手动进行，结果待反馈。下一步由用户实际测试更新下载中断恢复、安装失败重试及正常启动/额度读取；需要时根据反馈排查。

### 2026-11-14 拟物按钮改造进行中

用户要求使用 kubai-skeuomorphic-buttons，明确跳过效果图并严格按技能规范实现。基于 beta.6 的 dc7e9a5 创建 codex/feat/tactile-buttons，保留原有未提交的发布记录。macOS 共享设置按钮已初步调整为 40pt、中性石板色和按压/悬停绘制，并同步消息中心及 Bark 布局；现有尺寸和颜色回归先失败后通过，设置、消息中心和多语言主题聚焦测试 29 项通过。截图检查发现禁用文字对比不足，已修正。此阶段仅为部分实现；五种层级、精确材质及动画、Windows 对等实现、完整检查和实机验证仍待完成，未安装、提交、推送或发布。

后续进展：macOS 共享按钮新增五种层级、md/lg 缩放、按压和悬停插值、减弱动态效果处理，并将设置链接改为文字层级；补充按压反向渐变和尺寸回归。Windows 的共享设置按钮已加入五种模板入口、尺寸缩放、石板色以及悬停/按压/键盘焦点基础状态，保留高对比度分支；应用与原生测试项目在 macOS 上交叉编译成功，XAML 仅作 XML 语法检查，未在 Windows 运行。Windows 模板尚未完整达到技能规定的 120/140/160ms 动画及按压内阴影等材质细节，不能标记为严格实现完成。

最终源码状态执行 `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer PATH="$HOME/.local/share/quotabar-dotnet:$PATH" ./governance check all` 退出 0；其中 macOS AppKit 186 项通过，包含核心、安装夹具及 Windows Core/安装事务检查，Windows 应用、安装器和原生测试项目跨编译通过。macOS 设置和消息中心多语言、深浅主题截图已检查；未在 Windows 设备执行原生 UI、模板加载及截图测试，也未构建安装候选或发布。下一步补齐 Windows 动画和按压材质，在 Windows 实机运行原生测试和视觉验收后再判断完成。

### 2026-11-14 拟物按钮补齐 Windows 动效

用户要求继续补齐先前未完成的 Windows 细节。WPF 共享模板改用原生视觉状态：位移 120ms、阴影 140ms、颜色 160ms；实体按钮按下时反转渐变、显示沿内圆角的 2 单位深度阴影及浅色底线，接触阴影收起，独立 lift 蒙版在静止和悬停时分别收缩 3、5 单位，尺寸通过 md/lg 整体缩放。ghost 按下显示凹陷，text 悬停移动箭头；系统关闭动画时使用即时状态。更新操作实际使用 text、secondary 和 tertiary 层级，窄窗口可换行；文字模板保留自定义内容与访问键，消息中心在系统偏好变化后刷新按钮，高对比度回退焦点跟随文字色。

新增可跨平台执行的实际模板生成测试，覆盖五层状态、时间、阴影参数及减弱动态效果，并纳入 macOS/Windows 本机治理检查；新增 Windows 原生回归，覆盖视觉状态、缩放、访问键、自定义模板、最小宽度更新操作和消息中心样式刷新，但本机无法运行该原生测试。独立静态审阅及复核未发现确认的阻断问题。开始续接时 doctor 因前一轮进度记录含本机绝对路径而失败，已将该记录改为环境变量写法并重跑通过；增加治理测试后同步脚本的固定命令断言曾失败，已更新断言并重跑通过；负扩散回归在实现前按预期失败，期间一轮完整检查也因此失败，修复后重新执行。

最终代码执行 `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer PATH="$HOME/.local/share/quotabar-dotnet:$PATH" ./governance check all` 退出 0：macOS AppKit 186 项通过，新模板生成测试通过，Windows 应用、安装器及原生测试项目跨编译通过。Windows 实际 XAML 解析、动画视觉、键鼠/高对比度和原生测试尚未在 Windows 设备执行，不能标为 Windows 实机通过；未提交、推送、安装或发布。下一步在 Windows 设备运行 `./governance check local`，检查五种状态、多语言及缩放，记录实际设备结果。

### 2026-11-14 macOS 按钮候选实机测试

用户授权在本机 macOS 构建、安装和实测。首个开发候选基于 dc7e9a5 的未提交源码，源码快照 144 项与工作区一致，DMG SHA256 为 2819b9465ebb84b1ed830ec3925c5da65ace8366f5d7d4e2a52f6e0ffa6dea7a；完整 Swift 测试、签名、隔离启动退出及 DMG 校验通过。通过可恢复安装器安装后，应用进入 ready 并读取真实额度，安装二进制/源码快照与候选一致；旧版本备份存在，账户和关键偏好指纹一致。实机打开设置、消息中心、已读详情并通过“查看更新”返回设置成功，页面显示开发候选标识。

深色外观的禁用文字链接实测过暗：按钮在绘制中对已禁用文字再次施加全局半透明。新增暗色像素回归在旧实现上测得最亮红色分量约 0.216 而失败；调整为仅对材质减透明、文字使用系统次级标签色后聚焦测试通过。该修复尚未构建并安装；下一步重建候选并复核实际页面。Windows 设备测试仍未执行。

最终修复候选 candidate-20261114-190029 已构建、签名并通过隔离启动退出及 DMG 校验，基线提交 dc7e9a5、工作区含未提交源码，144 项源码快照与构建时工作区一致；快照 SHA256 为 0a6f704d4660ad494b6fa83f8bf73d2f21a62af63ab451e711852a81378502c6，DMG SHA256 为 d7f3bb5091a55680a82c0fcd875ee5b8ae3491b27ba30ba1b1a9d2435af6ad27。构建过程 Swift AppKit 187 项通过，含暗色禁用文字像素回归。通过可恢复安装器重新安装后，签名有效，安装二进制和源码快照与候选一致；账户文件、通知策略及更新通道指纹与安装前一致，前一候选备份存在。安装后进程 31615 状态为 ready、has_quota=true、floating_visible=true；实际打开关于页确认开发候选标识及暗色禁用链接已可辨识。首个候选上实际验证消息中心、已读详情与返回设置，最终候选上复验启动、额度与修复后的页面；未对最终候选重复所有消息中心交互。当前为本地开发候选，未提交、推送或公开发布；Windows 原生实机验证仍待进行。

### 2026-11-14 全项目按钮协调调整

用户再次要求统一整个项目的按钮颜色及样式，并沿用跳过效果图的决定。macOS 设置侧栏、提醒矩阵、阈值操作、消息气泡、悬浮关闭及详情固定/设置/外链接入共享触觉样式；深色次级和三级采用中性深灰，浅色保留技能规定的白色及灰色材质，保留系统控件和无障碍语义。Windows 同步设置侧栏、提醒气泡、详情和悬浮关闭的层级与深浅配色；更新操作仍可换行。Bark 密钥显示按钮采用低强调样式。详情外链、固定和 Bark 聚焦测试 23 项通过；完整检查与本机候选构建安装正在进行。Windows 原生设备与 UI 验收尚未运行。

续接完成本机检查：`./governance check all` 退出 0，macOS AppKit 192 项通过，Windows 触觉模板生成测试及应用、安装器、原生测试项目跨编译通过。候选 candidate-20261114-234205 基于 dc7e9a5 和未提交源码，144 项源码快照均与工作区一致，快照 SHA256 为 cf3d0237d78117a2aed232306e8ba1e6ae6f97735fc81319f800b2001d2d8e6c；DMG SHA256 为 436753d001dacf63200a897b335d2bcd61cce2d02e48f00be2f5c989738c4814。签名、隔离启动退出和 DMG 校验通过；可恢复安装器安装后，安装二进制与候选 SHA256 一致，进程 66713 为 ready、has_quota=true、floating_visible=true。实机打开提醒和关于页面，确认深色侧栏、紧凑按钮、主要/次级按钮和文字链接可见，页面切换正常；气泡预览因详情面板打开而未触发，尚未完成最终候选气泡交互实测。Windows 原生 UI、动画与设备验收仍未执行；未提交、推送或发布。构建脚本初次直接执行因无可执行权限失败，改用 bash 后成功；安装器首次误传候选目录而非 app 路径失败，修正后安装成功。

补充实机验证：关闭额度详情后再次触发预览，示例气泡实际显示主次按钮，点击“知道了”成功关闭。初次预览受详情面板打开影响的记录保留。Windows 原生设备验收仍待进行。

### 2026-11-15 拟物按钮测试版发布准备

用户授权推送并发布测试版。以 codex/prerelease/beta 的 dc7e9a5 为基线，先提交按钮改造和测试，通过功能 PR 与准确提交的双平台 CI 后再按 Release Please 生成版本。既有 macOS 实机结果对应未提交工作区快照，Windows 用户设备尚未运行本次代码；两端物理设备证据与 CI 分开记录。禁止覆盖已发布资产。

### 2026-11-16 Windows 提醒矩阵控件显示

基于 beta.7（2abd377）在 codex/fix/reminder-controls 调整 Windows 提醒页：列全选及阈值增删按钮改为紧凑尺寸，输入框与单位和操作按钮垂直对齐；保留原有操作、无障碍名称、主题及键盘焦点。项目进度工具和 .project-board/board.md 在本环境不可用。governance doctor 通过；构建首次尝试因本机默认仅有 .NET 8/9、项目需要 .NET 10 失败。尚未完成原生 UI 截图验收、CI、候选打包或发布；下一步安装独立 .NET 10 SDK 后运行 Windows 测试及检查不同窗口宽度。

用户授权本地安装用于实机测试。独立安装的 .NET SDK 10.0.404 经微软发布元数据 SHA-512 校验；Windows 应用构建零错误，Core 套件通过。Windows 原生套件首轮运行经过提醒矩阵和设置截图，最终在 Quit 子进程浮窗鼠标命中断言失败；复跑在浮窗拖动断言失败，均保留为未通过的实机自动化结果。检查原生测试生成的浅色提醒页截图，紧凑按钮和阈值输入对齐。

官方 beta.7 更新包 SHA-256 6a6089a8f52a86021604f00af7783f0b055e617eb62c194366cb421c20162312 及包清单逐文件核验通过；官方 Codex 运行时下载超时，故以该官方包为基础仅替换本地重建的 QuotaBar.dll，生成带明确 construction 说明的 local-development-candidate。候选 ZIP SHA-256 dd93ee3ec42dbbdaa4f443b46a0d8a11399109293feba4f1436fb12fc6d96086，包内容、来源、PE 和 ZIP 检查通过。事务安装器 install 退出 0，备份 backup-11e4dd9f-b62b-46f0-9679-95013c636434；安装后 791 项文件摘要与候选一致，preferences、notification-policy、update-channel 摘要未变。实际进程 PID 6464、phase=Ready、has_quota=True、floating_visible=True。当前为本机候选，待用户对实际提醒页测试；未提交、推送、公开发布，未完成全部原生 UI 回归。

### 2026-11-16 Windows 按钮手形光标

用户要求应用按钮悬停时使用手形指针。核对 Windows 应用的 Button 创建均经 Ui.Button，统一将其光标改为 Cursors.Hand；原有详情按钮手形、浮窗拖动 SizeAll 和调整大小 SizeNS 保持。基于上一轮同一分支及未提交的提醒页改动继续，未修改 macOS。治理 doctor、Windows Release 构建（0 错误）、共享按钮的手形光标及应用设置样式后点击行为聚焦检查、候选包完整性检查通过；上一轮完整 Windows 原生套件的浮窗鼠标命中/拖动失败记录仍有效，本轮未重跑完整套件。

沿用用户本机测试授权，将基于已核验官方 beta.7 包并替换本地构建 QuotaBar.dll 的开发候选安装到本机；候选 ZIP SHA-256 a5e9fe26aeed7beae24be96e66512d02f843c599b1fac131e78ab15cba77842c。事务安装成功，旧包备份 backup-dc0d6d23-11fc-4502-809b-d0bdbf7cd703；安装后 791 项文件摘要匹配，preferences、notification-policy、update-channel 摘要未变；PID 37384，Ready，has_quota=True，floating_visible=True。尚未完成人工逐页悬停验收或双平台 CI；未提交、推送或发布。

### 2026-11-16 macOS 按钮手形光标

用户要求同步 macOS。SettingsAccentButton 统一注册 pointingHand 光标区域，覆盖设置、消息、提醒气泡及相关操作；悬浮按钮关闭区由 arrow 改为 pointingHand，悬浮主体 openHand/closedHand 拖动和详情面板 resizeUpDown 保持。既有详情链接已设 pointingHand；系统复选框及系统标题栏沿用原生行为。Windows 工作区执行治理 doctor、.governance/project/check-fast 和 diff 检查通过；本机无 macOS/AppKit 或 Swift 工具链，尚未编译、执行 AppKit 测试、实机验证或安装 macOS 候选。需要在 macOS 原生设备验证光标切换和拖动；尚未提交、推送或发布。进度跟踪工具及看板文件仍不可用。

### 2026-11-16 草稿同步准备

用户授权将本次提醒页紧凑布局和双端按钮手形光标提交远端草稿，目标基线为 beta.7 2abd377。同步前治理 doctor、快速检查、Core 测试、Windows 触觉按钮便携测试以及 Windows 应用和安装器构建通过；Windows 原生套件在退出清理子进程的全透明浮窗命中区断言失败，外层退出清理断言随之失败，故本机完整检查未通过，按草稿同步记录并等待 CI。macOS 编译、AppKit 测试与实机验收待有 macOS 设备执行。此前本地 Windows 候选来源为带未提交工作区的 beta.7 源码快照，不等同于草稿提交的精确构建。项目进度工具和看板不可用。

### 2026-11-16 Windows Actions 候选实机验收

按用户要求验收 GitHub Actions 运行 43802030965 的 quotabar-windows-candidate，来源提交 47c4637f2f63968086316a64f221be77d6dcccb3；该运行的 Windows 和 macOS CI 作业均成功，不能代替物理设备结果。Actions 制品 ZIP SHA-256 e224f596ee7487d9d8651055e4fab5ed4e9b54a9aa722f5904ff460e469b52bc 与 GitHub 记录一致，内层候选 ZIP SHA-256 bfac5ecafce85ddeb2d0d6df4cde576bddb536ddb7e3dce04daf95380833da84；128 项源码按 Git 提交字节核对一致，包完整性、PE、运行时和 ZIP 验证通过。初次按 Windows 工作区文件直接核验因 CRLF 换行差异失败，改用提交对象原始字节后通过，保留这一记录。

Windows 11 build 26200 上事务安装精确候选成功，旧安装备份 backup-fb88aedb-b9d5-4980-9602-64f403833095；791 项安装文件匹配，安装后 preferences、notification-policy、update-channel 摘要与安装前一致。进程 PID 25348 处于 Ready、has_quota=True、floating_visible=True。实际设置页确认紧凑按钮和阈值布局，额度偏低及 Bank 添加按钮均打开空白输入；低额度输入 Escape 取消，Bank 空输入失焦后取消，原有 Bank 72/24 小时保留。点击气泡列全选时，界面显示“提醒设置读取或保存失败。句柄无效。”，勾选仍保持，策略文件摘要与安装前一致；此前页面还显示“无法保存提醒状态，本次未发提醒”。因此提醒设置保存相关验收未通过，不推断故障根因或是否由本次改动引入。未发送真实通知，未实机验证手形光标及全部窗口宽度；CI 通过不能覆盖上述本机失败。当前安装保留该 Actions 开发候选，后续应调查本机无效句柄并重验设置保存。进度工具和看板不可用。

### 2026-11-16 Windows 提醒状态无效句柄修复与实机验证

用户要求排查并实机验证。Windows 11 build 26200 的真实 QuotaBar 数据目录使用独立测试文件复现：File.Move 覆盖和无目标重命名均返回 0x80070006，File.Replace 返回 0x80070497；File.Copy 可用。原通知策略、体验状态、额度告警和 Bark 回执保存均使用 File.Move，因此本机不能保存提醒策略及提醒状态。定位为该设备文件系统操作行为与应用缺少兼容路径的组合；未归因到具体驱动或系统组件。测试文件均独立创建并清理。

新增共享 ReminderFileCommit，仅 ERROR_INVALID_HANDLE 时采用备份后复制；写入失败恢复原文件，恢复失败保留备份并阻止后续覆盖，已有备份时检查当前内容有效性。通知策略、体验、告警及 Bark 去重回执使用此路径，正常情况下保留原有重命名语义。注入错误回归覆盖策略及阈值重载、非目标错误、写入中断回滚、恢复失败后跨重启保护、体验与告警状态及 Bark 去重/失败保护。真实数据目录的独立文件验证四类存储保存、重载及 Bark 去重通过；完整 Core 套件、Windows 原生 UI 套件（包括此前失败的透明浮窗和退出流程）通过。

以已核验 Actions 43802030965 候选为基础，仅替换本地重建的应用和 setup QuotaBar.Core.dll，构造 local-development-candidate，sourceCommit 47c4637、workingTreeDirty=true，ZIP SHA-256 1693c696fd47b287d169fe2a566498305d942a6f166cbcdebd5e183616865864；来源快照、791 项文件、PE 和 ZIP 校验通过。安装前在 .dist/reminder-persistence-fix/pretest-data 保存并核对现有偏好与状态文件，事务安装备份 backup-d0f0c24b-3ee2-4af1-8db4-ae3fff4b4365。安装后 PID 43244，Ready、has_quota=True、floating_visible=True。

实机设置页气泡列全选切换成功，取消后重启仍保持取消，再恢复全选并再次重启保持；新增 10% 阈值成功并删除。测试导致隐藏 lowRemainingThreshold 标量由40变10，已通过 UI 添加40再删除恢复至40；最终规则、渠道、阈值、暂停及 Bank 72/24 渠道与测试前语义一致。preferences、update-channel、Bark 回执摘要未变，页面未再显示无效句柄或提醒状态保存失败。未发送真实通知，未对有配置的手机通道进行端到端推送；未在 macOS 或 CI 运行此工作区改动。修复与验收记录尚未提交或推送，安装为本机开发候选。

### 2026-11-16 提醒修复草稿同步准备

用户授权推送本工作区全部改动，继续使用现有草稿 PR #84 和 codex/fix/reminder-controls。推送前再次执行 QUOTABAR_DRAFT_SYNC=1 governance check sync：快速检查、Core 与提醒存储回归、Windows 应用及安装器构建、原生 UI 套件（含透明浮窗与退出）通过。已安装的本地候选仍为 47c4637 加未提交源码快照，实机验证不冒充精确提交构建；完整手机推送及 macOS 实机仍待验证。项目进度工具和看板文件不可用，现有路线图记录继续保留。

### 2026-11-16 PR #84 本地整合与测试版准备

用户授权将 PR #84 整合并推送内测版。已在独立工作区的 `codex/fix/integrate-reminder-controls` 将 beta.7 基线快进至 47c4637f2f63968086316a64f221be77d6dcccb3；原工作区未提交的 beta.7 发布记录予以保留。GitHub Actions 43802030965（push）及 43802061622（PR）的 macOS、Windows CI 和治理均通过；本机 `./governance check all` 退出 0，macOS Swift 192 项通过，Windows 应用、安装器及原生测试项目跨编译通过。本机并非 Windows 原生测试环境。

macOS 基于干净提交 47c4637 构建开发候选，DMG SHA-256 `5dad6f88448b6372a4964d258e761c8e8b8b66eeedae61f9e7580fb34dd02592`；签名、DMG 校验、隔离启动与退出通过。候选已通过可恢复安装器安装，签名及已安装可执行文件与候选一致，设置窗口可打开；尚未验证实际悬停光标和完整交互。用户确认 Windows 前候选 `a5e9fe26aeed7beae24be96e66512d02f843c599b1fac131e78ab15cba77842c` 的提醒页布局和悬停正常；该候选来自 beta.7 加未提交工作区，不是精确提交 47c4637，Windows 原生测试此前发生透明浮窗命中区失败，未将其标记通过。PR 构建候选来源为 GitHub 合成合并提交 d11b0e2b46f116dcce846a28a03715d5ea706058，ZIP SHA-256 `d235ab0fa2ed7ae39e331a3a5c6938cda715e3a901ffb45371fb9b41f6f10c4b`；不能直接称为精确提交候选。push CI 的精确提交候选正在下载核验。PR 仍为草稿，未合并远端、未生成新版本或发布。下一步完成精确提交两端设备验收，记录同一源码提交及两候选摘要，再按 Release Please 和精确标签双平台 CI 流程发布 beta。

补充：GitHub PR 合成合并提交 d11b0e2 与 47c4637 的 Git 文件树一致。push CI 43802030965 产物的来源记录为干净的 47c4637，Windows 候选 ZIP SHA-256 `bfac5ecafce85ddeb2d0d6df4cde576bddb536ddb7e3dce04daf95380833da84`，已完整下载，清单摘要及 ZIP 完整性验证通过；尚未在 Windows 设备安装验收。macOS 已安装候选二进制 SHA-256 `f758ee06b1b8f17260a47984278b9fa2f7e49b40c825db1410f2605b094739e1` 与构建结果一致，设置窗口已打开；实际鼠标悬停及拖动待用户确认。

### 2026-11-16 PR #84 最新提交发布准备

用户再次授权合并并发布测试版，PR 最新提交为 50837446e3fcb274d8c55aba99ef0479b203249f，已在本地快进；原未提交的项目记录经 stash 后完整恢复。用户确认 Windows 已验收精确提交 5083744 的候选，候选 SHA-256 待用户提供；PR 原记录中 1693c696 包为提交前工作区快照，保留原有区分。用户报告不自动等同于测试日志或包摘要，不能据此虚构包散列或原生测试细节。

macOS 从干净的 5083744 构建候选，DMG SHA-256 `0ed8f03528c4c790e9d5acad95fe3b971698a01eb30976bb498a83ad13b767e4`；隔离启动退出、DMG 校验和严格签名验证通过。安装器完成可恢复安装，已安装二进制 SHA-256 `44be00d6bd11909c5522ac5b4de62367c1228166466f24b90e663b930b328574` 与候选一致，进程运行，设置提醒页可打开；鼠标手形与拖动尚未实测。`./governance check all` 对该提交退出 0，Swift 192 项及跨平台核心和 Windows 交叉编译通过。GitHub 双平台 CI 正在运行；未合并、未发布。下一步获得 Windows 精确候选摘要并记录设备结果，等待最新 PR CI，通过后合并，使用 Release Please 与准确标签 CI 发布 beta。

最新提交 5083744 的 GitHub push CI 43822552849 和 PR CI 43822558870 的 macOS、Windows 全部通过；治理运行 43822552636、43822558838 均通过。已在草稿 PR 中记录 macOS 候选摘要、设备结果及用户报告的 Windows 精确提交验收；Windows 候选 SHA-256 仍待用户提供，不能将前一个提交前工作区候选的摘要冒充为新候选。仍未合并或发布。

用户提供 Windows 精确提交 5083744 的实机验收候选 SHA-256 `6b7b1bbfc664e1bbcdb0304e4ad3b904736597bdac7ecb2807bcbed932362171`，已按用户报告与 macOS 同提交候选、实际设备结果一并记录于草稿 PR #84。用户报告的 Windows 验收细节未额外推断；macOS 指针和拖动、Windows 手机推送端到端仍未验收。

PR #84 已以 squash 合并到 beta 分支，合并提交 `afd8eccb52d7a029e18432f864b6a4c7551e01e5` 与已验收的 5083744 文件树完全一致。Release Please 生成版本 PR #85，准确 head `a2bab2e3f48386eacd19727b61ce57d7b6dde079`；核对版本、manifest 均为 1.7.0-beta.8，变更日志包含本次修复。机器人 PR 自动检查显示 action_required 且无作业，按既有流程手动对该版本 PR 分支触发完整 CI 43824672003 与治理 43824661786；等待结果，未合并版本 PR 或发布。

版本 PR 85 的手动 CI 43824672003 与治理 43824661786 在准确 head a2bab2e 双平台通过；GitHub 未将 workflow_dispatch 的检查关联到 PR，直接合并被分支策略拒绝。未使用 admin 或绕过策略。按项目既有做法关闭并重新打开同一 PR，前后 head a2bab2e 与 base afd8ecc 不变，触发 PR 事件 CI 43826115892 和治理 43826115789；旧自动机器人运行未执行作业，当前显示失败，保留记录，等待新的必需检查。

版本 PR #85 的 PR 事件 CI 43826115892（macOS 与 Windows）及治理 43826115789 全部通过；以精确 head a2bab2e squash 合并为 `c164acb057f98ad3acca851c1a99818d0d640c30`。首次合并请求因 GitHub API EOF 返回失败，经核实 PR 仍开放后重试成功。Release Please 工作流 43827796396 正在生成 beta.8 草稿和标签；准确标签双平台 CI 与发布尚未完成。

准确标签 `v1.7.0-beta.8` 指向 c164acb。准确提交 CI 43827796481 首次运行 macOS 通过，Windows 在 native in-app update 测试中已通过 beta-happy，但后续卸载清理的目录移动返回 IOException「Access ... is denied」并失败，根因未确认；此前版本 PR 的两次双平台 CI 已通过，不替代准确标签检查。已启动该准确提交完整 CI 的第 2 次尝试，保留失败证据并等待双平台结果；治理 43827796342 通过，资产尚未发布。

准确标签 CI 43827796481 第二次完整运行在 c164acb 上 macOS 和 Windows 均通过；首次 Windows 卸载 Access denied 失败保留，原因未确认。确认 beta.8 发行页为预发布草稿、无现有资产后，启动 Windows 平台发布作业 43831383094；macOS 待 Windows 发布结束后再启动，避免并发修改发行说明。

Windows 发布作业 43831383094 通过，beta.8 预发布页 Windows 为 available；ZIP 官方 SHA-256 `408095d5b4d4ef90307c5947efb79e47663efeae57af61ebfa95f27d9654b2f2`，macOS 仍 pending。已启动 macOS 发布作业 43831896732；两端资产和更新源尚待最终复核。

beta.8 发布完成：准确标签 v1.7.0-beta.8 指向 `c164acb057f98ad3acca851c1a99818d0d640c30`。准确标签 CI 43827796481 第 2 次运行 macOS 与 Windows 均通过；第 1 次 Windows 在 beta-happy 后卸载目录移动时访问被拒绝，原因未确认，保留失败记录。Windows 平台发布 43831383094 和 macOS 平台发布 43831896732 均成功，发行页为公开 prerelease，两端 available。Windows ZIP 官方 SHA-256 `408095d5b4d4ef90307c5947efb79e47663efeae57af61ebfa95f27d9654b2f2`，macOS DMG 官方 SHA-256 `4211150f4a95468b0deb02ee9ff30d4abca335ff640f7476e4f1758d0a288481`；两端公网校验单和来源文件下载后摘要与发行 API 一致，来源提交均为准确标签提交；两端下载地址重试后首字节 Range 返回 206。未重新完整下载 Windows ZIP 或 macOS DMG。更新源作业 43833590487 通过，公网 beta 两端均为 1.7.0-beta.8，stable 两端及 GitHub latest 保持 1.6.0。Windows 实机精确候选验收和摘要由用户提供；macOS 设备安装并打开设置页，光标/拖动及 Windows 手机通道端到端仍未验收。发布版本资产未在本机实际安装测试。

### 2026-11-16 v1.7.0 正式版推广准备

用户明确授权将 v1.7.0-beta.8 的双平台功能发布为 1.7.0 正式版。main 当前 626b600、产品版本 1.6.0，beta.8 的准确标签为 c164acb；main 独有提交为早期 beta 功能的 squash 合并，后续 beta 包含追加修复。计划基于最新 main 创建功能分支，将 beta.8 产品源码与测试快照推广到 main，保留 main 的版本文件与正式变更日志以便由 Release Please PR #70 生成版本；保留本地既有未提交进度。功能 PR 记录 5083744 双设备候选 SHA 和实际验收范围，功能与版本 PR 均等待双平台 CI、治理；仅以准确正式标签通过 CI 后发布双平台。既有 macOS 光标拖动、Windows 手机推送实机未验收，以及 beta.8 首次标签 Windows CI 清理失败、第二次通过，均如实记录。

正式版推广分支基于 main 626b600 构建：暂存快照除正式版本源、正式 CHANGELOG 和追加进度外，所有文件与 beta.8 c164acb 一致；版本仍为 1.6.0，预留 Release Please 生成 1.7.0。独立审查确认 main 的 beta.1 发布记录保留，发现 README 双语页面尚指向 1.6.0，且旧版实际 macOS 安装位置为用户 Applications；正式资产发布后需更新下载入口与全局安装说明。本机全量治理检查进行中，尚未推送或发布。

推广快照本机 `./governance check all` 退出 0：macOS Swift 测试及安装夹具、跨平台核心检查和 Windows 应用、安装器、原生测试项目交叉编译通过；更新进度后的 `.governance/project/check-fast` 亦通过。独立审查未发现快照遗漏，README 固定下载版本和安装路径问题安排在正式资产发布后修正。尚未提交或推送。

推广源码已本地提交 e49cfdc，完整检查通过；两次常规 Git 推送在本机钩子成功后遇 GitHub TLS 中断。通过 GitHub API 创建远端提交 d97ecd4052f2fffd8ffca7d4b8b8252f32be8e9f，其 Git tree `713f0a979adaf925fa9a945c047c4fb03ba4ae87` 与本地 e49cfdc 精确一致、父提交为 main 626b600。PR #86 已创建，记录同一来源的两端候选摘要、实测边界和首次 beta 标签 CI 失败；双平台 CI 与治理正在执行。下一步等 PR 检查通过后合并，再核查 Release Please 的 1.7.0 版本 PR。

推广 PR #86 已以 d97ecd4 的准确 head 合并为 main 提交 `2b037c70cc4c1b32d43dd189497bac1f34ee42b1`；PR CI 43867959961、push CI 43867915237 双平台及对应治理均通过。Release Please 更新正式版 PR #70，head `28b71de810d51da3cf435b324935554a47e201b4`，manifest 与 version.txt 为 1.7.0，CHANGELOG 含既有统一消息及 beta.8 推广。机器人自动 PR 检查未启动；按项目既有流程重开同一 PR，触发准确 head 的 PR CI 43870192055 和治理 43870192071，等待结果。正式标签及资产尚未生成。

正式版 Release Please PR #70 的准确 head `28b71de810d51da3cf435b324935554a47e201b4` 经 PR 事件 CI 43870192055（macOS、Windows）和治理 43870192071 全部通过；已 squash 合并为 main 提交 `34fb313b9c948f482f1d8dc66304b0fac7801371`。Release Please 作业 43872427776、该准确提交 CI 43872427718 及治理 43872428125 正在运行；需核验正式 tag 指向该提交，等待双平台 CI 成功后分平台发布。旧机器人 PR 检查未执行作业并在重开后显示失败，保留历史；未绕过合并保护。

v1.7.0 标签确认指向 `34fb313b9c948f482f1d8dc66304b0fac7801371`；准确提交 CI 43872427718 与治理 43872428125 全部通过，Release Please 创建无资产正式草稿。初次 Windows 工作流请求遇 GitHub 网络 EOF，核实没有作业启动后以标准 API 重试成功，Windows 平台发布作业 43875514523 正在执行；macOS 待其完成后顺序发布。

Windows 正式发布作业 43875514523 通过，v1.7.0 公开正式发行页标记 Windows available、macOS pending；Windows ZIP 官方 SHA-256 `fb6210c2d23549b7573471e118cb0ce7f6f24838315312282fea470da109a78b`。macOS 首次调度因 GitHub EOF 失败，经核实未创建作业后重试成功，发布作业 43876178875 正在运行。两端资产、更新源和 README 最终复核尚未完成。

v1.7.0 正式发布：标签精确指向 `34fb313b9c948f482f1d8dc66304b0fac7801371`；正式标签 CI 43872427718 双平台及治理 43872428125 通过。Windows 发布作业 43875514523、macOS 发布作业 43876178875 均通过，发行页两平台 available、非草稿且非 prerelease。Windows ZIP 发行 API SHA-256 `fb6210c2d23549b7573471e118cb0ce7f6f24838315312282fea470da109a78b`；macOS DMG 为 `6e5220729ec1533831b8485062eaf36a0527cde4c051443f8c0cff4d08769f44`。发布后的更新源工作流 43876929944 成功；本机直连 GitHub Pages 与发行资产时 TLS 断连/超时，尚未核对公网更新 JSON、下载校验单或完整安装包，不能将工作流成功表述为本机公开下载验证。macOS 光标与拖动、Windows 手机推送端到端及正式发布包实装仍未验收；此前 beta.8 准确标签首次 Windows CI 卸载访问被拒绝、复跑通过且原因未确认，保留历史。双语 README 的 1.7.0 下载入口和安装位置说明正在更新。

正式发布后的双语 README 已更新为 1.7.0 发行页和准确平台包名，说明 1.7.0 包含可选内测通道，并将应用内更新要求改为各平台标准安装位置；链接名称与发行 API 的已发布资产一致。该文档变更基于正式标签提交，本机 `./governance check all` 通过；尚待提交并通过 PR 同步到 main。
