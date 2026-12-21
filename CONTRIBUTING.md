# Contributing to QuotaBar

The current product is the standalone macOS and Windows quota app built on a shared Rust core (`rust/crates/`) with thin native desktop frontends (`native/` for macOS Swift 6 / AppKit and `rust/crates/quotabar-win/` for Windows native Win32 UI). Packaging, installation, and validation tooling live in `scripts/`.

Develop on `codex/<type>/<kebab-case>`. Run `./governance doctor` before changes and `./governance check all` (macOS) or `./governance check local` (Windows) before pushing. Use English Conventional Commit headers/PR titles. Do not bypass hooks, weaken checks or overwrite published assets. Release Please owns product versions.

Read [development progress](docs/PROJECT_PROGRESS-standalone-app.md) before every continuation and update it after milestones. Keep README, installation, architecture, troubleshooting, privacy and validation aligned with final behavior. Preserve historical release facts.

Protect owned-process shutdown, isolated login and transaction-safe installation. Add meaningful regression coverage for behavior changes; distinguish unit tests, CI and device evidence. Development requires Rust (`rust/rust-toolchain.toml`, Rust `1.100.1`) and Python; macOS builds additionally require Xcode, Apple Silicon and official `codex-cli 0.144.1`. Menu bar artwork is a transparent vector template; AppIcon.icns and QuotaBar.ico contain the full application artwork.

Never include credentials, account data, private screenshots, build caches or runtime binaries in source commits. Exact-tag app/DMG builds and public-download verification are required for publication; document untested OS/device matrices.
