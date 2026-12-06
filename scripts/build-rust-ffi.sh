#!/usr/bin/env bash
set -euo pipefail
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
profile="${1:-debug}"
if ! command -v cargo >/dev/null 2>&1; then
  if [[ -n "${HOME:-}" ]] && [[ -x "$HOME/.cargo/bin/cargo" ]]; then
    export PATH="$HOME/.cargo/bin:$PATH"
  fi
fi
cd "$repo_root/rust"
case "$profile" in
  release)
    cargo build --locked --release -p quotabar-ffi
    src="$repo_root/rust/target/release/libquotabar_ffi.a"
    ;;
  debug)
    cargo build --locked -p quotabar-ffi
    src="$repo_root/rust/target/debug/libquotabar_ffi.a"
    ;;
  *)
    echo "Unsupported Rust FFI profile: $profile (expected debug or release)" >&2
    exit 64
    ;;
esac
mkdir -p "$repo_root/rust/target/ffi"
cp "$src" "$repo_root/rust/target/ffi/libquotabar_ffi.a"
