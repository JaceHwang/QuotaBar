#!/usr/bin/env bash
set -euo pipefail
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
package_root="$repo_root/native"
runtime="${CUS_RUNTIME_BINARY:-$(command -v codex)}"
if [[ -n "${CUS_RELEASE_TAG:-}" ]]; then
  [[ "$CUS_RELEASE_TAG" == "v$(cat "$repo_root/version.txt")" ]]
  [[ "$(git -C "$repo_root" rev-parse HEAD)" == "$(git -C "$repo_root" rev-parse "$CUS_RELEASE_TAG^{commit}")" ]]
  [[ -z "$(git -C "$repo_root" status --porcelain --untracked-files=no)" ]]
fi
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
source "$repo_root/scripts/select-signing-identity.sh"
output="$repo_root/.dist/standalone-macos"
mkdir -p "$output"
stage="$(mktemp -d "$output/build.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
app="$stage/QuotaBar.app"
version="$(cat "$repo_root/version.txt")"
runtime_version="$("$runtime" --version)"
[[ "$runtime_version" == 'codex-cli 0.144.1' ]] || { echo 'Expected validated codex-cli 0.144.1' >&2; exit 65; }
[[ "$(uname -m)" == arm64 ]] || { echo 'Apple Silicon required' >&2; exit 65; }
bash "$repo_root/scripts/build-rust-ffi.sh" release
xcrun swift test --package-path "$package_root"
xcrun swift build -c release --arch arm64 --package-path "$package_root" -Xlinker -dead_strip
bin="$(xcrun swift build -c release --arch arm64 --show-bin-path --package-path "$package_root")"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Helpers" "$app/Contents/Resources"
install -m 755 "$bin/CodexQuota" "$app/Contents/MacOS/CodexQuota"
install -m 755 "$bin/QuotaBarUpdater" "$app/Contents/Helpers/QuotaBarUpdater"
strip "$app/Contents/MacOS/CodexQuota" "$app/Contents/Helpers/QuotaBarUpdater"
install -m 755 "$runtime" "$app/Contents/Helpers/codex"
ditto "$bin/CodexQuota_CodexQuota.bundle" "$app/Contents/Resources/CodexQuota_CodexQuota.bundle"
install -m 644 "$package_root/Sources/CodexQuota/Resources/AppIcon.icns" "$app/Contents/Resources/AppIcon.icns"
curl --fail --location --silent --show-error https://raw.githubusercontent.com/openai/codex/rust-v0.144.1/LICENSE -o "$app/Contents/Resources/CODEX-LICENSE"
curl --fail --location --silent --show-error https://raw.githubusercontent.com/openai/codex/rust-v0.144.1/NOTICE -o "$app/Contents/Resources/CODEX-NOTICE"
python3 - "$app" "$version" "$runtime_version" "$repo_root" <<'PY'
import hashlib,json,pathlib,plistlib,re,subprocess,sys
app=pathlib.Path(sys.argv[1])
match=re.fullmatch(r'(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-beta\.([1-9][0-9]*))?',sys.argv[2])
if not match or any(int(n)>65534 for n in match.groups()[:3]) or (match.group(4) and int(match.group(4))>2147483647):
 raise ValueError('Invalid product version')
numeric='.'.join(match.groups()[:3])
with (app/'Contents/Info.plist').open('wb') as f:
 plistlib.dump({'CFBundleIdentifier':'com.jace.codex-quota','CFBundleName':'QuotaBar','CFBundleDisplayName':'QuotaBar','CFBundleIconFile':'AppIcon','CFBundleExecutable':'CodexQuota','CFBundlePackageType':'APPL','CFBundleShortVersionString':numeric,'CUSFullVersion':sys.argv[2],'CFBundleVersion':'1','LSMinimumSystemVersion':'14.0','LSUIElement':True,'CUSStandalone':True,'CUSInstallLocation':'/Applications/QuotaBar.app'},f)
import os
release_tag=os.environ.get('CUS_RELEASE_TAG')
provenance={'kind':'release' if release_tag else 'local-development-candidate','sourceCommit':subprocess.check_output(['git','-C',sys.argv[4],'rev-parse','HEAD'],text=True).strip(),'workingTreeDirty':bool(subprocess.check_output(['git','-C',sys.argv[4],'status','--porcelain','--untracked-files=no'],text=True).strip()),'version':sys.argv[2],'runtimeVersion':sys.argv[3],'runtimeSource':'https://github.com/openai/codex/releases/tag/rust-v0.144.1','runtimeUnsignedSha256':hashlib.sha256((app/'Contents/Helpers/codex').read_bytes()).hexdigest(),'releaseTag':release_tag}
repo=pathlib.Path(sys.argv[4])
paths=[repo/'version.txt',repo/'native/Package.swift',repo/'scripts/build-macos-standalone.sh',repo/'scripts/build-rust-ffi.sh',repo/'scripts/install-macos-standalone.py',repo/'scripts/test-macos-standalone-startup.py']
for folder in ['Sources','Tests']:
 paths.extend((repo/'native'/folder).rglob('*'))
for p in (repo/'rust').rglob('*'):
 if p.is_file() and p.name != '.DS_Store' and 'target' not in p.relative_to(repo/'rust').parts:
  paths.append(p)
source_hashes={str(p.relative_to(repo)):hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(paths) if p.is_file() and p.name != '.DS_Store'}
source_snapshot=json.dumps(source_hashes,sort_keys=True,indent=2)+'\n'
(app/'Contents/Resources/SOURCE-SNAPSHOT.json').write_text(source_snapshot)
provenance['sourceSnapshotSha256']=hashlib.sha256(source_snapshot.encode()).hexdigest()
(app/'Contents/Resources/PROVENANCE.json').write_text(json.dumps(provenance,indent=2)+'\n')
PY
identity="$(select_signing_identity)"
codesign --force --sign "$identity" "$app/Contents/Helpers/codex"
codesign --force --sign "$identity" "$app/Contents/Helpers/QuotaBarUpdater"
python3 - "$app" <<'PY'
import hashlib,json,pathlib,sys
app=pathlib.Path(sys.argv[1]);path=app/'Contents/Resources/PROVENANCE.json';info=json.loads(path.read_text())
info['updateProtocol']=1
info['updaterSignedSha256']=hashlib.sha256((app/'Contents/Helpers/QuotaBarUpdater').read_bytes()).hexdigest()
info['runtimeSignedSha256']=hashlib.sha256((app/'Contents/Helpers/codex').read_bytes()).hexdigest()
info['applicationUnsignedSha256']=hashlib.sha256((app/'Contents/MacOS/CodexQuota').read_bytes()).hexdigest()
path.write_text(json.dumps(info,indent=2)+'\n')
PY
codesign --force --sign "$identity" "$app"
codesign --verify --deep --strict "$app"
candidate="$output/candidate-$(date +%Y%m%d-%H%M%S)"
mkdir "$candidate"
ditto "$app" "$candidate/QuotaBar.app"
python3 - "$candidate" <<'PY'
import hashlib,json,pathlib,sys
root=pathlib.Path(sys.argv[1]);app=root/'QuotaBar.app';info=json.loads((app/'Contents/Resources/PROVENANCE.json').read_text())
info['applicationSignedSha256']=hashlib.sha256((app/'Contents/MacOS/CodexQuota').read_bytes()).hexdigest()
(root/'PROVENANCE.json').write_text(json.dumps(info,indent=2)+'\n')
PY
ln -s /Applications "$stage/Applications"
python3 "$repo_root/scripts/test-macos-standalone-startup.py" "$candidate/QuotaBar.app" --build-root "$package_root/.build"
python3 - "$candidate/PROVENANCE.json" <<'PY'
import json,pathlib,sys
path=pathlib.Path(sys.argv[1]);info=json.loads(path.read_text())
info['nativeMacOSStartupExit']=True
path.write_text(json.dumps(info,indent=2)+'\n')
PY
hdiutil create -quiet -volname 'QuotaBar' -srcfolder "$stage" -format UDZO "$candidate/Codex-Quota-macos-arm64.dmg"
hdiutil verify "$candidate/Codex-Quota-macos-arm64.dmg"
shasum -a 256 "$candidate/Codex-Quota-macos-arm64.dmg" > "$candidate/SHA256SUMS.txt"
printf 'Standalone candidate: %s\n' "$candidate"
