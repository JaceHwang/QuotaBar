//! Generates the Windows `.res` resource bundle (`VS_VERSION_INFO`, Per-Monitor V2 +
//! Common Controls v6 manifest, and `QuotaBar.ico`) for `QuotaBar.exe` using pure Rust.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let manifest_dir = match env::var("CARGO_MANIFEST_DIR") {
        Ok(dir) => PathBuf::from(dir),
        Err(_) => return,
    };
    let version_path = manifest_dir.join("../../../version.txt");
    println!("cargo:rerun-if-changed={}", version_path.display());

    let raw_version = fs::read_to_string(&version_path).unwrap_or_else(|_| "0.0.0".to_owned());
    let full_version = raw_version.trim();
    let (major, minor, build) = parse_numeric_triplet(full_version);
    println!("cargo:rustc-env=QUOTABAR_EMBEDDED_VERSION={full_version}");
    println!("cargo:rustc-env=QUOTABAR_EMBEDDED_NUMERIC={major}.{minor}.{build}");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }

    let icon_path = manifest_dir.join("assets/QuotaBar.ico");
    println!("cargo:rerun-if-changed={}", icon_path.display());
    let icon_bytes = fs::read(&icon_path).ok();

    let res_bytes = build_res_bundle(
        full_version,
        major,
        minor,
        build,
        "QuotaBar",
        "QuotaBar.exe",
        MANIFEST_XML,
        icon_bytes.as_deref(),
    );

    if let Ok(out_dir) = env::var("OUT_DIR") {
        let res_path = Path::new(&out_dir).join("quotabar-win.res");
        if fs::write(&res_path, res_bytes).is_ok() {
            println!("cargo:rustc-link-arg-bin=QuotaBar={}", res_path.display());
        }
    }
}

const MANIFEST_XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<assembly manifestVersion="1.0" xmlns="urn:schemas-microsoft-com:asm.v1">
  <assemblyIdentity version="1.0.0.0" name="QuotaBar.Windows" />
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false" />
      </requestedPrivileges>
    </security>
  </trustInfo>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity
        type="win32"
        name="Microsoft.Windows.Common-Controls"
        version="6.0.0.0"
        processorArchitecture="*"
        publicKeyToken="6595b64144ccf1df"
        language="*" />
    </dependentAssembly>
  </dependency>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}" />
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>
"#;

fn parse_numeric_triplet(version: &str) -> (u16, u16, u16) {
    let base = version.split('-').next().unwrap_or("0.0.0");
    let mut parts = base.split('.');
    let major = parts
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let minor = parts
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let build = parts
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    (major, minor, build)
}

#[allow(clippy::too_many_arguments)]
fn build_res_bundle(
    full_version: &str,
    major: u16,
    minor: u16,
    build: u16,
    description: &str,
    original_filename: &str,
    manifest_xml: &str,
    ico_bytes: Option<&[u8]>,
) -> Vec<u8> {
    let mut out = Vec::new();
    append_res_entry(&mut out, 0, 0, 0, 0, &[]);

    let version_info = build_vs_version_info(
        full_version,
        major,
        minor,
        build,
        description,
        original_filename,
    );
    append_res_entry(&mut out, 16, 1, 0x0030, 0x0409, &version_info);
    append_res_entry(&mut out, 24, 1, 0x0030, 0x0409, manifest_xml.as_bytes());

    if let Some(ico) = ico_bytes {
        append_ico_resources(&mut out, ico);
    }

    out
}

fn append_res_entry(
    out: &mut Vec<u8>,
    type_id: u16,
    name_id: u16,
    memory_flags: u16,
    language_id: u16,
    data: &[u8],
) {
    pad4(out);
    let data_size = u32::try_from(data.len()).unwrap_or(0);
    out.extend_from_slice(&data_size.to_le_bytes());
    out.extend_from_slice(&32_u32.to_le_bytes());
    out.extend_from_slice(&0xFFFF_u16.to_le_bytes());
    out.extend_from_slice(&type_id.to_le_bytes());
    out.extend_from_slice(&0xFFFF_u16.to_le_bytes());
    out.extend_from_slice(&name_id.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&memory_flags.to_le_bytes());
    out.extend_from_slice(&language_id.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(data);
    pad4(out);
}

fn append_ico_resources(out: &mut Vec<u8>, ico: &[u8]) {
    if ico.len() < 6 {
        return;
    }
    let reserved = u16::from_le_bytes([ico[0], ico[1]]);
    let res_type = u16::from_le_bytes([ico[2], ico[3]]);
    let count = usize::from(u16::from_le_bytes([ico[4], ico[5]]));
    if reserved != 0 || res_type != 1 || count == 0 || ico.len() < 6 + count * 16 {
        return;
    }
    let mut group = Vec::with_capacity(6 + count * 14);
    group.extend_from_slice(&ico[0..6]);
    for idx in 0..count {
        let base = 6 + idx * 16;
        let bytes_in_res = usize::try_from(u32::from_le_bytes([
            ico[base + 8],
            ico[base + 9],
            ico[base + 10],
            ico[base + 11],
        ]))
        .unwrap_or(0);
        let img_offset = usize::try_from(u32::from_le_bytes([
            ico[base + 12],
            ico[base + 13],
            ico[base + 14],
            ico[base + 15],
        ]))
        .unwrap_or(0);
        let Some(img) = ico.get(img_offset..img_offset.saturating_add(bytes_in_res)) else {
            return;
        };
        let icon_id = u16::try_from(idx + 1).unwrap_or(1);
        append_res_entry(out, 3, icon_id, 0x1010, 0x0409, img);
        group.extend_from_slice(&ico[base..base + 12]);
        group.extend_from_slice(&icon_id.to_le_bytes());
    }
    append_res_entry(out, 14, 1, 0x1030, 0x0409, &group);
}

fn build_vs_version_info(
    full_version: &str,
    major: u16,
    minor: u16,
    build: u16,
    description: &str,
    original_filename: &str,
) -> Vec<u8> {
    let version_high = (u32::from(major) << 16) | u32::from(minor);
    let version_low = u32::from(build) << 16;
    let fixed_words: [u32; 13] = [
        0xFEEF_04BD,
        0x0001_0000,
        version_high,
        version_low,
        version_high,
        version_low,
        0x0000_003F,
        0,
        0x0004_0004,
        1,
        0,
        0,
        0,
    ];
    let mut fixed = Vec::with_capacity(52);
    for w in fixed_words {
        fixed.extend_from_slice(&w.to_le_bytes());
    }

    let file_version = format!("{major}.{minor}.{build}.0");
    let strings = vec![
        build_string_entry("CompanyName", "QuotaBar"),
        build_string_entry("FileDescription", description),
        build_string_entry("FileVersion", &file_version),
        build_string_entry("InternalName", "QuotaBar"),
        build_string_entry("OriginalFilename", original_filename),
        build_string_entry("ProductName", "QuotaBar"),
        build_string_entry("ProductVersion", full_version),
    ];
    let string_table = build_version_node(1, "040904b0", &[], 0, &strings);
    let string_file_info = build_version_node(1, "StringFileInfo", &[], 0, &[string_table]);

    let translation = [0x09_u8, 0x04, 0xB0, 0x04];
    let var_entry = build_version_node(0, "Translation", &translation, 4, &[]);
    let var_file_info = build_version_node(1, "VarFileInfo", &[], 0, &[var_entry]);

    build_version_node(
        0,
        "VS_VERSION_INFO",
        &fixed,
        52,
        &[string_file_info, var_file_info],
    )
}

fn build_string_entry(key: &str, value: &str) -> Vec<u8> {
    let mut encoded = Vec::new();
    let mut units = 0_u16;
    for unit in value.encode_utf16() {
        encoded.extend_from_slice(&unit.to_le_bytes());
        units = units.saturating_add(1);
    }
    encoded.extend_from_slice(&0_u16.to_le_bytes());
    units = units.saturating_add(1);
    build_version_node(1, key, &encoded, units, &[])
}

fn build_version_node(
    w_type: u16,
    key: &str,
    value: &[u8],
    value_len_field: u16,
    children: &[Vec<u8>],
) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(&0_u16.to_le_bytes());
    buf.extend_from_slice(&value_len_field.to_le_bytes());
    buf.extend_from_slice(&w_type.to_le_bytes());
    for unit in key.encode_utf16() {
        buf.extend_from_slice(&unit.to_le_bytes());
    }
    buf.extend_from_slice(&0_u16.to_le_bytes());
    pad4(&mut buf);
    buf.extend_from_slice(value);
    for child in children {
        pad4(&mut buf);
        buf.extend_from_slice(child);
    }
    let len = u16::try_from(buf.len()).unwrap_or(u16::MAX).to_le_bytes();
    buf[0] = len[0];
    buf[1] = len[1];
    buf
}

fn pad4(buf: &mut Vec<u8>) {
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}
