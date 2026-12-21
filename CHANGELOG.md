# Changelog

## [2.0.0](https://github.com/JaceHwang/QuotaBar/compare/v1.7.0...v2.0.0) (2026-12-21)


### ⚠ BREAKING CHANGES

* Windows switches to Rust/Win32 and macOS quota logic uses the shared Rust core.

### Features

* **core:** implement Rust model, policy, and store crates (phase 2) ([#98](https://github.com/JaceHwang/QuotaBar/issues/98)) ([63d7c47](https://github.com/JaceHwang/QuotaBar/commit/63d7c47ff9e247f5493f86ec0b319a9183b523c3))
* promote v2.0.0-beta.3 Rust rebuild to stable release ([fc8f55a](https://github.com/JaceHwang/QuotaBar/commit/fc8f55a663291e3ce33bb6079fc4d8db803290df))
* **runtime:** implement Rust runtime, C-ABI FFI, and macOS core cutover ([#99](https://github.com/JaceHwang/QuotaBar/issues/99)) ([b5adc73](https://github.com/JaceHwang/QuotaBar/commit/b5adc73f03ed57ad77990a2baf9e22e9b261ff12))
* **settings:** enable official website link on macOS and Windows ([#89](https://github.com/JaceHwang/QuotaBar/issues/89)) ([de41c68](https://github.com/JaceHwang/QuotaBar/commit/de41c6835db5e448845d5d3da8aeecf6e2be548c))
* **updater:** replace Windows setup helper with native Rust binary ([#97](https://github.com/JaceHwang/QuotaBar/issues/97)) ([0adfe04](https://github.com/JaceHwang/QuotaBar/commit/0adfe049da37bda96f91f5bae384b1732b82d7c0))
* **win:** rewrite Windows app in native Rust/Win32 and retire .NET ([#100](https://github.com/JaceHwang/QuotaBar/issues/100)) ([96c08da](https://github.com/JaceHwang/QuotaBar/commit/96c08da67ee2a615d52be8aececa11b5823790b2))


### Bug Fixes

* add v1.7.0 Windows upgrade stub and decouple runtime version check ([#110](https://github.com/JaceHwang/QuotaBar/issues/110)) ([866e5e9](https://github.com/JaceHwang/QuotaBar/commit/866e5e9213b9a9134e6d3815937158cedabb52b7))
* recover runtime sessions and repair desktop quota UI ([#111](https://github.com/JaceHwang/QuotaBar/issues/111)) ([93401d9](https://github.com/JaceHwang/QuotaBar/commit/93401d99a6c7599a1282164ff2b5f4a237ecfb71))
* **ui:** polish floating bar close button and detail hand cursors ([#106](https://github.com/JaceHwang/QuotaBar/issues/106)) ([7212839](https://github.com/JaceHwang/QuotaBar/commit/721283943b17dc53ebcc4e207ddfee845ea6c65d))
* **win:** align Win32 visual UI with WPF and macOS design ([#103](https://github.com/JaceHwang/QuotaBar/issues/103)) ([e0e1831](https://github.com/JaceHwang/QuotaBar/commit/e0e18317cf472e0205841a23b483d02c1c27fa69))
* **win:** fix HiDPI window sizing, clamp panics, and floating countdown ([#112](https://github.com/JaceHwang/QuotaBar/issues/112)) ([660fc99](https://github.com/JaceHwang/QuotaBar/commit/660fc994ea5f8d07bfed4dbe5e6f51a2c5496fd9))

## [1.7.0](https://github.com/JaceHwang/QuotaBar/compare/v1.6.0...v1.7.0) (2026-11-16)


### Features

* add opt-in beta updates and unified message list ([626b600](https://github.com/JaceHwang/QuotaBar/commit/626b6002bc45ff82e10e56cfdcc3f393bb736eb2))
* promote beta.8 to stable release ([2b037c7](https://github.com/JaceHwang/QuotaBar/commit/2b037c70cc4c1b32d43dd189497bac1f34ee42b1))

## [1.6.0](https://github.com/JaceHwang/QuotaBar/compare/v1.5.0...v1.6.0) (2026-11-02)


### Bug Fixes

* harden updates and Windows settings persistence ([#64](https://github.com/JaceHwang/QuotaBar/issues/64)) ([9744fd4](https://github.com/JaceHwang/QuotaBar/commit/9744fd426079d35a201474caab4b2b398b6b9953))
* **windows:** preserve message history on invalid-handle saves ([#62](https://github.com/JaceHwang/QuotaBar/issues/62)) ([5b1bde3](https://github.com/JaceHwang/QuotaBar/commit/5b1bde349e804eb829b51ddcc223f71753d794d0))


### Documentation

* refresh feature gallery and prepare v1.6.0 release ([#65](https://github.com/JaceHwang/QuotaBar/issues/65)) ([ebb242f](https://github.com/JaceHwang/QuotaBar/commit/ebb242fca3812ebf9b7f2298c444a91d6f5a15f3))

## [1.5.0](https://github.com/JaceHwang/QuotaBar/compare/v1.4.0...v1.5.0) (2026-10-30)


### Features

* add reminder settings, local history and floating controls ([#60](https://github.com/JaceHwang/QuotaBar/issues/60)) ([63e9ae6](https://github.com/JaceHwang/QuotaBar/commit/63e9ae6e088fec974c0b8608c1c90a7e5cf45924))

## [1.4.0](https://github.com/JaceHwang/QuotaBar/compare/v1.3.0...v1.4.0) (2026-10-24)


### Features

* add verified in-app updates with native rollback ([#57](https://github.com/JaceHwang/QuotaBar/issues/57)) ([da12c60](https://github.com/JaceHwang/QuotaBar/commit/da12c6047314d2b97ca3a9cc4648f8f493c1725e))

## [1.3.0](https://github.com/JaceHwang/QuotaBar/compare/v1.2.0...v1.3.0) (2026-10-23)


### Features

* add character reminders, Bark push and unified settings ([e2026e5](https://github.com/JaceHwang/QuotaBar/commit/e2026e59781a36992461bf875000e33f9dc6c237))

## [1.2.0](https://github.com/JaceHwang/QuotaBar/compare/v1.1.0...v1.2.0) (2026-10-22)


### Features

* refine native settings layouts and account actions ([#46](https://github.com/JaceHwang/QuotaBar/issues/46)) ([8f40cb8](https://github.com/JaceHwang/QuotaBar/commit/8f40cb86927e6b3d49596d3f896cf74bc9d46026))

## [1.1.0](https://github.com/JaceHwang/QuotaBar/compare/v1.0.1...v1.1.0) (2026-10-21)


### Features

* add quota moods, recovery alerts and sidebar settings ([#43](https://github.com/JaceHwang/QuotaBar/issues/43)) ([d36fe5f](https://github.com/JaceHwang/QuotaBar/commit/d36fe5f77f1dd3ae72b7564a790fbf83720ac4bb))

## [1.0.1](https://github.com/JaceHwang/codex-usage-sidebar/compare/v1.0.0...v1.0.1) (2026-10-14)


### Bug Fixes

* **macos:** resolve packaged resources and verify real startup ([81564ea](https://github.com/JaceHwang/codex-usage-sidebar/commit/81564eacd552752369d7ea904b58aed2029fea35))

## [1.0.0](https://github.com/JaceHwang/codex-usage-sidebar/compare/v0.7.0...v1.0.0) (2026-10-13)


### Features

* add platform update checks and native reminders ([f7ef206](https://github.com/JaceHwang/codex-usage-sidebar/commit/f7ef206954597a34999638073153453d5f55a4a3))
* add release notes and daily update checks ([f321da6](https://github.com/JaceHwang/codex-usage-sidebar/commit/f321da6238ae28d16e684f3f3ff792f6bca7e90f))
* **macos:** add Tibo X link to detail footer ([#35](https://github.com/JaceHwang/codex-usage-sidebar/issues/35)) ([f9208cf](https://github.com/JaceHwang/codex-usage-sidebar/commit/f9208cfa4e315c89d4974254f9f556e6d959ecfb))

## [0.7.0](https://github.com/JaceHwang/codex-usage-sidebar/compare/v0.6.0...v0.7.0) (2026-10-13)


### Features

* add Windows standalone quota app and recoverable installer ([dbecd09](https://github.com/JaceHwang/codex-usage-sidebar/commit/dbecd098f418e367cfbb00f195ad14f638556688))

## [0.6.0](https://github.com/JaceHwang/codex-usage-sidebar/compare/v0.5.1...v0.6.0) (2026-10-12)


### Features

* **macos:** add QuotaBar floating controls and menu bar modes ([#29](https://github.com/JaceHwang/codex-usage-sidebar/issues/29)) ([55c8461](https://github.com/JaceHwang/codex-usage-sidebar/commit/55c8461592500cb8b3224c7e9f3a73cb9532f2a7))

## [0.5.1](https://github.com/JaceHwang/codex-usage-sidebar/compare/v0.5.0...v0.5.1) (2026-10-11)


### Bug Fixes

* remove legacy plugin dependencies from standalone app ([#26](https://github.com/JaceHwang/codex-usage-sidebar/issues/26)) ([7a40d3d](https://github.com/JaceHwang/codex-usage-sidebar/commit/7a40d3d91097d8eeaec383aa2d6a1a580e323883))

## [0.5.0](https://github.com/JaceHwang/codex-usage-sidebar/compare/v0.4.1...v0.5.0) (2026-10-11)


### Features

* **macos:** add standalone quota menu bar application ([25f0162](https://github.com/JaceHwang/codex-usage-sidebar/commit/25f0162a49e4d5678f4d8cff81e222ece93f1c36))

Historical plugin changelogs remain available in previous Git tags and GitHub releases.
