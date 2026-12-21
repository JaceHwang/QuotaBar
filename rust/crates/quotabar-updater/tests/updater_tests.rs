//! Cross-platform unit and integration tests for `quotabar-updater`.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use quotabar_updater::channel::UpdateChannelStore;
use quotabar_updater::error::{
    HRESULT_ACCESS_DENIED, HRESULT_INVALID_HANDLE, HRESULT_LOCK_VIOLATION,
    HRESULT_SHARING_VIOLATION, UpdaterError, UpdaterResult, WIN32_ERROR_PARTIAL_COPY,
};
use quotabar_updater::file_ops::{
    FileOpsBackend, InstallationFileOperations, InstallationState, OsFileOpsBackend,
};
use quotabar_updater::installer::{InstallHooks, TransactionInstaller, process_identity_matches};
use quotabar_updater::legacy::{LegacyPluginFlag, LegacyState};
use quotabar_updater::package::{
    PackageManifest, collect_files_relative, sha256_bytes, sha256_file, verify_package_dir,
};
use quotabar_updater::pe_identity::parse_managed_assembly_identity;
use quotabar_updater::staging::{
    DownloadedUpdate, extract_archive, require_space, require_update_protocol, verify_package,
    verify_staged,
};
use quotabar_updater::transaction::{
    ChildProcessHandle, ParentProcessHandle, UpdateHandoffReservation, UpdateInstallJob,
    UpdateLocations, UpdateOutcomePhase, UpdateRuntime, UpdateTimings, run_update_transaction,
};
use quotabar_updater::trusted::{TrustedUpdateRelease, UpdateAsset, allowed_download_redirect};
use quotabar_updater::version::{ProductVersion, UtcTimestamp, new_unique_id};
use serde_json::{Value, json};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Result<Self, std::io::Error> {
        let path = std::env::temp_dir().join(format!("{prefix}-{}", new_unique_id()));
        fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn create_candidate(
    root: &Path,
    label: &str,
    version: &str,
    with_dll_version: Option<(u16, u16, u16)>,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let dir = root.join(label);
    fs::create_dir_all(dir.join("runtime"))?;
    fs::create_dir_all(dir.join("setup"))?;
    fs::write(dir.join("QuotaBar.exe"), label)?;
    fs::write(dir.join("runtime").join("codex.exe"), "fixture runtime")?;
    fs::write(
        dir.join("setup").join("QuotaBar.Setup.exe"),
        "fixture setup",
    )?;
    if let Some((maj, min, build)) = with_dll_version {
        fs::write(
            dir.join("QuotaBar.dll"),
            build_synthetic_dotnet_dll("QuotaBar", maj, min, build),
        )?;
        fs::write(
            dir.join("PRODUCT-VERSION.json"),
            serde_json::to_vec(&json!({
                "version": version,
                "numericVersion": format!("{maj}.{min}.{build}")
            }))?,
        )?;
    }
    write_manifest(&dir, version)?;
    Ok(dir)
}

fn write_manifest(dir: &Path, version: &str) -> Result<(), Box<dyn std::error::Error>> {
    let mut rel_files = Vec::new();
    collect_files_relative(dir, dir, &mut rel_files)?;
    let mut files = BTreeMap::new();
    for rel in rel_files {
        if rel != "package.json" {
            files.insert(rel.clone(), sha256_file(&dir.join(&rel))?);
        }
    }
    let manifest = PackageManifest {
        schema: 1,
        product: "QuotaBar".to_owned(),
        platform: "windows-x64".to_owned(),
        version: version.to_owned(),
        runtime_version: "0.144.1".to_owned(),
        files,
    };
    fs::write(dir.join("package.json"), serde_json::to_vec(&manifest)?)?;
    Ok(())
}

fn zip_directory_as_quotabar(
    source_dir: &Path,
    zip_path: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let file = File::create(zip_path)?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut files = Vec::new();
    collect_files_relative(source_dir, source_dir, &mut files)?;
    files.sort();
    for rel in files {
        zip.start_file(format!("QuotaBar/{rel}"), options)?;
        let bytes = fs::read(source_dir.join(&rel))?;
        zip.write_all(&bytes)?;
    }
    zip.finish()?;
    Ok(())
}

/// Constructs a valid minimal PE32+ image containing an ECMA-335 CLI metadata root (`BSJB`),
/// `#~` stream with a single `Assembly` (table 0x20) row, and `#Strings` heap.
fn build_synthetic_dotnet_dll(name: &str, major: u16, minor: u16, build: u16) -> Vec<u8> {
    let mut img = vec![0_u8; 0x1000];
    // DOS header
    img[0..2].copy_from_slice(b"MZ");
    let pe_off: u32 = 0x80;
    img[0x3C..0x40].copy_from_slice(&pe_off.to_le_bytes());

    let p = pe_off as usize;
    img[p..p + 4].copy_from_slice(b"PE\0\0");
    // COFF header (20 bytes)
    let coff = p + 4;
    img[coff + 2..coff + 4].copy_from_slice(&1_u16.to_le_bytes()); // 1 section
    let opt_size: u16 = 240; // PE32+ standard optional header with 16 data directories
    img[coff + 16..coff + 18].copy_from_slice(&opt_size.to_le_bytes());

    // Optional header (PE32+)
    let opt = coff + 20;
    img[opt..opt + 2].copy_from_slice(&0x020B_u16.to_le_bytes());
    img[opt + 108..opt + 112].copy_from_slice(&16_u32.to_le_bytes()); // NumberOfRvaAndSizes
    let cli_rva: u32 = 0x2000;
    let cli_size: u32 = 72;
    let dd14 = opt + 112 + 14 * 8;
    img[dd14..dd14 + 4].copy_from_slice(&cli_rva.to_le_bytes());
    img[dd14 + 4..dd14 + 8].copy_from_slice(&cli_size.to_le_bytes());

    // Section 0 (.text): VirtualAddress = 0x2000, PointerToRawData = 0x200, Size = 0x600
    let sec = opt + usize::from(opt_size);
    img[sec..sec + 5].copy_from_slice(b".text");
    img[sec + 8..sec + 12].copy_from_slice(&0x600_u32.to_le_bytes());
    img[sec + 12..sec + 16].copy_from_slice(&0x2000_u32.to_le_bytes());
    img[sec + 16..sec + 20].copy_from_slice(&0x600_u32.to_le_bytes());
    img[sec + 20..sec + 24].copy_from_slice(&0x200_u32.to_le_bytes());

    // COR20 header at file offset 0x200 (RVA 0x2000)
    let cli_off = 0x200_usize;
    let meta_rva: u32 = 0x2080;
    let meta_off = 0x280_usize;
    let meta_size: u32 = 0x200;
    img[cli_off..cli_off + 4].copy_from_slice(&72_u32.to_le_bytes());
    img[cli_off + 8..cli_off + 12].copy_from_slice(&meta_rva.to_le_bytes());
    img[cli_off + 12..cli_off + 16].copy_from_slice(&meta_size.to_le_bytes());

    // Build BSJB metadata root at meta_off
    let mut meta = Vec::new();
    meta.extend_from_slice(b"BSJB");
    meta.extend_from_slice(&1_u16.to_le_bytes()); // major
    meta.extend_from_slice(&1_u16.to_le_bytes()); // minor
    meta.extend_from_slice(&0_u32.to_le_bytes()); // reserved
    let ver_str = b"v4.0.30319\0\0"; // 12 bytes (aligned to 4)
    meta.extend_from_slice(&12_u32.to_le_bytes());
    meta.extend_from_slice(ver_str);
    meta.extend_from_slice(&0_u16.to_le_bytes()); // flags
    meta.extend_from_slice(&2_u16.to_le_bytes()); // 2 streams: #~ and #Strings

    // Build #~ stream (24 header + 4 row count + 22 Assembly row = 50 -> pad to 52)
    let mut tables = Vec::new();
    tables.extend_from_slice(&0_u32.to_le_bytes()); // reserved
    tables.push(2); // major
    tables.push(0); // minor
    tables.push(0); // heap_sizes (all 2-byte indices)
    tables.push(1); // reserved
    tables.extend_from_slice(&(1_u64 << 0x20).to_le_bytes()); // valid: Assembly table only
    tables.extend_from_slice(&0_u64.to_le_bytes()); // sorted
    tables.extend_from_slice(&1_u32.to_le_bytes()); // 1 row in Assembly table
    // Assembly row: HashAlgId(4), Major(2), Minor(2), Build(2), Revision(2), Flags(4), PublicKey(2), Name(2), Culture(2)
    tables.extend_from_slice(&0x8004_u32.to_le_bytes());
    tables.extend_from_slice(&major.to_le_bytes());
    tables.extend_from_slice(&minor.to_le_bytes());
    tables.extend_from_slice(&build.to_le_bytes());
    tables.extend_from_slice(&0_u16.to_le_bytes()); // revision
    tables.extend_from_slice(&0_u32.to_le_bytes()); // flags
    tables.extend_from_slice(&0_u16.to_le_bytes()); // public key
    tables.extend_from_slice(&1_u16.to_le_bytes()); // name index = 1 in #Strings
    tables.extend_from_slice(&0_u16.to_le_bytes()); // culture
    while !tables.len().is_multiple_of(4) {
        tables.push(0);
    }

    // Build #Strings heap: leading NUL + name + NUL
    let mut strings = vec![0_u8];
    strings.extend_from_slice(name.as_bytes());
    strings.push(0);
    while !strings.len().is_multiple_of(4) {
        strings.push(0);
    }

    // Stream headers: "#~\0\0" (12 bytes total), "#Strings\0\0\0\0" (20 bytes total)
    let header_len = meta.len() + (8 + 4) + (8 + 12);
    let tables_off = u32::try_from(header_len).unwrap_or(0);
    let tables_len = u32::try_from(tables.len()).unwrap_or(0);
    let strings_off = tables_off + tables_len;
    let strings_len = u32::try_from(strings.len()).unwrap_or(0);

    meta.extend_from_slice(&tables_off.to_le_bytes());
    meta.extend_from_slice(&tables_len.to_le_bytes());
    meta.extend_from_slice(b"#~\0\0");

    meta.extend_from_slice(&strings_off.to_le_bytes());
    meta.extend_from_slice(&strings_len.to_le_bytes());
    meta.extend_from_slice(b"#Strings\0\0\0\0");

    meta.extend_from_slice(&tables);
    meta.extend_from_slice(&strings);

    img[meta_off..meta_off + meta.len()].copy_from_slice(&meta);
    img
}

#[test]
fn product_version_and_rfc3339_contracts() -> TestResult {
    let stable = ProductVersion::parse("1.7.0")?;
    let beta1 = ProductVersion::parse("1.7.0-beta.1")?;
    let beta2 = ProductVersion::parse("1.7.0-beta.2")?;
    assert!(!stable.is_beta());
    assert!(beta1.is_beta());
    assert_eq!(beta1.numeric_version(), "1.7.0");
    assert!(beta1 < beta2);
    assert!(beta2 < stable);

    for bad in [
        "",
        "1.7",
        "01.0.0",
        "1.0.0-beta.0",
        "1.0.0-alpha.1",
        "65535.0.0",
    ] {
        assert!(
            ProductVersion::parse(bad).is_err(),
            "accepted bad version: {bad}"
        );
    }

    let z = UtcTimestamp::parse_rfc3339("2026-12-06T04:35:02Z")?;
    let off = UtcTimestamp::parse_rfc3339("2026-12-06T12:35:02.500+08:00")?;
    assert_eq!(z.to_rfc3339(), "2026-12-06T04:35:02Z");
    assert_eq!(off.secs, z.secs);
    assert_eq!(off.nanos, 500_000_000);
    assert!(UtcTimestamp::parse_rfc3339("2026-02-29T00:00:00Z").is_err());
    assert!(UtcTimestamp::parse_rfc3339("2024-02-29T00:00:00Z").is_ok());
    Ok(())
}

#[test]
fn shared_release_cases_contract_fixture() -> TestResult {
    let fixture_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../contracts/in-app-updates/release-cases.json");
    let raw = fs::read_to_string(&fixture_path)?;
    let cases: Vec<Value> = serde_json::from_str(&raw)?;
    assert!(!cases.is_empty(), "release-cases.json must not be empty");

    let first_release = serde_json::to_string(&cases[0]["release"])?;
    let first_tag = serde_json::to_string(&cases[0]["tag"])?;
    let beta_release = first_release
        .replace("2.0.0", "2.0.0-beta.1")
        .replace("\"prerelease\":false", "\"prerelease\":true");
    assert!(
        TrustedUpdateRelease::parse(
            &beta_release,
            &first_tag,
            "2.0.0-beta.1",
            "windows-x64",
            "1.9.0",
            false,
        )
        .is_err()
    );
    let accepted = TrustedUpdateRelease::parse(
        &beta_release,
        &first_tag,
        "2.0.0-beta.1",
        "windows-x64",
        "1.9.0",
        true,
    )?;
    assert_eq!(accepted.version, "2.0.0-beta.1");
    assert!(
        TrustedUpdateRelease::parse(
            &beta_release.replace("\"prerelease\":true", "\"prerelease\":false"),
            &first_tag,
            "2.0.0-beta.1",
            "windows-x64",
            "1.9.0",
            true,
        )
        .is_err()
    );

    for row in &cases {
        let valid = row["valid"].as_bool().unwrap_or(false);
        let name = row["name"].as_str().unwrap_or("unnamed");
        let release_str = serde_json::to_string(&row["release"])?;
        let tag_str = serde_json::to_string(&row["tag"])?;
        let version = row["version"].as_str().unwrap_or("");
        let platform = row["platform"].as_str().unwrap_or("");
        let current = row["current"].as_str().unwrap_or("");
        let parsed =
            TrustedUpdateRelease::parse(&release_str, &tag_str, version, platform, current, false);
        assert_eq!(parsed.is_ok(), valid, "contract case mismatch: {name}");
        if let Ok(rel) = parsed {
            assert_eq!(rel.source_commit, "b".repeat(40));
            assert_eq!(rel.package.size, 1024);
        }
    }

    for unsafe_url in [
        "http://github.com/x",
        "https://127.0.0.1/x",
        "https://github.com.evil/x",
        "https://github.com:444/x",
        "https://user@github.com/x",
        "https://github.com/x#x",
    ] {
        assert!(
            !allowed_download_redirect(unsafe_url),
            "accepted unsafe redirect: {unsafe_url}"
        );
    }
    assert!(allowed_download_redirect(
        "https://release-assets.githubusercontent.com/a?sig=example"
    ));
    Ok(())
}

#[test]
fn pe_identity_and_zip_safety_validation() -> TestResult {
    let valid_dll = build_synthetic_dotnet_dll("QuotaBar", 2, 0, 0);
    let parsed = parse_managed_assembly_identity(&valid_dll)?;
    assert_eq!(parsed.name, "QuotaBar");
    assert_eq!(parsed.numeric_version(), "2.0.0");
    assert!(parse_managed_assembly_identity(b"not a pe file").is_err());

    let tmp = TempDir::new("quotabar-zip-safety")?;
    let root = tmp.path();

    assert!(require_update_protocol(b"{}").is_err());
    assert!(require_update_protocol(br#"{"updateProtocol":2}"#).is_err());
    require_update_protocol(br#"{"updateProtocol":1}"#)?;

    assert!(require_space(1024, 0).is_err());
    require_space(1024, 100 * 1024 * 1024)?;

    for names in [
        vec!["../outside"],
        vec!["QuotaBar/a", "QuotaBar/A"],
        vec!["QuotaBar/a:ads"],
        vec!["QuotaBar/CON.txt"],
        vec!["QuotaBar/link"],
    ] {
        let zip_path = root.join(format!("unsafe-{}.zip", new_unique_id()));
        {
            let file = File::create(&zip_path)?;
            let mut zip = ZipWriter::new(file);
            for name in &names {
                let opts = SimpleFileOptions::default();
                if name.ends_with("link") {
                    zip.add_symlink(*name, "target", opts)?;
                } else {
                    zip.start_file(*name, opts)?;
                    zip.write_all(&[1])?;
                }
            }
            zip.finish()?;
        }
        let out = root.join(format!("out-{}", new_unique_id()));
        assert!(
            extract_archive(&zip_path, &out, |_| Ok(10 * 1024 * 1024 * 1024)).is_err(),
            "accepted unsafe zip: {names:?}"
        );
    }
    Ok(())
}

#[test]
fn beta_staging_and_forged_payload_verification() -> TestResult {
    let tmp = TempDir::new("quotabar-staging")?;
    let root = tmp.path();

    let version = "2.0.0-beta.1";
    let input = create_candidate(root, "beta-input", version, Some((2, 0, 0)))?;
    let proof_path = root.join("proof.json");
    let proof_bytes = serde_json::to_vec(&json!({
        "updateProtocol": 1,
        "kind": "release",
        "workingTreeDirty": false,
        "version": version,
        "releaseTag": format!("v{version}"),
        "sourceCommit": "b".repeat(40)
    }))?;
    fs::write(&proof_path, &proof_bytes)?;
    fs::write(input.join("PROVENANCE.json"), &proof_bytes)?;
    write_manifest(&input, version)?;

    let archive_path = root.join("beta.zip");
    zip_directory_as_quotabar(&input, &archive_path)?;
    let release = TrustedUpdateRelease {
        version: version.to_owned(),
        platform: "windows-x64".to_owned(),
        source_commit: "b".repeat(40),
        package: UpdateAsset {
            name: "beta.zip".to_owned(),
            url: format!(
                "https://github.com/JaceHwang/QuotaBar/releases/download/v{version}/beta.zip"
            ),
            size: fs::metadata(&archive_path)?.len(),
            sha256: sha256_file(&archive_path)?,
        },
        provenance: UpdateAsset {
            name: "proof.json".to_owned(),
            url: format!(
                "https://github.com/JaceHwang/QuotaBar/releases/download/v{version}/proof.json"
            ),
            size: u64::try_from(proof_bytes.len())?,
            sha256: sha256_bytes(&proof_bytes),
        },
    };
    let download = DownloadedUpdate {
        release: release.clone(),
        directory: root.to_path_buf(),
        archive: archive_path.clone(),
        provenance: proof_path.clone(),
    };
    let verified = verify_staged(&download, &input, &root.join("revalidated-ok"), |_| {
        Ok(10 * 1024 * 1024 * 1024)
    })?;
    assert_eq!(verify_package_dir(&verified)?.version, version);

    // Self-consistent forged staged payload must be rejected against trusted archive
    fs::write(input.join("QuotaBar.exe"), "forged")?;
    write_manifest(&input, version)?;
    assert!(
        verify_staged(&download, &input, &root.join("revalidated-forged"), |_| Ok(
            10 * 1024 * 1024 * 1024
        ),)
        .is_err()
    );

    // Wrong managed assembly version inside archive must be rejected
    fs::write(
        input.join("QuotaBar.dll"),
        build_synthetic_dotnet_dll("QuotaBar", 9, 9, 9),
    )?;
    write_manifest(&input, version)?;
    let bad_archive = root.join("beta-bad-dll.zip");
    zip_directory_as_quotabar(&input, &bad_archive)?;
    let mut bad_dl = download;
    bad_dl.archive = bad_archive.clone();
    bad_dl.release.package.size = fs::metadata(&bad_archive)?.len();
    bad_dl.release.package.sha256 = sha256_file(&bad_archive)?;
    assert!(
        verify_package(&bad_dl, &root.join("extract-bad-dll"), |_| {
            Ok(10 * 1024 * 1024 * 1024)
        })
        .is_err()
    );
    Ok(())
}

#[test]
fn channel_store_and_legacy_plugin_flag() -> TestResult {
    let tmp = TempDir::new("quotabar-channel-legacy")?;
    let root = tmp.path();

    let channel_path = root.join("update-channel.json");
    let store = UpdateChannelStore::new(&channel_path);
    assert!(!store.load());

    fs::write(&channel_path, r#"{"schema":1,"betaEnabled":true}"#)?;
    assert!(store.load());

    // Recovery marker overrides channel file
    let recovery = root.join("update-channel.json.recovery-required");
    fs::write(&recovery, [1])?;
    assert!(!store.load());
    fs::remove_file(&recovery)?;
    assert!(store.load());

    // Corrupt file with .backup present must NOT be quarantined
    fs::write(&channel_path, "{corrupt")?;
    let backup = root.join("update-channel.json.backup");
    fs::write(&backup, r#"{"schema":1,"betaEnabled":true}"#)?;
    assert!(!store.load());
    assert!(channel_path.exists());
    fs::remove_file(&backup)?;

    // Corrupt file without .backup is quarantined
    assert!(!store.load());
    assert!(!channel_path.exists());

    // Legacy plugin flag migration
    let toml_path = root.join("config.toml");
    let flag = LegacyPluginFlag::new(&toml_path);
    assert_eq!(flag.read()?, None);

    let initial = "[other]\r\nkey = 1\r\n[plugins.\"codex-usage-sidebar@codex-usage-sidebar\"]\r\nenabled = true\r\n[next]\r\nenabled = true\r\n";
    fs::write(&toml_path, initial)?;
    assert_eq!(flag.read()?, Some(true));
    flag.set(false)?;
    assert_eq!(flag.read()?, Some(false));
    let updated = fs::read_to_string(&toml_path)?;
    assert!(updated.contains("[next]\r\nenabled = true\r\n"));
    flag.set(true)?;
    assert_eq!(fs::read_to_string(&toml_path)?, initial);

    fs::write(
        &toml_path,
        "[plugins.\"codex-usage-sidebar@codex-usage-sidebar\"]\nfoo = \"bar\"\n",
    )?;
    assert!(flag.read().is_err());
    Ok(())
}

struct MockHooks {
    stops: usize,
    startup: bool,
    activated: String,
    fail_activate_once: bool,
    fail_activate_always: bool,
    legacy_enabled: Option<bool>,
}

impl MockHooks {
    fn new() -> Self {
        Self {
            stops: 0,
            startup: true,
            activated: String::new(),
            fail_activate_once: false,
            fail_activate_always: false,
            legacy_enabled: None,
        }
    }
}

impl InstallHooks for MockHooks {
    fn stop_owned_application(&mut self) -> UpdaterResult<()> {
        self.stops += 1;
        Ok(())
    }

    fn startup_enabled(&mut self) -> UpdaterResult<bool> {
        Ok(self.startup)
    }

    fn activate(&mut self, directory: &Path, _startup: bool) -> UpdaterResult<()> {
        self.activated = directory.display().to_string();
        if self.fail_activate_always {
            return Err(UpdaterError::io("persistent shortcut failure"));
        }
        if self.fail_activate_once {
            self.fail_activate_once = false;
            return Err(UpdaterError::io("injected activation failure"));
        }
        Ok(())
    }

    fn deactivate(&mut self) -> UpdaterResult<()> {
        Ok(())
    }

    fn capture_legacy(&mut self) -> UpdaterResult<Option<LegacyState>> {
        Ok(self.legacy_enabled.map(|enabled| LegacyState {
            plugin_enabled: Some(enabled),
            was_running: false,
            startup_keys: Vec::new(),
        }))
    }

    fn suspend_legacy(&mut self) -> UpdaterResult<()> {
        if self.legacy_enabled.is_some() {
            self.legacy_enabled = Some(false);
        }
        Ok(())
    }

    fn restore_legacy(&mut self, state: &LegacyState) -> UpdaterResult<()> {
        self.legacy_enabled = state.plugin_enabled;
        Ok(())
    }
}

#[test]
fn transaction_installer_full_lifecycle_and_recovery() -> TestResult {
    // Process identity race handling
    assert!(!process_identity_matches(
        || Err(UpdaterError::with_win32_error(
            "partial",
            WIN32_ERROR_PARTIAL_COPY
        )),
        || true,
        Path::new("target"),
    )?);
    assert!(
        process_identity_matches(
            || Err(UpdaterError::with_win32_error(
                "partial",
                WIN32_ERROR_PARTIAL_COPY
            )),
            || false,
            Path::new("target"),
        )
        .is_err()
    );
    assert!(!process_identity_matches(
        || Ok(Some(PathBuf::from("unrelated"))),
        || false,
        Path::new("target"),
    )?);

    let tmp = TempDir::new("quotabar-installer")?;
    let root = tmp.path();
    let one = create_candidate(root, "one", "1.6.0", None)?;
    let two = create_candidate(root, "two", "1.7.0", None)?;
    let target = root.join("Programs").join("QuotaBar");

    let mut installer = TransactionInstaller::new(&target, MockHooks::new())?;
    installer.install(&one, None)?;
    assert_eq!(fs::read_to_string(target.join("QuotaBar.exe"))?, "one");

    installer.install(&two, None)?;
    assert_eq!(fs::read_to_string(target.join("QuotaBar.exe"))?, "two");

    // Failed rollback keeps current version
    let mut failing_rollback_hooks = MockHooks::new();
    failing_rollback_hooks.fail_activate_once = true;
    let mut installer2 = TransactionInstaller::new(&target, failing_rollback_hooks)?;
    assert!(installer2.rollback().is_err());
    assert_eq!(fs::read_to_string(target.join("QuotaBar.exe"))?, "two");

    installer2.rollback()?;
    assert_eq!(fs::read_to_string(target.join("QuotaBar.exe"))?, "one");

    // Health check failure restores previous version under lock
    let mut fail_health = || Err(UpdaterError::io("new application failed health"));
    assert!(installer2.install(&two, Some(&mut fail_health)).is_err());
    assert_eq!(fs::read_to_string(target.join("QuotaBar.exe"))?, "one");

    // Tampered candidate rejected before mutation
    fs::write(two.join("QuotaBar.exe"), "tampered")?;
    assert!(installer2.install(&two, None).is_err());
    assert_eq!(fs::read_to_string(target.join("QuotaBar.exe"))?, "one");

    // Uninstall and recover via rollback
    installer2.uninstall()?;
    assert!(!target.exists());
    installer2.rollback()?;
    assert!(target.exists());

    // Interrupted recovery stops active app first and restores backup
    let store = root.join("Programs").join(".QuotaBar-install");
    let backup = store.join("backup-interrupted");
    fs::rename(&target, &backup)?;
    fs::create_dir_all(&target)?;
    fs::write(target.join("QuotaBar.exe"), "interrupted new version")?;
    fs::write(
        store.join("journal.json"),
        serde_json::to_vec(&json!({
            "Target": target,
            "Stage": store.join("stage-missing"),
            "Backup": backup,
            "HadPrevious": true,
            "Startup": true,
            "PreviousHistory": null
        }))?,
    )?;
    let stops_before = installer2.hooks().stops;
    installer2.recover_interrupted()?;
    assert!(installer2.hooks().stops > stops_before);
    assert_eq!(fs::read_to_string(target.join("QuotaBar.exe"))?, "one");

    // Legacy restoration when upgrade activation persistently fails
    let mut upgrade_fail_hooks = MockHooks::new();
    upgrade_fail_hooks.legacy_enabled = Some(true);
    upgrade_fail_hooks.fail_activate_always = true;
    let mut upgrade_fail = TransactionInstaller::new(&target, upgrade_fail_hooks)?;
    assert!(upgrade_fail.install(&one, None).is_err());
    assert!(upgrade_fail.recovery_pending());
    assert_eq!(upgrade_fail.hooks().legacy_enabled, Some(true));
    assert_eq!(fs::read_to_string(target.join("QuotaBar.exe"))?, "one");
    Ok(())
}

type MoveFn = Box<dyn Fn(&Path, &Path) -> UpdaterResult<()>>;
type CopyFn = Box<dyn Fn(&Path, &Path, bool) -> UpdaterResult<()>>;
type DeleteFn = Box<dyn Fn(&Path) -> UpdaterResult<()>>;

struct ScriptedFileOps {
    move_fn: MoveFn,
    copy_fn: CopyFn,
    delete_fn: DeleteFn,
    delays: Rc<RefCell<Vec<Duration>>>,
}

impl ScriptedFileOps {
    fn invalid_handle() -> Self {
        Self {
            move_fn: Box::new(|_, _| {
                Err(UpdaterError::with_hresult(
                    "injected invalid handle",
                    HRESULT_INVALID_HANDLE,
                ))
            }),
            copy_fn: Box::new(|s, d, o| OsFileOpsBackend.copy_file(s, d, o)),
            delete_fn: Box::new(|p| OsFileOpsBackend.delete_directory(p)),
            delays: Rc::new(RefCell::new(Vec::new())),
        }
    }
}

impl FileOpsBackend for ScriptedFileOps {
    fn move_directory(&self, source: &Path, destination: &Path) -> UpdaterResult<()> {
        (self.move_fn)(source, destination)
    }

    fn copy_file(&self, source: &Path, destination: &Path, overwrite: bool) -> UpdaterResult<()> {
        (self.copy_fn)(source, destination, overwrite)
    }

    fn delete_directory(&self, path: &Path) -> UpdaterResult<()> {
        (self.delete_fn)(path)
    }

    fn sleep(&self, duration: Duration) {
        self.delays.borrow_mut().push(duration);
    }
}

#[test]
fn windows_sharing_violation_and_invalid_handle_compatibility() -> TestResult {
    let tmp = TempDir::new("quotabar-compat")?;
    let root = tmp.path();

    // 1. Transient sharing/lock violations retry with 250ms delay and succeed
    let src = root.join("sharing-src");
    let dst = root.join("sharing-dst");
    fs::create_dir_all(&src)?;
    fs::write(src.join("keep"), "original")?;
    let attempts = Rc::new(RefCell::new(0_u32));
    let attempts_clone = Rc::clone(&attempts);
    let delays = Rc::new(RefCell::new(Vec::new()));
    let transient = InstallationFileOperations::new(ScriptedFileOps {
        move_fn: Box::new(move |from, to| {
            let mut n = attempts_clone.borrow_mut();
            *n += 1;
            if *n <= 3 {
                let hr = match *n {
                    1 => HRESULT_SHARING_VIOLATION,
                    2 => HRESULT_LOCK_VIOLATION,
                    _ => HRESULT_ACCESS_DENIED,
                };
                return Err(UpdaterError::with_hresult("transient lock", hr));
            }
            OsFileOpsBackend.move_directory(from, to)
        }),
        copy_fn: Box::new(|s, d, o| OsFileOpsBackend.copy_file(s, d, o)),
        delete_fn: Box::new(|p| OsFileOpsBackend.delete_directory(p)),
        delays: Rc::clone(&delays),
    });
    transient.move_directory(&src, &dst, Path::new("unused"), Path::new("unused"))?;
    assert_eq!(*attempts.borrow(), 4);
    assert_eq!(delays.borrow().len(), 3);
    assert!(
        delays
            .borrow()
            .iter()
            .all(|d| *d == Duration::from_millis(250))
    );
    assert_eq!(fs::read_to_string(dst.join("keep"))?, "original");

    // 2. Persistent sharing violation is bounded at 21 attempts and attaches MoveFailureContext
    let p_attempts = Rc::new(RefCell::new(0_u32));
    let p_attempts_clone = Rc::clone(&p_attempts);
    let persistent = InstallationFileOperations::new(ScriptedFileOps {
        move_fn: Box::new(move |_, _| {
            *p_attempts_clone.borrow_mut() += 1;
            Err(UpdaterError::with_hresult(
                "persistent lock",
                HRESULT_SHARING_VIOLATION,
            ))
        }),
        copy_fn: Box::new(|s, d, o| OsFileOpsBackend.copy_file(s, d, o)),
        delete_fn: Box::new(|p| OsFileOpsBackend.delete_directory(p)),
        delays: Rc::new(RefCell::new(Vec::new())),
    });
    let err = persistent
        .move_directory(&dst, &src, Path::new("unused"), Path::new("unused"))
        .err()
        .ok_or("expected sharing violation failure")?;
    assert_eq!(*p_attempts.borrow(), 21);
    let move_ctx = err.move_context().ok_or("expected move context")?;
    assert_eq!(move_ctx.attempts, 21);
    assert!(dst.join("keep").exists());
    assert!(!src.exists());
    Ok(())
}

#[test]
fn windows_invalid_handle_fallback_and_interrupted_copy_recovery() -> TestResult {
    let tmp = TempDir::new("quotabar-invalid-handle")?;
    let root = tmp.path();

    // 1. Invalid-handle full install/upgrade/health-rollback/uninstall/rollback
    let one = create_candidate(root, "one", "1.7.0", None)?;
    let two = create_candidate(root, "two", "1.7.1", None)?;
    let target = root.join("Programs").join("QuotaBar");
    let mut installer = TransactionInstaller::with_file_ops(
        &target,
        MockHooks::new(),
        InstallationFileOperations::new(ScriptedFileOps::invalid_handle()),
    )?;
    installer.install(&one, None)?;
    assert_eq!(fs::read_to_string(target.join("QuotaBar.exe"))?, "one");
    installer.install(&two, None)?;
    assert_eq!(fs::read_to_string(target.join("QuotaBar.exe"))?, "two");
    let mut fail_health = || Err(UpdaterError::io("startup failed"));
    assert!(installer.install(&one, Some(&mut fail_health)).is_err());
    assert_eq!(fs::read_to_string(target.join("QuotaBar.exe"))?, "two");
    assert!(!installer.recovery_pending());
    installer.rollback()?;
    assert_eq!(fs::read_to_string(target.join("QuotaBar.exe"))?, "one");
    installer.uninstall()?;
    assert!(!target.exists());
    installer.rollback()?;
    assert_eq!(fs::read_to_string(target.join("QuotaBar.exe"))?, "one");

    // 4. InstallationState invalid-handle write + interrupted copy retains authoritative .tmp
    let state_path = root.join("state.json");
    InstallationState::write(&state_path, &json!({"Value": "old"}))?;
    InstallationState::write_with(
        &state_path,
        &json!({"Value": "new"}),
        |_, _| {
            Err(UpdaterError::with_hresult(
                "invalid handle",
                HRESULT_INVALID_HANDLE,
            ))
        },
        |s, d| {
            fs::copy(s, d)?;
            Ok(())
        },
    )?;
    let read_new: Value = InstallationState::read(&state_path)?;
    assert_eq!(read_new["Value"], "new");

    assert!(
        InstallationState::write_with(
            &state_path,
            &json!({"Value": "durable"}),
            |_, _| Err(UpdaterError::with_hresult(
                "invalid handle",
                HRESULT_INVALID_HANDLE
            )),
            |_, d| {
                fs::write(d, "partial")?;
                Err(UpdaterError::io("state copy failed"))
            },
        )
        .is_err()
    );
    let read_durable: Value = InstallationState::read(&state_path)?;
    assert_eq!(read_durable["Value"], "durable");
    InstallationState::delete(&state_path)?;
    assert!(!InstallationState::exists(&state_path));

    // 5. Interrupted source cleanup + damaged destination protection
    let ci_target = root.join("CopyIntegrity").join("QuotaBar");
    let ci_store = root.join("CopyIntegrity").join(".QuotaBar-install");
    fs::create_dir_all(&ci_target)?;
    fs::create_dir_all(&ci_store)?;
    fs::write(ci_target.join("keep"), "original")?;
    let ci_dst = ci_store.join("backup-integrity");
    let interrupted_del = InstallationFileOperations::new(ScriptedFileOps {
        move_fn: Box::new(|_, _| {
            Err(UpdaterError::with_hresult(
                "invalid handle",
                HRESULT_INVALID_HANDLE,
            ))
        }),
        copy_fn: Box::new(|s, d, o| OsFileOpsBackend.copy_file(s, d, o)),
        delete_fn: Box::new(|source| {
            let _ = fs::remove_file(source.join("keep"));
            Err(UpdaterError::io("source cleanup interrupted"))
        }),
        delays: Rc::new(RefCell::new(Vec::new())),
    });
    assert!(
        interrupted_del
            .move_directory(&ci_target, &ci_dst, &ci_target, &ci_store)
            .is_err()
    );
    assert_eq!(fs::read_to_string(ci_dst.join("keep"))?, "original");
    fs::write(ci_dst.join("keep"), "damaged")?;
    assert!(
        InstallationFileOperations::default()
            .recover(&ci_target, &ci_store)
            .is_err()
    );
    assert!(ci_target.exists() && interrupted_del.recovery_pending(&ci_store));
    fs::write(ci_dst.join("keep"), "original")?;
    InstallationFileOperations::default().recover(&ci_target, &ci_store)?;
    assert!(!ci_target.exists() && !interrupted_del.recovery_pending(&ci_store));
    Ok(())
}

struct MockParent {
    on_wait: Box<dyn FnMut() -> UpdaterResult<bool>>,
}

impl ParentProcessHandle for MockParent {
    fn wait_for_exit(&mut self, _timeout: Duration) -> UpdaterResult<bool> {
        (self.on_wait)()
    }
}

struct MockChild {
    exited: bool,
    exit_during_stability: bool,
    killed: Rc<RefCell<bool>>,
}

impl ChildProcessHandle for MockChild {
    fn has_exited(&mut self) -> UpdaterResult<bool> {
        Ok(self.exited)
    }

    fn wait_for_exit(&mut self, _timeout: Duration) -> UpdaterResult<bool> {
        Ok(self.exit_during_stability)
    }

    fn kill_tree_and_wait(&mut self, _timeout: Duration) {
        *self.killed.borrow_mut() = true;
        self.exited = true;
    }
}

struct MockUpdateRuntime {
    parent_action: Option<Box<dyn FnMut() -> UpdaterResult<bool>>>,
    write_health_receipt: bool,
    child_exits_immediately: bool,
    child_exits_during_stability: bool,
    relaunched: Vec<PathBuf>,
    child_killed: Rc<RefCell<bool>>,
    job_for_health: Option<(UpdateInstallJob, PathBuf)>,
}

impl UpdateRuntime for MockUpdateRuntime {
    type Parent = MockParent;
    type Child = MockChild;

    fn available_disk_space(&self, _path: &Path) -> UpdaterResult<u64> {
        Ok(10 * 1024 * 1024 * 1024)
    }

    fn open_verified_parent(
        &mut self,
        _pid: u32,
        _expected_exe: &Path,
    ) -> UpdaterResult<Self::Parent> {
        let on_wait = self
            .parent_action
            .take()
            .unwrap_or_else(|| Box::new(|| Ok(true)));
        Ok(MockParent { on_wait })
    }

    fn spawn_health_checked(
        &mut self,
        _exe: &Path,
        _working_dir: &Path,
        _args: &[String],
    ) -> UpdaterResult<Self::Child> {
        if self.write_health_receipt
            && let Some((ref job, ref dir)) = self.job_for_health
        {
            job.write_receipt("health", dir)?;
        }
        Ok(MockChild {
            exited: self.child_exits_immediately,
            exit_during_stability: self.child_exits_during_stability,
            killed: Rc::clone(&self.child_killed),
        })
    }

    fn launch_detached(
        &mut self,
        exe: &Path,
        _working_dir: &Path,
        _args: &[String],
    ) -> UpdaterResult<()> {
        self.relaunched.push(exe.to_path_buf());
        Ok(())
    }

    fn timings(&self) -> UpdateTimings {
        UpdateTimings {
            parent_exit_timeout: Duration::from_millis(50),
            health_ack_timeout: Duration::from_millis(50),
            health_stability_window: Duration::from_millis(10),
            health_poll_interval: Duration::from_millis(5),
        }
    }
}

fn prepare_update_fixture(
    local_app_data: &Path,
    version: &str,
    numeric: (u16, u16, u16),
) -> Result<(PathBuf, UpdateInstallJob, UpdateLocations), Box<dyn std::error::Error>> {
    let locations = UpdateLocations::from_local_app_data(local_app_data);
    let job_dir = locations.cache.join(new_unique_id());
    fs::create_dir_all(&job_dir)?;

    let expanded = create_candidate(
        &job_dir.join("expanded"),
        "QuotaBar",
        version,
        Some(numeric),
    )?;
    let proof_path = job_dir.join("proof.json");
    let proof_bytes = serde_json::to_vec(&json!({
        "updateProtocol": 1,
        "kind": "release",
        "workingTreeDirty": false,
        "version": version,
        "releaseTag": format!("v{version}"),
        "sourceCommit": "b".repeat(40)
    }))?;
    fs::write(&proof_path, &proof_bytes)?;
    fs::write(expanded.join("PROVENANCE.json"), &proof_bytes)?;
    fs::write(expanded.join("update-fixture.txt"), "new package")?;
    write_manifest(&expanded, version)?;

    let archive_path = job_dir.join("archive.zip");
    zip_directory_as_quotabar(&expanded, &archive_path)?;
    let release = TrustedUpdateRelease {
        version: version.to_owned(),
        platform: "windows-x64".to_owned(),
        source_commit: "b".repeat(40),
        package: UpdateAsset {
            name: "archive.zip".to_owned(),
            url: format!(
                "https://github.com/JaceHwang/QuotaBar/releases/download/v{version}/archive.zip"
            ),
            size: fs::metadata(&archive_path)?.len(),
            sha256: sha256_file(&archive_path)?,
        },
        provenance: UpdateAsset {
            name: "proof.json".to_owned(),
            url: format!(
                "https://github.com/JaceHwang/QuotaBar/releases/download/v{version}/proof.json"
            ),
            size: u64::try_from(proof_bytes.len())?,
            sha256: sha256_bytes(&proof_bytes),
        },
    };
    let expires = UtcTimestamp::from_secs(UtcTimestamp::now().secs + 500).to_rfc3339();
    let job = UpdateInstallJob {
        schema: 1,
        operation_id: new_unique_id(),
        target: locations.target.display().to_string(),
        parent_pid: 4242,
        nonce: "a".repeat(64),
        expires_at: expires,
        release,
    };
    job.write(&job_dir)?;
    Ok((job_dir, job, locations))
}

#[test]
fn update_transaction_e2e_modes() -> TestResult {
    let tmp = TempDir::new("quotabar-update-e2e")?;
    let local = tmp.path();
    let locations = UpdateLocations::from_local_app_data(local);

    // Handoff reservation mutual exclusion
    {
        let reservation = UpdateHandoffReservation::acquire(&locations.target)?;
        assert!(UpdateHandoffReservation::acquire(&locations.target).is_err());
        drop(reservation);
        let _retry = UpdateHandoffReservation::acquire(&locations.target)?;
    }

    // Install base version 1.6.0
    let base = create_candidate(local, "base", "1.6.0", Some((1, 6, 0)))?;
    let mut installer = TransactionInstaller::new(&locations.target, MockHooks::new())?;
    installer.install(&base, None)?;

    // 1. Happy path
    let (job_dir, job, locations) = prepare_update_fixture(local, "1.7.0", (1, 7, 0))?;
    let dir_for_handoff = job_dir.clone();
    let job_for_handoff = job.clone();
    let mut runtime = MockUpdateRuntime {
        parent_action: Some(Box::new(move || {
            assert!(job_for_handoff.has_receipt("ready", &dir_for_handoff));
            job_for_handoff.write_receipt("handoff", &dir_for_handoff)?;
            Ok(true)
        })),
        write_health_receipt: true,
        child_exits_immediately: false,
        child_exits_during_stability: false,
        relaunched: Vec::new(),
        child_killed: Rc::new(RefCell::new(false)),
        job_for_health: Some((job.clone(), job_dir.clone())),
    };
    run_update_transaction(&job, &job_dir, &locations, &mut installer, &mut runtime)?;
    assert!(job.has_receipt("succeeded", &job_dir));
    assert!(locations.target.join("update-fixture.txt").exists());
    assert_eq!(
        UpdateInstallJob::consume_result(&locations.cache, &locations.target, UtcTimestamp::now()),
        Some(UpdateOutcomePhase::Succeeded)
    );
    assert_eq!(
        UpdateInstallJob::consume_result(&locations.cache, &locations.target, UtcTimestamp::now()),
        None
    );

    // Replay must fail because `consumed` exists
    assert!(
        run_update_transaction(&job, &job_dir, &locations, &mut installer, &mut runtime).is_err()
    );

    // 2. Startup failure -> rollback + rolledBack.json + failure.json(stage=startup) + relaunch old
    let (rollback_dir, rollback_job, _) = prepare_update_fixture(local, "1.8.0", (1, 8, 0))?;
    let dir_h = rollback_dir.clone();
    let job_h = rollback_job.clone();
    let mut rollback_runtime = MockUpdateRuntime {
        parent_action: Some(Box::new(move || {
            job_h.write_receipt("handoff", &dir_h)?;
            Ok(true)
        })),
        write_health_receipt: false,
        child_exits_immediately: true,
        child_exits_during_stability: false,
        relaunched: Vec::new(),
        child_killed: Rc::new(RefCell::new(false)),
        job_for_health: Some((rollback_job.clone(), rollback_dir.clone())),
    };
    assert!(
        run_update_transaction(
            &rollback_job,
            &rollback_dir,
            &locations,
            &mut installer,
            &mut rollback_runtime
        )
        .is_err()
    );
    assert!(rollback_job.has_receipt("rolledBack", &rollback_dir));
    let failure: Value = serde_json::from_slice(&fs::read(rollback_dir.join("failure.json"))?)?;
    assert_eq!(failure["stage"], "startup");
    assert_eq!(verify_package_dir(&locations.target)?.version, "1.7.0");
    assert_eq!(rollback_runtime.relaunched.len(), 1);
    Ok(())
}

#[test]
fn update_transaction_beta_revoked_and_receipt_failure() -> TestResult {
    let tmp = TempDir::new("quotabar-update-beta-receipt")?;
    let local = tmp.path();
    let locations = UpdateLocations::from_local_app_data(local);
    let base = create_candidate(local, "base", "1.7.0", Some((1, 7, 0)))?;
    let mut installer = TransactionInstaller::new(&locations.target, MockHooks::new())?;
    installer.install(&base, None)?;

    // Beta revoked after ready.json -> failed.json + relaunch old + no mutation
    fs::create_dir_all(locations.channel_preferences.parent().ok_or("no parent")?)?;
    fs::write(
        &locations.channel_preferences,
        r#"{"schema":1,"betaEnabled":true}"#,
    )?;
    let (beta_dir, beta_job, _) = prepare_update_fixture(local, "1.9.0-beta.1", (1, 9, 0))?;
    let ch_path = locations.channel_preferences.clone();
    let dir_b = beta_dir.clone();
    let job_b = beta_job.clone();
    let mut beta_runtime = MockUpdateRuntime {
        parent_action: Some(Box::new(move || {
            fs::write(&ch_path, r#"{"schema":1,"betaEnabled":false}"#)?;
            job_b.write_receipt("handoff", &dir_b)?;
            Ok(true)
        })),
        write_health_receipt: true,
        child_exits_immediately: false,
        child_exits_during_stability: false,
        relaunched: Vec::new(),
        child_killed: Rc::new(RefCell::new(false)),
        job_for_health: Some((beta_job.clone(), beta_dir.clone())),
    };
    assert!(
        run_update_transaction(
            &beta_job,
            &beta_dir,
            &locations,
            &mut installer,
            &mut beta_runtime
        )
        .is_err()
    );
    assert!(beta_job.has_receipt("failed", &beta_dir));
    assert_eq!(verify_package_dir(&locations.target)?.version, "1.7.0");
    assert_eq!(beta_runtime.relaunched.len(), 1);

    // Receipt failure (succeeded.json blocked by a directory) still succeeds cleanly
    let (receipt_dir, receipt_job, _) = prepare_update_fixture(local, "1.9.0", (1, 9, 0))?;
    fs::create_dir_all(receipt_dir.join("succeeded.json"))?;
    let dir_receipt = receipt_dir.clone();
    let job_receipt = receipt_job.clone();
    let mut receipt_runtime = MockUpdateRuntime {
        parent_action: Some(Box::new(move || {
            job_receipt.write_receipt("handoff", &dir_receipt)?;
            Ok(true)
        })),
        write_health_receipt: true,
        child_exits_immediately: false,
        child_exits_during_stability: false,
        relaunched: Vec::new(),
        child_killed: Rc::new(RefCell::new(false)),
        job_for_health: Some((receipt_job.clone(), receipt_dir.clone())),
    };
    run_update_transaction(
        &receipt_job,
        &receipt_dir,
        &locations,
        &mut installer,
        &mut receipt_runtime,
    )?;
    assert!(!receipt_dir.join("rolledBack.json").exists());
    assert_eq!(verify_package_dir(&locations.target)?.version, "1.9.0");
    Ok(())
}

#[allow(clippy::too_many_lines)]
fn build_synthetic_native_pe_with_version(
    product_name: &str,
    major: u16,
    minor: u16,
    build: u16,
) -> Vec<u8> {
    fn pad4(buf: &mut Vec<u8>) {
        while !buf.len().is_multiple_of(4) {
            buf.push(0);
        }
    }
    fn node(w_type: u16, key: &str, value: &[u8], val_len: u16, children: &[Vec<u8>]) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(&0_u16.to_le_bytes());
        buf.extend_from_slice(&val_len.to_le_bytes());
        buf.extend_from_slice(&w_type.to_le_bytes());
        for u in key.encode_utf16() {
            buf.extend_from_slice(&u.to_le_bytes());
        }
        buf.extend_from_slice(&0_u16.to_le_bytes());
        pad4(&mut buf);
        buf.extend_from_slice(value);
        for c in children {
            pad4(&mut buf);
            buf.extend_from_slice(c);
        }
        let len = u16::try_from(buf.len()).unwrap_or(u16::MAX).to_le_bytes();
        buf[0] = len[0];
        buf[1] = len[1];
        buf
    }

    let version_high = (u32::from(major) << 16) | u32::from(minor);
    let version_low = u32::from(build) << 16;
    let mut fixed = Vec::with_capacity(52);
    for w in [
        0xFEEF_04BD_u32,
        0x0001_0000,
        version_high,
        version_low,
        version_high,
        version_low,
        0x3F,
        0,
        0x0004_0004,
        1,
        0,
        0,
        0,
    ] {
        fixed.extend_from_slice(&w.to_le_bytes());
    }
    let mut pn_val = Vec::new();
    let mut pn_units = 0_u16;
    for u in product_name.encode_utf16() {
        pn_val.extend_from_slice(&u.to_le_bytes());
        pn_units += 1;
    }
    pn_val.extend_from_slice(&0_u16.to_le_bytes());
    pn_units += 1;
    let pn_entry = node(1, "ProductName", &pn_val, pn_units, &[]);
    let st = node(1, "040904b0", &[], 0, &[pn_entry]);
    let sfi = node(1, "StringFileInfo", &[], 0, &[st]);
    let vs = node(0, "VS_VERSION_INFO", &fixed, 52, &[sfi]);

    // Build 3-level IMAGE_RESOURCE_DIRECTORY + data entry + VS_VERSION_INFO payload inside `.rsrc` at RVA 0x2000.
    let rsrc_rva = 0x2000_u32;
    let mut rsrc = Vec::new();
    // Level 1 dir (0x00..0x18): 1 ID entry -> RT_VERSION (16), subdir at 0x18
    rsrc.extend_from_slice(&[0_u8; 12]);
    rsrc.extend_from_slice(&0_u16.to_le_bytes());
    rsrc.extend_from_slice(&1_u16.to_le_bytes());
    rsrc.extend_from_slice(&16_u32.to_le_bytes());
    rsrc.extend_from_slice(&(0x8000_0000_u32 | 0x18).to_le_bytes());
    // Level 2 dir (0x18..0x30): 1 ID entry -> ID 1, subdir at 0x30
    rsrc.extend_from_slice(&[0_u8; 12]);
    rsrc.extend_from_slice(&0_u16.to_le_bytes());
    rsrc.extend_from_slice(&1_u16.to_le_bytes());
    rsrc.extend_from_slice(&1_u32.to_le_bytes());
    rsrc.extend_from_slice(&(0x8000_0000_u32 | 0x30).to_le_bytes());
    // Level 3 dir (0x30..0x48): 1 ID entry -> lang 0x0409, leaf at 0x48
    rsrc.extend_from_slice(&[0_u8; 12]);
    rsrc.extend_from_slice(&0_u16.to_le_bytes());
    rsrc.extend_from_slice(&1_u16.to_le_bytes());
    rsrc.extend_from_slice(&0x0409_u32.to_le_bytes());
    rsrc.extend_from_slice(&0x48_u32.to_le_bytes());
    // Leaf IMAGE_RESOURCE_DATA_ENTRY (0x48..0x58): points to payload at rsrc + 0x58
    rsrc.extend_from_slice(&(rsrc_rva + 0x58).to_le_bytes());
    rsrc.extend_from_slice(&u32::try_from(vs.len()).unwrap_or(0).to_le_bytes());
    rsrc.extend_from_slice(&0_u32.to_le_bytes());
    rsrc.extend_from_slice(&0_u32.to_le_bytes());
    rsrc.extend_from_slice(&vs);

    let rsrc_raw_offset = 0x200_u32;
    let rsrc_size = u32::try_from(rsrc.len()).unwrap_or(0);
    let mut pe = vec![0_u8; 0x200];
    pe[0..2].copy_from_slice(b"MZ");
    pe[0x3C..0x40].copy_from_slice(&0x80_u32.to_le_bytes());
    let pe_off = 0x80_usize;
    pe[pe_off..pe_off + 4].copy_from_slice(b"PE\0\0");
    // COFF header (20 bytes)
    let coff = pe_off + 4;
    pe[coff..coff + 2].copy_from_slice(&0x8664_u16.to_le_bytes()); // AMD64
    pe[coff + 2..coff + 4].copy_from_slice(&1_u16.to_le_bytes()); // 1 section
    pe[coff + 16..coff + 18].copy_from_slice(&240_u16.to_le_bytes()); // OptionalHeader64 size
    // OptionalHeader64 (240 bytes)
    let opt = coff + 20;
    pe[opt..opt + 2].copy_from_slice(&0x020B_u16.to_le_bytes()); // PE32+
    pe[opt + 108..opt + 112].copy_from_slice(&16_u32.to_le_bytes()); // 16 data dirs
    // Data directory index 2 = IMAGE_DIRECTORY_ENTRY_RESOURCE
    let dir2 = opt + 112 + 2 * 8;
    pe[dir2..dir2 + 4].copy_from_slice(&rsrc_rva.to_le_bytes());
    pe[dir2 + 4..dir2 + 8].copy_from_slice(&rsrc_size.to_le_bytes());
    // Section header (40 bytes)
    let sec = opt + 240;
    pe[sec..sec + 5].copy_from_slice(b".rsrc");
    pe[sec + 8..sec + 12].copy_from_slice(&rsrc_size.to_le_bytes());
    pe[sec + 12..sec + 16].copy_from_slice(&rsrc_rva.to_le_bytes());
    pe[sec + 16..sec + 20].copy_from_slice(&rsrc_size.to_le_bytes());
    pe[sec + 20..sec + 24].copy_from_slice(&rsrc_raw_offset.to_le_bytes());
    pe.extend_from_slice(&rsrc);
    pe
}

#[test]
fn native_pe_version_identity_verification_without_dotnet_dll() -> TestResult {
    let valid_exe = build_synthetic_native_pe_with_version("QuotaBar", 2, 1, 0);
    let parsed = quotabar_updater::pe_identity::parse_native_pe_version_identity(&valid_exe)?;
    assert_eq!(parsed.product_name, "QuotaBar");
    assert_eq!(parsed.numeric_version(), "2.1.0");

    let tmp = TempDir::new("quotabar-native-pe-staging")?;
    let root = tmp.path();
    let version = "2.1.0-beta.1";
    let input = root.join("native-input");
    fs::create_dir_all(input.join("runtime"))?;
    fs::create_dir_all(input.join("setup"))?;
    fs::write(input.join("QuotaBar.exe"), &valid_exe)?;
    fs::write(input.join("runtime").join("codex.exe"), b"MZ-runtime")?;
    fs::write(input.join("setup").join("QuotaBar.Setup.exe"), &valid_exe)?;
    fs::write(
        input.join("PRODUCT-VERSION.json"),
        serde_json::to_vec(&json!({"version": version, "numericVersion": "2.1.0"}))?,
    )?;
    let proof_bytes = serde_json::to_vec(&json!({
        "updateProtocol": 1,
        "kind": "release",
        "workingTreeDirty": false,
        "version": version,
        "releaseTag": format!("v{version}"),
        "sourceCommit": "b".repeat(40)
    }))?;
    let proof_path = root.join("proof.json");
    fs::write(&proof_path, &proof_bytes)?;
    fs::write(input.join("PROVENANCE.json"), &proof_bytes)?;
    write_manifest(&input, version)?;

    let archive_path = root.join("native.zip");
    zip_directory_as_quotabar(&input, &archive_path)?;
    let download = DownloadedUpdate {
        release: TrustedUpdateRelease {
            version: version.to_owned(),
            platform: "windows-x64".to_owned(),
            source_commit: "b".repeat(40),
            package: UpdateAsset {
                name: "native.zip".to_owned(),
                url: format!(
                    "https://github.com/JaceHwang/QuotaBar/releases/download/v{version}/native.zip"
                ),
                size: fs::metadata(&archive_path)?.len(),
                sha256: sha256_file(&archive_path)?,
            },
            provenance: UpdateAsset {
                name: "proof.json".to_owned(),
                url: format!(
                    "https://github.com/JaceHwang/QuotaBar/releases/download/v{version}/proof.json"
                ),
                size: u64::try_from(proof_bytes.len())?,
                sha256: sha256_bytes(&proof_bytes),
            },
        },
        directory: root.to_path_buf(),
        archive: archive_path,
        provenance: proof_path,
    };

    // Native Rust package without QuotaBar.dll passes full verification!
    let verified = verify_package(&download, &root.join("out-ok"), |_| {
        Ok(10 * 1024 * 1024 * 1024)
    })?;
    assert_eq!(verify_package_dir(&verified)?.version, version);

    // Wrong ProductName must be rejected.
    let bad_name_exe = build_synthetic_native_pe_with_version("OtherApp", 2, 1, 0);
    fs::write(input.join("QuotaBar.exe"), &bad_name_exe)?;
    write_manifest(&input, version)?;
    let bad_zip = root.join("native-bad.zip");
    zip_directory_as_quotabar(&input, &bad_zip)?;
    let mut bad_dl = download;
    bad_dl.archive = bad_zip.clone();
    bad_dl.release.package.size = fs::metadata(&bad_zip)?.len();
    bad_dl.release.package.sha256 = sha256_file(&bad_zip)?;
    assert!(
        verify_package(&bad_dl, &root.join("out-bad"), |_| Ok(10
            * 1024
            * 1024
            * 1024))
        .is_err()
    );

    Ok(())
}

#[test]
fn dual_identity_verification_with_managed_stub_and_native_pe_exe() -> TestResult {
    let valid_exe = build_synthetic_native_pe_with_version("QuotaBar", 2, 0, 0);
    let valid_dll = build_synthetic_dotnet_dll("QuotaBar", 2, 0, 0);

    let tmp = TempDir::new("quotabar-dual-identity")?;
    let root = tmp.path();
    let version = "2.0.0";
    let input = root.join("dual-input");
    fs::create_dir_all(input.join("runtime"))?;
    fs::create_dir_all(input.join("setup"))?;
    fs::write(input.join("QuotaBar.exe"), &valid_exe)?;
    fs::write(input.join("QuotaBar.dll"), &valid_dll)?;
    fs::write(input.join("runtime").join("codex.exe"), b"MZ-runtime")?;
    fs::write(input.join("setup").join("QuotaBar.Setup.exe"), &valid_exe)?;
    fs::write(
        input.join("PRODUCT-VERSION.json"),
        serde_json::to_vec(&json!({"version": version, "numericVersion": "2.0.0"}))?,
    )?;
    let proof_bytes = serde_json::to_vec(&json!({
        "updateProtocol": 1,
        "kind": "release",
        "workingTreeDirty": false,
        "version": version,
        "releaseTag": format!("v{version}"),
        "sourceCommit": "b".repeat(40)
    }))?;
    let proof_path = root.join("proof.json");
    fs::write(&proof_path, &proof_bytes)?;
    fs::write(input.join("PROVENANCE.json"), &proof_bytes)?;
    write_manifest(&input, version)?;

    let make_download = |zip_name: &str| -> Result<DownloadedUpdate, Box<dyn std::error::Error>> {
        let archive_path = root.join(zip_name);
        zip_directory_as_quotabar(&input, &archive_path)?;
        Ok(DownloadedUpdate {
            release: TrustedUpdateRelease {
                version: version.to_owned(),
                platform: "windows-x64".to_owned(),
                source_commit: "b".repeat(40),
                package: UpdateAsset {
                    name: zip_name.to_owned(),
                    url: format!(
                        "https://github.com/JaceHwang/QuotaBar/releases/download/v{version}/{zip_name}"
                    ),
                    size: fs::metadata(&archive_path)?.len(),
                    sha256: sha256_file(&archive_path)?,
                },
                provenance: UpdateAsset {
                    name: "proof.json".to_owned(),
                    url: format!(
                        "https://github.com/JaceHwang/QuotaBar/releases/download/v{version}/proof.json"
                    ),
                    size: u64::try_from(proof_bytes.len())?,
                    sha256: sha256_bytes(&proof_bytes),
                },
            },
            directory: root.to_path_buf(),
            archive: archive_path,
            provenance: proof_path.clone(),
        })
    };

    // Package with both QuotaBar.dll stub and native PE QuotaBar.exe passes dual verification.
    let ok_dl = make_download("dual-ok.zip")?;
    let verified = verify_package(&ok_dl, &root.join("out-ok"), |_| {
        Ok(10 * 1024 * 1024 * 1024)
    })?;
    assert_eq!(verify_package_dir(&verified)?.version, version);

    // Real PE QuotaBar.exe with mismatched native version must be rejected even if QuotaBar.dll matches.
    let bad_exe = build_synthetic_native_pe_with_version("QuotaBar", 1, 9, 0);
    fs::write(input.join("QuotaBar.exe"), &bad_exe)?;
    write_manifest(&input, version)?;
    let bad_exe_dl = make_download("dual-bad-exe.zip")?;
    assert!(
        verify_package(&bad_exe_dl, &root.join("out-bad-exe"), |_| Ok(10
            * 1024
            * 1024
            * 1024))
        .is_err()
    );

    // Mismatched QuotaBar.dll must be rejected even if QuotaBar.exe matches.
    fs::write(input.join("QuotaBar.exe"), &valid_exe)?;
    fs::write(
        input.join("QuotaBar.dll"),
        build_synthetic_dotnet_dll("QuotaBar", 9, 9, 9),
    )?;
    write_manifest(&input, version)?;
    let bad_dll_dl = make_download("dual-bad-dll.zip")?;
    assert!(
        verify_package(&bad_dll_dl, &root.join("out-bad-dll"), |_| Ok(10
            * 1024
            * 1024
            * 1024))
        .is_err()
    );

    Ok(())
}

#[test]
fn runtime_version_semver_validation_accepts_higher_and_rejects_malformed() -> TestResult {
    use quotabar_updater::package::is_valid_runtime_version;

    assert!(is_valid_runtime_version("0.144.1"));
    assert!(is_valid_runtime_version("0.179.0"));
    assert!(is_valid_runtime_version("1.0.0"));
    for bad in [
        "",
        "0.144",
        "0.144.1.0",
        "codex-cli 0.144.1",
        "codex-cli latest",
        "0.144.1-dirty",
        "0.144.x",
        " 0.144.1",
    ] {
        assert!(
            !is_valid_runtime_version(bad),
            "expected invalid runtime version: {bad}"
        );
    }

    let tmp = TempDir::new("quotabar-runtime-ver")?;
    let candidate = create_candidate(tmp.path(), "v2-1", "2.1.0", None)?;
    let rewrite_runtime = |runtime_ver: &str| -> Result<(), Box<dyn std::error::Error>> {
        let mut manifest: PackageManifest =
            serde_json::from_slice(&fs::read(candidate.join("package.json"))?)?;
        manifest.runtime_version = runtime_ver.to_owned();
        fs::write(
            candidate.join("package.json"),
            serde_json::to_vec(&manifest)?,
        )?;
        Ok(())
    };

    rewrite_runtime("0.179.0")?;
    assert_eq!(verify_package_dir(&candidate)?.runtime_version, "0.179.0");

    for bad in ["", "0.144", "codex-cli latest", "0.144.1-dirty"] {
        rewrite_runtime(bad)?;
        assert!(
            verify_package_dir(&candidate).is_err(),
            "expected package verification to reject runtimeVersion={bad}"
        );
    }
    Ok(())
}
